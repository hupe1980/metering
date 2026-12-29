//! The Strom chain of the VDE FNN Hinweis for the Messwertverarbeiter: one test
//! per procedure the chain forms, each at the boundary that selects it.

use metering::prelude::*;
use metering::vee::substitute::{
    DeviceState, Fristenkalender, Method, Procedure, Substitute, SubstitutionReason,
};

const REASON: SubstitutionReason = SubstitutionReason::CommunicationFailure;

/// A value that names its day and slot, so a copy shows where it came from.
fn tagged(day: Date, i: usize) -> Decimal {
    Decimal::from(i64::from(day.day()) * 1000 + i as i64) / Decimal::from(1000)
}

/// `days` Berlin days from `first`, a slot left out where `value` says `None`.
fn series(
    first: Date,
    days: i64,
    obis: Option<ObisCode>,
    value: impl Fn(Date, usize) -> Option<(Decimal, QualityFlag)>,
) -> Series {
    let mut out = Vec::new();
    for d in 0..days {
        let day = first.checked_add(jiff::Span::new().days(d)).unwrap();
        let period = DayBoundary::Strom.day(day).unwrap();
        for (i, slot) in period.intervals(Resolution::QUARTER_HOUR).enumerate() {
            if let Some((v, q)) = value(day, i) {
                let iv = MeterInterval::quarter_hour(slot.start(), v, q).unwrap();
                out.push(match obis {
                    Some(o) => iv.with_obis(o),
                    None => iv,
                });
            }
        }
    }
    Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, out).unwrap()
}

fn measured(v: Decimal) -> Option<(Decimal, QualityFlag)> {
    Some((v, QualityFlag::Measured))
}

/// Fill over the Berlin days the series spans.
fn fill(s: &Series, policy: &Policy) -> Filled {
    let (from, to) = s.span().unwrap();
    let first = DayBoundary::Strom.day_of(from).unwrap();
    let last = DayBoundary::Strom
        .day_of(to - SignedDuration::from_nanos(1))
        .unwrap();
    fill_over(s, DayBoundary::Strom.days(first, last).unwrap(), policy)
}

fn fill_over(s: &Series, period: Period, policy: &Policy) -> Filled {
    let rules = Rules::strom(period, "2028-01-01T00:00Z".parse().unwrap(), None)
        .without_spike()
        .without_stale();
    substitute(s, &validate(s, &rules), policy).unwrap()
}

fn strom() -> Policy {
    Policy::strom(Fristenkalender::default(), REASON)
}

fn procedures(f: &Filled) -> Vec<Procedure> {
    let mut p: Vec<Procedure> = f.substitutes.iter().filter_map(|s| s.procedure).collect();
    p.dedup();
    p
}

fn on_day(f: &Filled, day: Date) -> Decimal {
    let period = DayBoundary::Strom.day(day).unwrap();
    f.series
        .iter()
        .filter(|iv| period.start() <= iv.from() && iv.to() <= period.end())
        .map(MeterInterval::value)
        .sum()
}

fn day_of(s: &Substitute) -> Date {
    DayBoundary::Strom.day_of(s.from).unwrap()
}

#[test]
fn seven_quarter_hours_are_interpolated_and_eight_are_not() {
    let first = date(2026, 6, 1);
    for (missing, expected) in [
        (7, Procedure::Interpolation),
        (8, Procedure::DailyAverageBefore),
    ] {
        let s = series(first, 14, None, |d, i| {
            (d != date(2026, 6, 12) || !(40..40 + missing).contains(&i))
                .then(|| (tagged(d, i), QualityFlag::Measured))
        });
        let f = fill(&s, &strom());
        assert_eq!(procedures(&f), [expected], "{missing} missing");
        assert_eq!(f.substitutes.len(), missing);
        assert_eq!(f.substitutes[0].method, expected.method());
    }
}

#[test]
fn a_whole_lastgang_day_is_the_same_weekday_of_the_week_before_or_after() {
    let gap = date(2026, 6, 10);
    let build = |also: Option<Date>| {
        series(date(2026, 6, 1), 18, None, move |d, i| {
            (d != gap && Some(d) != also).then(|| (tagged(d, i), QualityFlag::Measured))
        })
    };
    let f = fill(&build(None), &strom());
    assert_eq!(procedures(&f), [Procedure::PreviousWeek]);
    assert_eq!(f.substitutes[5].value, tagged(date(2026, 6, 3), 5));
    assert_eq!(f.substitutes[0].method, Method::Vergleichswert);

    // A week before also missing: the week after.
    let f = fill(&build(Some(date(2026, 6, 3))), &strom());
    let on_gap: Vec<&Substitute> = f.substitutes.iter().filter(|s| day_of(s) == gap).collect();
    assert!(
        on_gap
            .iter()
            .all(|s| s.procedure == Some(Procedure::NextWeek))
    );
    assert_eq!(on_gap[5].value, tagged(date(2026, 6, 17), 5));

    // The week before a Fristenkalender holiday: the week after.
    let holiday = Policy::strom(Fristenkalender::new([date(2026, 6, 3)]), REASON);
    assert_eq!(
        procedures(&fill(&build(None), &holiday)),
        [Procedure::NextWeek]
    );

    // The missing day itself a holiday: neither week applies, nor a weekday of
    // other holiday status up to 4 weeks back — no shape, no forecast, zero.
    let holiday = Policy::strom(Fristenkalender::new([gap]), REASON);
    assert_eq!(procedures(&fill(&build(None), &holiday)), [Procedure::Zero]);
}

