//! § 14a EnWG netzorientierte Steuerung — the two powers a control decision
//! turns on.
//!
//! BNetzA **BK6-22-300** (27.11.2023, in force 01.01.2024) lets a
//! Netzbetreiber reduce the *netzwirksamer Leistungsbezug* of steuerbare
//! Verbrauchseinrichtungen, down to a guaranteed floor. Both are powers in kW:
//!
//! | Quantity | What it is | Source |
//! |---|---|---|
//! | [`netzwirksamer_leistungsbezug`] | the share of the grid draw the steuVE cause | Anlage 1 Ziff. 2.3 |
//! | [`mindestleistung_direktansteuerung`] / [`mindestleistung_ems`] | the floor `P_min,14a` below which it may not be pushed | Anlage 1 Ziff. 4.5.1 / 4.5.2, grouped per Ziff. 2.4.2 by [`steuerbare_verbrauchseinrichtungen`] |
//!
//! `P_min,14a` follows the Festlegung's formula and table exactly and comes
//! back as a [`Mindestleistung`]: the exact kW figure, and its whole-watt
//! figure for a consumer that holds power in watts. Ziff. 2.3
//! only defines the share, not how to apportion it when local generation
//! covers part of the load, so that is a caller-chosen [`Verursachungsregel`].
//!
//! Ziff. 4.7 makes a separate Zählpunkt for the steuVE optional. Without a
//! sub-measurement, pass `measured.unwrap_or(nennleistung)`: the
//! Netzanschlussleistung can only overstate the steuVE share.
//!
//! The Netzentgelt modules are BK8-22/010-A; Modul 3's tariff windows are
//! [`crate::billing::zaehlzeit`].

use bnum::{cast::As, n, types::U512};
use jiff::civil::Date;
use rust_decimal::Decimal;

use crate::decimal::exact;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

// ── Fallgruppen ───────────────────────────────────────────────────────────────

/// The four kinds of steuerbare Verbrauchseinrichtung of Anlage 1 Ziff. 2.4.1.
///
/// All four qualify only *"mit einer Netzanschlussleistung von mehr als
/// 4,2 Kilowatt (kW) und einem unmittelbaren oder mittelbaren Anschluss in der
/// Niederspannung"*.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SteuVeFallgruppe {
    /// **a** — a Ladepunkt für Elektromobile that is not publicly accessible
    /// under § 2 Nr. 5 LSV.
    Ladepunkt,
    /// **b** — a Wärmepumpenheizung, including Zusatz- or Notheizvorrichtungen
    /// such as Heizstäbe.
    Waermepumpe,
    /// **c** — an Anlage zur Raumkühlung.
    Raumkuehlung,
    /// **d** — a Stromspeicher, in respect of its Einspeicherung.
    Stromspeicher,
}

impl SteuVeFallgruppe {
    /// Every Fallgruppe, in the order Ziff. 2.4.1 lists them.
    pub const ALL: [Self; 4] = [
        Self::Ladepunkt,
        Self::Waermepumpe,
        Self::Raumkuehlung,
        Self::Stromspeicher,
    ];

    /// Stable DB/wire label; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ladepunkt => "LADEPUNKT",
            Self::Waermepumpe => "WAERMEPUMPE",
            Self::Raumkuehlung => "RAUMKUEHLUNG",
            Self::Stromspeicher => "STROMSPEICHER",
        }
    }

    /// The sub-item of Ziff. 2.4.1 this Fallgruppe is.
    #[must_use]
    pub const fn ziffer(self) -> &'static str {
        match self {
            Self::Ladepunkt => "2.4.1.a",
            Self::Waermepumpe => "2.4.1.b",
            Self::Raumkuehlung => "2.4.1.c",
            Self::Stromspeicher => "2.4.1.d",
        }
    }

    /// `true` for Fallgruppen b and c — grouped by Ziff. 2.4.2 and scaled above
    /// 11 kW by Ziff. 4.5.1 Satz 2 / 4.5.2 Satz 3.
    #[must_use]
    pub const fn is_grouped_and_scaled(self) -> bool {
        matches!(self, Self::Waermepumpe | Self::Raumkuehlung)
    }
}

crate::ids::codes::string_codes! {
    SteuVeFallgruppe;
}

// ── the published figures ─────────────────────────────────────────────────────

/// The Netzanschlussleistung a device — or a Ziff. 2.4.2 group — must
/// **exceed** to be a steuerbare Verbrauchseinrichtung: **4,2 kW**
/// (Anlage 1 Ziff. 2.4.1: *"mit einer Netzanschlussleistung von mehr als
/// 4,2 Kilowatt (kW)"*).
pub const STEUVE_SCHWELLE_KW: Decimal = Decimal::from_parts(42, 0, 0, false, 1);

/// The flat Mindestleistung per steuVE: **4,2 kW** (Ziff. 4.5.1 Satz 1:
/// *"beträgt die Mindestleistung 4,2 kW"*), and the `4,2 kW` of both
/// Ziff. 4.5.2 formulas.
///
/// Numerically equal to [`STEUVE_SCHWELLE_KW`], but a different provision.
pub const MINDESTLEISTUNG_KW: Decimal = Decimal::from_parts(42, 0, 0, false, 1);

/// The Netzanschlussleistung above which Fallgruppen b and c scale instead of
/// taking the flat floor: **11 kW** (Ziff. 4.5.1 Satz 2, Ziff. 4.5.2 Satz 3 —
/// *"eine Netzanschlussleistung über 11 kW"*). Strict.
pub const SKALIERUNG_SCHWELLE_KW: Decimal = Decimal::from_parts(11, 0, 0, false, 0);

/// The Skalierungsfaktor presumed appropriate: **0,4** (Ziff. 4.5.1 Satz 3:
/// *"Bis zum Inkrafttreten einer anderweitigen Empfehlung wird die
/// Angemessenheit vermutet, wenn der Skalierungsfaktor 0,4 beträgt."*).
pub const SKALIERUNGSFAKTOR: Decimal = Decimal::from_parts(4, 0, 0, false, 1);

