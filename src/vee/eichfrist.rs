//! The Eichfrist: until when a Messgerät's values may be used in commerce.
//!
//! [MessEG § 37 Abs. 1]: *"Messgeräte dürfen nicht ungeeicht verwendet werden"*
//! once the Eichfrist has run out or ended early. A value measured after that
//! is not billable. [`Gueltigkeit`] says until when a device is covered.
//!
//! ```rust
//! use metering::vee::eichfrist::{Fristbeginn, Gueltigkeit, Messgeraet};
//! use jiff::civil::date;
//!
//! // An electronic electricity meter (Anlage 7 Nr. 6.3, eight years) marked 2026.
//! let g = Gueltigkeit::new(Messgeraet::ElektronischerZaehler, Fristbeginn::Kennzeichnungsjahr(2026))?;
//! assert_eq!(g.last_day(), Some(date(2034, 12, 31)));
//! assert!(g.covers_day(date(2034, 12, 31)));
//! assert!(!g.covers_day(date(2035, 1, 1)));
//! # Ok::<(), metering::vee::eichfrist::EichfristError>(())
//! ```
//!
//! ## The rule
//!
//! - **The period** — [MessEV § 34 Abs. 1]: *"Die Eichfrist eines Messgeräts
//!   beträgt zwei Jahre, soweit nicht etwas anderes bestimmt ist"*, in
//!   Anlage 7 ([`Messgeraet`]) or in a Bauartzulassung granted up to
//!   31.12.2014 (pass its period as an [`Eichfrist`]).
//! - **The start** — the day of Eichung, or the placing on the market for a
//!   device under MessEG Abschnitt 2 ([MessEG § 37 Abs. 1 Satz 2]: *"beginnt
//!   die Eichfrist mit dem Inverkehrbringen"*). Unknown placing: § 34 Abs. 2
//!   and 3 presume the year of the § 14 marking ([`Fristbeginn::Kennzeichnungsjahr`]).
//! - **A late re-verification** — *"beginnt die neue Eichfrist mit Ablauf der
//!   vorausgegangenen Eichfrist"*, unless the device was *"nachweislich länger
//!   als ein Jahr nicht verwendet"* ([`Fristbeginn::Nacheichung`]).
//! - **The end** — a period of a year or more ends *"erst mit dem Ende des
//!   Jahres, in dem die Frist rechnerisch endet"* (§ 34 Abs. 2); a shorter one
//!   *"mit dem Ablauf des Kalendermonats, in dem die Frist rechnerisch endet"*
//!   (§ 34 Abs. 3). The arithmetic end follows §§ 187 Abs. 1, 188 BGB.
//! - **An early end** — MessEG § 37 Abs. 2 (a failed requirement, an
//!   intervention, a removed mark, …): your dated fact, [`Gueltigkeit::ended_early`].
//! - **A timely application** — [MessEG § 38 Satz 1]: applied for *"mindestens
//!   zehn Wochen vor Ablauf der Eichfrist"*, the device counts as verified *"bis
//!   zum Zeitpunkt der behördlichen Überprüfung"*, [`Gueltigkeit::with_application`].
//!
//! Your input, not computed: a § 35 MessEV extension by sampling (the
//! authority's decision; pass its end as the start of a new [`Gueltigkeit`]
//! or compare against it yourself) and a permission under § 38 Satz 2.
//! A Heizkostenverteiler carries no Eichfrist
//! ([`ObisCode::is_heat_cost_allocator`](crate::ids::obis::ObisCode::is_heat_cost_allocator)).
//!
//! Coverage is judged in Europe/Berlin: a span ending 31 December covers
//! values up to midnight local time, 23:00 UTC in winter.

use jiff::civil::{Date, date};
use jiff::{Span, Timestamp, ToSpan};

use crate::time::calendar::DayBoundary;

/// The length of an Eichfrist: years, months, or not limited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "SCREAMING_SNAKE_CASE"))]
pub enum Eichfrist {
    /// Whole years.
    Jahre(u8),
    /// Whole months; twelve or more end at the year end like years
    /// (§ 34 Abs. 2 applies to *"Eichfristen, die mindestens ein Jahr betragen"*).
    Monate(u8),
    /// *"nicht befristet"* in Anlage 7: the device has no Eichfrist.
    Unbefristet,
}

impl Eichfrist {
    /// Two years — MessEV § 34 Abs. 1, for a device Anlage 7 does not list.
    pub const STANDARD: Self = Self::Jahre(2);
}