#[test]
fn a_reference_day_must_hold_only_msb_values() {
    let gap = date(2026, 6, 10);
    let s = series(date(2026, 6, 1), 18, None, |d, i| {
        if d == gap {
            None
        } else if d == date(2026, 6, 3) && i == 50 {
            Some((tagged(d, i), QualityFlag::Substituted))
        } else {
            measured(tagged(d, i))
        }
    });
    assert_eq!(procedures(&fill(&s, &strom())), [Procedure::NextWeek]);

    // The week before gesperrt: no reference either.
    let p = DayBoundary::Strom.day(date(2026, 6, 3)).unwrap();
    let s = series(date(2026, 6, 1), 18, None, |d, i| {
        (d != gap).then(|| (tagged(d, i), QualityFlag::Measured))
    });
    let policy = strom()
        .state(p.start(), p.end(), DeviceState::Blocked)
        .unwrap();
    assert_eq!(procedures(&fill(&s, &policy)), [Procedure::NextWeek]);
}

#[test]
fn a_whole_einspeisegang_day_is_the_day_before_or_after() {
    let gap = date(2026, 6, 10);
    let build = |also: Option<Date>| {
        series(
            date(2026, 6, 1),
            14,
            Some(ObisCode::STROM_EINSPEISUNG_LASTGANG),
            // `also` loses one slot: no longer a day of MSB values only.
            move |d, i| {
                (d != gap && (Some(d) != also || i != 50))
                    .then(|| (tagged(d, i), QualityFlag::Measured))
            },
        )
    };
    let f = fill(&build(None), &strom());
    assert_eq!(procedures(&f), [Procedure::PreviousDay]);
    assert_eq!(f.substitutes[7].value, tagged(date(2026, 6, 9), 7));

    let f = fill(&build(Some(date(2026, 6, 9))), &strom());
    let on_gap: Vec<&Substitute> = f.substitutes.iter().filter(|s| day_of(s) == gap).collect();
    assert!(
        on_gap
            .iter()
            .all(|s| s.procedure == Some(Procedure::NextDay))
    );
}

#[test]
fn a_long_gap_brings_the_day_to_the_daily_average() {
    let gap = date(2026, 6, 12);
    let flat = |d: Date, i: usize| -> Decimal {
        // Every complete day sums to 24 + the day of month / 10.
        Decimal::from(250) / Decimal::from(1000)
            + Decimal::from(d.day()) / Decimal::from(9600)
            + Decimal::from(i % 2) / Decimal::from(1000)
            - Decimal::from(1) / Decimal::from(2000)
    };
    let s = series(date(2026, 6, 1), 14, None, |d, i| {
        (d != gap || !(30..61).contains(&i)).then(|| (flat(d, i), QualityFlag::Measured))
    });
    let f = fill(&s, &strom());
    assert_eq!(procedures(&f), [Procedure::DailyAverageBefore]);
    assert!(f.substitutes.iter().all(|s| s.scaled));
    // The average of 1–11 June, at the substitute precision.
    let average: Decimal = (1..=11)
        .map(|d| (0..96).map(|i| flat(date(2026, 6, d), i)).sum::<Decimal>())
        .sum::<Decimal>()
        / Decimal::from(11);
    assert_eq!(on_day(&f, gap), average.round_dp(6));
    // Shaped like the same weekday a week before.
    assert_eq!(
        DayBoundary::Strom.day_of(f.substitutes[0].references[0]),
        Some(date(2026, 6, 5))
    );

    // The day's measured values already exceed the average: the shape, unscaled.
    let s = series(date(2026, 6, 1), 14, None, |d, i| {
        let v = if d == gap && i < 30 {
            dec!(5)
        } else {
            flat(d, i)
        };
        (d != gap || !(30..61).contains(&i)).then_some((v, QualityFlag::Measured))
    });
    let f = fill(&s, &strom());
    assert!(f.substitutes.iter().all(|s| !s.scaled));
    assert_eq!(
        f.substitutes[0].value,
        flat(date(2026, 6, 5), 30).round_dp(6)
    );
}

