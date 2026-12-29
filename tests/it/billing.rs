//! Billing: aggregation into Arbeitsmenge and Spitzenleistung, the
//! Mehr-/Mindermenge saldo, the Zählzeit registers, and which values a bill
//! may rest on.
//!
//! The numbers below are chosen for this crate, not printed in a source —
//! those are in `published_examples`. Each test pins one rule with values
//! small enough to check by hand.

use crate::support::ts;
use jiff::civil::date;
use jiff::{SignedDuration, Timestamp};
use metering::billing::aggregation::{BillingPeriod, aggregate};
use metering::billing::imbalance::ImbalanceSaldo;
use metering::billing::zaehlzeit::{HT, NT, ST, Zaehlzeitdefinition};
use metering::dec;
use metering::gas::conversion::{GasConversionParams, gas_m3_to_kwh_hs};
use metering::vee::classification::Messtyp;
use metering::{DayBoundary, MeterInterval, QualityFlag, Resolution, Series};
use rust_decimal::Decimal;

fn qh(intervals: &[MeterInterval]) -> Series {
    Series::new(
        Resolution::QUARTER_HOUR,
        DayBoundary::Strom,
        intervals.to_vec(),
    )
    .unwrap()
}

/// Aggregate `intervals` as one Strom series over the year they fall in.
fn bill(intervals: &[MeterInterval]) -> BillingPeriod {
    let resolution = Resolution::from_observed_seconds(intervals[0].duration_secs()).unwrap();
    let year = DayBoundary::Strom
        .year(
            DayBoundary::Strom
                .day_of(intervals[0].from())
                .unwrap()
                .year(),
        )
        .unwrap();
    let series = Series::new(resolution, DayBoundary::Strom, intervals.to_vec()).unwrap();
    aggregate(&series, year).unwrap()
}

/// Consecutive quarter-hours from `from`, one per value.
fn quarter_hours(
    from: Timestamp,
    values: &[Decimal],
    quality: &[QualityFlag],
) -> Vec<MeterInterval> {
    values
        .iter()
        .zip(quality)
        .enumerate()
        .map(|(i, (v, q))| {
            let at = from + SignedDuration::from_mins(15 * i as i64);
            MeterInterval::new(at, at + SignedDuration::from_mins(15), *v, *q).unwrap()
        })
        .collect()
}

// ── Spitzenleistung and Arbeitsmenge ────────────────────────────────────────

/// The Spitzenleistung is the highest quarter-hour demand: 5 kWh in a quarter
/// hour is 20 kW.
#[test]
fn the_spitzenleistung_is_the_highest_quarter_hour() {
    let m = QualityFlag::Measured;
    let intervals = quarter_hours(
        ts("2026-07-01T10:00Z"),
        &[dec!(2.5), dec!(5.0), dec!(1.25)],
        &[m, m, m],
    );
    let period = bill(&intervals);
    assert_eq!(period.spitzenleistung_kw, Some(dec!(20)));
    assert_eq!(period.arbeitsmenge, dec!(8.75));
}

/// A single daily value is a quantity without a demand: an SLP bill has no
/// Spitzenleistung.
#[test]
fn a_daily_value_has_no_spitzenleistung() {
    let day = DayBoundary::Strom.day(date(2026, 7, 1)).unwrap();
    let intervals = vec![
        MeterInterval::new(day.start(), day.end(), dec!(24.0), QualityFlag::Measured).unwrap(),
    ];
    let period = bill(&intervals);
    assert_eq!(period.spitzenleistung_kw, None);
    assert_eq!(period.arbeitsmenge, dec!(24.0));
}

