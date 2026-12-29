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
//!
//! // Why: the presumed marking year, then the year end.
//! let start = g.start().unwrap();
//! assert_eq!(start.event_day, date(2026, 12, 31)); // the presumed day, not counted
//! assert_eq!(start.rule.citation(), "MessEV § 34 Abs. 2 Satz 2");
//! assert_eq!(g.end_rule().unwrap().citation(), "MessEV § 34 Abs. 2 Satz 1");
//! // The last day to apply for Eichung in time (MessEG § 38).
//! assert_eq!(g.latest_application_day(), Some(date(2034, 10, 22)));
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
//! - **An extension** — the authority *"verlängert auf Antrag die Eichfrist"*
//!   of a lot after sampling ([MessEV § 35 Satz 1]); the decided last day is
//!   your input, [`Gueltigkeit::with_extension`], once more for a follow-up
//!   extension.
//!
//! Your input, not computed: whether a lot is extended (the sampling is the
//! authority's procedure), when to apply for it, and a permission under § 38
//! Satz 2.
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

    /// A German name for display beside [`as_str`](Self::as_str): every
    /// device kind and flow bound the Anlage 7 row names, without its
    /// operating conditions (filter, battery, comparison schedule), which
    /// stay your fact.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Kaltwasserzaehler => "Kaltwasserzähler und ihre mechanischen Zusatzeinrichtungen",
            Self::Warmwasserzaehler => "Warmwasserzähler",
            Self::WasserZusatzeinrichtung => "Elektronische Zusatzeinrichtung für Wasserzähler",
            Self::Kondensatwasserzaehler => "Kondensatwasserzähler",
            Self::WasserMesswertuebertragung => {
                "Messwertübertragung mit Messwertgebern an Wasserzählern"
            }
            Self::Gaszaehler => "Gaszähler außer 5.6.2 bis 5.6.13, ausgenommen Wirkdruckgaszähler",
            Self::GaszaehlerKlein => {
                "Balgengaszähler bis 10 m³/h, dauergeschmierte Turbinenradgaszähler, \
                 Ultraschallgaszähler ab 1 600 m³/h"
            }
            Self::GaszaehlerMittel => {
                "Balgengaszähler über 10 bis unter 25 m³/h, Turbinenradgaszähler mit \
                 Schmierungseinrichtung bis 4 000 m³/h, Wirbelgaszähler"
            }
            Self::GaszaehlerGross => "Balgen- und Drehkolbengaszähler 25 bis 1 600 m³/h",
            Self::TurbinenradgaszaehlerGross => {
                "Turbinenradgaszähler mit Schmierungseinrichtung über 4 000 bis unter 16 000 m³/h"
            }
            Self::GaszaehlerSehrGross => {
                "Drehkolbengaszähler über 1 600 m³/h, Turbinenradgaszähler mit \
                 Schmierungseinrichtung ab 16 000 m³/h"
            }
            Self::GaszaehlerMitVergleichszaehler => {
                "Drehkolben-, Turbinenrad-, Wirbel- und Ultraschallgaszähler ab 1 600 m³/h \
                 mit Vergleichszähler"
            }
            Self::Wirkdruckgaszaehler => "Wirkdruckgaszähler",
            Self::Mengenumwerter => "Temperatur-, Zustands- und Dichte-Mengenumwerter für Gase",
            Self::GasZusatzeinrichtungMechanisch => {
                "Mechanische Zusatzeinrichtung für Gasmessgeräte"
            }
            Self::GasZusatzeinrichtungElektronisch => {
                "Elektronische Zusatzeinrichtung für Gasmessgeräte"
            }
            Self::GasGebergeraet => "Gebergerät für Gasmessgeräte",
            Self::GasUmschalteinrichtung => "Umschalt- und Zuschalteinrichtung für Gaszähler",
            Self::Induktionszaehler => {
                "Wechselstromzähler mit Induktionsmesswerk, einschließlich Doppeltarifzähler"
            }
            Self::InduktionszaehlerSonderbauart => {
                "Induktionszähler als Messwandler-, mechanischer Mehrtarif-, Maximum- oder \
                 Überverbrauchszähler; mechanische Zusatzeinrichtungen für Elektrizitätszähler"
            }
            Self::ElektronischerZaehler => {
                "Elektronischer Elektrizitätszähler und elektronische Zusatzeinrichtungen"
            }
            Self::Gleichstromzaehler => "Gleichstromzähler",
            Self::ElektronischerGleichstromzaehler => "Elektronischer Gleichstromzähler",
            Self::Messwandler => "Messwandler für Elektrizitätszähler",
            Self::Ladeeinrichtung => {
                "Messgeräte und Zusatzeinrichtungen an Ladepunkten und für Elektrofahrzeuge"
            }
            Self::SmartMeterGateway => "Smart-Meter-Gateway und Kommunikationsadapter",
            Self::Waermezaehler => "Wärme- und Kältezähler",
            Self::Heisswasserzaehler => {
                "Warm- und Heißwasserzähler für Wärmetauscher-Kreislaufsysteme"
            }
            Self::WaermeZusatzeinrichtung => {
                "Elektronische Zusatzeinrichtung für Wärme- und Kältezähler"
            }
            Self::Brennwertmessgeraet => "Brennwertmessgerät für Gase",
            Self::BrennwertMengenumwerter => "Brennwert-Mengenumwerter für Gase",
            Self::Gasdruckregelgeraet => "Gasdruckregelgerät zur thermischen Gasabrechnung",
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
    /// months (Abs. 3 Satz 2). Refused where the day decides the end
    /// ([`EichfristError::MarkingYearAmbiguous`]).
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

