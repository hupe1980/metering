//! Ersatzwertbildung — substitute values for missing and rejected slots.
//!
//! [`substitute`] replaces every slot an **error** finding of the [`Report`]
//! covers (gaps; values rejected as non-billable, negative or above capacity)
//! and nothing else, by one of two chains:
//!
//! - [`Policy::strom`] — the Lastgang chain of the VDE FNN Hinweis for the
//!   Messwertverarbeiter (V1.0, December 2026): stated device states, register
//!   readings, interpolation of at most 7 values, the whole-day copy, the
//!   scaled daily average, the annual forecast, zero. Each substitute carries
//!   its [`Procedure`] (`MVE…`); the chain and its readings are documented
//!   there.
//! - [`Policy::gas`] and [`Policy::metering_code`] — VDN MeteringCode 2006:
//!
//! | Situation | Method | Strom | Gas |
//! |---|---|---|---|
//! | gap ≤ 2 h, validated measured values on both sides | [`Method::Interpolation`] | `Z92` | `Z92` |
//! | longer gap, or a gap at the edge of the data | [`Method::Vergleichswert`] — mean of the same slot on the previous same-day-type days | `ZJ2` | `Z95` |
//! | gas only, chosen explicitly | [`Method::Hold`] — the last measured value | — | `Z93` |
//! | a confirmed supply interruption, stated by the caller | [`Method::Zero`] | — | — |
//!
//! Basis: VDN MeteringCode 2006 A8.2.2.1 — gaps up to two hours *"sind mit
//! Hilfe der vorangegangenen und folgenden Werte über lineare Interpolation zu
//! füllen"*, from *"geprüfte und plausible Werte ohne Fehlerstatus"* — and
//! A8.2.2.2: *"Bei größeren Lücken (>2 Stunden) ist das
//! Vergleichswertverfahren anzuwenden."* § 55 Abs. 2 ElWG (AT) draws the same
//! 2-hour line. Zeros only where *"eine Versorgungsunterbrechung eindeutig
//! festgestellt wurde"* (A7.1.2.2). The
//! codes are `STS+Z32` of the MSCONS MIG. References are only validated
//! measured values — never a substitute, a rejected slot or an outage — taken
//! before the gap start. Where no method applies the slot is
//! [refused](Refusal), never invented.
//!
//! [`backtest`] hides measured values, fills them with a policy and reports
//! the error per hidden span, so a policy can be measured on the caller's data.
//!
//! With two register readings ([`Policy::anchor`]) the substitutes between
//! them are scaled so the series sums to the register advance exactly
//! (MeteringCode A8.2.2.2: *"In der Regel muss das ausgewählte Ersatzprofil
//! mittels mathematischer Methoden mit den Parametern AE und PE auf den
//! Ersatzzeitraum skaliert werden."*; FNN Prio 3), rounded to
//! [`SUBSTITUTE_DP`] by the largest remainder, so each stays within one unit
//! of its exact share and none turns negative.
//!
//! ```rust
//! use metering::prelude::*;
//! use metering::vee::substitute::{Method, Procedure, SubstitutionReason};
//!
//! let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
//! let slots = day
//!     .intervals(Resolution::QUARTER_HOUR)
//!     .enumerate()
//!     .filter(|(i, _)| !(40..44).contains(i)) // one hour missing
//!     .map(|(_, slot)| MeterInterval::quarter_hour(slot.start(), dec!(1), QualityFlag::Measured))
//!     .collect::<Result<Vec<_>, _>>()?;
//! let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
//! let report = validate(&series, &Rules::strom(day, "2026-07-01T00:00Z".parse()?, None));
//!
//! let policy = Policy::strom(Fristenkalender::default(), SubstitutionReason::CommunicationFailure);
//! let filled = substitute(&series, &report, &policy)?;
//! assert_eq!(filled.substitutes.len(), 4);
//! assert_eq!(filled.substitutes[0].procedure, Some(Procedure::Interpolation)); // MVE008
//! assert_eq!(filled.substitutes[0].method, Method::Interpolation);
//! assert_eq!(filled.substitutes[0].code, Some("Z92"));
//! assert_eq!(filled.series.len(), 96);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod backtest;
mod fnn;
mod readings;
pub use backtest::{BacktestError, Masked, backtest};
pub use fnn::{DeviceState, Fristenkalender, Procedure};
pub use readings::{
    FilledReadings, ReadingPolicy, ReadingSubstitute, ReadingsError, substitute_readings,
};

use std::collections::BTreeMap;

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

use crate::ids::obis::ObisCode;
use crate::precision::{SUBSTITUTE_DP, SUBSTITUTE_STRATEGY};
use crate::series::interval::{MeterInterval, QualityFlag, Sparte};
use crate::series::reading::MeterReading;
use crate::series::{Series, SeriesError};
use crate::time::calendar::Period;
use crate::time::holiday::Bundesland;
use crate::time::resolution::Resolution;
use crate::vee::validation::{Report, Rule, Severity};
use crate::vee::{Data, continues, is_actual, on_register, references, slots};

/// How a substitute value was produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Method {
    /// Linear interpolation between the measured values either side.
    Interpolation,
    /// Mean of the same slot on the previous days of the same day class.
    Vergleichswert,
    /// A value held: the last measured value of a gas series (`Z93`), or the
    /// removal or Sperrzählerstand of a register.
    Hold,
    /// Zero — a confirmed supply interruption, a stated device state, or no
    /// other procedure.
    Zero,
    /// Computed from other registers, the Lastgang or a formula; no `STS+Z32`
    /// code names it.
    Calculated,
}

impl Method {
    /// Every method, in declaration order.
    pub const ALL: [Self; 5] = [
        Self::Interpolation,
        Self::Vergleichswert,
        Self::Hold,
        Self::Zero,
        Self::Calculated,
    ];

    /// Stable code; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Interpolation => "INTERPOLATION",
            Self::Vergleichswert => "VERGLEICHSWERT",
            Self::Hold => "HOLD",
            Self::Zero => "ZERO",
            Self::Calculated => "CALCULATED",
        }
    }

    /// The `STS+Z32` code of this method in `sparte` (see the [module table](self));
    /// `None` for [`Method::Zero`], [`Method::Calculated`], a Strom
    /// [`Method::Hold`], and for Wärme or Wasser, which the MIG does not code.
    #[must_use]
    pub const fn market_code(self, sparte: Sparte) -> Option<&'static str> {
        match (self, sparte) {
            (Self::Interpolation, Sparte::Strom | Sparte::Gas) => Some("Z92"),
            (Self::Vergleichswert, Sparte::Strom) => Some("ZJ2"),
            (Self::Vergleichswert, Sparte::Gas) => Some("Z95"),
            (Self::Hold, Sparte::Gas) => Some("Z93"),
            _ => None,
        }
    }
}

