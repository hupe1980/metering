//! What a consumer writes after `use metering::prelude::*;`, with nothing
//! from the decimal stack in its own manifest.

#![forbid(unsafe_code)]

use metering::prelude::*;

/// A literal in a `const` item.
pub const FLOOR_KW: Decimal = dec!(4.2);

/// The decimal type, named through the re-export.
pub fn half() -> metering::rust_decimal::Decimal {
    dec!(-0.5).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_reads_exact_cost_shares_in_roster_order() {
        use metering::heat::heizkosten::{
            ConsumptionRate, FixedBasis, HeatService, ShareRule, UnitInput, cost_shares,
        };

        let users = [
            UnitInput::measured(dec!(40), dec!(10)),
            UnitInput::measured(dec!(80), dec!(40)),
        ];
        let split = cost_shares(
            HeatService::HotWater,
            ConsumptionRate::Standard(dec!(0.60)),
            &users,
        )
        .unwrap();
        assert_eq!(split.service.fixed_basis(), FixedBasis::FloorArea);
        assert_eq!(split.consumption_rate, dec!(0.60));
        assert_eq!(split.rule, ShareRule::Standard);
        assert_eq!(split.shares.len(), 2);
        assert_eq!(split.shares[0].numerator().to_string(), "19");
        assert_eq!(split.shares[0].denominator().to_string(), "75");
        assert_eq!(split.shares[1].to_string(), "56/75");
    }

    #[test]
    fn literals_are_the_values_written() {
        assert_eq!(FLOOR_KW * dec!(2), dec!(8.4));
        assert_eq!(half(), dec!(0.5));
        assert_eq!(metering::dec!(1_000.000), Decimal::from(1000));
        assert_eq!(dec!(20.001).to_string(), "20.001");
    }
}
