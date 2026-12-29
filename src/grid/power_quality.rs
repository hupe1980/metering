//! Netzqualität — EN 50160 voltage characteristics and the VDE-AR-N 4100
//! Unsymmetrie limit.
//!
//! Limits are those of **EN 50160:2022** (measurement per EN 61000-4-30). The
//! standard is paywalled, so nothing is quoted from it: the figures are
//! parameters with documented presets ([`En50160Limits`]).
//!
//! ## Start here
//!
//! [`assess_en50160`] for a series of [`PowerQualityInterval`]s;
//! [`PhaseApparentPower`] for the Unsymmetrieleistung.
//!
//! ## EN 50160 is statistical
//!
//! A limit is a **share of 10-minute means over a week**, not a per-sample
//! threshold:
//!
//! | Parameter | Limit | Share | Window |
//! |---|---|---|---|
//! | Supply voltage | `Un ± 10 %` | 95 % | each week, each phase |
//! | Supply voltage | `Un + 10 % / − 15 %` | 100 % | each week, each phase |
//! | THD of voltage | `≤ 8 %` | 95 % | each week |
//!
//! Assessed **per ISO week (Monday 00:00 Berlin) and per phase, never
//! pooled**: pooling lets healthy phases or weeks hide a bad one.
//!
//! **Frequency** is defined on 10-second means over a year, which 10-minute
//! means cannot show to be met. They can show a breach: a mean outside
//! `50 Hz + 4 % / − 6 %` holds a 10-second value outside it, and that band
//! admits none. So frequency can fail a verdict and never support one.
//!
//! Not assessed: voltage unbalance `u₂ = U₂ / U₁` (needs phase angles), and
//! flicker, dips, swells, interruptions and harmonics by order (need
//! waveform-level measurement).
//!
//! [`En50160Limits::LOW_VOLTAGE`] is **low voltage** (`Un = 230 V`
//! phase-to-neutral); set medium- and high-voltage bands on [`En50160Limits`].

use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

// ── PowerQualityInterval ──────────────────────────────────────────────────────

/// One power-quality measurement interval — EN 50160 is defined on
/// **10-minute mean** values of instantaneous quantities, unlike the
/// accumulated energy of a [`MeterInterval`](crate::MeterInterval).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct PowerQualityInterval {
    /// Interval start — a UTC instant.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub from: Timestamp,
    /// Interval end — a UTC instant.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub to: Timestamp,
    /// L1 phase voltage in Volt, mean over the interval.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub voltage_l1_v: Option<Decimal>,
    /// L2 phase voltage in Volt. `None` on a single-phase meter.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub voltage_l2_v: Option<Decimal>,
    /// L3 phase voltage in Volt. `None` on a single-phase meter.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub voltage_l3_v: Option<Decimal>,
    /// Grid frequency in Hz, mean over the interval. Nominal 50.00 Hz.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub frequency_hz: Option<Decimal>,
    /// Total harmonic distortion of the voltage, in percent (harmonics up to
    /// order 40).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub thd_voltage_pct: Option<Decimal>,
}

impl PowerQualityInterval {
    /// An interval over `[from, to)` with every measurement absent.
    ///
    /// ```rust
    /// use metering::grid::power_quality::PowerQualityInterval;
    /// use metering::dec;
    ///
    /// let iv = PowerQualityInterval {
    ///     voltage_l1_v: Some(dec!(231.4)),
    ///     ..PowerQualityInterval::empty(
    ///         "2026-06-01T00:00Z".parse()?,
    ///         "2026-06-01T00:10Z".parse()?,
    ///     )
    /// };
    /// assert!(!iv.voltage_out_of_range(dec!(230), dec!(10)));
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn empty(from: Timestamp, to: Timestamp) -> Self {
        Self {
            from,
            to,
            voltage_l1_v: None,
            voltage_l2_v: None,
            voltage_l3_v: None,
            frequency_hz: None,
            thd_voltage_pct: None,
        }
    }

    /// The voltage of one phase, when measured.
    #[must_use]
    pub const fn voltage(&self, phase: Phase) -> Option<Decimal> {
        match phase {
            Phase::L1 => self.voltage_l1_v,
            Phase::L2 => self.voltage_l2_v,
            Phase::L3 => self.voltage_l3_v,
        }
    }

    /// `true` when **any** measured phase deviates from `nominal_v` by more
    /// than `threshold_pct` — a per-interval triage **indicator**, not an
    /// EN 50160 verdict.
    ///
    /// `|v − Un| × 100 > threshold × Un`, with no division. `false` for a
    /// non-positive `Un` or on overflow.
    #[must_use]
    pub fn voltage_out_of_range(&self, nominal_v: Decimal, threshold_pct: Decimal) -> bool {
        if nominal_v <= Decimal::ZERO {
            return false;
        }
        let Some(limit) = threshold_pct.checked_mul(nominal_v) else {
            return false;
        };
        Phase::ALL.iter().filter_map(|p| self.voltage(*p)).any(|v| {
            v.checked_sub(nominal_v)
                .and_then(|d| d.abs().checked_mul(Decimal::ONE_HUNDRED))
                .is_some_and(|d| d > limit)
        })
    }
}

// ── En50160Limits ─────────────────────────────────────────────────────────────

