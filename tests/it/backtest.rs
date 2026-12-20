//! The substitution backtest: hidden measured values against what a policy fills.

use metering::prelude::*;
use metering::time::holiday::Bundesland;
use metering::vee::substitute::{
    BacktestError, Method, RefusalReason, SubstitutionReason, backtest,
};

fn june(value: impl Fn(usize) -> Decimal) -> (Series, Rules) {
    let month = DayBoundary::Strom.month(2026, 6).unwrap();
    let slots = month
        .intervals(Resolution::QUARTER_HOUR)
        .enumerate()
        .map(|(i, slot)| MeterInterval::quarter_hour(slot.start(), value(i), QualityFlag::Measured))
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();
    let rules = Rules::strom(month, "2026-07-01T00:00Z".parse().unwrap(), None);
    (series, rules)
}

fn policy() -> Policy {
    Policy::metering_code(
        Sparte::Strom,
        Bundesland::Be,
        SubstitutionReason::CommunicationFailure,
    )
}

fn span(series: &Series, slot: usize, quarters: usize) -> (Timestamp, Timestamp) {
    let s = series.as_slice();
    (s[slot].from(), s[slot + quarters - 1].to())
}

/// A household-like day: a night base, a morning and an evening peak, in Wh.
fn household(i: usize) -> Decimal {
    let q = i % 96;
    let base = 60 + (q * 7) % 11;
    let peak = match q {
        28..=36 => 120,
        72..=88 => 200,
        _ => 0,
    };
    Decimal::from(base + peak) / Decimal::from(1000)
}

#[test]
fn interpolation_recovers_a_straight_line_exactly() {
    let (series, rules) = june(Decimal::from);
    let result = backtest(
        &series,
        &rules,
        &policy(),
        &[span(&series, 10 * 96 + 40, 8)],
    )
    .unwrap();
    assert_eq!(result[0].methods, [Method::Interpolation]);
    assert_eq!(result[0].error(), Some(Decimal::ZERO));
    assert_eq!(result[0].max_slot_error, Some(Decimal::ZERO));
    assert_eq!(
        result[0].hidden,
        (10 * 96 + 40..10 * 96 + 48).map(Decimal::from).sum()
    );
}

#[test]
fn the_vergleichswert_recovers_a_series_that_repeats_daily_exactly() {
    let (series, rules) = june(household);
    let only_vergleichswert = policy().short(SignedDuration::ZERO);
    // A whole Wednesday, 17 June 2026: the three workdays before it are its references.
    let day = span(&series, 16 * 96, 96);
    let result = backtest(&series, &rules, &only_vergleichswert, &[day]).unwrap();
    assert_eq!(result[0].methods, [Method::Vergleichswert]);
    assert_eq!(result[0].error(), Some(Decimal::ZERO));
    assert_eq!(result[0].max_slot_error, Some(Decimal::ZERO));
}

#[test]
fn two_policies_on_the_same_spans_compare_the_methods() {
    let (series, rules) = june(household);
    // Each span covers the start of the evening peak, where a straight line is wrong.
    let spans: Vec<_> = (8..=12).map(|d| span(&series, d * 96 + 70, 8)).collect();
    let interpolated = backtest(&series, &rules, &policy(), &spans).unwrap();
    let compared = backtest(
        &series,
        &rules,
        &policy().short(SignedDuration::ZERO),
        &spans,
    )
    .unwrap();
    for (a, b) in interpolated.iter().zip(&compared) {
        assert_eq!(a.hidden, b.hidden);
        assert_eq!(a.methods, [Method::Interpolation]);
        assert_eq!(b.methods, [Method::Vergleichswert]);
        assert!(a.error().unwrap().abs() > Decimal::ZERO);
        assert_eq!(b.error(), Some(Decimal::ZERO));
        assert!(a.max_slot_error.unwrap() > b.max_slot_error.unwrap());
    }
}

#[test]
fn a_span_without_history_is_reported_as_refused() {
    let (series, rules) = june(household);
    let first_day = span(&series, 0, 96);
    let result = backtest(&series, &rules, &policy(), &[first_day]).unwrap();
    assert_eq!(result[0].refusal, Some(RefusalReason::NoComparableHistory));
    assert_eq!(result[0].filled, None);
    assert_eq!(result[0].error(), None);
    assert_eq!(result[0].max_slot_error, None);
}

#[test]
fn spans_without_measured_truth_are_refused() {
    let (series, rules) = june(household);
    let (from, to) = span(&series, 500, 4);
    let p = policy();
    assert_eq!(
        backtest(
            &series,
            &rules,
            &p,
            &[(from, to + SignedDuration::from_mins(1))]
        ),
        Err(BacktestError::OffGrid {
            from,
            to: to + SignedDuration::from_mins(1)
        })
    );
    assert_eq!(
        backtest(&series, &rules, &p, &[(from, from)]),
        Err(BacktestError::OffGrid { from, to: from })
    );
    let later = span(&series, 502, 4);
    assert_eq!(
        backtest(&series, &rules, &p, &[(from, to), later]),
        Err(BacktestError::Overlap(later.0))
    );

    // A missing slot, and an estimated one, have nothing to compare with.
    let mut intervals = series.clone().into_intervals();
    let missing = intervals.remove(501).from();
    let estimated = intervals[600].from();
    intervals[600] = intervals[600].clone().with_quality(QualityFlag::Estimated);
    let holed = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, intervals).unwrap();
    assert_eq!(
        backtest(&holed, &rules, &p, &[(from, to)]),
        Err(BacktestError::Unknown(missing))
    );
    let around = (estimated, estimated + SignedDuration::from_mins(15));
    assert_eq!(
        backtest(&holed, &rules, &p, &[around]),
        Err(BacktestError::Unknown(estimated))
    );
}