/// A value of unknown quality enters neither the Arbeitsmenge nor the
/// Spitzenleistung — even when it would be the peak.
#[test]
fn a_non_billable_value_enters_neither_total() {
    let intervals = quarter_hours(
        ts("2026-07-01T10:00Z"),
        &[dec!(5.0), dec!(100.0)],
        &[QualityFlag::Measured, QualityFlag::Unknown],
    );
    let period = bill(&intervals);
    assert_eq!(period.spitzenleistung_kw, Some(dec!(20)), "not 400 kW");
    assert_eq!(period.arbeitsmenge, dec!(5.0));
    assert_eq!(period.excluded_count, 1);
}

/// A full RLM month of quarter-hours: 2 880 intervals, every one billable,
/// complete coverage.
#[test]
fn a_rlm_month_aggregates_completely() {
    let june = DayBoundary::Strom.month(2026, 6).unwrap();
    let intervals: Vec<MeterInterval> = (0..2880_i64)
        .map(|i| {
            MeterInterval::quarter_hour(
                june.start() + SignedDuration::from_mins(i * 15),
                dec!(2.5),
                QualityFlag::Measured,
            )
            .unwrap()
        })
        .collect();

    let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, intervals).unwrap();
    let period = aggregate(&series, june).unwrap();

    assert_eq!(period.arbeitsmenge, dec!(7200.0));
    assert_eq!(period.spitzenleistung_kw, Some(dec!(10)));
    assert_eq!(period.billable_count, 2880);
    assert_eq!(period.excluded_count, 0);
    assert!(period.coverage.is_complete());
}

/// Gas read hourly, converted per hour and aggregated: the Arbeitsmenge is the
/// exact sum of the converted values, and a gas bill carries no
/// Spitzenleistung.
#[test]
fn a_gas_day_converts_and_aggregates_exactly() {
    let params = GasConversionParams::new(dec!(10.55), dec!(0.9764));
    let base = ts("2026-06-01T00:00Z");
    let intervals: Vec<MeterInterval> = (0..24)
        .map(|i| {
            let kwh =
                gas_m3_to_kwh_hs(dec!(10), params.hs_kwh_per_m3(), params.zustandszahl()).unwrap();
            MeterInterval::new(
                base + SignedDuration::from_hours(i),
                base + SignedDuration::from_hours(i + 1),
                kwh,
                QualityFlag::Measured,
            )
            .unwrap()
            .with_obis("7-10:3.1.0".parse().expect("valid Gas OBIS"))
        })
        .collect();

    let period = bill(&intervals);
    // 24 × 10 m³ × 10.55 kWh/m³ × 0.9764 = 24 × 103.0102
    assert_eq!(period.arbeitsmenge, dec!(2472.2448));
    assert_eq!(period.spitzenleistung_kw, None);
}

/// Demand is energy over duration: 2.5 kWh in 15 minutes is 10 kW.
#[test]
fn demand_is_energy_over_the_interval() {
    let iv = MeterInterval::new(
        ts("2026-01-01T00:00Z"),
        ts("2026-01-01T00:15Z"),
        dec!(2.5),
        QualityFlag::Measured,
    )
    .unwrap();
    assert_eq!(iv.demand_kw(), Some(dec!(10)));
}

/// A zero-length interval cannot be built, so `demand_kw` never divides by
/// zero.
#[test]
fn a_zero_duration_interval_is_refused() {
    let ts = ts("2026-01-01T00:00Z");
    assert!(MeterInterval::new(ts, ts, dec!(5.0), QualityFlag::Measured).is_err());
}

/// Every quality a bill may rest on — measured, substituted, calculated,
/// corrected, preliminary and estimated values alike — and the two it may
/// not: faulty and unknown.
#[test]
fn only_faulty_and_unknown_values_are_not_billable() {
    for flag in QualityFlag::ALL {
        let expected = !matches!(flag, QualityFlag::Faulty | QualityFlag::Unknown);
        assert_eq!(flag.is_billable(), expected, "{flag}");
    }
    // Pinned by name as well, so a new flag cannot slip in as billable by
    // default without this list being read.
    assert!(QualityFlag::Estimated.is_billable());
    assert!(QualityFlag::Substituted.is_billable());
}