/// Why a substitute value was needed: the *Statusanlässe* of `STS+Z40 Grund
/// der Ersatzwertbildung`, EDI@Energy MSCONS MIG 2.5, and nothing else.
///
/// [`code`](Self::code) is the market code, [`description`](Self::description)
/// the German title, [`as_str`](Self::as_str) a readable database label. The
/// reason is a caller input; [`Method`] (*how*) is this module's output.
///
/// ```rust
/// use metering::vee::substitute::SubstitutionReason;
///
/// let reason = SubstitutionReason::CommunicationFailure;
/// assert_eq!(reason.code(), "Z75");
/// assert_eq!(reason.as_str(), "COMMUNICATION_FAILURE");
/// assert_eq!(reason.description(), "Kommunikationsstörung");
/// assert_eq!(SubstitutionReason::from_code("Z75"), Some(reason));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SubstitutionReason {
    /// `Z74` — the meter could not be reached for an on-site reading.
    NoAccess,
    /// `Z75` — remote read-out did not complete in time.
    CommunicationFailure,
    /// `Z76` — loss of a whole network area / missing primary voltage.
    GridOutage,
    /// `Z77` — loss of the measuring or auxiliary voltage (Strom).
    VoltageFailure,
    /// `Z78` — values incomplete because the device was exchanged.
    DeviceExchange,
    /// `Z79` — maintenance or repair on a calibrated device (Strom).
    Calibration,
    /// `Z80` — the device is running outside its permitted operating conditions.
    OutsideOperatingConditions,
    /// `Z81` — a defect was established at the metering equipment.
    MeteringEquipmentFault,
    /// `Z82` — possible defect; the equipment is under examination.
    MeasurementUncertain,
    /// `Z98` — Normvolumen taken from the Störmengenzählwerk (Gas).
    FaultRegisterUsed,
    /// `Z99` — factors needed for the Mengenumwertung are unavailable (Gas).
    ConversionIncomplete,
    /// `ZA0` — the device clock was outside its permitted bounds and was set.
    ClockAdjusted,
    /// `ZA1` — the delivered value is implausible.
    ImplausibleValue,
    /// `ZA3` — wrong transformer ratio.
    WrongTransformerRatio,
    /// `ZA4` — misread, transposed digits, wrong metering point.
    FaultyReading,
    /// `ZA5` — the calculation rule changed, or a sub-meter was taken into account.
    CalculationChanged,
    /// `ZA6` — the Messlokation was rebuilt.
    MeteringPointRebuilt,
    /// `ZA7` — an error in data processing.
    DataProcessingError,
    /// `ZB0` — a technical fault in the metering equipment.
    MeteringEquipmentDefect,
    /// `ZB9` — the tariff switching times changed.
    TariffTimesChanged,
    /// `ZC2` — the Tarifschaltgerät is defective (Strom).
    TariffSwitchDeviceDefect,
    /// `ZC4` — too few pulses under the Eichordnung to carry a value.
    InsufficientPulseWeight,
    /// `ZR1` — maintenance or repair on a calibrated device (Gas).
    MaintenanceCalibratedDevice,
    /// `ZR2` — the device marks its own results as disturbed (Gas).
    DeviceReportsDisturbedValues,
    /// `ZR3` — maintenance on eichrechtskonforme devices (Gas).
    MaintenanceConformantDevice,
    /// `ZR4` — G 685 Kap. 2.4/2.5 consistency and synchronicity check failed (Gas).
    ConsistencyCheckFailed,
    /// `ZS9` — the reasons are stated per Messlokation, for a 1:N relationship.
    StatedPerMeteringPoint,
    /// `ZT8` — a value was requested for a past instant the MSB holds none for.
    RetrospectiveRequest,
}

impl SubstitutionReason {
    /// Every reason, in the order the MIG lists them.
    pub const ALL: [Self; 28] = [
        Self::NoAccess,
        Self::CommunicationFailure,
        Self::GridOutage,
        Self::VoltageFailure,
        Self::DeviceExchange,
        Self::Calibration,
        Self::OutsideOperatingConditions,
        Self::MeteringEquipmentFault,
        Self::MeasurementUncertain,
        Self::FaultRegisterUsed,
        Self::ConversionIncomplete,
        Self::ClockAdjusted,
        Self::ImplausibleValue,
        Self::WrongTransformerRatio,
        Self::FaultyReading,
        Self::CalculationChanged,
        Self::MeteringPointRebuilt,
        Self::DataProcessingError,
        Self::MeteringEquipmentDefect,
        Self::TariffTimesChanged,
        Self::TariffSwitchDeviceDefect,
        Self::InsufficientPulseWeight,
        Self::MaintenanceCalibratedDevice,
        Self::DeviceReportsDisturbedValues,
        Self::MaintenanceConformantDevice,
        Self::ConsistencyCheckFailed,
        Self::StatedPerMeteringPoint,
        Self::RetrospectiveRequest,
    ];

    /// Stable DB/wire label; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoAccess => "NO_ACCESS",
            Self::CommunicationFailure => "COMMUNICATION_FAILURE",
            Self::GridOutage => "GRID_OUTAGE",
            Self::VoltageFailure => "VOLTAGE_FAILURE",
            Self::DeviceExchange => "DEVICE_EXCHANGE",
            Self::Calibration => "CALIBRATION",
            Self::OutsideOperatingConditions => "OUTSIDE_OPERATING_CONDITIONS",
            Self::MeteringEquipmentFault => "METERING_EQUIPMENT_FAULT",
            Self::MeasurementUncertain => "MEASUREMENT_UNCERTAIN",
            Self::FaultRegisterUsed => "FAULT_REGISTER_USED",
            Self::ConversionIncomplete => "CONVERSION_INCOMPLETE",
            Self::ClockAdjusted => "CLOCK_ADJUSTED",
            Self::ImplausibleValue => "IMPLAUSIBLE_VALUE",
            Self::WrongTransformerRatio => "WRONG_TRANSFORMER_RATIO",
            Self::FaultyReading => "FAULTY_READING",
            Self::CalculationChanged => "CALCULATION_CHANGED",
            Self::MeteringPointRebuilt => "METERING_POINT_REBUILT",
            Self::DataProcessingError => "DATA_PROCESSING_ERROR",
            Self::MeteringEquipmentDefect => "METERING_EQUIPMENT_DEFECT",
            Self::TariffTimesChanged => "TARIFF_TIMES_CHANGED",
            Self::TariffSwitchDeviceDefect => "TARIFF_SWITCH_DEVICE_DEFECT",
            Self::InsufficientPulseWeight => "INSUFFICIENT_PULSE_WEIGHT",
            Self::MaintenanceCalibratedDevice => "MAINTENANCE_CALIBRATED_DEVICE",
            Self::DeviceReportsDisturbedValues => "DEVICE_REPORTS_DISTURBED_VALUES",
            Self::MaintenanceConformantDevice => "MAINTENANCE_CONFORMANT_DEVICE",
            Self::ConsistencyCheckFailed => "CONSISTENCY_CHECK_FAILED",
            Self::StatedPerMeteringPoint => "STATED_PER_METERING_POINT",
            Self::RetrospectiveRequest => "RETROSPECTIVE_REQUEST",
        }
    }

    /// The `STS+Z40` market code; [`from_code`](Self::from_code) inverts it.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoAccess => "Z74",
            Self::CommunicationFailure => "Z75",
            Self::GridOutage => "Z76",
            Self::VoltageFailure => "Z77",
            Self::DeviceExchange => "Z78",
            Self::Calibration => "Z79",
            Self::OutsideOperatingConditions => "Z80",
            Self::MeteringEquipmentFault => "Z81",
            Self::MeasurementUncertain => "Z82",
            Self::FaultRegisterUsed => "Z98",
            Self::ConversionIncomplete => "Z99",
            Self::ClockAdjusted => "ZA0",
            Self::ImplausibleValue => "ZA1",
            Self::WrongTransformerRatio => "ZA3",
            Self::FaultyReading => "ZA4",
            Self::CalculationChanged => "ZA5",
            Self::MeteringPointRebuilt => "ZA6",
            Self::DataProcessingError => "ZA7",
            Self::MeteringEquipmentDefect => "ZB0",
            Self::TariffTimesChanged => "ZB9",
            Self::TariffSwitchDeviceDefect => "ZC2",
            Self::InsufficientPulseWeight => "ZC4",
            Self::MaintenanceCalibratedDevice => "ZR1",
            Self::DeviceReportsDisturbedValues => "ZR2",
            Self::MaintenanceConformantDevice => "ZR3",
            Self::ConsistencyCheckFailed => "ZR4",
            Self::StatedPerMeteringPoint => "ZS9",
            Self::RetrospectiveRequest => "ZT8",
        }
    }

    /// The reason a market code names (case-insensitive, trimmed); `None` outside the list.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        let upper = code.trim().to_uppercase();
        Self::ALL.into_iter().find(|r| r.code() == upper)
    }

    /// The published German title, verbatim from the MIG.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::NoAccess => "kein Zugang",
            Self::CommunicationFailure => "Kommunikationsstörung",
            Self::GridOutage => "Netzausfall",
            Self::VoltageFailure => "Spannungsausfall",
            Self::DeviceExchange => "Gerätewechsel",
            Self::Calibration => "Kalibrierung",
            Self::OutsideOperatingConditions => "Gerät arbeitet außerhalb der Betriebsbedingungen",
            Self::MeteringEquipmentFault => "Messeinrichtung gestört/defekt",
            Self::MeasurementUncertain => "Unsicherheit Messung",
            Self::FaultRegisterUsed => "Berücksichtigung Störmengenzählwerk",
            Self::ConversionIncomplete => "Mengenumwertung unvollständig",
            Self::ClockAdjusted => "Uhrzeit gestellt /Synchronisation",
            Self::ImplausibleValue => "Messwert unplausibel",
            Self::WrongTransformerRatio => "Falscher Wandlerfaktor",
            Self::FaultyReading => "Fehlerhafte Ablesung",
            Self::CalculationChanged => "Änderung der Berechnung",
            Self::MeteringPointRebuilt => "Umbau der Messlokation",
            Self::DataProcessingError => "Datenbearbeitungsfehler",
            Self::MeteringEquipmentDefect => "Störung / Defekt Messeinrichtung",
            Self::TariffTimesChanged => "Änderung Tarifschaltzeiten",
            Self::TariffSwitchDeviceDefect => "Tarifschaltgerät defekt",
            Self::InsufficientPulseWeight => "Impulswertigkeit nicht ausreichend",
            Self::MaintenanceCalibratedDevice => "Wartungsarbeiten an geeichtem Messgerät",
            Self::DeviceReportsDisturbedValues => "gestörte Werte",
            Self::MaintenanceConformantDevice => {
                "Wartungsarbeiten an eichrechtskonformen Messgeräten"
            }
            Self::ConsistencyCheckFailed => "Konsistenz- und Synchronprüfung",
            Self::StatedPerMeteringPoint => {
                "Grund der Ersatzwertbildung gemäß Angaben auf Ebene der Messlokation"
            }
            Self::RetrospectiveRequest => {
                "Anforderung in die Vergangenheit, zum angeforderten Zeitpunkt liegt kein Wert vor."
            }
        }
    }

    /// Whether the MIG states this reason for `sparte`; a code it annotates
    /// for no Sparte counts as both Strom and Gas, and none is stated for Wärme
    /// or Wasser. Advisory, not what a Netzbetreiber accepts.
    #[must_use]
    pub const fn applies_to(self, sparte: Sparte) -> bool {
        match self {
            Self::VoltageFailure | Self::Calibration | Self::TariffSwitchDeviceDefect => {
                matches!(sparte, Sparte::Strom)
            }
            Self::FaultRegisterUsed
            | Self::ConversionIncomplete
            | Self::MaintenanceCalibratedDevice
            | Self::DeviceReportsDisturbedValues
            | Self::MaintenanceConformantDevice
            | Self::ConsistencyCheckFailed => matches!(sparte, Sparte::Gas),
            _ => matches!(sparte, Sparte::Strom | Sparte::Gas),
        }
    }
}

