//! Wide intermediates for exact decimal settlement quantities.

use bnum::types::U512;
use rust_decimal::Decimal;

pub(crate) const TEN: U512 = U512::from_digit(10);

pub(crate) fn coefficient(value: Decimal) -> U512 {
    U512::from(value.mantissa().unsigned_abs())
}

pub(crate) fn units(value: Decimal, scale: u32) -> U512 {
    coefficient(value) * TEN.pow(scale - value.scale())
}

/// Recover an exact Decimal; discard only redundant trailing zeros.
pub(crate) fn decimal(mut value: U512, mut scale: u32) -> Option<Decimal> {
    if scale > Decimal::MAX_SCALE {
        let divisor = TEN.pow(scale - Decimal::MAX_SCALE);
        if value % divisor != U512::ZERO {
            return None;
        }
        value /= divisor;
        scale = Decimal::MAX_SCALE;
    }
    while value.bits() > 96 {
        if scale == 0 || value % TEN != U512::ZERO {
            return None;
        }
        value /= TEN;
        scale -= 1;
    }
    let exact = Decimal::try_from_i128_with_scale(i128::try_from(value).ok()?, scale).ok()?;
    Some(exact.normalize())
}

/// The exact signed product, refusing a value outside Decimal's scale or range.
pub(crate) fn product(lhs: Decimal, rhs: Decimal) -> Option<Decimal> {
    let magnitude = decimal(
        coefficient(lhs) * coefficient(rhs),
        lhs.scale() + rhs.scale(),
    )?;
    Some(if lhs.is_sign_negative() != rhs.is_sign_negative() {
        -magnitude
    } else {
        magnitude
    })
}

/// The exact sum of signed values at their common scale; `None` when the sum
/// is not a Decimal. A slice of a month's quarters adds a dozen bits to the
/// 190 a Decimal needs, far inside `U512`.
pub(crate) fn sum(values: &[Decimal]) -> Option<Decimal> {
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