/// The Gleichzeitigkeitsfaktoren of Ziff. 4.5.2, for `n_steuVE` = 2, 3, … ≥ 9:
///
/// | `n_steuVE` | 2 | 3 | 4 | 5 | 6 | 7 | 8 | ≥ 9 |
/// |---|---|---|---|---|---|---|---|---|
/// | GZF | 0,8 | 0,75 | 0,7 | 0,65 | 0,6 | 0,55 | 0,5 | 0,45 |
///
/// Presumed, like the whole of Ziff. 4.5.2 — *"Bis zum Inkrafttreten einer
/// anderweitigen Empfehlung wird die Angemessenheit vermutet, wenn die
/// Berechnung wie nachstehend erfolgt"*.
pub const GLEICHZEITIGKEITSFAKTOREN: [Decimal; 8] = [
    Decimal::from_parts(80, 0, 0, false, 2),
    Decimal::from_parts(75, 0, 0, false, 2),
    Decimal::from_parts(70, 0, 0, false, 2),
    Decimal::from_parts(65, 0, 0, false, 2),
    Decimal::from_parts(60, 0, 0, false, 2),
    Decimal::from_parts(55, 0, 0, false, 2),
    Decimal::from_parts(50, 0, 0, false, 2),
    Decimal::from_parts(45, 0, 0, false, 2),
];

/// A row of the Gleichzeitigkeitsfaktor table, starting at an inclusive device count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct GzfStufe {
    /// Minimum number of grouped steuVE for this factor.
    pub from_count: usize,
    /// Multiplier for the additional steuVE in the EMS formula.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub factor: Decimal,
}

/// The inputs to one dated edition of the Ziff. 4.5 minimum-power formulas.
/// Validate the edition with [`Para14aConfig::try_from`] before using it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Para14aParameters {
    /// First effective civil date. The caller selects the edition for its control date.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::iso_date"))]
    pub valid_from: Date,
    /// Flat kW floor and allowance per additional steuVE before applying the GZF.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub mindestleistung_kw: Decimal,
    /// Thermal groups scale strictly above this connection power in kW.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub skalierung_schwelle_kw: Decimal,
    /// Fraction of connection power granted to a scaled thermal group.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub skalierungsfaktor: Decimal,
    /// Ascending breakpoints starting at two. The last row extends to all larger counts.
    pub gleichzeitigkeitsfaktoren: Vec<GzfStufe>,
}

/// Why a Ziff. 4.5 edition cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EditionError {
    /// The flat minimum must be positive.
    #[error("mindestleistung_kw must be positive")]
    Floor,
    /// The thermal scaling threshold must be positive.
    #[error("skalierung_schwelle_kw must be positive")]
    Threshold,
    /// The thermal scaling factor must lie in (0, 1].
    #[error("skalierungsfaktor must lie in (0, 1]")]
    ScalingFactor,
    /// The GZF table must cover every count from two with unambiguous ascending breakpoints.
    #[error("the GZF table must start at two and have strictly increasing breakpoints")]
    Breakpoints,
    /// The factor for the given breakpoint must lie in (0, 1].
    #[error("GZF for {from_count} steuVE must lie in (0, 1]")]
    Gzf {
        /// The row's inclusive lower bound.
        from_count: usize,
    },
}

/// A validated edition of the direct and EMS floor formulas. The published baseline is
/// [`bk6_22_300`](Self::bk6_22_300). Both Rust construction and deserialization validate
/// the numerical inputs. The caller supplies the authority and applicability of a later edition.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "Para14aParameters"))]
pub struct Para14aConfig(Para14aParameters);

impl Default for Para14aConfig {
    /// Select the published BK6-22-300 edition.
    fn default() -> Self {
        Self::bk6_22_300()
    }
}

impl TryFrom<Para14aParameters> for Para14aConfig {
    type Error = EditionError;

    fn try_from(p: Para14aParameters) -> Result<Self, EditionError> {
        let factor_ok = |v: Decimal| v > Decimal::ZERO && v <= Decimal::ONE;
        if p.mindestleistung_kw <= Decimal::ZERO {
            return Err(EditionError::Floor);
        }
        if p.skalierung_schwelle_kw <= Decimal::ZERO {
            return Err(EditionError::Threshold);
        }
        if !factor_ok(p.skalierungsfaktor) {
            return Err(EditionError::ScalingFactor);
        }
        let rows = &p.gleichzeitigkeitsfaktoren;
        if rows.first().map(|r| r.from_count) != Some(2)
            || rows.windows(2).any(|w| w[0].from_count >= w[1].from_count)
        {
            return Err(EditionError::Breakpoints);
        }
        if let Some(row) = rows.iter().find(|r| !factor_ok(r.factor)) {
            return Err(EditionError::Gzf {
                from_count: row.from_count,
            });
        }
        Ok(Self(p))
    }
}

impl Para14aConfig {
    /// The BK6-22-300 edition, effective 1 January 2024. The VDE FNN recommendation
    /// on Tenorziffer 2f (April 2025, section 4) retains its factors and EMS formula.
    #[must_use]
    pub fn bk6_22_300() -> Self {
        Self(Para14aParameters {
            valid_from: Date::constant(2024, 1, 1),
            mindestleistung_kw: MINDESTLEISTUNG_KW,
            skalierung_schwelle_kw: SKALIERUNG_SCHWELLE_KW,
            skalierungsfaktor: SKALIERUNGSFAKTOR,
            gleichzeitigkeitsfaktoren: GLEICHZEITIGKEITSFAKTOREN
                .into_iter()
                .enumerate()
                .map(|(i, factor)| GzfStufe {
                    from_count: i + 2,
                    factor,
                })
                .collect(),
        })
    }

    /// The effective date and every parameter used by this edition.
    #[must_use]
    pub const fn parameters(&self) -> &Para14aParameters {
        &self.0
    }

    /// The factor applying to this count after grouping. Counts below two have no extra unit.
    #[must_use]
    pub fn gleichzeitigkeitsfaktor(&self, n_steuve: usize) -> Option<Decimal> {
        let rows = &self.0.gleichzeitigkeitsfaktoren;
        let end = rows.partition_point(|row| row.from_count <= n_steuve);
        rows[..end].last().map(|row| row.factor)
    }
}

// ── Ziff. 2.4.2 — grouping ────────────────────────────────────────────────────

/// One Anlage behind the Netzanschluss, as installed — before Ziff. 2.4.2
/// decides what § 14a counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Anlage {
    /// Which of the four Fallgruppen the Anlage belongs to.
    pub fallgruppe: SteuVeFallgruppe,
    /// Its own Netzanschlussleistung in kW.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub netzanschlussleistung_kw: Decimal,
    /// Whose Anlage it is: any number the caller gives each Betreiber
    /// (Ziff. 2.5) behind the Netzanschluss. Anlagen without one count as one
    /// Betreiber's.
    pub betreiber: Option<u32>,
}