crate::ids::codes::string_codes! {
    Method;
    SubstitutionReason;
}

/// Why a [`Policy`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PolicyError {
    /// The option belongs to the other chain, or `Z93 Haltewert` to gas only.
    #[error("{option} does not apply to this {sparte} policy")]
    NotFor {
        /// The builder method.
        option: &'static str,
        /// The policy's Sparte.
        sparte: Sparte,
    },
    /// A device state or an outage does not end after it starts.
    #[error("the period from {from} to {to} is empty")]
    EmptyPeriod {
        /// Its start.
        from: Timestamp,
        /// Its end.
        to: Timestamp,
    },
    /// An annual forecast below zero.
    #[error("the annual forecast {0} is negative")]
    NegativeForecast(Decimal),
    /// A multi-tariff reading names no register.
    #[error("the multi-tariff reading at {at} has no OBIS code")]
    UnnamedRegister {
        /// Its instant.
        at: Timestamp,
    },
    /// Two readings of one tariff register at one instant disagree.
    #[error("two readings of one register at {at} disagree")]
    ConflictingReadings {
        /// Their instant.
        at: Timestamp,
    },
    /// The end reading is not after the start reading.
    #[error("the anchor's end reading at {end} is not after its start at {start}")]
    AnchorReversed {
        /// The start reading's instant.
        start: Timestamp,
        /// The end reading's instant.
        end: Timestamp,
    },
    /// The two readings carry different OBIS codes.
    #[error("the anchor's readings are on different registers")]
    AnchorRegisters,
    /// A reading's quality is not billable, so it anchors nothing.
    #[error("the anchor's reading at {at} is not billable")]
    AnchorNotBillable {
        /// Its instant.
        at: Timestamp,
    },
    /// The register decreased; resolve a rollover with [`consumption_between`](crate::series::reading::consumption_between).
    #[error("the register decreased between {start} and {end}")]
    AnchorDecreasing {
        /// The start reading's instant.
        start: Timestamp,
        /// The end reading's instant.
        end: Timestamp,
    },
}

/// The rule set a [`Policy`] fills by.
#[derive(Debug, Clone, PartialEq)]
enum Chain {
    /// MeteringCode 2006: interpolation, Vergleichswert over comparable days, Haltewert.
    MeteringCode {
        land: Bundesland,
        days: usize,
        hold: bool,
    },
    /// The VDE FNN Lastgang chain.
    Fnn(fnn::Inputs),
}

/// How [`substitute`] fills.
///
/// [`Policy::strom`] is the Lastgang chain of the VDE FNN Hinweis for the
/// Messwertverarbeiter ([`Procedure`]); [`Policy::gas`] and
/// [`Policy::metering_code`] the MeteringCode 2006 chain: interpolation up to
/// 2 h, else the Vergleichswert over 3 comparable days, the Bundesland's
/// holidays counted as Sundays. The reason (`STS+Z40`) goes on every substitute
/// except a value rejected as negative or above capacity, which carries `ZA1`
/// *Messwert unplausibel*.
#[derive(Debug, Clone, PartialEq)]
pub struct Policy {
    sparte: Sparte,
    reason: SubstitutionReason,
    short: SignedDuration,
    outages: Vec<(Timestamp, Timestamp)>,
    anchor: Option<(MeterReading, MeterReading)>,
    history: Option<Series>,
    chain: Chain,
}

impl Policy {
    /// The Strom chain of the VDE FNN Hinweis, with the caller's Fristenkalender.
    /// Interpolates up to 7 quarter-hours (`MVE008`); the chain is in
    /// [`Procedure`].
    ///
    /// **Before and after.** A gap is filled from the values before it (a
    /// *fehlender Endwert*), and from those after it only where the values
    /// before do not serve (a *fehlender Anfangswert*) — *"Die Lücke wird bei
    /// \[MVE013\] wie ein „fehlender Endwert" oder bei \[MVE014\] wie ein
    /// „fehlender Anfangswert" betrachtet."*
    ///
    /// **Lastgang and Einspeisegang.** The Einspeisegang rules apply when the
    /// series' channel names the export direction; otherwise the Lastgang
    /// rules: *"Wird im nachfolgenden Dokument der Begriff „Lastgang"
    /// verwendet, sind die Aussagen im nachfolgenden Dokument gleichbedeutend
    /// für den Einspeisegang gültig, sofern nicht abweichend beschrieben."*
    ///
    /// **The holidays** are the caller's [`Fristenkalender`]: the Hinweis
    /// names the BDEW-Fristenkalender (*"ausgenommen einer der beiden Tage ist
    /// nach dem BDEW-Fristenkalender ein Feiertag"*) and does not state its
    /// days.
    #[must_use]
    pub const fn strom(calendar: Fristenkalender, reason: SubstitutionReason) -> Self {
        Self {
            sparte: Sparte::Strom,
            reason,
            short: SignedDuration::from_mins(7 * 15),
            outages: Vec::new(),
            anchor: None,
            history: None,
            chain: Chain::Fnn(fnn::Inputs {
                calendar,
                states: Vec::new(),
                forecasts: Vec::new(),
            }),
        }
    }

    /// The MeteringCode 2006 chain for Strom, which [`strom`](Self::strom)
    /// succeeds in the market. No rule states a chain for Wärme or Wasser: the
    /// HeizkostenV § 9a estimate is [`crate::heat::heizkosten`]'s.
    #[must_use]
    pub const fn metering_code(land: Bundesland, reason: SubstitutionReason) -> Self {
        Self::vdn(Sparte::Strom, land, reason)
    }

    const fn vdn(sparte: Sparte, land: Bundesland, reason: SubstitutionReason) -> Self {
        Self {
            sparte,
            reason,
            short: SignedDuration::from_hours(2),
            outages: Vec::new(),
            anchor: None,
            history: None,
            chain: Chain::MeteringCode {
                land,
                days: 3,
                hold: false,
            },
        }
    }

