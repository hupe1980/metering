//! Europe/Berlin calendar arithmetic — the German market's day, month and year.
//!
//! Metering periods are local calendar periods: a Bilanzierungstag starts at
//! 00:00 Europe/Berlin (23:00 or 22:00 UTC the previous day), and a day is
//! 23, 24 or 25 hours long (92, 96 or 100 quarter-hours). EDI@Energy
//! *Allgemeine Festlegungen* 6.1d, Kap. 3: *"Die Angabe von Zeiten in einer EDIFACT
//! Nachricht erfolgt in koordinierter Weltzeit (Coordinated Universal Time,
//! UTC). In Deutschland gilt die Mitteleuropäische Zeit (MEZ) bzw. die
//! Mitteleuropäische Sommerzeit (MESZ) als gesetzliche deutsche Zeit. Alle in
//! den Prozessen genannten Zeitpunkte … nutzen die gesetzliche deutsche
//! Zeit."*
//!
//! Instants are [`jiff::Timestamp`]s, dates [`jiff::civil::Date`]s, elapsed
//! time a [`jiff::SignedDuration`], so a [`Period`] passes to any other `jiff`
//! crate as it is. The
//! transitions come from the IANA tz database bundled by `jiff-tzdb`, compiled
//! into the crate ([`berlin`]): no lookup at runtime, no host database read.
//!
//! Day starts per Kap. 3.1:
//!
//! | Sparte | MEZ | MESZ |
//! |---|---|---|
//! | Strom (00:00 local) | `2300` — 23:00 UTC | `2200` — 22:00 UTC |
//! | Gas (06:00 local) | `0500` — 05:00 UTC | `0400` — 04:00 UTC |
//!
//! **Leap seconds.** Kap. 3.9 admits *"eine Schaltsekunde nach UTC am
//! 31. Dezember 2016 um 23:59:60"*; a [`Timestamp`] cannot hold one. The
//! crate's own wire refuses such an instant. `jiff`'s parser clamps `:60` to
//! `:59` — a caller parsing EDIFACT itself decides what a leap second means
//! before it builds a `Timestamp`.
//!
//! Start here: a [`DayBoundary`] names a day, month or year as a half-open UTC
//! [`Period`], and [`Period::intervals`] tiles it. Supported years are
//! [`FIRST_YEAR`]..=[`LAST_YEAR`]; outside them every constructor answers
//! `None`.
//!
//! ```rust
//! use jiff::civil::date;
//! use metering::{DayBoundary, Resolution};
//!
//! // The spring-forward day is 23 hours long — 92 quarter-hours, not 96.
//! let day = DayBoundary::Strom.day(date(2026, 3, 29)).unwrap();
//! assert_eq!(day.intervals(Resolution::QUARTER_HOUR).count(), 92);
//! assert_eq!(day.start().to_string(), "2026-03-28T23:00:00Z");
//! let march = DayBoundary::Strom.month(2026, 3).unwrap();
//! assert_eq!(march.count(Resolution::QUARTER_HOUR), Some(2_972));
//! ```

use jiff::civil::{self, Date, DateTime, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp, ZonedDateTime};

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::time::resolution::Resolution;

/// The first year the calendar answers for.
pub const FIRST_YEAR: i16 = 1900;
/// The last year the calendar answers for.
pub const LAST_YEAR: i16 = 9998;

/// Europe/Berlin, compiled in from the `jiff-tzdb` bundle.
static BERLIN: TimeZone = jiff::tz::get!("Europe/Berlin");

/// The Europe/Berlin time zone of the IANA tz database, as bundled by
/// `jiff-tzdb` and compiled into this crate — the same answer on every host,
/// and no lookup that could fail.
///
/// ```rust
/// assert_eq!(metering::time::calendar::berlin().iana_name(), Some("Europe/Berlin"));
/// ```
#[must_use]
pub fn berlin() -> &'static TimeZone {
    &BERLIN
}

