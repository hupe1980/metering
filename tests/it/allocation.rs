//! The § 42b / § 42c allocation invariants, under random communities.
//!
//! Exact-arithmetic identities the output must satisfy in every interval, the
//! statutory ceiling of § 42b Abs. 5 —
//!
//! > die rechnerisch aufteilbare Strommenge \[ist\] begrenzt … auf die
//! > Strommenge, die innerhalb eines 15-Minuten-Zeitintervalls in der
//! > Solaranlage erzeugt oder von allen teilnehmenden Letztverbrauchern
//! > verbraucht wird, je nachdem welche dieser Strommengen geringer ist.
//!
//! — and the property that makes one engine enough: a tenant's grid draw from
//! the fraction-first community rows is the number its own Berechnungsformel computes.

use jiff::civil::date;
use jiff::{SignedDuration, Timestamp};
use metering::allocation::community::{AllocationKey, ShareRounding, allocate};
use metering::allocation::formula::{Formula, SplitFactor};
use metering::{DayBoundary, Direction, MeloId, MeterInterval, QualityFlag, Resolution, Series};
use proptest::prelude::*;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

const BASE: Timestamp = crate::support::JUNE_2026;

/// kWh in a quarter-hour, three decimal places, never negative.
fn arb_kwh() -> impl Strategy<Value = Decimal> + Clone {
    (0i64..40_000).prop_map(|milli| Decimal::new(milli, 3))
}

/// kWh that is negative a fifth of the time — a meter reporting a sign error.
fn arb_signed_kwh() -> impl Strategy<Value = Decimal> + Clone {
    prop_oneof![
        4 => arb_kwh(),
        1 => (1i64..5_000).prop_map(|milli| Decimal::new(-milli, 3)),
    ]
}

fn series(values: &[Decimal]) -> Series {
    let ivs = values
        .iter()
        .enumerate()
        .map(|(i, value)| {
            MeterInterval::quarter_hour(
                BASE + SignedDuration::from_mins(15 * i as i64),
                *value,
                QualityFlag::Measured,
            )
            .unwrap()
        })
        .collect();
    Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, ivs).unwrap()
}

fn melo(i: usize) -> MeloId {
    format!("DE0001234567890000000000000{i:06}")
        .parse()
        .unwrap()
}

const PLANT: usize = 999_999;

/// A plant and `n` participants over the same `len` quarter-hours.
fn arb_community(
    value: impl Strategy<Value = Decimal> + Clone + 'static,
) -> impl Strategy<Value = (Series, Vec<Series>)> {
    (1usize..6, 1usize..12).prop_flat_map(move |(participants, len)| {
        (
            prop::collection::vec(value.clone(), len),
            prop::collection::vec(prop::collection::vec(value.clone(), len), participants),
        )
            .prop_map(|(plant, tenants)| {
                (series(&plant), tenants.iter().map(|t| series(t)).collect())
            })
    })
}

/// Fractions that are each positive, at most six places, summing to ≤ 1.
fn fractions(n: usize, weights: &[i64]) -> BTreeMap<MeloId, SplitFactor> {
    let w: Vec<i64> = (0..n).map(|i| weights[i % weights.len()].max(1)).collect();
    let total: i64 = w.iter().sum();
    (0..n)
        .map(|i| {
            let f = Decimal::new((w[i] * 1_000_000 / total).max(1), 6);
            (melo(i), SplitFactor::new(f).unwrap())
        })
        .collect()
}