    /// The gas default: the MeteringCode 2006 chain.
    #[must_use]
    pub const fn gas(land: Bundesland, reason: SubstitutionReason) -> Self {
        Self::vdn(Sparte::Gas, land, reason)
    }

    /// The longest gap that is interpolated, inclusive. MeteringCode default 2 h
    /// (A8.2.2.1, *"Kleine Lücken"* up to two hours; § 55 Abs. 2 Z 1 ElWG
    /// (AT): *"lineare Interpolation bei fehlenden Daten, die einen Zeitraum von
    /// weniger als zwei Stunden abdecken"*); Strom default 7 quarter-hours
    /// (`MVE008`). `SignedDuration::ZERO` switches it off.
    #[must_use]
    pub const fn short(mut self, max_gap: SignedDuration) -> Self {
        self.short = max_gap;
        self
    }

    fn not_for(&self, option: &'static str) -> PolicyError {
        PolicyError::NotFor {
            option,
            sparte: self.sparte,
        }
    }

    /// How many comparable days the Vergleichswert averages; MeteringCode chain only. Default 3.
    ///
    /// # Errors
    ///
    /// [`PolicyError::NotFor`] on the Strom chain.
    pub fn days(mut self, n: usize) -> Result<Self, PolicyError> {
        match &mut self.chain {
            Chain::MeteringCode { days, .. } => *days = n,
            Chain::Fnn(_) => return Err(self.not_for("days")),
        }
        Ok(self)
    }

    /// Fill long gaps with the last measured value (`Z93`), gas only.
    ///
    /// # Errors
    ///
    /// [`PolicyError::NotFor`] for any other Sparte.
    pub fn hold(mut self) -> Result<Self, PolicyError> {
        match &mut self.chain {
            Chain::MeteringCode { hold, .. } if self.sparte == Sparte::Gas => *hold = true,
            _ => return Err(self.not_for("hold")),
        }
        Ok(self)
    }

    /// A confirmed supply interruption over `[from, to)`, filled with zeros (MeteringCode 2006 A7.1.2.2).
    ///
    /// # Errors
    ///
    /// [`PolicyError::EmptyPeriod`].
    pub fn outage(mut self, from: Timestamp, to: Timestamp) -> Result<Self, PolicyError> {
        if to <= from {
            return Err(PolicyError::EmptyPeriod { from, to });
        }
        self.outages.push((from, to));
        Ok(self)
    }

    /// The device was `state` over `[from, to)`: its slots are zero (`MVE001`,
    /// `MVE002`) and nothing in it is a reference. Strom chain only.
    ///
    /// # Errors
    ///
    /// [`PolicyError::EmptyPeriod`], or [`PolicyError::NotFor`] on the MeteringCode chain.
    pub fn state(
        mut self,
        from: Timestamp,
        to: Timestamp,
        state: DeviceState,
    ) -> Result<Self, PolicyError> {
        if to <= from {
            return Err(PolicyError::EmptyPeriod { from, to });
        }
        match &mut self.chain {
            Chain::Fnn(inputs) => inputs.states.push((from, to, state)),
            Chain::MeteringCode { .. } => return Err(self.not_for("state")),
        }
        Ok(self)
    }

    /// The Netzbetreiber's Jahresenergieprognose from `from` on, in the series'
    /// unit (`MVE015`); a later call takes over from its own date, as the
    /// Hinweis asks of a change within the year. Strom chain only.
    ///
    /// # Errors
    ///
    /// [`PolicyError::NegativeForecast`], or [`PolicyError::NotFor`] on the MeteringCode chain.
    pub fn forecast(mut self, from: Date, annual: Decimal) -> Result<Self, PolicyError> {
        if annual < Decimal::ZERO {
            return Err(PolicyError::NegativeForecast(annual));
        }
        match &mut self.chain {
            Chain::Fnn(inputs) => {
                inputs.forecasts.retain(|(d, _)| *d != from);
                inputs.forecasts.push((from, annual));
                inputs.forecasts.sort_by_key(|(d, _)| *d);
            }
            Chain::MeteringCode { .. } => return Err(self.not_for("forecast")),
        }
        Ok(self)
    }

    /// Prior data to draw on besides the series itself: validated values of the
    /// same channel on the same grid, else [`SubstituteError::History`]. A
    /// negative value in it is no reference where the report's rules reject one.
    #[must_use]
    pub fn history(mut self, prior: Series) -> Self {
        self.history = Some(prior);
        self
    }

    /// Scale the substitutes in `[start.at, end.at)` so the series sums to the
    /// register advance. Where [`substitute`] finds the advance unusable — off
    /// the grid, another register, below the values already there — it reports
    /// the [`Refusal`] and fills as if no anchor were given; where nothing in the
    /// interval can take the rest, it reports [`RefusalReason::AnchorUnmet`].
    ///
    /// # Errors
    ///
    /// [`PolicyError::AnchorReversed`], [`PolicyError::AnchorDecreasing`],
    /// [`PolicyError::AnchorRegisters`] or [`PolicyError::AnchorNotBillable`].
    pub fn anchor(mut self, start: MeterReading, end: MeterReading) -> Result<Self, PolicyError> {
        if end.at <= start.at {
            return Err(PolicyError::AnchorReversed {
                start: start.at,
                end: end.at,
            });
        }
        if start.obis_code != end.obis_code {
            return Err(PolicyError::AnchorRegisters);
        }
        if let Some(r) = [&start, &end]
            .into_iter()
            .find(|r| !r.quality.is_billable())
        {
            return Err(PolicyError::AnchorNotBillable { at: r.at });
        }
        if end.value < start.value {
            return Err(PolicyError::AnchorDecreasing {
                start: start.at,
                end: end.at,
            });
        }
        self.anchor = Some((start, end));
        Ok(self)
    }

    fn in_outage(&self, slot: &Period) -> bool {
        self.outages
            .iter()
            .any(|(from, to)| *from <= slot.start() && slot.end() <= *to)
    }

    fn state_of(&self, slot: &Period) -> Option<DeviceState> {
        match &self.chain {
            Chain::Fnn(inputs) => inputs.state(slot.start(), slot.end()),
            Chain::MeteringCode { .. } => None,
        }
    }
}

/// One substitute value and its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Substitute {
    /// Slot start (UTC).
    pub from: Timestamp,
    /// Slot end (UTC, exclusive).
    pub to: Timestamp,
    /// The value written into the series.
    pub value: Decimal,
    /// How it was produced.
    pub method: Method,
    /// `STS+Z32` for the policy's Sparte — see [`Method::market_code`].
    pub code: Option<&'static str>,
    /// `STS+Z40`.
    pub reason: SubstitutionReason,
    /// Length of the gap (or rejected run) the slot belongs to.
    pub gap: SignedDuration,
    /// Start instants of the values it was formed from.
    pub references: Vec<Timestamp>,
    /// The value it replaced, for a rejected slot.
    pub original: Option<Decimal>,
    /// `true` when scaled to a target: a register advance, or a daily average.
    pub scaled: bool,
    /// The VDE FNN procedure; `None` outside the Strom chain and for an outage.
    pub procedure: Option<Procedure>,
}

/// Why a span was left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RefusalReason {
    /// No validated measured value on a comparable day before the gap.
    NoComparableHistory,
    /// No measured value before the gap to hold.
    NoHeldValue,
    /// The arithmetic left the `Decimal` range.
    Overflow,
    /// A reading instant is not a slot boundary of the series.
    AnchorOffGrid,
    /// A slot of the reading interval is still missing or rejected.
    AnchorIncomplete,
    /// The values outside the substitutes already exceed the advance.
    AnchorExceeded {
        /// Σ of the slots that are not substitutes.
        actual: Decimal,
        /// The register advance.
        advance: Decimal,
    },
    /// The readings are of a register the series does not count with.
    AnchorRegister,
    /// No slot of the reading interval can be scaled, and the series falls
    /// short of the advance.
    AnchorUnmet {
        /// What the series lacks to the advance.
        missing: Decimal,
    },
}