/// Where the period runs from — [`Gueltigkeit::start`].
///
/// [`event_day`](Self::event_day) is the day of the event itself: under
/// § 187 Abs. 1 BGB it is not counted, so the first day of the period is the
/// next one. Nothing shifts it before it is reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Beginn {
    /// The day of the Eichung, of the placing on the market, the presumed
    /// 31 December of the marking year, or the last day of the previous
    /// period.
    pub event_day: Date,
    /// The sentence that fixed it.
    pub rule: Beginnregel,
}

/// Which sentence fixed the start of the period — [`Beginn::rule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Beginnregel {
    /// The day of Eichung (MessEV § 34 Abs. 1 Satz 2), also for a
    /// re-verification before the previous end.
    Eichung,
    /// The placing on the market (MessEG § 37 Abs. 1 Satz 2).
    Inverkehrbringen,
    /// Placed on the market in the marking year (MessEV § 34 Abs. 2 Satz 2),
    /// for a period of a year or more. Every day of that year gives the same
    /// end; the event day is 31 December.
    Kennzeichnungsjahr,
    /// Placed on the market at the end of the marking year (MessEV § 34
    /// Abs. 3 Satz 2), for a period under twelve months.
    KennzeichnungsjahrEnde,
    /// A late re-verification: the end of the previous period (MessEV § 34
    /// Abs. 1 Satz 3).
    AblaufVorausgegangen,
    /// A re-verification after more than a year unused: the day of Eichung
    /// (MessEV § 34 Abs. 1 Satz 4).
    Nichtverwendung,
}

impl Beginnregel {
    /// A short German name, for display.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Eichung => "Tag der Eichung",
            Self::Inverkehrbringen => "Inverkehrbringen",
            Self::Kennzeichnungsjahr => "Jahr der Kennzeichnung",
            Self::KennzeichnungsjahrEnde => "Ende des Jahres der Kennzeichnung",
            Self::AblaufVorausgegangen => "Ablauf der vorausgegangenen Eichfrist",
            Self::Nichtverwendung => "Tag der Eichung nach Nichtverwendung",
        }
    }

    /// The sentence, as a citation.
    #[must_use]
    pub const fn citation(self) -> &'static str {
        match self {
            Self::Eichung => "MessEV § 34 Abs. 1 Satz 2",
            Self::Inverkehrbringen => "MessEG § 37 Abs. 1 Satz 2",
            Self::Kennzeichnungsjahr => "MessEV § 34 Abs. 2 Satz 2",
            Self::KennzeichnungsjahrEnde => "MessEV § 34 Abs. 3 Satz 2",
            Self::AblaufVorausgegangen => "MessEV § 34 Abs. 1 Satz 3",
            Self::Nichtverwendung => "MessEV § 34 Abs. 1 Satz 4",
        }
    }
}

/// Which sentence fixed the last day — [`Gueltigkeit::end_rule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Endregel {
    /// A period of at least a year ends with the year in which it
    /// arithmetically ends (MessEV § 34 Abs. 2 Satz 1).
    Jahresende,
    /// A period under twelve months ends with that calendar month (MessEV
    /// § 34 Abs. 3 Satz 1).
    Monatsende,
    /// The authority extended the period after sampling (MessEV § 35
    /// Satz 1): the day it decided — [`Gueltigkeit::with_extension`].
    Verlaengerung,
}

impl Endregel {
    /// A short German name, for display.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Jahresende => "Jahresende",
            Self::Monatsende => "Monatsende",
            Self::Verlaengerung => "Verlängerung nach Stichprobenverfahren",
        }
    }

    /// The sentence, as a citation.
    #[must_use]
    pub const fn citation(self) -> &'static str {
        match self {
            Self::Jahresende => "MessEV § 34 Abs. 2 Satz 1",
            Self::Monatsende => "MessEV § 34 Abs. 3 Satz 1",
            Self::Verlaengerung => "MessEV § 35 Satz 1",
        }
    }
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
    /// The marking year fixes only the year of placing on the market
    /// (MessEV § 34 Abs. 2 Satz 2); for a period of this many months, not a
    /// whole number of years, the day decides the end. Pass
    /// [`Fristbeginn::Inverkehrbringen`].
    #[error(
        "the marking year fixes no day; a period of {months} months needs the day of placing on the market"
    )]
    MarkingYearAmbiguous {
        /// The period in months.
        months: u8,
    },
    /// An extension (MessEV § 35) must end after the current last day.
    #[error("an extension must end after {last_day}")]
    ExtensionNotLater {
        /// The current last day.
        last_day: Date,
    },
    /// An extension recorded after an application for Eichung: it moves the
    /// § 38 deadline the application was judged against. Record the
    /// extension first.
    #[error("record the extension before the application for Eichung")]
    ExtensionAfterApplication,
}

