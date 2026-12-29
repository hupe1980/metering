//! The Zählerstand chain of the VDE FNN Hinweis for the Messwertverarbeiter
//! (Kap. 3.2.4): one test per procedure it forms, each at the boundary that
//! selects it, and the refusals that keep a formed reading honest.

use jiff::civil::{Date, date};
use metering::dec;
use metering::prelude::*;
use metering::series::reading::MeterReading;
use metering::vee::substitute::{
    FilledReadings, PolicyError, Procedure, ReadingPolicy, ReadingsError, SubstitutionReason,
    substitute_readings,
};

const REASON: SubstitutionReason = SubstitutionReason::CommunicationFailure;

/// Midnight of `day` in Germany.
fn at(day: Date) -> Timestamp {
    DayBoundary::Strom.day(day).unwrap().start()
}

fn day(n: i64) -> Date {
    date(2026, 1, 1)
        .checked_add(jiff::Span::new().days(n))
        .unwrap()
}

fn reading(d: Date, v: Decimal) -> MeterReading {
    MeterReading::measured(at(d), v)
}

fn policy() -> ReadingPolicy {
    ReadingPolicy::strom(REASON)
}

fn run(readings: &[MeterReading], needed: &[Date], policy: &ReadingPolicy) -> FilledReadings {
    let needed: Vec<Timestamp> = needed.iter().map(|d| at(*d)).collect();
    substitute_readings(readings, &needed, policy).unwrap()
}

/// The single formed reading of a run, as (value, procedure).
fn one(filled: &FilledReadings) -> (Decimal, Procedure) {
    assert_eq!(filled.substitutes.len(), 1, "{filled:?}");
    let s = &filled.substitutes[0];
    (s.value, s.procedure)
}

/// A quarter-hour Lastgang over `[from, to)` days, `v` per slot, a slot left out where `skip`.
fn lastgang(from: Date, to: Date, v: Decimal, skip: Option<usize>) -> Series {
    let mut out = Vec::new();
    let mut d = from;
    let mut i = 0;
    while d < to {
        for slot in DayBoundary::Strom
            .day(d)
            .unwrap()
            .intervals(Resolution::QUARTER_HOUR)
        {
            if skip != Some(i) {
                out.push(
                    MeterInterval::quarter_hour(slot.start(), v, QualityFlag::Measured).unwrap(),
                );
            }
            i += 1;
        }
        d = d.tomorrow().unwrap();
    }
    Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, out).unwrap()
}

fn obis(s: &str) -> ObisCode {
    s.parse().unwrap()
}

// ── Prio 1 ────────────────────────────────────────────────────────────────────

#[test]
fn mve016_holds_the_removal_reading_from_its_instant_on() {
    let removal = reading(day(10), dec!(500));
    let p = policy().decommissioned(removal.clone());
    let filled = run(&[reading(day(0), dec!(400)), removal], &[day(12)], &p);
    assert_eq!(one(&filled), (dec!(500), Procedure::ReadingDecommissioned));
}

#[test]
fn mve017_holds_the_sperrzaehlerstand_up_to_the_stated_end() {
    let sperre = reading(day(5), dec!(400));
    let p = policy()
        .blocked(sperre.clone(), at(day(8)))
        .unwrap()
        .short(0);
    let inside = run(std::slice::from_ref(&sperre), &[day(7)], &p);
    assert_eq!(one(&inside), (dec!(400), Procedure::ReadingBlocked));
    let after = run(&[sperre], &[day(8)], &p);
    assert_ne!(one(&after).1, Procedure::ReadingBlocked);
}

// ── Prio 3 ────────────────────────────────────────────────────────────────────

#[test]
fn mve019_sums_every_tariff_register_at_the_instant() {
    let t1 = |d, v| reading(d, v).with_obis(obis("1-1:1.8.1"));
    let t2 = |d, v| reading(d, v).with_obis(obis("1-1:1.8.2"));
    let p = policy()
        .tariff_sum(vec![t1(day(3), dec!(100)), t2(day(3), dec!(50.5))])
        .unwrap();
    let filled = run(&[], &[day(3)], &p);
    assert_eq!(one(&filled), (dec!(150.5), Procedure::TariffSum));
}

