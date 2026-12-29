//! The VDE FNN Hinweis for the Messwertverarbeiter: its procedure ids and the Lastgang chain — see [`Procedure`].

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

use super::{Filler, Method, RefusalReason};
use crate::precision::{SUBSTITUTE_DP, SUBSTITUTE_SHARE_STRATEGY, SUBSTITUTE_STRATEGY};
use crate::series::interval::Direction;
use crate::time::calendar::Period;

/// The longest Ermittlungszeitraum of the daily average: *"max. 366 Tage"*.
const WINDOW_DAYS: i64 = 366;

/// Seconds of one slot of the chain.
const QUARTER_SECS: i64 = 900;

/// Prio 5.2 needs more than this many complete days; Prio 5.3 takes the rest.
const MIN_DAYS: usize = 7;

/// How far Prio 5.2 walks weekly for a Lastgang shape: *"bis zu 4 Wochen"*.
const WEEKS: i64 = 4;

/// A procedure of the VDE FNN Hinweis *Regelwerk zur Plausibilisierung,
/// Ersatzwertbildung und Berechnung durch den Messwertverarbeiter (MV)*, V1.0,
/// December 2026: every `MVE` id it introduces as *"marktkommunikationstaugliche
/// IDs zur Identifikation der Verfahren"*.
///
/// The Hinweis supplements VDE-AR-N 4400 and binds the Messwertverarbeiter:
/// *"Das vorliegende VDE FNN-Hinweis-Dokument ergänzt die Anwendungsregel
/// VDE-AR-N 4400 (Metering Code). Die Vorgaben sind von der Marktrolle
/// Messwertverarbeiter (MV) umzusetzen."*
///
/// **The Lastgang chain** (Kap. 3.2.3, [`Policy::strom`](super::Policy::strom))
/// fills slots; each [`Substitute`](super::Substitute) carries the id:
///
/// | Prio | Kap. | Procedure | When |
/// |---|---|---|---|
/// | 1 | 3.2.3.1 | `MVE001`, `MVE002` | the caller states the device stillgelegt or gesperrt: zero |
/// | 3 | 3.2.3.3 | `MVE004`–`MVE007` | two register readings around the gap: the rest energy over the weekday shape, or evenly |
/// | 4 | 3.2.3.4 | `MVE008` | *"Lücken von maximal 7 aufeinanderfolgend fehlenden Werten eines Lastgangs"*: linear interpolation |
/// | 5.1 | 3.2.3.5 | `MVE009`–`MVE012` | one whole missing day: the previous or next day (Einspeisegang), the same weekday a week before or after (Lastgang) |
/// | 5.2 | 3.2.3.5 | `MVE013`, `MVE014` | more than 7 missing values and more than 7 days of history: the daily average, shaped and scaled |
/// | 5.3 | 3.2.3.5 | `MVE015` | otherwise, with an annual forecast: spread evenly |
/// | — | 3.2.6 | `MVE031` | *"Ist keines der vorherigen Verfahren … anwendbar, ist ein Nullwert"* |
///
/// **The Zählerstand chain** (Kap. 3.2.4, [`substitute_readings`](super::substitute_readings))
/// forms missing register readings, `MVE016`–`MVE029` and the Null-Differenz
/// `MVE031`; [`ReadingPolicy`](super::ReadingPolicy) has the table.
///
/// **Named, not formed.** `MVE003` and `MVE018` relabel a provisional value
/// the caller holds once its deadline expired. `MVE030` (the Pauschalanlage's
/// Korrekturenergiemenge), `MVE032` (the highest Leistungswert) and
/// `MVE033`–`MVE040` (a negative energy, a missing formula, parameter or datum:
/// Kap. 4 and 5) are calculations over the Messwertverarbeiter's formulas,
/// which this crate does not hold. They are here so a value another system
/// formed can be read and written.
///
/// Where the Hinweis is silent or ambiguous, the crate's readings are listed in
/// the [validation and substitution guide](https://hupe1980.github.io/metering/docs/validation-and-substitution/#strom-the-vde-fnn-chain).
///
/// ```rust
/// use metering::vee::substitute::{Method, Procedure};
///
/// let p: Procedure = "MVE008".parse()?;
/// assert_eq!(p, Procedure::Interpolation);
/// assert_eq!(p.method(), Method::Interpolation);
/// assert_eq!(p.clause(), "Kap. 3.2.3.4");
/// assert_eq!(Procedure::LoadBefore.clause(), "Kap. 3.2.4.4");
/// # Ok::<(), metering::error::ParseError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Procedure {
    /// `MVE001` — the device is stillgelegt: zero.
    Decommissioned,
    /// `MVE002` — the device is gesperrt: zero.
    Blocked,
    /// `MVE003` — a provisional value whose deadline expired is the substitute.
    ProvisionalExpired,
    /// `MVE004` — the rest energy of two register readings over the weekday shape before the gap.
    RegisterShapeBefore,
    /// `MVE005` — the rest energy of two register readings, evenly (missing end value).
    RegisterEvenBefore,
    /// `MVE006` — the rest energy of two register readings over the weekday shape after the gap.
    RegisterShapeAfter,
    /// `MVE007` — the rest energy of two register readings, evenly (missing start value).
    RegisterEvenAfter,
    /// `MVE008` — linear interpolation over at most 7 missing values.
    Interpolation,
    /// `MVE009` — a missing Einspeisegang day: the previous day.
    PreviousDay,
    /// `MVE010` — a missing Einspeisegang day: the next day.
    NextDay,
    /// `MVE011` — a missing Lastgang day: the same weekday of the previous week.
    PreviousWeek,
    /// `MVE012` — a missing Lastgang day: the same weekday of the next week.
    NextWeek,
    /// `MVE013` — the daily average of the days before, shaped and scaled.
    DailyAverageBefore,
    /// `MVE014` — the daily average of the days after, shaped and scaled.
    DailyAverageAfter,
    /// `MVE015` — the Netzbetreiber's annual forecast, evenly.
    AnnualForecast,
    /// `MVE016` — the device is stillgelegt: the reading at its removal, from then on.
    ReadingDecommissioned,
    /// `MVE017` — the device is gesperrt: the Sperrzählerstand, up to the day before unblocking.
    ReadingBlocked,
    /// `MVE018` — a provisional reading whose deadline expired is the substitute.
    ReadingProvisionalExpired,
    /// `MVE019` — the sum of the multi-tariff registers at the same instant (iMS).
    TariffSum,
    /// `MVE020` — the last reading plus the advance of the multi-tariff sum (mME, missing end value).
    TariffAdvanceBefore,
    /// `MVE021` — the next reading less the advance of the multi-tariff sum (mME, missing start value).
    TariffAdvanceAfter,
    /// `MVE022` — the last reading plus the Lastgang energy since.
    LoadBefore,
    /// `MVE023` — the next reading less the Lastgang energy until it.
    LoadAfter,
    /// `MVE024` — linear interpolation over at most 7 missing readings.
    ReadingInterpolation,
    /// `MVE025` — the last reading plus the daily average of more than 90 days, per day.
    ReadingDailyAverageBefore,
    /// `MVE026` — the next reading less the daily average of more than 90 days, per day.
    ReadingDailyAverageAfter,
    /// `MVE027` — the last reading plus the annual forecast's daily share, per day.
    ReadingForecastBefore,
    /// `MVE028` — the next reading less the annual forecast's daily share, per day.
    ReadingForecastAfter,
    /// `MVE029` — a new plant's missing first reading: zero.
    NewPlant,
    /// `MVE030` — a Pauschalanlage's missing Korrekturenergiemenge: the annual forecast's daily share.
    FlatRateForecast,
    /// `MVE031` — no other procedure applies: zero, or for a reading the previous value (Null-Differenz).
    Zero,
    /// `MVE032` — a Leistungswert: the highest of the Lastgang in the period.
    PeakDemand,
    /// `MVE033` — a negative energy: as the formula states.
    NegativeByFormula,
    /// `MVE034` — a negative energy the formula does not resolve: zero.
    NegativeZero,
    /// `MVE035` — no applicable formula, a Pauschalanlage: its own values.
    NoFormulaFlatRate,
    /// `MVE036` — no applicable formula, one meter in the Messkonzept: its values.
    NoFormulaSingleMeter,
    /// `MVE037` — no applicable formula otherwise: zero.
    NoFormulaZero,
    /// `MVE038` — a missing formula parameter: as the formula states.
    NoParameterByFormula,
    /// `MVE039` — a missing formula parameter the formula does not resolve: zero.
    NoParameterZero,
    /// `MVE040` — any other missing datum: zero.
    NoDataZero,
}

