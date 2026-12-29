//! Plausibilisierung — the content rules a validated [`Series`] is checked
//! against, and the [`Report`] they produce.
//!
//! ## Rules
//!
//! | [`Rule`] | Severity | What it catches | Basis |
//! |---|---|---|---|
//! | `GAP` | error | a slot of the declared period with no value — head, tail or interior | MeteringCode 2006 A7.1.2.1/A7.1.2.2 |
//! | `NON_BILLABLE` | error | a value flagged `Faulty` or `Unknown` | A7.1.2.3 (status information) |
//! | `NEGATIVE` | error | a negative quantity on a MaKo channel | Codeliste OBIS 2.5c § 2.1 |
//! | `CAPACITY` | error | average power above the plant's capacity | A7.2 (Grenzleistung der Anlage) |
//! | `FUTURE` | blocking | a slot that has not ended at the caller's `now` | — |
//! | `LAENGSVERGLEICH` | blocking | Σ load curve ≠ register advance beyond a tolerance | A7.2 (Längsvergleich) |
//! | `OUTSIDE_PERIOD` | warning | data outside the declared period | — |
//! | `ZERO_RUN` | warning | a run of zeros at least as long as the configured duration | A7.2 (Prüfung auf Nullwerte) |
//! | `STALE` | warning | a non-zero value frozen for a window of slots | pvanalytics `stale_values_diff` |
//! | `SPIKE` | warning | a value far from its neighbours (Hampel, MAD floor) | A7.2 (relative Messwerte) |
//! | `SEASONAL` | warning | a value far from the same slot on comparable days | A7.2 (relative Messwerte) |
//!
//! [`substitute`](crate::vee::substitute::substitute) repairs the slots an
//! **error** covers, never a **blocking** finding. The [`Grade`] follows from
//! the findings: `A` none, `B` warnings only, `C` errors, `F` anything blocking.
//!
//! MeteringCode 2006 Anlage 7 (superseded by VDE-AR-N 4400) names the checks,
//! not their limits — A7.2 lists the *"Längsvergleich (Vergleich der
//! Lastgangsumme in einem Zeitraum mit der zugehörigen
//! Zählerstandsdifferenz)"*; the limits are [`Rules`] parameters with presets
//! per [`Sparte`], and the Längsvergleich takes [`Tolerance::MVP007`]. The
//! checks of the VDE FNN Hinweis are named by [`Plausibility`], which says the
//! rule that runs each.
//!
//! ```rust
//! use metering::prelude::*;
//! use metering::vee::validation::{Grade, Rule};
//!
//! let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
//! let slots = day
//!     .intervals(Resolution::QUARTER_HOUR)
//!     .enumerate()
//!     .filter(|(i, _)| *i != 40) // one quarter-hour never arrived
//!     .map(|(_, slot)| MeterInterval::quarter_hour(slot.start(), dec!(1.2), QualityFlag::Measured))
//!     .collect::<Result<Vec<_>, _>>()?;
//! let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
//!
//! let report = validate(&series, &Rules::strom(day, "2026-07-01T00:00Z".parse()?, None));
//! assert_eq!(report.grade(), Grade::C);
//! assert_eq!(report.by_rule(Rule::Gap).count(), 1);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use crate::dec;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::precision::{PERCENT_DP, PERCENT_STRATEGY};
use crate::series::Series;
use crate::series::interval::{MeterInterval, Sparte};
use crate::series::reading::MeterReading;
use crate::time::calendar::{DayKind, Period};
use crate::time::holiday::Bundesland;
use crate::vee::{Data, continues, hampel, is_actual, on_register, references, slots};

/// A content rule — see the [module table](self#rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Rule {
    /// A slot of the declared period with no value.
    Gap,
    /// A value whose quality flag is not billable.
    NonBillable,
    /// A negative quantity.
    Negative,
    /// Average power above the plant capacity.
    Capacity,
    /// A slot that had not ended at `now`.
    Future,
    /// Σ load curve against the register advance.
    Laengsvergleich,
    /// Data outside the declared period.
    OutsidePeriod,
    /// A run of zeros.
    ZeroRun,
    /// A frozen non-zero value.
    Stale,
    /// A value far from its neighbours.
    Spike,
    /// A value far from the same slot on comparable days.
    Seasonal,
}

impl Rule {
    /// Every rule, in declaration order.
    pub const ALL: [Self; 11] = [
        Self::Gap,
        Self::NonBillable,
        Self::Negative,
        Self::Capacity,
        Self::Future,
        Self::Laengsvergleich,
        Self::OutsidePeriod,
        Self::ZeroRun,
        Self::Stale,
        Self::Spike,
        Self::Seasonal,
    ];

    /// Stable code; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gap => "GAP",
            Self::NonBillable => "NON_BILLABLE",
            Self::Negative => "NEGATIVE",
            Self::Capacity => "CAPACITY",
            Self::Future => "FUTURE",
            Self::Laengsvergleich => "LAENGSVERGLEICH",
            Self::OutsidePeriod => "OUTSIDE_PERIOD",
            Self::ZeroRun => "ZERO_RUN",
            Self::Stale => "STALE",
            Self::Spike => "SPIKE",
            Self::Seasonal => "SEASONAL",
        }
    }

    /// How serious a finding of this rule is; fixed per rule.
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::Gap | Self::NonBillable | Self::Negative | Self::Capacity => Severity::Error,
            Self::Future | Self::Laengsvergleich => Severity::Blocking,
            Self::OutsidePeriod | Self::ZeroRun | Self::Stale | Self::Spike | Self::Seasonal => {
                Severity::Warning
            }
        }
    }
}

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Severity {
    /// Worth a look; the values stay billable.
    Warning,
    /// The slots it covers must not be billed as they are; a substitute repairs them.
    Error,
    /// Not repairable by a substitute: the series as a whole needs clarifying.
    Blocking,
}

impl Severity {
    /// Every severity, least to most serious.
    pub const ALL: [Self; 3] = [Self::Warning, Self::Error, Self::Blocking];

    /// Stable code; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Warning => "WARNING",
            Self::Error => "ERROR",
            Self::Blocking => "BLOCKING",
        }
    }
}

/// The verdict over a [`Report`] — a pure function of its findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Grade {
    /// No finding.
    A,
    /// Warnings only: bill it and note it.
    B,
    /// Errors a substitute can repair.
    C,
    /// A blocking finding.
    F,
}