/// The EN 50160 limits to assess against; preset
/// [`LOW_VOLTAGE`](Self::LOW_VOLTAGE), no `Default`.
///
/// Shares are in **permille** (`950` = 95 %), tested exactly as
/// `within × 1000 ≥ samples × permille`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct En50160Limits {
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    nominal_voltage_v: Decimal,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    voltage_band_pct: Decimal,
    voltage_share_permille: u16,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    voltage_absolute_upper_pct: Decimal,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    voltage_absolute_lower_pct: Decimal,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    frequency_absolute_upper_pct: Decimal,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    frequency_absolute_lower_pct: Decimal,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    thd_max_pct: Decimal,
    thd_share_permille: u16,
}

impl En50160Limits {
    /// EN 50160 low voltage, `Un = 230 V` phase to neutral, with the limits of
    /// the module-level table (frequency: interconnected system).
    pub const LOW_VOLTAGE: Self = Self {
        nominal_voltage_v: Decimal::from_parts(230, 0, 0, false, 0),
        voltage_band_pct: Decimal::from_parts(10, 0, 0, false, 0),
        voltage_share_permille: 950,
        voltage_absolute_upper_pct: Decimal::from_parts(10, 0, 0, false, 0),
        voltage_absolute_lower_pct: Decimal::from_parts(15, 0, 0, false, 0),
        frequency_absolute_upper_pct: Decimal::from_parts(4, 0, 0, false, 0),
        frequency_absolute_lower_pct: Decimal::from_parts(6, 0, 0, false, 0),
        thd_max_pct: Decimal::from_parts(8, 0, 0, false, 0),
        thd_share_permille: 950,
    };

    /// The declared supply voltage `Un`, phase to neutral.
    #[must_use]
    pub const fn nominal_voltage(mut self, volts: Decimal) -> Self {
        self.nominal_voltage_v = volts;
        self
    }

    /// The `± percent` band and the share (permille) of each phase's weekly
    /// means it must hold.
    #[must_use]
    pub const fn voltage_band(mut self, pct: Decimal, share_permille: u16) -> Self {
        self.voltage_band_pct = pct;
        self.voltage_share_permille = share_permille;
        self
    }

    /// The absolute band every mean must respect, `+upper / −lower` percent.
    #[must_use]
    pub const fn voltage_absolute(mut self, upper_pct: Decimal, lower_pct: Decimal) -> Self {
        self.voltage_absolute_upper_pct = upper_pct;
        self.voltage_absolute_lower_pct = lower_pct;
        self
    }

    /// The absolute band around 50 Hz, `+upper / −lower` percent.
    #[must_use]
    pub const fn frequency_absolute(mut self, upper_pct: Decimal, lower_pct: Decimal) -> Self {
        self.frequency_absolute_upper_pct = upper_pct;
        self.frequency_absolute_lower_pct = lower_pct;
        self
    }

    /// The THD ceiling in percent and its share (permille).
    #[must_use]
    pub const fn thd(mut self, max_pct: Decimal, share_permille: u16) -> Self {
        self.thd_max_pct = max_pct;
        self.thd_share_permille = share_permille;
        self
    }

    /// `Un × pct ÷ 100`, saturating.
    fn of(base: Decimal, pct: Decimal) -> Decimal {
        base.saturating_mul(pct) / Decimal::ONE_HUNDRED
    }
}

// ── outcomes ──────────────────────────────────────────────────────────────────

/// How one parameter fared against its limit over one window.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct LimitOutcome {
    /// Samples that carried this parameter.
    pub samples: u32,
    /// Samples inside the limit.
    pub within: u32,
    /// The share the limit requires, in permille.
    pub required_permille: u16,
    /// The sample furthest outside the limit, when there was one.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub worst: Option<Decimal>,
}

impl LimitOutcome {
    /// `Some(true)` when `within × 1000 ≥ samples × required_permille`;
    /// **`None` when nothing was measured**.
    #[must_use]
    pub fn compliant(&self) -> Option<bool> {
        (self.samples > 0).then(|| {
            u64::from(self.within) * 1000
                >= u64::from(self.samples) * u64::from(self.required_permille)
        })
    }
}

/// The voltage outcomes of one phase in one week.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct PhaseOutcome {
    /// The phase.
    pub phase: Phase,
    /// Inside `Un ± band` for the required share.
    pub voltage_band: LimitOutcome,
    /// Inside `Un + upper / − lower` without exception.
    pub voltage_absolute: LimitOutcome,
}

/// One ISO week of the assessment.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct WeekOutcome {
    /// ISO week-numbering year.
    pub iso_year: i16,
    /// ISO week, 1..=53 — Monday to Sunday, Berlin local time.
    pub iso_week: i8,
    /// 10-minute slots the week holds: 1 002, 1 008 or 1 014.
    pub slots: u32,
    /// One entry per phase, L1 to L3.
    pub phases: [PhaseOutcome; 3],
    /// Voltage THD at or below the maximum for the required share.
    pub thd_voltage: LimitOutcome,
}

impl WeekOutcome {
    /// `true` when something was measured and every measured parameter has a
    /// sample in every slot of the week.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        let mut measured = self.outcomes().filter(|o| o.samples > 0).peekable();
        measured.peek().is_some() && measured.all(|o| o.samples == self.slots)
    }

    /// Whether `next` is the ISO week after this one.
    fn is_followed_by(&self, next: &Self) -> bool {
        iso_monday(self.iso_year, self.iso_week)
            .and_then(|m| m.checked_add(jiff::Span::new().days(7)).ok())
            .is_some_and(|m| iso_monday(next.iso_year, next.iso_week) == Some(m))
    }

    fn outcomes(&self) -> impl Iterator<Item = &LimitOutcome> {
        self.phases
            .iter()
            .flat_map(|p| [&p.voltage_band, &p.voltage_absolute])
            .chain([&self.thd_voltage])
    }
}

