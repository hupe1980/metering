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
    fn literals_are_the_values_written() {
        assert_eq!(FLOOR_KW * dec!(2), dec!(8.4));
        assert_eq!(half(), dec!(0.5));
        assert_eq!(metering::dec!(1_000.000), Decimal::from(1000));
        assert_eq!(dec!(20.001).to_string(), "20.001");
    }
}
