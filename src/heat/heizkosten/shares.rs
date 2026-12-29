//! Exact user fractions for one heating or warm-water cost pool over one billing period.

use std::fmt;

use bnum::{cast::As, n, types::U1024};
use rust_decimal::{Decimal, RoundingStrategy};

use crate::dec;
use crate::decimal::exact;

/// A reduced nonnegative fraction, e.g. `1/3`. Both components are exact integers.
/// Multiply the eventual amount by the numerator before dividing by the denominator.
/// With the `serde` feature, serializes as decimal strings in `numerator` and `denominator`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CostShare {
    numerator: U1024,
    denominator: U1024,
}

impl CostShare {
    fn new(numerator: U1024, denominator: U1024) -> Self {
        debug_assert!(denominator > n!(0) && numerator <= denominator);
        let (mut a, mut b) = (denominator, numerator);
        while b != n!(0) {
            (a, b) = (b, a % b);
        }
        Self {
            numerator: numerator / a,
            denominator: denominator / a,
        }
    }

    /// The numerator of the reduced fraction.
    #[must_use]
    pub const fn numerator(self) -> U1024 {
        self.numerator
    }

    /// The positive denominator of the reduced fraction.
    #[must_use]
    pub const fn denominator(self) -> U1024 {
        self.denominator
    }

    /// `value × self`, rounded once to `dp` places by `strategy`; the result
    /// has scale `dp`. Both are the caller's: a statement owns its rounding.
    ///
    /// The product is formed exactly, so every strategy rounds the true value,
    /// never a rounded intermediate. `None` when `dp` exceeds 28 or the result
    /// is outside `Decimal`.
    ///
    /// ```
    /// use metering::dec;
    /// use metering::heat::heizkosten::{ConsumptionRate, HeatService, UnitInput, cost_shares};
    /// use metering::rust_decimal::RoundingStrategy;
    ///
    /// let users = [UnitInput::measured(dec!(40), dec!(10)), UnitInput::measured(dec!(80), dec!(40))];
    /// let split = cost_shares(HeatService::HotWater, ConsumptionRate::Standard(dec!(0.60)), &users)?;
    /// // 19/75 of 1 234.57 = 312.757733…
    /// let euros = split.shares[0].of(dec!(1234.57), 2, RoundingStrategy::MidpointAwayFromZero);
    /// assert_eq!(euros, Some(dec!(312.76)));
    /// # Ok::<(), metering::heat::heizkosten::CostShareError>(())
    /// ```
    #[must_use]
    pub fn of(self, value: Decimal, dp: u32, strategy: RoundingStrategy) -> Option<Decimal> {
        if dp > Decimal::MAX_SCALE {
            return None;
        }
        // |value| × n × 10^dp / (d × 10^scale) = quotient + remainder / divisor.
        let dividend =
            value.mantissa().unsigned_abs().as_::<U1024>() * self.numerator * n!(10).pow(dp);
        let divisor = self.denominator * n!(10).pow(value.scale());
        let (quotient, remainder) = (dividend / divisor, dividend % divisor);
        let negative = value.is_sign_negative();
        let twice = remainder * n!(2);
        let odd = quotient % n!(2) == n!(1);
        #[allow(deprecated)] // the old names round as their successors
        let away = remainder != n!(0)
            && match strategy {
                RoundingStrategy::ToZero | RoundingStrategy::RoundDown => false,
                RoundingStrategy::AwayFromZero | RoundingStrategy::RoundUp => true,
                RoundingStrategy::ToNegativeInfinity => negative,
                RoundingStrategy::ToPositiveInfinity => !negative,
                RoundingStrategy::MidpointAwayFromZero | RoundingStrategy::RoundHalfUp => {
                    twice >= divisor
                }
                RoundingStrategy::MidpointTowardZero | RoundingStrategy::RoundHalfDown => {
                    twice > divisor
                }
                RoundingStrategy::MidpointNearestEven | RoundingStrategy::BankersRounding => {
                    twice > divisor || (twice == divisor && odd)
                }
            };
        let magnitude = i128::try_from(quotient + U1024::from(away)).ok()?;
        Decimal::try_from_i128_with_scale(if negative { -magnitude } else { magnitude }, dp).ok()
    }
}

impl fmt::Display for CostShare {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.numerator, self.denominator)
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for CostShare {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut fraction = serializer.serialize_struct("CostShare", 2)?;
        fraction.serialize_field("numerator", &self.numerator.to_string())?;
        fraction.serialize_field("denominator", &self.denominator.to_string())?;
        fraction.end()
    }
}