/// An EN 50160 verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "SCREAMING_SNAKE_CASE"))]
pub enum En50160Verdict {
    /// Every weekly limit measured held, on every slot of every week from the
    /// first to the last.
    Compliant,
    /// A limit failed in some week, for some phase.
    NonCompliant,
    /// Nothing failed, but a measured parameter misses slots, a week between
    /// two others is missing, or nothing but frequency was measured.
    Unknown,
}

/// The outcome of an EN 50160 assessment.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct En50160Report {
    /// Each ISO week that holds an interval, in order.
    pub weeks: Vec<WeekOutcome>,
    /// Frequency means inside the absolute band, over the whole series. A
    /// failure is a breach; holding proves nothing (see the
    /// [module docs](self)).
    pub frequency: LimitOutcome,
}

impl En50160Report {
    /// [`NonCompliant`](En50160Verdict::NonCompliant) on any failed limit;
    /// otherwise [`Unknown`](En50160Verdict::Unknown) unless every weekly
    /// parameter measured anywhere has all its slots in every week, and no
    /// week is missing between the first and the last.
    #[must_use]
    pub fn verdict(&self) -> En50160Verdict {
        let mut all = self
            .weeks
            .iter()
            .flat_map(WeekOutcome::outcomes)
            .chain([&self.frequency]);
        if all.any(|o| o.compliant() == Some(false)) {
            return En50160Verdict::NonCompliant;
        }
        let measured =
            |w: &WeekOutcome| -> Vec<bool> { w.outcomes().map(|o| o.samples > 0).collect() };
        let Some(first) = self.weeks.first().map(measured) else {
            return En50160Verdict::Unknown;
        };
        if self
            .weeks
            .iter()
            .all(|w| w.is_complete() && measured(w) == first)
            && self.weeks.windows(2).all(|w| w[0].is_followed_by(&w[1]))
        {
            En50160Verdict::Compliant
        } else {
            En50160Verdict::Unknown
        }
    }
}

/// Why intervals are not a set of 10-minute means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PowerQualityError {
    /// The interval starting here does not last ten minutes.
    #[error("the interval at {0} does not last ten minutes")]
    NotTenMinutes(Timestamp),
    /// The interval starting here overlaps the one before it.
    #[error("the interval at {0} overlaps another")]
    Overlap(Timestamp),
}

// ── assess_en50160 ────────────────────────────────────────────────────────────

/// Assess 10-minute means against EN 50160, **per ISO week and per phase**.
///
/// Each interval belongs to the ISO week of its start on the Berlin wall
/// clock; within a week each phase is its own population. Intervals missing a
/// parameter do not contribute to it; a parameter never measured has no
/// verdict ([`LimitOutcome::compliant`] is `None`). In any order.
///
/// # Errors
///
/// [`PowerQualityError`] for an interval that is not ten minutes long, or two
/// that overlap: an hourly mean hides what a 10-minute mean shows.
///
/// ```rust
/// use metering::grid::power_quality::{En50160Limits, En50160Verdict, PowerQualityInterval, assess_en50160};
/// use metering::dec;
/// use jiff::{SignedDuration, Timestamp};
///
/// // ISO week 23 of 2026 (Mon 01.06. 00:00 CEST = Sun 31.05. 22:00 UTC).
/// let start: Timestamp = "2026-05-31T22:00Z".parse()?;
/// let mut week: Vec<PowerQualityInterval> = (0..1008)
///     .map(|i| {
///         let from = start + SignedDuration::from_mins(i * 10);
///         PowerQualityInterval {
///             voltage_l1_v: Some(dec!(231)),
///             ..PowerQualityInterval::empty(from, from + SignedDuration::from_mins(10))
///         }
///     })
///     .collect();
/// week[500].voltage_l1_v = Some(dec!(260)); // one sample over +10 %
///
/// let report = assess_en50160(&week, &En50160Limits::LOW_VOLTAGE)?;
/// let l1 = &report.weeks[0].phases[0];
/// assert_eq!(l1.voltage_band.compliant(), Some(true), "one in 1 008 is within 5 %");
/// assert_eq!(l1.voltage_absolute.compliant(), Some(false), "but +10 % admits none");
/// assert_eq!(report.verdict(), En50160Verdict::NonCompliant);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn assess_en50160(
    intervals: &[PowerQualityInterval],
    limits: &En50160Limits,
) -> Result<En50160Report, PowerQualityError> {
    if let Some(iv) = intervals.iter().find(|iv| iv.to - iv.from != SLOT) {
        return Err(PowerQualityError::NotTenMinutes(iv.from));
    }
    let mut starts: Vec<Timestamp> = intervals.iter().map(|iv| iv.from).collect();
    starts.sort_unstable();
    if let Some(pair) = starts.windows(2).find(|w| w[1] - w[0] < SLOT) {
        return Err(PowerQualityError::Overlap(pair[1]));
    }

    let un = limits.nominal_voltage_v;
    let band = En50160Limits::of(un, limits.voltage_band_pct);
    let (band_lo, band_hi) = (un.saturating_sub(band), un.saturating_add(band));
    let abs_hi = un.saturating_add(En50160Limits::of(un, limits.voltage_absolute_upper_pct));
    let abs_lo = un.saturating_sub(En50160Limits::of(un, limits.voltage_absolute_lower_pct));
    let nominal_hz = Decimal::from(50u32);
    let freq_hi = nominal_hz.saturating_add(En50160Limits::of(
        nominal_hz,
        limits.frequency_absolute_upper_pct,
    ));
    let freq_lo = nominal_hz.saturating_sub(En50160Limits::of(
        nominal_hz,
        limits.frequency_absolute_lower_pct,
    ));

    let mut weeks: std::collections::BTreeMap<(i16, i8), WeekTally> =
        std::collections::BTreeMap::new();
    let mut frequency = Tally::new(1000);
    for iv in intervals {
        let iso = crate::time::calendar::berlin()
            .to_datetime(iv.from)
            .date()
            .iso_week_date();
        let (iso_year, iso_week) = (iso.year(), iso.week());
        let week = weeks
            .entry((iso_year, iso_week))
            .or_insert_with(|| WeekTally::new(limits));
        for (i, phase) in Phase::ALL.iter().enumerate() {
            if let Some(v) = iv.voltage(*phase) {
                week.band[i].push(v, band_lo, band_hi);
                week.absolute[i].push(v, abs_lo, abs_hi);
            }
        }
        if let Some(thd) = iv.thd_voltage_pct {
            week.thd.push(thd, Decimal::MIN, limits.thd_max_pct);
        }
        if let Some(f) = iv.frequency_hz {
            frequency.push(f, freq_lo, freq_hi);
        }
    }

    let weeks = weeks
        .into_iter()
        .map(|((iso_year, iso_week), t)| {
            let [b1, b2, b3] = t.band;
            let [a1, a2, a3] = t.absolute;
            let phase = |phase, b: Tally, a: Tally| PhaseOutcome {
                phase,
                voltage_band: b.finish(),
                voltage_absolute: a.finish(),
            };
            WeekOutcome {
                iso_year,
                iso_week,
                slots: week_slots(iso_year, iso_week),
                phases: [
                    phase(Phase::L1, b1, a1),
                    phase(Phase::L2, b2, a2),
                    phase(Phase::L3, b3, a3),
                ],
                thd_voltage: t.thd.finish(),
            }
        })
        .collect();
    Ok(En50160Report {
        weeks,
        frequency: frequency.finish(),
    })
}

