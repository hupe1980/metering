//! What validation and substitution take from the caller besides the series:
//! prior data, register readings and tariff registers of another channel or
//! grid are refused or skipped, never used.

use metering::prelude::*;
use metering::series::reading::MeterReading;
use metering::time::holiday::Bundesland;
use metering::vee::substitute::{
    BacktestError, Method, PolicyError, Procedure, ReadingPolicy, ReadingsError, RefusalReason,
    SubstituteError, SubstitutionReason, backtest, substitute_readings,
};
use metering::vee::validation::{Rule, Tolerance};

const REASON: SubstitutionReason = SubstitutionReason::CommunicationFailure;

fn code(s: &str) -> ObisCode {
    s.parse().unwrap()
}

/// A June 2026 day.
fn day(d: i8) -> Period {
    DayBoundary::Strom.day(date(2026, 6, d)).unwrap()
}

/// `value` in every quarter-hour of `period`, the slots `missing` left out.
fn quarters(
    period: Period,
    obis: Option<&str>,
    value: Decimal,
    missing: std::ops::Range<usize>,
) -> Series {
    let slots = period
        .intervals(Resolution::QUARTER_HOUR)
        .enumerate()
        .filter(|(i, _)| !missing.contains(i))
        .map(|(_, slot)| {
            let iv = MeterInterval::quarter_hour(slot.start(), value, QualityFlag::Measured);
            match obis {
                Some(o) => iv.unwrap().with_obis(code(o)),
                None => iv.unwrap(),
            }
        })
        .collect();
    Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap()
}

fn rules(period: Period) -> Rules {
    Rules::strom(period, "2027-01-01T00:00Z".parse().unwrap(), None)
        .without_spike()
        .without_stale()
}

fn fill(s: &Series, period: Period, policy: &Policy) -> Result<Filled, SubstituteError> {
    substitute(s, &validate(s, &rules(period)), policy)
}

fn fnn() -> Policy {
    Policy::strom(Fristenkalender::default(), REASON)
}

fn vdn() -> Policy {
    Policy::metering_code(Bundesland::Be, REASON)
}

fn reading(at: Timestamp, v: Decimal, obis: &str) -> MeterReading {
    MeterReading::measured(at, v).with_obis(code(obis))
}

/// The readings bounding `period`, advancing by `advance`.
fn bounds(period: Period, advance: Decimal, obis: &str) -> (MeterReading, MeterReading) {
    (
        reading(period.start(), dec!(1000), obis),
        reading(period.end(), dec!(1000) + advance, obis),
    )
}

#[test]
fn history_of_another_channel_or_grid_is_refused() {
    let (before, today) = (day(1), day(2));
    let s = quarters(today, Some("1-0:1.29.0"), dec!(1), 0..1);
    let export = quarters(before, Some("1-0:2.29.0"), dec!(3), 0..0);
    let hourly = {
        let slots = before
            .intervals(Resolution::Hour)
            .map(|h| MeterInterval::hour(h.start(), dec!(4), QualityFlag::Measured).unwrap())
            .collect();
        Series::new(Resolution::Hour, DayBoundary::Strom, slots).unwrap()
    };
    let gas_day = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Gas, Vec::new()).unwrap();
    for policy in [fnn(), vdn()] {
        for other in [&export, &hourly, &gas_day] {
            assert_eq!(
                fill(&s, today, &policy.clone().history(other.clone())),
                Err(SubstituteError::History)
            );
        }
        // One side unnamed: the caller's word.
        let unnamed = quarters(before, None, dec!(3), 0..0);
        assert!(fill(&s, today, &policy.history(unnamed)).is_ok());
    }

    // The seasonal rule is skipped instead.
    let seasonal = |h: Series| {
        let rules = rules(today).seasonal(Bundesland::Be, 1).history(h);
        validate(&s, &rules).skipped().contains(&Rule::Seasonal)
    };
    assert!(seasonal(export));
    assert!(!seasonal(quarters(before, None, dec!(3), 0..0)));
}

#[test]
fn a_negative_value_in_the_history_is_no_reference_where_the_rules_reject_one() {
    let (before, today) = (day(1), day(2));
    let s = quarters(today, None, dec!(1), 0..1);
    let policy = vdn().history(quarters(before, None, dec!(-7), 0..0));
    let filled = fill(&s, today, &policy).unwrap();
    assert!(filled.substitutes.is_empty());
    assert_eq!(
        filled.refusals[0].reason,
        RefusalReason::NoComparableHistory
    );

    let signed = rules(today).without_negative();
    let filled = substitute(&s, &validate(&s, &signed), &policy).unwrap();
    assert_eq!(filled.substitutes[0].value, dec!(-3)); // between −7 and 1
}