/// A device kind of MessEV Anlage 7, coded by its Ordnungsnummer.
///
/// The sections for water (5.5), gas (5.6), electricity (6), heat and cold
/// (7) and the gas-quality devices (10). Another kind: [`Eichfrist::STANDARD`]
/// or its Anlage 7 period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Messgeraet {
    /// 5.5.1 Wasserzähler für Kaltwasser and their mechanical Zusatzeinrichtungen.
    Kaltwasserzaehler,
    /// 5.5.2 Wasserzähler für Warmwasser.
    Warmwasserzaehler,
    /// 5.5.3 Electronic Zusatzeinrichtungen for water meters.
    WasserZusatzeinrichtung,
    /// 5.5.4 Kondensatwasserzähler.
    Kondensatwasserzaehler,
    /// 5.5.5 Einrichtungen zur Messwertübertragung on water meters.
    WasserMesswertuebertragung,
    /// 5.6.1 Gaszähler not listed under 5.6.2 to 5.6.13 (Wirkdruckgaszähler excepted).
    Gaszaehler,
    /// 5.6.2 Balgengaszähler up to 10 m³/h; Turbinenradgaszähler with
    /// permanently lubricated bearings; Ultraschallgaszähler from 1 600 m³/h.
    GaszaehlerKlein,
    /// 5.6.3 Balgengaszähler above 10 and below 25 m³/h; lubricated
    /// Turbinenradgaszähler up to 4 000 m³/h; Wirbelgaszähler.
    GaszaehlerMittel,
    /// 5.6.4 Balgen- and Drehkolbengaszähler of 25 to 1 600 m³/h.
    GaszaehlerGross,
    /// 5.6.5 Lubricated Turbinenradgaszähler above 4 000 and below 16 000 m³/h.
    TurbinenradgaszaehlerGross,
    /// 5.6.6 Drehkolbengaszähler above 1 600 m³/h; lubricated
    /// Turbinenradgaszähler from 16 000 m³/h.
    GaszaehlerSehrGross,
    /// 5.6.7 Large gas meters between constant partners with a
    /// Vergleichszähler checked at least yearly.
    GaszaehlerMitVergleichszaehler,
    /// 5.6.8 Wirkdruckgaszähler under the filter or Blenden conditions.
    Wirkdruckgaszaehler,
    /// 5.6.9 Temperatur-, Zustands- und Dichte-Mengenumwerter.
    Mengenumwerter,
    /// 5.6.10 Mechanical Zusatzeinrichtungen for gas meters.
    GasZusatzeinrichtungMechanisch,
    /// 5.6.11 Electronic Zusatzeinrichtungen for gas meters.
    GasZusatzeinrichtungElektronisch,
    /// 5.6.12 Gebergeräte for gas meters.
    GasGebergeraet,
    /// 5.6.13 Umschalt- und Zuschalteinrichtungen for gas meters.
    GasUmschalteinrichtung,
    /// 6.1 Electricity meters with an Induktionsmesswerk (Ferraris).
    Induktionszaehler,
    /// 6.2 Ferraris Messwandlerzähler, mechanical Mehrtarif-, Maximum- and
    /// Überverbrauchszähler, mechanical Zusatzeinrichtungen.
    InduktionszaehlerSonderbauart,
    /// 6.3 Electricity meters with an electronic Messwerk, and electronic
    /// Zusatzeinrichtungen.
    ElektronischerZaehler,
    /// 6.4 Direct-current meters other than 6.5.
    Gleichstromzaehler,
    /// 6.5 Direct-current meters with an electronic Messwerk.
    ElektronischerGleichstromzaehler,
    /// 6.6 Messwandler for electricity meters.
    Messwandler,
    /// 6.7 Measuring devices and Zusatzeinrichtungen for electric vehicles and
    /// at Ladepunkte.
    Ladeeinrichtung,
    /// 6.8 Smart-Meter-Gateways and Kommunikationsadapter.
    SmartMeterGateway,
    /// 7.1 Wärmezähler und Kältezähler.
    Waermezaehler,
    /// 7.2 Warm- und Heißwasserzähler für Wärmetauscher-Kreislaufsysteme.
    Heisswasserzaehler,
    /// 7.3 Electronic Zusatzeinrichtungen for heat and cold meters.
    WaermeZusatzeinrichtung,
    /// 10.1 Brennwertmessgeräte für Gase.
    Brennwertmessgeraet,
    /// 10.2 Brennwert-Mengenumwerter für Gase.
    BrennwertMengenumwerter,
    /// 10.3 Gasdruckregelgeräte zur thermischen Gasabrechnung, checked as
    /// Anlage 7 requires.
    Gasdruckregelgeraet,
}