/// The one averaging interval the weekly limits are defined on.
const SLOT: SignedDuration = SignedDuration::from_mins(10);

/// The Monday of an ISO week.
fn iso_monday(iso_year: i16, iso_week: i8) -> Option<jiff::civil::Date> {
    jiff::civil::ISOWeekDate::new(iso_year, iso_week, jiff::civil::Weekday::Monday)
        .ok()
        .map(jiff::civil::ISOWeekDate::date)
}

/// 10-minute slots of an ISO week on the Berlin clock; those of 168 hours when
/// the week lies outside the supported years.
fn week_slots(iso_year: i16, iso_week: i8) -> u32 {
    const NOMINAL: u32 = 7 * 24 * 6;
    let monday = iso_monday(iso_year, iso_week);
    let next = monday.and_then(|m| m.checked_add(jiff::Span::new().days(7)).ok());
    match (
        monday.and_then(|d| crate::DayBoundary::Strom.day(d)),
        next.and_then(|d| crate::DayBoundary::Strom.day(d)),
    ) {
        (Some(a), Some(b)) => {
            u32::try_from((b.start() - a.start()).as_secs() / SLOT.as_secs()).unwrap_or(NOMINAL)
        }
        _ => NOMINAL,
    }
}

struct WeekTally {
    band: [Tally; 3],
    absolute: [Tally; 3],
    thd: Tally,
}

impl WeekTally {
    fn new(limits: &En50160Limits) -> Self {
        let v = || Tally::new(limits.voltage_share_permille);
        Self {
            band: [v(), v(), v()],
            absolute: [Tally::new(1000), Tally::new(1000), Tally::new(1000)],
            thd: Tally::new(limits.thd_share_permille),
        }
    }
}

/// Counts samples inside `[lo, hi]` and remembers the one furthest outside.
#[derive(Clone)]
struct Tally {
    samples: u32,
    within: u32,
    required_permille: u16,
    worst: Option<(Decimal, Decimal)>,
}

impl Tally {
    const fn new(required_permille: u16) -> Self {
        Self {
            samples: 0,
            within: 0,
            required_permille,
            worst: None,
        }
    }

    fn push(&mut self, value: Decimal, lo: Decimal, hi: Decimal) {
        self.samples = self.samples.saturating_add(1);
        if value >= lo && value <= hi {
            self.within = self.within.saturating_add(1);
            return;
        }
        // Distance from its own bound, not from nominal: the band is asymmetric.
        let outside = if value > hi {
            value.saturating_sub(hi)
        } else {
            lo.saturating_sub(value)
        };
        if self.worst.is_none_or(|(d, _)| outside > d) {
            self.worst = Some((outside, value));
        }
    }

    fn finish(self) -> LimitOutcome {
        LimitOutcome {
            samples: self.samples,
            within: self.within,
            required_permille: self.required_permille,
            worst: self.worst.map(|(_, v)| v),
        }
    }
}

// ── Unsymmetrie (VDE-AR-N 4100 Abschnitt 5.5) ────────────────────────────────

/// One of the three Außenleiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// L1.
    L1,
    /// L2.
    L2,
    /// L3.
    L3,
}

impl Phase {
    /// Every Außenleiter, in order.
    pub const ALL: [Self; 3] = [Self::L1, Self::L2, Self::L3];

    /// Stable DB/wire label; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
            Self::L3 => "L3",
        }
    }
}

crate::ids::codes::string_codes! {
    Phase;
}

