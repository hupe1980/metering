//! German energy metering in Rust.
//!
//! Validate meter readings, settle electricity in quarter-hours and calculate billing
//! quantities on the German market calendar. Measured energy, volume and power use
//! [`Decimal`](rust_decimal::Decimal). Heating and hot-water cost shares use exact
//! [fractions](heat::heizkosten::CostShare). Rounding conventions live in [`precision`].
//!
//! Time is Europe/Berlin, on [`jiff`] — its `Timestamp`, `civil::Date` and
//! `SignedDuration`, with the zone compiled in.
//! A [`DayBoundary`] — `Strom` at 00:00, `Gas` at 06:00 — names days, months
//! and years as UTC [`Period`]s of their real length (23, 24 or 25 hours a
//! day), and [`Period::intervals`] tiles one into its slots. Interval data enters as
//! [`MeterInterval`]s, validated once into a [`Series`] — sorted, on one grid,
//! one channel — which the rest of the crate consumes.
//!
//! # Quick start
//!
//! **Aggregate a series** into the quantities a billing period is invoiced on:
//!
//! ```rust
//! use metering::prelude::*;
//!
//! let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
//! let slots = day
//!     .intervals(Resolution::QUARTER_HOUR)
//!     .map(|slot| MeterInterval::quarter_hour(slot.start(), dec!(1), QualityFlag::Measured))
//!     .collect::<Result<Vec<_>, _>>()?;
//! let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
//!
//! let period = aggregate(&series, day)?;
//! assert_eq!(period.arbeitsmenge, dec!(96));            // kWh
//! assert_eq!(period.spitzenleistung_kw, Some(dec!(4))); // 1 kWh in 15 min
//! assert_eq!(period.coverage.pct(), Some(dec!(100)));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! **Validate, then substitute** — a missing quarter-hour is an error finding,
//! and a gap of at most 7 is interpolated between validated measured values:
//!
//! ```rust
//! use metering::prelude::*;
//! use metering::vee::substitute::{Method, SubstitutionReason};
//! use metering::vee::validation::Grade;
//!
//! let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
//! let kwh = |i: i64| Decimal::new(200 + i, 3); // a ramp, 0.200 … 0.295 kWh
//! let slots = day
//!     .intervals(Resolution::QUARTER_HOUR)
//!     .zip(0..)
//!     .filter(|(_, i)| *i != 50) // one quarter-hour never arrived
//!     .map(|(slot, i)| MeterInterval::quarter_hour(slot.start(), kwh(i), QualityFlag::Measured))
//!     .collect::<Result<Vec<_>, _>>()?;
//! let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
//!
//! let rules = Rules::strom(day, "2026-07-01T00:00Z".parse()?, None);
//! let report = validate(&series, &rules);
//! assert_eq!(report.grade(), Grade::C);
//!
//! let policy = Policy::strom(Fristenkalender::default(), SubstitutionReason::CommunicationFailure);
//! let filled = substitute(&series, &report, &policy)?;
//! assert_eq!(filled.substitutes[0].method, Method::Interpolation);
//! assert_eq!(filled.substitutes[0].value, dec!(0.25)); // between 0.249 and 0.251
//! assert_eq!(validate(&filled.series, &rules).grade(), Grade::A);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! **The Gastag and gas conversion** — a gas day runs 06:00 to 06:00 local,
//! and a metered volume becomes kWh_Hs through Brennwert and Zustandszahl:
//!
//! ```rust
//! use metering::gas::conversion::gas_m3_to_kwh_hs;
//! use metering::prelude::*;
//!
//! let gastag = DayBoundary::Gas.day(date(2026, 1, 15)).unwrap();
//! assert_eq!(gastag.start().to_string(), "2026-01-15T05:00:00Z");
//! // The Gastag across the autumn change is 25 hours long.
//! assert_eq!(DayBoundary::Gas.day(date(2026, 10, 24)).unwrap().duration().as_hours(), 25);
//!
//! // 100 m³ × 11.2 kWh/m³ × 0.95
//! assert_eq!(gas_m3_to_kwh_hs(dec!(100), dec!(11.2), dec!(0.95)), Some(dec!(1064.000)));
//! ```
//!
//! # Features
//!
//! `serde` adds `Serialize`/`Deserialize` to the coded enums, identifiers,
//! inputs and most results; the covered types and
//! wire representation are under
//! [Design](https://hupe1980.github.io/metering/docs/design/#serde).
//!
//! # Modules
//!
//! | Group | Modules |
//! |---|---|
//! | Series, time, IDs | [`series`] (intervals, [`Series`], readings, resampling), [`time`] (calendar, holidays, resolution), [`ids`] (MaLo, MeLo, NeLo, LoBü, EIC, BDEW codes, OBIS with commodity, unit and direction) |
//! | VEE | [`vee`] — validation and grading, substitute values, Messtyp, Eichfrist |
//! | Billing | [`billing`] — aggregation, the capacity split from 2029, Zählzeiten, reactive energy, imbalance, losses, forecast |
//! | SLP | [`slp`] — `strom` (BDEW SLP), `gas` (SigLinDe) |
//! | Gas, heat | [`gas`] (DVGW G 685 conversion), [`heat`] (HeizkostenV quantities and exact cost fractions) |
//! | Grid | [`grid`] — § 14a EnWG, EN 50160, rollout |
//! | Allocation | [`allocation`] — UTILTS Berechnungsformel, § 42b building generation, § 42c multi-plant sharing, sessions |
//! | EEG | [`eeg`] — MiSpeL, EnFG § 46 |
//! | Cross-cutting | [`precision`] (every rounding), [`error`], [`prelude`] |
//!
//! Start with the [guides](https://hupe1980.github.io/metering); the
//! [design constraints](https://hupe1980.github.io/metering/docs/design/) and
//! [regulatory basis](https://hupe1980.github.io/metering/docs/regulatory-basis/)
//! are the reference for rules and sources.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod wire;