impl Procedure {
    /// Every procedure, in the order of the Hinweis.
    pub const ALL: [Self; 40] = [
        Self::Decommissioned,
        Self::Blocked,
        Self::ProvisionalExpired,
        Self::RegisterShapeBefore,
        Self::RegisterEvenBefore,
        Self::RegisterShapeAfter,
        Self::RegisterEvenAfter,
        Self::Interpolation,
        Self::PreviousDay,
        Self::NextDay,
        Self::PreviousWeek,
        Self::NextWeek,
        Self::DailyAverageBefore,
        Self::DailyAverageAfter,
        Self::AnnualForecast,
        Self::ReadingDecommissioned,
        Self::ReadingBlocked,
        Self::ReadingProvisionalExpired,
        Self::TariffSum,
        Self::TariffAdvanceBefore,
        Self::TariffAdvanceAfter,
        Self::LoadBefore,
        Self::LoadAfter,
        Self::ReadingInterpolation,
        Self::ReadingDailyAverageBefore,
        Self::ReadingDailyAverageAfter,
        Self::ReadingForecastBefore,
        Self::ReadingForecastAfter,
        Self::NewPlant,
        Self::FlatRateForecast,
        Self::Zero,
        Self::PeakDemand,
        Self::NegativeByFormula,
        Self::NegativeZero,
        Self::NoFormulaFlatRate,
        Self::NoFormulaSingleMeter,
        Self::NoFormulaZero,
        Self::NoParameterByFormula,
        Self::NoParameterZero,
        Self::NoDataZero,
    ];

