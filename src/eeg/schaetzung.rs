//! EnFG § 46 Abs. 3 — the Sicherheitsaufschläge of a sachgerechte Schätzung.
//!
//! An estimate must be made *"in sachgerechter und in einer für einen nicht
//! sachverständigen Dritten jederzeit nachvollziehbaren und nachprüfbaren
//! Weise"* (§ 46 Abs. 3 EnFG). The four transmission system operators publish
//! the minimum surcharge per method in their *Grundverständnis* of 28.01.2026,
//! Nr. 4. That paper *"entfaltet keine normenkonkretisierende Wirkung"*: the
//! floors are presets a caller chooses, never applied unasked.
//!
//! Each step that carries an uncertainty takes its own surcharge (*"bei jedem
//! Schritt, der Schätzunsicherheiten mit sich bringt, … eigenständig
//! anzuwenden"*): call [`with_surcharge`] once per step.
//!
//! ```rust
//! use metering::dec;
//! use metering::eeg::schaetzung::{Schaetzmethode, reuse_surcharge, with_surcharge};
//!
//! // A consumer analysis of 1 200 kWh, at its floor of 10 %.
//! let floor = Schaetzmethode::Verbraucheranalyse.min_surcharge();
//! assert_eq!(with_surcharge(dec!(1200), floor), Some(dec!(1320)));
//! // Reused in its third year: 5 % plus a point for each further year.
//! assert_eq!(reuse_surcharge(3), Some(dec!(7)));
//! ```

use rust_decimal::Decimal;

use crate::dec;

/// An estimation method of the ÜNB table (Nr. 4), with its minimum surcharge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Schaetzmethode {
    /// Maximum power draw times the full hours of the calendar year (§ 46
    /// Abs. 3 Satz 4) — *"nicht erforderlich"*.
    WorstCase,
    /// A measuring device that is not mess- und eichrechtskonform — *"mind. 5 %"*.
    UngeeichteMessung,
    /// Operating times and power draw of the devices — *"mind. 10 %"*.
    Verbraucheranalyse,
    /// One of several alike devices measured and extrapolated — at least 5 %,
    /// up to at least 10 % as the operating conditions differ; the floor is
    /// the lower bound, the conditions are the caller's. With an unverified meter, add
    /// the 5 % of [`UngeeichteMessung`](Self::UngeeichteMessung) as a second step.
    Referenzmessung,
    /// Proportional shares (e.g. floor area) of alike consumption — *"mind. 10 %"*.
    Verhaeltnisrechnung,
}

impl Schaetzmethode {
    /// Every method, in the order of the table.
    pub const ALL: [Self; 5] = [
        Self::WorstCase,
        Self::UngeeichteMessung,
        Self::Verbraucheranalyse,
        Self::Referenzmessung,
        Self::Verhaeltnisrechnung,
    ];

    /// The minimum surcharge in percent.
    #[must_use]
    pub const fn min_surcharge(self) -> Decimal {
        match self {
            Self::WorstCase => Decimal::ZERO,
            Self::UngeeichteMessung | Self::Referenzmessung => dec!(5),
            Self::Verbraucheranalyse | Self::Verhaeltnisrechnung => dec!(10),
        }
    }

    /// The method's name in the table.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::WorstCase => "Worst-Case-Schätzung",
            Self::UngeeichteMessung => "ungeeichte Messung",
            Self::Verbraucheranalyse => "Verbraucheranalyse",
            Self::Referenzmessung => "Referenzmessung",
            Self::Verhaeltnisrechnung => "Verhältnisrechnung",
        }
    }
}

/// The minimum surcharge in percent for an earlier year's estimate reused in
/// its `year`-th year (1 = the first reuse): *"mind. 5 % …, zunehmend um mind.
/// 1 %-Punkt mit jedem weiteren Jahr"*, on top of the method's own. `None`
/// for year 0.
#[must_use]
pub fn reuse_surcharge(year: u32) -> Option<Decimal> {
    let further = year.checked_sub(1)?;
    dec!(5).checked_add(Decimal::from(further))
}

/// `quantity` raised by `percent`: `quantity × (100 + percent) ÷ 100`, exact.
/// `None` on overflow.
#[must_use]
pub fn with_surcharge(quantity: Decimal, percent: Decimal) -> Option<Decimal> {
    quantity
        .checked_mul(Decimal::ONE_HUNDRED.checked_add(percent)?)?
        .checked_div(Decimal::ONE_HUNDRED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_floors_of_the_table() {
        let floors: Vec<Decimal> = Schaetzmethode::ALL
            .iter()
            .map(|m| m.min_surcharge())
            .collect();
        assert_eq!(floors, [dec!(0), dec!(5), dec!(10), dec!(5), dec!(10)]);
        assert_eq!(
            Schaetzmethode::Verhaeltnisrechnung.name(),
            "Verhältnisrechnung"
        );
    }

    #[test]
    fn reuse_grows_a_point_a_year_and_steps_compound() {
        assert_eq!(reuse_surcharge(0), None);
        assert_eq!(reuse_surcharge(1), Some(dec!(5)));
        assert_eq!(reuse_surcharge(4), Some(dec!(8)));
        // A reference measurement with an unverified meter: two steps.
        let once = with_surcharge(dec!(1000), dec!(5)).unwrap();
        assert_eq!(with_surcharge(once, dec!(5)), Some(dec!(1102.5)));
        assert_eq!(with_surcharge(dec!(1000), Decimal::ZERO), Some(dec!(1000)));
        assert_eq!(with_surcharge(Decimal::MAX, dec!(10)), None);
    }
}