/// The span in which a device's values may be used in commerce.
///
/// Built from the period and the start ([`new`](Self::new)), then extended by
/// the authority, narrowed by an early end or widened by a timely
/// application. It says why:
/// [`start`](Self::start), [`end_rule`](Self::end_rule) and
/// [`application_timely`](Self::application_timely).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gueltigkeit {
    /// The day the period is counted from (not itself counted), and why.
    start: Option<Beginn>,
    /// How the last day was fixed.
    end_rule: Option<Endregel>,
    /// The first instant this Eichung or placing on the market can cover.
    covered_from: Option<Timestamp>,
    /// The Eichfrist's last day; `None` when not limited.
    last_day: Option<Date>,
    /// The first instant after the Eichfrist (Berlin midnight after `last_day`).
    statutory_end: Option<Timestamp>,
    /// MessEG § 38: `Some(check)` after a timely application; `Some(None)`
    /// while no check is dated.
    until_check: Option<Option<Timestamp>>,
    /// Whether a recorded application was timely; `None` before one.
    timely: Option<bool>,
    /// MessEG § 37 Abs. 2.
    early_end: Option<Timestamp>,
}

impl Gueltigkeit {
    /// The Eichfrist of a device with this period or [`Messgeraet`] from this start.
    ///
    /// # Errors
    ///
    /// [`EichfristError::ZeroPeriod`], [`EichfristError::DisuseTooShort`],
    /// [`EichfristError::MarkingYearAmbiguous`], [`EichfristError::Calendar`].
    pub fn new(frist: impl Into<Eichfrist>, beginn: Fristbeginn) -> Result<Self, EichfristError> {
        let unlimited = Self {
            start: None,
            end_rule: None,
            covered_from: None,
            last_day: None,
            statutory_end: None,
            until_check: None,
            timely: None,
            early_end: None,
        };
        let frist = frist.into();
        let span: Span = match frist {
            Eichfrist::Unbefristet => return Ok(unlimited),
            Eichfrist::Jahre(0) | Eichfrist::Monate(0) => return Err(EichfristError::ZeroPeriod),
            Eichfrist::Jahre(n) => i64::from(n).years(),
            Eichfrist::Monate(n) => i64::from(n).months(),
        };
        // § 34 Abs. 2 for "Eichfristen, die mindestens ein Jahr betragen".
        let under_a_year = matches!(frist, Eichfrist::Monate(n) if n < 12);
        if let (Eichfrist::Monate(months), Fristbeginn::Kennzeichnungsjahr(_)) = (frist, beginn)
            && months >= 12
            && months % 12 != 0
        {
            return Err(EichfristError::MarkingYearAmbiguous { months });
        }

        let (event, start_rule) = event_day(beginn, under_a_year)?;
        // §§ 187 Abs. 1, 188 Abs. 2 and 3 BGB: the event day is not counted;
        // the period ends with the day of the same number, or the month's last.
        let arithmetic = event
            .checked_add(span)
            .map_err(|_| EichfristError::Calendar)?;
        let (end_rule, last_day) = if under_a_year {
            (Endregel::Monatsende, arithmetic.last_of_month())
        } else {
            (Endregel::Jahresende, date(arithmetic.year(), 12, 31))
        };
        let statutory_end = DayBoundary::Strom
            .day(last_day)
            .ok_or(EichfristError::Calendar)?
            .end();
        // A Nacheichung covers from its own day, wherever its period is counted
        // from; a marking year fixes no day, so its first day is the bound.
        let first_day = match beginn {
            Fristbeginn::Eichung(day)
            | Fristbeginn::Inverkehrbringen(day)
            | Fristbeginn::Nacheichung { eichung: day, .. } => day,
            Fristbeginn::Kennzeichnungsjahr(year) => {
                Date::new(year, 1, 1).map_err(|_| EichfristError::Calendar)?
            }
        };
        let covered_from = DayBoundary::Strom
            .day(first_day)
            .ok_or(EichfristError::Calendar)?
            .start();
        Ok(Self {
            covered_from: Some(covered_from),
            start: Some(Beginn {
                event_day: event,
                rule: start_rule,
            }),
            end_rule: Some(end_rule),
            last_day: Some(last_day),
            statutory_end: Some(statutory_end),
            ..unlimited
        })
    }