#[test]
fn mve019_needs_every_register_at_the_instant() {
    let p = policy()
        .tariff_sum(vec![
            reading(day(3), dec!(100)).with_obis(obis("1-1:1.8.1")),
            reading(day(4), dec!(50)).with_obis(obis("1-1:1.8.2")),
        ])
        .unwrap();
    let filled = run(&[], &[day(3)], &p);
    assert!(filled.substitutes.is_empty());
    assert_eq!(filled.refused, vec![at(day(3))]);
}

#[test]
fn mve020_and_mve021_carry_the_advance_of_the_tariff_sum() {
    let regs = vec![
        reading(day(0), dec!(10)).with_obis(obis("1-1:1.8.1")),
        reading(day(5), dec!(30)).with_obis(obis("1-1:1.8.1")),
        reading(day(10), dec!(35)).with_obis(obis("1-1:1.8.1")),
    ];
    let p = policy().tariff_advance(regs).unwrap();
    let endwert = run(&[reading(day(0), dec!(1000))], &[day(5)], &p);
    assert_eq!(one(&endwert), (dec!(1020), Procedure::TariffAdvanceBefore));
    let anfangswert = run(&[reading(day(10), dec!(1000))], &[day(5)], &p);
    assert_eq!(
        one(&anfangswert),
        (dec!(995), Procedure::TariffAdvanceAfter)
    );
}

#[test]
fn tariff_registers_need_an_obis_code() {
    let err = policy()
        .tariff_sum(vec![reading(day(1), dec!(1))])
        .unwrap_err();
    assert_eq!(err, PolicyError::UnnamedRegister { at: at(day(1)) });
}

// ── Prio 4 ────────────────────────────────────────────────────────────────────

#[test]
fn mve022_adds_the_lastgang_since_the_last_reading() {
    let p = policy().load(lastgang(day(0), day(3), dec!(0.01), None));
    let filled = run(&[reading(day(0), dec!(1000))], &[day(2)], &p);
    assert_eq!(one(&filled), (dec!(1001.92), Procedure::LoadBefore));
}

#[test]
fn mve023_subtracts_the_lastgang_up_to_the_next_reading() {
    let p = policy().load(lastgang(day(0), day(3), dec!(0.01), None));
    let filled = run(&[reading(day(2), dec!(1001.92))], &[day(0)], &p);
    assert_eq!(one(&filled), (dec!(1000), Procedure::LoadAfter));
}

#[test]
fn mve022_needs_every_slot_of_the_span() {
    let p = policy().load(lastgang(day(0), day(3), dec!(0.01), Some(50)));
    let filled = run(&[reading(day(0), dec!(1000))], &[day(2)], &p);
    assert_ne!(one(&filled).1, Procedure::LoadBefore);
}

#[test]
fn consecutive_formed_readings_anchor_on_the_msb_reading() {
    let p = policy().load(lastgang(day(0), day(4), dec!(0.01), None));
    let filled = run(&[reading(day(0), dec!(1000))], &[day(1), day(3)], &p);
    for s in &filled.substitutes {
        assert_eq!(s.procedure, Procedure::LoadBefore);
        assert_eq!(s.references, vec![at(day(0))]);
    }
    assert_eq!(filled.substitutes[1].value, dec!(1002.88));
}

// ── Prio 5 ────────────────────────────────────────────────────────────────────

#[test]
fn mve024_interpolates_at_most_seven_missing_readings() {
    let ends = [reading(day(0), dec!(0)), reading(day(8), dec!(80))];
    let seven: Vec<Date> = (1..8).map(day).collect();
    let filled = run(&ends, &seven, &policy());
    assert!(
        filled
            .substitutes
            .iter()
            .all(|s| s.procedure == Procedure::ReadingInterpolation)
    );
    assert_eq!(filled.substitutes[2].value, dec!(30));

    let ends = [reading(day(0), dec!(0)), reading(day(9), dec!(90))];
    let eight: Vec<Date> = (1..9).map(day).collect();
    let filled = run(&ends, &eight, &policy());
    assert!(
        filled
            .substitutes
            .iter()
            .all(|s| s.procedure != Procedure::ReadingInterpolation)
    );
}