impl RefusalReason {
    /// Whether it concerns an anchor: the slots are filled, unscaled.
    const fn is_anchor(self) -> bool {
        matches!(
            self,
            Self::AnchorOffGrid
                | Self::AnchorIncomplete
                | Self::AnchorExceeded { .. }
                | Self::AnchorRegister
                | Self::AnchorUnmet { .. }
        )
    }
}

/// A span [`substitute`] did not fill (or, for an anchor, did not scale).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Refusal {
    /// First instant (UTC).
    pub from: Timestamp,
    /// End (UTC, exclusive).
    pub to: Timestamp,
    /// Why.
    pub reason: RefusalReason,
}

/// The filled series and what was done to it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Filled {
    /// The series with every substitute in place; a refused rejected slot stays, flagged [`QualityFlag::Faulty`].
    pub series: Series,
    /// One entry per substituted slot, ascending.
    pub substitutes: Vec<Substitute>,
    /// What was not filled, and why.
    pub refusals: Vec<Refusal>,
}

/// Why [`substitute`] could not run at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SubstituteError {
    /// The report was not produced for this series.
    #[error("the report does not belong to this series")]
    ReportMismatch,
    /// The Strom chain forms quarter-hours; the Hinweis states it for no other
    /// resolution.
    #[error("the Strom chain fills quarter-hours, not {0}")]
    Resolution(Resolution),
    /// [`Policy::history`] has another resolution, day boundary or channel than
    /// the series.
    #[error("the history is not earlier data of this series' channel and grid")]
    History,
    /// The filled intervals did not form a series.
    #[error(transparent)]
    Series(#[from] SeriesError),
    /// The series' code belongs to another commodity than the policy, whose
    /// procedures and market codes do not apply to it.
    #[error("a {sparte} policy does not apply to {channel}")]
    Channel {
        /// The series' code.
        channel: ObisCode,
        /// The policy's Sparte.
        sparte: Sparte,
    },
}

/// Replace every slot an error finding of `report` covers — see the [module docs](self).
///
/// # Errors
///
/// [`SubstituteError::ReportMismatch`] when `report` was produced for another
/// series; [`SubstituteError::Resolution`] for [`Policy::strom`] on anything but
/// quarter-hours; [`SubstituteError::History`]; [`SubstituteError::Channel`] for
/// a code of another commodity. A series without a code is taken at the caller's
/// word.
pub fn substitute(
    series: &Series,
    report: &Report,
    policy: &Policy,
) -> Result<Filled, SubstituteError> {
    if !report.describes(series) {
        return Err(SubstituteError::ReportMismatch);
    }
    if let Some(channel) = series.channel()
        && channel.sparte() != Some(policy.sparte)
    {
        return Err(SubstituteError::Channel {
            channel,
            sparte: policy.sparte,
        });
    }
    let (boundary, resolution) = (series.boundary(), series.resolution());
    if matches!(policy.chain, Chain::Fnn(_)) && resolution != Resolution::QUARTER_HOUR {
        return Err(SubstituteError::Resolution(resolution));
    }
    if policy
        .history
        .as_ref()
        .is_some_and(|h| !continues(series, h))
    {
        return Err(SubstituteError::History);
    }

    let mut todo: BTreeMap<Timestamp, (Period, SubstitutionReason)> = BTreeMap::new();
    for f in report
        .findings
        .iter()
        .filter(|f| f.severity() == Severity::Error)
    {
        let reason = match f.rule {
            Rule::Negative | Rule::Capacity => SubstitutionReason::ImplausibleValue,
            _ => policy.reason,
        };
        for slot in slots(boundary, resolution, f.from, f.to).filter(|s| s.start() >= f.from) {
            todo.entry(slot.start()).or_insert((slot, reason));
        }
    }

    let mut refused = Vec::new();
    let anchor =
        policy
            .anchor
            .as_ref()
            .and_then(|(start, end)| match residual(series, &todo, start, end) {
                Ok(target) => Some((start.at, end.at, target)),
                Err(reason) => {
                    refused.push((start.at, end.at, reason));
                    None
                }
            });

    let mut filler = Filler {
        data: Data {
            series,
            prior: policy.history.as_ref(),
        },
        policy,
        no_negative: report.evaluated.contains(&Rule::Negative),
        anchor: anchor.map(|(from, to, _)| (from, to)),
        todo: &todo,
        out: BTreeMap::new(),
        refused,
    };
    let mut chain = fnn::State::default();
    for block in blocks(todo.values().map(|(slot, _)| *slot)) {
        let gap = block
            .last()
            .map_or(SignedDuration::ZERO, |l| l.end() - block[0].start());
        let mut rest = Vec::with_capacity(block.len());
        for slot in block {
            if policy.in_outage(&slot) {
                filler.put(&slot, Decimal::ZERO, Method::Zero, gap, Vec::new());
            } else if let Some(state) = policy.state_of(&slot) {
                let procedure = state.procedure();
                filler.put(&slot, Decimal::ZERO, procedure.method(), gap, Vec::new());
                filler.label(&slot, procedure);
            } else {
                rest.push(slot);
            }
        }
        for sub in blocks(rest) {
            match policy.chain {
                Chain::Fnn(_) => filler.fnn(&mut chain, &sub, gap),
                Chain::MeteringCode { .. } => filler.fill(&sub, gap),
            }
        }
    }
    filler.daily(chain);
    let Filler {
        mut out,
        mut refused,
        ..
    } = filler;

    if let Some((from, to, target)) = anchor {
        let inside: Vec<Timestamp> = todo.range(from..to).map(|(at, _)| *at).collect();
        if let Err(reason) = scale(&mut out, &inside, target) {
            refused.push((from, to, reason));
            // A register substitute is a shape until it is scaled, not a value.
            out.retain(|_, s| s.scaled || !s.procedure.is_some_and(Procedure::is_register));
        }
    }

    let mut intervals: Vec<MeterInterval> = series
        .iter()
        .filter(|iv| !out.contains_key(&iv.from()))
        .map(|iv| {
            if todo.contains_key(&iv.from()) {
                iv.clone().with_quality(QualityFlag::Faulty)
            } else {
                iv.clone()
            }
        })
        .collect();
    // A slot is a grid bucket, so `from < to` and the build cannot fail.
    intervals.extend(out.values().filter_map(|s| {
        MeterInterval::build(
            s.from,
            s.to,
            s.value,
            QualityFlag::Substituted,
            series.channel(),
        )
        .ok()
    }));
    Ok(Filled {
        series: Series::new(resolution, boundary, intervals)?,
        substitutes: out.into_values().collect(),
        refusals: merge(refused),
    })
}

/// Maximal runs of adjacent slots.
fn blocks(slots: impl IntoIterator<Item = Period>) -> Vec<Vec<Period>> {
    let mut out: Vec<Vec<Period>> = Vec::new();
    for slot in slots {
        match out.last_mut() {
            Some(block) if block.last().is_some_and(|l| l.end() == slot.start()) => {
                block.push(slot)
            }
            _ => out.push(vec![slot]),
        }
    }
    out
}

/// Adjacent refusals with the same reason, as one span.
fn merge(mut spans: Vec<(Timestamp, Timestamp, RefusalReason)>) -> Vec<Refusal> {
    spans.sort_by_key(|(from, ..)| *from);
    let mut out: Vec<Refusal> = Vec::new();
    for (from, to, reason) in spans {
        match out.last_mut() {
            Some(last) if last.to == from && last.reason == reason => last.to = to,
            _ => out.push(Refusal { from, to, reason }),
        }
    }
    out
}

struct Filler<'a> {
    data: Data<'a>,
    policy: &'a Policy,
    /// Whether the report's rules reject a negative value.
    no_negative: bool,
    /// The reading interval of an anchor that can be met.
    anchor: Option<(Timestamp, Timestamp)>,
    todo: &'a BTreeMap<Timestamp, (Period, SubstitutionReason)>,
    out: BTreeMap<Timestamp, Substitute>,
    refused: Vec<(Timestamp, Timestamp, RefusalReason)>,
}