    /// The authority extended the Eichfrist to `last_day` after sampling —
    /// MessEV § 35 Satz 1. A follow-up extension is another call, counted
    /// from the extended end. [`end_rule`](Self::end_rule) becomes
    /// [`Endregel::Verlaengerung`]; the § 38 deadline moves with the end. No
    /// effect on a device without an Eichfrist.
    ///
    /// ```rust
    /// use metering::vee::eichfrist::{Endregel, Fristbeginn, Gueltigkeit, Messgeraet};
    /// use jiff::civil::date;
    ///
    /// let g = Gueltigkeit::new(Messgeraet::ElektronischerZaehler, Fristbeginn::Eichung(date(2026, 3, 15)))?
    ///     .with_extension(date(2039, 12, 31))?   // the lot's first extension
    ///     .with_extension(date(2044, 12, 31))?;  // a follow-up extension
    /// assert_eq!(g.last_day(), Some(date(2044, 12, 31)));
    /// assert_eq!(g.end_rule(), Some(Endregel::Verlaengerung));
    /// assert_eq!(g.latest_application_day(), Some(date(2044, 10, 22))); // § 38
    /// # Ok::<(), metering::vee::eichfrist::EichfristError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// [`EichfristError::ExtensionNotLater`] for a day on or before the
    /// current last day, [`EichfristError::ExtensionAfterApplication`] once an
    /// application is recorded, [`EichfristError::Calendar`].
    pub fn with_extension(mut self, last_day: Date) -> Result<Self, EichfristError> {
        let Some(current) = self.last_day else {
            return Ok(self);
        };
        if last_day <= current {
            return Err(EichfristError::ExtensionNotLater { last_day: current });
        }
        if self.timely.is_some() {
            return Err(EichfristError::ExtensionAfterApplication);
        }
        let statutory_end = DayBoundary::Strom
            .day(last_day)
            .ok_or(EichfristError::Calendar)?
            .end();
        self.last_day = Some(last_day);
        self.statutory_end = Some(statutory_end);
        self.end_rule = Some(Endregel::Verlaengerung);
        Ok(self)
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
    /// The caller records only an application whose user has also *"das zur
    /// Eichung seinerseits Erforderliche getan oder angeboten"*, the sentence's
    /// second condition. Of several checks the first counts.
    ///
    /// Applied for on [`latest_application_day`](Self::latest_application_day)
    /// or earlier, the device stays covered past its Eichfrist until the
    /// check (a check before the Eichfrist ends does not shorten it); applied for later, nothing changes but
    /// [`application_timely`](Self::application_timely). No effect on a
    /// device without an Eichfrist.
    #[must_use]
    pub fn with_application(mut self, applied: Date, checked: Option<Timestamp>) -> Self {
        let Some(latest) = self.latest_application_day() else {
            return self;
        };
        let timely = applied <= latest;
        if timely {
            // A recorded check stands; of two, the first ended the cover.
            let known = self.until_check.flatten();
            self.until_check = Some(match (known, checked) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            });
        }
        self.timely = Some(self.timely == Some(true) || timely);
        self
    }

    /// The event the period runs from and the sentence that fixed it;
    /// `None` when the device kind is not limited.
    #[must_use]
    pub const fn start(&self) -> Option<Beginn> {
        self.start
    }

    /// The sentence that fixed [`last_day`](Self::last_day); `None` when the
    /// device kind is not limited.
    #[must_use]
    pub const fn end_rule(&self) -> Option<Endregel> {
        self.end_rule
    }

    /// The Eichfrist's last day under MessEV § 34, or as extended under
    /// § 35; `None` when the device kind is not limited. Early ends and
    /// applications do not move it.
    #[must_use]
    pub const fn last_day(&self) -> Option<Date> {
        self.last_day
    }

    /// The last day on which an application for Eichung is timely under
    /// MessEG § 38 Satz 1 (*"mindestens zehn Wochen vor Ablauf der
    /// Eichfrist"*): 70 days before the last day. `None` when not limited.
    #[must_use]
    pub fn latest_application_day(&self) -> Option<Date> {
        // The expiry is the end of `last_day`; ten weeks before it is the end
        // of the day 70 days earlier.
        self.last_day
            .and_then(|last| last.checked_sub(70.days()).ok())
    }

    /// Whether an application recorded by
    /// [`with_application`](Self::with_application) was timely (any one of
    /// them); `None` before one, or when the device kind is not limited.
    #[must_use]
    pub const fn application_timely(&self) -> Option<bool> {
        self.timely
    }

    /// The first instant at which the device's values are no longer
    /// covered, early end and timely application applied; `None` when they
    /// stay covered.
    #[must_use]
    pub fn end(&self) -> Option<Timestamp> {
        let regular = match self.until_check {
            // § 38 lengthens the cover: a check before the Eichfrist ends does
            // not cut it short.
            Some(Some(check)) => self.statutory_end.map(|end| end.max(check)),
            Some(None) => None,
            None => self.statutory_end,
        };
        match (regular, self.early_end) {
            (Some(r), Some(e)) => Some(r.min(e)),
            (r, e) => r.or(e),
        }
    }

    /// The first instant covered: the start of the day of the Eichung, the
    /// Nacheichung or the placing on the market, or of the marking year.
    /// Values before it need the [`Gueltigkeit`] of the previous Eichung.
    /// `None` when the device kind is not limited.
    #[must_use]
    pub const fn covered_from(&self) -> Option<Timestamp> {
        self.covered_from
    }