#[test]
fn a_faulty_reading_is_kept_counted_as_a_position_and_never_an_anchor() {
    let faulty = MeterReading {
        quality: QualityFlag::Faulty,
        ..reading(day(2), dec!(9999))
    };
    let readings = [reading(day(0), dec!(0)), faulty, reading(day(4), dec!(40))];
    let filled = run(&readings, &[day(1), day(2), day(3)], &policy());
    let values: Vec<_> = filled.substitutes.iter().map(|s| (s.at, s.value)).collect();
    assert_eq!(
        values,
        vec![(at(day(1)), dec!(10)), (at(day(3)), dec!(30))],
        "the faulty reading at day 2 stays and is not substituted"
    );
    assert!(
        filled
            .substitutes
            .iter()
            .all(|s| !s.references.contains(&at(day(2))))
    );
}

// ── Prio 6.1 ──────────────────────────────────────────────────────────────────

#[test]
fn mve025_extends_the_daily_average_of_more_than_90_days() {
    let readings = [reading(day(0), dec!(1000)), reading(day(100), dec!(2000))];
    let filled = run(&readings, &[day(110)], &policy());
    assert_eq!(
        one(&filled),
        (dec!(2100), Procedure::ReadingDailyAverageBefore)
    );
}

#[test]
fn mve025_needs_more_than_90_days() {
    let readings = [reading(day(0), dec!(1000)), reading(day(90), dec!(1900))];
    let filled = run(&readings, &[day(100)], &policy());
    assert_eq!(one(&filled), (dec!(1900), Procedure::Zero));

    let readings = [reading(day(0), dec!(1000)), reading(day(91), dec!(1910))];
    let filled = run(&readings, &[day(101)], &policy());
    assert_eq!(
        one(&filled),
        (dec!(2010), Procedure::ReadingDailyAverageBefore)
    );
}

#[test]
fn mve025_takes_no_span_with_a_sperre_in_it() {
    let readings = [reading(day(0), dec!(1000)), reading(day(100), dec!(2000))];
    let p = policy()
        .blocked(reading(day(20), dec!(1200)), at(day(30)))
        .unwrap();
    let filled = run(&readings, &[day(110)], &p);
    assert_eq!(one(&filled).1, Procedure::Zero);
}

#[test]
fn mve026_takes_the_daily_average_back_and_stops_at_zero() {
    let readings = [reading(day(10), dec!(1000)), reading(day(110), dec!(2000))];
    let filled = run(&readings, &[day(0)], &policy());
    assert_eq!(
        one(&filled),
        (dec!(900), Procedure::ReadingDailyAverageAfter)
    );

    let readings = [reading(day(200), dec!(10)), reading(day(300), dec!(1010))];
    let filled = run(&readings, &[day(0)], &policy());
    assert_eq!(one(&filled), (dec!(0), Procedure::ReadingDailyAverageAfter));
}

#[test]
fn a_reading_above_the_next_msb_reading_is_not_used() {
    // 10 a day over the first 100 days would put day 115 at 2150, above the 2050 of day 120.
    let readings = [
        reading(day(0), dec!(1000)),
        reading(day(100), dec!(2000)),
        reading(day(120), dec!(2050)),
    ];
    let filled = run(&readings, &[day(115)], &policy().short(0));
    assert_eq!(one(&filled), (dec!(2000), Procedure::Zero));
}

// ── Prio 6.2 ──────────────────────────────────────────────────────────────────

#[test]
fn mve027_spreads_the_forecast_over_the_days_of_each_year() {
    let p = policy()
        .forecast(date(2027, 1, 1), dec!(365))
        .unwrap()
        .short(0);
    // One day of 2027 at 365/365, two days of the leap year 2028 at 365/366.
    let filled = run(
        &[reading(date(2027, 12, 31), dec!(100))],
        &[date(2028, 1, 3)],
        &p,
    );
    let expected = (dec!(101) + dec!(730) / dec!(366)).round_dp(6);
    assert_eq!(one(&filled), (expected, Procedure::ReadingForecastBefore));
}

