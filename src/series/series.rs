//! [`Series`] — a validated, ordered run of [`MeterInterval`]s on one grid.
//!
//! [`Series::new`] checks once, so nothing downstream repeats it, that the
//! intervals are **sorted**, free of **duplicates** and **overlaps**, on the
//! **same channel** (OBIS code), and each exactly the bucket of the series'
//! [`Resolution`] cut on its [`DayBoundary`] — so a quarter-hour series holds
//! 92 slots on the spring-forward day and 100 on the autumn one, and a 25-hour
//! [`Day`](Resolution::Day) is one interval.
//!
//! Gaps are allowed. Use [`Series::billable_quarters`] when settlement
//! requires a reading for every electricity quarter in a requested window.
//!
//! ```rust
//! use metering::{DayBoundary, MeterInterval, QualityFlag, Resolution, Series};
//! use metering::dec;
//! use jiff::{SignedDuration, Timestamp};
//!
//! let start = "2026-06-01T00:00Z".parse::<Timestamp>()?;
//! let slots = (0..4).map(|i| {
//!     MeterInterval::quarter_hour(start + SignedDuration::from_mins(15 * i), dec!(1.5), QualityFlag::Measured)
//! });
//! let series = Series::new(
//!     Resolution::QUARTER_HOUR,
//!     DayBoundary::Strom,
//!     slots.collect::<Result<Vec<_>, _>>()?,
//! )?;
//! assert_eq!(series.billable_total(), Some(dec!(6.0)));
//! assert!(series.get(start).is_some());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::ids::obis::ObisCode;
use crate::series::interval::{Direction, MeterInterval, QualityFlag, Unit};
use crate::time::calendar::DayBoundary;
use crate::time::resolution::Resolution;

/// Why a [`Series`] could not be built. Every variant names the instant(s).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SeriesError {
    /// Two intervals start at the same instant.
    #[error("two intervals start at {from}")]
    Duplicate {
        /// The shared start.
        from: Timestamp,
    },
    /// An interval starts before the previous one ends.
    #[error("the interval starting {later} overlaps the one starting {earlier}")]
    Overlap {
        /// Start of the earlier interval.
        earlier: Timestamp,
        /// Start of the later, overlapping interval.
        later: Timestamp,
    },
    /// An interval is not the bucket of the series' resolution at its start.
    #[error(
        "interval [{from}, {to}) is not a bucket of the series' grid (expected [{expected_from}, {expected_to}))"
    )]
    Misaligned {
        /// The interval's start.
        from: Timestamp,
        /// The interval's end.
        to: Timestamp,
        /// Start of the bucket containing `from`.
        expected_from: Timestamp,
        /// End of the bucket containing `from`.
        expected_to: Timestamp,
    },
    /// An interval lies outside the calendar's supported years.
    #[error("interval starting {from} lies outside the supported calendar years")]
    OutOfRange {
        /// The interval's start.
        from: Timestamp,
    },
    /// An interval is on a different OBIS channel from the first.
    #[error("the interval starting {from} is on a different channel")]
    MixedChannels {
        /// The interval's start.
        from: Timestamp,
    },
}

/// Why a window could not supply a complete series of billable electricity quarters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum QuarterError {
    /// The requested end must follow the start.
    #[error("the quarter window must have positive duration, got [{from}, {to})")]
    InvalidWindow {
        /// Requested start.
        from: Timestamp,
        /// Requested end.
        to: Timestamp,
    },
    /// An endpoint lies off the quarter-hour grid or outside the supported calendar.
    #[error("{at} is not a supported Strom quarter boundary")]
    InvalidBoundary {
        /// Offending endpoint.
        at: Timestamp,
    },
    /// The source uses another resolution or market-day boundary.
    #[error("expected Strom quarters at {at}, got {resolution} on {boundary}")]
    WrongGrid {
        /// Start of the requested window.
        at: Timestamp,
        /// Declared resolution of the series.
        resolution: Resolution,
        /// Declared market-day boundary.
        boundary: DayBoundary,
    },
    /// A required quarter has no observation.
    #[error("missing electricity quarter at {at}")]
    Missing {
        /// Start of the missing quarter.
        at: Timestamp,
    },
    /// A required observation has a non-billable quality.
    #[error("electricity quarter at {at} has non-billable quality {quality}")]
    Unusable {
        /// Start of the unusable quarter.
        at: Timestamp,
        /// The observation's quality.
        quality: QualityFlag,
    },
    /// The named OBIS channel conflicts with the expected active-energy flow.
    #[error("{channel} cannot supply {expected} active energy at {at}")]
    WrongChannel {
        /// Start of the requested window.
        at: Timestamp,
        /// Direction needed for settlement.
        expected: Direction,
        /// OBIS channel carried by the series.
        channel: ObisCode,
    },
}