fn participants(tenants: &[Series]) -> Vec<(MeloId, &Series)> {
    tenants
        .iter()
        .enumerate()
        .map(|(i, s)| (melo(i), s))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Every identity, for every key, in every interval — negative values
    /// included, which are clamped and never abort the run.
    #[test]
    fn the_allocation_identities_hold_for_any_community(
        (plant, tenants) in arb_community(arb_signed_kwh()),
        key in 0usize..4,
        quantity in any::<bool>(),
        weights in prop::collection::vec(1i64..100, 1..6),
    ) {
        let parts = participants(&tenants);
        let key = match key {
            0 => AllocationKey::Proportional,
            1 => AllocationKey::EqualShares,
            2 => AllocationKey::Constant { fractions: fractions(parts.len(), &weights) },
            _ => AllocationKey::Cascading {
                weights: (0..parts.len()).map(|i| (melo(i), Decimal::from(weights[i % weights.len()]))).collect(),
            },
        };
        let rounding = if quantity { ShareRounding::Quantity } else { ShareRounding::Fraction };
        let rows = allocate(plant.span().unwrap(), &plant, &parts, &key, rounding).expect("a valid key never fails");
        prop_assert_eq!(rows.len(), plant.len());

        for row in &rows {
            prop_assert_eq!(row.allocated() + row.residual, row.pool(), "conservation");
            prop_assert!(row.residual >= Decimal::ZERO, "over-allocated");
            let demand: Decimal = row.shares.iter().map(|s| s.consumption.max(Decimal::ZERO)).sum();
            prop_assert!(
                row.allocated() <= row.pool().min(demand),
                "allocated {} exceeds the § 42b Abs. 5 ceiling",
                row.allocated()
            );
            for s in &row.shares {
                prop_assert!(s.allocated >= Decimal::ZERO);
                prop_assert!(s.allocated <= s.consumption.max(Decimal::ZERO), "credited more than drawn");
                prop_assert!(s.net_grid_draw() >= Decimal::ZERO);
                prop_assert_eq!(s.clamped(), s.consumption < Decimal::ZERO);
            }
        }
    }

    /// One engine: each tenant's grid draw in the community rows is exactly
    /// what its own § 42b Berechnungsformel evaluates to.
    #[test]
    fn a_tenant_formula_and_the_community_never_disagree(
        (plant, tenants) in arb_community(arb_kwh()),
        proportional in any::<bool>(),
        weights in prop::collection::vec(1i64..100, 1..6),
    ) {
        let parts = participants(&tenants);
        let ids: Vec<MeloId> = parts.iter().map(|(m, _)| *m).collect();
        let fractions = fractions(parts.len(), &weights);
        let key = if proportional {
            AllocationKey::Proportional
        } else {
            AllocationKey::Constant { fractions: fractions.clone() }
        };
        let rows = allocate(plant.span().unwrap(), &plant, &parts, &key, ShareRounding::Fraction).unwrap();

        let sources = |m: &MeloId, d: Direction| match d {
            Direction::Export => (*m == melo(PLANT)).then_some(&plant),
            Direction::Import => parts.iter().find(|(p, _)| p == m).map(|(_, s)| *s),
        };
        for (i, tenant) in ids.iter().enumerate() {
            let formula = if proportional {
                Formula::proportional_share(*tenant, melo(PLANT), &ids).unwrap()
            } else {
                Formula::constant_share(*tenant, melo(PLANT), fractions[tenant]).unwrap()
            };
            let evaluated = formula.eval(sources).unwrap();
            for (row, iv) in rows.iter().zip(evaluated.series.iter()) {
                prop_assert_eq!(row.from, iv.from());
                let share = &row.shares[i];
                prop_assert_eq!(share.net_grid_draw(), iv.value(), "{} at {}", tenant, row.from);
            }
        }
    }

    /// Listing the participants in another order is the same community.
    #[test]
    fn the_participant_order_does_not_change_the_result(
        (plant, tenants) in arb_community(arb_kwh()),
    ) {
        let forward = participants(&tenants);
        let mut backward = forward.clone();
        backward.reverse();
        let a = allocate(plant.span().unwrap(), &plant, &forward, &AllocationKey::Proportional, ShareRounding::Fraction).unwrap();
        let b = allocate(plant.span().unwrap(), &plant, &backward, &AllocationKey::Proportional, ShareRounding::Fraction).unwrap();
        for (x, y) in a.iter().zip(&b) {
            prop_assert_eq!(x.residual, y.residual);
            for s in &x.shares {
                prop_assert_eq!(Some(s), y.share(&s.participant));
            }
        }
    }

    /// A cascade never credits a participant less than its first-pass offer
    /// allows — it only re-offers what a ceiling refused — and exhausts a pool
    /// the ceilings can hold, up to the quotient cut: a millionth per
    /// participant.
    #[test]
    fn a_cascade_dominates_its_first_pass(
        (plant, tenants) in arb_community(arb_kwh()),
    ) {
        let parts = participants(&tenants);
        let key = AllocationKey::Cascading {
            weights: (0..parts.len()).map(|i| (melo(i), Decimal::ONE)).collect(),
        };
        for row in allocate(plant.span().unwrap(), &plant, &parts, &key, ShareRounding::Fraction).unwrap() {
            for s in &row.shares {
                prop_assert!(s.allocated >= s.share.min(s.consumption), "{}", s.participant);
            }
            let demand: Decimal = row.shares.iter().map(|x| x.consumption).sum();
            let slack = Decimal::new(i64::try_from(parts.len()).unwrap(), 6);
            prop_assert!(row.allocated() + slack >= row.pool().min(demand));
        }
    }
}