impl Anlage {
    /// An Anlage of `fallgruppe` with `netzanschlussleistung_kw` kW, and no
    /// Betreiber named.
    #[must_use]
    pub const fn new(fallgruppe: SteuVeFallgruppe, netzanschlussleistung_kw: Decimal) -> Self {
        Self {
            fallgruppe,
            netzanschlussleistung_kw,
            betreiber: None,
        }
    }

    /// The same Anlage, run by `betreiber`.
    #[must_use]
    pub const fn with_betreiber(mut self, betreiber: u32) -> Self {
        self.betreiber = Some(betreiber);
        self
    }
}

/// One steuerbare Verbrauchseinrichtung, as § 14a counts it — built only by
/// [`steuerbare_verbrauchseinrichtungen`], so it always clears 4,2 kW and a
/// Fallgruppe b or c steuVE is always one Betreiber's whole group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(Serialize))]
pub struct SteuVe {
    fallgruppe: SteuVeFallgruppe,
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    netzanschlussleistung_kw: Decimal,
    betreiber: Option<u32>,
}

impl SteuVe {
    /// The Fallgruppe.
    #[must_use]
    pub const fn fallgruppe(&self) -> SteuVeFallgruppe {
        self.fallgruppe
    }

    /// The Netzanschlussleistung in kW — for Fallgruppe b and c, the sum over
    /// every Anlage of the group.
    #[must_use]
    pub const fn netzanschlussleistung_kw(&self) -> Decimal {
        self.netzanschlussleistung_kw
    }

    /// The Betreiber the Anlagen named, if they named one.
    #[must_use]
    pub const fn betreiber(&self) -> Option<u32> {
        self.betreiber
    }

    /// `true` when this steuVE scales instead of taking the flat floor:
    /// Fallgruppe b or c **and** a Netzanschlussleistung above the edition's thermal threshold.
    #[must_use]
    pub fn is_scaled(&self, config: &Para14aConfig) -> bool {
        self.fallgruppe.is_grouped_and_scaled()
            && self.netzanschlussleistung_kw > config.0.skalierung_schwelle_kw
    }
}

/// The steuerbare Verbrauchseinrichtungen behind **one** Netzanschluss, per
/// Anlage 1 Ziff. 2.4.1 and 2.4.2.
///
/// All Wärmepumpen of one Betreiber are **one** steuVE of their summed power,
/// all Raumkühlungen another, each only if the sum exceeds 4,2 kW (Ziff.
/// 2.4.2); a Ladepunkt or Stromspeicher counts alone when it exceeds 4,2 kW.
///
/// Ziff. 2.4.2 names only the Netzanschluss. The Bundesnetzagentur reads it
/// per Betreiber, for the Mindestleistung too: Anlagen of different Betreiber
/// need not be grouped
/// ([*Steuerbare Verbrauchseinrichtungen*](https://www.bundesnetzagentur.de/DE/Vportal/Energie/SteuerbareVBE/artikel.html)).
/// Name each one with [`Anlage::with_betreiber`]; Betreiber who do group share
/// a number. Grouping cuts both ways: it can make small devices controllable,
/// and it can raise the floor past 11 kW.
///
/// ```rust
/// use metering::grid::para14a::{Anlage, SteuVeFallgruppe as F, steuerbare_verbrauchseinrichtungen};
/// use metering::dec;
///
/// let pump = Anlage::new(F::Waermepumpe, dec!(3));
/// // One Betreiber's two pumps are a 6 kW steuVE; two Betreiber's are none.
/// assert_eq!(steuerbare_verbrauchseinrichtungen(&[pump, pump]).unwrap().len(), 1);
/// let two = [pump.with_betreiber(1), pump.with_betreiber(2)];
/// assert_eq!(steuerbare_verbrauchseinrichtungen(&two).unwrap().len(), 0);
/// ```
///
/// Order: Wärmepumpe groups, Raumkühlung groups, then the remaining Anlagen;
/// within each, input order. A negative connection rating or an
/// unrepresentable group sum returns `None`.
#[must_use]
pub fn steuerbare_verbrauchseinrichtungen(anlagen: &[Anlage]) -> Option<Vec<SteuVe>> {
    if anlagen
        .iter()
        .any(|a| a.netzanschlussleistung_kw < Decimal::ZERO)
    {
        return None;
    }
    let mut out = Vec::new();
    for fallgruppe in [
        SteuVeFallgruppe::Waermepumpe,
        SteuVeFallgruppe::Raumkuehlung,
    ] {
        let mut groups: Vec<(Option<u32>, U512)> = Vec::new();
        for a in anlagen.iter().filter(|a| a.fallgruppe == fallgruppe) {
            let units: U512 = exact::units(a.netzanschlussleistung_kw, Decimal::MAX_SCALE);
            match groups.iter_mut().find(|(b, _)| *b == a.betreiber) {
                Some((_, sum)) => *sum += units,
                None => groups.push((a.betreiber, units)),
            }
        }
        for (betreiber, units) in groups {
            let sum = exact::decimal(units, Decimal::MAX_SCALE)?;
            if sum > STEUVE_SCHWELLE_KW {
                out.push(SteuVe {
                    fallgruppe,
                    netzanschlussleistung_kw: sum,
                    betreiber,
                });
            }
        }
    }
    out.extend(
        anlagen
            .iter()
            .filter(|a| {
                !a.fallgruppe.is_grouped_and_scaled()
                    && a.netzanschlussleistung_kw > STEUVE_SCHWELLE_KW
            })
            .map(|a| SteuVe {
                fallgruppe: a.fallgruppe,
                netzanschlussleistung_kw: a.netzanschlussleistung_kw,
                betreiber: a.betreiber,
            }),
    );
    Some(out)
}

// ── Ziff. 4.5 — the Mindestleistung ──────────────────────────────────────────

