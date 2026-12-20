//! Measure the substitution methods on hidden values.
//!
//! A synthetic household month (a weekday and a weekend shape, with a
//! deterministic jitter) stands in for real data. Spans of five lengths are
//! hidden, one at a time, at a different time on each day from the 8th on, and
//! filled twice: by the VDE FNN chain of `Policy::strom` and by the MeteringCode
//! 2006 chain (interpolation up to 2 h, else the Vergleichswert). Replace
//! `month()` with measured data to calibrate a policy on it.
//!
//! ```sh
//! cargo run --example masked_gaps
//! ```

use metering::prelude::*;
use metering::time::holiday::Bundesland;
use metering::vee::substitute::{Fristenkalender, SubstitutionReason, backtest};

fn month() -> Result<(Series, Rules), Box<dyn std::error::Error>> {
    let june = DayBoundary::Strom.month(2026, 6).ok_or("calendar")?;
    let mut seed: u64 = 42;
    let mut jitter = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        i64::try_from(seed >> 59).unwrap_or(0) // 0..=31 Wh
    };
    let slots = june
        .intervals(Resolution::QUARTER_HOUR)
        .enumerate()
        .map(|(i, slot)| {
            let (day, q) = (i / 96, (i % 96) as i64);
            let weekend = matches!(day % 7, 5 | 6); // 6 and 7 June 2026 are a weekend
            let shape = match (weekend, q) {
                (false, 26..=34) => 150,
                (false, 70..=88) => 220,
                (true, 36..=60) => 160,
                (true, 68..=86) => 180,
                _ => 0,
            };
            let wh = 60 + shape + jitter();
            MeterInterval::quarter_hour(slot.start(), Decimal::new(wh, 3), QualityFlag::Measured)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
    Ok((
        series,
        Rules::strom(june, "2026-07-01T00:00Z".parse()?, None),
    ))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (series, rules) = month()?;
    let slots = series.as_slice();
    // June 2026 holds no Fristenkalender holiday.
    let fnn = Policy::strom(
        Fristenkalender::default(),
        SubstitutionReason::CommunicationFailure,
    );
    let metering_code = Policy::metering_code(
        Sparte::Strom,
        Bundesland::By,
        SubstitutionReason::CommunicationFailure,
    );

    println!(
        "{:>8} {:>16} {:>14} {:>14} {:>9}",
        "gap", "policy", "hidden kWh", "Σ|error| kWh", "refused"
    );
    for quarters in [1usize, 4, 8, 24, 96] {
        let spans: Vec<_> = (7..30)
            .map(|day| {
                let start = day * 96 + (day * 13) % (96 - quarters.min(95));
                (slots[start].from(), slots[start + quarters - 1].to())
            })
            .collect();
        for (name, policy) in [("fnn", &fnn), ("metering code", &metering_code)] {
            let result = backtest(&series, &rules, policy, &spans)?;
            let hidden: Decimal = result.iter().map(|m| m.hidden).sum();
            let error: Decimal = result
                .iter()
                .filter_map(|m| m.error())
                .map(|e| e.abs())
                .sum();
            let refused = result.iter().filter(|m| m.refusal.is_some()).count();
            let gap = SignedDuration::from_mins(15 * quarters as i64);
            println!(
                "{:>8} {name:>16} {:>14} {:>14} {refused:>9}",
                format!("{gap:#}"),
                hidden.normalize(),
                error.normalize()
            );
        }
    }
    Ok(())
}