/// Fixed-cost basis for heating under HeizkostenV § 7 Abs. 1 Satz 5.
/// The caller may use just the heated rooms, consistently across the roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedBasis {
    /// Residential or usable floor area, m².
    FloorArea,
    /// Enclosed volume, m³.
    EnclosedVolume,
}

/// Which costs are being shared. For hot water (§ 8) the fixed measure is always area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeatService {
    /// Central heating operated for the building (§ 7 Abs. 1).
    CentralHeating {
        /// Unit for all fixed and affected measures.
        fixed_basis: FixedBasis,
        /// Building fails the requirements of the Wärmeschutzverordnung of 16 August 1994.
        below_1994_insulation_standard: bool,
        /// The building has oil or gas heating.
        oil_or_gas_heating: bool,
        /// The exposed heat-distribution pipes are predominantly insulated.
        exposed_pipes_mostly_insulated: bool,
    },
    /// Supplied heat (§ 7 Abs. 3 applies Abs. 1 Satz 1 and 3–5).
    SuppliedHeat(FixedBasis),
    /// Central or supplied hot water (§ 8 Abs. 1 and 3).
    HotWater,
}

impl HeatService {
    /// Basis to which all fixed and affected measures refer.
    #[must_use]
    pub const fn fixed_basis(self) -> FixedBasis {
        match self {
            Self::CentralHeating { fixed_basis, .. } | Self::SuppliedHeat(fixed_basis) => {
                fixed_basis
            }
            Self::HotWater => FixedBasis::FloorArea,
        }
    }

    /// The consumption fraction the law applies to `choice` for this service,
    /// and why: the § 7 Abs. 1 Satz 1 or § 8 Abs. 1 band, the 70 % of § 7
    /// Abs. 1 Satz 2, or a § 10 agreement. No roster is needed.
    ///
    /// § 9a Abs. 2 is not decided here: the roster can still make the whole
    /// pool fixed-only, so read the rule a statement prints from
    /// [`CostAllocation::rule`]. [`cost_shares`] starts from this answer.
    ///
    /// ```
    /// use metering::dec;
    /// use metering::heat::heizkosten::{ConsumptionRate, FixedBasis, HeatService, ShareRule};
    ///
    /// let old_gas_building = HeatService::CentralHeating {
    ///     fixed_basis: FixedBasis::FloorArea,
    ///     below_1994_insulation_standard: true,
    ///     oil_or_gas_heating: true,
    ///     exposed_pipes_mostly_insulated: true,
    /// };
    /// let (rate, rule) = old_gas_building.consumption_rate(ConsumptionRate::Standard(dec!(0.50)))?;
    /// assert_eq!((rate, rule), (dec!(0.70), ShareRule::MandatorySeventyPercent));
    /// # Ok::<(), metering::heat::heizkosten::CostShareError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`CostShareError::InvalidRate`] for an ordinary choice outside
    /// 0.50–0.70, for every service, or an agreement not above 0.70 or above one.
    pub fn consumption_rate(
        self,
        choice: ConsumptionRate,
    ) -> Result<(Decimal, ShareRule), CostShareError> {
        let mandatory = matches!(
            self,
            Self::CentralHeating {
                below_1994_insulation_standard: true,
                oil_or_gas_heating: true,
                exposed_pipes_mostly_insulated: true,
                ..
            }
        );
        let maximum = dec!(0.70);
        match choice {
            ConsumptionRate::Standard(rate) if (dec!(0.50)..=maximum).contains(&rate) => {
                Ok(if mandatory {
                    (maximum, ShareRule::MandatorySeventyPercent)
                } else {
                    (rate, ShareRule::Standard)
                })
            }
            ConsumptionRate::HigherAgreement(rate) if rate > maximum && rate <= Decimal::ONE => {
                Ok((rate, ShareRule::HigherAgreement))
            }
            ConsumptionRate::Standard(rate) | ConsumptionRate::HigherAgreement(rate) => {
                Err(CostShareError::InvalidRate(rate))
            }
        }
    }
}

/// Choice of consumption fraction for this service, expressed in the interval 0–1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsumptionRate {
    /// Ordinary choice under § 7 Abs. 1 Satz 1 or § 8 Abs. 1, inclusive
    /// 0.50–0.70, checked for every service. Within the band, the 70 % of
    /// § 7 Abs. 1 Satz 2 replaces it where that sentence applies; outside it,
    /// the choice is refused there too.
    Standard(Decimal),
    /// Higher contractual fraction preserved by § 10, strictly above 0.70 through 1.
    HigherAgreement(Decimal),
}