impl Grade {
    /// Every grade, best first.
    pub const ALL: [Self; 4] = [Self::A, Self::B, Self::C, Self::F];

    /// Stable code; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::F => "F",
        }
    }

    /// The grade of a set of findings.
    #[must_use]
    pub fn of<'a>(findings: impl IntoIterator<Item = &'a Finding>) -> Self {
        match findings.into_iter().map(|f| f.rule.severity()).max() {
            None => Self::A,
            Some(Severity::Warning) => Self::B,
            Some(Severity::Error) => Self::C,
            Some(Severity::Blocking) => Self::F,
        }
    }
}

crate::ids::codes::string_codes! {
    Rule;
    Severity;
    Grade;
}

/// One finding, over the half-open span `[from, to)` it concerns.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct Finding {
    /// The rule that fired.
    pub rule: Rule,
    /// First instant concerned (UTC).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub from: Timestamp,
    /// End of the span concerned (UTC, exclusive).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub to: Timestamp,
    /// The observed quantity: the slot's value, or Σ load curve for
    /// `LAENGSVERGLEICH`.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub value: Option<Decimal>,
    /// What it was compared with: the median, the capacity in kW, the
    /// register advance, or the count of missing slots for `GAP`.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_option"))]
    pub reference: Option<Decimal>,
    /// A sentence for a human.
    pub message: String,
}

impl Finding {
    fn new(rule: Rule, from: Timestamp, to: Timestamp, message: String) -> Self {
        Self {
            rule,
            from,
            to,
            value: None,
            reference: None,
            message,
        }
    }

    fn data(mut self, value: Option<Decimal>, reference: Option<Decimal>) -> Self {
        self.value = value;
        self.reference = reference;
        self
    }

    /// The finding's severity — [`Rule::severity`].
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.rule.severity()
    }
}

/// How much of a period a series covers, both as durations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct Coverage {
    /// Time covered by intervals, clipped to the period.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::duration"))]
    pub covered: SignedDuration,
    /// The period's length.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::duration"))]
    pub expected: SignedDuration,
}

impl Coverage {
    /// Covered over expected, in percent, rounded to [`PERCENT_DP`]. `None` for an empty period.
    #[must_use]
    pub fn pct(&self) -> Option<Decimal> {
        let expected = self.expected.as_secs();
        if expected <= 0 {
            return None;
        }
        Some(
            (Decimal::from(self.covered.as_secs()) * Decimal::ONE_HUNDRED
                / Decimal::from(expected))
            .round_dp_with_strategy(PERCENT_DP, PERCENT_STRATEGY),
        )
    }

    /// `true` when every instant of the period is covered.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.covered == self.expected
    }
}

/// Each interval `include` accepts, clipped to `period` and summed (a [`Series`] has no overlaps).
pub(crate) fn coverage(
    series: &Series,
    period: &Period,
    include: impl Fn(&MeterInterval) -> bool,
) -> Coverage {
    let covered = series
        .iter()
        .filter(|iv| include(iv))
        .map(|iv| {
            let from = iv.from().max(period.start());
            let to = iv.to().min(period.end());
            (to - from).max(SignedDuration::ZERO)
        })
        .fold(SignedDuration::ZERO, |sum, d| sum + d);
    Coverage {
        covered,
        expected: period.duration(),
    }
}

/// What [`validate`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct Report {
    /// The period the series was declared to cover.
    pub period: Period,
    /// The findings, by start instant, then rule.
    pub findings: Vec<Finding>,
    /// The rules that ran; [`skipped`](Self::skipped) names the rest.
    pub evaluated: Vec<Rule>,
    /// Delivered intervals (any quality) against the period.
    pub coverage: Coverage,
    /// [`fingerprint`] of the validated series.
    pub(crate) fingerprint: String,
}

/// FNV-1a (64 bit) over the series' grid, channel and every slot's start,
/// value and quality, in hex. It tells an accidental mix-up of two series
/// apart; it is no defence against a forged one.
fn fingerprint(series: &Series) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            hash = (hash ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    let grid = format!(
        "{:?}|{:?}|{:?}",
        series.resolution(),
        series.boundary(),
        series.channel()
    );
    eat(grid.as_bytes());
    for iv in series {
        eat(&iv.from().as_nanosecond().to_le_bytes());
        // Normalised: 1.5 and 1.50 are one value.
        eat(&iv.value().normalize().serialize());
        eat(iv.quality().as_str().as_bytes());
    }
    format!("{hash:016x}")
}

impl Report {
    /// `true` when this report was produced for `series`.
    pub(crate) fn describes(&self, series: &Series) -> bool {
        self.fingerprint == fingerprint(series)
    }

    /// `A` none, `B` warnings only, `C` errors, `F` blocking — see [`Grade::of`].
    #[must_use]
    pub fn grade(&self) -> Grade {
        Grade::of(&self.findings)
    }

    /// The rules that did not run — switched off, or stopped by the data.
    #[must_use]
    pub fn skipped(&self) -> Vec<Rule> {
        Rule::ALL
            .into_iter()
            .filter(|r| !self.evaluated.contains(r))
            .collect()
    }

    /// The findings of one rule.
    pub fn by_rule(&self, rule: Rule) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(move |f| f.rule == rule)
    }

    /// The findings at or above `severity`.
    pub fn at_least(&self, severity: Severity) -> impl Iterator<Item = &Finding> {
        self.findings
            .iter()
            .filter(move |f| f.severity() >= severity)
    }

    /// `true` when nothing was found.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }
}

/// The rule set [`validate`] applies: a preset per [`Sparte`], the facts only
/// the caller knows, and setters per rule.
///
/// The facts are constructor arguments: the declared `period` (head and tail
/// gaps, coverage), `now` (this crate reads no clock) and the plant's
/// `capacity_kw` (`None` switches `CAPACITY` off, listed in [`Report::skipped`]).
///
/// | Preset | zero run | stale | spike half-window | Hampel `t` | MAD floor |
/// |---|---|---|---|---|---|
/// | Strom | 1 h | 6 values, exact | 12 | 6 | 0.01 |
/// | Gas | 48 h | off | 12 | 6 | 0.01 |
/// | Wärme, Wasser | 720 h | off | 12 | 6 | 0.05, 0.001 |
///
/// No source states these numbers; each is a setter. The floor is in channel units per slot.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    period: Period,
    now: Timestamp,
    capacity_kw: Option<Decimal>,
    negative: bool,
    zero_run: Option<SignedDuration>,
    stale: Option<(usize, Decimal)>,
    spike: Option<usize>,
    threshold: Decimal,
    floor: Decimal,
    seasonal: Option<(Bundesland, usize)>,
    laengsvergleich: Option<(MeterReading, MeterReading, Tolerance)>,
    history: Option<Series>,
}