/// A UTC instant as Europe/Berlin local time.
///
/// ```rust
/// use jiff::Timestamp;
/// use metering::time::calendar::to_berlin;
///
/// let t: Timestamp = "2026-07-14T23:30:00Z".parse()?;
/// assert_eq!(to_berlin(t).to_string(), "2026-07-15T01:30:00+02:00[Europe/Berlin]");
/// # Ok::<(), jiff::Error>(())
/// ```
#[must_use]
pub fn to_berlin(instant: Timestamp) -> ZonedDateTime {
    instant.to_zoned_datetime(BERLIN.clone())
}

/// The UTC instant of a Berlin wall-clock time — the inverse of [`to_berlin`].
///
/// An ambiguous time (02:30 on the autumn day, which happens twice) takes the
/// **earlier** instant; a skipped one (02:30 on the spring day) is pushed
/// forward by the gap to 03:30 — as `java.time` and `zoneinfo` do. `None`
/// outside the supported years.
///
/// ```rust
/// use jiff::civil::date;
/// use metering::time::calendar::from_berlin;
///
/// let autumn = from_berlin(date(2026, 10, 25).at(2, 30, 0, 0)).unwrap();
/// assert_eq!(autumn.to_string(), "2026-10-25T00:30:00Z"); // the CEST pass
/// let spring = from_berlin(date(2026, 3, 29).at(2, 30, 0, 0)).unwrap();
/// assert_eq!(spring.to_string(), "2026-03-29T01:30:00Z"); // 03:30 CEST
/// ```
#[must_use]
pub fn from_berlin(local: DateTime) -> Option<Timestamp> {
    if !supported(local.year()) {
        return None;
    }
    resolve_local(local)
}

fn supported(year: i16) -> bool {
    (FIRST_YEAR..=LAST_YEAR).contains(&year)
}

/// Which daily boundary a period is cut on: the calendar day (Strom) or the
/// **Gastag**, 06:00 to 06:00 local (GaBi Gas, following Art. 3 Nr. 6
/// VO (EU) 312/2014).
///
/// The boundary carries up to the month. EDI@Energy *Allgemeine
/// Festlegungen* 6.1d, Kap. 3.1: *"Die Angabe des Bilanzierungsmonats erfolgt
/// unter Angabe von Jahr und Monat (z. B. Juni 2021), sodass damit der
/// Zeitraum vom 01.06.2021 00:00 Uhr bis 01.07.2021 00:00 Uhr gesetzlicher
/// deutscher Zeit abgedeckt ist, wenn es sich um den Bilanzierungsmonat in der
/// Sparte Strom handelt, in der Sparte Gas ist damit der Zeitraum vom
/// 01.06.2021 06:00 Uhr bis 01.07.2021 06:00 Uhr gesetzlicher deutscher Zeit
/// abgedeckt."*
///
/// The clocks move before 06:00, so the long or short Gastag is the one
/// named after the Saturday. The SLP-Gas Leitfaden: *"Daher
/// ist die Zeitumstellung in den Werten für den Samstag vor der Umstellung zu
/// berücksichtigen."*
///
/// ```rust
/// use jiff::civil::date;
/// use metering::DayBoundary;
///
/// let day = date(2026, 1, 15);
/// assert_eq!(DayBoundary::Strom.day(day).unwrap().start().to_string(), "2026-01-14T23:00:00Z");
/// assert_eq!(DayBoundary::Gas.day(day).unwrap().start().to_string(), "2026-01-15T05:00:00Z");
///
/// // The 25-hour Gastag is Saturday's.
/// let saturday = DayBoundary::Gas.day(date(2026, 10, 24)).unwrap();
/// assert_eq!(saturday.duration().as_hours(), 25);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayBoundary {
    /// 00:00 Europe/Berlin — the Liefertag of the electricity market.
    Strom,
    /// 06:00 Europe/Berlin — the Gastag of the gas market.
    Gas,
}

impl DayBoundary {
    /// Every variant, in declaration order.
    pub const ALL: [Self; 2] = [Self::Strom, Self::Gas];