    /// A value measured at `instant` is covered: not before
    /// [`covered_from`](Self::covered_from), and before [`end`](Self::end).
    #[must_use]
    pub fn covers(&self, instant: Timestamp) -> bool {
        self.covered_from.is_none_or(|from| from <= instant)
            && self.end().is_none_or(|end| instant < end)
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
    /// a quarter-hour straddling either edge is not covered. `false` for an
    /// empty or reversed interval.
    #[must_use]
    pub fn covers_interval(&self, start: Timestamp, end: Timestamp) -> bool {
        start < end
            && self.covered_from.is_none_or(|from| from <= start)
            && self.end().is_none_or(|limit| end <= limit)
    }
}

/// The day from which the period is counted (the day itself not counted),
/// and the sentence that fixed it.
fn event_day(
    beginn: Fristbeginn,
    under_a_year: bool,
) -> Result<(Date, Beginnregel), EichfristError> {
    let (day, rule) = match beginn {
        Fristbeginn::Eichung(day) => (day, Beginnregel::Eichung),
        Fristbeginn::Inverkehrbringen(day) => (day, Beginnregel::Inverkehrbringen),
        Fristbeginn::Kennzeichnungsjahr(year) => {
            let rule = if under_a_year {
                Beginnregel::KennzeichnungsjahrEnde
            } else {
                Beginnregel::Kennzeichnungsjahr
            };
            (
                Date::new(year, 12, 31).map_err(|_| EichfristError::Calendar)?,
                rule,
            )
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
                (eichung, Beginnregel::Nichtverwendung)
            } else if eichung > bisheriges_ende {
                (bisheriges_ende, Beginnregel::AblaufVorausgegangen)
            } else {
                (eichung, Beginnregel::Eichung)
            }
        }
    };
    if DayBoundary::Strom.day(day).is_none() {
        return Err(EichfristError::Calendar);
    }
    Ok((day, rule))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::ts;
    use Eichfrist::{Jahre, Monate, Unbefristet};
    use jiff::SignedDuration;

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

    /// A recorded check ends the cover whatever is recorded after it.
    #[test]
    fn a_second_application_does_not_erase_a_check() {
        let g = Gueltigkeit::new(
            Messgeraet::ElektronischerZaehler,
            Fristbeginn::Kennzeichnungsjahr(2026),
        )
        .unwrap();
        let (a, b) = (date(2034, 6, 1), date(2034, 7, 1));
        let (first, second) = (ts("2035-02-15T09:00:00Z"), ts("2035-03-15T09:00:00Z"));
        for g in [
            g.with_application(a, Some(first)).with_application(b, None),
            g.with_application(b, None).with_application(a, Some(first)),
            g.with_application(a, Some(first))
                .with_application(b, Some(second)),
            g.with_application(b, Some(second))
                .with_application(a, Some(first)),
        ] {
            assert_eq!(g.end(), Some(first));
        }
    }

    #[test]
    fn the_application_outcome_is_reported() {
        let g = Gueltigkeit::new(
            Messgeraet::ElektronischerZaehler,
            Fristbeginn::Kennzeichnungsjahr(2026),
        )
        .unwrap();
        assert_eq!(g.latest_application_day(), Some(date(2034, 10, 22)));
        assert_eq!(g.application_timely(), None);
        assert_eq!(
            g.with_application(date(2034, 10, 22), None)
                .application_timely(),
            Some(true)
        );
        let late = g.with_application(date(2034, 10, 23), None);
        assert_eq!(late.application_timely(), Some(false));
        // Either of two applications in time is enough.
        let twice = late.with_application(date(2034, 3, 1), None);
        assert_eq!(twice.application_timely(), Some(true));
        assert!(twice.covers_day(date(2035, 1, 10)));
        assert_eq!(
            g.with_application(date(2034, 3, 1), None)
                .with_application(date(2034, 12, 1), None)
                .application_timely(),
            Some(true)
        );
        // Judged on the § 34 last day, which an early end does not move.
        let early = g.ended_early(ts("2030-05-10T12:00:00Z"));
        assert_eq!(early.latest_application_day(), Some(date(2034, 10, 22)));
        assert_eq!(
            early
                .with_application(date(2034, 10, 22), None)
                .application_timely(),
            Some(true)
        );
        // Nothing to apply for without an Eichfrist.
        let gateway = Gueltigkeit::new(
            Messgeraet::SmartMeterGateway,
            Fristbeginn::Eichung(date(2026, 1, 1)),
        )
        .unwrap();
        assert_eq!(gateway.latest_application_day(), None);
        assert_eq!(
            gateway
                .with_application(date(2026, 2, 1), None)
                .application_timely(),
            None
        );
    }

    fn start(frist: impl Into<Eichfrist>, beginn: Fristbeginn) -> (Date, Beginnregel) {
        let b = Gueltigkeit::new(frist, beginn).unwrap().start().unwrap();
        (b.event_day, b.rule)
    }

