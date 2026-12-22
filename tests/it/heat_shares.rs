//! HeizkostenV §§ 7, 8, 9a Abs. 2 and 10 as a statement reads them: the rate
//! before the roster, the two parts of every share, and an amount rounded once.

use bnum::{cast::As, n, types::U1024};
use metering::dec;
use metering::heat::heizkosten::{
    ConsumptionRate, CostAllocation, CostShare, CostShareError, FixedBasis, HeatService, ShareRule,
    UnitInput, cost_shares,
};
use proptest::prelude::*;
use rust_decimal::{Decimal, RoundingStrategy};

fn central(wschv: bool, gas: bool, insulated: bool) -> HeatService {
    HeatService::CentralHeating {
        fixed_basis: FixedBasis::FloorArea,
        below_1994_insulation_standard: wschv,
        oil_or_gas_heating: gas,
        exposed_pipes_mostly_insulated: insulated,
    }
}

fn services() -> Vec<HeatService> {
    let mut all = vec![
        HeatService::HotWater,
        HeatService::SuppliedHeat(FixedBasis::FloorArea),
        HeatService::SuppliedHeat(FixedBasis::EnclosedVolume),
    ];
    for bits in 0..8u8 {
        all.push(central(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0));
    }
    all
}

/// `share` as `(numerator, denominator)` in `u128`, for the small rosters here.
fn pair(share: CostShare) -> (u128, u128) {
    (
        u128::try_from(share.numerator()).unwrap(),
        u128::try_from(share.denominator()).unwrap(),
    )
}

/// A share of exactly `n / d`, read from a one-part pool.
fn share(n: u32, d: u32) -> CostShare {
    let users = [
        UnitInput::measured(Decimal::ONE, Decimal::from(n)),
        UnitInput::measured(Decimal::ONE, Decimal::from(d - n)),
    ];
    let out = cost_shares(
        HeatService::HotWater,
        ConsumptionRate::HigherAgreement(Decimal::ONE),
        &users,
    )
    .unwrap();
    out.shares[0]
}

// ── the rate without a roster ───────────────────────────────────────────────

#[test]
fn the_rate_before_the_roster_is_the_rate_the_division_applies() {
    let users = [
        UnitInput::measured(dec!(50), dec!(3)),
        UnitInput::measured(dec!(70), dec!(5)),
    ];
    let choices = [
        ConsumptionRate::Standard(dec!(0.4999)),
        ConsumptionRate::Standard(dec!(0.50)),
        ConsumptionRate::Standard(dec!(0.55)),
        ConsumptionRate::Standard(dec!(0.70)),
        ConsumptionRate::Standard(dec!(0.7001)),
        ConsumptionRate::Standard(dec!(0.40)),
        ConsumptionRate::HigherAgreement(dec!(0.70)),
        ConsumptionRate::HigherAgreement(dec!(0.85)),
        ConsumptionRate::HigherAgreement(Decimal::ONE),
        ConsumptionRate::HigherAgreement(dec!(1.01)),
    ];
    let mut checked = 0;
    for service in services() {
        for choice in choices {
            let alone = service.consumption_rate(choice);
            let divided =
                cost_shares(service, choice, &users).map(|out| (out.consumption_rate, out.rule));
            assert_eq!(alone, divided, "{service:?} {choice:?}");
            assert_ne!(alone.map(|(_, rule)| rule), Ok(ShareRule::FixedOnly));
            checked += 1;
        }
    }
    assert_eq!(checked, services().len() * choices.len());
}

#[test]
fn the_roster_can_still_make_the_pool_fixed_only() {
    let service = HeatService::HotWater;
    let choice = ConsumptionRate::Standard(dec!(0.60));
    assert_eq!(
        service.consumption_rate(choice),
        Ok((dec!(0.60), ShareRule::Standard))
    );
    // 26 of 100 m² could not be measured: § 9a Abs. 2.
    let users = [
        UnitInput {
            fixed_measure: dec!(26),
            consumption: None,
            affected_measure: dec!(26),
        },
        UnitInput::measured(dec!(74), dec!(9)),
    ];
    let out = cost_shares(service, choice, &users).unwrap();
    assert_eq!(
        (out.consumption_rate, out.rule),
        (Decimal::ZERO, ShareRule::FixedOnly)
    );
}