/// The Unsymmetrieleistung VDE-AR-N 4100 Abschnitt 5.5.2 limits: **4,6 kVA**.
///
/// VDE FNN Hinweis *Symmetrischer Anschluss und Betrieb in Kundenanlagen*:
/// *"zur Einhaltung dieser Symmetriegrenze der
/// Versorgungsspannung wurde bei einem Außenleiterstrom von 20 A ein
/// Leistungsgrenzwert von 4,6 kVA festgelegt"*. The default of
/// [`PhaseApparentPower::within_limit`]; the Hinweis says the value *"soll im
/// Rahmen einer FNN-Studie untersucht werden"*, so pass your own if it changes.
pub const UNSYMMETRIE_LIMIT_KVA: Decimal = Decimal::from_parts(46, 0, 0, false, 1);

/// Apparent power per Außenleiter, in kVA.
///
/// The limit is in **Scheinleistung**: at cos φ < 1 a device carries more kVA
/// than kW, so pass kVA, not kW.
///
/// Only devices that feed in or store count (Abschnitt 5.5.2, per the VDE FNN
/// Hinweis): *"Die Anforderungen zum
/// symmetrischen Betrieb gelten nur für Geräte die elektrische Energie
/// einspeisen oder speichern können, also Erzeugungsanlagen, Speicher,
/// Ladeeinrichtungen für Elektrofahrzeuge."* Sum those per Außenleiter — not
/// the grid meter's reading, which includes household load. A three-phase
/// device feeds symmetrically ([`symmetric`](Self::symmetric)).
///
/// ```rust
/// use metering::grid::power_quality::{PhaseApparentPower, Phase};
/// use metering::dec;
///
/// // A single-phase 3,7 kVA wallbox on L1, and nothing else.
/// let one = PhaseApparentPower::single_phase(Phase::L1, dec!(3.7));
/// assert_eq!(one.unbalance_kva(), Some(dec!(3.7)));
/// assert!(one.within_limit(None), "3,7 kVA is inside the 4,6 kVA limit");
///
/// // Three 4,6 kVA units, one per Außenleiter: 13,8 kVA installed, balanced.
/// let spread = PhaseApparentPower::default()
///     .plus(Phase::L1, dec!(4.6))
///     .and_then(|p| p.plus(Phase::L2, dec!(4.6)))
///     .and_then(|p| p.plus(Phase::L3, dec!(4.6)))
///     .expect("no overflow");
/// assert_eq!(spread.unbalance_kva(), Some(dec!(0.0)));
/// assert!(spread.within_limit(None));
///
/// // A 22 kVA wallbox charging single-phase at 7,2 kVA is not.
/// let single = PhaseApparentPower::single_phase(Phase::L1, dec!(7.2));
/// assert!(!single.within_limit(None));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct PhaseApparentPower {
    /// Apparent power on L1, kVA.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub l1_kva: Decimal,
    /// Apparent power on L2, kVA.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub l2_kva: Decimal,
    /// Apparent power on L3, kVA.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub l3_kva: Decimal,
}

impl PhaseApparentPower {
    /// One single-phase device of `kva` on `phase`.
    #[must_use]
    pub fn single_phase(phase: Phase, kva: Decimal) -> Self {
        let mut this = Self::default();
        *this.get_mut(phase) = kva;
        this
    }

    /// A three-phase device feeding `total_kva` symmetrically.
    ///
    /// Contributes `total ÷ 3` to each Außenleiter and **nothing** to the
    /// unbalance.
    #[must_use]
    pub fn symmetric(total_kva: Decimal) -> Self {
        let each = total_kva / Decimal::from(3u32);
        Self {
            l1_kva: each,
            l2_kva: each,
            l3_kva: each,
        }
    }

    /// This plus `kva` on `phase` (builder style); `None` on overflow.
    #[must_use]
    pub fn plus(mut self, phase: Phase, kva: Decimal) -> Option<Self> {
        let slot = self.get_mut(phase);
        *slot = slot.checked_add(kva)?;
        Some(self)
    }

    /// The apparent power on one Außenleiter.
    #[must_use]
    pub const fn get(&self, phase: Phase) -> Decimal {
        match phase {
            Phase::L1 => self.l1_kva,
            Phase::L2 => self.l2_kva,
            Phase::L3 => self.l3_kva,
        }
    }

    fn get_mut(&mut self, phase: Phase) -> &mut Decimal {
        match phase {
            Phase::L1 => &mut self.l1_kva,
            Phase::L2 => &mut self.l2_kva,
            Phase::L3 => &mut self.l3_kva,
        }
    }

    /// The **Unsymmetrieleistung**: the largest difference between any two
    /// Außenleiter, in kVA.
    /// As the VDE FNN Hinweis's worked examples apply it. `None` when it leaves
    /// the `Decimal` range.
    #[must_use]
    pub fn unbalance_kva(&self) -> Option<Decimal> {
        let max = self.l1_kva.max(self.l2_kva).max(self.l3_kva);
        let min = self.l1_kva.min(self.l2_kva).min(self.l3_kva);
        max.checked_sub(min)
    }

    /// `true` when the Unsymmetrieleistung is at or below the limit.
    ///
    /// `None` uses [`UNSYMMETRIE_LIMIT_KVA`]. Inclusive.
    #[must_use]
    pub fn within_limit(&self, limit_kva: Option<Decimal>) -> bool {
        self.unbalance_kva()
            .is_some_and(|u| u <= limit_kva.unwrap_or(UNSYMMETRIE_LIMIT_KVA))
    }

