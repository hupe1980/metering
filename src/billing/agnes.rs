//! AgNes — the Netzentgelt quantities that follow StromNEV from
//! [`AGNES_FROM`] on.
//!
//! Source: BNetzA Festlegung *Allgemeine Netzentgeltsystematik Strom*
//! (GBK-25-01-1#3, 22.12.2026). An Entnahmestelle above Niederspannung, or in
//! Niederspannung with more than [`SCHWELLE_KWH`] a year, books a capacity for
//! the calendar year and pays three prices on three quantities:
//!
//! | Price | Quantity | Tenorziffer |
//! |---|---|---|
//! | Kapazitätspreis | the Bestellkapazität in kW, at least [`mindestbestellkapazitaet`] | 8.5 |
//! | AP1 | energy taken within it, [`CapacitySplit::within`] | 8.6 S. 3 |
//! | AP2 | energy taken above it, [`CapacitySplit::above`] | 8.6 S. 4 |
//!
//! Below the threshold a Grundpreis and one Arbeitspreis apply (Tz. 8.2); the
//! quantity is [`aggregate`](crate::billing::aggregation::aggregate)'s
//! Arbeitsmenge.
//!
//! Two kinds of point book nothing and pay AP2 on every kWh, which is
//! [`split_at_capacity`] at zero, with no least booking: a storage coupled with
//! a generation plant, where besides the storage only the plant's own operation
//! draws (Tz. 8.7), and, where the Netznutzer waives the booking, shore power
//! for seagoing ships above the MS/NS transformation that can be interrupted
//! within 15 minutes (Tz. 8.8).
//!
//! The caller knows what no series shows: the Netzebene, and whether a point
//! in Niederspannung had a registrierende Leistungsmessung before 2029, which
//! Tz. 17.10 bills as if above the threshold. A new point that booked nothing
//! has the highest load of its first Abrechnungsmonat as its Bestellkapazität
//! (Tz. 8.5 S. 8): the
//! [`spitzenleistung_kw`](crate::billing::aggregation::BillingPeriod::spitzenleistung_kw)
//! of that month. The capacity a Netzbetreiber derives for an existing point
//! that booked nothing (S. 5) is its own judgement and no function here.

use jiff::civil::{Date, date};
use rust_decimal::Decimal;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::dec;
use crate::decimal::exact;
use crate::ids::obis::ObisCode;
use crate::series::Series;
use crate::series::interval::Direction;
use crate::time::calendar::Period;
use crate::time::resolution::Resolution;
use crate::vee::validation::{Coverage, coverage};

/// The first day billed under AgNes (Tz. 1.2): **1 January 2029**, the day
/// after [`STROMNEV_AUSSERKRAFT`](crate::billing::aggregation::STROMNEV_AUSSERKRAFT).
/// No function gates on this date.
pub const AGNES_FROM: Date = date(2029, 1, 1);

/// The yearly Entnahme in Niederspannung that separates Tz. 8.2 from Tz. 8.5
/// and 8.6: **100 000 kWh**.
pub const SCHWELLE_KWH: Decimal = dec!(100_000);

/// The least a booking may be, as a share of the previous year's
/// Jahreshöchstlast (Tz. 8.5 S. 3): **15 %**.
pub const MINDESTANTEIL: Decimal = dec!(0.15);

/// `true` when a yearly Entnahme in Niederspannung is billed on capacity:
/// *"über 100.000 Kilowattstunden"*.
///
/// For a point changing over, the last complete Abrechnungsjahr decides
/// (Tz. 8.5 S. 9). Once changed it stays (S. 10) until [`may_return_below_threshold`].
#[must_use]
pub fn exceeds_threshold(jahresentnahme_kwh: Decimal) -> bool {
    jahresentnahme_kwh > SCHWELLE_KWH
}