impl Filler<'_> {
    /// A validated measured value: measured, not rejected, not in an outage or a device state.
    fn usable(&self, iv: &MeterInterval) -> bool {
        is_actual(iv.quality())
            && !(self.no_negative && iv.value() < Decimal::ZERO)
            && !self.todo.contains_key(&iv.from())
            && !self
                .policy
                .outages
                .iter()
                .any(|(f, t)| *f <= iv.from() && iv.to() <= *t)
            && match &self.policy.chain {
                Chain::Fnn(inputs) => inputs.state(iv.from(), iv.to()).is_none(),
                Chain::MeteringCode { .. } => true,
            }
    }

    fn label(&mut self, slot: &Period, procedure: Procedure) {
        if let Some(s) = self.out.get_mut(&slot.start()) {
            s.procedure = Some(procedure);
        }
    }

    fn put(
        &mut self,
        slot: &Period,
        value: Decimal,
        method: Method,
        gap: SignedDuration,
        references: Vec<Timestamp>,
    ) {
        let reason = self
            .todo
            .get(&slot.start())
            .map_or(self.policy.reason, |(_, r)| *r);
        self.out.insert(
            slot.start(),
            Substitute {
                from: slot.start(),
                to: slot.end(),
                value: value.round_dp_with_strategy(SUBSTITUTE_DP, SUBSTITUTE_STRATEGY),
                method,
                code: method.market_code(self.policy.sparte),
                reason,
                gap,
                references,
                original: self.data.series.get(slot.start()).map(MeterInterval::value),
                scaled: false,
                procedure: None,
            },
        );
    }

    fn refuse(&mut self, slot: &Period, reason: RefusalReason) {
        self.refused.push((slot.start(), slot.end(), reason));
    }

    /// The measured value ending at `at`, or starting at it.
    fn neighbour(&self, at: Timestamp, ending: bool) -> Option<&MeterInterval> {
        let series = self.data.series;
        let iv = if ending {
            let previous = series
                .boundary()
                .bucket(at - SignedDuration::from_nanos(1), series.resolution())?;
            self.data.get(previous.start())?
        } else {
            self.data.get(at)?
        };
        self.usable(iv).then_some(iv)
    }

    /// Linear interpolation between `a` and `b` over `sub`.
    fn interpolate(
        &mut self,
        sub: &[Period],
        a: &MeterInterval,
        b: &MeterInterval,
        gap: SignedDuration,
        procedure: Option<Procedure>,
    ) {
        let k = Decimal::from(sub.len() + 1);
        for (i, slot) in sub.iter().enumerate() {
            // a + (b − a) × (i + 1) ÷ k: multiply before dividing.
            let value = b
                .value()
                .checked_sub(a.value())
                .and_then(|d| d.checked_mul(Decimal::from(i + 1)))
                .and_then(|d| d.checked_div(k))
                .and_then(|d| d.checked_add(a.value()));
            match value {
                Some(v) => {
                    self.put(
                        slot,
                        v,
                        Method::Interpolation,
                        gap,
                        vec![a.from(), b.from()],
                    );
                    if let Some(p) = procedure {
                        self.label(slot, p);
                    }
                }
                None => self.refuse(slot, RefusalReason::Overflow),
            }
        }
    }

    /// One run of adjacent slots outside any outage, in a gap `gap` long.
    fn fill(&mut self, sub: &[Period], gap: SignedDuration) {
        let (Some(first), Some(last)) = (sub.first(), sub.last()) else {
            return;
        };
        let (start, end) = (first.start(), last.end());
        let before = self.neighbour(start, true).cloned();
        let after = self.neighbour(end, false).cloned();
        if end - start <= self.policy.short
            && let (Some(a), Some(b)) = (&before, &after)
        {
            self.interpolate(sub, a, b, gap, None);
            return;
        }
        let Chain::MeteringCode { land, days, hold } = self.policy.chain else {
            return;
        };
        if hold {
            let held = [Some(self.data.series), self.data.prior]
                .into_iter()
                .flatten()
                .filter_map(|s| {
                    s.iter()
                        .rev()
                        .filter(|iv| iv.to() <= start)
                        .find(|iv| self.usable(iv))
                })
                .max_by_key(|iv| iv.to())
                .map(|iv| (iv.from(), iv.value()));
            for slot in sub {
                match held {
                    Some((at, v)) => self.put(slot, v, Method::Hold, gap, vec![at]),
                    None => self.refuse(slot, RefusalReason::NoHeldValue),
                }
            }
            return;
        }
        for slot in sub {
            let refs = references(&self.data, slot.start(), start, land, days, |iv| {
                self.usable(iv)
            });
            let mean = refs
                .iter()
                .try_fold(Decimal::ZERO, |sum, (_, v)| sum.checked_add(*v))
                .and_then(|sum| sum.checked_div(Decimal::from(refs.len())));
            match mean {
                _ if refs.is_empty() => self.refuse(slot, RefusalReason::NoComparableHistory),
                Some(v) => {
                    let at = refs.iter().map(|(at, _)| *at).collect();
                    self.put(slot, v, Method::Vergleichswert, gap, at);
                }
                None => self.refuse(slot, RefusalReason::Overflow),
            }
        }
    }
}

/// What the register advance leaves for the slots of `todo` in `[start.at, end.at)`.
fn residual(
    series: &Series,
    todo: &BTreeMap<Timestamp, (Period, SubstitutionReason)>,
    start: &MeterReading,
    end: &MeterReading,
) -> Result<Decimal, RefusalReason> {
    let (boundary, resolution) = (series.boundary(), series.resolution());
    let on_grid = |at: Timestamp| {
        boundary
            .bucket(at, resolution)
            .is_some_and(|b| b.start() == at)
    };
    if !on_register(series, [start, end]) {
        return Err(RefusalReason::AnchorRegister);
    }
    if !on_grid(start.at) || !on_grid(end.at) {
        return Err(RefusalReason::AnchorOffGrid);
    }
    let advance = end
        .value
        .checked_sub(start.value)
        .ok_or(RefusalReason::Overflow)?;
    let mut actual = Decimal::ZERO;
    for slot in slots(boundary, resolution, start.at, end.at) {
        if todo.contains_key(&slot.start()) {
            continue;
        }
        let iv = series
            .get(slot.start())
            .filter(|iv| iv.quality().is_billable())
            .ok_or(RefusalReason::AnchorIncomplete)?;
        actual = actual
            .checked_add(iv.value())
            .ok_or(RefusalReason::Overflow)?;
    }
    let target = advance.checked_sub(actual).ok_or(RefusalReason::Overflow)?;
    if target < Decimal::ZERO {
        return Err(RefusalReason::AnchorExceeded { actual, advance });
    }
    Ok(target)
}