/// Kap. 3.2.3.4: the preceding value may be the last one of the day before.
#[test]
fn a_gap_at_the_head_is_interpolated_from_the_history() {
    let (before, today) = (day(1), day(2));
    let s = quarters(today, None, dec!(3), 0..1);
    let history = quarters(before, None, dec!(3), 0..0);
    let filled = fill(&s, today, &fnn().history(history.clone())).unwrap();
    assert_eq!(
        filled.substitutes[0].procedure,
        Some(Procedure::Interpolation)
    );
    assert_eq!(filled.substitutes[0].value, dec!(3));

    // Haltewert: the last value of the history, when the series has none yet.
    let gas = |s: &Series| {
        let hours = s.span().unwrap();
        let slots = s
            .iter()
            .step_by(4)
            .map(|iv| MeterInterval::hour(iv.from(), iv.value(), iv.quality()).unwrap())
            .collect();
        (
            Series::new(Resolution::Hour, DayBoundary::Strom, slots).unwrap(),
            hours,
        )
    };
    let hold = Policy::gas(Bundesland::Be, REASON)
        .short(SignedDuration::ZERO)
        .hold()
        .unwrap()
        .history(gas(&history).0);
    let holed = gas(&quarters(today, None, dec!(5), 0..4)).0;
    let filled = fill(&holed, today, &hold).unwrap();
    assert_eq!(filled.substitutes[0].method, Method::Hold);
    assert_eq!(filled.substitutes[0].value, dec!(3));
}

#[test]
fn an_anchor_of_another_register_is_refused() {
    let today = day(2);
    let s = quarters(today, Some("1-0:1.29.0"), dec!(1), 40..48);
    for (obis, met) in [
        ("1-0:1.8.0", true),
        ("1-0:1.29.0", true),
        ("1-0:2.8.0", false),
        ("1-0:1.8.1", false),
        ("1-0:3.8.0", false),
        ("1-1:1.8.0", false),
    ] {
        let (a, b) = bounds(today, dec!(104), obis);
        let filled = fill(&s, today, &fnn().anchor(a, b).unwrap()).unwrap();
        assert_eq!(filled.refusals.is_empty(), met, "{obis}");
        assert_eq!(filled.substitutes.iter().all(|s| s.scaled), met, "{obis}");
        if met {
            assert_eq!(filled.series.billable_total(), Some(dec!(104)));
        } else {
            assert_eq!(filled.refusals[0].reason, RefusalReason::AnchorRegister);
        }
    }
}

/// 24 hours of a Gastag from the second on, on `obis`, with the hour before it as
/// history: the first hour is missing.
fn gas_day(obis: Option<&str>) -> (Period, Series, Policy) {
    let day = DayBoundary::Gas.day(date(2026, 6, 2)).unwrap();
    let hour = |at| MeterInterval::hour(at, dec!(1), QualityFlag::Measured).unwrap();
    let slots = day
        .intervals(Resolution::Hour)
        .skip(1)
        .map(|h| match obis {
            Some(o) => hour(h.start()).with_obis(code(o)),
            None => hour(h.start()),
        })
        .collect();
    let before = vec![hour(day.start() - SignedDuration::from_hours(1))];
    let of = |ivs| Series::new(Resolution::Hour, DayBoundary::Gas, ivs).unwrap();
    let policy = Policy::gas(Bundesland::Be, REASON).history(of(before));
    (day, of(slots), policy)
}

fn fill_gas((day, s, policy): (Period, Series, Policy)) -> Result<Filled, SubstituteError> {
    let rules = Rules::gas(day, "2027-01-01T00:00Z".parse().unwrap(), None);
    substitute(&s, &validate(&s, &rules), &policy)
}