/// `P_min,14a` — the netzwirksamer Leistungsbezug a Betreiber keeps under
/// control: *"einen mindestens zu gewährenden netzwirksamen Leistungsbezug
/// (Mindestleistung)"* (Ziff. 4.5).
///
/// [`kw`](Self::kw) is the exact figure of Ziff. 4.5.1 or 4.5.2.
/// [`watts`](Self::watts) is that figure in whole watts rounded **up**: a
/// floor is a guarantee, and a watt figure below it grants less than the
/// Festlegung does. A scaled connection is not always whole watts — 0,4 ×
/// 20,001 kW is 8 000,4 W.
///
/// ```rust
/// use metering::grid::para14a::{Anlage, Para14aConfig, SteuVeFallgruppe as F, mindestleistung_direktansteuerung, steuerbare_verbrauchseinrichtungen};
/// use metering::dec;
///
/// let steuve = steuerbare_verbrauchseinrichtungen(&[Anlage::new(F::Waermepumpe, dec!(20.001))]).unwrap();
/// let floor = mindestleistung_direktansteuerung(&steuve[0], &Para14aConfig::bk6_22_300()).unwrap();
/// assert_eq!(floor.kw(), dec!(8.0004));
/// assert_eq!(floor.watts(), Some(8_001)); // never 8 000
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(Serialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct Mindestleistung {
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    kw: Decimal,
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for Mindestleistung {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let kw = crate::wire::decimal::deserialize(deserializer)?;
        if kw <= Decimal::ZERO {
            return Err(serde::de::Error::custom(
                "the minimum power must be positive",
            ));
        }
        Ok(Self { kw })
    }
}

impl Mindestleistung {
    /// The floor in kW, exactly as Ziff. 4.5 computes it.
    #[must_use]
    pub const fn kw(self) -> Decimal {
        self.kw
    }

    /// The floor in whole watts, rounded up
    /// ([`MINDESTLEISTUNG_W_STRATEGY`](crate::precision::MINDESTLEISTUNG_W_STRATEGY));
    /// `None` when it exceeds `u64` — never a saturated number.
    #[must_use]
    pub fn watts(self) -> Option<u64> {
        use crate::precision::{MINDESTLEISTUNG_W_DP, MINDESTLEISTUNG_W_STRATEGY};
        use rust_decimal::prelude::ToPrimitive as _;
        self.kw
            .checked_mul(Decimal::ONE_THOUSAND)?
            .round_dp_with_strategy(MINDESTLEISTUNG_W_DP, MINDESTLEISTUNG_W_STRATEGY)
            .to_u64()
    }
}

impl core::fmt::Display for Mindestleistung {
    /// `8.0004 kW` — the exact figure with its unit.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} kW", self.kw)
    }
}

// ── Ziff. 4.5.1 — Direktansteuerung ──────────────────────────────────────────

/// `P_min,14a` for **one** directly-controlled steuVE (Ziff. 4.4.a).
///
/// Ziff. 4.5.1 grants the edition's flat floor. A [scaled](SteuVe::is_scaled)
/// thermal group receives Netzanschlussleistung × Skalierungsfaktor.
/// Returns `None` if the exact product exceeds the decimal representation.
///
/// ```rust
/// use metering::grid::para14a::{Anlage, Para14aConfig, SteuVeFallgruppe as F, mindestleistung_direktansteuerung, steuerbare_verbrauchseinrichtungen};
/// use metering::dec;
///
/// let cfg = Para14aConfig::bk6_22_300();
/// let steuve = steuerbare_verbrauchseinrichtungen(&[
///     Anlage::new(F::Ladepunkt, dec!(22)),
///     Anlage::new(F::Waermepumpe, dec!(20)),
/// ]).unwrap();
/// // The heat pump scales: 0,4 × 20 = 8 kW; the wallbox keeps the flat floor.
/// assert_eq!(mindestleistung_direktansteuerung(&steuve[0], &cfg).unwrap().kw(), dec!(8.0));
/// assert_eq!(mindestleistung_direktansteuerung(&steuve[1], &cfg).unwrap().watts(), Some(4_200));
/// ```
#[must_use]
pub fn mindestleistung_direktansteuerung(
    steuve: &SteuVe,
    config: &Para14aConfig,
) -> Option<Mindestleistung> {
    let kw = if steuve.is_scaled(config) {
        exact::product(steuve.netzanschlussleistung_kw, config.0.skalierungsfaktor)?
    } else {
        config.0.mindestleistung_kw
    };
    Some(Mindestleistung { kw })
}

// ── Ziff. 4.5.2 — Steuerung mittels EMS ──────────────────────────────────────

/// `P_min,14a` for the Anlagen behind one Netzanschluss controlled through
/// **one** EMS (Ziff. 4.4.b) — grouped per Ziff. 2.4.2 here, not by the caller.
///
/// Ziff. 4.5.2:
///
/// ```text
/// b/c over 11 kW present: P_min,14a = Max(0,4 x P_Summe WP; 0,4 x P_Summe Klima) + (n_steuVE − 1) x GZF x 4,2 kW
/// otherwise:              P_min,14a = 4,2 kW + (n_steuVE − 1) x GZF x 4,2 kW
/// ```
///
/// The formulas above use the BK6-22-300 edition. Each power, factor and threshold in
/// Ziff. 4.5 comes from `config`. `n_steuVE` counts **after** Ziff. 2.4.2 grouping.
///
/// Where the Anlagen name several [Betreiber](Anlage::betreiber), each group is
/// one Betreiber's and the maximum runs over all of them: the largest scaled
/// group is the base, every other steuVE counts in `n_steuVE`.
/// That is a reading: Ziff. 4.5.2 is written for one Betreiber.
///
/// `None` for a negative rating, no qualifying device, or an unrepresentable quantity.
///
/// ```rust
/// use metering::grid::para14a::{Anlage, Para14aConfig, SteuVeFallgruppe as F, mindestleistung_ems};
/// use metering::dec;
///
/// let cfg = Para14aConfig::bk6_22_300();
/// let three_heat_pumps = [Anlage::new(F::Waermepumpe, dec!(5)); 3];
/// assert_eq!(mindestleistung_ems(&three_heat_pumps, &cfg).unwrap().kw(), dec!(6.0));
///
/// let two_small = [Anlage::new(F::Waermepumpe, dec!(3)); 2];
/// assert_eq!(mindestleistung_ems(&two_small, &cfg).unwrap().watts(), Some(4_200));
///
/// assert_eq!(mindestleistung_ems(&[], &cfg), None);
/// ```
#[must_use]
pub fn mindestleistung_ems(anlagen: &[Anlage], config: &Para14aConfig) -> Option<Mindestleistung> {
    let steuve = steuerbare_verbrauchseinrichtungen(anlagen)?;
    let n = steuve.len();
    if n == 0 {
        return None;
    }
    let parameters = config.parameters();
    let largest_thermal = steuve
        .iter()
        .filter(|s| s.is_scaled(config))
        .map(SteuVe::netzanschlussleistung_kw)
        .max();
    let (base_kw, factor) = match largest_thermal {
        Some(kw) => (kw, parameters.skalierungsfaktor),
        None => (parameters.mindestleistung_kw, Decimal::ONE),
    };
    // Two products share a scale before the final exact conversion. Even the
    // largest product of scaled Decimal inputs plus a usize count fits U512.
    let units = |q| exact::units(q, Decimal::MAX_SCALE);
    let base = units(base_kw) * units(factor);
    let extra = config.gleichzeitigkeitsfaktor(n).map_or(n!(0), |gzf| {
        (n - 1).as_::<U512>() * units(gzf) * units(parameters.mindestleistung_kw)
    });
    Some(Mindestleistung {
        kw: exact::decimal(base + extra, 2 * Decimal::MAX_SCALE)?,
    })
}