impl QuarterError {
    /// First affected instant, or the requested start for an invalid window.
    #[must_use]
    pub const fn at(&self) -> Timestamp {
        match *self {
            Self::InvalidWindow { from, .. } => from,
            Self::InvalidBoundary { at }
            | Self::WrongGrid { at, .. }
            | Self::WrongChannel { at, .. }
            | Self::Missing { at }
            | Self::Unusable { at, .. } => at,
        }
    }
}

/// A validated, ordered run of intervals on one grid and one channel — see
/// the [module docs](crate::series).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "RawSeries"))]
pub struct Series {
    resolution: Resolution,
    boundary: DayBoundary,
    intervals: Vec<MeterInterval>,
}

/// The unvalidated wire shape; deserialisation goes through [`Series::new`].
#[cfg(feature = "serde")]
#[derive(Deserialize)]
struct RawSeries {
    resolution: Resolution,
    boundary: DayBoundary,
    intervals: Vec<MeterInterval>,
}

#[cfg(feature = "serde")]
impl TryFrom<RawSeries> for Series {
    type Error = SeriesError;

    fn try_from(raw: RawSeries) -> Result<Self, Self::Error> {
        Self::new(raw.resolution, raw.boundary, raw.intervals)
    }
}

impl Series {
    /// Validate `intervals` as a series of `resolution` cut on `boundary`,
    /// sorting them by start.
    ///
    /// # Errors
    ///
    /// A [`SeriesError`] naming the first offending instant.
    pub fn new(
        resolution: Resolution,
        boundary: DayBoundary,
        mut intervals: Vec<MeterInterval>,
    ) -> Result<Self, SeriesError> {
        intervals.sort_by_key(MeterInterval::from);
        let channel = intervals.first().and_then(MeterInterval::obis);
        let mut previous: Option<&MeterInterval> = None;
        for iv in &intervals {
            if iv.obis() != channel {
                return Err(SeriesError::MixedChannels { from: iv.from() });
            }
            if let Some(prev) = previous {
                if prev.from() == iv.from() {
                    return Err(SeriesError::Duplicate { from: iv.from() });
                }
                if prev.to() > iv.from() {
                    return Err(SeriesError::Overlap {
                        earlier: prev.from(),
                        later: iv.from(),
                    });
                }
            }
            let bucket = boundary
                .bucket(iv.from(), resolution)
                .ok_or(SeriesError::OutOfRange { from: iv.from() })?;
            if bucket.range() != (iv.from(), iv.to()) {
                return Err(SeriesError::Misaligned {
                    from: iv.from(),
                    to: iv.to(),
                    expected_from: bucket.start(),
                    expected_to: bucket.end(),
                });
            }
            previous = Some(iv);
        }
        Ok(Self {
            resolution,
            boundary,
            intervals,
        })
    }