impl Rules {
    /// The preset for `sparte`.
    #[must_use]
    pub fn new(
        sparte: Sparte,
        period: Period,
        now: Timestamp,
        capacity_kw: Option<Decimal>,
    ) -> Self {
        let (zero_hours, stale, floor) = match sparte {
            Sparte::Strom => (1, Some((6, Decimal::ZERO)), dec!(0.01)),
            Sparte::Gas => (48, None, dec!(0.01)),
            Sparte::Waerme => (720, None, dec!(0.05)),
            Sparte::Wasser => (720, None, dec!(0.001)),
        };
        Self {
            period,
            now,
            capacity_kw,
            negative: true,
            zero_run: Some(SignedDuration::from_hours(zero_hours)),
            stale,
            spike: Some(12),
            threshold: dec!(6),
            floor,
            seasonal: None,
            laengsvergleich: None,
            history: None,
        }
    }

    /// The electricity preset.
    #[must_use]
    pub fn strom(period: Period, now: Timestamp, capacity_kw: Option<Decimal>) -> Self {
        Self::new(Sparte::Strom, period, now, capacity_kw)
    }

    /// The gas preset.
    #[must_use]
    pub fn gas(period: Period, now: Timestamp, capacity_kw: Option<Decimal>) -> Self {
        Self::new(Sparte::Gas, period, now, capacity_kw)
    }

    /// The declared period.
    #[must_use]
    pub const fn period(&self) -> Period {
        self.period
    }

    /// Accept negative values — a Korrekturenergiemenge or a derived signed
    /// series (Codeliste OBIS 2.5c § 2.1 allows them only there).
    #[must_use]
    pub const fn without_negative(mut self) -> Self {
        self.negative = false;
        self
    }

    /// Report zero runs at least `min` long.
    #[must_use]
    pub const fn zero_run(mut self, min: SignedDuration) -> Self {
        self.zero_run = Some(min);
        self
    }

    /// Do not report zero runs.
    #[must_use]
    pub const fn without_zero_run(mut self) -> Self {
        self.zero_run = None;
        self
    }

    /// Report a non-zero value repeated for at least `window` adjacent slots, each
    /// within absolute `tolerance` of the first (pvanalytics `stale_values_diff`).
    #[must_use]
    pub const fn stale(mut self, window: usize, tolerance: Decimal) -> Self {
        self.stale = Some((window, tolerance));
        self
    }

    /// Do not report stale values.
    #[must_use]
    pub const fn without_stale(mut self) -> Self {
        self.stale = None;
        self
    }

    /// Judge each value against `half_window` neighbours either side.
    #[must_use]
    pub const fn spike(mut self, half_window: usize) -> Self {
        self.spike = Some(half_window);
        self
    }

    /// Do not report spikes.
    #[must_use]
    pub const fn without_spike(mut self) -> Self {
        self.spike = None;
        self
    }

    /// The Hampel threshold `t`, in robust sigma, for `SPIKE` and `SEASONAL`.
    #[must_use]
    pub const fn threshold(mut self, t: Decimal) -> Self {
        self.threshold = t;
        self
    }

    /// The floor on the robust sigma, in channel units per slot.
    #[must_use]
    pub const fn floor(mut self, floor: Decimal) -> Self {
        self.floor = floor;
        self
    }

    /// Compare each value with the same slot on the previous `days` days of the same
    /// day class in `land` (holidays count as Sundays); needs that much history.
    #[must_use]
    pub const fn seasonal(mut self, land: Bundesland, days: usize) -> Self {
        self.seasonal = Some((land, days));
        self
    }

    /// Prior data for `SEASONAL`; never itself validated. The rule is
    /// [skipped](Report::skipped) when it has another resolution, day boundary
    /// or channel than the series.
    #[must_use]
    pub fn history(mut self, prior: Series) -> Self {
        self.history = Some(prior);
        self
    }

    /// The Längsvergleich (MeteringCode 2006 A7.2): Σ load curve over
    /// `[start.at, end.at)` against `end.value − start.value`, within
    /// `tolerance` — [`Tolerance::MVP007`] for a month of a low-voltage iMS,
    /// or a share of the advance the caller picks. It is
    /// [skipped](Report::skipped) when the readings carry different OBIS
    /// codes or one of a register the series does not count with, when one is not billable, or when a slot between them is missing
    /// or not billable.
    #[must_use]
    pub fn laengsvergleich(
        mut self,
        start: MeterReading,
        end: MeterReading,
        tolerance: Tolerance,
    ) -> Self {
        self.laengsvergleich = Some((start, end, tolerance));
        self
    }
}

/// How far the Längsvergleich lets the load curve and the register advance differ.
///
/// ```rust
/// use metering::dec;
/// use metering::vee::validation::Tolerance;
///
/// assert_eq!(Tolerance::MVP007, Tolerance::Absolute(dec!(1.49)));
/// assert_eq!(Tolerance::Relative(dec!(0.007)).to_string(), "0.007 of the advance");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Tolerance {
    /// A share of the advance: `0.007` is 0,7 %. Elexon BSCP502 Appendix 4.1.5:
    /// the *"recommended maximum levels are ±0.7% where the check is carried
    /// out on a weekly basis and ±5% where the check is carried out on a daily
    /// basis"*.
    Relative(Decimal),
    /// An amount in the series' unit.
    Absolute(Decimal),
}

impl Tolerance {
    /// `MVP007` of the VDE FNN Hinweis for the Messwertverarbeiter: *"Maximal
    /// 1,49 kWh Differenz bei einem Längsvergleich über einen Zeitraum von 1
    /// Monat"* — low voltage, an iMS, values in kWh. The Hinweis derives it from
    /// three decimal places: *"0,0005 kWh * (96 Werte pro Tag * 31 Tage + 4
    /// Werte) = 1,49 kWh"*.
    pub const MVP007: Self = Self::Absolute(dec!(1.49));
}

impl std::fmt::Display for Tolerance {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Relative(share) => write!(f, "{share} of the advance"),
            Self::Absolute(amount) => write!(f, "{amount}"),
        }
    }
}