impl Messgeraet {
    /// Every kind, in Anlage 7 order.
    pub const ALL: [Self; 32] = [
        Self::Kaltwasserzaehler,
        Self::Warmwasserzaehler,
        Self::WasserZusatzeinrichtung,
        Self::Kondensatwasserzaehler,
        Self::WasserMesswertuebertragung,
        Self::Gaszaehler,
        Self::GaszaehlerKlein,
        Self::GaszaehlerMittel,
        Self::GaszaehlerGross,
        Self::TurbinenradgaszaehlerGross,
        Self::GaszaehlerSehrGross,
        Self::GaszaehlerMitVergleichszaehler,
        Self::Wirkdruckgaszaehler,
        Self::Mengenumwerter,
        Self::GasZusatzeinrichtungMechanisch,
        Self::GasZusatzeinrichtungElektronisch,
        Self::GasGebergeraet,
        Self::GasUmschalteinrichtung,
        Self::Induktionszaehler,
        Self::InduktionszaehlerSonderbauart,
        Self::ElektronischerZaehler,
        Self::Gleichstromzaehler,
        Self::ElektronischerGleichstromzaehler,
        Self::Messwandler,
        Self::Ladeeinrichtung,
        Self::SmartMeterGateway,
        Self::Waermezaehler,
        Self::Heisswasserzaehler,
        Self::WaermeZusatzeinrichtung,
        Self::Brennwertmessgeraet,
        Self::BrennwertMengenumwerter,
        Self::Gasdruckregelgeraet,
    ];

    /// The Anlage 7 Ordnungsnummer — the code, the `serde` tag and the
    /// [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Kaltwasserzaehler => "5.5.1",
            Self::Warmwasserzaehler => "5.5.2",
            Self::WasserZusatzeinrichtung => "5.5.3",
            Self::Kondensatwasserzaehler => "5.5.4",
            Self::WasserMesswertuebertragung => "5.5.5",
            Self::Gaszaehler => "5.6.1",
            Self::GaszaehlerKlein => "5.6.2",
            Self::GaszaehlerMittel => "5.6.3",
            Self::GaszaehlerGross => "5.6.4",
            Self::TurbinenradgaszaehlerGross => "5.6.5",
            Self::GaszaehlerSehrGross => "5.6.6",
            Self::GaszaehlerMitVergleichszaehler => "5.6.7",
            Self::Wirkdruckgaszaehler => "5.6.8",
            Self::Mengenumwerter => "5.6.9",
            Self::GasZusatzeinrichtungMechanisch => "5.6.10",
            Self::GasZusatzeinrichtungElektronisch => "5.6.11",
            Self::GasGebergeraet => "5.6.12",
            Self::GasUmschalteinrichtung => "5.6.13",
            Self::Induktionszaehler => "6.1",
            Self::InduktionszaehlerSonderbauart => "6.2",
            Self::ElektronischerZaehler => "6.3",
            Self::Gleichstromzaehler => "6.4",
            Self::ElektronischerGleichstromzaehler => "6.5",
            Self::Messwandler => "6.6",
            Self::Ladeeinrichtung => "6.7",
            Self::SmartMeterGateway => "6.8",
            Self::Waermezaehler => "7.1",
            Self::Heisswasserzaehler => "7.2",
            Self::WaermeZusatzeinrichtung => "7.3",
            Self::Brennwertmessgeraet => "10.1",
            Self::BrennwertMengenumwerter => "10.2",
            Self::Gasdruckregelgeraet => "10.3",
        }
    }

    /// Its Eichfrist under Anlage 7.
    #[must_use]
    pub const fn eichfrist(self) -> Eichfrist {
        use Eichfrist::{Jahre, Unbefristet};
        match self {
            Self::Brennwertmessgeraet => Jahre(1),
            Self::Wirkdruckgaszaehler | Self::Gleichstromzaehler => Jahre(4),
            Self::Gaszaehler
            | Self::Mengenumwerter
            | Self::GasZusatzeinrichtungMechanisch
            | Self::BrennwertMengenumwerter => Jahre(5),
            Self::Kaltwasserzaehler
            | Self::Warmwasserzaehler
            | Self::Waermezaehler
            | Self::Heisswasserzaehler => Jahre(6),
            Self::WasserZusatzeinrichtung
            | Self::Kondensatwasserzaehler
            | Self::GaszaehlerKlein
            | Self::GasZusatzeinrichtungElektronisch
            | Self::ElektronischerZaehler
            | Self::ElektronischerGleichstromzaehler
            | Self::Ladeeinrichtung
            | Self::WaermeZusatzeinrichtung => Jahre(8),
            Self::GaszaehlerMittel | Self::InduktionszaehlerSonderbauart => Jahre(12),
            Self::GaszaehlerGross | Self::TurbinenradgaszaehlerGross | Self::Induktionszaehler => {
                Jahre(16)
            }
            Self::WasserMesswertuebertragung
            | Self::GaszaehlerSehrGross
            | Self::GaszaehlerMitVergleichszaehler
            | Self::GasGebergeraet
            | Self::GasUmschalteinrichtung
            | Self::Messwandler
            | Self::SmartMeterGateway
            | Self::Gasdruckregelgeraet => Unbefristet,
        }
    }
}

