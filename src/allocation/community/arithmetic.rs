//! Exact intermediates for a six-place allocation. Decimal multiplication and
//! even addition may silently round to fit a 96-bit mantissa. Integer division
//! of non-negative operands gives the specified truncation directly.
//!
//! A Decimal at a shared scale of up to 28 needs at most 190 bits. Two such
//! operands therefore multiply in 380 bits, and summing a slice adds at most
//! `usize::BITS` bits. `U512` leaves room for scaling to millionths as well.

use bnum::types::U512;
use rust_decimal::Decimal;

use super::ShareRounding;
use crate::precision::{ALLOCATION_DP, FORMULA_QUOTIENT_DP};

const TEN: U512 = U512::from_digit(10);

fn coefficient(value: Decimal) -> U512 {
    U512::from(value.mantissa().unsigned_abs())
}

fn units(value: Decimal, scale: u32) -> U512 {
    coefficient(value) * TEN.pow(scale - value.scale())
}

/// Recover an exact Decimal; discard only redundant trailing zeros.
fn decimal(mut value: U512, mut scale: u32) -> Option<Decimal> {
    while scale > Decimal::MAX_SCALE || value.bits() > 96 {
        if scale == 0 || value % TEN != U512::ZERO {
            return None;
        }
        value /= TEN;
        scale -= 1;
    }
    let exact = Decimal::try_from_i128_with_scale(i128::try_from(value).ok()?, scale).ok()?;
    Some(exact.normalize())
}

pub(super) fn product(lhs: Decimal, rhs: Decimal) -> Option<Decimal> {
    decimal(
        coefficient(lhs) * coefficient(rhs),
        lhs.scale() + rhs.scale(),
    )
}

fn common_units(values: &[Decimal]) -> Vec<U512> {
    let scale = values.iter().map(Decimal::scale).max().unwrap_or(0);
    values.iter().map(|v| units(*v, scale)).collect()
}

fn offer(pool: Decimal, weight: U512, total: U512, rounding: ShareRounding) -> Option<Decimal> {
    if total == U512::ZERO {
        return Some(Decimal::ZERO);
    }
    match rounding {
        ShareRounding::Fraction => {
            let fraction = weight * TEN.pow(FORMULA_QUOTIENT_DP) / total;
            decimal(
                fraction * coefficient(pool),
                FORMULA_QUOTIENT_DP + pool.scale(),
            )
        }
        ShareRounding::Quantity => {
            let numerator = coefficient(pool) * weight * TEN.pow(ALLOCATION_DP);
            let denominator = total * TEN.pow(pool.scale());
            decimal(numerator / denominator, ALLOCATION_DP)
        }
    }
}

pub(super) fn equal(pool: Decimal, count: usize, rounding: ShareRounding) -> Option<Vec<Decimal>> {
    let share = offer(pool, U512::ONE, U512::from(count), rounding)?;
    Some(vec![share; count])
}

pub(super) fn proportional(
    pool: Decimal,
    consumption: &[Decimal],
    rounding: ShareRounding,
) -> Option<Vec<Decimal>> {
    let weights = common_units(consumption);
    let total = weights.iter().copied().sum();
    weights
        .into_iter()
        .map(|w| offer(pool, w, total, rounding))
        .collect()
}

/// A participant's non-negative net draw is exposed as an infallible Decimal.
pub(super) fn check_net_draw(cap: Decimal, credit: Decimal) -> Option<()> {
    // With a common or finer cap scale, the difference fits in its mantissa.
    if cap.scale() < credit.scale() {
        let scale = credit.scale();
        decimal(units(cap, scale) - coefficient(credit), scale)?;
    }
    Some(())
}

/// Both the credited total and the residual must be representable on a row.
pub(super) fn residual(pool: Decimal, allocated: &[Decimal]) -> Option<Decimal> {
    let scale = allocated
        .iter()
        .map(Decimal::scale)
        .fold(pool.scale(), u32::max);
    let taken: U512 = allocated.iter().map(|v| units(*v, scale)).sum();
    decimal(taken, scale)?;
    decimal(units(pool, scale).checked_sub(taken)?, scale)
}