/// A plausibility check of the VDE FNN Hinweis for the Messwertverarbeiter
/// (V1.0, December 2026): every `MVP` id, so a stored result can name the check.
///
/// [`rule`](Self::rule) is the [`Rule`] that runs it, where one does. The
/// others need an input [`validate`] does not take — a device state with its
/// removal or Sperrzählerstand (`MVP002`–`MVP005`), a Korrekturenergiemenge
/// (`MVP006`), the readings of both Messstellenbetreiber at a change
/// (`MVP010`) — or have no limit yet: `MVP008` and `MVP009`, *"wird eine
/// maximale Abweichung nach Einführung von iRLM ergänzt"*. A negative
/// difference the Messwertverarbeiter forms (`MVP011`) is what
/// [`to_lastgang`](crate::series::reading::to_lastgang) refuses as a
/// backwards register.
///
/// ```rust
/// use metering::vee::validation::{Plausibility, Rule};
///
/// let check: Plausibility = "MVP007".parse()?;
/// assert_eq!(check.rule(), Some(Rule::Laengsvergleich));
/// assert_eq!(check.clause(), "Kap. 2.3.1.1");
/// assert_eq!(Plausibility::LaengsvergleichMs.rule(), None);
/// # Ok::<(), metering::error::ParseError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Plausibility {
    /// `MVP001` — every expected value arrived from the Messstellenbetreiber.
    Complete,
    /// `MVP002` — a stillgelegt device's Lastgang holds only zeros.
    LoadDecommissioned,
    /// `MVP003` — a gesperrt device's Lastgang holds only zeros.
    LoadBlocked,
    /// `MVP004` — after a stillgelegt device's removal, every reading equals the removal reading.
    ReadingDecommissioned,
    /// `MVP005` — a gesperrt device's Entsperrzählerstand equals its Sperrzählerstand.
    ReadingBlocked,
    /// `MVP006` — a Korrekturenergiemenge is not zero.
    CorrectionEnergy,
    /// `MVP007` — the Längsvergleich, low voltage: at most 1,49 kWh a month ([`Tolerance::MVP007`]).
    LaengsvergleichNs,
    /// `MVP008` — the Längsvergleich, medium voltage: limit announced, not stated.
    LaengsvergleichMs,
    /// `MVP009` — the Längsvergleich, high and extra-high voltage: limit announced, not stated.
    LaengsvergleichHs,
    /// `MVP010` — at a change of Messstellenbetreiber, the old end and the new start reading agree.
    MsbChange,
    /// `MVP011` — a difference the Messwertverarbeiter forms is not negative.
    NegativeEnergy,
}

impl Plausibility {
    /// Every check, in the order of the Hinweis.
    pub const ALL: [Self; 11] = [
        Self::Complete,
        Self::LoadDecommissioned,
        Self::LoadBlocked,
        Self::ReadingDecommissioned,
        Self::ReadingBlocked,
        Self::CorrectionEnergy,
        Self::LaengsvergleichNs,
        Self::LaengsvergleichMs,
        Self::LaengsvergleichHs,
        Self::MsbChange,
        Self::NegativeEnergy,
    ];

    /// The `MVP` id; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "MVP001",
            Self::LoadDecommissioned => "MVP002",
            Self::LoadBlocked => "MVP003",
            Self::ReadingDecommissioned => "MVP004",
            Self::ReadingBlocked => "MVP005",
            Self::CorrectionEnergy => "MVP006",
            Self::LaengsvergleichNs => "MVP007",
            Self::LaengsvergleichMs => "MVP008",
            Self::LaengsvergleichHs => "MVP009",
            Self::MsbChange => "MVP010",
            Self::NegativeEnergy => "MVP011",
        }
    }

    /// The chapter of the Hinweis that states it.
    #[must_use]
    pub const fn clause(self) -> &'static str {
        match self {
            Self::Complete => "Kap. 2.2.1",
            Self::NegativeEnergy => "Kap. 2.3.2.1",
            _ => "Kap. 2.3.1.1",
        }
    }

    /// The [`Rule`] of [`validate`] that runs this check: `GAP` for `MVP001`
    /// (a slot of the declared period without a value), `LAENGSVERGLEICH` for
    /// `MVP007` with [`Tolerance::MVP007`]; `None` for the rest.
    #[must_use]
    pub const fn rule(self) -> Option<Rule> {
        match self {
            Self::Complete => Some(Rule::Gap),
            Self::LaengsvergleichNs => Some(Rule::Laengsvergleich),
            _ => None,
        }
    }
}

crate::ids::codes::string_codes! {
    Plausibility;
}

/// Check `series` against `rules`.
///
/// Runs are of adjacent intervals (`next.from == previous.to`), so a gap ends every run.
#[must_use]
pub fn validate(series: &Series, rules: &Rules) -> Report {
    let mut findings = Vec::new();
    let mut evaluated = vec![
        Rule::Gap,
        Rule::NonBillable,
        Rule::Future,
        Rule::OutsidePeriod,
    ];
    gaps(series, rules, &mut findings);
    per_interval(series, rules, &mut findings, &mut evaluated);
    if let Some(min) = rules.zero_run {
        evaluated.push(Rule::ZeroRun);
        runs(
            series,
            |a, _| a.is_zero(),
            |len, d| d >= min && len > 0,
            Rule::ZeroRun,
            &mut findings,
        );
    }
    if let Some((window, tol)) = rules.stale {
        evaluated.push(Rule::Stale);
        runs(
            series,
            |v, anchor| !v.is_zero() && v.checked_sub(anchor).is_some_and(|d| d.abs() <= tol),
            |len, _| len >= window.max(2),
            Rule::Stale,
            &mut findings,
        );
    }
    if spikes(series, rules, &mut findings) {
        evaluated.push(Rule::Spike);
    }
    if seasonal(series, rules, &mut findings) {
        evaluated.push(Rule::Seasonal);
    }
    if laengsvergleich(series, rules, &mut findings) {
        evaluated.push(Rule::Laengsvergleich);
    }
    findings.sort_by_key(|f| (f.from, f.rule));
    evaluated.sort_unstable();
    Report {
        period: rules.period,
        findings,
        evaluated,
        coverage: coverage(series, &rules.period, |_| true),
        fingerprint: fingerprint(series),
    }
}