    /// Stable DB/wire label. Matches the `serde` tag and
    /// [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Strom => "STROM",
            Self::Gas => "GAS",
        }
    }

    /// The Berlin wall-clock time a day starts at under this boundary.
    #[must_use]
    pub const fn local_start(self) -> Time {
        match self {
            Self::Strom => civil::time(0, 0, 0, 0),
            Self::Gas => civil::time(6, 0, 0, 0),
        }
    }

    fn start_of(self, date: Date) -> Option<Timestamp> {
        if !supported(date.year()) {
            return None;
        }
        resolve_local(date.to_datetime(self.local_start()))
    }

    fn period(self, first: Date, next: Date) -> Option<Period> {
        let start = self.start_of(first)?;
        // Unchecked year: the exclusive end may lie in `LAST_YEAR + 1`.
        let end = resolve_local(next.to_datetime(self.local_start()))?;
        Some(Period {
            start,
            end,
            boundary: self,
        })
    }

    /// The day named `date` as a half-open UTC [`Period`]: 23, 24 or 25 hours;
    /// `None` outside the supported years.
    #[must_use]
    pub fn day(self, date: Date) -> Option<Period> {
        self.period(date, date.tomorrow().ok()?)
    }

    /// The days `first` through `last`, inclusive; `None` when `last` is before
    /// `first` or either lies outside the supported years.
    ///
    /// ```rust
    /// use jiff::civil::date;
    /// use metering::DayBoundary;
    ///
    /// let week = DayBoundary::Strom.days(date(2026, 3, 23), date(2026, 3, 29)).unwrap();
    /// assert_eq!(week.duration().as_hours(), 7 * 24 - 1);
    /// assert_eq!(DayBoundary::Strom.days(date(2026, 3, 2), date(2026, 3, 1)), None);
    /// ```
    #[must_use]
    pub fn days(self, first: Date, last: Date) -> Option<Period> {
        if last < first || !supported(last.year()) {
            return None;
        }
        self.period(first, last.tomorrow().ok()?)
    }

    /// Month `month` (1–12) of `year` — the **Bilanzierungsmonat**; `None`
    /// for a month outside 1–12 or a year outside the supported range.
    ///
    /// ```rust
    /// use metering::DayBoundary;
    ///
    /// let march = DayBoundary::Strom.month(2026, 3).unwrap();
    /// assert_eq!(march.start().to_string(), "2026-02-28T23:00:00Z");
    /// assert_eq!(march.end().to_string(), "2026-03-31T22:00:00Z");
    /// assert_eq!(march.duration().as_hours(), 31 * 24 - 1);
    /// assert_eq!(DayBoundary::Strom.month(2026, 13), None);
    /// ```
    #[must_use]
    pub fn month(self, year: i16, month: i8) -> Option<Period> {
        let first = Date::new(year, month, 1).ok()?;
        let next = if month == 12 {
            Date::new(year.checked_add(1)?, 1, 1).ok()?
        } else {
            Date::new(year, month + 1, 1).ok()?
        };
        self.period(first, next)
    }

    /// The year `year`.
    #[must_use]
    pub fn year(self, year: i16) -> Option<Period> {
        let first = Date::new(year, 1, 1).ok()?;
        let next = Date::new(year.checked_add(1)?, 1, 1).ok()?;
        self.period(first, next)
    }

    /// The day an instant belongs to under this boundary (not the UTC date);
    /// `None` outside the supported years.
    ///
    /// ```rust
    /// use jiff::{Timestamp, civil::date};
    /// use metering::DayBoundary;
    ///
    /// // 23:30 UTC on 14 July is already 01:30 on 15 July in Berlin.
    /// let late: Timestamp = "2026-07-14T23:30Z".parse()?;
    /// assert_eq!(DayBoundary::Strom.day_of(late), Some(date(2026, 7, 15)));
    /// // 03:30 UTC on 15 July is 05:30 local — still the Gastag of the 14th.
    /// let early: Timestamp = "2026-07-15T03:30Z".parse()?;
    /// assert_eq!(DayBoundary::Gas.day_of(early), Some(date(2026, 7, 14)));
    /// # Ok::<(), jiff::Error>(())
    /// ```
    #[must_use]
    pub fn day_of(self, instant: Timestamp) -> Option<Date> {
        let local = BERLIN.to_datetime(instant);
        let date = if local.time() < self.local_start() {
            local.date().yesterday().ok()?
        } else {
            local.date()
        };
        supported(date.year()).then_some(date)
    }

    /// Whole calendar days between the days two instants belong to — unlike
    /// `(to - from).as_hours() / 24`, which truncates across a 23-hour day.
    /// `None` outside the supported years.
    #[must_use]
    pub fn days_between(self, from: Timestamp, to: Timestamp) -> Option<i64> {
        days_from_to(self.day_of(from)?, self.day_of(to)?)
    }

    /// The bucket of `resolution` containing `instant`, as a [`Period`].
    ///
    /// Day, month and year buckets are calendar periods on this boundary.
    /// Fixed buckets are laid out from the start of the local day (not the
    /// Unix epoch), so no bucket straddles a day.
    ///
    /// ```rust
    /// use jiff::Timestamp;
    /// use metering::{DayBoundary, Resolution};
    ///
    /// let t: Timestamp = "2026-06-01T12:07Z".parse()?;
    /// let b = DayBoundary::Strom.bucket(t, Resolution::QUARTER_HOUR).unwrap();
    /// assert_eq!(b.start().to_string(), "2026-06-01T12:00:00Z");
    /// assert_eq!(b.end().to_string(), "2026-06-01T12:15:00Z");
    /// # Ok::<(), jiff::Error>(())
    /// ```
    #[must_use]
    pub fn bucket(self, instant: Timestamp, resolution: Resolution) -> Option<Period> {
        let date = self.day_of(instant)?;
        match resolution {
            Resolution::Day => self.day(date),
            Resolution::Month => self.month(date.year(), date.month()),
            Resolution::Year => self.year(date.year()),
            Resolution::Minutes(_) | Resolution::Hour => {
                let day = self.day(date)?;
                let step = i64::from(resolution.fixed_seconds()?);
                let offset = instant.duration_since(day.start).as_secs();
                let start = day
                    .start
                    .checked_add(SignedDuration::from_secs(offset.div_euclid(step) * step))
                    .ok()?;
                let end = start.checked_add(SignedDuration::from_secs(step)).ok()?;
                Some(Period {
                    start,
                    end,
                    boundary: self,
                })
            }
        }
    }
}