/// A gas register counts with the Lastgang of its own quantity and direction;
/// a cubic metre of another one is another register. The channel number is not
/// part of it (Codeliste § 2.3).
#[test]
fn a_gas_anchor_is_the_register_of_the_series() {
    for (channel, obis, met) in [
        ("7-0:99.33.17", "7-0:33.2.0", true),
        ("7-20:99.33.17", "7-0:33.2.0", true),
        ("7-0:99.33.17", "7-0:3.0.0", false),
        ("7-0:99.23.17", "7-0:13.2.0", true),
        ("7-0:99.23.17", "7-0:3.0.0", false),
        ("7-0:99.23.17", "7-0:16.2.0", false),
        ("7-0:99.23.15", "7-0:3.0.0", true),
        ("7-0:99.23.15", "7-0:1.0.0", false),
        // A code outside the tables matches itself.
        ("7-0:33.86.0", "7-0:33.86.0", true),
        ("7-0:33.86.0", "7-0:33.2.0", false),
    ] {
        let (day, s, policy) = gas_day(Some(channel));
        let (a, b) = bounds(day, dec!(25), obis);
        let filled = fill_gas((day, s, policy.anchor(a, b).unwrap())).unwrap();
        let value = filled.substitutes[0].value;
        assert_eq!(
            value,
            if met { dec!(2) } else { dec!(1) },
            "{channel} {obis}"
        );
        let refused: Vec<_> = filled.refusals.iter().map(|r| r.reason).collect();
        let expected: &[_] = if met {
            &[]
        } else {
            &[RefusalReason::AnchorRegister]
        };
        assert_eq!(refused, expected, "{channel} {obis}");
    }
}

/// A policy's procedures and market codes are its commodity's: a code of any
/// other is refused by name, and no code is the caller's word.
#[test]
fn a_policy_fills_its_own_commodity_only() {
    let today = day(2);
    for (obis, strom, gas) in [
        (Some("1-0:1.29.0"), true, false),
        (Some("7-0:99.33.17"), false, true),
        (Some("6-0:1.0.0"), false, false),
        (Some("8-0:1.0.0"), false, false),
        (Some("4-0:1.0.0"), false, false),
        (None, true, true),
    ] {
        let refused = |sparte| SubstituteError::Channel {
            channel: code(obis.unwrap()),
            sparte,
        };
        let s = quarters(today, obis, dec!(1), 40..44);
        for policy in [fnn(), Policy::metering_code(Bundesland::Be, REASON)] {
            match fill(&s, today, &policy) {
                Ok(filled) => assert!(strom && !filled.substitutes.is_empty(), "{obis:?}"),
                Err(e) => assert_eq!((strom, e), (false, refused(Sparte::Strom)), "{obis:?}"),
            }
        }
        match fill_gas(gas_day(obis)) {
            Ok(filled) => assert!(gas && !filled.substitutes.is_empty(), "{obis:?}"),
            Err(e) => assert_eq!((gas, e), (false, refused(Sparte::Gas)), "{obis:?}"),
        }
    }
}

#[test]
fn the_reading_chain_forms_electricity_readings_only() {
    let today = day(2);
    let needed = [today.start() + SignedDuration::from_hours(5)];
    let policy = ReadingPolicy::strom(REASON);
    for (obis, formed) in [
        ("1-0:1.8.0", true),
        ("1-0:3.8.0", true),
        ("6-0:1.0.0", false),
        ("7-0:3.0.0", false),
        ("4-0:1.0.0", false),
    ] {
        let (a, b) = bounds(today, dec!(24), obis);
        match substitute_readings(&[a, b], &needed, &policy) {
            Ok(filled) => assert!(formed && filled.substitutes.len() == 1, "{obis}"),
            Err(e) => assert_eq!((formed, e), (false, ReadingsError::Channel(code(obis)))),
        }
    }
}

#[test]
fn an_anchor_nothing_can_meet_is_reported() {
    let today = day(2);
    let (a, b) = bounds(today, dec!(100), "1-0:1.8.0");
    let unmet = |filled: &Filled| match filled.refusals[..] {
        [r] => r.reason,
        _ => panic!("{:?}", filled.refusals),
    };

    // A stated outage fills the whole gap with zeros: 92 kWh against 100.
    let s = quarters(today, None, dec!(1), 40..44);
    let gap = (
        today.start() + SignedDuration::from_hours(10),
        today.start() + SignedDuration::from_hours(11),
    );
    let policy = fnn().anchor(a.clone(), b.clone()).unwrap();
    let filled = fill(&s, today, &policy.clone().outage(gap.0, gap.1).unwrap()).unwrap();
    assert_eq!(filled.substitutes.len(), 4);
    assert_eq!(
        unmet(&filled),
        RefusalReason::AnchorUnmet { missing: dec!(8) }
    );

    // Nothing to fill at all.
    let whole = quarters(today, None, dec!(1), 0..0);
    let filled = fill(&whole, today, &policy).unwrap();
    assert_eq!(
        unmet(&filled),
        RefusalReason::AnchorUnmet { missing: dec!(4) }
    );

    // Met exactly: nothing to report.
    let (a, b) = bounds(today, dec!(96), "1-0:1.8.0");
    let filled = fill(&whole, today, &fnn().anchor(a, b).unwrap()).unwrap();
    assert_eq!(filled.refusals, []);
}