/// `GAP`: every elapsed slot of the period with no interval, as maximal runs.
/// A slot ending after `now` is not missing yet; [`Report::coverage`] shows it.
fn gaps(series: &Series, rules: &Rules, out: &mut Vec<Finding>) {
    let p = rules.period;
    let mut run: Option<(Timestamp, Timestamp, u32)> = None;
    let mut close = |run: Option<(Timestamp, Timestamp, u32)>| {
        if let Some((from, to, n)) = run {
            out.push(
                Finding::new(Rule::Gap, from, to, gap_message(series, from, to, n))
                    .data(None, Some(Decimal::from(n))),
            );
        }
    };
    for slot in slots(series.boundary(), series.resolution(), p.start(), p.end())
        .take_while(|slot| slot.end() <= rules.now)
    {
        if series.get(slot.start()).is_some() {
            close(run.take());
        } else {
            run = Some(match run {
                Some((from, _, n)) => (from, slot.end(), n + 1),
                None => (slot.start(), slot.end(), 1),
            });
        }
    }
    close(run);
}

fn gap_message(series: &Series, from: Timestamp, to: Timestamp, n: u32) -> String {
    let span = series.span();
    let place = match span {
        None => "the series is empty",
        Some((first, _)) if to <= first => "before the first value",
        Some((_, last)) if from >= last => "after the last value",
        Some(_) => "between two values",
    };
    // The fall-back day repeats local 02:00–03:00: [t − 1 h, t + 1 h) in UTC.
    let boundary = series.boundary();
    let mut dst = String::new();
    let (Some(mut day), Some(last)) = (
        boundary.day_of(from),
        boundary.day_of(to - SignedDuration::from_nanos(1)),
    ) else {
        return format!("{n} slot(s) missing from {from} to {to}, {place}");
    };
    while day <= last {
        if let Some(period) = boundary.day(day)
            && period.kind() == DayKind::LongDay
            && let Some(t) = period.transition()
            && from < t + SignedDuration::from_hours(1)
            && to > t - SignedDuration::from_hours(1)
        {
            dst = format!("; it includes the repeated hour 02:00–03:00 of {day}");
        }
        let Ok(next) = day.tomorrow() else { break };
        day = next;
    }
    format!("{n} slot(s) missing from {from} to {to}, {place}{dst}")
}

/// `NON_BILLABLE`, `FUTURE` and `OUTSIDE_PERIOD` as runs; `NEGATIVE` and
/// `CAPACITY` per slot, with the value.
fn per_interval(series: &Series, rules: &Rules, out: &mut Vec<Finding>, evaluated: &mut Vec<Rule>) {
    if rules.negative {
        evaluated.push(Rule::Negative);
    }
    let capacity = rules
        .capacity_kw
        .filter(|_| series.unit().is_none_or(|u| u.is_energy()));
    if capacity.is_some() {
        evaluated.push(Rule::Capacity);
    }
    let p = rules.period;
    let mut grouped: Vec<(Rule, Timestamp, Timestamp)> = Vec::new();
    let mut push = |rule: Rule, iv: &MeterInterval| {
        if let Some(group) = grouped.iter_mut().rev().find(|(r, ..)| *r == rule)
            && group.2 == iv.from()
        {
            group.2 = iv.to();
            return;
        }
        grouped.push((rule, iv.from(), iv.to()));
    };
    for iv in series {
        if !iv.quality().is_billable() {
            push(Rule::NonBillable, iv);
        }
        if iv.to() > rules.now {
            push(Rule::Future, iv);
        }
        if iv.from() < p.start() || iv.to() > p.end() {
            push(Rule::OutsidePeriod, iv);
        }
        if rules.negative && iv.value() < Decimal::ZERO {
            out.push(
                Finding::new(
                    Rule::Negative,
                    iv.from(),
                    iv.to(),
                    format!("negative quantity {} at {}", iv.value(), iv.from()),
                )
                .data(Some(iv.value()), None),
            );
        }
        if let Some(cap) = capacity
            && let Some(kw) = iv.demand_kw()
            && kw > cap
        {
            out.push(
                Finding::new(
                    Rule::Capacity,
                    iv.from(),
                    iv.to(),
                    format!(
                        "average power {kw} kW at {} exceeds the capacity {cap} kW",
                        iv.from()
                    ),
                )
                .data(Some(iv.value()), Some(cap)),
            );
        }
    }
    for (rule, from, to) in grouped {
        let message = match rule {
            Rule::NonBillable => format!("non-billable quality from {from} to {to}"),
            Rule::Future => format!("slots from {from} to {to} end after now ({})", rules.now),
            _ => format!("data from {from} to {to} lies outside the declared period"),
        };
        out.push(Finding::new(rule, from, to, message));
    }
}

/// Maximal runs of adjacent intervals whose value `member(value, first)`
/// accepts; a run that `report(len, duration)` accepts is one finding.
fn runs(
    series: &Series,
    member: impl Fn(Decimal, Decimal) -> bool,
    report: impl Fn(usize, SignedDuration) -> bool,
    rule: Rule,
    out: &mut Vec<Finding>,
) {
    let slots = series.as_slice();
    let mut start = 0;
    while let Some(head) = slots.get(start) {
        let first = head.value();
        let mut end = start;
        while let Some(iv) = slots.get(end)
            && member(iv.value(), first)
            && (end == start || slots[end - 1].to() == iv.from())
        {
            end += 1;
        }
        if end == start {
            start += 1;
            continue;
        }
        let (from, to) = (head.from(), slots[end - 1].to());
        if report(end - start, to - from) {
            let what = if rule == Rule::ZeroRun {
                "zero"
            } else {
                "an unchanged value"
            };
            out.push(
                Finding::new(
                    rule,
                    from,
                    to,
                    format!(
                        "{} adjacent slots of {what} from {from} to {to}",
                        end - start
                    ),
                )
                .data(Some(first), None),
            );
            start = end;
            continue;
        }
        // Too short from here: a later slot the breaking value agrees with may
        // start a run that qualifies.
        start = match slots.get(end).filter(|iv| iv.from() == to) {
            Some(iv) => (start + 1..end)
                .find(|s| member(iv.value(), slots[*s].value()))
                .unwrap_or(end),
            None => end,
        };
    }
}

