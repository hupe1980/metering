//! The `dec!` literal: a decimal checked at compile time, through paths this
//! crate exports, so a consumer needs no direct `rust_decimal` dependency.

pub(crate) mod exact;

use rust_decimal::Decimal;

/// A [`Decimal`] literal, evaluated at compile time.
///
/// Takes a plain decimal literal — an optional sign, digits with optional `_`
/// separators, and an optional fraction of at most 28 places — and yields the
/// value [`Decimal::from_str_exact`] gives for the same text, scale included.
/// Anything else fails to compile: an exponent, a radix prefix, a type
/// suffix, a mantissa beyond 96 bits.
///
/// The expansion names only `$crate::rust_decimal`, so the macro works in a
/// crate whose one dependency is `metering`, and in a `const` item.
///
/// ```rust
/// use metering::prelude::*;
///
/// const FLOOR_KW: Decimal = dec!(4.2);
/// assert_eq!(dec!(20.001), "20.001".parse::<Decimal>()?);
/// assert_eq!(dec!(-0.5).scale(), 1);
/// assert_eq!(dec!(1_000), Decimal::from(1000));
/// assert_eq!(FLOOR_KW * dec!(2), dec!(8.4));
/// # Ok::<(), metering::rust_decimal::Error>(())
/// ```
///
/// ```compile_fail
/// let _ = metering::dec!(1.5e3); // no exponents
/// ```
///
/// ```compile_fail
/// let _ = metering::dec!(0.00000000000000000000000000001); // 29 places
/// ```
#[macro_export]
macro_rules! dec {
    ($($literal:tt)+) => {{
        const VALUE: $crate::rust_decimal::Decimal =
            $crate::decimal::__parse(::core::stringify!($($literal)+));
        VALUE
    }};
}

/// Parse the text of a `dec!` literal; panics (a compile error inside the
/// macro's `const`) where [`__try_parse`] refuses.
#[doc(hidden)]
#[must_use]
pub const fn __parse(text: &str) -> Decimal {
    match __try_parse(text) {
        Ok(value) => value,
        Err(Refusal::Empty) => panic!("dec!: no digits"),
        Err(Refusal::Character) => {
            panic!("dec!: only a sign, digits, `_` and one `.` are accepted")
        }
        Err(Refusal::Scale) => panic!("dec!: more than 28 decimal places"),
        Err(Refusal::Range) => panic!("dec!: the mantissa exceeds 96 bits"),
    }
}

/// Why a literal is refused.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No digit at all.
    Empty,
    /// A character outside sign, digits, `_` and one `.`.
    Character,
    /// More than 28 fractional digits.
    Scale,
    /// A mantissa of 2^96 or more.
    Range,
}

/// The parser behind `dec!`, without the panic.
///
/// # Errors
///
/// [`Refusal`] for any text that is not a plain decimal literal in range.
#[doc(hidden)]
pub const fn __try_parse(text: &str) -> Result<Decimal, Refusal> {
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut negative = false;
    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
        negative = bytes[i] == b'-';
        i += 1;
        // `stringify!` may separate the sign from the literal.
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
    }
    let mut mantissa: u128 = 0;
    let mut scale: u32 = 0;
    let mut digits = false;
    let mut fraction = false;
    while i < bytes.len() {
        let byte = bytes[i];
        i += 1;
        match byte {
            b'0'..=b'9' => {
                digits = true;
                if fraction {
                    if scale == Decimal::MAX_SCALE {
                        return Err(Refusal::Scale);
                    }
                    scale += 1;
                }
                mantissa = match mantissa.checked_mul(10) {
                    Some(m) => match m.checked_add((byte - b'0') as u128) {
                        Some(m) => m,
                        None => return Err(Refusal::Range),
                    },
                    None => return Err(Refusal::Range),
                };
                if mantissa >> 96 != 0 {
                    return Err(Refusal::Range);
                }
            }
            b'_' if digits => {}
            b'.' if digits && !fraction => fraction = true,
            _ => return Err(Refusal::Character),
        }
    }
    if !digits {
        return Err(Refusal::Empty);
    }
    // Truncation to u32 is the point: three 32-bit words of a < 2^96 mantissa.
    #[allow(clippy::cast_possible_truncation)]
    let (lo, mid, hi) = (
        mantissa as u32,
        (mantissa >> 32) as u32,
        (mantissa >> 64) as u32,
    );
    Ok(Decimal::from_parts(lo, mid, hi, negative, scale))
}