#[doc(hidden)]
pub mod decimal;

/// The decimal type used for metered quantities is available as `metering::rust_decimal::Decimal`.
pub use rust_decimal;

/// The wide unsigned integers behind an exact `CostShare`, available as
/// `metering::bnum::types::U1024`, so a consumer never matches this crate's
/// version of `bnum` by hand.
pub use bnum;

/// Instants in unit tests, written as RFC 3339.
#[cfg(test)]
pub(crate) mod test_support {
    /// `ts("2026-01-14T23:00Z")` — panics on a malformed literal.
    pub(crate) fn ts(rfc3339: &str) -> jiff::Timestamp {
        rfc3339.parse().expect("an RFC 3339 instant")
    }
}

pub mod allocation;
pub mod billing;
pub mod eeg;
pub mod error;
pub mod gas;
pub mod grid;
pub mod heat;
pub mod ids;
pub mod precision;
pub mod series;
pub mod slp;
pub mod time;
pub mod vee;

/// The date-time stack of the API, re-exported so a caller names the exact
/// version the crate was built with.
pub use jiff;

pub use error::ParseError;
pub use ids::obis::ObisCode;
pub use ids::{LokationsbuendelId, MaloId, MeloId, NeloId};
pub use series::Series;
pub use series::interval::{Direction, MeterInterval, QualityFlag, Sparte, Unit};
pub use time::calendar::{DayBoundary, Period};
pub use time::resolution::Resolution;

/// The common pipeline in one import: the core nouns, the entry points from
/// readings to a billing period, `Decimal` with its `dec!` literal, and the
/// `jiff` types the API speaks.
pub mod prelude {
    pub use crate::billing::aggregation::{BillingPeriod, aggregate};
    pub use crate::dec;
    pub use crate::series::reading::{LastgangConfig, MeterReading, to_lastgang};
    pub use crate::series::resample::resample;
    pub use crate::vee::substitute::{Filled, Fristenkalender, Policy, substitute};
    pub use crate::vee::validation::{Report, Rules, validate};
    pub use crate::{
        DayBoundary, Direction, LokationsbuendelId, MaloId, MeloId, MeterInterval, NeloId,
        ObisCode, ParseError, Period, QualityFlag, Resolution, Series, Sparte, Unit,
    };
    pub use jiff::civil::{Date, date};
    pub use jiff::{SignedDuration, Timestamp};
    pub use rust_decimal::Decimal;
}

/// The README and the guide pages, compiled as doctests: every `rust` block
/// published outside this crate's source builds and runs against the current
/// API. A block that is not meant to compile is fenced `text`.
#[cfg(doctest)]
mod published_prose {
    #[doc = include_str!("../README.md")]
    struct Readme;
    #[doc = include_str!("../site/content/_index.md")]
    struct SiteIndex;
    #[doc = include_str!("../site/content/docs/getting-started.md")]
    struct GettingStarted;
    #[doc = include_str!("../site/content/docs/time-and-calendar.md")]
    struct TimeAndCalendar;
    #[doc = include_str!("../site/content/docs/series-and-readings.md")]
    struct SeriesAndReadings;
    #[doc = include_str!("../site/content/docs/identifiers.md")]
    struct Identifiers;
    #[doc = include_str!("../site/content/docs/validation-and-substitution.md")]
    #[doc = include_str!("../site/content/docs/eichfrist.md")]
    struct ValidationAndSubstitution;
    #[doc = include_str!("../site/content/docs/billing-quantities.md")]
    struct BillingQuantities;
    #[doc = include_str!("../site/content/docs/gas-and-units.md")]
    struct GasAndUnits;
    #[doc = include_str!("../site/content/docs/heat.md")]
    struct Heat;
    #[doc = include_str!("../site/content/docs/grid.md")]
    struct Grid;
    #[doc = include_str!("../site/content/docs/power-quality.md")]
    struct PowerQuality;
    #[doc = include_str!("../site/content/docs/allocation.md")]
    struct Allocation;
    #[doc = include_str!("../site/content/docs/eeg.md")]
    struct Eeg;
    #[doc = include_str!("../site/content/docs/design.md")]
    struct Design;
}