/// Rescale the substitutes at `inside` to sum to `target`.
/// A zero substitute (an outage, a device state) stays zero. Where the Strom
/// chain found no shape for a slot, every one is spread evenly (`MVE005`, `MVE007`).
fn scale(
    out: &mut BTreeMap<Timestamp, Substitute>,
    inside: &[Timestamp],
    target: Decimal,
) -> Result<(), RefusalReason> {
    let mut filled: Vec<Timestamp> = Vec::with_capacity(inside.len());
    for at in inside {
        let s = out.get(at).ok_or(RefusalReason::AnchorIncomplete)?;
        if s.method != Method::Zero {
            filled.push(*at);
        }
    }
    if filled.is_empty() {
        let missing = target.round_dp_with_strategy(SUBSTITUTE_DP, SUBSTITUTE_STRATEGY);
        return if missing.is_zero() {
            Ok(())
        } else {
            Err(RefusalReason::AnchorUnmet { missing })
        };
    }
    let even = filled.iter().filter_map(|at| out.get(at)).any(|s| {
        matches!(
            s.procedure,
            Some(Procedure::RegisterEvenBefore | Procedure::RegisterEvenAfter)
        )
    });
    let raw: Vec<Decimal> = filled
        .iter()
        .filter_map(|at| out.get(at))
        .map(|s| if even { Decimal::ZERO } else { s.value })
        .collect();
    let even = even || raw.iter().all(Decimal::is_zero);
    let values = fnn::distribute(&raw, target).ok_or(RefusalReason::Overflow)?;
    for (at, v) in filled.iter().zip(values) {
        if let Some(s) = out.get_mut(at) {
            s.value = v;
            s.scaled = true;
            if even {
                s.procedure = s.procedure.map(|p| match p {
                    Procedure::RegisterShapeBefore => Procedure::RegisterEvenBefore,
                    Procedure::RegisterShapeAfter => Procedure::RegisterEvenAfter,
                    other => other,
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dec;
    use crate::time::calendar::DayBoundary;
    use crate::vee::validation::{Grade, Rules, validate};
    use jiff::civil::{Date, Weekday, date};

    /// 2027-01-01T00:00Z.
    const NOW: Timestamp = Timestamp::constant(1_798_761_600, 0);
    const REASON: SubstitutionReason = SubstitutionReason::CommunicationFailure;

    fn day(d: Date) -> Period {
        DayBoundary::Strom.day(d).unwrap()
    }

    fn series_q(start: Timestamp, values: &[Option<(Decimal, QualityFlag)>]) -> Series {
        let ivs = values
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let from = start + SignedDuration::from_mins(15 * i as i64);
                v.map(|(v, q)| MeterInterval::quarter_hour(from, v, q).unwrap())
            })
            .collect();
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, ivs).unwrap()
    }

    fn series(start: Timestamp, values: &[Option<Decimal>]) -> Series {
        let v: Vec<_> = values
            .iter()
            .map(|v| v.map(|v| (v, QualityFlag::Measured)))
            .collect();
        series_q(start, &v)
    }

    fn run(s: &Series, period: Period, policy: &Policy) -> Filled {
        let report = validate(
            s,
            &Rules::strom(period, NOW, None)
                .without_spike()
                .without_stale(),
        );
        substitute(s, &report, policy).unwrap()
    }

    fn policy() -> Policy {
        Policy::metering_code(Bundesland::Be, REASON)
    }

    /// The worked example of MeteringCode 2006 A8.2.2.1.
    #[test]
    fn the_meteringcode_interpolation_example() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(4.0)); 96];
        let published = [
            Some(dec!(4.000)),
            Some(dec!(4.200)),
            Some(dec!(4.300)),
            Some(dec!(4.350)),
            Some(dec!(4.300)),
            None,
            None,
            None,
            None,
            Some(dec!(4.100)),
            Some(dec!(3.900)),
            Some(dec!(3.800)),
            Some(dec!(3.900)),
        ];
        v[..13].copy_from_slice(&published);
        let filled = run(&series(d.start(), &v), d, &policy());
        let values: Vec<Decimal> = filled.substitutes.iter().map(|s| s.value).collect();
        assert_eq!(values, [dec!(4.26), dec!(4.22), dec!(4.18), dec!(4.14)]);
        let s = &filled.substitutes[0];
        assert_eq!(
            (s.method, s.code, s.reason),
            (Method::Interpolation, Some("Z92"), REASON)
        );
        assert_eq!(s.gap, SignedDuration::from_hours(1));
        assert_eq!(s.references.len(), 2);
        let rules = Rules::strom(d, NOW, None).without_spike().without_stale();
        assert_eq!(validate(&filled.series, &rules).grade(), Grade::A);
    }

    #[test]
    fn the_short_gap_line_is_two_hours() {
        let d = day(date(2026, 6, 3));
        for (missing, method) in [(8, Some(Method::Interpolation)), (9, None)] {
            let mut v = vec![Some(dec!(1)); 96];
            for slot in v.iter_mut().skip(40).take(missing) {
                *slot = None;
            }
            let filled = run(&series(d.start(), &v), d, &policy());
            assert_eq!(
                filled.substitutes.first().map(|s| s.method),
                method,
                "{missing}"
            );
            if method.is_none() {
                assert_eq!(
                    filled.refusals[0].reason,
                    RefusalReason::NoComparableHistory
                );
                assert_eq!(
                    filled.series.len(),
                    96 - missing,
                    "refused slots stay missing"
                );
            }
        }
    }

    /// History from 25 May with one level per Werktag, then a 4-hour gap on `gap_day`.
    fn history_then_gap(gap_day: Date, land_policy: &Policy) -> Filled {
        let start = day(date(2026, 5, 25)).start();
        let target = day(gap_day);
        let n = ((target.end() - start).as_mins() / 15) as usize;
        let mut v: Vec<Option<Decimal>> = (0..n)
            .map(|i| {
                let at = start + SignedDuration::from_mins(15 * i as i64);
                let date = DayBoundary::Strom.day_of(at).unwrap();
                Some(match date.weekday() {
                    Weekday::Sunday => dec!(1),
                    Weekday::Saturday => dec!(2),
                    _ => Decimal::from(date.day()),
                })
            })
            .collect();
        let first = ((target.start() - start).as_mins() / 15) as usize;
        for slot in v.iter_mut().skip(first + 20).take(16) {
            *slot = None;
        }
        run(&series(start, &v), target, land_policy)
    }

    #[test]
    fn a_long_gap_is_the_mean_of_comparable_days_coded_zj2() {
        // Wednesday 17 June: previous Werktage 16, 15 and 12 June.
        let filled = history_then_gap(date(2026, 6, 17), &policy());
        assert_eq!(filled.substitutes.len(), 16);
        let s = &filled.substitutes[0];
        assert_eq!((s.method, s.code), (Method::Vergleichswert, Some("ZJ2")));
        assert_eq!(s.value, dec!(14.333333));
        assert_eq!(s.references.len(), 3);
        assert_eq!(s.gap, SignedDuration::from_hours(4));
        let gas = Policy::gas(Bundesland::Be, REASON);
        assert_eq!(Method::Vergleichswert.market_code(Sparte::Gas), Some("Z95"));
        assert_eq!(
            history_then_gap(date(2026, 6, 17), &gas).substitutes[0].code,
            Some("Z95")
        );
    }

    #[test]
    fn a_holiday_is_compared_with_sundays() {
        let by = Policy::metering_code(Bundesland::By, REASON);
        let be = policy();
        let on_holiday = date(2026, 6, 4);
        let days = |p: &Policy| -> Vec<Date> {
            history_then_gap(on_holiday, p).substitutes[0]
                .references
                .iter()
                .filter_map(|at| DayBoundary::Strom.day_of(*at))
                .collect()
        };
        // Sunday 31 May and Pfingstmontag 25 May — the only Sonn-/Feiertage in the data.
        assert_eq!(days(&by), [date(2026, 5, 31), date(2026, 5, 25)]);
        assert_eq!(
            days(&be),
            [date(2026, 6, 3), date(2026, 6, 2), date(2026, 6, 1)]
        );
    }

    #[test]
    fn an_edge_gap_is_not_interpolated() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(1)); 96];
        v[95] = None;
        let filled = run(&series(d.start(), &v), d, &policy());
        assert!(filled.substitutes.is_empty());
        assert_eq!(filled.refusals.len(), 1);
    }

    #[test]
    fn no_value_is_interpolated_from_a_substitute() {
        let d = day(date(2026, 6, 3));
        let m = Some((dec!(1), QualityFlag::Measured));
        let mut v = vec![m; 96];
        v[40] = Some((dec!(1), QualityFlag::Substituted));
        v[41] = None;
        let filled = run(&series_q(d.start(), &v), d, &policy());
        assert!(filled.substitutes.is_empty());
        assert_eq!(
            filled.refusals[0].reason,
            RefusalReason::NoComparableHistory
        );
    }

    #[test]
    fn a_rejected_value_is_substituted_with_its_original_kept() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(1)); 96];
        v[40] = Some(dec!(-3));
        let filled = run(&series(d.start(), &v), d, &policy());
        let s = &filled.substitutes[0];
        assert_eq!((s.value, s.original), (dec!(1), Some(dec!(-3))));
        assert_eq!(s.reason, SubstitutionReason::ImplausibleValue);
        assert_eq!(
            filled.series.get(s.from).map(MeterInterval::quality),
            Some(QualityFlag::Substituted)
        );
    }

    #[test]
    fn a_refused_rejected_value_is_flagged_faulty() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(1)); 96];
        v[95] = Some(dec!(-3));
        let filled = run(&series(d.start(), &v), d, &policy());
        let iv = filled
            .series
            .get(d.end() - SignedDuration::from_mins(15))
            .unwrap();
        assert_eq!((iv.value(), iv.quality()), (dec!(-3), QualityFlag::Faulty));
    }

    #[test]
    fn hold_is_gas_only_and_zero_needs_a_stated_outage() {
        assert_eq!(
            policy().hold(),
            Err(PolicyError::NotFor {
                option: "hold",
                sparte: Sparte::Strom
            })
        );
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(1)); 96];
        v[40] = Some(dec!(7));
        for slot in v.iter_mut().skip(41).take(12) {
            *slot = None;
        }
        let s = series(d.start(), &v);
        let gas = Policy::gas(Bundesland::Be, REASON).hold().unwrap();
        let held = run(&s, d, &gas);
        assert!(
            held.substitutes
                .iter()
                .all(|s| s.value == dec!(7) && s.code == Some("Z93"))
        );
        assert!(
            run(&s, d, &policy())
                .substitutes
                .iter()
                .all(|s| s.method != Method::Zero)
        );
        let gap = (
            d.start() + SignedDuration::from_mins(15 * 41),
            d.start() + SignedDuration::from_mins(15 * 53),
        );
        let zero = run(&s, d, &policy().outage(gap.0, gap.1).unwrap());
        assert!(
            zero.substitutes
                .iter()
                .all(|s| s.method == Method::Zero && s.value.is_zero())
        );
        assert_eq!(zero.substitutes.len(), 12);
        assert_eq!(zero.substitutes[0].code, None);
    }

    #[test]
    fn the_register_anchor_conserves_energy_exactly() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(0.25)); 96];
        for slot in v.iter_mut().skip(10).take(3) {
            *slot = None;
        }
        let s = series(d.start(), &v);
        let a = MeterReading::measured(d.start(), dec!(100));
        let b = MeterReading::measured(d.end(), dec!(124.1));
        let filled = run(&s, d, &policy().anchor(a, b).unwrap());
        assert!(filled.refusals.is_empty(), "{:?}", filled.refusals);
        assert_eq!(filled.series.billable_total(), Some(dec!(24.1)));
        assert!(filled.substitutes.iter().all(|s| s.scaled));
        // The actual values alone already exceed the advance: refused, unscaled.
        let low = MeterReading::measured(d.end(), dec!(110));
        let a = MeterReading::measured(d.start(), dec!(100));
        let filled = run(&s, d, &policy().anchor(a, low).unwrap());
        assert!(matches!(
            filled.refusals[0].reason,
            RefusalReason::AnchorExceeded { .. }
        ));
        assert!(filled.substitutes.iter().all(|s| !s.scaled));
    }

    #[test]
    fn a_report_for_another_series_is_refused() {
        let d = day(date(2026, 6, 3));
        let a = series(d.start(), &vec![Some(dec!(1)); 96]);
        let b = series(d.start(), &vec![Some(dec!(1)); 95]);
        let report = validate(&a, &Rules::strom(d, NOW, None));
        assert_eq!(
            substitute(&b, &report, &policy()),
            Err(SubstituteError::ReportMismatch)
        );
        let reversed = policy().anchor(
            MeterReading::measured(d.end(), dec!(1)),
            MeterReading::measured(d.start(), dec!(2)),
        );
        assert!(matches!(reversed, Err(PolicyError::AnchorReversed { .. })));
    }

    /// The largest remainder: exact in total, within a unit each, never negative.
    #[test]
    fn a_target_is_distributed_without_a_negative_share() {
        let unit = Decimal::new(1, SUBSTITUTE_DP);
        let shares = fnn::distribute(&[Decimal::ZERO; 96], dec!(0.00005)).unwrap();
        assert_eq!(shares.iter().sum::<Decimal>(), dec!(0.00005));
        assert_eq!(shares.iter().filter(|v| **v == unit).count(), 50);
        assert!(shares.iter().all(|v| v.is_zero() || *v == unit));
        // Thirds: the earliest of equal remainders takes the odd unit.
        assert_eq!(
            fnn::distribute(&[dec!(1); 3], dec!(1)).unwrap(),
            [dec!(0.333334), dec!(0.333333), dec!(0.333333)]
        );
        assert_eq!(
            fnn::distribute(&[dec!(1), dec!(5), dec!(0)], dec!(1)).unwrap(),
            [dec!(0.166667), dec!(0.833333), dec!(0)]
        );
    }

    fn fnn() -> Policy {
        Policy::strom(Fristenkalender::default(), REASON)
    }

    /// An anchor that cannot be met is reported, and the gap is filled as
    /// without one.
    #[test]
    fn an_unusable_anchor_does_not_change_the_values() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(2)); 96];
        v[40] = None;
        v[41] = None;
        let s = series(d.start(), &v);
        let without = run(&s, d, &fnn());
        assert_eq!(without.substitutes[0].value, dec!(2));
        let r = MeterReading::measured;
        let late = d.start() + SignedDuration::from_secs(5);
        for (a, b, reason) in [
            (
                r(late, dec!(0)),
                r(d.end(), dec!(192)),
                RefusalReason::AnchorOffGrid,
            ),
            (
                r(d.start(), dec!(0)),
                r(d.end(), dec!(187.9)),
                RefusalReason::AnchorExceeded {
                    actual: dec!(188),
                    advance: dec!(187.9),
                },
            ),
            (
                r(d.start(), dec!(0)),
                r(d.end() + SignedDuration::from_mins(15), dec!(200)),
                RefusalReason::AnchorIncomplete,
            ),
        ] {
            let filled = run(&s, d, &fnn().anchor(a, b).unwrap());
            assert_eq!(filled.substitutes, without.substitutes, "{reason:?}");
            assert_eq!(filled.refusals.len(), 1);
            assert_eq!(filled.refusals[0].reason, reason);
        }
    }

    #[test]
    fn an_anchor_needs_two_billable_readings_of_one_register() {
        let d = day(date(2026, 6, 3));
        let a = MeterReading::measured(d.start(), dec!(1)).with_obis("1-0:1.8.1".parse().unwrap());
        let b = MeterReading::measured(d.end(), dec!(2)).with_obis("1-0:1.8.2".parse().unwrap());
        assert_eq!(
            fnn().anchor(a.clone(), b),
            Err(PolicyError::AnchorRegisters)
        );
        let mut c = a.clone();
        c.at = d.end();
        c.quality = QualityFlag::Faulty;
        assert_eq!(
            fnn().anchor(a, c),
            Err(PolicyError::AnchorNotBillable { at: d.end() })
        );
    }

    /// Same grid and span, another value, quality or scale.
    #[test]
    fn a_report_is_bound_to_the_values_it_judged() {
        let d = day(date(2026, 6, 3));
        let m = QualityFlag::Measured;
        let mut v = vec![Some((dec!(1), m)); 96];
        let report = validate(&series_q(d.start(), &v), &Rules::strom(d, NOW, None));
        let accepts = |v: &[Option<(Decimal, QualityFlag)>]| {
            substitute(&series_q(d.start(), v), &report, &policy()).is_ok()
        };
        v[7] = Some((dec!(1.00), m));
        assert!(accepts(&v), "1.00 is 1");
        v[7] = Some((dec!(2), m));
        assert!(!accepts(&v));
        v[7] = Some((dec!(1), QualityFlag::Estimated));
        assert!(!accepts(&v));
    }

    #[test]
    fn the_strom_chain_refuses_another_resolution() {
        let month = DayBoundary::Strom.month(2026, 6).unwrap();
        let ivs = month
            .intervals(Resolution::Day)
            .skip(1)
            .map(|p| {
                MeterInterval::new(p.start(), p.end(), dec!(10), QualityFlag::Measured).unwrap()
            })
            .collect();
        let s = Series::new(Resolution::Day, DayBoundary::Strom, ivs).unwrap();
        let report = validate(&s, &Rules::strom(month, NOW, None));
        assert_eq!(
            substitute(&s, &report, &fnn()),
            Err(SubstituteError::Resolution(Resolution::Day))
        );
        assert!(substitute(&s, &report, &policy()).is_ok());
    }

    #[test]
    fn an_empty_outage_is_refused() {
        let t = day(date(2026, 6, 3)).start();
        assert_eq!(
            fnn().outage(t, t),
            Err(PolicyError::EmptyPeriod { from: t, to: t })
        );
    }

    /// The MIG states no reason for Wärme or Wasser.
    #[test]
    fn no_reason_applies_to_heat_or_water() {
        for reason in SubstitutionReason::ALL {
            assert!(!reason.applies_to(Sparte::Waerme));
            assert!(!reason.applies_to(Sparte::Wasser));
            assert!(reason.applies_to(Sparte::Strom) || reason.applies_to(Sparte::Gas));
        }
    }
}