    #[test]
    fn start_rules() {
        let kind = Messgeraet::ElektronischerZaehler;
        assert_eq!(
            start(kind, Fristbeginn::Eichung(date(2026, 3, 15))),
            (date(2026, 3, 15), Beginnregel::Eichung)
        );
        assert_eq!(
            start(kind, Fristbeginn::Inverkehrbringen(date(2026, 3, 15))),
            (date(2026, 3, 15), Beginnregel::Inverkehrbringen)
        );
        assert_eq!(
            start(kind, Fristbeginn::Kennzeichnungsjahr(2026)),
            (date(2026, 12, 31), Beginnregel::Kennzeichnungsjahr)
        );
        assert_eq!(
            start(Monate(6), Fristbeginn::Kennzeichnungsjahr(2026)),
            (date(2026, 12, 31), Beginnregel::KennzeichnungsjahrEnde)
        );
        let nacheichung = |eichung, ungenutzt| Fristbeginn::Nacheichung {
            eichung,
            bisheriges_ende: date(2026, 12, 31),
            ungenutzt,
        };
        assert_eq!(
            start(kind, nacheichung(date(2027, 3, 15), false)),
            (date(2026, 12, 31), Beginnregel::AblaufVorausgegangen)
        );
        assert_eq!(
            start(kind, nacheichung(date(2026, 3, 15), false)),
            (date(2026, 3, 15), Beginnregel::Eichung)
        );
        // On the old end's own day the Eichung is not late.
        assert_eq!(
            start(kind, nacheichung(date(2026, 12, 31), false)),
            (date(2026, 12, 31), Beginnregel::Eichung)
        );
        assert_eq!(
            start(kind, nacheichung(date(2028, 3, 15), true)),
            (date(2028, 3, 15), Beginnregel::Nichtverwendung)
        );
        let unlimited = Gueltigkeit::new(
            Messgeraet::Messwandler,
            Fristbeginn::Eichung(date(2026, 1, 1)),
        )
        .unwrap();
        assert_eq!((unlimited.start(), unlimited.end_rule()), (None, None));
    }

    #[test]
    fn end_rules() {
        let rule = |frist: Eichfrist| {
            Gueltigkeit::new(frist, Fristbeginn::Eichung(date(2026, 3, 1)))
                .unwrap()
                .end_rule()
        };
        assert_eq!(rule(Jahre(8)), Some(Endregel::Jahresende));
        assert_eq!(rule(Monate(12)), Some(Endregel::Jahresende));
        assert_eq!(rule(Monate(11)), Some(Endregel::Monatsende));
        assert_eq!(rule(Unbefristet), None);
    }