    /// The intervals, ascending.
    pub fn iter(&self) -> std::slice::Iter<'_, MeterInterval> {
        self.intervals.iter()
    }

    /// The intervals as a slice, ascending.
    #[must_use]
    pub fn as_slice(&self) -> &[MeterInterval] {
        &self.intervals
    }

    /// The intervals, ascending, by value.
    #[must_use]
    pub fn into_intervals(self) -> Vec<MeterInterval> {
        self.intervals
    }

    /// The number of intervals present (gaps not counted).
    #[must_use]
    pub fn len(&self) -> usize {
        self.intervals.len()
    }

    /// `true` when the series holds no interval.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.intervals.is_empty()
    }

    /// The grid.
    #[must_use]
    pub const fn resolution(&self) -> Resolution {
        self.resolution
    }

    /// The day boundary the grid is cut on.
    #[must_use]
    pub const fn boundary(&self) -> DayBoundary {
        self.boundary
    }

    /// The OBIS channel every interval shares, if they name one.
    #[must_use]
    pub fn channel(&self) -> Option<ObisCode> {
        self.intervals.first().and_then(MeterInterval::obis)
    }

    /// The unit of the channel, when it names one with a known unit.
    #[must_use]
    pub fn unit(&self) -> Option<Unit> {
        self.channel()?.unit()
    }

    /// The direction of the channel when it is an electricity Wirkarbeit
    /// Lastgang ([`ObisCode::lastgang_direction`]); `None` for any other
    /// channel and for a series that names none.
    #[must_use]
    pub fn lastgang_direction(&self) -> Option<Direction> {
        self.channel()?.lastgang_direction()
    }

    /// The interval starting at `from`, if present.
    #[must_use]
    pub fn get(&self, from: Timestamp) -> Option<&MeterInterval> {
        self.intervals
            .binary_search_by_key(&from, MeterInterval::from)
            .ok()
            .and_then(|i| self.intervals.get(i))
    }

    /// Borrow every [billable](QualityFlag::is_billable) Strom quarter in
    /// the half-open window `[from, to)`. Both ends must be quarter boundaries.
    /// Use [`Period::range`](crate::time::calendar::Period::range) for a Berlin day or month.
    /// The returned slice includes measured zeros and billable substitutes.
    ///
    /// # Errors
    ///
    /// [`QuarterError`] identifies an invalid window, an incompatible grid,
    /// or the earliest missing or unusable quarter within the window.
    pub fn billable_quarters(
        &self,
        window: (Timestamp, Timestamp),
    ) -> Result<&[MeterInterval], QuarterError> {
        self.checked_quarters(window, None)
    }

    /// The settlement path can also constrain the quantity and direction of a
    /// named channel. Unlabelled quantities are projected by the caller.
    pub(crate) fn checked_quarters(
        &self,
        (from, to): (Timestamp, Timestamp),
        direction: Option<Direction>,
    ) -> Result<&[MeterInterval], QuarterError> {
        if from >= to {
            return Err(QuarterError::InvalidWindow { from, to });
        }
        let quarter = |at| DayBoundary::Strom.bucket(at, Resolution::QUARTER_HOUR);
        if quarter(from).is_none_or(|slot| slot.start() != from) {
            return Err(QuarterError::InvalidBoundary { at: from });
        }
        // The exclusive end of the final supported day belongs to the next year.
        let last = to.checked_sub(SignedDuration::from_nanos(1)).ok();
        if last.and_then(quarter).is_none_or(|slot| slot.end() != to) {
            return Err(QuarterError::InvalidBoundary { at: to });
        }
        if self.resolution != Resolution::QUARTER_HOUR || self.boundary != DayBoundary::Strom {
            return Err(QuarterError::WrongGrid {
                at: from,
                resolution: self.resolution,
                boundary: self.boundary,
            });
        }

        if let (Some(expected), Some(channel)) = (direction, self.channel())
            && (channel.unit() != Some(Unit::KiloWattHour)
                || channel.direction() != Some(expected)
                || channel.is_fehlerregister())
        {
            return Err(QuarterError::WrongChannel {
                at: from,
                expected,
                channel,
            });
        }

        let start = self.intervals.partition_point(|iv| iv.from() < from);
        let tail = &self.intervals[start..];
        let end = tail.partition_point(|iv| iv.from() < to);
        let quarters = &tail[..end];
        let mut expected = from;
        for iv in quarters {
            if iv.from() != expected {
                return Err(QuarterError::Missing { at: expected });
            }
            if !iv.quality().is_billable() {
                return Err(QuarterError::Unusable {
                    at: expected,
                    quality: iv.quality(),
                });
            }
            expected = iv.to();
        }
        if expected != to {
            return Err(QuarterError::Missing { at: expected });
        }
        Ok(quarters)
    }

    /// The sum of the **billable** intervals
    /// ([`QualityFlag::is_billable`](crate::QualityFlag::is_billable)); `None`
    /// on overflow.
    #[must_use]
    pub fn billable_total(&self) -> Option<Decimal> {
        self.intervals
            .iter()
            .filter(|iv| iv.quality().is_billable())
            .try_fold(Decimal::ZERO, |sum, iv| sum.checked_add(iv.value()))
    }

    /// `[first start, last end)`, or `None` for an empty series.
    #[must_use]
    pub fn span(&self) -> Option<(Timestamp, Timestamp)> {
        Some((self.intervals.first()?.from(), self.intervals.last()?.to()))
    }
}

impl<'a> IntoIterator for &'a Series {
    type Item = &'a MeterInterval;
    type IntoIter = std::slice::Iter<'a, MeterInterval>;

    fn into_iter(self) -> Self::IntoIter {
        self.intervals.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dec;
    use crate::test_support::ts;
    use jiff::civil::date;

    fn qh(from: Timestamp) -> MeterInterval {
        MeterInterval::quarter_hour(from, dec!(1), QualityFlag::Measured).unwrap()
    }

    fn series(ivs: Vec<MeterInterval>) -> Result<Series, SeriesError> {
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, ivs)
    }