crate::ids::codes::string_codes! {
    Messgeraet;
}

impl From<Messgeraet> for Eichfrist {
    fn from(kind: Messgeraet) -> Self {
        kind.eichfrist()
    }
}

/// Where the Eichfrist starts — MessEV § 34 Abs. 1 to 3, MessEG § 37 Abs. 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "SCREAMING_SNAKE_CASE"))]
pub enum Fristbeginn {
    /// The day of Eichung (§ 34 Abs. 1 Satz 2).
    Eichung(#[cfg_attr(feature = "serde", serde(with = "crate::wire::iso_date"))] Date),
    /// The day the device was placed on the market after a conformity
    /// assessment (MessEG § 37 Abs. 1 Satz 2).
    Inverkehrbringen(#[cfg_attr(feature = "serde", serde(with = "crate::wire::iso_date"))] Date),
    /// Only the year of the § 14 marking is known: placed on the market in
    /// that year (§ 34 Abs. 2 Satz 2), at its end for a period under twelve
    /// months (Abs. 3 Satz 2).
    Kennzeichnungsjahr(i16),
    /// A re-verification. After the previous end it starts *"mit Ablauf der
    /// vorausgegangenen Eichfrist"* (§ 34 Abs. 1 Satz 3); on the day of
    /// Eichung when it was not late, or when the device was demonstrably
    /// unused for more than a year after that end (Satz 4).
    Nacheichung {
        /// The day of the new Eichung.
        #[cfg_attr(feature = "serde", serde(with = "crate::wire::iso_date"))]
        eichung: Date,
        /// The last day of the previous Eichfrist ([`Gueltigkeit::last_day`]).
        #[cfg_attr(feature = "serde", serde(with = "crate::wire::iso_date"))]
        bisheriges_ende: Date,
        /// The device was demonstrably not used for more than a year after
        /// that end — your evidence.
        ungenutzt: bool,
    },
}

/// Why an Eichfrist could not be computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EichfristError {
    /// A period of zero years or months.
    #[error("an Eichfrist of zero length")]
    ZeroPeriod,
    /// Disuse for more than a year was claimed, but the Eichung is not more
    /// than a year after the previous end.
    #[error("disuse of more than a year needs an Eichung more than a year after {bisheriges_ende}")]
    DisuseTooShort {
        /// The previous end.
        bisheriges_ende: Date,
    },
    /// A date or the end lies outside the supported calendar years.
    #[error("the Eichfrist leaves the supported calendar")]
    Calendar,
}

/// The span in which a device's values may be used in commerce.
///
/// Built from the period and the start ([`new`](Self::new)), then narrowed by
/// an early end or widened by a timely application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gueltigkeit {
    /// The Eichfrist's last day; `None` when not limited.
    last_day: Option<Date>,
    /// The first instant after the Eichfrist (Berlin midnight after `last_day`).
    statutory_end: Option<Timestamp>,
    /// MessEG § 38: `Some(check)` after a timely application; `Some(None)`
    /// while no check is dated.
    until_check: Option<Option<Timestamp>>,
    /// MessEG § 37 Abs. 2.
    early_end: Option<Timestamp>,
}