/// `SPIKE`: the Hampel test over `half_window` billable neighbours either side.
/// `false` when off or when the series is shorter than one window.
fn spikes(series: &Series, rules: &Rules, out: &mut Vec<Finding>) -> bool {
    let Some(k) = rules.spike.filter(|k| *k > 0) else {
        return false;
    };
    let billable: Vec<&MeterInterval> = series
        .iter()
        .filter(|iv| iv.quality().is_billable())
        .collect();
    if billable.len() <= k.saturating_mul(2) {
        return false;
    }
    let values: Vec<Decimal> = billable.iter().map(|iv| iv.value()).collect();
    for (i, iv) in billable.iter().enumerate() {
        let mut window =
            values[i.saturating_sub(k)..i.saturating_add(k + 1).min(values.len())].to_vec();
        if let Some(median) = hampel(iv.value(), &mut window, rules.threshold, rules.floor) {
            out.push(
                Finding::new(
                    Rule::Spike,
                    iv.from(),
                    iv.to(),
                    format!(
                        "{} at {} is far from its neighbours' median {median}",
                        iv.value(),
                        iv.from()
                    ),
                )
                .data(Some(iv.value()), Some(median)),
            );
        }
    }
    true
}

/// `SEASONAL`: the Hampel test against the same slot on comparable days.
/// `true` when at least one value had a full set of references.
fn seasonal(series: &Series, rules: &Rules, out: &mut Vec<Finding>) -> bool {
    let Some((land, days)) = rules.seasonal.filter(|(_, d)| *d > 0) else {
        return false;
    };
    if rules
        .history
        .as_ref()
        .is_some_and(|h| !continues(series, h))
    {
        return false;
    }
    let data = Data {
        series,
        prior: rules.history.as_ref(),
    };
    let mut ran = false;
    for iv in series.iter().filter(|iv| iv.quality().is_billable()) {
        let refs = references(&data, iv.from(), iv.from(), land, days, |r| {
            is_actual(r.quality())
        });
        if refs.len() < days {
            continue;
        }
        ran = true;
        let mut window: Vec<Decimal> = refs.iter().map(|(_, v)| *v).collect();
        if let Some(median) = hampel(iv.value(), &mut window, rules.threshold, rules.floor) {
            out.push(
                Finding::new(
                    Rule::Seasonal,
                    iv.from(),
                    iv.to(),
                    format!(
                        "{} at {} is far from the median {median} of the same slot on {days} comparable days",
                        iv.value(),
                        iv.from()
                    ),
                )
                .data(Some(iv.value()), Some(median)),
            );
        }
    }
    ran
}