/// `true` when the Netznutzer may ask to go back to Tz. 8.2: *"drei Jahre in
/// Folge unter 100.000 kWh"* (Tz. 8.5 S. 11).
///
/// Exactly 100 000 kWh is neither above nor below: it keeps a point where it
/// is.
///
/// ```rust
/// use metering::billing::agnes::{may_return_below_threshold, exceeds_threshold};
/// use metering::dec;
///
/// assert!(!exceeds_threshold(dec!(100000)));
/// assert!(!may_return_below_threshold([dec!(90000), dec!(100000), dec!(90000)]));
/// assert!(may_return_below_threshold([dec!(90000), dec!(99999.9), dec!(90000)]));
/// ```
#[must_use]
pub fn may_return_below_threshold(letzte_drei_jahre_kwh: [Decimal; 3]) -> bool {
    letzte_drei_jahre_kwh.iter().all(|kwh| *kwh < SCHWELLE_KWH)
}

/// The smallest Bestellkapazität in kW: *"mindestens 15 Prozent der
/// individuellen Jahreshöchstlast der Entnahmestelle in dem der Bestellung
/// vorausgegangenen Jahr"* (Tz. 8.5 S. 3).
///
/// Unrounded: the Festlegung states no step. `None` when the product is no
/// exact `Decimal`.
///
/// ```rust
/// use metering::billing::agnes::mindestbestellkapazitaet;
/// use metering::dec;
///
/// assert_eq!(mindestbestellkapazitaet(dec!(412.4)), Some(dec!(61.86)));
/// ```
#[must_use]
pub fn mindestbestellkapazitaet(jahreshoechstlast_kw: Decimal) -> Option<Decimal> {
    exact::product(jahreshoechstlast_kw, MINDESTANTEIL)
}

/// Why [`split_at_capacity`] has no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AgnesError {
    /// The split is defined on the load of each quarter-hour (Tz. 8.6 S. 5).
    #[error("the split needs quarter-hours, not {0}")]
    Resolution(Resolution),
    /// The channel does not count energy drawn from the grid.
    #[error("{0} does not count energy drawn from the grid in kWh")]
    Channel(ObisCode),
    /// A capacity below zero.
    #[error("a Bestellkapazität of {0} kW is negative")]
    NegativeCapacity(Decimal),
    /// A figure leaves the `Decimal` range.
    #[error("the energy leaves the decimal range")]
    Overflow,
}

/// The energy of a period, split at the Bestellkapazität.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct CapacitySplit {
    /// The period split.
    pub period: Period,
    /// kWh taken within the Bestellkapazität, priced at AP1.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub within: Decimal,
    /// kWh taken above it, priced at AP2.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub above: Decimal,
    /// Quarter-hours whose load exceeded the Bestellkapazität.
    pub exceeded_count: usize,
    /// Intervals inside the period that contributed.
    pub billable_count: usize,
    /// Intervals inside the period excluded as non-billable.
    pub excluded_count: usize,
    /// Intervals not wholly inside the period, ignored.
    pub outside_count: usize,
    /// Billable intervals against the period.
    pub coverage: Coverage,
}