    /// The `MVE` id; the `serde` tag and [`FromStr`](std::str::FromStr) input.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Decommissioned => "MVE001",
            Self::Blocked => "MVE002",
            Self::ProvisionalExpired => "MVE003",
            Self::RegisterShapeBefore => "MVE004",
            Self::RegisterEvenBefore => "MVE005",
            Self::RegisterShapeAfter => "MVE006",
            Self::RegisterEvenAfter => "MVE007",
            Self::Interpolation => "MVE008",
            Self::PreviousDay => "MVE009",
            Self::NextDay => "MVE010",
            Self::PreviousWeek => "MVE011",
            Self::NextWeek => "MVE012",
            Self::DailyAverageBefore => "MVE013",
            Self::DailyAverageAfter => "MVE014",
            Self::AnnualForecast => "MVE015",
            Self::ReadingDecommissioned => "MVE016",
            Self::ReadingBlocked => "MVE017",
            Self::ReadingProvisionalExpired => "MVE018",
            Self::TariffSum => "MVE019",
            Self::TariffAdvanceBefore => "MVE020",
            Self::TariffAdvanceAfter => "MVE021",
            Self::LoadBefore => "MVE022",
            Self::LoadAfter => "MVE023",
            Self::ReadingInterpolation => "MVE024",
            Self::ReadingDailyAverageBefore => "MVE025",
            Self::ReadingDailyAverageAfter => "MVE026",
            Self::ReadingForecastBefore => "MVE027",
            Self::ReadingForecastAfter => "MVE028",
            Self::NewPlant => "MVE029",
            Self::FlatRateForecast => "MVE030",
            Self::Zero => "MVE031",
            Self::PeakDemand => "MVE032",
            Self::NegativeByFormula => "MVE033",
            Self::NegativeZero => "MVE034",
            Self::NoFormulaFlatRate => "MVE035",
            Self::NoFormulaSingleMeter => "MVE036",
            Self::NoFormulaZero => "MVE037",
            Self::NoParameterByFormula => "MVE038",
            Self::NoParameterZero => "MVE039",
            Self::NoDataZero => "MVE040",
        }
    }

    /// The chapter of the Hinweis that states it.
    #[must_use]
    pub const fn clause(self) -> &'static str {
        match self {
            Self::Decommissioned | Self::Blocked => "Kap. 3.2.3.1",
            Self::ProvisionalExpired => "Kap. 3.2.3.2",
            Self::RegisterShapeBefore
            | Self::RegisterEvenBefore
            | Self::RegisterShapeAfter
            | Self::RegisterEvenAfter => "Kap. 3.2.3.3",
            Self::Interpolation => "Kap. 3.2.3.4",
            Self::PreviousDay
            | Self::NextDay
            | Self::PreviousWeek
            | Self::NextWeek
            | Self::DailyAverageBefore
            | Self::DailyAverageAfter
            | Self::AnnualForecast => "Kap. 3.2.3.5",
            Self::ReadingDecommissioned | Self::ReadingBlocked => "Kap. 3.2.4.1",
            Self::ReadingProvisionalExpired => "Kap. 3.2.4.2",
            Self::TariffSum | Self::TariffAdvanceBefore | Self::TariffAdvanceAfter => {
                "Kap. 3.2.4.3"
            }
            Self::LoadBefore | Self::LoadAfter => "Kap. 3.2.4.4",
            Self::ReadingInterpolation => "Kap. 3.2.4.5",
            Self::ReadingDailyAverageBefore
            | Self::ReadingDailyAverageAfter
            | Self::ReadingForecastBefore
            | Self::ReadingForecastAfter => "Kap. 3.2.4.6",
            Self::NewPlant => "Kap. 3.2.4.7",
            Self::FlatRateForecast => "Kap. 3.2.5",
            Self::Zero => "Kap. 3.2.6",
            Self::PeakDemand => "Kap. 3.2.7",
            Self::NegativeByFormula | Self::NegativeZero => "Kap. 4",
            Self::NoFormulaFlatRate | Self::NoFormulaSingleMeter | Self::NoFormulaZero => {
                "Kap. 5.1"
            }
            Self::NoParameterByFormula | Self::NoParameterZero => "Kap. 5.2",
            Self::NoDataZero => "Kap. 5.3",
        }
    }

    /// Prio 3 of the Lastgang: a shape the register advance scales.
    pub(super) const fn is_register(self) -> bool {
        matches!(
            self,
            Self::RegisterShapeBefore
                | Self::RegisterEvenBefore
                | Self::RegisterShapeAfter
                | Self::RegisterEvenAfter
        )
    }

    /// The [`Method`] it is reported under in `STS+Z32`. The MIG's `ZJ2`
    /// *Statistische Methode* is the Vergleichswertverfahren *"mit Teilschritten
    /// Wertebestimmung, Ersatzprofilbestimmung und Skalierung"*, which every
    /// shaped, copied, averaged or spread value is. A value computed from other
    /// registers, the Lastgang or a formula is [`Method::Calculated`]; a held
    /// reading [`Method::Hold`].
    #[must_use]
    pub const fn method(self) -> Method {
        match self {
            Self::Decommissioned
            | Self::Blocked
            | Self::Zero
            | Self::NewPlant
            | Self::NegativeZero
            | Self::NoFormulaZero
            | Self::NoParameterZero
            | Self::NoDataZero => Method::Zero,
            Self::Interpolation | Self::ReadingInterpolation => Method::Interpolation,
            Self::ReadingDecommissioned | Self::ReadingBlocked => Method::Hold,
            Self::TariffSum
            | Self::TariffAdvanceBefore
            | Self::TariffAdvanceAfter
            | Self::LoadBefore
            | Self::LoadAfter
            | Self::PeakDemand
            | Self::NegativeByFormula
            | Self::NoFormulaFlatRate
            | Self::NoFormulaSingleMeter
            | Self::NoParameterByFormula => Method::Calculated,
            Self::ProvisionalExpired
            | Self::RegisterShapeBefore
            | Self::RegisterEvenBefore
            | Self::RegisterShapeAfter
            | Self::RegisterEvenAfter
            | Self::PreviousDay
            | Self::NextDay
            | Self::PreviousWeek
            | Self::NextWeek
            | Self::DailyAverageBefore
            | Self::DailyAverageAfter
            | Self::AnnualForecast
            | Self::ReadingProvisionalExpired
            | Self::ReadingDailyAverageBefore
            | Self::ReadingDailyAverageAfter
            | Self::ReadingForecastBefore
            | Self::ReadingForecastAfter
            | Self::FlatRateForecast => Method::Vergleichswert,
        }
    }
}