// ── Ziff. 2.3 — netzwirksamer Leistungsbezug ─────────────────────────────────

/// Which share of the grid draw the steuVE are taken to have caused.
///
/// Anlage 1 Ziff. 2.3 defines the netzwirksamer Leistungsbezug as *"derjenige
/// Anteil der über den Netzanschluss aus einem Elektrizitätsverteilernetz der
/// allgemeinen Versorgung entnommenen elektrischen Leistung, der zeitgleich
/// durch eine oder mehrere steuerbare Verbrauchseinrichtungen verursacht
/// wird"* but not how to apportion it when local generation covers part of
/// the load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Verursachungsregel {
    /// Local generation serves the **uncontrollable** load first, so whatever
    /// grid draw is left is the steuVE's: `min(Netzbezug, P_steuVE)`.
    ///
    /// Conservative: never understates the steuVE share. Needs no figure for
    /// the rest of the installation.
    SteuVeZuletzt,

    /// Generation is shared pro rata, so the steuVE cause their share of the
    /// total draw: `Netzbezug × P_steuVE ÷ (P_steuVE + P_übrige)`.
    ///
    /// Needs the rest of the installation's draw. Never above
    /// [`SteuVeZuletzt`](Self::SteuVeZuletzt).
    Anteilig,
}

impl Verursachungsregel {
    /// Every convention, in declaration order.
    pub const ALL: [Self; 2] = [Self::SteuVeZuletzt, Self::Anteilig];

    /// Stable DB/wire label; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SteuVeZuletzt => "STEUVE_ZULETZT",
            Self::Anteilig => "ANTEILIG",
        }
    }
}

crate::ids::codes::string_codes! {
    Verursachungsregel;
}