crate::ids::codes::string_codes! {
    DayKind;
    DayBoundary;
}

/// A half-open UTC span `[start, end)` cut on a [`DayBoundary`], built by
/// [`DayBoundary::day`], [`month`](DayBoundary::month),
/// [`year`](DayBoundary::year) and [`bucket`](DayBoundary::bucket).
///
/// Its ends are plain [`jiff::Timestamp`]s, so a period hands over to any
/// other `jiff` API without a conversion:
///
/// ```rust
/// use jiff::{SignedDuration, Timestamp, civil::date};
/// use metering::DayBoundary;
///
/// // A function of another crate on the same stack.
/// fn window(start: Timestamp, end: Timestamp) -> SignedDuration { end - start }
///
/// let day = DayBoundary::Strom.day(date(2026, 10, 25)).unwrap();
/// assert_eq!(window(day.start(), day.end()), SignedDuration::from_hours(25));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "RawPeriod"))]
pub struct Period {
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    start: Timestamp,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    end: Timestamp,
    boundary: DayBoundary,
}

/// The wire form of a [`Period`], checked on the way in.
#[cfg(feature = "serde")]
#[derive(Deserialize)]
struct RawPeriod {
    #[serde(with = "crate::wire::rfc3339")]
    start: Timestamp,
    #[serde(with = "crate::wire::rfc3339")]
    end: Timestamp,
    boundary: DayBoundary,
}

#[cfg(feature = "serde")]
impl TryFrom<RawPeriod> for Period {
    type Error = &'static str;

    fn try_from(raw: RawPeriod) -> Result<Self, Self::Error> {
        let RawPeriod {
            start,
            end,
            boundary,
        } = raw;
        // The finest grid is one minute; a cut on any coarser one lies on it too.
        let on_minute = |t: Timestamp| t.as_nanosecond() % 60_000_000_000 == 0;
        if end <= start {
            Err("a period ends after it starts")
        } else if !on_minute(start) || !on_minute(end) {
            Err("a period starts and ends on a whole minute")
        } else {
            Ok(Self {
                start,
                end,
                boundary,
            })
        }
    }
}