crate::ids::codes::string_codes! {
    Procedure;
}

/// A device state the caller learned from market communication (Kap. 3.2.3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DeviceState {
    /// *stillgelegt* — `MVE001`.
    Decommissioned,
    /// *gesperrt* — `MVE002`.
    Blocked,
}

impl DeviceState {
    pub(super) const fn procedure(self) -> Procedure {
        match self {
            Self::Decommissioned => Procedure::Decommissioned,
            Self::Blocked => Procedure::Blocked,
        }
    }
}

/// The holidays of the BDEW-Fristenkalender, as the caller holds them.
///
/// ```rust
/// use jiff::civil::date;
/// use metering::vee::substitute::Fristenkalender;
///
/// let calendar = Fristenkalender::new([date(2026, 12, 24), date(2026, 12, 25)]);
/// assert!(calendar.is_holiday(date(2026, 12, 24)));
/// assert!(!calendar.is_holiday(date(2026, 12, 23)));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fristenkalender {
    holidays: BTreeSet<Date>,
}

impl Fristenkalender {
    /// The calendar with exactly these holidays.
    #[must_use]
    pub fn new(holidays: impl IntoIterator<Item = Date>) -> Self {
        Self {
            holidays: holidays.into_iter().collect(),
        }
    }

    /// Whether `date` is a holiday of this calendar.
    #[must_use]
    pub fn is_holiday(&self, date: Date) -> bool {
        self.holidays.contains(&date)
    }
}