#[test]
fn a_gap_without_history_before_takes_the_days_after() {
    let first = date(2026, 6, 1);
    // The opening slots of the period are missing: a fehlender Anfangswert.
    let s = series(first, 12, None, |d, i| {
        (d != first || i >= 40).then(|| (tagged(d, i), QualityFlag::Measured))
    });
    let period = DayBoundary::Strom.days(first, date(2026, 6, 12)).unwrap();
    let f = fill_over(&s, period, &strom());
    assert_eq!(f.substitutes.len(), 40);
    assert_eq!(procedures(&f), [Procedure::DailyAverageAfter]);
    // Shaped like the same weekday a week after.
    assert_eq!(
        DayBoundary::Strom.day_of(f.substitutes[0].references[0]),
        Some(date(2026, 6, 8))
    );

    // One day before a gap is not history enough: the days after serve.
    let s = series(first, 12, None, |d, i| {
        (d != date(2026, 6, 2) || !(10..60).contains(&i))
            .then(|| (tagged(d, i), QualityFlag::Measured))
    });
    assert_eq!(
        procedures(&fill(&s, &strom())),
        [Procedure::DailyAverageAfter]
    );
}

#[test]
fn without_history_the_annual_forecast_is_spread_and_without_one_zero() {
    let gap = date(2025, 3, 11);
    let s = series(date(2025, 3, 10), 3, None, |d, i| {
        (d != gap || !(20..60).contains(&i)).then(|| (tagged(d, i), QualityFlag::Measured))
    });
    let f = fill(
        &s,
        &strom().forecast(date(2025, 1, 1), dec!(19000)).unwrap(),
    );
    assert_eq!(procedures(&f), [Procedure::AnnualForecast]);
    // 19 000 kWh ÷ 35 040 quarter-hours.
    assert_eq!(f.substitutes[0].value, dec!(0.542237));

    // A later forecast takes over from its own date.
    let policy = strom()
        .forecast(date(2025, 1, 1), dec!(19000))
        .unwrap()
        .forecast(date(2025, 3, 11), dec!(35040))
        .unwrap();
    assert_eq!(fill(&s, &policy).substitutes[0].value, dec!(1));

    let f = fill(&s, &strom());
    assert_eq!(procedures(&f), [Procedure::Zero]);
    assert!(
        f.substitutes
            .iter()
            .all(|s| s.value.is_zero() && s.method == Method::Zero)
    );
}

#[test]
fn a_stated_device_state_is_zero() {
    let gap = date(2026, 6, 12);
    let s = series(date(2026, 6, 1), 14, None, |d, i| {
        (d != gap || !(40..44).contains(&i)).then(|| (tagged(d, i), QualityFlag::Measured))
    });
    let at =
        |i: i64| DayBoundary::Strom.day(gap).unwrap().start() + SignedDuration::from_mins(15 * i);
    for (state, procedure) in [
        (DeviceState::Blocked, Procedure::Blocked),
        (DeviceState::Decommissioned, Procedure::Decommissioned),
    ] {
        let f = fill(&s, &strom().state(at(40), at(44), state).unwrap());
        assert_eq!(procedures(&f), [procedure]);
        assert!(f.substitutes.iter().all(|s| s.value.is_zero()));
    }
    assert!(strom().state(at(2), at(2), DeviceState::Blocked).is_err());
}

#[test]
fn two_register_readings_distribute_the_rest_energy() {
    let gap = date(2026, 6, 12);
    let s = series(date(2026, 6, 1), 14, None, |d, i| {
        (d != gap || !(40..44).contains(&i)).then(|| (tagged(d, i), QualityFlag::Measured))
    });
    let day = DayBoundary::Strom.day(gap).unwrap();
    let measured_sum: Decimal = s
        .iter()
        .filter(|iv| day.start() <= iv.from() && iv.to() <= day.end())
        .map(MeterInterval::value)
        .sum();
    let advance = measured_sum + dec!(1.000001);
    let policy = strom()
        .anchor(
            MeterReading::measured(day.start(), dec!(100)),
            MeterReading::measured(day.end(), dec!(100) + advance),
        )
        .unwrap();
    let f = fill(&s, &policy);
    assert_eq!(procedures(&f), [Procedure::RegisterShapeBefore]);
    assert_eq!(on_day(&f, gap), advance);
    assert!(f.substitutes.iter().all(|s| s.scaled));

    // No history: evenly.
    let s = series(gap, 1, None, |d, i| {
        (!(40..44).contains(&i)).then(|| (tagged(d, i), QualityFlag::Measured))
    });
    let f = fill(&s, &policy);
    assert_eq!(procedures(&f), [Procedure::RegisterEvenBefore]);
    // 1.000001 over four slots: the odd millionth goes to the earliest.
    let values: Vec<_> = f.substitutes.iter().map(|s| s.value).collect();
    assert_eq!(values, [dec!(0.250001), dec!(0.25), dec!(0.25), dec!(0.25)]);
    assert_eq!(on_day(&f, gap), advance);
}

#[test]
fn the_chain_options_belong_to_their_chain() {
    let gas = Policy::gas(metering::time::holiday::Bundesland::Be, REASON);
    assert!(gas.clone().forecast(date(2026, 1, 1), dec!(1)).is_err());
    assert!(strom().days(3).is_err());
    assert!(strom().hold().is_err());
    assert!(strom().forecast(date(2026, 1, 1), dec!(-1)).is_err());
}