/// The netzwirksamer Leistungsbezug in kW — the share of the grid draw caused
/// by the steuerbare Verbrauchseinrichtungen (Anlage 1 Ziff. 2.3).
///
/// `netzbezug_kw` is the draw **from** the grid; a negative value (export) and
/// a negative `steuve_kw` count as zero. `uebrige_last_kw` is the rest of the
/// installation's load; [`Verursachungsregel::Anteilig`] returns `None` without
/// it and caps the result at `steuve_kw`. `None` also on overflow.
///
/// ```rust
/// use metering::grid::para14a::{Verursachungsregel, netzwirksamer_leistungsbezug};
/// use metering::dec;
///
/// let conservative = netzwirksamer_leistungsbezug(
///     dec!(10), dec!(6), None, Verursachungsregel::SteuVeZuletzt,
/// );
/// assert_eq!(conservative, Some(dec!(6)));
///
/// let pro_rata = netzwirksamer_leistungsbezug(
///     dec!(10), dec!(6), Some(dec!(8)), Verursachungsregel::Anteilig,
/// );
/// assert!(pro_rata.unwrap() < dec!(4.3));
///
/// assert_eq!(
///     netzwirksamer_leistungsbezug(dec!(10), dec!(6), None, Verursachungsregel::Anteilig),
///     None,
/// );
/// ```
#[must_use]
pub fn netzwirksamer_leistungsbezug(
    netzbezug_kw: Decimal,
    steuve_kw: Decimal,
    uebrige_last_kw: Option<Decimal>,
    regel: Verursachungsregel,
) -> Option<Decimal> {
    let netzbezug = netzbezug_kw.max(Decimal::ZERO);
    let steuve = steuve_kw.max(Decimal::ZERO);

    match regel {
        Verursachungsregel::SteuVeZuletzt => Some(netzbezug.min(steuve)),
        Verursachungsregel::Anteilig => {
            let uebrige = uebrige_last_kw?.max(Decimal::ZERO);
            let gesamt = steuve.checked_add(uebrige)?;
            if gesamt.is_zero() {
                // No load at all draws no power, whatever the meter says.
                return Some(Decimal::ZERO);
            }
            Some(
                netzbezug
                    .checked_mul(steuve)?
                    .checked_div(gesamt)?
                    .min(steuve),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ems_kw(anlagen: &[Anlage], config: &Para14aConfig) -> Option<Decimal> {
        mindestleistung_ems(anlagen, config).map(Mindestleistung::kw)
    }

    fn direkt_kw(steuve: &SteuVe, config: &Para14aConfig) -> Decimal {
        mindestleistung_direktansteuerung(steuve, config)
            .unwrap()
            .kw()
    }

    #[test]
    fn the_floor_in_watts_is_never_below_the_floor_in_kilowatts() {
        let wp =
            |kw| steuerbare_verbrauchseinrichtungen(&[Anlage::new(F::Waermepumpe, kw)]).unwrap();
        // 0,4 × 20,001 kW = 8 000,4 W: truncation would grant 0,4 W too little.
        let floor = mindestleistung_direktansteuerung(&wp(dec!(20.001))[0], &cfg()).unwrap();
        assert_eq!(floor.kw(), dec!(8.0004));
        assert_eq!(floor.watts(), Some(8_001));
        // Whole watts stay exact.
        let flat = mindestleistung_direktansteuerung(&wp(dec!(6))[0], &cfg()).unwrap();
        assert_eq!(flat.watts(), Some(4_200));
        let scaled = mindestleistung_direktansteuerung(&wp(dec!(20))[0], &cfg()).unwrap();
        assert_eq!(scaled.watts(), Some(8_000));
        // A recommended factor with more places still rounds up.
        let fine = Para14aConfig::try_from(Para14aParameters {
            skalierungsfaktor: dec!(0.4321),
            ..cfg().0
        })
        .unwrap();
        let odd = mindestleistung_direktansteuerung(&wp(dec!(12.345))[0], &fine).unwrap();
        assert_eq!(odd.kw(), dec!(5.3342745));
        assert_eq!(odd.watts(), Some(5_335));
        // EMS: the ceiling of the Ziff. 4.5.2 figure.
        let ems = mindestleistung_ems(
            &[
                Anlage::new(F::Waermepumpe, dec!(20.001)),
                Anlage::new(F::Ladepunkt, dec!(11)),
            ],
            &cfg(),
        )
        .unwrap();
        assert_eq!(ems.kw(), dec!(11.3604));
        assert_eq!(ems.watts(), Some(11_361));
    }

    #[test]
    fn a_floor_beyond_the_watt_range_is_none_not_saturated() {
        let huge = steuerbare_verbrauchseinrichtungen(&[Anlage::new(F::Waermepumpe, Decimal::MAX)])
            .unwrap();
        assert_eq!(
            mindestleistung_direktansteuerung(&huge[0], &cfg())
                .unwrap()
                .watts(),
            None
        );
        let big = steuerbare_verbrauchseinrichtungen(&[Anlage::new(
            F::Waermepumpe,
            dec!(50_000_000_000_000_000),
        )])
        .unwrap();
        assert_eq!(
            mindestleistung_direktansteuerung(&big[0], &cfg())
                .unwrap()
                .watts(),
            None
        );
    }
    use crate::dec;
    use SteuVeFallgruppe as F;

    fn cfg() -> Para14aConfig {
        Para14aConfig::bk6_22_300()
    }

    fn steuve(anlagen: &[Anlage]) -> Vec<SteuVe> {
        steuerbare_verbrauchseinrichtungen(anlagen).unwrap()
    }

    /// Ziff. 2.4.2 read per Betreiber, on both controls.
    #[test]
    fn anlagen_group_per_betreiber() {
        let pumps = |kw, second| {
            [
                Anlage::new(F::Waermepumpe, kw).with_betreiber(7),
                Anlage::new(F::Waermepumpe, kw).with_betreiber(second),
            ]
        };
        let direct = |anlagen: &[Anlage]| -> Decimal {
            steuve(anlagen).iter().map(|s| direkt_kw(s, &cfg())).sum()
        };
        for (kw, one, one_ems, two, two_ems) in [
            (dec!(3), dec!(4.2), Some(dec!(4.2)), dec!(0), None),
            (
                dec!(8),
                dec!(6.4),
                Some(dec!(6.4)),
                dec!(8.4),
                Some(dec!(7.56)),
            ),
            // Grouping can also be worth more than standing alone.
            (
                dec!(12),
                dec!(9.6),
                Some(dec!(9.6)),
                dec!(9.6),
                Some(dec!(8.16)),
            ),
        ] {
            assert_eq!(direct(&pumps(kw, 7)), one, "{kw}");
            assert_eq!(ems_kw(&pumps(kw, 7), &cfg()), one_ems, "{kw}");
            assert_eq!(direct(&pumps(kw, 8)), two, "{kw}");
            assert_eq!(ems_kw(&pumps(kw, 8), &cfg()), two_ems, "{kw}");
        }
    }

    /// The base is the largest scaled group of any Betreiber and Fallgruppe;
    /// interleaved input still sums each group, in input order.
    #[test]
    fn the_largest_group_of_any_betreiber_is_the_base() {
        let anlagen = [
            Anlage::new(F::Waermepumpe, dec!(6)).with_betreiber(2),
            Anlage::new(F::Raumkuehlung, dec!(20)).with_betreiber(1),
            Anlage::new(F::Waermepumpe, dec!(12)),
            Anlage::new(F::Ladepunkt, dec!(11)).with_betreiber(1),
            Anlage::new(F::Waermepumpe, dec!(24)).with_betreiber(2),
        ];
        let shape: Vec<_> = steuve(&anlagen)
            .iter()
            .map(|s| (s.fallgruppe(), s.betreiber(), s.netzanschlussleistung_kw()))
            .collect();
        assert_eq!(
            shape,
            vec![
                (F::Waermepumpe, Some(2), dec!(30)),
                (F::Waermepumpe, None, dec!(12)),
                (F::Raumkuehlung, Some(1), dec!(20)),
                (F::Ladepunkt, Some(1), dec!(11)),
            ]
        );
        // 0,4 × 30 + 3 × 0,70 × 4,2.
        assert_eq!(ems_kw(&anlagen, &cfg()), Some(dec!(20.82)));
    }

    /// Three 5 kW heat pumps are *one* steuVE of 15 kW (Ziff. 2.4.2), which
    /// scales: 0,4 × 15 = 6,0 kW — not the ungrouped n = 3 flat branch, 10,5.
    #[test]
    fn three_five_kilowatt_heat_pumps_are_one_steuve_of_fifteen() {
        let anlagen = [Anlage::new(F::Waermepumpe, dec!(5)); 3];
        let s = steuve(&anlagen);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].netzanschlussleistung_kw(), dec!(15));
        assert_eq!(ems_kw(&anlagen, &cfg()), Some(dec!(6.0)));
        assert_ne!(ems_kw(&anlagen, &cfg()), Some(dec!(10.50)));
    }

    /// Two 3 kW heat pumps: neither alone is a steuVE, together they are one
    /// of 6 kW — not over 11 kW, so the flat 4,2 kW.
    #[test]
    fn two_three_kilowatt_heat_pumps_are_one_steuve_of_six() {
        let anlagen = [Anlage::new(F::Waermepumpe, dec!(3)); 2];
        let s = steuve(&anlagen);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].netzanschlussleistung_kw(), dec!(6));
        assert_eq!(ems_kw(&anlagen, &cfg()), Some(dec!(4.2)));
        assert_eq!(direkt_kw(&s[0], &cfg()), dec!(4.2));
    }

    /// Grouping is per Fallgruppe and only for b and c; a Ladepunkt or a
    /// Speicher stands alone and must itself exceed 4,2 kW.
    #[test]
    fn grouping_is_per_fallgruppe_and_only_for_b_and_c() {
        let s = steuve(&[
            Anlage::new(F::Waermepumpe, dec!(3)),
            Anlage::new(F::Raumkuehlung, dec!(3)),
            Anlage::new(F::Ladepunkt, dec!(3)),
            Anlage::new(F::Ladepunkt, dec!(3)),
            Anlage::new(F::Stromspeicher, dec!(4.2)),
        ]);
        assert!(s.is_empty(), "no group and no single device exceeds 4,2 kW");
        assert_eq!(
            ems_kw(&[Anlage::new(F::Ladepunkt, dec!(4.2))], &cfg()),
            None,
            "\"mehr als 4,2 kW\" is strict"
        );

        let s = steuve(&[
            Anlage::new(F::Ladepunkt, dec!(11)),
            Anlage::new(F::Waermepumpe, dec!(2.5)),
            Anlage::new(F::Raumkuehlung, dec!(4)),
            Anlage::new(F::Waermepumpe, dec!(2.5)),
            Anlage::new(F::Raumkuehlung, dec!(1)),
        ]);
        let shape: Vec<_> = s
            .iter()
            .map(|s| (s.fallgruppe(), s.netzanschlussleistung_kw()))
            .collect();
        assert_eq!(
            shape,
            vec![
                (F::Waermepumpe, dec!(5.0)),
                (F::Raumkuehlung, dec!(5)),
                (F::Ladepunkt, dec!(11)),
            ]
        );
    }

    /// The 4,2 kW a group must exceed is strict, like a single device's.
    #[test]
    fn a_group_of_exactly_the_threshold_is_no_steuve() {
        for gruppe in [F::Waermepumpe, F::Raumkuehlung] {
            let half = Anlage::new(gruppe, dec!(2.1));
            assert!(steuve(&[half, half]).is_empty());
            assert_eq!(
                steuve(&[half, half, Anlage::new(gruppe, dec!(0.001))]).len(),
                1
            );
        }
    }

    #[test]
    fn only_heat_pumps_and_cooling_scale_above_eleven_kilowatts() {
        for gruppe in [F::Ladepunkt, F::Stromspeicher] {
            let s = steuve(&[Anlage::new(gruppe, dec!(50))]);
            assert_eq!(direkt_kw(&s[0], &cfg()), dec!(4.2));
        }
        for gruppe in [F::Waermepumpe, F::Raumkuehlung] {
            let s = steuve(&[Anlage::new(gruppe, dec!(50))]);
            assert_eq!(direkt_kw(&s[0], &cfg()), dec!(20.0));
            // Exactly 11 kW is not "über 11 kW".
            let at = steuve(&[Anlage::new(gruppe, dec!(11))]);
            assert_eq!(direkt_kw(&at[0], &cfg()), dec!(4.2));
        }
    }

    #[test]
    fn the_flat_branch_matches_the_published_formula() {
        for (n, expected) in [
            (1usize, dec!(4.2)),
            (2, dec!(4.2) + dec!(1) * dec!(0.80) * dec!(4.2)),
            (5, dec!(4.2) + dec!(4) * dec!(0.65) * dec!(4.2)),
            (9, dec!(4.2) + dec!(8) * dec!(0.45) * dec!(4.2)),
            (12, dec!(4.2) + dec!(11) * dec!(0.45) * dec!(4.2)),
        ] {
            let anlagen = vec![Anlage::new(F::Ladepunkt, dec!(11)); n];
            assert_eq!(ems_kw(&anlagen, &cfg()), Some(expected), "n = {n}");
        }
    }

    /// `Max(0,4·ΣWP; 0,4·ΣKlima)`, not `0,4 ×` the two summed, and `n` counts
    /// every steuVE.
    #[test]
    fn the_scaled_branch_takes_the_maximum_of_the_two_group_sums() {
        let anlagen = [
            Anlage::new(F::Waermepumpe, dec!(20)),
            Anlage::new(F::Raumkuehlung, dec!(15)),
            Anlage::new(F::Ladepunkt, dec!(11)),
        ];
        // max(8, 6) + 2 × 0,75 × 4,2.
        let expected = dec!(8.0) + dec!(2) * dec!(0.75) * dec!(4.2);
        assert_eq!(ems_kw(&anlagen, &cfg()), Some(expected));
    }

    /// A small heat pump beside a large one is part of the same group.
    #[test]
    fn the_group_sum_includes_every_heat_pump() {
        let anlagen = [
            Anlage::new(F::Waermepumpe, dec!(20)),
            Anlage::new(F::Waermepumpe, dec!(5)),
        ];
        assert_eq!(ems_kw(&anlagen, &cfg()), Some(dec!(10.0)));
    }

    #[test]
    fn the_gleichzeitigkeitsfaktor_table_is_the_published_one() {
        for (n, gzf) in [
            (2usize, dec!(0.80)),
            (3, dec!(0.75)),
            (4, dec!(0.70)),
            (5, dec!(0.65)),
            (6, dec!(0.60)),
            (7, dec!(0.55)),
            (8, dec!(0.50)),
            (9, dec!(0.45)),
            (1_000, dec!(0.45)),
        ] {
            assert_eq!(cfg().gleichzeitigkeitsfaktor(n), Some(gzf), "n = {n}");
        }
        assert_eq!(cfg().gleichzeitigkeitsfaktor(0), None);
        assert_eq!(cfg().gleichzeitigkeitsfaktor(1), None);
    }

    #[test]
    fn dated_edition_drives_both_controls_after_grouping() {
        let edition = Para14aConfig::try_from(Para14aParameters {
            valid_from: Date::constant(2030, 1, 1),
            mindestleistung_kw: dec!(5),
            skalierung_schwelle_kw: dec!(12),
            skalierungsfaktor: dec!(0.5),
            gleichzeitigkeitsfaktoren: vec![
                GzfStufe {
                    from_count: 2,
                    factor: dec!(0.6),
                },
                GzfStufe {
                    from_count: 10,
                    factor: dec!(0.3),
                },
            ],
        })
        .unwrap();
        assert_eq!(edition.parameters().valid_from, Date::constant(2030, 1, 1));
        assert_eq!(edition.gleichzeitigkeitsfaktor(9), Some(dec!(0.6)));
        assert_eq!(edition.gleichzeitigkeitsfaktor(10), Some(dec!(0.3)));
        assert_eq!(edition.gleichzeitigkeitsfaktor(usize::MAX), Some(dec!(0.3)));
        for (rating, direct, ems) in [
            (dec!(6), dec!(5), dec!(8)),
            (dec!(6.001), dec!(6.001), dec!(9.001)),
        ] {
            let devices = [
                Anlage::new(F::Waermepumpe, rating),
                Anlage::new(F::Waermepumpe, rating),
                Anlage::new(F::Ladepunkt, dec!(4.3)),
                Anlage::new(F::Ladepunkt, dec!(4.2)),
            ];
            let grouped = steuve(&devices);
            assert_eq!(grouped.len(), 2);
            assert_eq!(direkt_kw(&grouped[0], &edition), direct);
            assert_eq!(ems_kw(&devices, &edition), Some(ems));
        }
    }

    #[test]
    fn editions_reject_invalid_powers_factors_and_breakpoints() {
        let parameters = cfg().0;
        for (minimum, threshold, factor, err) in [
            (dec!(0), dec!(11), dec!(1), EditionError::Floor),
            (dec!(5), dec!(-1), dec!(1), EditionError::Threshold),
            (dec!(5), dec!(11), dec!(0), EditionError::ScalingFactor),
            (dec!(5), dec!(11), dec!(1.001), EditionError::ScalingFactor),
        ] {
            let p = Para14aParameters {
                mindestleistung_kw: minimum,
                skalierung_schwelle_kw: threshold,
                skalierungsfaktor: factor,
                ..parameters.clone()
            };
            assert_eq!(Para14aConfig::try_from(p), Err(err));
        }
        for starts in [vec![], vec![1], vec![3], vec![2, 2], vec![2, 5, 4]] {
            let p = Para14aParameters {
                gleichzeitigkeitsfaktoren: starts
                    .into_iter()
                    .map(|from_count| GzfStufe {
                        from_count,
                        factor: dec!(1),
                    })
                    .collect(),
                ..parameters.clone()
            };
            assert_eq!(Para14aConfig::try_from(p), Err(EditionError::Breakpoints));
        }
        for factor in [dec!(-0.1), dec!(0), dec!(1.1)] {
            let p = Para14aParameters {
                gleichzeitigkeitsfaktoren: vec![GzfStufe {
                    from_count: 2,
                    factor,
                }],
                ..parameters.clone()
            };
            assert_eq!(
                Para14aConfig::try_from(p),
                Err(EditionError::Gzf { from_count: 2 })
            );
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn invalid_wire_editions_and_negative_floors_are_refused() {
        let base = serde_json::to_value(cfg()).unwrap();
        for (field, invalid) in [
            ("valid_from", serde_json::json!("2024-02-31")),
            ("skalierungsfaktor", serde_json::json!("1.1")),
            ("skalierungsfaktor", serde_json::json!("0")),
            ("mindestleistung_kw", serde_json::json!("-1")),
            ("skalierung_schwelle_kw", serde_json::json!("0")),
            (
                "gleichzeitigkeitsfaktoren",
                serde_json::json!([{"from_count": 2, "factor": "0"}]),
            ),
        ] {
            let mut json = base.clone();
            json[field] = invalid;
            assert!(
                serde_json::from_value::<Para14aConfig>(json).is_err(),
                "{field}"
            );
        }
        let bytes = postcard::to_stdvec(&cfg()).unwrap();
        assert_eq!(
            postcard::from_bytes::<Para14aConfig>(&bytes).unwrap(),
            cfg()
        );
        for kw in ["-3", "0"] {
            assert!(serde_json::from_value::<Mindestleistung>(serde_json::json!(kw)).is_err());
        }
    }

    #[test]
    fn only_exact_positive_power_enters_the_floor() {
        for kind in F::ALL {
            assert!(steuerbare_verbrauchseinrichtungen(&[Anlage::new(kind, dec!(-1))]).is_none());
        }
        let tiny = dec!(0.0000000000000000000000000001);
        assert!(
            steuerbare_verbrauchseinrichtungen(&[
                Anlage::new(F::Waermepumpe, Decimal::MAX),
                Anlage::new(F::Waermepumpe, tiny),
            ])
            .is_none()
        );
        let edition = Para14aConfig::try_from(Para14aParameters {
            mindestleistung_kw: dec!(0.0000000000000000000000000009),
            skalierungsfaktor: dec!(0.01),
            gleichzeitigkeitsfaktoren: vec![GzfStufe {
                from_count: 2,
                factor: dec!(0.1),
            }],
            ..cfg().0
        })
        .unwrap();
        let pump = Anlage::new(F::Waermepumpe, dec!(11.000000000000000000000000001));
        let grouped = steuve(&[pump]);
        // Individually the scaled floor needs 29 fractional digits.
        assert_eq!(
            mindestleistung_direktansteuerung(&grouped[0], &edition),
            None
        );
        assert_eq!(ems_kw(&[pump], &edition), None);
        // The extra unit completes the final digit. Only the final sum must fit.
        assert_eq!(
            ems_kw(&[pump, Anlage::new(F::Ladepunkt, dec!(10))], &edition),
            Some(dec!(0.1100000000000000000000000001))
        );
    }

    #[test]
    fn the_conservative_convention_never_understates_the_share() {
        use Verursachungsregel as R;
        for (netz, steuve, uebrige) in [
            (dec!(10), dec!(6), dec!(8)),
            (dec!(3), dec!(6), dec!(2)),
            (dec!(0), dec!(6), dec!(8)),
            (dec!(14), dec!(6), dec!(8)),
        ] {
            let a = netzwirksamer_leistungsbezug(netz, steuve, None, R::SteuVeZuletzt).unwrap();
            let b = netzwirksamer_leistungsbezug(netz, steuve, Some(uebrige), R::Anteilig).unwrap();
            assert!(a >= b, "{netz}/{steuve}/{uebrige}: {a} < {b}");
            for share in [a, b] {
                assert!(share <= steuve && share <= netz.max(Decimal::ZERO));
                assert!(share >= Decimal::ZERO);
            }
        }
    }

    #[test]
    fn an_exporting_installation_draws_nothing_from_the_grid() {
        use Verursachungsregel as R;
        assert_eq!(
            netzwirksamer_leistungsbezug(dec!(-4), dec!(6), None, R::SteuVeZuletzt),
            Some(Decimal::ZERO),
        );
        assert_eq!(
            netzwirksamer_leistungsbezug(dec!(-4), dec!(6), Some(dec!(8)), R::Anteilig),
            Some(Decimal::ZERO),
        );
    }

    #[test]
    fn pro_rata_refuses_to_guess_the_rest_of_the_installation() {
        assert_eq!(
            netzwirksamer_leistungsbezug(dec!(10), dec!(6), None, Verursachungsregel::Anteilig),
            None,
        );
        assert_eq!(
            netzwirksamer_leistungsbezug(
                dec!(0),
                dec!(0),
                Some(dec!(0)),
                Verursachungsregel::Anteilig
            ),
            Some(Decimal::ZERO),
        );
    }

    /// A reduction may push the netzwirksamer Leistungsbezug down, but never
    /// below the floor.
    #[test]
    fn a_reduction_is_bounded_below_by_the_mindestleistung() {
        let anlagen = [
            Anlage::new(F::Ladepunkt, dec!(11)),
            Anlage::new(F::Waermepumpe, dec!(20)),
        ];
        let floor = ems_kw(&anlagen, &cfg()).unwrap();
        // Max(0,4×20; 0) = 8, plus (2−1) × 0,80 × 4,2 = 3,36.
        assert_eq!(floor, dec!(11.360));
        let drawn = netzwirksamer_leistungsbezug(
            dec!(31),
            dec!(31),
            None,
            Verursachungsregel::SteuVeZuletzt,
        )
        .unwrap();
        assert_eq!(drawn - floor, dec!(19.640), "the abregelbare Leistung");
    }
}