/// What the Strom chain takes beyond the shared policy fields.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Inputs {
    pub(super) calendar: Fristenkalender,
    pub(super) states: Vec<(Timestamp, Timestamp, DeviceState)>,
    /// `(effective from, annual energy)`, ascending.
    pub(super) forecasts: Vec<(Date, Decimal)>,
}

impl Inputs {
    pub(super) fn state(&self, from: Timestamp, to: Timestamp) -> Option<DeviceState> {
        self.states
            .iter()
            .find(|(f, t, _)| *f <= from && to <= *t)
            .map(|(.., s)| *s)
    }

    fn forecast(&self, day: Date) -> Option<Decimal> {
        self.forecasts
            .iter()
            .rev()
            .find(|(from, _)| *from <= day)
            .map(|(_, v)| *v)
    }
}

/// Which side of a gap the values come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    /// *fehlender Endwert*: the values before.
    Before,
    /// *fehlender Anfangswert*: the values after.
    After,
}

impl Side {
    const fn sign(self) -> i64 {
        match self {
            Self::Before => -1,
            Self::After => 1,
        }
    }
}

/// Slots of one day that Prio 5.2 fills together, sharing the day's average.
#[derive(Debug)]
pub(super) struct Pending {
    average: Decimal,
    /// The gap's outermost day on this side: a reference lies beyond it.
    edge: Date,
    slots: Vec<(Period, SignedDuration)>,
}

/// Per-call state of the chain.
#[derive(Debug, Default)]
pub(super) struct State {
    totals: BTreeMap<Date, Option<Decimal>>,
    pending: BTreeMap<(Date, Side), Pending>,
}

fn add_days(day: Date, n: i64) -> Option<Date> {
    day.checked_add(jiff::Span::new().try_days(n).ok()?).ok()
}

/// `raw` scaled to sum to `target` at [`SUBSTITUTE_DP`] places by the largest
/// remainder: every share rounded down, then one unit more for the shares that
/// lost most, the earliest first among equals. Each stays within one unit of
/// its exact share, and no share of a non-negative `raw` is negative.
pub(super) fn distribute(raw: &[Decimal], target: Decimal) -> Option<Vec<Decimal>> {
    let target = target.round_dp_with_strategy(SUBSTITUTE_DP, SUBSTITUTE_STRATEGY);
    let unit = Decimal::new(1, SUBSTITUTE_DP);
    let sum = raw
        .iter()
        .try_fold(Decimal::ZERO, |s, v| s.checked_add(*v))?;
    let n = Decimal::from(raw.len());
    let mut out = Vec::with_capacity(raw.len());
    let mut lost = Vec::with_capacity(raw.len());
    let mut assigned = Decimal::ZERO;
    for v in raw {
        // v × target ÷ Σ v, or an even share when every raw value is zero.
        let exact = if sum.is_zero() {
            target.checked_div(n)
        } else {
            v.checked_mul(target).and_then(|p| p.checked_div(sum))
        }?;
        let share = exact.round_dp_with_strategy(SUBSTITUTE_DP, SUBSTITUTE_SHARE_STRATEGY);
        assigned = assigned.checked_add(share)?;
        lost.push(exact.checked_sub(share)?);
        out.push(share);
    }
    let units = target
        .checked_sub(assigned)?
        .checked_div(unit)?
        .to_usize()?;
    let mut order: Vec<usize> = (0..raw.len()).collect();
    order.sort_by(|a, b| lost[*b].cmp(&lost[*a])); // stable: the earliest first
    for i in order.into_iter().take(units) {
        out[i] = out[i].checked_add(unit)?;
    }
    Some(out)
}