impl Gueltigkeit {
    /// The Eichfrist of a device with this period or [`Messgeraet`] from this start.
    ///
    /// # Errors
    ///
    /// [`EichfristError::ZeroPeriod`], [`EichfristError::DisuseTooShort`],
    /// [`EichfristError::Calendar`].
    pub fn new(frist: impl Into<Eichfrist>, beginn: Fristbeginn) -> Result<Self, EichfristError> {
        let frist = frist.into();
        let span: Span = match frist {
            Eichfrist::Unbefristet => {
                return Ok(Self {
                    last_day: None,
                    statutory_end: None,
                    until_check: None,
                    early_end: None,
                });
            }
            Eichfrist::Jahre(0) | Eichfrist::Monate(0) => return Err(EichfristError::ZeroPeriod),
            Eichfrist::Jahre(n) => i64::from(n).years(),
            Eichfrist::Monate(n) => i64::from(n).months(),
        };
        let at_least_a_year = matches!(frist, Eichfrist::Jahre(_))
            || matches!(frist, Eichfrist::Monate(n) if n >= 12);

        let event = event_day(beginn)?;
        // §§ 187 Abs. 1, 188 Abs. 2 and 3 BGB: the event day is not counted;
        // the period ends with the day of the same number, or the month's last.
        let arithmetic = event
            .checked_add(span)
            .map_err(|_| EichfristError::Calendar)?;
        let last_day = if at_least_a_year {
            date(arithmetic.year(), 12, 31)
        } else {
            arithmetic.last_of_month()
        };
        let statutory_end = DayBoundary::Strom
            .day(last_day)
            .ok_or(EichfristError::Calendar)?
            .end();
        Ok(Self {
            last_day: Some(last_day),
            statutory_end: Some(statutory_end),
            until_check: None,
            early_end: None,
        })
    }

    /// The Eichfrist ended early at `at` — MessEG § 37 Abs. 2. A later instant
    /// than the current end changes nothing.
    #[must_use]
    pub fn ended_early(mut self, at: Timestamp) -> Self {
        self.early_end = Some(self.early_end.map_or(at, |e| e.min(at)));
        self
    }

    /// The Eichung was applied for on `applied`; the authority checked the
    /// device at `checked` (`None`: not yet) — MessEG § 38 Satz 1.
    ///
    /// Applied for on the last day minus 70 days or earlier, the device
    /// stays covered past its Eichfrist until the check; applied for later,
    /// nothing changes. No effect on a device without an Eichfrist.
    #[must_use]
    pub fn with_application(mut self, applied: Date, checked: Option<Timestamp>) -> Self {
        // At least ten weeks before the expiry at the end of `last_day`:
        // the end of the application day lies 70 days or more before it.
        let timely = self
            .last_day
            .and_then(|last| last.checked_sub(70.days()).ok())
            .is_some_and(|latest| applied <= latest);
        if timely {
            self.until_check = Some(checked);
        }
        self
    }

    /// The Eichfrist's last day under MessEV § 34; `None` when the device
    /// kind is not limited. Early ends and applications do not move it.
    #[must_use]
    pub const fn last_day(&self) -> Option<Date> {
        self.last_day
    }

    /// The first instant at which the device's values are no longer
    /// covered, early end and timely application applied; `None` when they
    /// stay covered.
    #[must_use]
    pub fn end(&self) -> Option<Timestamp> {
        let regular = match self.until_check {
            Some(check) => check,
            None => self.statutory_end,
        };
        match (regular, self.early_end) {
            (Some(r), Some(e)) => Some(r.min(e)),
            (r, e) => r.or(e),
        }
    }

    /// A value measured at `instant` is covered.
    #[must_use]
    pub fn covers(&self, instant: Timestamp) -> bool {
        self.end().is_none_or(|end| instant < end)
    }

    /// The whole Berlin calendar day `day` is covered. `false` outside the
    /// supported years.
    #[must_use]
    pub fn covers_day(&self, day: Date) -> bool {
        DayBoundary::Strom
            .day(day)
            .is_some_and(|d| self.covers_interval(d.start(), d.end()))
    }

    /// The half-open interval `[start, end)` lies wholly inside the span:
    /// a quarter-hour straddling the end is not covered. `false` for an
    /// empty or reversed interval.
    #[must_use]
    pub fn covers_interval(&self, start: Timestamp, end: Timestamp) -> bool {
        start < end && self.end().is_none_or(|limit| end <= limit)
    }
}