/// Split the billable energy of `period` at a Bestellkapazität in kW.
///
/// *"Bei der Zuordnung der elektrischen Arbeit zu AP1 und AP2 ist die
/// Entnahmelast der jeweiligen Viertelstunde maßgeblich"* (Tz. 8.6 S. 5): each
/// quarter-hour is split on its own, so a quiet night never makes up for a
/// midday peak. `within + above` is the Arbeitsmenge.
///
/// ```rust
/// use metering::prelude::*;
/// use metering::billing::agnes::split_at_capacity;
///
/// let day = DayBoundary::Strom.day(date(2029, 1, 15)).unwrap();
/// // 40 kW all day, 100 kW for one hour, against 60 kW booked.
/// let slots = day
///     .intervals(Resolution::QUARTER_HOUR)
///     .enumerate()
///     .map(|(i, slot)| {
///         let kwh = if (48..52).contains(&i) { dec!(25) } else { dec!(10) };
///         MeterInterval::quarter_hour(slot.start(), kwh, QualityFlag::Measured)
///     })
///     .collect::<Result<Vec<_>, _>>()?;
/// let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
///
/// let split = split_at_capacity(&series, day, dec!(60))?;
/// assert_eq!(split.above, dec!(40)); // 4 × (25 − 15) kWh
/// assert_eq!(split.within, dec!(980));
/// assert_eq!(split.exceeded_count, 4);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// [`AgnesError`] for another grid than the quarter-hour, a channel that is
/// not active energy drawn from the grid, a negative capacity, or a figure out
/// of range.
pub fn split_at_capacity(
    series: &Series,
    period: Period,
    bestellkapazitaet_kw: Decimal,
) -> Result<CapacitySplit, AgnesError> {
    if series.resolution() != Resolution::QUARTER_HOUR {
        return Err(AgnesError::Resolution(series.resolution()));
    }
    if let Some(channel) = series.channel()
        && !channel.is_active_energy(Direction::Import)
    {
        return Err(AgnesError::Channel(channel));
    }
    if bestellkapazitaet_kw < Decimal::ZERO {
        return Err(AgnesError::NegativeCapacity(bestellkapazitaet_kw));
    }
    let line = exact::product(bestellkapazitaet_kw, dec!(0.25)).ok_or(AgnesError::Overflow)?;
    let inside = |from, to| period.start() <= from && to <= period.end();
    let mut out = CapacitySplit {
        period,
        within: Decimal::ZERO,
        above: Decimal::ZERO,
        exceeded_count: 0,
        billable_count: 0,
        excluded_count: 0,
        outside_count: 0,
        coverage: coverage(series, &period, |iv| {
            iv.quality().is_billable() && inside(iv.from(), iv.to())
        }),
    };
    let (mut within, mut above) = (exact::Sum::default(), exact::Sum::default());
    for iv in series {
        if !inside(iv.from(), iv.to()) {
            out.outside_count += 1;
        } else if !iv.quality().is_billable() {
            out.excluded_count += 1;
        } else {
            out.billable_count += 1;
            if iv.value() > line {
                out.exceeded_count += 1;
                within.add(line);
                above.add(iv.value());
                above.add(-line);
            } else {
                within.add(iv.value());
            }
        }
    }
    out.within = within.get().ok_or(AgnesError::Overflow)?;
    out.above = above.get().ok_or(AgnesError::Overflow)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::billing::aggregation::{STROMNEV_AUSSERKRAFT, aggregate};
    use crate::series::interval::{MeterInterval, QualityFlag};
    use crate::time::calendar::DayBoundary;
    use proptest::prelude::*;

    fn day() -> Period {
        DayBoundary::Strom.day(date(2029, 1, 15)).unwrap()
    }

    fn series(code: Option<&str>, values: &[(Decimal, QualityFlag)]) -> Series {
        let slots = day()
            .intervals(Resolution::QUARTER_HOUR)
            .zip(values)
            .map(|(slot, (v, q))| {
                let iv = MeterInterval::quarter_hour(slot.start(), *v, *q).unwrap();
                match code {
                    Some(code) => iv.with_obis(code.parse().unwrap()),
                    None => iv,
                }
            })
            .collect::<Vec<_>>();
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap()
    }

    const M: QualityFlag = QualityFlag::Measured;

    #[test]
    fn agnes_starts_the_day_after_stromnev_ends() {
        assert_eq!(STROMNEV_AUSSERKRAFT.tomorrow().unwrap(), AGNES_FROM);
    }

    /// 100 kWh in one slot and nothing in the next is not 50 kWh in each.
    #[test]
    fn each_quarter_hour_is_split_on_its_own() {
        let s = series(None, &[(dec!(100), M), (dec!(0), M)]);
        let split = split_at_capacity(&s, day(), dec!(200)).unwrap();
        assert_eq!((split.within, split.above), (dec!(50), dec!(50)));
        assert_eq!(split.exceeded_count, 1);
    }

    /// Tz. 8.7 and 8.8: without a booking every kWh is AP2.
    #[test]
    fn without_a_booking_everything_is_above() {
        let s = series(None, &[(dec!(15), M), (dec!(0), M)]);
        let split = split_at_capacity(&s, day(), Decimal::ZERO).unwrap();
        assert_eq!((split.within, split.above), (dec!(0), dec!(15)));
    }

    /// A load of exactly the Bestellkapazität lies within it.
    #[test]
    fn the_capacity_itself_is_within() {
        let s = series(Some("1-0:1.29.0"), &[(dec!(15), M), (dec!(15.001), M)]);
        let split = split_at_capacity(&s, day(), dec!(60)).unwrap();
        assert_eq!((split.within, split.above), (dec!(30), dec!(0.001)));
        assert_eq!(split.exceeded_count, 1);
    }

    #[test]
    fn what_does_not_count_is_counted_apart() {
        let s = series(None, &[(dec!(1), M), (dec!(9), QualityFlag::Faulty)]);
        let split = split_at_capacity(&s, day(), dec!(8)).unwrap();
        assert_eq!((split.within, split.above), (dec!(1), dec!(0)));
        assert_eq!((split.billable_count, split.excluded_count), (1, 1));
        let next = DayBoundary::Strom.day(date(2029, 1, 16)).unwrap();
        let split = split_at_capacity(&s, next, dec!(8)).unwrap();
        assert_eq!((split.billable_count, split.outside_count), (0, 2));
    }

    #[test]
    fn what_the_festlegung_does_not_define_is_refused() {
        let export = series(Some("1-0:2.29.0"), &[(dec!(1), M)]);
        assert_eq!(
            split_at_capacity(&export, day(), dec!(8)),
            Err(AgnesError::Channel("1-0:2.29.0".parse().unwrap()))
        );
        let s = series(None, &[(dec!(1), M)]);
        assert_eq!(
            split_at_capacity(&s, day(), dec!(-1)),
            Err(AgnesError::NegativeCapacity(dec!(-1)))
        );
        let hour = Series::new(Resolution::Hour, DayBoundary::Strom, Vec::new()).unwrap();
        assert_eq!(
            split_at_capacity(&hour, day(), dec!(8)),
            Err(AgnesError::Resolution(Resolution::Hour))
        );
        let huge = series(None, &[(Decimal::MAX, M), (Decimal::MAX, M)]);
        assert_eq!(
            split_at_capacity(&huge, day(), Decimal::ZERO),
            Err(AgnesError::Overflow)
        );
    }

    #[test]
    fn the_threshold_is_strict_on_both_sides() {
        assert!(!exceeds_threshold(SCHWELLE_KWH));
        assert!(exceeds_threshold(dec!(100000.001)));
        assert!(!may_return_below_threshold([
            dec!(1),
            dec!(1),
            SCHWELLE_KWH
        ]));
        assert!(!may_return_below_threshold([
            SCHWELLE_KWH,
            dec!(1),
            dec!(1)
        ]));
        assert!(may_return_below_threshold([
            dec!(1),
            dec!(1),
            dec!(99999.999)
        ]));
    }

    proptest! {
        /// The split neither makes nor loses energy, whatever the booking.
        #[test]
        fn the_two_parts_are_the_arbeitsmenge(
            values in prop::collection::vec(0i64..200_000, 1..96),
            kw in 0i64..800_000,
        ) {
            let values: Vec<_> = values.iter().map(|v| (Decimal::new(*v, 3), M)).collect();
            let s = series(None, &values);
            let split = split_at_capacity(&s, day(), Decimal::new(kw, 3)).unwrap();
            let total = aggregate(&s, day()).unwrap();
            prop_assert_eq!(split.within + split.above, total.arbeitsmenge);
            prop_assert_eq!(split.coverage, total.coverage);
        }
    }
}