/// `LAENGSVERGLEICH`. Evaluated only when every slot of the reading interval
/// is present and billable — a gap explains a shortfall and is its own finding —
/// and both readings are billable readings of the register the series counts with.
fn laengsvergleich(series: &Series, rules: &Rules, out: &mut Vec<Finding>) -> bool {
    let Some((start, end, tolerance)) = &rules.laengsvergleich else {
        return false;
    };
    let (from, to) = (start.at, end.at);
    // Two registers, or a reading without a billable quality, prove nothing.
    if to <= from
        || start.obis_code != end.obis_code
        || !start.quality.is_billable()
        || !end.quality.is_billable()
        || !on_register(series, [start, end])
    {
        return false;
    }
    let mut sum = Decimal::ZERO;
    let mut last_end = from;
    for slot in slots(series.boundary(), series.resolution(), from, to) {
        let Some(iv) = series.get(slot.start()) else {
            return false;
        };
        if slot.start() < from || !iv.quality().is_billable() {
            return false;
        }
        let Some(s) = sum.checked_add(iv.value()) else {
            return false;
        };
        sum = s;
        last_end = slot.end();
    }
    if last_end != to {
        return false;
    }
    let Some(advance) = end.value.checked_sub(start.value) else {
        return false;
    };
    let Some(deviation) = sum.checked_sub(advance).map(|d| d.abs()) else {
        return false;
    };
    let allowed = match *tolerance {
        Tolerance::Relative(share) => advance.abs().checked_mul(share),
        Tolerance::Absolute(amount) => Some(amount),
    };
    let Some(allowed) = allowed else {
        return false;
    };
    if deviation > allowed {
        out.push(
            Finding::new(
                Rule::Laengsvergleich,
                from,
                to,
                format!(
                    "the load curve sums to {sum} from {from} to {to}, the register advanced by \
                     {advance}; the tolerance is {tolerance}"
                ),
            )
            .data(Some(sum), Some(advance)),
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::interval::QualityFlag;
    use crate::test_support::ts;
    use crate::time::calendar::DayBoundary;
    use crate::time::resolution::Resolution;
    use jiff::civil::{Date, date};

    /// 2027-01-01T00:00Z.
    const NOW: Timestamp = Timestamp::constant(1_798_761_600, 0);

    #[test]
    fn now_is_new_year_2027() {
        assert_eq!(NOW, ts("2027-01-01T00:00Z"));
    }

    /// Coverage travels as ISO 8601 durations, exact to the nanosecond.
    #[cfg(feature = "serde")]
    #[test]
    fn coverage_travels_as_iso_8601_durations() {
        let c = Coverage {
            covered: SignedDuration::new(-90, -5),
            expected: SignedDuration::from_hours(23),
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(
            json,
            r#"{"covered":"-PT1M30.000000005S","expected":"PT23H"}"#
        );
        assert_eq!(serde_json::from_str::<Coverage>(&json).unwrap(), c);
        // A number is refused, not read as seconds.
        assert!(serde_json::from_str::<Coverage>(r#"{"covered":90,"expected":"PT1H"}"#).is_err());
    }

    fn day(d: Date) -> Period {
        DayBoundary::Strom.day(d).unwrap()
    }

    /// Quarter-hours from `start`; `None` is a missing slot.
    fn series(start: Timestamp, values: &[Option<Decimal>]) -> Series {
        let ivs = values
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let from = start + SignedDuration::from_mins(15 * i as i64);
                v.map(|v| MeterInterval::quarter_hour(from, v, QualityFlag::Measured).unwrap())
            })
            .collect();
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, ivs).unwrap()
    }

    fn noisy(n: usize) -> Vec<Option<Decimal>> {
        (0..n)
            .map(|i| Some(Decimal::from(10 + (i * 7) % 5)))
            .collect()
    }

    #[test]
    fn a_clean_series_grades_a_and_the_grade_follows_the_findings() {
        let d = day(date(2026, 6, 3));
        let report = validate(&series(d.start(), &noisy(96)), &Rules::strom(d, NOW, None));
        assert!(report.is_clean(), "{:?}", report.findings);
        assert_eq!(report.grade(), Grade::A);
        assert_eq!(Grade::of([]), Grade::A);
        assert_eq!(
            report.skipped(),
            vec![Rule::Capacity, Rule::Laengsvergleich, Rule::Seasonal]
        );
        assert_eq!(report.coverage.pct(), Some(dec!(100)));
    }

    #[test]
    fn head_tail_and_interior_gaps_are_one_finding_each() {
        let d = day(date(2026, 6, 3));
        let mut v = noisy(96);
        for i in [0, 1, 50, 95] {
            v[i] = None;
        }
        let report = validate(&series(d.start(), &v), &Rules::strom(d, NOW, None));
        let gaps: Vec<&Finding> = report.by_rule(Rule::Gap).collect();
        assert_eq!(gaps.len(), 3);
        assert!(gaps[0].message.contains("before the first"));
        assert!(gaps[1].message.contains("between"));
        assert!(gaps[2].message.contains("after the last"));
        assert_eq!(gaps[0].reference, Some(dec!(2)));
        assert_eq!(report.grade(), Grade::C);
        assert_eq!(report.coverage.pct(), Some(dec!(95.83)));
    }

    #[test]
    fn a_gap_in_the_repeated_hour_says_so() {
        let d = day(date(2026, 10, 25));
        let mut v = noisy(100);
        v[12] = None; // 01:00 UTC = the second 02:00 local
        let report = validate(&series(d.start(), &v), &Rules::strom(d, NOW, None));
        let gap = report.by_rule(Rule::Gap).next().unwrap();
        assert!(gap.message.contains("repeated hour"), "{}", gap.message);
        v[12] = Some(dec!(1));
        v[60] = None;
        let report = validate(&series(d.start(), &v), &Rules::strom(d, NOW, None));
        assert!(
            !report
                .by_rule(Rule::Gap)
                .next()
                .unwrap()
                .message
                .contains("repeated")
        );
    }

    #[test]
    fn coverage_is_clipped_to_the_declared_period() {
        let d = day(date(2026, 6, 3));
        let report = validate(&series(d.start(), &noisy(200)), &Rules::strom(d, NOW, None));
        assert!(report.coverage.is_complete());
        assert_eq!(report.coverage.pct(), Some(dec!(100)));
        assert_eq!(report.by_rule(Rule::OutsidePeriod).count(), 1);
        assert_eq!(report.grade(), Grade::B);
    }

    #[test]
    fn a_gap_ends_a_zero_run() {
        let d = day(date(2026, 6, 3));
        let z = Some(Decimal::ZERO);
        let mut v = noisy(96);
        v[10..13].copy_from_slice(&[z, z, z]);
        v[13] = None;
        v[14..17].copy_from_slice(&[z, z, z]);
        let rules = Rules::strom(d, NOW, None).without_spike();
        assert_eq!(
            validate(&series(d.start(), &v), &rules)
                .by_rule(Rule::ZeroRun)
                .count(),
            0
        );
        v[13] = z;
        let report = validate(&series(d.start(), &v), &rules);
        let run = report.by_rule(Rule::ZeroRun).next().unwrap();
        assert_eq!(run.to - run.from, SignedDuration::from_mins(105));
    }

    #[test]
    fn a_frozen_non_zero_value_is_stale_and_zeros_are_not() {
        let d = day(date(2026, 6, 3));
        let mut v = noisy(96);
        for slot in v.iter_mut().take(26).skip(20) {
            *slot = Some(dec!(3.3));
        }
        let rules = Rules::strom(d, NOW, None).without_spike();
        let report = validate(&series(d.start(), &v), &rules);
        assert_eq!(report.by_rule(Rule::Stale).count(), 1);
        v[25] = Some(dec!(3.4));
        let report = validate(&series(d.start(), &v), &rules);
        assert_eq!(report.by_rule(Rule::Stale).count(), 0);
        let zeros = vec![Some(Decimal::ZERO); 96];
        assert_eq!(
            validate(&series(d.start(), &zeros), &rules)
                .by_rule(Rule::Stale)
                .count(),
            0
        );
    }

    #[test]
    fn spikes_use_a_mad_floor_that_is_positive_for_strom() {
        let d = day(date(2026, 6, 3));
        let mut v = vec![Some(dec!(1)); 96];
        v[40] = Some(dec!(1.001));
        let rules = Rules::strom(d, NOW, None).without_stale();
        assert_eq!(
            validate(&series(d.start(), &v), &rules)
                .by_rule(Rule::Spike)
                .count(),
            0
        );
        let bare = rules.clone().floor(Decimal::ZERO);
        assert_eq!(
            validate(&series(d.start(), &v), &bare)
                .by_rule(Rule::Spike)
                .count(),
            1
        );
        v[40] = Some(dec!(9));
        let report = validate(&series(d.start(), &v), &rules);
        let spike = report.by_rule(Rule::Spike).next().unwrap();
        assert_eq!(
            (spike.value, spike.reference),
            (Some(dec!(9)), Some(dec!(1)))
        );
        // Too short for one window: not evaluated, and the report says so.
        let short = validate(&series(d.start(), &v[..20]), &rules);
        assert!(short.skipped().contains(&Rule::Spike));
    }

    #[test]
    fn an_alternating_two_level_load_is_not_a_spike_but_a_tenfold_value_is() {
        let d = day(date(2026, 6, 3));
        let mut v: Vec<Option<Decimal>> = (0..96)
            .map(|i| Some(if i % 2 == 0 { dec!(1) } else { dec!(2) }))
            .collect();
        let rules = Rules::strom(d, NOW, None).without_stale();
        assert_eq!(
            validate(&series(d.start(), &v), &rules)
                .by_rule(Rule::Spike)
                .count(),
            0
        );
        v[41] = Some(dec!(20));
        let report = validate(&series(d.start(), &v), &rules);
        let spikes: Vec<_> = report.by_rule(Rule::Spike).collect();
        assert_eq!(spikes.len(), 1, "{spikes:?}");
        assert_eq!(spikes[0].value, Some(dec!(20)));
    }

    #[test]
    fn seasonal_compares_with_the_same_slot_on_comparable_days() {
        let start = day(date(2026, 6, 1)).start();
        let target = day(date(2026, 6, 24));
        let days = (target.start() - start).as_hours() as usize / 24;
        let mut v = vec![Some(dec!(2)); 96 * (days + 1) - 4];
        let i = 96 * days + 40;
        v[i] = Some(dec!(9));
        let rules = Rules::strom(target, NOW, None)
            .without_spike()
            .without_stale()
            .seasonal(Bundesland::Be, 4);
        let all = series(start, &v);
        let tail = Series::new(
            Resolution::QUARTER_HOUR,
            DayBoundary::Strom,
            all.iter()
                .filter(|iv| target.contains(iv.from()))
                .cloned()
                .collect(),
        )
        .unwrap();
        let history = Series::new(
            Resolution::QUARTER_HOUR,
            DayBoundary::Strom,
            all.iter()
                .filter(|iv| iv.from() < target.start())
                .cloned()
                .collect(),
        )
        .unwrap();
        let report = validate(&tail, &rules.clone().history(history));
        let f: Vec<_> = report.by_rule(Rule::Seasonal).collect();
        assert_eq!(f.len(), 1, "{f:?}");
        assert_eq!(f[0].reference, Some(dec!(2)));
        assert!(validate(&tail, &rules).skipped().contains(&Rule::Seasonal));
    }

    #[test]
    fn rejected_values_are_errors_and_the_future_blocks() {
        let d = day(date(2026, 6, 3));
        let mut v = noisy(96);
        v[3] = Some(dec!(-1));
        v[7] = Some(dec!(40)); // 160 kW
        let mut s = series(d.start(), &v).into_intervals();
        s[9] = s[9].clone().with_quality(QualityFlag::Faulty);
        let s = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, s).unwrap();
        let rules = Rules::strom(d, NOW, Some(dec!(100))).without_spike();
        let report = validate(&s, &rules);
        assert_eq!(report.by_rule(Rule::Negative).count(), 1);
        assert_eq!(
            report.by_rule(Rule::Capacity).next().unwrap().reference,
            Some(dec!(100))
        );
        assert_eq!(report.by_rule(Rule::NonBillable).count(), 1);
        assert_eq!(report.grade(), Grade::C);
        assert!(report.evaluated.contains(&Rule::Capacity));

        let early = Rules::strom(d, d.start() + SignedDuration::from_hours(12), None);
        let report = validate(&s, &early);
        let future = report.by_rule(Rule::Future).next().unwrap();
        assert_eq!(
            (future.from, future.to),
            (d.start() + SignedDuration::from_hours(12), d.end())
        );
        assert_eq!(report.grade(), Grade::F);
    }

    #[test]
    fn the_laengsvergleich_compares_the_sum_with_the_register_advance() {
        let d = day(date(2026, 6, 3));
        let s = series(d.start(), &vec![Some(dec!(0.25)); 96]);
        let reading = |at, v| MeterReading::measured(at, v);
        let check = |advance: Decimal| {
            let rules = Rules::strom(d, NOW, None).laengsvergleich(
                reading(d.start(), dec!(1000)),
                reading(d.end(), dec!(1000) + advance),
                Tolerance::Relative(dec!(0.007)),
            );
            validate(&s, &rules)
        };
        // 24 against 24.1 is 0.41 % — inside a 0.7 % tolerance.
        assert!(
            check(dec!(24.1))
                .by_rule(Rule::Laengsvergleich)
                .next()
                .is_none()
        );
        let off = check(dec!(25));
        let f = off.by_rule(Rule::Laengsvergleich).next().unwrap();
        assert_eq!((f.value, f.reference), (Some(dec!(24.00)), Some(dec!(25))));
        assert_eq!(off.grade(), Grade::F);
        // A gap inside the interval explains a shortfall: not evaluated.
        let mut v = vec![Some(dec!(0.25)); 96];
        v[5] = None;
        let rules = Rules::strom(d, NOW, None).laengsvergleich(
            reading(d.start(), dec!(0)),
            reading(d.end(), dec!(24)),
            Tolerance::Relative(dec!(0.007)),
        );
        assert!(
            validate(&series(d.start(), &v), &rules)
                .skipped()
                .contains(&Rule::Laengsvergleich)
        );
    }

    #[test]
    fn mvp007_allows_1_49_kwh_over_a_month() {
        let october = DayBoundary::Strom.month(2026, 10).unwrap();
        let slots = october.intervals(Resolution::QUARTER_HOUR).count();
        assert_eq!(slots, 96 * 31 + 4);
        let s = series(october.start(), &vec![Some(dec!(0.1)); slots]);
        let sum = dec!(0.1) * Decimal::from(slots);
        let reading = |at, v| MeterReading::measured(at, v);
        let check = |off: Decimal| {
            let rules = Rules::strom(october, NOW, None)
                .without_stale()
                .laengsvergleich(
                    reading(october.start(), dec!(0)),
                    reading(october.end(), sum + off),
                    Tolerance::MVP007,
                );
            validate(&s, &rules).by_rule(Rule::Laengsvergleich).count()
        };
        assert_eq!(check(dec!(1.49)), 0);
        assert_eq!(check(dec!(-1.49)), 0);
        assert_eq!(check(dec!(1.50)), 1);
    }

    /// A slot that ends after `now` is not missing yet; coverage still shows it.
    #[test]
    fn a_slot_still_to_come_is_no_gap() {
        let d = day(date(2026, 6, 3));
        let s = series(d.start(), &noisy(48));
        let noon = d.start() + SignedDuration::from_hours(12);
        let report = validate(&s, &Rules::strom(d, noon, None));
        assert!(report.is_clean(), "{:?}", report.findings);
        assert!(!report.coverage.is_complete());
        let later = noon + SignedDuration::from_mins(29);
        let gap = validate(&s, &Rules::strom(d, later, None));
        assert_eq!(
            gap.by_rule(Rule::Gap).next().unwrap().reference,
            Some(dec!(1))
        );
    }

    /// The Längsvergleich needs two billable readings of one register.
    #[test]
    fn a_laengsvergleich_over_two_registers_does_not_run() {
        let d = day(date(2026, 6, 3));
        let s = series(d.start(), &noisy(96));
        let ht = MeterReading::measured(d.start(), dec!(0)).with_obis("1-0:1.8.1".parse().unwrap());
        let nt = MeterReading::measured(d.end(), dec!(5)).with_obis("1-0:1.8.2".parse().unwrap());
        let mut faulty = ht.clone();
        faulty.at = d.end();
        faulty.quality = QualityFlag::Faulty;
        let mut end = ht.clone();
        end.at = d.end();
        let ran = |a: &MeterReading, b: &MeterReading| {
            let rules =
                Rules::strom(d, NOW, None).laengsvergleich(a.clone(), b.clone(), Tolerance::MVP007);
            !validate(&s, &rules)
                .skipped()
                .contains(&Rule::Laengsvergleich)
        };
        assert!(ran(&ht, &end));
        assert!(!ran(&ht, &nt));
        assert!(!ran(&ht, &faulty));
        assert!(!ran(&faulty, &end));
    }
}