// ── the 70 % of § 7 Abs. 1 Satz 2 ───────────────────────────────────────────

#[test]
fn a_satz_2_building_replaces_an_ordinary_choice_and_refuses_one_outside_the_band() {
    let building = central(true, true, true);
    assert_eq!(
        building.consumption_rate(ConsumptionRate::Standard(dec!(0.55))),
        Ok((dec!(0.70), ShareRule::MandatorySeventyPercent))
    );
    for typo in [dec!(0.40), dec!(0.07), dec!(70), dec!(0.71)] {
        assert_eq!(
            building.consumption_rate(ConsumptionRate::Standard(typo)),
            Err(CostShareError::InvalidRate(typo))
        );
    }
    // § 10 still keeps a higher agreement.
    assert_eq!(
        building.consumption_rate(ConsumptionRate::HigherAgreement(dec!(0.80))),
        Ok((dec!(0.80), ShareRule::HigherAgreement))
    );
}

// ── the two parts of every share ────────────────────────────────────────────

/// `a/b == c/d` and `a/b == rate·c1/d1 + (1−rate)·c2/d2`, in `U1024`.
fn composes(out: &CostAllocation) {
    let rate = out.consumption_rate;
    let scale = n!(10).pow(rate.scale());
    let rate_units = rate.mantissa().unsigned_abs().as_::<U1024>();
    for (i, total) in out.shares.iter().enumerate() {
        // rate × c/dc + (scale − rate) × f/df, all over scale.
        let (cn, cd) = out
            .consumption_shares
            .as_ref()
            .map_or((n!(0), n!(1)), |p| (p[i].numerator(), p[i].denominator()));
        let (fn_, fd) = out
            .fixed_shares
            .as_ref()
            .map_or((n!(0), n!(1)), |p| (p[i].numerator(), p[i].denominator()));
        let numerator = rate_units * cn * fd + (scale - rate_units) * fn_ * cd;
        let denominator = scale * cd * fd;
        assert_eq!(
            total.numerator() * denominator,
            numerator * total.denominator(),
            "user {i}"
        );
    }
    for part in [&out.consumption_shares, &out.fixed_shares]
        .into_iter()
        .flatten()
    {
        let lcm = part.iter().fold(n!(1), |acc, s| {
            let d = s.denominator();
            let (mut a, mut b) = (acc, d);
            while b != n!(0) {
                (a, b) = (b, a % b);
            }
            acc / a * d
        });
        let sum = part.iter().fold(n!(0), |acc, s| {
            acc + s.numerator() * (lcm / s.denominator())
        });
        assert_eq!(sum, lcm, "a part sums to one");
    }
}

#[test]
fn each_part_is_its_own_measure_over_the_roster() {
    let users = [
        UnitInput::measured(dec!(37.5), dec!(113.27)),
        UnitInput::measured(dec!(58), dec!(271)),
        UnitInput::measured(dec!(91.25), dec!(0)),
    ];
    let out = cost_shares(
        HeatService::SuppliedHeat(FixedBasis::FloorArea),
        ConsumptionRate::Standard(dec!(0.65)),
        &users,
    )
    .unwrap();
    let consumption: Vec<_> = out
        .consumption_shares
        .clone()
        .unwrap()
        .into_iter()
        .map(pair)
        .collect();
    let fixed: Vec<_> = out
        .fixed_shares
        .clone()
        .unwrap()
        .into_iter()
        .map(pair)
        .collect();
    // 113.27 / 384.27 and 37.5 / 186.75, reduced.
    assert_eq!(consumption, [(11327, 38427), (27100, 38427), (0, 1)]);
    assert_eq!(fixed, [(50, 249), (232, 747), (365, 747)]);
    composes(&out);
}