impl Period {
    /// The first instant (inclusive), UTC.
    #[must_use]
    pub const fn start(&self) -> Timestamp {
        self.start
    }

    /// The end (exclusive), UTC.
    #[must_use]
    pub const fn end(&self) -> Timestamp {
        self.end
    }

    /// The boundary the period was cut on.
    #[must_use]
    pub const fn boundary(&self) -> DayBoundary {
        self.boundary
    }

    /// The two ends as a pair, for APIs taking `(from, to)`.
    #[must_use]
    pub const fn range(&self) -> (Timestamp, Timestamp) {
        (self.start, self.end)
    }

    /// The elapsed time — never a whole number of days across a transition.
    #[must_use]
    pub fn duration(&self) -> SignedDuration {
        self.end.duration_since(self.start)
    }

    /// `true` when `instant` lies in `[start, end)`.
    #[must_use]
    pub fn contains(&self, instant: Timestamp) -> bool {
        self.start <= instant && instant < self.end
    }

    /// The buckets of `resolution` that tile the period, in order — the
    /// slots a series of that resolution has over it.
    ///
    /// Each is [`DayBoundary::bucket`] on the period's own boundary. Buckets
    /// that reach outside the period are left out, so an unaligned period
    /// yields only the whole slots inside it.
    ///
    /// ```rust
    /// use jiff::civil::date;
    /// use metering::{DayBoundary, Resolution};
    ///
    /// let autumn = DayBoundary::Strom.day(date(2026, 10, 25)).unwrap();
    /// let slots: Vec<_> = autumn.intervals(Resolution::QUARTER_HOUR).collect();
    /// assert_eq!(slots.len(), 100);
    /// assert_eq!(slots[0].start(), autumn.start());
    /// assert_eq!(slots[99].end(), autumn.end());
    ///
    /// let june = DayBoundary::Strom.month(2026, 6).unwrap();
    /// assert_eq!(june.intervals(Resolution::Day).count(), 30);
    /// ```
    pub fn intervals(self, resolution: Resolution) -> impl Iterator<Item = Self> {
        let Self {
            start,
            end,
            boundary,
        } = self;
        std::iter::successors(boundary.bucket(start, resolution), move |previous| {
            (previous.end < end)
                .then(|| boundary.bucket(previous.end, resolution))
                .flatten()
        })
        .skip_while(move |slot| slot.start < start)
        .take_while(move |slot| slot.end <= end)
    }

    /// How many intervals of `resolution` the period holds.
    ///
    /// Fixed resolutions divide the elapsed time (`None` when not exact);
    /// `Day`, `Month` and `Year` count calendar units on the period's own
    /// boundary (`None` when the period does not start and end on one).
    #[must_use]
    pub fn count(&self, resolution: Resolution) -> Option<u32> {
        if let Some(step) = resolution.fixed_seconds() {
            let secs = self.duration().as_secs();
            let step = i64::from(step);
            return (secs >= 0 && secs % step == 0)
                .then(|| u32::try_from(secs / step).ok())
                .flatten();
        }
        let b = self.boundary;
        let first = b.day_of(self.start)?;
        // The last day is the one the final instant belongs to.
        let last = b.day_of(self.end.checked_sub(SignedDuration::from_nanos(1)).ok()?)?;
        let n = match resolution {
            Resolution::Day => (b.day(first)?.start == self.start && b.day(last)?.end == self.end)
                .then(|| days_from_to(first, last).map(|d| d + 1))
                .flatten()?,
            Resolution::Month => {
                let aligned = b.month(first.year(), first.month())?.start == self.start
                    && b.month(last.year(), last.month())?.end == self.end;
                aligned.then(|| {
                    i64::from(last.year() - first.year()) * 12 + i64::from(last.month())
                        - i64::from(first.month())
                        + 1
                })?
            }
            Resolution::Year => {
                let aligned = b.year(first.year())?.start == self.start
                    && b.year(last.year())?.end == self.end;
                aligned.then(|| i64::from(last.year() - first.year()) + 1)?
            }
            Resolution::Minutes(_) | Resolution::Hour => return None,
        };
        u32::try_from(n).ok()
    }