/// Without a value before the gap the register rest is `MVE007`, else `MVE005`,
/// whether the first slots are missing or rejected.
#[test]
fn the_register_rest_is_named_by_what_lies_before_the_gap() {
    let today = day(2);
    let run = |missing: std::ops::Range<usize>, history: Option<Series>| {
        let s = quarters(today, None, dec!(1), missing);
        let (a, b) = bounds(today, dec!(96), "1-0:1.8.0");
        let mut policy = fnn().anchor(a, b).unwrap();
        if let Some(h) = history {
            policy = policy.history(h);
        }
        fill(&s, today, &policy).unwrap().substitutes[0].procedure
    };
    assert_eq!(run(0..4, None), Some(Procedure::RegisterEvenAfter));
    assert_eq!(run(1..4, None), Some(Procedure::RegisterEvenBefore));
    let yesterday = quarters(day(1), None, dec!(1), 0..0);
    assert_eq!(
        run(0..4, Some(yesterday)),
        Some(Procedure::RegisterEvenBefore)
    );
}

#[test]
fn the_laengsvergleich_skips_another_register() {
    let today = day(2);
    let s = quarters(today, Some("1-0:1.29.0"), dec!(1), 0..0);
    let run = |obis: &str, tolerance| {
        let (a, b) = bounds(today, dec!(488), obis);
        validate(&s, &rules(today).laengsvergleich(a, b, tolerance))
    };
    let own = run("1-0:1.8.0", Tolerance::MVP007);
    assert_eq!(own.by_rule(Rule::Laengsvergleich).count(), 1);
    let export = run("1-0:2.8.0", Tolerance::MVP007);
    assert_eq!(export.by_rule(Rule::Laengsvergleich).count(), 0);
    assert!(export.skipped().contains(&Rule::Laengsvergleich));
    // A tolerance out of range passes nothing.
    let huge = run("1-0:1.8.0", Tolerance::Relative(Decimal::MAX));
    assert!(huge.skipped().contains(&Rule::Laengsvergleich));
}

#[test]
fn a_reading_chain_takes_only_its_own_register() {
    let (a, b) = (day(1).start(), day(2).start());
    let readings = [reading(a, dec!(1000), "1-0:1.8.0")];
    let run = |policy: ReadingPolicy| substitute_readings(&readings, &[b], &policy);
    let strom = || ReadingPolicy::strom(REASON);

    let own = strom().load(quarters(day(1), Some("1-0:1.29.0"), dec!(1), 0..0));
    assert_eq!(run(own).unwrap().substitutes[0].value, dec!(1096));
    let export = strom().load(quarters(day(1), Some("1-0:2.29.0"), dec!(1), 0..0));
    assert_eq!(
        run(export),
        Err(ReadingsError::OtherRegister(code("1-0:2.29.0")))
    );

    let tariffs = |codes: [&str; 2]| {
        strom()
            .tariff_sum(codes.map(|c| reading(b, dec!(600), c)).to_vec())
            .unwrap()
    };
    let own = tariffs(["1-0:1.8.1", "1-0:1.8.63"]);
    assert_eq!(run(own).unwrap().substitutes[0].value, dec!(1200));
    for other in ["1-0:2.8.2", "1-0:1.8.0"] {
        assert_eq!(
            run(tariffs(["1-0:1.8.1", other])),
            Err(ReadingsError::OtherRegister(code(other)))
        );
    }
    let removal = strom().decommissioned(reading(b, dec!(7), "1-0:2.8.0"));
    assert_eq!(
        run(removal),
        Err(ReadingsError::OtherRegister(code("1-0:2.8.0")))
    );
}

#[test]
fn two_values_of_one_tariff_register_must_agree() {
    let at = day(2).start();
    let registers = |a, b| {
        ReadingPolicy::strom(REASON).tariff_sum(vec![
            reading(at, a, "1-0:1.8.1"),
            reading(at, b, "1-0:1.8.1"),
        ])
    };
    assert!(registers(dec!(100), dec!(100)).is_ok());
    assert_eq!(
        registers(dec!(100), dec!(900)),
        Err(PolicyError::ConflictingReadings { at })
    );
}