    /// Reported as an overlap before the misalignment it also is.
    #[test]
    fn rejects_an_overlap_naming_both_intervals() {
        let t = ts("2026-06-01T00:00Z");
        let inside = MeterInterval::new(
            t + SignedDuration::from_mins(5),
            t + SignedDuration::from_mins(20),
            dec!(1),
            QualityFlag::Measured,
        )
        .unwrap();
        assert_eq!(
            series(vec![qh(t), inside]),
            Err(SeriesError::Overlap {
                earlier: t,
                later: t + SignedDuration::from_mins(5),
            })
        );
    }

    #[test]
    fn rejects_an_interval_outside_the_supported_years() {
        let t = ts("9999-06-01T00:00Z");
        assert_eq!(
            series(vec![qh(t)]),
            Err(SeriesError::OutOfRange { from: t })
        );
    }

    #[test]
    fn sorts_and_allows_gaps() {
        let t = ts("2026-06-01T00:00Z");
        let s = series(vec![qh(t + SignedDuration::from_hours(1)), qh(t)]).unwrap();
        assert_eq!(s.as_slice()[0].from(), t);
        assert_eq!(s.len(), 2);
        assert_eq!(s.span(), Some((t, t + SignedDuration::from_mins(75))));
    }

    #[test]
    fn rejects_duplicates_overlaps_and_misalignment_with_the_instant() {
        let t = ts("2026-06-01T00:00Z");
        assert_eq!(
            series(vec![qh(t), qh(t)]),
            Err(SeriesError::Duplicate { from: t })
        );
        let odd = qh(t + SignedDuration::from_mins(5));
        assert!(matches!(
            series(vec![odd]),
            Err(SeriesError::Misaligned { from, .. }) if from == t + SignedDuration::from_mins(5)
        ));
        let hour = MeterInterval::hour(t, dec!(1), QualityFlag::Measured).unwrap();
        assert!(matches!(
            series(vec![hour]),
            Err(SeriesError::Misaligned { .. })
        ));
        let long = MeterInterval::new(
            t,
            t + SignedDuration::from_mins(30),
            dec!(1),
            QualityFlag::Measured,
        )
        .unwrap();
        let inner = qh(t + SignedDuration::from_mins(15));
        assert!(Series::new(Resolution::HALF_HOUR, DayBoundary::Strom, vec![long, inner]).is_err());
    }

    #[test]
    fn rejects_mixed_channels() {
        let t = ts("2026-06-01T00:00Z");
        let a = qh(t).with_obis(ObisCode::STROM_BEZUG_LASTGANG);
        let b =
            qh(t + SignedDuration::from_mins(15)).with_obis(ObisCode::STROM_EINSPEISUNG_LASTGANG);
        assert_eq!(
            series(vec![a.clone(), b]),
            Err(SeriesError::MixedChannels {
                from: t + SignedDuration::from_mins(15)
            })
        );
        let s = series(vec![a]).unwrap();
        assert_eq!(s.channel(), Some(ObisCode::STROM_BEZUG_LASTGANG));
        assert_eq!(s.unit(), Some(Unit::KiloWattHour));
    }

    #[test]
    fn the_lastgang_direction_comes_from_the_channel() {
        let t = ts("2026-06-01T00:00Z");
        let on = |code| series(vec![qh(t).with_obis(code)]).unwrap();
        assert_eq!(
            on(ObisCode::STROM_EINSPEISUNG_LASTGANG).lastgang_direction(),
            Some(Direction::Export)
        );
        let blind: ObisCode = "1-0:3.29.0".parse().unwrap();
        assert_eq!(on(blind).lastgang_direction(), None);
        assert_eq!(
            series(vec![qh(t)]).unwrap().lastgang_direction(),
            None,
            "no channel"
        );
    }

    #[test]
    fn a_long_day_is_one_daily_interval() {
        let day = DayBoundary::Strom.day(date(2026, 10, 25)).unwrap();
        let iv =
            MeterInterval::new(day.start(), day.end(), dec!(24), QualityFlag::Measured).unwrap();
        let s = Series::new(Resolution::Day, DayBoundary::Strom, vec![iv]).unwrap();
        assert_eq!(s.len(), 1);
        // The same span is not a Gastag.
        assert!(Series::new(Resolution::Day, DayBoundary::Gas, s.into_intervals()).is_err());
    }

    #[test]
    fn billable_total_excludes_faulty_values() {
        let t = ts("2026-06-01T00:00Z");
        let s = series(vec![
            qh(t),
            qh(t + SignedDuration::from_mins(15)).with_quality(QualityFlag::Faulty),
        ])
        .unwrap();
        assert_eq!(s.billable_total(), Some(dec!(1)));
        assert_eq!(
            s.get(t + SignedDuration::from_mins(15))
                .map(MeterInterval::quality),
            Some(QualityFlag::Faulty)
        );
        assert!(s.get(t + SignedDuration::from_mins(30)).is_none());
    }