/// Legal reason for the consumption fraction actually applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShareRule {
    /// Ordinary heating or warm-water allocation (§ 7 Abs. 1 Satz 1, Abs. 3 or § 8 Abs. 1, 3).
    Standard,
    /// Central heating subject to the 70% requirement (§ 7 Abs. 1 Satz 2).
    MandatorySeventyPercent,
    /// Higher share agreed for this service (§ 10).
    HigherAgreement,
    /// More than one quarter of the applicable fixed measure is affected (§ 9a Abs. 2).
    FixedOnly,
}

/// A user's quantities in one cost pool and period. Provide the full roster in one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitInput {
    /// Residential/usable floor area or enclosed volume as selected by the service.
    pub fixed_measure: Decimal,
    /// Recorded consumption, including a technical determination under § 7 Abs. 1
    /// Sätze 3–4 or an admitted estimate under § 9a Abs. 1.
    /// May be absent when § 9a Abs. 2 makes the whole allocation fixed-only.
    pub consumption: Option<Decimal>,
    /// Part of `fixed_measure` affected by a § 9a Abs. 1 measurement failure, in the same unit.
    pub affected_measure: Decimal,
}

impl UnitInput {
    /// Ordinary measured consumption. No part of the fixed measure is affected.
    #[must_use]
    pub const fn measured(fixed_measure: Decimal, consumption: Decimal) -> Self {
        Self {
            fixed_measure,
            consumption: Some(consumption),
            affected_measure: Decimal::ZERO,
        }
    }
}

/// The applied fraction, its reason and the exact share of each user.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct CostAllocation {
    /// Service and statutory fixed measure used for this allocation.
    pub service: HeatService,
    /// Actual consumption fraction, including statutory overrides.
    pub consumption_rate: Decimal,
    /// Why the fraction was used.
    pub rule: ShareRule,
    /// User fractions, in input order. Their exact sum is one.
    pub shares: Vec<CostShare>,
    /// Each user's fraction of the consumption part, `v_i / V`, in input
    /// order; their sum is one. `None` when the part carries no weight
    /// (`consumption_rate` is zero).
    pub consumption_shares: Option<Vec<CostShare>>,
    /// Each user's fraction of the part by area or volume, `f_i / F`, in input
    /// order; their sum is one. `None` when the part carries no weight
    /// (`consumption_rate` is one).
    ///
    /// Every share is `rate × consumption + (1 − rate) × fixed`, exactly.
    pub fixed_shares: Option<Vec<CostShare>>,
}

/// Why a heating or warm-water cost pool cannot be divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CostShareError {
    /// Outside the band for the named legal basis.
    #[error("consumption fraction {0} is outside the range for its basis")]
    InvalidRate(Decimal),
    /// Negative consumption, negative fixed measure or an affected part outside the user's measure.
    #[error("invalid consumption or area/volume at roster index {0}")]
    InvalidUnitInput(usize),
    /// A user has no consumption value for an allocation that needs one.
    #[error("missing consumption at roster index {0}")]
    MissingConsumption(usize),
    /// The fixed measure must have a positive total for a fixed component.
    #[error("the total area or volume for the fixed component is zero")]
    ZeroFixedTotal,
    /// The consumption must have a positive total for a consumption component.
    #[error("the total consumption for the consumption component is zero")]
    ZeroConsumptionTotal,
}

// Common scale 28 keeps differently scaled input exact. A coefficient occupies at most
// 190 bits and a slice total at most 254. The combined denominator uses at most
// 254 + 254 + 94 bits; its numerator is bounded by the same denominator.
fn units(value: Decimal) -> U1024 {
    exact::units(value, Decimal::MAX_SCALE).as_()
}

fn exceeds_estimation_limit(affected_measure: U1024, total: U1024) -> bool {
    affected_measure * n!(100)
        > total
            * super::SCHAETZGRENZE_PROZENT
                .mantissa()
                .unsigned_abs()
                .as_::<U1024>()
}

pub(super) fn affected_share(affected_measure: Decimal, total: Decimal) -> Option<CostShare> {
    let (part, whole) = (units(affected_measure), units(total));
    (!exceeds_estimation_limit(part, whole)).then(|| CostShare::new(part, whole))
}