#[test]
fn mve027_takes_a_new_forecast_from_its_date() {
    let p = policy()
        .forecast(date(2026, 1, 1), dec!(365))
        .unwrap()
        .forecast(date(2026, 6, 11), dec!(730))
        .unwrap();
    let filled = run(
        &[reading(date(2026, 6, 1), dec!(0))],
        &[date(2026, 6, 21)],
        &p,
    );
    assert_eq!(one(&filled), (dec!(30), Procedure::ReadingForecastBefore));
}

#[test]
fn mve028_stops_at_zero() {
    let p = policy().forecast(date(2026, 1, 1), dec!(3650)).unwrap();
    let filled = run(&[reading(day(10), dec!(50))], &[day(0)], &p);
    assert_eq!(one(&filled), (dec!(0), Procedure::ReadingForecastAfter));
}

// ── Prio 7 and the Null-Differenz ─────────────────────────────────────────────

#[test]
fn mve029_zero_starts_a_new_plant() {
    let p = policy().new_plant();
    let filled = run(&[], &[day(0), day(1)], &p);
    assert_eq!(filled.substitutes[0].procedure, Procedure::NewPlant);
    assert_eq!(filled.substitutes[0].value, dec!(0));
    // The second reading holds the first: the Null-Differenz.
    assert_eq!(filled.substitutes[1].procedure, Procedure::Zero);
    assert_eq!(filled.substitutes[1].references, vec![at(day(0))]);

    let filled = run(&[], &[day(0)], &policy());
    assert_eq!(filled.refused, vec![at(day(0))]);
}

#[test]
fn mve031_holds_the_previous_value() {
    let filled = run(&[reading(day(0), dec!(123.4))], &[day(5)], &policy());
    assert_eq!(one(&filled), (dec!(123.4), Procedure::Zero));
    assert_eq!(filled.readings[1].quality, QualityFlag::Substituted);
}

// ── What is never touched ─────────────────────────────────────────────────────

#[test]
fn a_present_reading_is_never_replaced() {
    let faulty = MeterReading {
        quality: QualityFlag::Faulty,
        ..reading(day(1), dec!(7))
    };
    let filled = run(std::slice::from_ref(&faulty), &[day(1)], &policy());
    assert!(filled.substitutes.is_empty());
    assert_eq!(filled.readings, vec![faulty]);
}

#[test]
fn readings_of_one_register_without_duplicates() {
    let a = reading(day(0), dec!(1)).with_obis(obis("1-1:1.8.0"));
    let b = reading(day(1), dec!(2)).with_obis(obis("1-1:2.8.0"));
    let needed = [at(day(2))];
    assert_eq!(
        substitute_readings(&[a.clone(), b], &needed, &policy()).unwrap_err(),
        ReadingsError::MixedRegisters
    );
    assert_eq!(
        substitute_readings(&[a.clone(), a], &needed, &policy()).unwrap_err(),
        ReadingsError::Duplicate { at: at(day(0)) }
    );
}

#[test]
fn a_sperre_must_end_after_it_starts() {
    let r = reading(day(5), dec!(1));
    assert!(matches!(
        policy().blocked(r, at(day(5))),
        Err(PolicyError::EmptyPeriod { .. })
    ));
}

/// A procedure that yields less than an already formed reading does not serve:
/// the register would run backwards.
#[test]
fn formed_readings_never_run_backwards() {
    let (feb, mar, apr) = (date(2026, 2, 1), date(2026, 3, 1), date(2026, 4, 1));
    let known = [reading(day(0), dec!(100)), reading(apr, dec!(200))];
    // January's Lastgang alone holds 93 of the 100.
    let load = lastgang(day(0), feb, dec!(0.03125), None);
    let filled = run(&known, &[feb, mar], &policy().load(load));
    let values: Vec<_> = filled.readings.iter().map(|r| r.value).collect();
    assert_eq!(values[1], dec!(193));
    assert!(values.is_sorted(), "{values:?}");
}