#[test]
fn a_part_without_weight_has_no_shares() {
    let users = [
        UnitInput {
            fixed_measure: dec!(30),
            consumption: None,
            affected_measure: dec!(30),
        },
        UnitInput::measured(dec!(70), dec!(4)),
    ];
    let fixed_only = cost_shares(
        HeatService::HotWater,
        ConsumptionRate::Standard(dec!(0.70)),
        &users,
    )
    .unwrap();
    assert_eq!(fixed_only.rule, ShareRule::FixedOnly);
    assert_eq!(fixed_only.consumption_shares, None);
    assert_eq!(fixed_only.fixed_shares.as_ref().map(Vec::len), Some(2));
    composes(&fixed_only);

    let measured = [
        UnitInput::measured(Decimal::ZERO, dec!(1)),
        UnitInput::measured(Decimal::ZERO, dec!(3)),
    ];
    let all_consumption = cost_shares(
        HeatService::HotWater,
        ConsumptionRate::HigherAgreement(Decimal::ONE),
        &measured,
    )
    .unwrap();
    assert_eq!(all_consumption.fixed_shares, None);
    assert_eq!(
        all_consumption
            .consumption_shares
            .unwrap()
            .into_iter()
            .map(pair)
            .collect::<Vec<_>>(),
        [(1, 4), (3, 4)]
    );
}

proptest! {
    #[test]
    fn parts_sum_to_one_and_compose_to_the_share(
        rows in proptest::collection::vec(
            ((1i64..10_000_000, 0u32..4), (0i64..10_000_000, 0u32..6)), 1..12),
        rate in 50i64..=100,
    ) {
        let users: Vec<_> = rows
            .iter()
            .map(|&((f, fs), (v, vs))| UnitInput::measured(Decimal::new(f, fs), Decimal::new(v, vs)))
            .collect();
        prop_assume!(users.iter().any(|u| u.consumption.unwrap() > Decimal::ZERO));
        let choice = if rate > 70 {
            ConsumptionRate::HigherAgreement(Decimal::new(rate, 2))
        } else {
            ConsumptionRate::Standard(Decimal::new(rate, 2))
        };
        let out = cost_shares(HeatService::HotWater, choice, &users).unwrap();
        prop_assert_eq!(out.consumption_shares.is_some(), true);
        prop_assert_eq!(out.fixed_shares.is_some(), rate < 100);
        composes(&out);
    }
}

#[test]
fn a_statement_prints_both_lines_and_they_add_up_to_the_share() {
    let users = [
        UnitInput::measured(dec!(40), dec!(10)),
        UnitInput::measured(dec!(80), dec!(40)),
    ];
    let choice = ConsumptionRate::Standard(dec!(0.60));
    let (rate, rule) = HeatService::HotWater.consumption_rate(choice).unwrap();
    let split = cost_shares(HeatService::HotWater, choice, &users).unwrap();
    assert_eq!((rate, rule), (split.consumption_rate, split.rule));
    let by_use = split.consumption_shares.as_ref().unwrap();
    let by_area = split.fixed_shares.as_ref().unwrap();
    assert_eq!(
        (
            by_use[0].to_string(),
            by_area[0].to_string(),
            split.shares[0].to_string()
        ),
        ("1/5".into(), "1/3".into(), "19/75".into())
    );
    let cents = RoundingStrategy::MidpointAwayFromZero;
    let (costs, use_part, area_part) = (dec!(750), dec!(450), dec!(300));
    assert_eq!(
        by_use[0].of(use_part, 2, cents).unwrap() + by_area[0].of(area_part, 2, cents).unwrap(),
        split.shares[0].of(costs, 2, cents).unwrap()
    );
}

// ── an amount, rounded once ─────────────────────────────────────────────────

#[allow(deprecated)]
const STRATEGIES: [RoundingStrategy; 12] = [
    RoundingStrategy::MidpointNearestEven,
    RoundingStrategy::MidpointAwayFromZero,
    RoundingStrategy::MidpointTowardZero,
    RoundingStrategy::ToZero,
    RoundingStrategy::AwayFromZero,
    RoundingStrategy::ToNegativeInfinity,
    RoundingStrategy::ToPositiveInfinity,
    RoundingStrategy::BankersRounding,
    RoundingStrategy::RoundHalfUp,
    RoundingStrategy::RoundHalfDown,
    RoundingStrategy::RoundDown,
    RoundingStrategy::RoundUp,
];