/// One reading asked for between two half a year apart lies where the calendar
/// puts it; months of different length still divide equally.
#[test]
fn an_uneven_run_of_readings_is_interpolated_by_time() {
    let first = |m: i8| DayBoundary::Strom.day(date(2026, m, 1)).unwrap().start();
    let readings = [
        MeterReading::measured(first(1), dec!(0)),
        MeterReading::measured(first(7), dec!(600)),
    ];
    let run = |months: &[i8]| {
        let at: Vec<Timestamp> = months.iter().map(|m| first(*m)).collect();
        substitute_readings(&readings, &at, &ReadingPolicy::strom(REASON))
            .unwrap()
            .substitutes[0]
            .value
    };
    assert_eq!(run(&[2, 3, 4, 5, 6]), dec!(100));
    assert_eq!(run(&[2]), dec!(102.762431)); // 600 × 31 ÷ 181
}

/// The six values from the first 1.1 on lie within 0.1 of it, though the run
/// before them started at 1.0.
#[test]
fn a_stale_run_with_a_tolerance_may_start_inside_a_shorter_one() {
    let today = day(2);
    let values = [
        dec!(1),
        dec!(1.1),
        dec!(1.1),
        dec!(1.1),
        dec!(1.15),
        dec!(1.15),
        dec!(1.15),
    ];
    let slots: Vec<MeterInterval> = today
        .intervals(Resolution::QUARTER_HOUR)
        .zip(values)
        .map(|(s, v)| MeterInterval::quarter_hour(s.start(), v, QualityFlag::Measured).unwrap())
        .collect();
    let from = slots[1].from();
    let to = slots[6].to();
    let s = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();
    let stale = |window| {
        let report = validate(&s, &rules(today).stale(window, dec!(0.1)));
        report
            .by_rule(Rule::Stale)
            .map(|f| (f.from, f.to))
            .collect::<Vec<_>>()
    };
    assert_eq!(stale(6), [(from, to)]);
    assert_eq!(stale(7), []);
    // A window no series fills is no overflow.
    let spike = validate(&s, &rules(today).spike(usize::MAX));
    assert!(spike.skipped().contains(&Rule::Spike));
}

#[test]
fn a_backtest_states_what_it_could_not_test() {
    let (d1, d2) = (day(1), day(2));
    let both = DayBoundary::Strom
        .days(date(2026, 6, 1), date(2026, 6, 2))
        .unwrap();
    let s = quarters(both, None, dec!(1), 0..0);
    let hour = |p: Period, h: i64| {
        let from = p.start() + SignedDuration::from_hours(h);
        (from, from + SignedDuration::from_hours(1))
    };

    let outside = hour(d1, 3);
    assert_eq!(
        backtest(&s, &rules(d2), &vdn(), &[outside]),
        Err(BacktestError::OutsidePeriod {
            from: outside.0,
            to: outside.1
        })
    );

    // Any order, and the results in the order asked.
    let spans = [hour(d2, 5), hour(d1, 3)];
    let result = backtest(&s, &rules(both), &vdn(), &spans).unwrap();
    assert_eq!(
        result.iter().map(|m| (m.from, m.to)).collect::<Vec<_>>(),
        spans
    );
    assert!(matches!(
        backtest(&s, &rules(both), &vdn(), &[spans[0], spans[0]]),
        Err(BacktestError::Overlap(_))
    ));

    // An anchor that cannot be met refuses no slot.
    let (a, b) = bounds(both, dec!(10), "1-0:1.8.0");
    let anchored = vdn().anchor(a, b).unwrap();
    let result = backtest(&s, &rules(both), &anchored, &spans).unwrap();
    assert_eq!((result[0].refusal, result[0].filled), (None, Some(dec!(4))));

    let huge = quarters(both, None, Decimal::MAX, 0..0);
    assert_eq!(
        backtest(&huge, &rules(both), &vdn(), &spans),
        Err(BacktestError::Overflow)
    );
}

#[cfg(feature = "serde")]
#[test]
fn a_period_is_checked_on_the_wire() {
    let json = serde_json::to_string(&day(2)).unwrap();
    assert_eq!(serde_json::from_str::<Period>(&json).unwrap(), day(2));
    let (start, end) = ("2026-06-01T22:00:00Z", "2026-06-02T22:00:00Z");
    assert!(json.contains(start) && json.contains(end), "{json}");
    let reversed = json
        .replace(start, "x")
        .replace(end, start)
        .replace('x', end);
    let empty = json.replace(end, start);
    let off = json.replace(end, "2026-06-02T22:00:01Z");
    for bad in [reversed, empty, off] {
        assert!(serde_json::from_str::<Period>(&bad).is_err(), "{bad}");
    }
}