    /// Whether the period is shorter or longer than its wall-clock span; a
    /// year contains both transitions and is [`Normal`](DayKind::Normal).
    #[must_use]
    pub fn kind(&self) -> DayKind {
        let wall = |t: Timestamp| BERLIN.to_datetime(t);
        let wall_span = wall(self.end).duration_since(wall(self.start));
        match self.duration().cmp(&wall_span) {
            std::cmp::Ordering::Less => DayKind::ShortDay,
            std::cmp::Ordering::Greater => DayKind::LongDay,
            std::cmp::Ordering::Equal => DayKind::Normal,
        }
    }

    /// The first instant inside the period at which the UTC offset changes.
    ///
    /// On the fall-back day the repeated local hour 02:00–03:00 occupies
    /// `[t − 1 h, t + 1 h)` in UTC.
    ///
    /// ```rust
    /// use jiff::civil::date;
    /// use metering::DayBoundary;
    ///
    /// let autumn = DayBoundary::Strom.day(date(2026, 10, 25)).unwrap();
    /// assert_eq!(autumn.transition().unwrap().to_string(), "2026-10-25T01:00:00Z");
    /// assert_eq!(DayBoundary::Strom.day(date(2026, 7, 20)).unwrap().transition(), None);
    /// ```
    #[must_use]
    pub fn transition(&self) -> Option<Timestamp> {
        BERLIN
            .following(self.start)
            .next()
            .map(|t| t.timestamp())
            .filter(|t| *t < self.end)
    }
}

/// A period's length relative to its wall-clock span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DayKind {
    /// No net DST change — an ordinary 24-hour day.
    Normal,
    /// Spring forward — one hour short (CET → CEST, last Sunday in March).
    ShortDay,
    /// Fall back — one hour long (CEST → CET, last Sunday in October).
    LongDay,
}

impl DayKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 3] = [Self::Normal, Self::ShortDay, Self::LongDay];

    /// Stable DB/wire label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::ShortDay => "SHORT_DAY",
            Self::LongDay => "LONG_DAY",
        }
    }

    /// `true` for the two DST transition kinds.
    #[must_use]
    pub const fn is_dst_transition(self) -> bool {
        !matches!(self, Self::Normal)
    }
}

/// The same Berlin wall-clock time `days` calendar days earlier (unlike
/// subtracting `days × 24 h`).
///
/// An ambiguous local time resolves to the earlier instant; a skipped one is
/// pushed forward by the gap. `None` when the result leaves the supported
/// years.
///
/// ```rust
/// use jiff::Timestamp;
/// use metering::time::calendar;
///
/// let t: Timestamp = "2026-10-28T11:00Z".parse()?;
/// let back = calendar::shift_back_days(t, 7).unwrap();
/// assert_eq!(back.to_string(), "2026-10-21T10:00:00Z");
/// assert_eq!((t - back).as_hours(), 169);
/// # Ok::<(), jiff::Error>(())
/// ```
#[must_use]
pub fn shift_back_days(instant: Timestamp, days: i64) -> Option<Timestamp> {
    let local = BERLIN.to_datetime(instant);
    let date = local
        .date()
        .checked_sub(Span::new().try_days(days).ok()?)
        .ok()?;
    from_berlin(date.to_datetime(local.time()))
}

/// The same Berlin wall-clock time one year earlier; 29 February maps to
/// 28 February. `None` when the result leaves the supported years.
#[must_use]
pub fn shift_back_one_year(instant: Timestamp) -> Option<Timestamp> {
    let local = BERLIN.to_datetime(instant);
    let date = local.date();
    let target_year = date.year().checked_sub(1)?;
    let first = Date::new(target_year, date.month(), 1).ok()?;
    let shifted = Date::new(
        target_year,
        date.month(),
        date.day().min(first.days_in_month()),
    )
    .ok()?;
    from_berlin(shifted.to_datetime(local.time()))
}