#[test]
fn the_first_unavailable_quarter_names_its_source() {
    use metering::allocation::community::{AllocationError, AllocationSource};
    use metering::series::QuarterError;

    let window = (BASE, BASE + SignedDuration::from_mins(45));
    let profile = |minutes: &[i64], quality| {
        Series::new(
            Resolution::QUARTER_HOUR,
            DayBoundary::Strom,
            minutes
                .iter()
                .map(|&m| {
                    MeterInterval::quarter_hour(
                        BASE + SignedDuration::from_mins(m),
                        Decimal::ONE,
                        quality,
                    )
                    .unwrap()
                })
                .collect(),
        )
        .unwrap()
    };
    let late = profile(&[0, 15], QualityFlag::Measured);
    let early = profile(&[0, 30], QualityFlag::Substituted);
    let bad = profile(&[0, 15, 30], QualityFlag::Unknown);
    let settle = |plant: &Series, participants: &[(MeloId, &Series)]| {
        allocate(
            window,
            plant,
            participants,
            &AllocationKey::EqualShares,
            ShareRounding::Quantity,
        )
    };
    let missing = QuarterError::Missing {
        at: BASE + SignedDuration::from_mins(15),
    };
    // A global omission used to pass the matching-grid check.
    assert_eq!(
        settle(&early, &[(melo(1), &early)]),
        Err(AllocationError::Unavailable {
            meter: AllocationSource::Plant,
            reason: missing,
        })
    );
    for order in [[2, 1], [1, 2]] {
        let tenants = order.map(|id| (melo(id), &early));
        assert_eq!(
            settle(&late, &tenants),
            Err(AllocationError::Unavailable {
                meter: AllocationSource::Participant(melo(1)),
                reason: missing,
            })
        );
    }
    assert_eq!(
        settle(&late, &[(melo(2), &early), (melo(3), &bad)]),
        Err(AllocationError::Unavailable {
            meter: AllocationSource::Participant(melo(3)),
            reason: QuarterError::Unusable {
                at: BASE,
                quality: QualityFlag::Unknown
            },
        })
    );
    let hourly = Series::new(
        Resolution::Hour,
        DayBoundary::Strom,
        vec![MeterInterval::hour(BASE, Decimal::ZERO, QualityFlag::Measured).unwrap()],
    )
    .unwrap();
    assert!(matches!(
        settle(&hourly, &[(melo(1), &hourly)]),
        Err(AllocationError::Unavailable {
            meter: AllocationSource::Plant,
            reason: QuarterError::WrongGrid { at, .. }
        }) if at == BASE
    ));
}

#[test]
fn settlement_covers_only_the_requested_berlin_day() {
    for (date, quarters) in [(date(2026, 3, 29), 92), (date(2026, 10, 25), 100)] {
        let day = DayBoundary::Strom.day(date).unwrap();
        let profile = |kwh, quality| {
            Series::new(
                Resolution::QUARTER_HOUR,
                DayBoundary::Strom,
                (-1..=quarters)
                    .map(|i| {
                        let at = day.start() + SignedDuration::from_mins(i * 15);
                        let q = if i < 0 || i == quarters {
                            QualityFlag::Faulty
                        } else {
                            quality
                        };
                        MeterInterval::quarter_hour(at, kwh, q).unwrap()
                    })
                    .collect(),
            )
            .unwrap()
        };
        let plant = profile(Decimal::ONE, QualityFlag::Substituted);
        let tenant = profile(Decimal::ZERO, QualityFlag::Measured);
        let rows = allocate(
            day.range(),
            &plant,
            &[(melo(0), &tenant)],
            &AllocationKey::Proportional,
            ShareRounding::Quantity,
        )
        .unwrap();
        assert_eq!(rows.len(), quarters as usize);
        assert_eq!(
            (rows.first().unwrap().from, rows.last().unwrap().to),
            day.range()
        );
        assert!(rows.iter().all(|row| row.residual == Decimal::ONE
            && row.allocated().is_zero()
            && row.quality == QualityFlag::Substituted));
    }
}