/// The exact sum of signed values at their common scale; `None` when the sum
/// is not a Decimal. A slice of a month's quarters adds a dozen bits to the
/// 190 a Decimal needs, far inside `U512`.
pub(super) fn sum(values: &[Decimal]) -> Option<Decimal> {
    let scale = values.iter().map(Decimal::scale).max().unwrap_or(0);
    let (mut positive, mut negative) = (U512::ZERO, U512::ZERO);
    for value in values {
        let units = units(*value, scale);
        if value.is_sign_negative() {
            negative += units;
        } else {
            positive += units;
        }
    }
    if positive >= negative {
        decimal(positive - negative, scale)
    } else {
        decimal(negative - positive, scale).map(|magnitude| -magnitude)
    }
}

/// Offer the remaining pool by weight; re-offer what a cap refused. Keep the
/// running pool in exact units even when individual caps have sub-micro kWh.
pub(super) fn cascade(
    pool: Decimal,
    weights: &[Decimal],
    caps: &[Decimal],
) -> Option<(Vec<Decimal>, Vec<Decimal>)> {
    let scale = caps
        .iter()
        .map(Decimal::scale)
        .fold(pool.scale().max(ALLOCATION_DP), u32::max);
    let micro = TEN.pow(scale - ALLOCATION_DP);
    let mut weights = common_units(weights);
    let caps: Vec<_> = caps.iter().map(|v| units(*v, scale)).collect();
    let mut credits = vec![U512::ZERO; caps.len()];
    let mut nominal = Vec::with_capacity(caps.len());
    let mut remaining = units(pool, scale);
    loop {
        let total: U512 = weights.iter().copied().sum();
        let first = nominal.is_empty();
        let mut moved = U512::ZERO;
        for ((weight, cap), credited) in weights.iter_mut().zip(&caps).zip(&mut credits) {
            let millionths = if total == U512::ZERO {
                U512::ZERO
            } else {
                remaining * *weight / total / micro
            };
            let offered = millionths * micro;
            if first {
                nominal.push(decimal(millionths, ALLOCATION_DP)?);
            }
            let give = offered.min(*cap - *credited);
            if give < offered {
                *weight = U512::ZERO;
            }
            *credited += give;
            moved += give;
        }
        if moved == U512::ZERO {
            break;
        }
        remaining -= moved;
    }
    let allocated = credits
        .into_iter()
        .map(|v| decimal(v, scale))
        .collect::<Option<_>>()?;
    Some((nominal, allocated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dec;
    use proptest::prelude::*;

    #[test]
    fn three_way_split_distinguishes_quantity_from_fraction() {
        for (policy, share, rest) in [
            (ShareRounding::Fraction, dec!(3.333330), dec!(0.000010)),
            (ShareRounding::Quantity, dec!(3.333333), dec!(0.000001)),
        ] {
            let expected = vec![share; 3];
            assert_eq!(equal(dec!(10), 3, policy), Some(expected.clone()));
            assert_eq!(
                proportional(dec!(10), &[dec!(4); 3], policy),
                Some(expected.clone())
            );
            assert_eq!(residual(dec!(10), &expected), Some(rest));
        }
    }

    #[test]
    fn a_rounded_intermediate_must_never_credit_the_next_millionth() {
        let pool = dec!(0.0000009999999999999999999999);
        let weights = [dec!(0.1)];
        assert_eq!(
            proportional(pool, &weights, ShareRounding::Quantity),
            Some(vec![Decimal::ZERO])
        );
        assert_eq!(
            equal(pool, 1, ShareRounding::Quantity),
            Some(vec![Decimal::ZERO])
        );
        assert_eq!(
            cascade(pool, &weights, &weights),
            Some((vec![Decimal::ZERO], vec![Decimal::ZERO]))
        );
        assert_eq!(residual(pool, &[Decimal::ZERO]), Some(pool));
    }

    #[test]
    fn exact_intermediates_can_exceed_the_decimal_range() {
        let caps = [Decimal::MAX; 2];
        for policy in [ShareRounding::Quantity, ShareRounding::Fraction] {
            assert_eq!(
                proportional(dec!(10), &caps, policy),
                Some(vec![dec!(5); 2])
            );
        }
        assert_eq!(
            cascade(dec!(10), &caps, &caps),
            Some((vec![dec!(5); 2], vec![dec!(5); 2]))
        );
        assert_eq!(
            equal(Decimal::MAX, 1, ShareRounding::Quantity),
            Some(vec![Decimal::MAX])
        );
        // The half of this odd 96-bit integer needs a 97th mantissa bit.
        assert_eq!(equal(Decimal::MAX, 2, ShareRounding::Quantity), None);
    }

    #[test]
    fn an_unrepresentable_residual_or_total_is_refused() {
        let tiny = dec!(0.0000000000000000000000000001);
        assert_eq!(residual(Decimal::MAX, &[tiny]), None);
        assert_eq!(residual(Decimal::MAX, &[Decimal::MAX, tiny]), None);
        assert_eq!(residual(dec!(0.000001), &[dec!(0.000002)]), None);
    }

    #[test]
    fn every_key_refuses_an_unrepresentable_participant_net_draw() {
        use crate::MeloId;
        use crate::allocation::community::{AllocationKey, divide};
        use crate::allocation::formula::SplitFactor;
        let id: MeloId = "DE0001234567890000000000000000001".parse().unwrap();
        let keys = [
            AllocationKey::EqualShares,
            AllocationKey::Proportional,
            AllocationKey::Cascading {
                weights: [(id, Decimal::ONE)].into(),
            },
            AllocationKey::Constant {
                fractions: [(id, SplitFactor::new(Decimal::ONE).unwrap())].into(),
            },
        ];
        for key in &keys {
            for policy in [ShareRounding::Fraction, ShareRounding::Quantity] {
                assert_eq!(
                    divide(dec!(3.333333), &[id], &[Decimal::MAX], key, policy),
                    None
                );
                let (_, credits) = divide(dec!(3), &[id], &[Decimal::MAX], key, policy).unwrap();
                assert_eq!(credits, [dec!(3)]);
            }
        }
    }

    proptest! {
        /// The oracle works with integer Wh and millionths of a kWh. Inputs
        /// fit in u128 so its divisions are independent of the wide arithmetic.
        #[test]
        fn unequal_weights_agree_with_integer_wh(
            pool_wh in 0_u64..1_000_000,
            weights in proptest::collection::vec(0_u64..1_000_000, 1..10),
        ) {
            let pool = Decimal::new(i64::try_from(pool_wh).unwrap(), 3);
            let caps: Vec<_> = weights.iter().map(|v| Decimal::new(i64::try_from(*v).unwrap(), 3)).collect();
            let total: u128 = weights.iter().map(|v| u128::from(*v)).sum();
            for policy in [ShareRounding::Quantity, ShareRounding::Fraction] {
                let shares = proportional(pool, &caps, policy).unwrap();
                for (share, w) in shares.iter().zip(&weights) {
                    let w = u128::from(*w);
                    let (mantissa, scale) = match policy {
                        ShareRounding::Quantity => {
                            let micro_kwh = (u128::from(pool_wh) * 1_000 * w).checked_div(total).unwrap_or(0);
                            (micro_kwh, 6)
                        }
                        ShareRounding::Fraction => {
                            let fraction = (w * 1_000_000).checked_div(total).unwrap_or(0);
                            (fraction * u128::from(pool_wh), 9)
                        }
                    };
                    prop_assert_eq!(*share, Decimal::from_i128_with_scale(i128::try_from(mantissa).unwrap(), scale));
                }
            }
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn rounding_policy_has_an_explicit_wire_name() {
        for (policy, token) in [
            (ShareRounding::Fraction, "FRACTION"),
            (ShareRounding::Quantity, "QUANTITY"),
        ] {
            assert_eq!(serde_json::to_value(policy).unwrap(), token);
            assert_eq!(
                serde_json::from_value::<ShareRounding>(serde_json::json!(token)).unwrap(),
                policy
            );
        }
    }
}