/// Whole days from `first` to `last` (negative when `last` is earlier).
fn days_from_to(first: Date, last: Date) -> Option<i64> {
    Some(i64::from(first.until(last).ok()?.get_days()))
}

/// Resolve a Berlin wall-clock time to its UTC instant: an ambiguous time
/// takes the earlier instant, a skipped one is pushed forward by the gap
/// (`jiff`'s `compatible` disambiguation).
fn resolve_local(naive: DateTime) -> Option<Timestamp> {
    BERLIN.to_ambiguous_timestamp(naive).compatible().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ts;
    use jiff::civil::date;

    const STROM: DayBoundary = DayBoundary::Strom;
    const GAS: DayBoundary = DayBoundary::Gas;

    fn hours(p: Option<Period>) -> i64 {
        p.unwrap().duration().as_hours()
    }

    #[test]
    fn dst_transition_days_are_23_and_25_hours() {
        assert_eq!(hours(STROM.day(date(2026, 3, 29))), 23);
        assert_eq!(hours(STROM.day(date(2026, 7, 20))), 24);
        assert_eq!(hours(STROM.day(date(2026, 10, 25))), 25);
        let q = Resolution::QUARTER_HOUR;
        assert_eq!(STROM.day(date(2026, 3, 29)).unwrap().count(q), Some(92));
        assert_eq!(STROM.day(date(2026, 10, 25)).unwrap().count(q), Some(100));
        assert_eq!(
            STROM.day(date(2026, 3, 29)).unwrap().kind(),
            DayKind::ShortDay
        );
        assert_eq!(
            STROM.day(date(2026, 10, 25)).unwrap().kind(),
            DayKind::LongDay
        );
        assert_eq!(
            STROM.day(date(2026, 7, 20)).unwrap().kind(),
            DayKind::Normal
        );
    }

    #[test]
    fn months_and_years_count_quarter_hours_and_calendar_units() {
        let q = Resolution::QUARTER_HOUR;
        assert_eq!(STROM.month(2026, 3).unwrap().count(q), Some(2_972));
        assert_eq!(STROM.month(2026, 10).unwrap().count(q), Some(2_980));
        assert_eq!(
            STROM.month(2026, 3).unwrap().count(Resolution::Day),
            Some(31)
        );
        let y = STROM.year(2028).unwrap();
        assert_eq!(y.count(Resolution::Day), Some(366));
        assert_eq!(y.count(Resolution::Month), Some(12));
        assert_eq!(y.count(Resolution::Year), Some(1));
        assert_eq!(y.kind(), DayKind::Normal);
        assert_eq!(
            STROM.year(2026).unwrap().count(Resolution::Hour),
            Some(365 * 24)
        );
        // A day does not hold a whole number of months.
        assert_eq!(
            STROM
                .day(date(2026, 1, 1))
                .unwrap()
                .count(Resolution::Month),
            None
        );
    }

    #[test]
    fn day_boundaries_are_local_not_utc() {
        assert_eq!(
            STROM.day(date(2026, 1, 15)).unwrap().start(),
            ts("2026-01-14T23:00Z")
        );
        assert_eq!(
            STROM.day(date(2026, 7, 15)).unwrap().start(),
            ts("2026-07-14T22:00Z")
        );
        assert_eq!(
            GAS.day(date(2026, 7, 15)).unwrap().start(),
            ts("2026-07-15T04:00Z")
        );
    }

    #[test]
    fn days_tile_the_year_without_gaps() {
        for b in DayBoundary::ALL {
            let mut d = date(2026, 1, 1);
            let mut prev_end = b.day(d).unwrap().start();
            let mut total = SignedDuration::ZERO;
            while d.year() == 2026 {
                let p = b.day(d).unwrap();
                assert_eq!(p.start(), prev_end, "{b} {d}");
                prev_end = p.end();
                total += p.duration();
                d = d.tomorrow().unwrap();
            }
            assert_eq!(total, b.year(2026).unwrap().duration());
        }
    }

    #[test]
    fn the_gastag_shifts_the_transition_to_saturday() {
        assert_eq!(hours(GAS.day(date(2026, 10, 24))), 25);
        assert_eq!(hours(GAS.day(date(2026, 10, 25))), 24);
        assert_eq!(hours(GAS.day(date(2026, 3, 28))), 23);
        let m = GAS.month(2026, 3).unwrap();
        assert_eq!(m.start(), ts("2026-03-01T05:00Z"));
        assert_eq!(m.end(), ts("2026-04-01T04:00Z"));
    }

    #[test]
    fn day_of_follows_the_boundary() {
        assert_eq!(
            STROM.day_of(ts("2026-07-14T23:30Z")),
            Some(date(2026, 7, 15))
        );
        assert_eq!(GAS.day_of(ts("2026-07-15T04:30Z")), Some(date(2026, 7, 15)));
        assert_eq!(GAS.day_of(ts("2026-07-15T03:30Z")), Some(date(2026, 7, 14)));
    }

    #[test]
    fn unsupported_years_answer_none_rather_than_a_substitute() {
        assert!(STROM.day(date(1899, 12, 31)).is_none());
        assert!(STROM.day(date(9999, 1, 1)).is_none());
        assert!(STROM.day_of(Timestamp::MAX).is_none());
        assert!(STROM.year(9998).is_some());
        assert!(STROM.year(9999).is_none());
        assert!(STROM.month(1899, 12).is_none());
        assert!(STROM.day_of(ts("1850-06-01T00:00Z")).is_none());
        assert!(shift_back_days(ts("1900-01-02T12:00Z"), 5).is_none());
        assert!(shift_back_one_year(ts("1900-06-01T12:00Z")).is_none());
    }

    #[test]
    fn buckets_snap_to_the_local_day_start_not_the_epoch() {
        let b = GAS
            .bucket(ts("2026-01-15T05:30Z"), Resolution::Hour)
            .unwrap();
        assert_eq!(b.start(), ts("2026-01-15T05:00Z"));
        let day = STROM.day(date(2026, 10, 25)).unwrap();
        let mut t = day.start();
        let mut n = 0;
        while t < day.end() {
            let b = STROM.bucket(t, Resolution::QUARTER_HOUR).unwrap();
            assert_eq!(b.start(), t);
            t = b.end();
            n += 1;
        }
        assert_eq!(n, 100);
        assert_eq!(
            STROM.bucket(ts("2026-03-15T12:00Z"), Resolution::Month),
            STROM.month(2026, 3)
        );
    }

    #[test]
    fn transitions_are_located_to_the_instant() {
        assert_eq!(
            STROM.day(date(2026, 3, 29)).unwrap().transition(),
            Some(ts("2026-03-29T01:00Z"))
        );
        assert_eq!(
            STROM.day(date(2026, 10, 25)).unwrap().transition(),
            Some(ts("2026-10-25T01:00Z"))
        );
        assert_eq!(STROM.day(date(2026, 7, 20)).unwrap().transition(), None);
    }

    #[test]
    fn shifting_back_keeps_the_local_clock_time() {
        assert_eq!(
            shift_back_one_year(ts("2026-07-15T10:00Z")),
            Some(ts("2025-07-15T10:00Z"))
        );
        let leap = STROM.day(date(2028, 2, 29)).unwrap().start();
        let back = shift_back_one_year(leap).unwrap();
        assert_eq!(STROM.day_of(back), Some(date(2027, 2, 28)));
        assert_eq!(
            shift_back_days(ts("2026-10-28T11:00Z"), 7),
            Some(ts("2026-10-21T10:00Z"))
        );
    }

    #[test]
    fn a_skipped_local_time_is_pushed_forward_by_the_gap() {
        let back = shift_back_days(ts("2026-03-30T00:30Z"), 1).unwrap();
        assert_eq!(back, ts("2026-03-29T01:30Z"));
        assert_eq!(to_berlin(back).hour(), 3);
    }

    #[test]
    fn an_ambiguous_local_time_resolves_to_the_earlier_pass() {
        let back = shift_back_days(ts("2026-10-26T01:30Z"), 1).unwrap();
        assert_eq!(back, ts("2026-10-25T00:30Z"));
    }
}