#[test]
fn the_selected_convention_reaches_each_credit_and_the_residual() {
    let (plant, tenant) = (series(&[Decimal::TEN]), series(&[Decimal::from(4)]));
    let members = [1, 2, 3].map(|id| (melo(id), &tenant));
    for key in [AllocationKey::EqualShares, AllocationKey::Proportional] {
        for (rounding, share, residual) in [
            (ShareRounding::Quantity, 3_333_333, 1),
            (ShareRounding::Fraction, 3_333_330, 10),
        ] {
            let rows = allocate(
                (BASE, BASE + SignedDuration::from_mins(15)),
                &plant,
                &members,
                &key,
                rounding,
            )
            .unwrap();
            let row = &rows[0];
            assert!(
                row.shares
                    .iter()
                    .all(|s| s.allocated == Decimal::new(share, 6))
            );
            assert_eq!(row.residual, Decimal::new(residual, 6));
            assert_eq!(row.allocated() + row.residual, Decimal::TEN);
        }
    }
}

fn exact_sum(values: impl Iterator<Item = Decimal>) -> Decimal {
    // Every generated value has three places and the sums stay small, so
    // Decimal's own addition is exact here and serves as the oracle.
    values.fold(Decimal::ZERO, |a, v| a.checked_add(v).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// The window totals are the sums of the rows, the window identity holds,
    /// and the result names what was asked.
    #[test]
    fn window_totals_are_the_sums_of_the_rows(
        (plant, tenants) in arb_community(arb_signed_kwh()),
        key in 0usize..2,
        quantity in any::<bool>(),
    ) {
        let parts = participants(&tenants);
        let key = if key == 0 { AllocationKey::Proportional } else { AllocationKey::EqualShares };
        let rounding = if quantity { ShareRounding::Quantity } else { ShareRounding::Fraction };
        let window = plant.span().unwrap();
        let out = allocate(window, &plant, &parts, &key, rounding).unwrap();
        prop_assert_eq!(out.window(), window);
        prop_assert_eq!(out.rounding(), rounding);

        let t = out.totals();
        prop_assert_eq!(t.generation, exact_sum(out.iter().map(|r| r.generation)));
        prop_assert_eq!(t.pool, exact_sum(out.iter().map(|r| r.pool())));
        prop_assert_eq!(t.residual, exact_sum(out.iter().map(|r| r.residual)));
        prop_assert_eq!(t.allocated + t.residual, t.pool, "window conservation");
        prop_assert_eq!(t.participants.len(), parts.len());
        for (i, (id, _)) in parts.iter().enumerate() {
            let p = out.participant(id).unwrap();
            prop_assert_eq!(&t.participants[i], p, "in the order supplied");
            prop_assert_eq!(p.consumption, exact_sum(out.iter().map(|r| r.shares[i].consumption)));
            prop_assert_eq!(p.allocated, exact_sum(out.iter().map(|r| r.shares[i].allocated)));
            prop_assert_eq!(p.net_grid_draw, exact_sum(out.iter().map(|r| r.shares[i].net_grid_draw())));
        }
        prop_assert_eq!(t.allocated, exact_sum(t.participants.iter().map(|p| p.allocated)));
    }
}

/// Two quarters of `Decimal::MAX` consumption fit in each row and not in
/// the window: the participant's total is refused, never saturated.
#[test]
fn a_window_total_beyond_the_decimal_range_is_refused() {
    use metering::allocation::community::{AllocationError, AllocationSource};
    let plant = series(&[Decimal::ZERO, Decimal::ZERO]);
    let tenant = series(&[Decimal::MAX, Decimal::MAX]);
    let err = allocate(
        plant.span().unwrap(),
        &plant,
        &[(melo(1), &tenant)],
        &AllocationKey::Proportional,
        ShareRounding::Quantity,
    )
    .unwrap_err();
    assert_eq!(
        err,
        AllocationError::TotalOverflow {
            meter: AllocationSource::Participant(melo(1))
        }
    );
}

/// Mixed scales: a sum that fits is kept to the last digit, and one that
/// needs more than 28 significant digits — where Decimal's own `+` would
/// round — is refused.
#[test]
fn mixed_scale_totals_are_exact_or_refused() {
    use metering::allocation::community::{AllocationError, AllocationSource};
    let total = |values: &[Decimal]| {
        let plant = series(&vec![Decimal::ZERO; values.len()]);
        let tenant = series(values);
        allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &tenant)],
            &AllocationKey::Proportional,
            ShareRounding::Quantity,
        )
        .map(|out| out.totals().participants[0].consumption)
    };
    assert_eq!(
        total(&[Decimal::new(1, 27), Decimal::ONE]),
        Ok(Decimal::from_str_exact("1.000000000000000000000000001").unwrap())
    );
    let (big, small) = (
        Decimal::from(10_i64.pow(18)) * Decimal::from(100),
        Decimal::new(1, 20),
    );
    assert_eq!(big + small, big, "Decimal's own addition rounds this sum");
    assert_eq!(
        total(&[big, small]),
        Err(AllocationError::TotalOverflow {
            meter: AllocationSource::Participant(melo(1))
        })
    );
}