    #[test]
    fn billable_quarters_reports_first_missing_including_head_and_tail() {
        let start = ts("2026-06-01T00:00Z");
        let step = SignedDuration::from_mins(15);
        let window = (start, start + 3 * step);
        for present in [vec![], vec![1, 2], vec![0, 2], vec![0, 1]] {
            let first_missing = (0..3).find(|n| !present.contains(n)).unwrap();
            let observations = present.into_iter().map(|n| qh(start + n * step)).collect();
            let input = series(observations).unwrap();
            let at = start + first_missing * step;
            let error = input.billable_quarters(window).unwrap_err();
            assert_eq!(error, QuarterError::Missing { at });
            assert_eq!(error.at(), at);
        }
    }

    #[test]
    fn billable_quarters_preserves_zeros_and_substitutes_and_clips_history() {
        let start = ts("2026-06-01T00:00Z");
        let step = SignedDuration::from_mins(15);
        for quality in [QualityFlag::Unknown, QualityFlag::Faulty] {
            let observations = vec![
                qh(start - step).with_quality(quality),
                MeterInterval::quarter_hour(start, Decimal::ZERO, QualityFlag::Measured).unwrap(),
                qh(start + step).with_quality(QualityFlag::Substituted),
                qh(start + 2 * step).with_quality(quality),
            ];
            let input = series(observations).unwrap();
            let quarters = input.billable_quarters((start, start + 2 * step)).unwrap();
            assert_eq!(quarters, &input.as_slice()[1..3]);
            let at = start + 2 * step;
            assert_eq!(
                input.billable_quarters((start, start + 4 * step)),
                Err(QuarterError::Unusable { at, quality })
            );
        }
    }

    #[test]
    fn billable_quarters_requires_a_positive_aligned_window_on_the_strom_grid() {
        let start = ts("2026-06-01T00:00Z");
        let step = SignedDuration::from_mins(15);
        let quarters = series(vec![qh(start)]).unwrap();
        for to in [start, start - step] {
            assert_eq!(
                quarters.billable_quarters((start, to)),
                Err(QuarterError::InvalidWindow { from: start, to })
            );
        }
        for (from, to, at) in [
            (
                start + SignedDuration::from_nanos(1),
                start + step,
                start + SignedDuration::from_nanos(1),
            ),
            (
                start,
                start + step + SignedDuration::from_nanos(1),
                start + step + SignedDuration::from_nanos(1),
            ),
        ] {
            assert_eq!(
                quarters.billable_quarters((from, to)),
                Err(QuarterError::InvalidBoundary { at })
            );
        }
        for (resolution, boundary, observation) in [
            (
                Resolution::Hour,
                DayBoundary::Strom,
                MeterInterval::hour(start, dec!(1), QualityFlag::Measured).unwrap(),
            ),
            (Resolution::QUARTER_HOUR, DayBoundary::Gas, qh(start)),
        ] {
            let input = Series::new(resolution, boundary, vec![observation]).unwrap();
            assert_eq!(
                input.billable_quarters((start, start + step)),
                Err(QuarterError::WrongGrid {
                    at: start,
                    resolution,
                    boundary
                })
            );
        }
    }

    #[test]
    fn billable_quarters_follows_elapsed_time_across_both_berlin_transitions() {
        let step = SignedDuration::from_mins(15);
        for (date, count) in [(date(2026, 3, 29), 92), (date(2026, 10, 25), 100)] {
            let day = DayBoundary::Strom.day(date).unwrap();
            let input = series((0..count).map(|n| qh(day.start() + n * step)).collect()).unwrap();
            assert_eq!(
                input.billable_quarters(day.range()).unwrap().len(),
                count as usize
            );
        }
    }

    #[test]
    fn billable_quarters_accepts_the_exclusive_end_of_the_last_supported_day() {
        let last = DayBoundary::Strom.day(date(9998, 12, 31)).unwrap();
        let from = last.end() - SignedDuration::from_mins(15);
        let input = series(vec![qh(from)]).unwrap();
        assert_eq!(
            input.billable_quarters((from, last.end())).unwrap(),
            input.as_slice()
        );
        let beyond = last.end() + SignedDuration::from_mins(15);
        assert_eq!(
            input.billable_quarters((from, beyond)),
            Err(QuarterError::InvalidBoundary { at: beyond })
        );
        let extreme = Timestamp::MAX;
        assert_eq!(
            input.billable_quarters((from, extreme)),
            Err(QuarterError::InvalidBoundary { at: extreme })
        );
    }
}