#[test]
fn a_midpoint_and_its_neighbours_round_as_the_exact_product() {
    let eighth = share(1, 8);
    for value in [
        dec!(0.20),
        dec!(-0.20),
        dec!(0.2000000001),
        dec!(-0.2000000001),
        dec!(0.1999999999),
        dec!(-0.1999999999),
        dec!(0.60),
        Decimal::ZERO,
    ] {
        let exact = value / dec!(8); // a power of two divides exactly
        for strategy in STRATEGIES {
            let got = eighth.of(value, 2, strategy).unwrap();
            assert_eq!(
                got,
                exact.round_dp_with_strategy(2, strategy),
                "{value} {strategy:?}"
            );
            assert_eq!(got.scale(), 2);
        }
    }
}

#[test]
fn a_third_rounds_from_the_infinite_expansion() {
    let third = share(1, 3);
    let cases = [
        (RoundingStrategy::MidpointNearestEven, "0.33", "-0.33"),
        (RoundingStrategy::MidpointAwayFromZero, "0.33", "-0.33"),
        (RoundingStrategy::ToZero, "0.33", "-0.33"),
        (RoundingStrategy::AwayFromZero, "0.34", "-0.34"),
        (RoundingStrategy::ToNegativeInfinity, "0.33", "-0.34"),
        (RoundingStrategy::ToPositiveInfinity, "0.34", "-0.33"),
    ];
    for (strategy, positive, negative) in cases {
        assert_eq!(
            third.of(dec!(1.00), 2, strategy).unwrap().to_string(),
            positive
        );
        assert_eq!(
            third.of(dec!(-1.00), 2, strategy).unwrap().to_string(),
            negative
        );
    }
    // Two thirds of 0.015 is 0.01 exactly; a sticky digit must not push it.
    let two_thirds = share(2, 3);
    assert_eq!(
        two_thirds.of(dec!(0.015), 2, RoundingStrategy::AwayFromZero),
        Some(dec!(0.01))
    );
}

#[test]
fn places_the_arithmetic_cannot_carry_are_refused() {
    let half = share(1, 2);
    let at_28 = half.of(dec!(1), 28, RoundingStrategy::ToZero).unwrap();
    assert_eq!((at_28, at_28.scale()), (dec!(0.5), 28));
    assert_eq!(half.of(dec!(1), 29, RoundingStrategy::ToZero), None);
    // Half of the largest Decimal fits as an integer, not with two places.
    assert_eq!(
        half.of(Decimal::MAX, 0, RoundingStrategy::ToZero),
        Some(dec!(39614081257132168796771975167))
    );
    assert_eq!(
        half.of(Decimal::MAX, 0, RoundingStrategy::MidpointNearestEven),
        Some(dec!(39614081257132168796771975168))
    );
    assert_eq!(half.of(Decimal::MAX, 2, RoundingStrategy::ToZero), None);
}

#[test]
fn a_share_wider_than_128_bits_still_applies() {
    let users = [
        UnitInput::measured(Decimal::MAX, Decimal::ONE),
        UnitInput::measured(dec!(0.0000000000000000000000000001), Decimal::ONE),
    ];
    let out = cost_shares(
        HeatService::HotWater,
        ConsumptionRate::Standard(dec!(0.5)),
        &users,
    )
    .unwrap();
    let wide = out.shares[1];
    assert!(wide.denominator().bit_width() > 128);
    let amount = wide
        .of(dec!(1234.57), 2, RoundingStrategy::MidpointAwayFromZero)
        .unwrap();
    // Half the pool by consumption shared equally, a vanishing area:
    // 1 234.57 × (1/4 + ε) = 308.6425 + ε → 308.64.
    assert_eq!(amount, dec!(308.64));
    assert_eq!(
        wide.of(dec!(1234.57), 4, RoundingStrategy::AwayFromZero),
        Some(dec!(308.6426))
    );
}

proptest! {
    #[test]
    fn every_strategy_rounds_the_exact_product(
        k in 0u32..=64,
        mantissa in -10_000_000_000i64..10_000_000_000,
        scale in 0u32..8,
        dp in 0u32..6,
    ) {
        let value = Decimal::new(mantissa, scale);
        let part = share(k, 64);
        let exact = value * Decimal::from(k) / dec!(64); // exact: 64 is 2^6
        for strategy in STRATEGIES {
            prop_assert_eq!(
                part.of(value, dp, strategy),
                Some(exact.round_dp_with_strategy(dp, strategy)),
                "{} {:?}", value, strategy
            );
        }
    }
}