/// No participant: the plant's totals alone, all of the pool residual.
#[test]
fn an_empty_roster_leaves_the_whole_pool_residual() {
    let plant = series(&[Decimal::new(25, 1), Decimal::new(-1, 0)]);
    let out = allocate(
        plant.span().unwrap(),
        &plant,
        &[],
        &AllocationKey::EqualShares,
        ShareRounding::Quantity,
    )
    .unwrap();
    let t = out.totals();
    assert_eq!(t.generation, Decimal::new(15, 1));
    assert_eq!(t.pool, Decimal::new(25, 1));
    assert_eq!(t.residual, t.pool);
    assert!(t.participants.is_empty());
}

/// The places of a credited quantity follow from its key and rounding, as
/// `ShareRounding` documents: six only under `Quantity` and for a cascade.
#[test]
fn credited_quantities_carry_the_places_of_their_key_and_rounding() {
    let window = (BASE, BASE + SignedDuration::from_mins(15));
    let plant = series(&[Decimal::new(1037, 2)]);
    let hundred = series(&[Decimal::ONE_HUNDRED]);
    let members = [1, 2, 3].map(|id| (melo(id), &hundred));
    let credited = |key: &AllocationKey, rounding| {
        let rows = allocate(window, &plant, &members, key, rounding).unwrap();
        let row = &rows[0];
        assert_eq!(row.allocated() + row.residual, row.pool());
        row.shares[0].allocated
    };

    let quantity = credited(&AllocationKey::Proportional, ShareRounding::Quantity);
    assert_eq!(
        (quantity, quantity.scale()),
        (Decimal::new(3_456_666, 6), 6)
    );

    // 0.333333 × 10.37: six places of fraction plus the pool's two.
    let fraction = credited(&AllocationKey::Proportional, ShareRounding::Fraction);
    assert_eq!(
        (fraction, fraction.scale()),
        (Decimal::new(345_666_321, 8), 8)
    );

    let factor = SplitFactor::new(Decimal::new(123_457, 6)).unwrap();
    let constant = AllocationKey::Constant {
        fractions: (1..=3).map(|id| (melo(id), factor)).collect(),
    };
    let product = credited(&constant, ShareRounding::Quantity);
    assert_eq!(
        (product, product.scale()),
        (Decimal::new(128_024_909, 8), 8)
    );

    let cascade = AllocationKey::Cascading {
        weights: (1..=3).map(|id| (melo(id), Decimal::ONE)).collect(),
    };
    let offered = credited(&cascade, ShareRounding::Quantity);
    assert_eq!((offered, offered.scale()), (Decimal::new(3_456_666, 6), 6));

    // A share capped at consumption is credited the consumption, at its places.
    let small = series(&[Decimal::new(12_345_678, 8)]);
    let capped = [(melo(1), &small)];
    let rows = allocate(
        window,
        &plant,
        &capped,
        &AllocationKey::Proportional,
        ShareRounding::Quantity,
    )
    .unwrap();
    let share = &rows[0].shares[0];
    assert!(share.capped());
    assert_eq!(
        (share.allocated, share.allocated.scale()),
        (Decimal::new(12_345_678, 8), 8)
    );
}

/// A participant named twice in a key is refused, not settled by the last entry.
#[cfg(feature = "serde")]
#[test]
fn a_repeated_participant_in_a_key_is_refused() {
    let id = "DE0001234567890000000000000000001";
    for (kind, field) in [("CONSTANT", "fractions"), ("CASCADING", "weights")] {
        let json = |entries: &str| format!(r#"{{"kind":"{kind}","{field}":{{{entries}}}}}"#);
        let once = json(&format!(r#""{id}":"0.6""#));
        assert!(serde_json::from_str::<AllocationKey>(&once).is_ok());
        let twice = json(&format!(r#""{id}":"0.6","{id}":"0.3""#));
        assert!(serde_json::from_str::<AllocationKey>(&twice).is_err());
    }
}