/// The day from which the period is counted (the day itself not counted).
fn event_day(beginn: Fristbeginn) -> Result<Date, EichfristError> {
    let day = match beginn {
        Fristbeginn::Eichung(day) | Fristbeginn::Inverkehrbringen(day) => day,
        Fristbeginn::Kennzeichnungsjahr(year) => {
            Date::new(year, 12, 31).map_err(|_| EichfristError::Calendar)?
        }
        Fristbeginn::Nacheichung {
            eichung,
            bisheriges_ende,
            ungenutzt,
        } => {
            if ungenutzt {
                let year_after = bisheriges_ende
                    .checked_add(1.year())
                    .map_err(|_| EichfristError::Calendar)?;
                if eichung <= year_after {
                    return Err(EichfristError::DisuseTooShort { bisheriges_ende });
                }
                eichung
            } else {
                // Satz 3 for a late Eichung, Satz 2 for a timely one.
                eichung.min(bisheriges_ende)
            }
        }
    };
    if DayBoundary::Strom.day(day).is_none() {
        return Err(EichfristError::Calendar);
    }
    Ok(day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ts;
    use Eichfrist::{Jahre, Monate, Unbefristet};

    fn last(frist: impl Into<Eichfrist>, beginn: Fristbeginn) -> Option<Date> {
        Gueltigkeit::new(frist, beginn).unwrap().last_day()
    }

    #[test]
    fn anlage_7_periods() {
        let expected = [
            ("5.5.1", Jahre(6)),
            ("5.5.2", Jahre(6)),
            ("5.5.3", Jahre(8)),
            ("5.5.4", Jahre(8)),
            ("5.5.5", Unbefristet),
            ("5.6.1", Jahre(5)),
            ("5.6.2", Jahre(8)),
            ("5.6.3", Jahre(12)),
            ("5.6.4", Jahre(16)),
            ("5.6.5", Jahre(16)),
            ("5.6.6", Unbefristet),
            ("5.6.7", Unbefristet),
            ("5.6.8", Jahre(4)),
            ("5.6.9", Jahre(5)),
            ("5.6.10", Jahre(5)),
            ("5.6.11", Jahre(8)),
            ("5.6.12", Unbefristet),
            ("5.6.13", Unbefristet),
            ("6.1", Jahre(16)),
            ("6.2", Jahre(12)),
            ("6.3", Jahre(8)),
            ("6.4", Jahre(4)),
            ("6.5", Jahre(8)),
            ("6.6", Unbefristet),
            ("6.7", Jahre(8)),
            ("6.8", Unbefristet),
            ("7.1", Jahre(6)),
            ("7.2", Jahre(6)),
            ("7.3", Jahre(8)),
            ("10.1", Jahre(1)),
            ("10.2", Jahre(5)),
            ("10.3", Unbefristet),
        ];
        assert_eq!(expected.len(), Messgeraet::ALL.len());
        for (kind, (code, frist)) in Messgeraet::ALL.iter().zip(expected) {
            assert_eq!(kind.as_str(), code);
            assert_eq!(kind.eichfrist(), frist, "{code}");
        }
    }

    #[test]
    fn the_standard_period_is_two_years() {
        assert_eq!(Eichfrist::STANDARD, Jahre(2));
        assert_eq!(
            last(Eichfrist::STANDARD, Fristbeginn::Eichung(date(2026, 3, 1))),
            Some(date(2028, 12, 31))
        );
    }

    #[test]
    fn a_period_of_years_ends_at_the_year_end() {
        // § 34 Abs. 2: an Eichung on 1 January still ends with the year
        // eight years on; so does one on 31 December.
        for day in [date(2026, 1, 1), date(2026, 6, 15), date(2026, 12, 31)] {
            assert_eq!(
                last(Messgeraet::ElektronischerZaehler, Fristbeginn::Eichung(day)),
                Some(date(2034, 12, 31))
            );
        }
        assert_eq!(
            last(
                Messgeraet::GaszaehlerKlein,
                Fristbeginn::Inverkehrbringen(date(2026, 9, 1))
            ),
            Some(date(2034, 12, 31))
        );
    }

    #[test]
    fn the_marking_year_is_presumed() {
        assert_eq!(
            last(
                Messgeraet::ElektronischerZaehler,
                Fristbeginn::Kennzeichnungsjahr(2026)
            ),
            Some(date(2034, 12, 31))
        );
        // Abs. 3 Satz 2: placed on the market at the end of the marking year.
        assert_eq!(
            last(Monate(6), Fristbeginn::Kennzeichnungsjahr(2026)),
            Some(date(2027, 6, 30))
        );
    }

    #[test]
    fn periods_of_months_end_at_the_month_end() {
        // § 34 Abs. 3; § 188 Abs. 3 BGB: 31 August + 6 months is 28 February.
        assert_eq!(
            last(Monate(6), Fristbeginn::Eichung(date(2026, 8, 31))),
            Some(date(2027, 2, 28))
        );
        assert_eq!(
            last(Monate(6), Fristbeginn::Eichung(date(2026, 8, 1))),
            Some(date(2027, 2, 28))
        );
        // Twelve months are a year: Abs. 2, the year end.
        assert_eq!(
            last(Monate(12), Fristbeginn::Eichung(date(2026, 3, 1))),
            Some(date(2027, 12, 31))
        );
        assert_eq!(
            last(Monate(11), Fristbeginn::Eichung(date(2026, 3, 1))),
            Some(date(2027, 2, 28))
        );
    }

    #[test]
    fn late_reverification_chains_from_the_old_end() {
        let late = Fristbeginn::Nacheichung {
            eichung: date(2027, 3, 15),
            bisheriges_ende: date(2026, 12, 31),
            ungenutzt: false,
        };
        assert_eq!(
            last(Messgeraet::ElektronischerZaehler, late),
            Some(date(2034, 12, 31))
        );
        // Not late: counted from the day of Eichung.
        let timely = Fristbeginn::Nacheichung {
            eichung: date(2026, 11, 2),
            bisheriges_ende: date(2026, 12, 31),
            ungenutzt: false,
        };
        assert_eq!(
            last(Messgeraet::ElektronischerZaehler, timely),
            Some(date(2034, 12, 31))
        );
        // Months: the chain starts at the old month end.
        let months = Fristbeginn::Nacheichung {
            eichung: date(2027, 5, 20),
            bisheriges_ende: date(2027, 2, 28),
            ungenutzt: false,
        };
        assert_eq!(last(Monate(6), months), Some(date(2027, 8, 31)));
    }

    #[test]
    fn disuse_restarts_on_the_day_of_eichung() {
        let unused = Fristbeginn::Nacheichung {
            eichung: date(2028, 3, 15),
            bisheriges_ende: date(2026, 12, 31),
            ungenutzt: true,
        };
        assert_eq!(
            last(Messgeraet::ElektronischerZaehler, unused),
            Some(date(2036, 12, 31))
        );
        // Without the evidence, the chain holds.
        let used = Fristbeginn::Nacheichung {
            eichung: date(2028, 3, 15),
            bisheriges_ende: date(2026, 12, 31),
            ungenutzt: false,
        };
        assert_eq!(
            last(Messgeraet::ElektronischerZaehler, used),
            Some(date(2034, 12, 31))
        );
    }

    #[test]
    fn disuse_needs_more_than_a_year() {
        for eichung in [date(2027, 3, 15), date(2027, 12, 31), date(2026, 6, 1)] {
            let claim = Fristbeginn::Nacheichung {
                eichung,
                bisheriges_ende: date(2026, 12, 31),
                ungenutzt: true,
            };
            assert_eq!(
                Gueltigkeit::new(Messgeraet::ElektronischerZaehler, claim),
                Err(EichfristError::DisuseTooShort {
                    bisheriges_ende: date(2026, 12, 31)
                })
            );
        }
        let first_possible = Fristbeginn::Nacheichung {
            eichung: date(2028, 1, 1),
            bisheriges_ende: date(2026, 12, 31),
            ungenutzt: true,
        };
        assert_eq!(
            last(Messgeraet::ElektronischerZaehler, first_possible),
            Some(date(2036, 12, 31))
        );
    }

    #[test]
    fn unlimited_kinds_have_no_end() {
        let g = Gueltigkeit::new(
            Messgeraet::SmartMeterGateway,
            Fristbeginn::Kennzeichnungsjahr(2020),
        )
        .unwrap();
        assert_eq!(g.last_day(), None);
        assert_eq!(g.end(), None);
        assert!(g.covers(ts("9000-01-01T00:00:00Z")));
        // An application changes nothing; an early end still ends it.
        let g = g.with_application(date(2030, 1, 1), None);
        assert_eq!(g.end(), None);
        let g = g.ended_early(ts("2030-05-10T12:00:00Z"));
        assert_eq!(g.end(), Some(ts("2030-05-10T12:00:00Z")));
    }

    #[test]
    fn coverage_is_judged_at_berlin_midnight() {
        let g = Gueltigkeit::new(
            Messgeraet::ElektronischerZaehler,
            Fristbeginn::Kennzeichnungsjahr(2026),
        )
        .unwrap();
        assert_eq!(g.end(), Some(ts("2034-12-31T23:00:00Z")));
        assert!(g.covers(ts("2034-12-31T22:59:59Z")));
        assert!(!g.covers(ts("2034-12-31T23:15:00Z")));
        assert!(g.covers_interval(ts("2034-12-31T22:45:00Z"), ts("2034-12-31T23:00:00Z")));
        assert!(!g.covers_interval(ts("2034-12-31T23:00:00Z"), ts("2034-12-31T23:15:00Z")));
        assert!(!g.covers_interval(ts("2034-12-31T22:50:00Z"), ts("2034-12-31T23:05:00Z")));
        assert!(!g.covers_interval(ts("2030-01-01T00:00:00Z"), ts("2030-01-01T00:00:00Z")));
        assert!(g.covers_day(date(2034, 12, 31)));
        assert!(!g.covers_day(date(2035, 1, 1)));
    }

    #[test]
    fn an_early_end_shortens_and_never_lengthens() {
        let g = Gueltigkeit::new(
            Messgeraet::ElektronischerZaehler,
            Fristbeginn::Kennzeichnungsjahr(2026),
        )
        .unwrap();
        let tampered = g.ended_early(ts("2030-05-10T12:00:00Z"));
        assert!(tampered.covers(ts("2030-05-10T11:59:59Z")));
        assert!(!tampered.covers(ts("2030-05-10T12:00:00Z")));
        assert!(!tampered.covers_day(date(2030, 5, 10)));
        assert_eq!(tampered.last_day(), Some(date(2034, 12, 31)));
        let later = g.ended_early(ts("2040-01-01T00:00:00Z"));
        assert_eq!(later.end(), g.end());
        // Two early ends: the first counts.
        let twice = tampered.ended_early(ts("2031-01-01T00:00:00Z"));
        assert_eq!(twice.end(), Some(ts("2030-05-10T12:00:00Z")));
    }

    #[test]
    fn a_timely_application_covers_until_the_check() {
        let g = Gueltigkeit::new(
            Messgeraet::ElektronischerZaehler,
            Fristbeginn::Kennzeichnungsjahr(2026),
        )
        .unwrap();
        // 31.12.2034 − 70 days = 22.10.2034: ten weeks before the expiry.
        let timely = g.with_application(date(2034, 10, 22), None);
        assert_eq!(timely.end(), None);
        assert!(timely.covers_day(date(2035, 1, 10)));
        let late = g.with_application(date(2034, 10, 23), None);
        assert_eq!(late.end(), g.end());
        assert!(!late.covers_day(date(2035, 1, 10)));

        let checked = g.with_application(date(2034, 6, 1), Some(ts("2035-02-15T09:00:00Z")));
        assert!(checked.covers(ts("2035-02-15T08:59:59Z")));
        assert!(!checked.covers(ts("2035-02-15T09:00:00Z")));
        assert_eq!(checked.last_day(), Some(date(2034, 12, 31)));
        // An early end still wins.
        let both = checked.ended_early(ts("2033-01-01T00:00:00Z"));
        assert_eq!(both.end(), Some(ts("2033-01-01T00:00:00Z")));
    }

    #[test]
    fn refusals() {
        assert_eq!(
            Gueltigkeit::new(Jahre(0), Fristbeginn::Eichung(date(2026, 1, 1))),
            Err(EichfristError::ZeroPeriod)
        );
        assert_eq!(
            Gueltigkeit::new(Monate(0), Fristbeginn::Eichung(date(2026, 1, 1))),
            Err(EichfristError::ZeroPeriod)
        );
        assert_eq!(
            Gueltigkeit::new(Jahre(8), Fristbeginn::Kennzeichnungsjahr(9998)),
            Err(EichfristError::Calendar)
        );
        assert_eq!(
            Gueltigkeit::new(Jahre(8), Fristbeginn::Eichung(date(1800, 1, 1))),
            Err(EichfristError::Calendar)
        );
    }
}