    #[test]
    fn rules_cite_their_sentence() {
        let starts = [
            Beginnregel::Eichung,
            Beginnregel::Inverkehrbringen,
            Beginnregel::Kennzeichnungsjahr,
            Beginnregel::KennzeichnungsjahrEnde,
            Beginnregel::AblaufVorausgegangen,
            Beginnregel::Nichtverwendung,
        ];
        let mut cited: Vec<_> = starts.iter().map(|r| r.citation()).collect();
        cited.extend([
            Endregel::Jahresende.citation(),
            Endregel::Monatsende.citation(),
            Endregel::Verlaengerung.citation(),
        ]);
        // One spelling, so callers compare citations without normalising:
        // "<MessEV|MessEG> § n [Abs. n] Satz n", as the statutes write it.
        for c in &cited {
            let words: Vec<_> = c.split(' ').collect();
            let numeric = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
            let ok = match words.as_slice() {
                [law, "§", p, "Satz", n] => {
                    matches!(*law, "MessEV" | "MessEG") && numeric(p) && numeric(n)
                }
                [law, "§", p, "Abs.", a, "Satz", n] => {
                    matches!(*law, "MessEV" | "MessEG") && numeric(p) && numeric(a) && numeric(n)
                }
                _ => false,
            };
            assert!(ok, "{c}");
        }
        let mut unique = cited.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), cited.len());
        let mut names: Vec<_> = starts.iter().map(|r| r.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), starts.len());
        assert_eq!(Beginnregel::Eichung.name(), "Tag der Eichung");
        assert_eq!(Endregel::Monatsende.name(), "Monatsende");
        assert_eq!(Endregel::Verlaengerung.citation(), "MessEV § 35 Satz 1");
    }

    fn electronic(eichung: Date) -> Gueltigkeit {
        Gueltigkeit::new(
            Messgeraet::ElektronischerZaehler,
            Fristbeginn::Eichung(eichung),
        )
        .unwrap()
    }

    #[test]
    fn an_extension_moves_the_end_and_its_deadlines() {
        let g = electronic(date(2026, 3, 15));
        assert_eq!(g.last_day(), Some(date(2034, 12, 31)));
        let start = g.start();
        let g = g.with_extension(date(2039, 12, 31)).unwrap();
        assert_eq!(g.last_day(), Some(date(2039, 12, 31)));
        assert_eq!(g.end_rule(), Some(Endregel::Verlaengerung));
        assert_eq!(g.start(), start);
        assert!(g.covers_day(date(2039, 12, 31)));
        assert!(!g.covers_day(date(2040, 1, 1)));
        assert_eq!(g.end(), Some(ts("2039-12-31T23:00:00Z")));
        // § 38: ten weeks before the extended end.
        assert_eq!(g.latest_application_day(), Some(date(2039, 10, 22)));
        assert_eq!(
            g.with_extension(date(9999, 12, 31)),
            Err(EichfristError::Calendar)
        );
    }

    #[test]
    fn a_follow_up_extension_counts_from_the_extended_end() {
        let g = electronic(date(2026, 3, 15))
            .with_extension(date(2039, 12, 31))
            .unwrap();
        assert_eq!(
            g.with_extension(date(2037, 12, 31)),
            Err(EichfristError::ExtensionNotLater {
                last_day: date(2039, 12, 31)
            })
        );
        assert_eq!(
            g.with_extension(date(2039, 12, 31)),
            Err(EichfristError::ExtensionNotLater {
                last_day: date(2039, 12, 31)
            })
        );
        let g = g.with_extension(date(2044, 12, 31)).unwrap();
        assert_eq!(g.last_day(), Some(date(2044, 12, 31)));
        assert_eq!(g.end_rule(), Some(Endregel::Verlaengerung));
    }

    #[test]
    fn an_extension_after_an_application_is_refused() {
        let g = electronic(date(2026, 3, 15)).with_application(date(2034, 6, 1), None);
        assert_eq!(
            g.with_extension(date(2039, 12, 31)),
            Err(EichfristError::ExtensionAfterApplication)
        );
        // An early end stays, in either order.
        let early = ts("2030-05-01T10:00:00Z");
        let g = electronic(date(2026, 3, 15)).ended_early(early);
        assert_eq!(
            g.with_extension(date(2039, 12, 31)).unwrap().end(),
            Some(early)
        );
    }

    #[test]
    fn an_unlimited_device_is_not_extended() {
        let g = Gueltigkeit::new(Unbefristet, Fristbeginn::Eichung(date(2026, 3, 15))).unwrap();
        assert_eq!(g.with_extension(date(2039, 12, 31)), Ok(g));
    }

    #[test]
    fn an_ambiguous_marking_year_is_refused() {
        // § 34 Abs. 2 Satz 2 fixes the year: 1 January + 18 months ends in
        // 2027, 31 December + 18 months in 2028.
        assert_eq!(
            Gueltigkeit::new(Monate(18), Fristbeginn::Kennzeichnungsjahr(2026)),
            Err(EichfristError::MarkingYearAmbiguous { months: 18 })
        );
        assert_eq!(
            last(Monate(24), Fristbeginn::Kennzeichnungsjahr(2026)),
            Some(date(2028, 12, 31))
        );
        assert_eq!(
            last(Monate(11), Fristbeginn::Kennzeichnungsjahr(2026)),
            Some(date(2027, 11, 30))
        );
        assert_eq!(
            last(Monate(18), Fristbeginn::Inverkehrbringen(date(2026, 1, 1))),
            Some(date(2027, 12, 31))
        );
    }

    #[test]
    fn device_names_are_distinct() {
        let mut names: Vec<_> = Messgeraet::ALL.iter().map(|k| k.name()).collect();
        assert!(names.iter().all(|n| !n.is_empty()));
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Messgeraet::ALL.len());
    }

    /// Every device kind and flow bound its MessEV Anlage 7 row names, in
    /// the row's terms: a name that drops one files a device under the
    /// wrong period.
    #[test]
    fn device_names_carry_their_row() {
        use Messgeraet as M;
        let row = |kind: Messgeraet| -> &[&str] {
            match kind {
                M::Kaltwasserzaehler => &["Kaltwasser", "mechanischen Zusatzeinrichtungen"],
                M::Warmwasserzaehler => &["Warmwasser"],
                M::WasserZusatzeinrichtung => &["lektronische", "Wasserzähler"],
                M::Kondensatwasserzaehler => &["Kondensatwasserzähler"],
                M::WasserMesswertuebertragung => &["Messwertübertragung", "Messwertgeber"],
                M::Gaszaehler => &["Gaszähler", "5.6.2 bis 5.6.13", "Wirkdruckgaszähler"],
                M::GaszaehlerKlein => &[
                    "Balgengaszähler",
                    "10 m³/h",
                    "Turbinenradgaszähler",
                    "dauergeschmiert",
                    "Ultraschallgaszähler",
                    "1 600 m³/h",
                ],
                M::GaszaehlerMittel => &[
                    "Balgengaszähler",
                    "über 10",
                    "unter 25",
                    "Turbinenradgaszähler",
                    "Schmierungseinrichtung",
                    "4 000 m³/h",
                    "Wirbelgaszähler",
                ],
                M::GaszaehlerGross => &["Balgen-", "Drehkolbengaszähler", "25", "1 600 m³/h"],
                M::TurbinenradgaszaehlerGross => &[
                    "Turbinenradgaszähler",
                    "Schmierungseinrichtung",
                    "über 4 000",
                    "unter 16 000",
                ],
                M::GaszaehlerSehrGross => &[
                    "Drehkolbengaszähler",
                    "über 1 600",
                    "Turbinenradgaszähler",
                    "Schmierungseinrichtung",
                    "16 000",
                ],
                M::GaszaehlerMitVergleichszaehler => &[
                    "Drehkolben",
                    "Turbinenrad",
                    "Wirbel",
                    "Ultraschall",
                    "1 600",
                    "Vergleichszähler",
                ],
                M::Wirkdruckgaszaehler => &["Wirkdruckgaszähler"],
                M::Mengenumwerter => &["Temperatur-", "Zustands-", "Dichte-Mengenumwerter", "Gase"],
                M::GasZusatzeinrichtungMechanisch => &["echanische", "Gasmessgeräte"],
                M::GasZusatzeinrichtungElektronisch => &["lektronische", "Gasmessgeräte"],
                M::GasGebergeraet => &["Gebergerät", "Gasmessgeräte"],
                M::GasUmschalteinrichtung => &["Umschalt-", "Zuschalteinrichtung", "Gaszähler"],
                M::Induktionszaehler => &["Induktionsmesswerk", "Doppeltarifzähler"],
                M::InduktionszaehlerSonderbauart => &[
                    "Messwandler",
                    "Mehrtarif",
                    "Maximum",
                    "Überverbrauchszähler",
                    "mechanische Zusatzeinrichtungen",
                ],
                M::ElektronischerZaehler => {
                    &["lektronische", "Elektrizitätszähler", "Zusatzeinrichtungen"]
                }
                M::Gleichstromzaehler => &["Gleichstrom"],
                M::ElektronischerGleichstromzaehler => &["lektronische", "Gleichstrom"],
                M::Messwandler => &["Messwandler", "Elektrizitätszähler"],
                M::Ladeeinrichtung => &[
                    "Messgeräte",
                    "Zusatzeinrichtungen",
                    "Ladepunkten",
                    "Elektrofahrzeuge",
                ],
                M::SmartMeterGateway => &["Smart-Meter-Gateway", "Kommunikationsadapter"],
                M::Waermezaehler => &["Wärme", "Kältezähler"],
                M::Heisswasserzaehler => &[
                    "Warm-",
                    "Heißwasserzähler",
                    "Wärmetauscher-Kreislaufsysteme",
                ],
                M::WaermeZusatzeinrichtung => &["lektronische", "Wärme-", "Kältezähler"],
                M::Brennwertmessgeraet => &["Brennwertmessgerät", "Gase"],
                M::BrennwertMengenumwerter => &["Brennwert-Mengenumwerter", "Gase"],
                M::Gasdruckregelgeraet => &["Gasdruckregelgerät", "thermischen Gasabrechnung"],
            }
        };
        for kind in Messgeraet::ALL {
            for term in row(kind) {
                assert!(
                    kind.name().contains(term),
                    "{} lacks {term:?}",
                    kind.as_str()
                );
            }
        }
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

    /// § 38 lengthens the cover; a check inside the Eichfrist cannot shorten it.
    #[test]
    fn a_check_before_the_end_does_not_shorten_the_eichfrist() {
        let g = Gueltigkeit::new(Jahre(8), Fristbeginn::Eichung(date(2026, 3, 15))).unwrap();
        let at = |d: Date| DayBoundary::Strom.day(d).unwrap().start();
        let early = g.with_application(date(2034, 3, 1), Some(at(date(2034, 6, 1))));
        assert_eq!(early.end(), g.end());
        let late = g.with_application(date(2034, 3, 1), Some(at(date(2035, 2, 1))));
        assert_eq!(late.end(), Some(at(date(2035, 2, 1))));
        assert_eq!(
            g.with_application(date(2034, 3, 1), None).end(),
            None,
            "covered until checked"
        );
    }

    /// Nothing is covered before the Eichung, nor in the lapse before a Nacheichung.
    #[test]
    fn cover_starts_with_the_eichung() {
        let first = |b: Fristbeginn| {
            let g = Gueltigkeit::new(Jahre(8), b).unwrap();
            let from = g.covered_from().unwrap();
            assert!(g.covers(from));
            assert!(!g.covers(from - SignedDuration::from_nanos(1)));
            let quarter = SignedDuration::from_mins(15);
            assert!(g.covers_interval(from, from + quarter));
            assert!(!g.covers_interval(from - quarter, from));
            assert!(!g.covers_interval(from - SignedDuration::from_mins(5), from + quarter));
            DayBoundary::Strom.day_of(from).unwrap()
        };
        assert_eq!(
            first(Fristbeginn::Eichung(date(2026, 3, 15))),
            date(2026, 3, 15)
        );
        assert_eq!(
            first(Fristbeginn::Inverkehrbringen(date(2026, 3, 15))),
            date(2026, 3, 15)
        );
        assert_eq!(
            first(Fristbeginn::Kennzeichnungsjahr(2026)),
            date(2026, 1, 1)
        );
        for ungenutzt in [false, true] {
            assert_eq!(
                first(Fristbeginn::Nacheichung {
                    eichung: date(2037, 5, 1),
                    bisheriges_ende: date(2034, 12, 31),
                    ungenutzt,
                }),
                date(2037, 5, 1)
            );
        }
        let unlimited = Gueltigkeit::new(
            Eichfrist::Unbefristet,
            Fristbeginn::Eichung(date(2026, 1, 1)),
        )
        .unwrap();
        assert_eq!(unlimited.covered_from(), None);
        assert!(unlimited.covers_day(date(2020, 1, 1)));
    }
}