    /// The kVA by which the Unsymmetrieleistung exceeds the limit; zero when
    /// within. A `limit_kva` of `None` uses [`UNSYMMETRIE_LIMIT_KVA`]. `None`
    /// when it leaves the `Decimal` range.
    #[must_use]
    pub fn excess_kva(&self, limit_kva: Option<Decimal>) -> Option<Decimal> {
        self.unbalance_kva()?
            .checked_sub(limit_kva.unwrap_or(UNSYMMETRIE_LIMIT_KVA))
            .map(|over| over.max(Decimal::ZERO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dec;
    use crate::test_support::ts;

    /// Monday 2026-06-01 00:00 CEST — the start of ISO week 23.
    fn week_23() -> Timestamp {
        ts("2026-05-31T22:00Z")
    }

    fn at(start: Timestamp, i: i64) -> PowerQualityInterval {
        let from = start + SignedDuration::from_mins(i * 10);
        PowerQualityInterval::empty(from, from + SignedDuration::from_mins(10))
    }

    /// Weeks 23 and 25 measured in full say nothing about week 24.
    #[test]
    fn a_missing_week_between_two_is_unknown() {
        let weeks_later = |n: i64| week_23() + SignedDuration::from_hours(168 * n);
        let run = |weeks: &[i64]| {
            let all: Vec<_> = weeks.iter().flat_map(|n| week(weeks_later(*n))).collect();
            assess_en50160(&all, &En50160Limits::LOW_VOLTAGE)
                .unwrap()
                .verdict()
        };
        assert_eq!(run(&[0, 1]), En50160Verdict::Compliant);
        assert_eq!(run(&[0, 2]), En50160Verdict::Unknown);
    }

    /// The band's own edge holds: 230 V − 10 %.
    #[test]
    fn the_voltage_band_includes_its_edge() {
        let outcome = |v: Decimal| {
            let mut means = week(week_23());
            for m in &mut means {
                m.voltage_l1_v = Some(v);
            }
            let report = assess_en50160(&means, &En50160Limits::LOW_VOLTAGE).unwrap();
            report.weeks[0].phases[0].voltage_band.compliant()
        };
        assert_eq!(outcome(dec!(207)), Some(true));
        assert_eq!(outcome(dec!(206.9)), Some(false));
    }

    #[test]
    fn an_unbalance_out_of_range_is_within_no_limit() {
        let extreme = PhaseApparentPower::default()
            .plus(Phase::L1, Decimal::MAX)
            .and_then(|p| p.plus(Phase::L2, Decimal::MIN))
            .unwrap();
        assert_eq!(extreme.unbalance_kva(), None);
        assert_eq!(extreme.excess_kva(None), None);
        assert!(!extreme.within_limit(None));
    }

    /// A week of three-phase 10-minute means at nominal-ish voltage.
    fn week(start: Timestamp) -> Vec<PowerQualityInterval> {
        (0..1008)
            .map(|i| PowerQualityInterval {
                voltage_l1_v: Some(dec!(231)),
                voltage_l2_v: Some(dec!(229)),
                voltage_l3_v: Some(dec!(232)),
                ..at(start, i)
            })
            .collect()
    }

    const LV: En50160Limits = En50160Limits::LOW_VOLTAGE;

    #[test]
    fn a_nominal_week_is_compliant() {
        let report = assess_en50160(&week(week_23()), &LV).unwrap();
        assert_eq!(report.weeks.len(), 1);
        let w = &report.weeks[0];
        assert_eq!((w.iso_year, w.iso_week), (2026, 23));
        assert!(w.is_complete());
        for p in &w.phases {
            assert_eq!(p.voltage_band.samples, 1008);
            assert_eq!(p.voltage_band.compliant(), Some(true));
        }
        assert_eq!(report.verdict(), En50160Verdict::Compliant);
    }

    /// One phase in band 88 % of the week, the others 100 %: pooled that is
    /// 96 % and would pass; per phase, L2 and the week fail.
    #[test]
    fn one_phase_out_of_band_fails_that_phase_and_that_week() {
        let mut series = week(week_23());
        // 121 of 1008 outside: 887 inside = 87.996 %.
        for iv in series.iter_mut().take(121) {
            iv.voltage_l2_v = Some(dec!(256));
        }
        let report = assess_en50160(&series, &LV).unwrap();
        let w = &report.weeks[0];
        assert_eq!(w.phases[0].voltage_band.compliant(), Some(true));
        assert_eq!(w.phases[1].voltage_band.compliant(), Some(false));
        assert_eq!(w.phases[1].phase, Phase::L2);
        assert_eq!(w.phases[2].voltage_band.compliant(), Some(true));
        assert_eq!(report.verdict(), En50160Verdict::NonCompliant);

        let (within, samples) = w.phases.iter().fold((0u64, 0u64), |(a, b), p| {
            (
                a + u64::from(p.voltage_band.within),
                b + u64::from(p.voltage_band.samples),
            )
        });
        assert!(within * 1000 >= samples * 950, "pooled, it would pass");
    }

    /// A good week does not hide a bad one.
    #[test]
    fn each_iso_week_is_assessed_on_its_own() {
        let mut series = week(week_23());
        let mut second = week(week_23() + SignedDuration::from_hours(24 * 7));
        for iv in second.iter_mut().take(60) {
            iv.voltage_l1_v = Some(dec!(256));
        }
        series.extend(second);
        let report = assess_en50160(&series, &LV).unwrap();
        assert_eq!(report.weeks.len(), 2);
        assert_eq!(
            report.weeks[0].phases[0].voltage_band.compliant(),
            Some(true)
        );
        assert_eq!(report.weeks[1].iso_week, 24);
        assert_eq!(
            report.weeks[1].phases[0].voltage_band.compliant(),
            Some(false)
        );
        assert_eq!(report.verdict(), En50160Verdict::NonCompliant);
        // Pooled over both weeks, 60 of 2016 is 2.98 % — inside the 5 %.
        let (within, samples) = report.weeks.iter().fold((0u64, 0u64), |(a, b), w| {
            (
                a + u64::from(w.phases[0].voltage_band.within),
                b + u64::from(w.phases[0].voltage_band.samples),
            )
        });
        assert!(within * 1000 >= samples * 950, "pooled, it would pass");
    }

    /// The exact boundary in integers: 95 % of 1 008 is 957,6, so 958 inside
    /// conforms and 957 does not.
    #[test]
    fn the_ninety_five_percent_boundary_is_exact() {
        let build = |outside: usize| {
            let mut s = week(week_23());
            for iv in s.iter_mut().take(outside) {
                iv.voltage_l1_v = Some(dec!(260));
            }
            assess_en50160(&s, &LV).unwrap().weeks[0].phases[0]
                .voltage_band
                .compliant()
        };
        assert_eq!(build(50), Some(true));
        assert_eq!(build(51), Some(false));
    }

    /// `worst` is the sample furthest outside its own bound: +10 % / −15 % of
    /// 230 V is 253 / 195,5 V, so 260 V (7 V over) outranks 195,4 V (0,1 V
    /// under), though the latter is further from nominal.
    #[test]
    fn the_absolute_band_is_asymmetric_and_worst_is_measured_from_its_bound() {
        let series = [
            PowerQualityInterval {
                voltage_l1_v: Some(dec!(195.4)),
                ..at(week_23(), 0)
            },
            PowerQualityInterval {
                voltage_l1_v: Some(dec!(260)),
                ..at(week_23(), 1)
            },
            PowerQualityInterval {
                voltage_l1_v: Some(dec!(200)),
                ..at(week_23(), 2)
            },
        ];
        let w = &assess_en50160(&series, &LV).unwrap().weeks[0];
        assert_eq!(
            w.phases[0].voltage_absolute.within, 1,
            "200 V is inside −15 %"
        );
        assert_eq!(w.phases[0].voltage_absolute.worst, Some(dec!(260)));
    }

    /// An empty series is no verdict, not a compliant one; a partial week is
    /// an indication, not a statement.
    #[test]
    fn empty_and_partial_series_are_unknown() {
        let empty = assess_en50160(&[], &LV).unwrap();
        assert!(empty.weeks.is_empty());
        assert_eq!(empty.frequency.compliant(), None);
        assert_eq!(empty.verdict(), En50160Verdict::Unknown);

        let day: Vec<_> = week(week_23()).into_iter().take(144).collect();
        let report = assess_en50160(&day, &LV).unwrap();
        assert!(!report.weeks[0].is_complete());
        assert_eq!(report.verdict(), En50160Verdict::Unknown);
    }

    /// A single-phase meter has no L2/L3 verdict, not a passing one.
    #[test]
    fn unmeasured_phases_have_no_verdict() {
        let series: Vec<_> = (0..1008)
            .map(|i| PowerQualityInterval {
                voltage_l1_v: Some(dec!(231)),
                ..at(week_23(), i)
            })
            .collect();
        let report = assess_en50160(&series, &LV).unwrap();
        let w = &report.weeks[0];
        assert_eq!(w.phases[1].voltage_band.compliant(), None);
        assert_eq!(w.thd_voltage.compliant(), None);
        assert_eq!(report.verdict(), En50160Verdict::Compliant);
    }

    /// The week across the autumn change is 169 hours; covering 168 of them
    /// is not the whole week.
    #[test]
    fn a_dst_week_is_measured_on_the_berlin_clock() {
        // ISO week 43 of 2026: Mon 19.10. 00:00 CEST = Sun 18.10. 22:00 UTC.
        let start = ts("2026-10-18T22:00Z");
        let report = assess_en50160(&week(start), &LV).unwrap();
        let w = &report.weeks[0];
        assert_eq!(w.slots, 169 * 6);
        assert!(!w.is_complete());
    }

    /// Frequency can fail a verdict and never support one.
    #[test]
    fn frequency_is_one_sided() {
        let with = |hz| {
            let mut series = week(week_23());
            for iv in &mut series {
                iv.frequency_hz = Some(dec!(50));
            }
            series[7].frequency_hz = Some(hz);
            assess_en50160(&series, &LV).unwrap()
        };
        for inside in [dec!(47), dec!(52)] {
            assert_eq!(with(inside).verdict(), En50160Verdict::Compliant);
        }
        for outside in [dec!(46.99), dec!(52.01)] {
            let report = with(outside);
            assert_eq!(report.frequency.worst, Some(outside));
            assert_eq!(report.verdict(), En50160Verdict::NonCompliant);
        }
        let alone: Vec<_> = (0..1008)
            .map(|i| PowerQualityInterval {
                frequency_hz: Some(dec!(50)),
                ..at(week_23(), i)
            })
            .collect();
        let report = assess_en50160(&alone, &LV).unwrap();
        assert_eq!(report.verdict(), En50160Verdict::Unknown);
    }

    #[test]
    fn thd_has_its_own_share() {
        let build = |over: usize| {
            let mut series = week(week_23());
            for (i, iv) in series.iter_mut().enumerate() {
                iv.thd_voltage_pct = Some(if i < over { dec!(12) } else { dec!(3) });
            }
            assess_en50160(&series, &LV).unwrap().verdict()
        };
        assert_eq!(build(50), En50160Verdict::Compliant);
        assert_eq!(build(51), En50160Verdict::NonCompliant);
    }

    /// A slot that carries no sample is not measured, and one sample does not
    /// make a week.
    #[test]
    fn a_measured_parameter_needs_every_slot() {
        let mut series = week(week_23());
        series[500].voltage_l2_v = None;
        let report = assess_en50160(&series, &LV).unwrap();
        assert!(!report.weeks[0].is_complete());
        assert_eq!(report.verdict(), En50160Verdict::Unknown);

        // L3 measured in the first week only.
        let mut series = week(week_23());
        series.extend(
            week(week_23() + SignedDuration::from_hours(24 * 7))
                .into_iter()
                .map(|iv| PowerQualityInterval {
                    voltage_l3_v: None,
                    ..iv
                }),
        );
        let report = assess_en50160(&series, &LV).unwrap();
        assert!(report.weeks.iter().all(WeekOutcome::is_complete));
        assert_eq!(report.verdict(), En50160Verdict::Unknown);
    }

    #[test]
    fn only_distinct_ten_minute_means_are_assessed() {
        let hour = PowerQualityInterval {
            to: week_23() + SignedDuration::from_hours(1),
            ..at(week_23(), 0)
        };
        assert_eq!(
            assess_en50160(&[hour], &LV),
            Err(PowerQualityError::NotTenMinutes(week_23()))
        );
        let twice = [at(week_23(), 1), at(week_23(), 0), at(week_23(), 1)];
        assert_eq!(
            assess_en50160(&twice, &LV),
            Err(PowerQualityError::Overlap(twice[0].from))
        );
    }

    #[test]
    fn limits_are_configurable() {
        let strict = LV.voltage_band(dec!(5), 950);
        let mut series = week(week_23());
        for iv in series.iter_mut().take(200) {
            iv.voltage_l1_v = Some(dec!(245)); // +6,5 %
        }
        let band = |l: &En50160Limits| {
            assess_en50160(&series, l).unwrap().weeks[0].phases[0]
                .voltage_band
                .compliant()
        };
        assert_eq!(band(&LV), Some(true));
        assert_eq!(band(&strict), Some(false));
    }

    #[test]
    fn the_triage_indicator_flags_single_samples() {
        let iv = PowerQualityInterval {
            voltage_l3_v: Some(dec!(254)),
            ..at(week_23(), 0)
        };
        assert!(iv.voltage_out_of_range(dec!(230), dec!(10)));
        assert!(!at(week_23(), 0).voltage_out_of_range(dec!(230), dec!(10)));
        assert!(!iv.voltage_out_of_range(Decimal::ZERO, dec!(10)));
    }
}

#[cfg(test)]
mod unsymmetrie_tests {
    use super::*;
    use crate::dec;

    /// The three worked examples of the VDE FNN Hinweis.
    #[test]
    fn the_published_examples_resolve_as_printed() {
        let one = PhaseApparentPower::single_phase(Phase::L1, dec!(3.7));
        assert_eq!(one.unbalance_kva(), Some(dec!(3.7)));
        assert!(one.within_limit(None));
        assert_eq!(one.excess_kva(None), Some(dec!(0.0)));

        let two = PhaseApparentPower::single_phase(Phase::L2, dec!(7.2));
        assert_eq!(two.unbalance_kva(), Some(dec!(7.2)));
        assert!(!two.within_limit(None));
        assert_eq!(two.excess_kva(None), Some(dec!(2.6)));

        let spread = PhaseApparentPower::default()
            .plus(Phase::L1, dec!(4.6))
            .and_then(|p| p.plus(Phase::L2, dec!(4.6)))
            .and_then(|p| p.plus(Phase::L3, dec!(4.6)))
            .unwrap();
        assert_eq!(
            PhaseApparentPower::single_phase(Phase::L1, Decimal::MAX).plus(Phase::L1, dec!(1)),
            None,
            "overflow is reported, not a panic"
        );
        assert_eq!(spread.unbalance_kva(), Some(dec!(0.0)));
        assert!(spread.within_limit(None));
    }

    #[test]
    fn a_symmetric_three_phase_device_is_never_an_unbalance() {
        for total in [dec!(3), dec!(11), dec!(30), dec!(300)] {
            let s = PhaseApparentPower::symmetric(total);
            assert_eq!(s.unbalance_kva(), Some(Decimal::ZERO), "{total} kVA");
        }
        let mixed = PhaseApparentPower::symmetric(dec!(30))
            .plus(Phase::L3, dec!(5))
            .unwrap();
        assert_eq!(mixed.unbalance_kva(), Some(dec!(5)));
        assert!(!mixed.within_limit(None));
    }

    #[test]
    fn the_limit_is_inclusive_and_overridable() {
        assert!(PhaseApparentPower::single_phase(Phase::L1, dec!(4.6)).within_limit(None));
        let over = PhaseApparentPower::single_phase(Phase::L1, dec!(4.7));
        assert!(!over.within_limit(None));
        assert!(over.within_limit(Some(dec!(5.0))));
    }

    #[test]
    fn unbalance_is_a_spread_not_a_phase() {
        for phase in Phase::ALL {
            let p = PhaseApparentPower::single_phase(phase, dec!(6));
            assert_eq!(p.unbalance_kva(), Some(dec!(6)), "{phase}");
        }
    }

    /// The rule counts apparent power: at cos φ = 0,9 a device draws 10 % more
    /// kVA than kW.
    #[test]
    fn apparent_power_is_not_active_power() {
        let by_kw = PhaseApparentPower::single_phase(Phase::L1, dec!(4.5));
        let by_kva = PhaseApparentPower::single_phase(Phase::L1, dec!(4.5) / dec!(0.9));
        assert!(by_kw.within_limit(None));
        assert!(!by_kva.within_limit(None));
    }
}