/// Of the three metering types, only an iMSys can carry a dynamic tariff
/// (§ 41a EnWG).
#[test]
fn only_an_imsys_supports_a_dynamic_tariff() {
    assert!(Messtyp::IMsys.supports_dynamic_tariff());
    assert!(!Messtyp::Rlm.supports_dynamic_tariff());
    assert!(!Messtyp::Slp.supports_dynamic_tariff());
}

// ── Mehr- und Mindermengen ──────────────────────────────────────────────────

/// Consumption above the profile is a **Minder**menge: the network operator
/// supplied the shortfall and invoices it.
#[test]
fn over_consumption_is_a_mindermenge() {
    let saldo = ImbalanceSaldo::new(dec!(1050), dec!(1000)).unwrap();
    assert_eq!(saldo.minder_kwh(), dec!(50));
    assert_eq!(saldo.mehr_kwh(), Decimal::ZERO);
    assert!(saldo.is_minder());
    assert!(!saldo.is_mehr());
    assert_eq!(saldo.delta_pct(), Some(dec!(5)), "50 on 1 000 bilanziert");
}

/// Consumption below the profile is a **Mehr**menge: the network operator
/// absorbed the surplus and reimburses it.
#[test]
fn under_consumption_is_a_mehrmenge() {
    let saldo = ImbalanceSaldo::new(dec!(950), dec!(1000)).unwrap();
    assert_eq!(saldo.mehr_kwh(), dec!(50));
    assert_eq!(saldo.minder_kwh(), Decimal::ZERO);
    assert!(saldo.is_mehr());
    assert!(!saldo.is_minder());
}

/// A balanced period is neither, with a delta of exactly 0 %.
#[test]
fn a_balanced_period_has_no_imbalance() {
    let saldo = ImbalanceSaldo::new(dec!(1000), dec!(1000)).unwrap();
    assert!(saldo.is_balanced());
    assert_eq!(saldo.delta_pct(), Some(Decimal::ZERO));
}

// ── Zählzeit registers ──────────────────────────────────────────────────────

/// HT/NT 06:00–22:00 on a weekday: a quarter-hour at 10:00 Berlin is HT, one
/// at 00:00 is NT, and the registers reconstruct the Arbeitsmenge.
#[test]
fn ht_nt_splits_a_weekday() {
    let m = QualityFlag::Measured;
    let mut intervals = quarter_hours(ts("2026-01-05T09:00Z"), &[dec!(4.0)], &[m]);
    intervals.extend(quarter_hours(ts("2026-01-05T23:00Z"), &[dec!(1.0)], &[m]));
    let zzd = Zaehlzeitdefinition::ht_nt("NB-1", date(2026, 1, 1), 6 * 60, 22 * 60).unwrap();
    let split = zzd.split_energy(&qh(&intervals)).unwrap();
    assert_eq!(split.per_register[HT], dec!(4.0));
    assert_eq!(split.per_register[NT], dec!(1.0));
    assert_eq!(
        split.per_register.values().sum::<Decimal>(),
        bill(&intervals).arbeitsmenge
    );
}

/// A Saturday is NT all day.
#[test]
fn ht_nt_puts_the_weekend_in_nt() {
    let intervals = quarter_hours(
        ts("2026-01-03T10:00Z"),
        &[dec!(3.0)],
        &[QualityFlag::Measured],
    );
    let zzd = Zaehlzeitdefinition::ht_nt("NB-1", date(2026, 1, 1), 6 * 60, 22 * 60).unwrap();
    let split = zzd.split_energy(&qh(&intervals)).unwrap();
    assert!(!split.per_register.contains_key(HT));
    assert_eq!(split.per_register[NT], dec!(3.0));
}

