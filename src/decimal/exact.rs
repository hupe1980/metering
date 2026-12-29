//! Wide intermediates for exact decimal settlement quantities.

use bnum::{cast::As, n, types::U512};
use rust_decimal::Decimal;

pub(crate) const TEN: U512 = n!(10);

pub(crate) fn coefficient(value: Decimal) -> U512 {
    value.mantissa().unsigned_abs().as_::<U512>()
}

pub(crate) fn units(value: Decimal, scale: u32) -> U512 {
    coefficient(value) * TEN.pow(scale - value.scale())
}

/// Recover an exact Decimal; discard only redundant trailing zeros.
pub(crate) fn decimal(mut value: U512, mut scale: u32) -> Option<Decimal> {
    if scale > Decimal::MAX_SCALE {
        let divisor = TEN.pow(scale - Decimal::MAX_SCALE);
        if value % divisor != n!(0) {
            return None;
        }
        value /= divisor;
        scale = Decimal::MAX_SCALE;
    }
    while value.bit_width() > 96 {
        if scale == 0 || value % TEN != n!(0) {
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

/// `dividend ÷ divisor` cut to `dp` places toward zero, from the exact
/// quotient. `None` for a zero divisor or outside Decimal's range.
pub(crate) fn quotient_down(dividend: Decimal, divisor: Decimal, dp: u32) -> Option<Decimal> {
    if divisor.is_zero() {
        return None;
    }
    let numerator = coefficient(dividend) * TEN.pow(divisor.scale() + dp);
    let denominator = coefficient(divisor) * TEN.pow(dividend.scale());
    let magnitude = decimal(numerator / denominator, dp)?;
    Some(
        if dividend.is_sign_negative() != divisor.is_sign_negative() {
            -magnitude
        } else {
            magnitude
        },
    )
}

/// The exact sum of signed values at their common scale; `None` when the sum
/// is not a Decimal.
pub(crate) fn sum(values: &[Decimal]) -> Option<Decimal> {
    let mut sum = Sum::default();
    for value in values {
        sum.add(*value);
    }
    sum.get()
}

/// A running [`sum`]. It counts in `i128` and spills into `U512` what does not
/// fit there: a slice of a year's quarters adds fifteen bits to the 190 a
/// Decimal needs, far inside `U512`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Sum {
    scale: u32,
    small: i128,
    positive: U512,
    negative: U512,
}

impl Sum {
    fn spill(&mut self, units: U512, negative: bool) {
        if negative {
            self.negative += units;
        } else {
            self.positive += units;
        }
    }

    fn flush(&mut self) {
        let small = std::mem::take(&mut self.small);
        self.spill(small.unsigned_abs().as_::<U512>(), small < 0);
    }

    pub(crate) fn add(&mut self, value: Decimal) {
        if let Some(finer) = value.scale().checked_sub(self.scale)
            && finer > 0
        {
            self.flush();
            self.positive *= TEN.pow(finer);
            self.negative *= TEN.pow(finer);
            self.scale = value.scale();
        }
        let factor = 10_i128.pow(self.scale - value.scale());
        match value.mantissa().checked_mul(factor) {
            Some(units) => {
                if let Some(sum) = self.small.checked_add(units) {
                    self.small = sum;
                } else {
                    self.flush();
                    self.small = units;
                }
            }
            None => self.spill(units(value, self.scale), value.is_sign_negative()),
        }
    }

    /// The sum so far; `None` when it is not a Decimal.
    pub(crate) fn get(mut self) -> Option<Decimal> {
        self.flush();
        if self.positive >= self.negative {
            decimal(self.positive - self.negative, self.scale)
        } else {
            decimal(self.negative - self.positive, self.scale).map(|magnitude| -magnitude)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dec;

    /// The quotient lies just below 0.000001; `Decimal` division reaches it.
    #[test]
    fn a_quotient_is_cut_from_the_exact_value() {
        let just_above_seven = dec!(7) + Decimal::new(1, 27);
        assert_eq!(
            quotient_down(dec!(0.000007), just_above_seven, 6),
            Some(Decimal::ZERO)
        );
        assert_eq!(quotient_down(dec!(-2), dec!(3), 6), Some(dec!(-0.666666)));
        assert_eq!(quotient_down(dec!(2), dec!(-0.5), 6), Some(dec!(-4)));
        assert_eq!(quotient_down(dec!(1), Decimal::ZERO, 6), None);
        assert_eq!(quotient_down(Decimal::MAX, dec!(0.1), 6), None);
    }

    /// A finer scale, a value past `i128` at that scale and a sign change
    /// still sum exactly.
    #[test]
    fn a_running_sum_is_exact_across_scales_and_spills() {
        assert_eq!(sum(&[]), Some(Decimal::ZERO));
        let fine = Decimal::new(1, 28);
        assert_eq!(
            sum(&[Decimal::MAX, fine, -Decimal::MAX, dec!(-0.5), dec!(2)]),
            Some(dec!(1.5) + fine)
        );
        assert_eq!(sum(&[Decimal::MAX; 2]), None);
        assert_eq!(
            sum(&[Decimal::MAX, Decimal::MAX, Decimal::MIN]),
            Some(Decimal::MAX)
        );
        assert_eq!(sum(&[dec!(1), Decimal::MIN]), Some(Decimal::MIN + dec!(1)));
        // Sixty-four maxima pass i128 and come back.
        let mut many = vec![Decimal::MAX; 1 << 12];
        many.extend(vec![Decimal::MIN; 1 << 12]);
        many.push(dec!(7));
        assert_eq!(sum(&many), Some(dec!(7)));
    }
}