impl Filler<'_> {
    fn inputs(&self) -> &Inputs {
        match &self.policy.chain {
            super::Chain::Fnn(inputs) => inputs,
            super::Chain::MeteringCode { .. } => {
                unreachable!("the FNN chain runs on an FNN policy")
            }
        }
    }

    fn feed_in(&self) -> bool {
        self.data.series.lastgang_direction() == Some(Direction::Export)
    }

    /// The day's first instant and its number of quarter-hours, the chain's
    /// only resolution.
    fn day_slots(&self, day: Date) -> Option<(Timestamp, usize)> {
        let period = self.data.series.boundary().day(day)?;
        Some((
            period.start(),
            usize::try_from(period.duration().as_secs() / QUARTER_SECS).ok()?,
        ))
    }

    /// The validated MSB values of `day` at `positions`, with their instants.
    fn values_at(
        &self,
        day: Date,
        positions: impl IntoIterator<Item = usize>,
    ) -> impl Iterator<Item = Option<(Timestamp, Decimal)>> {
        let slots = self.day_slots(day);
        positions.into_iter().map(move |i| {
            let (start, _) = slots.filter(|(_, n)| i < *n)?;
            let at = start
                .checked_add(SignedDuration::from_secs(
                    i64::try_from(i).ok()? * QUARTER_SECS,
                ))
                .ok()?;
            Some((at, self.msb(at)?))
        })
    }

    fn position(&self, slot: &Period) -> Option<(Date, usize)> {
        let series = self.data.series;
        let day = series.boundary().day_of(slot.start())?;
        let start = series.boundary().day(day)?.start();
        let index = (slot.start() - start).as_secs() / QUARTER_SECS;
        Some((day, usize::try_from(index).ok()?))
    }

    /// The validated MSB value at `at`.
    fn msb(&self, at: Timestamp) -> Option<Decimal> {
        let iv = self.data.get(at)?;
        (self.usable(iv) && self.inputs().state(iv.from(), iv.to()).is_none()).then(|| iv.value())
    }

    /// Σ of a day whose every slot is a validated MSB value.
    fn total(&self, state: &mut State, day: Date) -> Option<Decimal> {
        if let Some(t) = state.totals.get(&day) {
            return *t;
        }
        let t = self.day_slots(day).and_then(|(_, n)| {
            self.values_at(day, 0..n)
                .try_fold(Decimal::ZERO, |sum, v| sum.checked_add(v?.1))
        });
        state.totals.insert(day, t);
        t
    }

    /// The Tagesdurchschnittsenergiemenge beyond `edge` on `side`.
    fn average(&self, state: &mut State, edge: Date, side: Side) -> Option<Decimal> {
        let (first, last) = self.data.range()?;
        let boundary = self.data.series.boundary();
        let (first, last) = (boundary.day_of(first)?, boundary.day_of(last)?);
        let mut sum = Decimal::ZERO;
        let mut n = 0usize;
        for k in 1..=WINDOW_DAYS {
            let day = add_days(edge, side.sign() * k)?;
            if day < first || day > last {
                break;
            }
            if let Some(t) = self.total(state, day) {
                sum = sum.checked_add(t)?;
                n += 1;
            }
        }
        (n > MIN_DAYS).then(|| sum.checked_div(Decimal::from(n)))?
    }

    /// The values of `day` at `positions`, every one a validated MSB value,
    /// when `day` is as long as `like`.
    fn shape(
        &self,
        day: Date,
        like: Date,
        positions: &[usize],
    ) -> Option<Vec<(Timestamp, Decimal)>> {
        if self.day_slots(day)?.1 != self.day_slots(like)?.1 {
            return None;
        }
        self.values_at(day, positions.iter().copied()).collect()
    }

    /// The reference day for `day` beyond `edge` on `side` (Prio 5.2 step 3).
    fn reference(
        &self,
        day: Date,
        edge: Date,
        side: Side,
        positions: &[usize],
    ) -> Option<Vec<(Timestamp, Decimal)>> {
        if self.feed_in() {
            let neighbour = add_days(edge, side.sign())?;
            return self.shape(neighbour, day, positions);
        }
        let calendar = &self.inputs().calendar;
        (1..=WEEKS)
            .filter_map(|k| add_days(day, side.sign() * 7 * k))
            .filter(|c| match side {
                Side::Before => *c < edge,
                Side::After => *c > edge,
            })
            .filter(|c| calendar.is_holiday(*c) == calendar.is_holiday(day))
            .find_map(|c| self.shape(c, day, positions))
    }

    fn put_fnn(
        &mut self,
        slot: &Period,
        value: Decimal,
        procedure: Procedure,
        gap: SignedDuration,
        references: Vec<Timestamp>,
        scaled: bool,
    ) {
        self.put(slot, value, procedure.method(), gap, references);
        if let Some(s) = self.out.get_mut(&slot.start()) {
            s.procedure = Some(procedure);
            s.scaled = scaled;
        }
    }

    /// One run of adjacent slots outside every outage and device state.
    pub(super) fn fnn(&mut self, state: &mut State, sub: &[Period], gap: SignedDuration) {
        let (Some(first), Some(last)) = (sub.first(), sub.last()) else {
            return;
        };
        let (start, end) = (first.start(), last.end());

        // Prio 3: inside the register window.
        if let Some((a, b)) = self.anchor {
            let (inside, outside): (Vec<Period>, Vec<Period>) =
                sub.iter().partition(|s| a <= s.start() && s.end() <= b);
            if !inside.is_empty() {
                self.register(&inside, gap);
                for run in super::blocks(outside) {
                    self.fnn(state, &run, gap);
                }
                return;
            }
        }

        // Prio 4.
        let before = self.neighbour(start, true).cloned();
        let after = self.neighbour(end, false).cloned();
        if end - start <= self.policy.short
            && let (Some(a), Some(b)) = (&before, &after)
        {
            self.interpolate(sub, a, b, gap, Some(Procedure::Interpolation));
            return;
        }

        // Prio 5.1.
        if self.whole_day(sub, gap) {
            return;
        }

        // Prio 5.2, collected per day; else 5.3 and MVE031.
        let boundary = self.data.series.boundary();
        let (Some(d0), Some(d1)) = (
            boundary.day_of(start),
            boundary.day_of(end - SignedDuration::from_nanos(1)),
        ) else {
            return;
        };
        let side = [(Side::Before, d0), (Side::After, d1)]
            .into_iter()
            .find_map(|(side, edge)| Some((side, edge, self.average(state, edge, side)?)));
        let Some((side, edge, average)) = side else {
            self.spread(sub, gap);
            return;
        };
        for slot in sub {
            let Some((day, _)) = self.position(slot) else {
                continue;
            };
            state
                .pending
                .entry((day, side))
                .or_insert_with(|| Pending {
                    average,
                    edge,
                    slots: Vec::new(),
                })
                .slots
                .push((*slot, gap));
        }
    }

    /// Prio 5.2 for every collected day.
    pub(super) fn daily(&mut self, state: State) {
        for ((day, side), p) in state.pending {
            let positions: Vec<usize> = p
                .slots
                .iter()
                .filter_map(|(s, _)| self.position(s).map(|(_, i)| i))
                .collect();
            let Some(shape) = self.reference(day, p.edge, side, &positions) else {
                let slots: Vec<Period> = p.slots.iter().map(|(s, _)| *s).collect();
                let gap = p.slots.first().map_or(SignedDuration::ZERO, |(_, g)| *g);
                self.spread(&slots, gap);
                continue;
            };
            let n = self.day_slots(day).map_or(0, |(_, n)| n);
            let present = self
                .values_at(day, 0..n)
                .flatten()
                .try_fold(Decimal::ZERO, |sum, (_, v)| sum.checked_add(v));
            let raw: Vec<Decimal> = shape.iter().map(|(_, v)| *v).collect();
            let target = present.and_then(|present| p.average.checked_sub(present));
            let procedure = match side {
                Side::Before => Procedure::DailyAverageBefore,
                Side::After => Procedure::DailyAverageAfter,
            };
            let unscaled =
                raw.iter().all(Decimal::is_zero) || target.is_some_and(|t| t < Decimal::ZERO);
            let values = if unscaled {
                Some(raw)
            } else {
                target.and_then(|t| distribute(&raw, t))
            };
            let Some(values) = values else {
                for (slot, _) in &p.slots {
                    self.refuse(slot, RefusalReason::Overflow);
                }
                continue;
            };
            for (((slot, gap), (at, _)), v) in p.slots.iter().zip(&shape).zip(values) {
                self.put_fnn(slot, v, procedure, *gap, vec![*at], !unscaled);
            }
        }
    }

    /// Prio 5.1 when `sub` is exactly one day.
    fn whole_day(&mut self, sub: &[Period], gap: SignedDuration) -> bool {
        let Some((day, 0)) = sub.first().and_then(|s| self.position(s)) else {
            return false;
        };
        if self.day_slots(day).map(|(_, n)| n) != Some(sub.len())
            || sub.last().and_then(|s| self.position(s)).map(|(d, _)| d) != Some(day)
        {
            return false;
        }
        let positions: Vec<usize> = (0..sub.len()).collect();
        let calendar = &self.inputs().calendar;
        let candidates: [(i64, Procedure); 2] = if self.feed_in() {
            [(-1, Procedure::PreviousDay), (1, Procedure::NextDay)]
        } else if calendar.is_holiday(day) {
            return false;
        } else {
            [(-7, Procedure::PreviousWeek), (7, Procedure::NextWeek)]
        };
        let found = candidates.into_iter().find_map(|(shift, procedure)| {
            let candidate = add_days(day, shift)?;
            if !self.feed_in() && calendar.is_holiday(candidate) {
                return None;
            }
            Some((self.shape(candidate, day, &positions)?, procedure))
        });
        let Some((shape, procedure)) = found else {
            return false;
        };
        for (slot, (at, v)) in sub.iter().zip(shape) {
            self.put_fnn(slot, v, procedure, gap, vec![at], false);
        }
        true
    }

    /// Prio 5.3, else `MVE031`.
    fn spread(&mut self, sub: &[Period], gap: SignedDuration) {
        for slot in sub {
            let value = self.position(slot).and_then(|(day, _)| {
                let annual = self.inputs().forecast(day)?;
                let year_days = i64::from(day.days_in_year());
                let secs = (slot.end() - slot.start()).as_secs();
                annual
                    .checked_mul(Decimal::from(secs))?
                    .checked_div(Decimal::from(year_days * 86_400))
            });
            match value {
                Some(v) => self.put_fnn(slot, v, Procedure::AnnualForecast, gap, Vec::new(), false),
                None => self.put_fnn(slot, Decimal::ZERO, Procedure::Zero, gap, Vec::new(), false),
            }
        }
    }

    /// Prio 3: the weekday shape before, else after, else zeros the scaling spreads evenly.
    fn register(&mut self, inside: &[Period], gap: SignedDuration) {
        let boundary = self.data.series.boundary();
        let edges = (
            inside.first().and_then(|s| boundary.day_of(s.start())),
            inside
                .last()
                .and_then(|s| boundary.day_of(s.end() - SignedDuration::from_nanos(1))),
        );
        for (side, edge, procedure) in [
            (Side::Before, edges.0, Procedure::RegisterShapeBefore),
            (Side::After, edges.1, Procedure::RegisterShapeAfter),
        ] {
            let Some(edge) = edge else { continue };
            let shape: Option<Vec<(Timestamp, Decimal)>> = inside
                .iter()
                .map(|slot| {
                    let (day, i) = self.position(slot)?;
                    self.reference(day, edge, side, &[i])?.pop()
                })
                .collect();
            if let Some(shape) = shape {
                for (slot, (at, v)) in inside.iter().zip(shape) {
                    self.put_fnn(slot, v, procedure, gap, vec![at], false);
                }
                return;
            }
        }
        // No value before the gap: a fehlender Anfangswert.
        let opening = inside.first().is_some_and(|first| {
            ![Some(self.data.series), self.data.prior]
                .into_iter()
                .flatten()
                .any(|s| {
                    s.iter()
                        .take_while(|iv| iv.to() <= first.start())
                        .any(|iv| self.usable(iv))
                })
        });
        let procedure = if opening {
            Procedure::RegisterEvenAfter
        } else {
            Procedure::RegisterEvenBefore
        };
        for slot in inside {
            self.put_fnn(slot, Decimal::ZERO, procedure, gap, Vec::new(), false);
        }
    }
}