/// § 14a EnWG Modul 3: three registers, and a Niedertarif window that crosses
/// midnight. HT 17:00–20:00 is 3 h, NT 22:00–06:00 is 8 h, ST the remaining
/// 13 h.
#[test]
fn modul_3_splits_a_day_into_three_registers() {
    let zzd = Zaehlzeitdefinition::modul_3(
        "NB-14A-3",
        date(2026, 1, 1),
        (17 * 60, 20 * 60),
        (22 * 60, 6 * 60),
        &metering::billing::zaehlzeit::Quarter::ALL,
    )
    .unwrap();
    assert_eq!(zzd.registers(), vec![HT, NT, ST]);

    let start = DayBoundary::Strom.day(date(2026, 1, 5)).unwrap().start();
    let intervals = quarter_hours(start, &[dec!(1); 96], &[QualityFlag::Measured; 96]);

    let split = zzd.split_energy(&qh(&intervals)).unwrap();
    assert_eq!(split.per_register[HT], dec!(12));
    assert_eq!(split.per_register[NT], dec!(32));
    assert_eq!(split.per_register[ST], dec!(52));
    assert_eq!(
        split.per_register.values().sum::<Decimal>(),
        bill(&intervals).arbeitsmenge
    );
}

/// A definition and the rule written out longhand agree on every minute of
/// 2026 in Bayern — both DST changes, every holiday, a band across midnight,
/// and the first match over a later window. The longhand reads the wall clock
/// through `jiff` directly, not through the module.
#[test]
fn every_minute_of_a_year_agrees_with_the_rule_longhand() {
    use metering::billing::zaehlzeit::{DayGroup, Quarter, ZaehlzeitFenster};
    use metering::time::calendar::berlin;
    use metering::time::holiday::Bundesland;

    let winter = Quarter::Q1.month_mask() | Quarter::Q4.month_mask();
    let window =
        |register: &str, from: u16, to: u16| ZaehlzeitFenster::new(register, from, to).unwrap();
    let zzd = Zaehlzeitdefinition::new(
        "NB-1",
        date(2026, 1, 1),
        vec![
            window(HT, 17 * 60, 20 * 60)
                .on_days(DayGroup::Weekdays)
                .in_months(winter)
                .unwrap(),
            window(NT, 22 * 60, 24 * 60).in_months(winter).unwrap(),
            window(NT, 0, 6 * 60).in_months(winter).unwrap(),
            window(HT, 8 * 60, 12 * 60).on_days(DayGroup::WeekdaysAndSaturday),
        ],
        Some(ST.to_owned()),
    )
    .until(date(2026, 12, 31))
    .in_land(Bundesland::By);

    let holidays: std::collections::BTreeSet<_> = Bundesland::By
        .holidays_in_year(2026)
        .into_iter()
        .map(|(d, _)| d)
        .collect();
    let longhand = |at: Timestamp| -> &'static str {
        let local = berlin().to_datetime(at);
        let minute = local.hour() as u16 * 60 + local.minute() as u16;
        let winter = matches!(local.month(), 1..=3 | 10..=12);
        let free = holidays.contains(&local.date());
        let weekday = local.weekday().to_monday_one_offset();
        if winter && !free && weekday <= 5 && (17 * 60..20 * 60).contains(&minute) {
            HT
        } else if winter && !(6 * 60..22 * 60).contains(&minute) {
            NT
        } else if !free && weekday <= 6 && (8 * 60..12 * 60).contains(&minute) {
            HT
        } else {
            ST
        }
    };

    let end = DayBoundary::Strom.day(date(2027, 1, 1)).unwrap().start();
    let mut at = DayBoundary::Strom.day(date(2026, 1, 1)).unwrap().start();
    let mut minutes = 0u32;
    while at < end {
        assert_eq!(zzd.register_for(at), Some(longhand(at)), "{at}");
        at += SignedDuration::from_mins(1);
        minutes += 1;
    }
    assert_eq!(minutes, 365 * 24 * 60);
    assert_eq!(zzd.register_for(end), None, "past the validity");
}