/// Divide one cost pool under HeizkostenV §§ 7–8. Each share is the weighted sum of
/// the user's consumption fraction and fixed-measure fraction. Above the § 9a Abs. 2
/// threshold the entire pool follows the fixed measure. Exactly 25% admits estimation.
/// Provide one row per user, with all consumption in one comparable unit.
///
/// # Examples
///
/// Two users share one hot-water cost pool with a 60% consumption rate.
///
/// ```
/// use metering::dec;
/// use metering::heat::heizkosten::{cost_shares, ConsumptionRate, HeatService, UnitInput};
///
/// let units = [UnitInput::measured(dec!(40), dec!(10)), UnitInput::measured(dec!(80), dec!(40))];
/// let result = cost_shares(HeatService::HotWater, ConsumptionRate::Standard(dec!(0.60)), &units)?;
/// assert_eq!(result.shares[0].to_string(), "19/75");
/// # Ok::<(), metering::heat::heizkosten::CostShareError>(())
/// ```
///
/// # Errors
///
/// `users` is one group measured alike. Where § 6 Abs. 2 splits a building into
/// groups first, divide the pool between the groups, then call this per group.
///
/// Refuses invalid rates or quantities, missing required consumption and a zero total
/// for either component carrying weight. A zero-weight component needs no denominator.
pub fn cost_shares(
    service: HeatService,
    choice: ConsumptionRate,
    users: &[UnitInput],
) -> Result<CostAllocation, CostShareError> {
    let (mut rate, mut rule) = service.consumption_rate(choice)?;
    let mut fixed_total = n!(0);
    let mut affected_measure = n!(0);
    let mut consumption_total = n!(0);
    for (index, row) in users.iter().enumerate() {
        if row.fixed_measure < Decimal::ZERO
            || row.affected_measure < Decimal::ZERO
            || row.affected_measure > row.fixed_measure
            || row.consumption.is_some_and(|v| v < Decimal::ZERO)
        {
            return Err(CostShareError::InvalidUnitInput(index));
        }
        fixed_total += units(row.fixed_measure);
        affected_measure += units(row.affected_measure);
        consumption_total += row.consumption.map(units).unwrap_or_default();
    }

    if exceeds_estimation_limit(affected_measure, fixed_total) {
        rate = Decimal::ZERO;
        rule = ShareRule::FixedOnly;
    }
    if rate < Decimal::ONE && fixed_total == n!(0) {
        return Err(CostShareError::ZeroFixedTotal);
    }
    if rate > Decimal::ZERO {
        if let Some(index) = users.iter().position(|row| row.consumption.is_none()) {
            return Err(CostShareError::MissingConsumption(index));
        }
        if consumption_total == n!(0) {
            return Err(CostShareError::ZeroConsumptionTotal);
        }
    }

    // A component with zero weight can have an empty denominator. A unit
    // multiplier then cancels on both sides of the common fraction.
    let consumption_denominator = consumption_total.max(n!(1));
    let fixed_denominator = fixed_total.max(n!(1));
    let scale = n!(10).pow(rate.scale());
    let rate_units = rate.mantissa().unsigned_abs().as_::<U1024>();
    let consumption_factor = rate_units * fixed_denominator;
    let fixed_factor = (scale - rate_units) * consumption_denominator;
    let denominator = scale * consumption_denominator * fixed_denominator;
    let shares = users
        .iter()
        .map(|row| {
            let v = row.consumption.map(units).unwrap_or_default();
            CostShare::new(
                v * consumption_factor + units(row.fixed_measure) * fixed_factor,
                denominator,
            )
        })
        .collect();
    let part = |weighted: bool, value: fn(&UnitInput) -> U1024, total: U1024| {
        weighted.then(|| {
            users
                .iter()
                .map(|row| CostShare::new(value(row), total))
                .collect()
        })
    };
    Ok(CostAllocation {
        service,
        consumption_rate: rate,
        rule,
        shares,
        consumption_shares: part(
            rate > Decimal::ZERO,
            |row| row.consumption.map(units).unwrap_or_default(),
            consumption_total,
        ),
        fixed_shares: part(
            rate < Decimal::ONE,
            |row| units(row.fixed_measure),
            fixed_total,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heat::heizkosten::{Schaetzgrundlage, SchaetzungError, verbrauchsschaetzung};

    fn central(wschv: bool, gas: bool, insulated: bool) -> HeatService {
        HeatService::CentralHeating {
            fixed_basis: FixedBasis::EnclosedVolume,
            below_1994_insulation_standard: wschv,
            oil_or_gas_heating: gas,
            exposed_pipes_mostly_insulated: insulated,
        }
    }

    fn fractions(allocation: &CostAllocation) -> Vec<String> {
        allocation.shares.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn exact_user_fractions_mix_consumption_and_fixed_measure() {
        let a = UnitInput::measured(dec!(1), dec!(2));
        let b = UnitInput::measured(dec!(2), dec!(8));
        let choice = ConsumptionRate::Standard(dec!(0.60));
        let out = cost_shares(HeatService::HotWater, choice, &[a, b]).unwrap();
        // 3/5 × 1/5 + 2/5 × 1/3 = 19/75; the second user gets the complement.
        assert_eq!(fractions(&out), ["19/75", "56/75"]);
        assert_eq!(out.service.fixed_basis(), FixedBasis::FloorArea);
        let swapped = cost_shares(HeatService::HotWater, choice, &[b, a]).unwrap();
        assert_eq!(fractions(&swapped), ["56/75", "19/75"]);
    }

    proptest::proptest! {
        #[test]
        fn the_rosters_fractions_sum_to_one_without_rounding(
            users in proptest::collection::vec((1u32..100_000, 1u32..100_000), 1..16),
            percent in 50u32..=70,
        ) {
            let rows = users.iter().map(|&(area, v)| UnitInput::measured(Decimal::from(area), Decimal::from(v))).collect::<Vec<_>>();
            let result = cost_shares(HeatService::HotWater, ConsumptionRate::Standard(Decimal::new(i64::from(percent), 2)), &rows).unwrap();
            let area: u128 = users.iter().map(|&(g, _)| u128::from(g)).sum();
            let use_total: u128 = users.iter().map(|&(_, v)| u128::from(v)).sum();
            let denominator = 100 * area * use_total;
            let mut total = 0;
            for (share, &(g, v)) in result.shares.iter().zip(&users) {
                let numerator = u128::try_from(share.numerator()).unwrap();
                let reduced_denominator = u128::try_from(share.denominator()).unwrap();
                let expected = u128::from(percent) * u128::from(v) * area
                    + u128::from(100 - percent) * u128::from(g) * use_total;
                proptest::prop_assert_eq!(expected * reduced_denominator, denominator * numerator);
                total += numerator * (denominator / reduced_denominator);
            }
            proptest::prop_assert_eq!(total, denominator);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn exact_fractions_serialize_with_both_integers_as_strings() {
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
        let share = &out.shares[0];
        assert!(share.numerator().bit_width() > 128);
        assert!(share.denominator().bit_width() > 128);
        let pair = (
            share.numerator().to_string(),
            share.denominator().to_string(),
        );
        assert_eq!(
            serde_json::to_value(share).unwrap(),
            serde_json::json!({"numerator": pair.0, "denominator": pair.1})
        );
        let binary = postcard::to_stdvec(share).unwrap();
        assert_eq!(
            postcard::from_bytes::<(String, String)>(&binary).unwrap(),
            pair
        );
    }

    #[test]
    fn mandatory_rate_needs_all_three_central_heating_facts() {
        let choice = ConsumptionRate::Standard(dec!(0.50));
        let users = [
            UnitInput::measured(dec!(1), dec!(0)),
            UnitInput::measured(dec!(3), dec!(1)),
        ];
        for (c1, c2, c3) in [
            (true, true, true),
            (false, true, true),
            (true, false, true),
            (true, true, false),
        ] {
            let out = cost_shares(central(c1, c2, c3), choice, &users).unwrap();
            let (rule, first) = if c1 && c2 && c3 {
                (ShareRule::MandatorySeventyPercent, "3/40")
            } else {
                (ShareRule::Standard, "1/8")
            };
            assert_eq!(out.rule, rule);
            assert_eq!(out.shares[0].to_string(), first);
        }
        let supply = HeatService::SuppliedHeat(FixedBasis::EnclosedVolume);
        let out = cost_shares(supply, choice, &users).unwrap();
        assert_eq!(out.rule, ShareRule::Standard);
        assert_eq!(out.shares[0].to_string(), "1/8");
        let agreement = cost_shares(
            central(true, true, true),
            ConsumptionRate::HigherAgreement(dec!(0.80)),
            &users,
        )
        .unwrap();
        assert_eq!(agreement.rule, ShareRule::HigherAgreement);
        assert_eq!(agreement.shares[0].to_string(), "1/20");
    }

    #[test]
    fn only_a_higher_agreement_extends_the_band() {
        let users = [UnitInput::measured(dec!(1), dec!(1))];
        for (rate, agreement, ok) in [
            (dec!(0.4999), false, false),
            (dec!(0.50), false, true),
            (dec!(0.70), false, true),
            (dec!(0.7001), false, false),
            (dec!(0.70), true, false),
            (dec!(0.7001), true, true),
            (dec!(1), true, true),
            (dec!(1.001), true, false),
        ] {
            let choice = if agreement {
                ConsumptionRate::HigherAgreement(rate)
            } else {
                ConsumptionRate::Standard(rate)
            };
            assert_eq!(
                cost_shares(HeatService::HotWater, choice, &users).is_ok(),
                ok
            );
        }
    }

    #[test]
    fn affected_quarter_is_exact_even_at_extreme_scales() {
        let choice = ConsumptionRate::Standard(dec!(0.50));
        let make = |affected_measure| {
            [
                UnitInput {
                    fixed_measure: dec!(4),
                    consumption: Some(dec!(10)),
                    affected_measure,
                },
                UnitInput::measured(dec!(4), dec!(0)),
            ]
        };
        let normal = cost_shares(HeatService::HotWater, choice, &make(dec!(2))).unwrap();
        assert_eq!(fractions(&normal), ["3/4", "1/4"]);
        let mut affected = make(dec!(2.0000000000000000000000000001));
        affected[0].consumption = None;
        let fixed = cost_shares(HeatService::HotWater, choice, &affected).unwrap();
        assert_eq!(fixed.rule, ShareRule::FixedOnly);
        assert_eq!(fixed.consumption_rate, Decimal::ZERO);
        assert_eq!(fractions(&fixed), ["1/2", "1/2"]);
        let max = Decimal::MAX;
        let min = dec!(0.0000000000000000000000000001);
        let extreme = cost_shares(
            HeatService::HotWater,
            choice,
            &[UnitInput::measured(max, min), UnitInput::measured(min, max)],
        )
        .unwrap();
        assert_eq!(fractions(&extreme), ["1/2", "1/2"]);
        let near_max = dec!(79228162514264337593543950332);
        let part = dec!(19807040628566084398385987583);
        let basis = Schaetzgrundlage::VergleichbareRaeume;
        let out = verbrauchsschaetzung(basis, dec!(1), part, near_max).unwrap();
        assert_eq!(out.affected_share.to_string(), "1/4");
        assert_eq!(
            verbrauchsschaetzung(basis, dec!(1), part + Decimal::ONE, near_max),
            Err(SchaetzungError::UeberSchaetzgrenze)
        );
        assert_eq!(
            verbrauchsschaetzung(basis, dec!(-1), part, near_max),
            Err(SchaetzungError::Verbrauch)
        );
    }

    #[test]
    fn active_components_require_nonnegative_evidence_and_positive_denominators() {
        let allocate = |rows: &[UnitInput]| {
            cost_shares(
                HeatService::HotWater,
                ConsumptionRate::Standard(dec!(0.6)),
                rows,
            )
        };
        let mut row = UnitInput::measured(dec!(4), dec!(1));
        row.consumption = None;
        row.affected_measure = dec!(1);
        assert_eq!(allocate(&[row]), Err(CostShareError::MissingConsumption(0)));
        row.affected_measure = dec!(5);
        assert_eq!(allocate(&[row]), Err(CostShareError::InvalidUnitInput(0)));
        assert_eq!(
            allocate(&[UnitInput::measured(dec!(-1), dec!(0))]),
            Err(CostShareError::InvalidUnitInput(0))
        );
        assert_eq!(
            allocate(&[UnitInput::measured(dec!(1), dec!(-1))]),
            Err(CostShareError::InvalidUnitInput(0))
        );
        assert_eq!(
            allocate(&[UnitInput::measured(dec!(0), dec!(1))]),
            Err(CostShareError::ZeroFixedTotal)
        );
        assert_eq!(
            allocate(&[UnitInput::measured(dec!(1), dec!(0))]),
            Err(CostShareError::ZeroConsumptionTotal)
        );
        let all_use = [
            UnitInput::measured(dec!(0), dec!(1)),
            UnitInput::measured(dec!(0), dec!(2)),
        ];
        let out = cost_shares(
            HeatService::HotWater,
            ConsumptionRate::HigherAgreement(Decimal::ONE),
            &all_use,
        )
        .unwrap();
        assert_eq!(fractions(&out), ["1/3", "2/3"]);
    }
}
