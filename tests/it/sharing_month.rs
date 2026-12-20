//! The shared § 42c test months, computed through `allocation::sharing::allocate`
//! and matched against the totals an independent generator wrote into the file
//! (`scripts/sharing-month.py`, exact fractions, no metering).

use std::collections::BTreeMap;
use std::str::FromStr;

use jiff::{SignedDuration, Timestamp};
use metering::allocation::community::{AllocationKey, ShareRounding};
use metering::allocation::formula::SplitFactor;
use metering::allocation::sharing::{Plant, SharingBalance, allocate};
use metering::{DayBoundary, MeloId, MeterInterval, QualityFlag, Resolution, Series};
use rust_decimal::Decimal;
use serde_json::Value;

const FILE: &str = include_str!("../fixtures/sharing/month.json");

fn melo(v: &Value) -> MeloId {
    v.as_str().unwrap().parse().unwrap()
}

fn dec(v: &Value) -> Decimal {
    Decimal::from_str(v.as_str().unwrap()).unwrap()
}

fn series(from: Timestamp, values: &[Value]) -> Series {
    let slots = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let start = from + SignedDuration::from_mins(15 * i as i64);
            MeterInterval::quarter_hour(start, dec(v), QualityFlag::Measured).unwrap()
        })
        .collect();
    Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap()
}

fn key(v: &Value) -> AllocationKey {
    match v["type"].as_str().unwrap() {
        "PROPORTIONAL" => AllocationKey::Proportional,
        "CONSTANT" => AllocationKey::Constant {
            fractions: v["fractions"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(m, f)| (m.parse().unwrap(), SplitFactor::new(dec(f)).unwrap()))
                .collect(),
        },
        other => panic!("unknown key {other}"),
    }
}

/// Compute one month on `consumption` and compare every total with `expected`.
fn check(
    file: &Value,
    month: &Value,
    consumption: &BTreeMap<MeloId, Vec<Value>>,
    expected: &Value,
) {
    let from: Timestamp = month["from"].as_str().unwrap().parse().unwrap();
    let to: Timestamp = month["to"].as_str().unwrap().parse().unwrap();
    let plants_json = file["plants"].as_array().unwrap();
    let generation: Vec<Series> = plants_json
        .iter()
        .map(|p| {
            series(
                from,
                month["generation"][p["melo"].as_str().unwrap()]
                    .as_array()
                    .unwrap(),
            )
        })
        .collect();
    let rosters: Vec<Vec<MeloId>> = plants_json
        .iter()
        .map(|p| p["members"].as_array().unwrap().iter().map(melo).collect())
        .collect();
    let keys: Vec<AllocationKey> = plants_json.iter().map(|p| key(&p["key"])).collect();
    let plants: Vec<Plant<'_>> = plants_json
        .iter()
        .enumerate()
        .map(|(i, p)| Plant {
            id: melo(&p["melo"]),
            generation: &generation[i],
            members: &rosters[i],
            key: &keys[i],
        })
        .collect();
    let imports: Vec<(MeloId, Series)> = consumption
        .iter()
        .map(|(m, values)| (*m, series(from, values)))
        .collect();
    let participants: Vec<(MeloId, &Series)> = imports.iter().map(|(m, s)| (*m, s)).collect();
    assert_eq!(file["rounding"], "QUANTITY");
    let result = allocate((from, to), &plants, &participants, ShareRounding::Quantity).unwrap();

    assert_eq!(
        result.rows().len() as u64,
        month["quarters"].as_u64().unwrap()
    );
    let totals: &SharingBalance = result.totals();
    assert_eq!(totals.pool, dec(&expected["pool"]), "community pool");
    assert_eq!(
        totals.allocated,
        dec(&expected["allocated"]),
        "community allocated"
    );
    assert_eq!(
        totals.residual,
        dec(&expected["residual"]),
        "community residual"
    );
    for (id, want) in expected["plants"].as_object().unwrap() {
        let got = &totals.plants[&id.parse::<MeloId>().unwrap()];
        assert_eq!(got.generation, dec(&want["generation"]), "{id} generation");
        assert_eq!(got.pool, dec(&want["pool"]), "{id} pool");
        assert_eq!(got.allocated, dec(&want["allocated"]), "{id} allocated");
        assert_eq!(got.residual, dec(&want["residual"]), "{id} residual");
        for (member, credit) in want["credits"].as_object().unwrap() {
            assert_eq!(
                got.credits[&member.parse::<MeloId>().unwrap()],
                dec(credit),
                "{id} credit to {member}"
            );
        }
    }
    for (id, want) in expected["members"].as_object().unwrap() {
        let got = &totals.members[&id.parse::<MeloId>().unwrap()];
        assert_eq!(
            got.consumption,
            dec(&want["consumption"]),
            "{id} consumption"
        );
        assert_eq!(got.demand, dec(&want["demand"]), "{id} demand");
        assert_eq!(got.allocated, dec(&want["allocated"]), "{id} allocated");
        assert_eq!(
            got.supplementary_supply,
            dec(&want["supplementary_supply"]),
            "{id} supplementary supply"
        );
    }
}

#[test]
fn every_month_of_the_shared_file_matches_the_independent_totals() {
    let file: Value = serde_json::from_str(FILE).unwrap();
    let months = file["months"].as_array().unwrap();
    let mut corrected = 0;
    for month in months {
        let consumption: BTreeMap<MeloId, Vec<Value>> = month["consumption"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(m, v)| (m.parse().unwrap(), v.as_array().unwrap().clone()))
            .collect();
        check(&file, month, &consumption, &month["expected"]);

        if let Some(deliveries) = month["first_delivery"].as_array() {
            let mut first = consumption.clone();
            for delivery in deliveries {
                let values = &mut first.get_mut(&melo(&delivery["member"])).unwrap();
                let index = delivery["index"].as_u64().unwrap() as usize;
                for (i, v) in delivery["values"].as_array().unwrap().iter().enumerate() {
                    values[index + i] = v.clone();
                }
            }
            check(&file, month, &first, &month["expected_first"]);
            assert_ne!(month["expected_first"], month["expected"]);
            corrected += 1;
        }
    }
    // Both DST days are in the file, and one month carries a correction.
    let counts: Vec<u64> = months
        .iter()
        .map(|m| m["quarters"].as_u64().unwrap())
        .collect();
    assert_eq!(counts, [31 * 96 + 4, 31 * 96 - 4]);
    assert_eq!(corrected, 1);
}
