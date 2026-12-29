//! The Zählerstand chain of the VDE FNN Hinweis (Kap. 3.2.4) — see [`ReadingPolicy`].

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::{Date, DateTime, Time};
use jiff::{SignedDuration, Timestamp};
use rust_decimal::Decimal;

use super::{PolicyError, Procedure, SubstitutionReason};
use crate::ObisCode;
use crate::precision::{SUBSTITUTE_DP, SUBSTITUTE_STRATEGY};
use crate::series::Series;
use crate::series::interval::{MeterInterval, QualityFlag};
use crate::series::reading::MeterReading;
use crate::time::calendar::berlin;

/// The Ermittlungszeitraum of Prio 6.1 ends *"max. 366 Tagen"* from its anchor.
const WINDOW_DAYS: i64 = 366;

/// Prio 6.1 needs readings more than this many days apart; Prio 6.2 takes the
/// rest. The headings say *"(>90 Tage)"* and *"(≤90 Tage)"*; the body of 6.1
/// says *"mindestens 90 Tagen"*. The two headings agree and split the days
/// without overlap, so exactly 90 days is Prio 6.2.
const MIN_SPAN_DAYS: i64 = 90;

/// Seconds of a civil day.
const DAY_SECS: i64 = 86_400;

/// Billable readings per multi-tariff register.
type Registers = BTreeMap<ObisCode, BTreeMap<Timestamp, Decimal>>;

/// How the caller's multi-tariff registers relate to the register being formed (Kap. 3.2.4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TariffUse {
    /// iMS: the tariffless reading is the registers' sum (`MVE019`).
    Sum,
    /// mME: the tariffless register moves by the sum's advance (`MVE020`, `MVE021`).
    Advance,
}

/// How [`substitute_readings`] forms a missing register reading: the
/// Zählerstand chain of the VDE FNN Hinweis for the Messwertverarbeiter
/// (V1.0, December 2026, Kap. 3.2.4), Strom.
///
/// Every input the Hinweis takes from market communication is the caller's;
/// a procedure whose input is absent does not apply.
///
/// | Prio | Kap. | Procedure | Input | Reading |
/// |---|---|---|---|---|
/// | 1 | 3.2.4.1 | `MVE016` | [`decommissioned`](Self::decommissioned) | the removal reading, from its instant on |
/// | 1 | 3.2.4.1 | `MVE017` | [`blocked`](Self::blocked) | the Sperrzählerstand, up to the stated end |
/// | 3 | 3.2.4.3 | `MVE019` | [`tariff_sum`](Self::tariff_sum) | the multi-tariff registers' sum at the instant (iMS) |
/// | 3 | 3.2.4.3 | `MVE020`, `MVE021` | [`tariff_advance`](Self::tariff_advance) | the last reading plus, or the next less, the sum's advance (mME) |
/// | 4 | 3.2.4.4 | `MVE022`, `MVE023` | [`load`](Self::load) | the last reading plus, or the next less, the Lastgang energy |
/// | 5 | 3.2.4.5 | `MVE024` | — | linear interpolation over at most [`short`](Self::short) missing readings |
/// | 6.1 | 3.2.4.6 | `MVE025`, `MVE026` | — | the daily average of readings more than 90 days apart, per day |
/// | 6.2 | 3.2.4.6 | `MVE027`, `MVE028` | [`forecast`](Self::forecast) | the Jahresenergieprognose's daily share, per day |
/// | 7 | 3.2.4.7 | `MVE029` | [`new_plant`](Self::new_plant) | zero, for the first reading |
/// | — | 3.2.6 | `MVE031` | — | the previous value: *"eine Null-Differenz zum Vorwert bei einem Zählerstand"* |
///
/// `MVE018` (Prio 2, a provisional reading whose deadline expired) relabels a
/// reading the caller holds; a present reading is never replaced.
///
/// **Before, then after.** Each procedure forms the reading from the readings
/// before it (*"Bei einem fehlenden Endwert … addiert"*) and, where that does
/// not serve, from those after (*"Bei einem fehlenden Anfangswert …
/// subtrahiert"*), a result below zero taken as zero where the Hinweis says so
/// (`MVE021`, `MVE026`, `MVE028`: *"Wenn das Ergebnis nach Subtrahieren kleiner
/// 0 ist, ist eine 0 als Anfangswert anzusetzen."*).
///
/// **Only readings of the Messstellenbetreiber.** A reading is formed from the
/// nearest billable readings given, never from another formed one; the
/// Null-Differenz alone holds the previous value. A formed reading outside the
/// billable readings around it is not used, and the next procedure tries: *"Unterschreitet
/// ein neuer Wert vom MSB einen chronologisch davor vom MV gebildeten Wert,
/// dann muss der MV seine gebildeten Werte entsprechend den hier beschriebenen
/// Verfahren korrigieren."*
///
/// **Days** are calendar days of German time, so 1 March to 1 April is 31 days
/// across the clock change, as the Hinweis's own example counts.
///
/// Registers are in kWh, with any Wandlerfaktor applied: *"Bei der
/// Ersatzwertbildung muss auf mögliche Wandlerfaktoren geachtet werden."*
#[derive(Debug, Clone, PartialEq)]
pub struct ReadingPolicy {
    reason: SubstitutionReason,
    short: usize,
    removal: Option<MeterReading>,
    blocked: Vec<(MeterReading, Timestamp)>,
    tariffs: Option<(TariffUse, Registers)>,
    load: Option<Series>,
    forecasts: Vec<(Date, Decimal)>,
    new_plant: bool,
}

impl ReadingPolicy {
    /// The Strom Zählerstand chain; `reason` (`STS+Z40`) goes on every formed reading.
    #[must_use]
    pub const fn strom(reason: SubstitutionReason) -> Self {
        Self {
            reason,
            short: 7,
            removal: None,
            blocked: Vec::new(),
            tariffs: None,
            load: None,
            forecasts: Vec::new(),
            new_plant: false,
        }
    }

    /// The most consecutive missing readings Prio 5 interpolates, inclusive:
    /// *"Lücken von maximal 7 aufeinanderfolgend fehlenden Zählerständen"*. `0`
    /// switches it off.
    #[must_use]
    pub const fn short(mut self, readings: usize) -> Self {
        self.short = readings;
        self
    }

    /// The device is stillgelegt with this removal reading (`MVE016`): *"ist ab
    /// dem Zeitpunkt dieser Zählerstand durchweg anzusetzen"*.
    #[must_use]
    pub fn decommissioned(mut self, removal: MeterReading) -> Self {
        self.removal = Some(removal);
        self
    }

    /// The device is gesperrt with this Sperrzählerstand up to `until`,
    /// exclusive (`MVE017`): *"ist ab dem Zeitpunkt dieser Zählerstand durchweg
    /// bis zum Vortag der Entsperrung anzusetzen"*. `until` is the caller's
    /// instant for the end of that Vortag.
    ///
    /// # Errors
    ///
    /// [`PolicyError::EmptyPeriod`] when `until` is not after the reading.
    pub fn blocked(mut self, reading: MeterReading, until: Timestamp) -> Result<Self, PolicyError> {
        if until <= reading.at {
            return Err(PolicyError::EmptyPeriod {
                from: reading.at,
                to: until,
            });
        }
        self.blocked.push((reading, until));
        Ok(self)
    }

    /// An iMS's multi-tariff registers, Fehlerregister included: a missing
    /// tariffless reading is their sum at the same instant (`MVE019`): *"bildet
    /// der MV eine Summe über die Mehrtarif-Register einschließlich
    /// Fehlerregister"*. Replaces an earlier [`tariff_advance`](Self::tariff_advance).
    ///
    /// # Errors
    ///
    /// [`PolicyError::UnnamedRegister`] when a reading has no OBIS code;
    /// [`PolicyError::ConflictingReadings`].
    pub fn tariff_sum(self, registers: Vec<MeterReading>) -> Result<Self, PolicyError> {
        self.tariffs(TariffUse::Sum, registers)
    }

    /// An mME's multi-tariff registers: a missing tariffless reading is the
    /// last one plus the advance of their sum (`MVE020`), else the next one less
    /// it (`MVE021`) — *"bildet der MV getrennt nach Konfigurations-ID, eine
    /// Differenz aus den benötigten zwei Summen tariflos"*. Replaces an earlier
    /// [`tariff_sum`](Self::tariff_sum).
    ///
    /// # Errors
    ///
    /// [`PolicyError::UnnamedRegister`] when a reading has no OBIS code;
    /// [`PolicyError::ConflictingReadings`].
    pub fn tariff_advance(self, registers: Vec<MeterReading>) -> Result<Self, PolicyError> {
        self.tariffs(TariffUse::Advance, registers)
    }

    fn tariffs(
        mut self,
        role: TariffUse,
        registers: Vec<MeterReading>,
    ) -> Result<Self, PolicyError> {
        let mut by_register = Registers::new();
        for r in registers {
            let code = r
                .obis_code
                .ok_or(PolicyError::UnnamedRegister { at: r.at })?;
            let values = by_register.entry(code).or_default();
            if r.quality.is_billable() && values.insert(r.at, r.value).is_some_and(|v| v != r.value)
            {
                return Err(PolicyError::ConflictingReadings { at: r.at });
            }
        }
        self.tariffs = Some((role, by_register));
        Ok(self)
    }

    /// The register's Lastgang, completed with substitutes first (Kap. 3.2.1:
    /// *"muss dieser Lastgang bei fehlenden Werten mit höchster Priorität mit
    /// Ersatzwerten bzw. Vorläufigen Werten vervollständigt werden und bildet
    /// danach die Grundlage für die Ersatzwertbildung von Zählerständen"*);
    /// `MVE022`, `MVE023` need every slot between the two instants billable.
    #[must_use]
    pub fn load(mut self, lastgang: Series) -> Self {
        self.load = Some(lastgang);
        self
    }

    /// The Netzbetreiber's Jahresenergieprognose from `from` on (`MVE027`,
    /// `MVE028`), spread over the days of each calendar year; a later call takes
    /// over from its own date: *"Ändert sich die Jahresenergieprognose des
    /// Netzbetreiber unterjährig, ist der Wert neu zu berechnen und ab dem
    /// Stichtag anzuwenden."*
    ///
    /// # Errors
    ///
    /// [`PolicyError::NegativeForecast`].
    pub fn forecast(mut self, from: Date, annual: Decimal) -> Result<Self, PolicyError> {
        if annual < Decimal::ZERO {
            return Err(PolicyError::NegativeForecast(annual));
        }
        self.forecasts.retain(|(d, _)| *d != from);
        self.forecasts.push((from, annual));
        self.forecasts.sort_by_key(|(d, _)| *d);
        Ok(self)
    }

    /// The first code the policy names that does not count with `register`.
    fn foreign(&self, register: ObisCode) -> Option<ObisCode> {
        let stated = self
            .removal
            .iter()
            .chain(self.blocked.iter().map(|(r, _)| r))
            .filter_map(|r| r.obis_code)
            .find(|c| !register.counts_with(*c));
        // A tariff register differs in value group E and is not the total itself.
        let tariff = || {
            let (_, registers) = self.tariffs.as_ref()?;
            registers.keys().copied().find(|c| {
                c.is_total_register()
                    || !register.counts_with(ObisCode {
                        e: register.e,
                        ..*c
                    })
            })
        };
        let load = || {
            self.load
                .as_ref()?
                .channel()
                .filter(|c| !register.counts_with(*c))
        };
        stated.or_else(tariff).or_else(load)
    }

    /// The plant is new: its first reading, missing and formed by nothing else,
    /// is zero (`MVE029`).
    #[must_use]
    pub const fn new_plant(mut self) -> Self {
        self.new_plant = true;
        self
    }
}

/// One formed register reading and its provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ReadingSubstitute {
    /// The instant (UTC).
    pub at: Timestamp,
    /// The formed reading.
    pub value: Decimal,
    /// The VDE FNN procedure that formed it.
    pub procedure: Procedure,
    /// `STS+Z40`.
    pub reason: SubstitutionReason,
    /// The instants of the readings it was formed from.
    pub references: Vec<Timestamp>,
}

/// The readings with every formed one in place, and what was done.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FilledReadings {
    /// Every given reading and every formed one ([`QualityFlag::Substituted`]), ascending.
    pub readings: Vec<MeterReading>,
    /// One entry per formed reading, ascending.
    pub substitutes: Vec<ReadingSubstitute>,
    /// Needed instants nothing could form: no procedure applied and no previous value to hold.
    pub refused: Vec<Timestamp>,
}

/// Why [`substitute_readings`] could not run at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ReadingsError {
    /// The readings belong to more than one register.
    #[error("the readings belong to more than one register")]
    MixedRegisters,
    /// Two readings share an instant.
    #[error("two readings share the instant {at}")]
    Duplicate {
        /// The instant.
        at: Timestamp,
    },
    /// The policy's Lastgang, a tariff register or a stated reading counts
    /// something else than the register.
    #[error("{0} does not count with the readings' register")]
    OtherRegister(ObisCode),
    /// The readings' register is not electricity, the only commodity the chain
    /// is stated for.
    #[error("the Strom reading chain does not apply to {0}")]
    Channel(ObisCode),
}

/// Form every reading of one register that is missing at a needed instant,
/// by the Zählerstand chain of the VDE FNN Hinweis — see [`ReadingPolicy`].
///
/// `readings` are the register's readings as received, any quality; a reading
/// present at a needed instant is kept, an implausible one too (Kap. 2.3.1: it
/// is reclaimed and processed further, *"Eine Ersatzwertbildung durch den MV
/// ist für diesen Wert nicht vorzunehmen."*). `at` are the instants market
/// communication needs.
///
/// ```rust
/// use metering::dec;
/// use metering::series::reading::MeterReading;
/// use metering::vee::substitute::{
///     Procedure, ReadingPolicy, SubstitutionReason, substitute_readings,
/// };
///
/// // The Hinweis's example for MVE024: three months between two readings.
/// let r = |at: &str, v| -> Result<MeterReading, jiff::Error> {
///     Ok(MeterReading::measured(at.parse()?, v))
/// };
/// let readings = [
///     r("2025-09-30T22:00Z", dec!(1203.802))?,
///     r("2026-01-31T23:00Z", dec!(11219.422))?,
/// ];
/// let needed = [
///     "2025-10-31T23:00Z".parse()?,
///     "2025-11-30T23:00Z".parse()?,
///     "2025-12-31T23:00Z".parse()?,
/// ];
/// let policy = ReadingPolicy::strom(SubstitutionReason::CommunicationFailure);
/// let filled = substitute_readings(&readings, &needed, &policy)?;
/// assert_eq!(filled.substitutes[0].procedure, Procedure::ReadingInterpolation);
/// assert_eq!(filled.substitutes[0].value, dec!(3707.707));
/// assert_eq!(filled.readings.len(), 5);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// [`ReadingsError::MixedRegisters`] when the readings carry different OBIS
/// codes; [`ReadingsError::Duplicate`] when two share an instant;
/// [`ReadingsError::OtherRegister`]; [`ReadingsError::Channel`] for a register
/// that is not electricity.
pub fn substitute_readings(
    readings: &[MeterReading],
    at: &[Timestamp],
    policy: &ReadingPolicy,
) -> Result<FilledReadings, ReadingsError> {
    let register = readings.first().and_then(|r| r.obis_code);
    if readings.iter().any(|r| r.obis_code != register) {
        return Err(ReadingsError::MixedRegisters);
    }
    if let Some(code) = register.filter(|r| !r.is_electricity()) {
        return Err(ReadingsError::Channel(code));
    }
    if let Some(code) = register.and_then(|register| policy.foreign(register)) {
        return Err(ReadingsError::OtherRegister(code));
    }
    let mut given = readings.to_vec();
    given.sort_by_key(|r| r.at);
    if let Some(w) = given.windows(2).find(|w| w[0].at == w[1].at) {
        return Err(ReadingsError::Duplicate { at: w[0].at });
    }

    let present: BTreeSet<Timestamp> = given.iter().map(|r| r.at).collect();
    let missing: BTreeSet<Timestamp> = at
        .iter()
        .copied()
        .filter(|t| !present.contains(t))
        .collect();
    let mut chain = Chain {
        policy,
        load: policy.load.as_ref().map(LoadIndex::new),
        formed: None,
        msb: given.iter().filter(|r| r.quality.is_billable()).collect(),
        kept: given
            .iter()
            .filter(|r| !r.quality.is_billable())
            .map(|r| r.at)
            .collect(),
        missing: &missing,
        first_needed: at.iter().min().copied(),
    };

    let mut substitutes: Vec<ReadingSubstitute> = Vec::new();
    let mut refused = Vec::new();
    for &t in &missing {
        let formed = chain.form(t).or_else(|| {
            // MVE031: the previous value, given or formed, holds.
            let given_before = chain.before(t).map(|r| (r.at, r.value));
            let formed_before = substitutes.last().map(|s| (s.at, s.value));
            let (from, value) = match (given_before, formed_before) {
                (Some(g), Some(f)) => {
                    if g.0 > f.0 {
                        g
                    } else {
                        f
                    }
                }
                (g, f) => g.or(f)?,
            };
            Some((value, Procedure::Zero, vec![from]))
        });
        match formed {
            Some((value, procedure, references)) => {
                chain.formed = Some((t, value));
                substitutes.push(ReadingSubstitute {
                    at: t,
                    value,
                    procedure,
                    reason: policy.reason,
                    references,
                });
            }
            None => refused.push(t),
        }
    }

    let mut out = given;
    out.extend(substitutes.iter().map(|s| MeterReading {
        at: s.at,
        value: s.value,
        quality: QualityFlag::Substituted,
        obis_code: register,
    }));
    out.sort_by_key(|r| r.at);
    Ok(FilledReadings {
        readings: out,
        substitutes,
        refused,
    })
}

/// One formed reading: value, procedure, references.
type Formed = (Decimal, Procedure, Vec<Timestamp>);

/// Prefix sums of a Lastgang, so the energy between two instants is one lookup.
struct LoadIndex<'a> {
    slots: &'a [MeterInterval],
    /// Per slot: the run of adjacent billable slots it belongs to and that
    /// run's sum up to and including it; `None` for a slot that is not billable.
    sums: Vec<Option<(usize, Decimal)>>,
}

impl<'a> LoadIndex<'a> {
    fn new(series: &'a Series) -> Self {
        let slots = series.as_slice();
        let mut sums: Vec<Option<(usize, Decimal)>> = Vec::with_capacity(slots.len());
        for (i, slot) in slots.iter().enumerate() {
            let previous = i
                .checked_sub(1)
                .filter(|p| slots[*p].to() == slot.from())
                .and_then(|p| sums[p]);
            sums.push(if slot.quality().is_billable() {
                match previous {
                    Some((run, sum)) => sum.checked_add(slot.value()).map(|sum| (run, sum)),
                    None => Some((i, slot.value())),
                }
            } else {
                None
            });
        }
        Self { slots, sums }
    }

    /// The energy over `[from, to)`, when billable slots cover it exactly.
    fn energy(&self, from: Timestamp, to: Timestamp) -> Option<Decimal> {
        let first = self.slots.binary_search_by_key(&from, |s| s.from()).ok()?;
        let last = self.slots.binary_search_by_key(&to, |s| s.to()).ok()?;
        let ((run_first, upto_first), (run_last, upto_last)) =
            (self.sums[first]?, self.sums[last]?);
        if run_first != run_last || last < first {
            return None;
        }
        upto_last
            .checked_sub(upto_first)?
            .checked_add(self.slots[first].value())
    }
}

/// Per-call view of the inputs.
struct Chain<'a> {
    policy: &'a ReadingPolicy,
    load: Option<LoadIndex<'a>>,
    /// The last formed reading: a register does not run backwards from it.
    formed: Option<(Timestamp, Decimal)>,
    /// The billable given readings, ascending: the only anchors.
    msb: Vec<&'a MeterReading>,
    /// The given readings that are not billable: kept, never anchors.
    kept: BTreeSet<Timestamp>,
    missing: &'a BTreeSet<Timestamp>,
    first_needed: Option<Timestamp>,
}

impl Chain<'_> {
    /// The billable reading nearest before `t`.
    fn before(&self, t: Timestamp) -> Option<&MeterReading> {
        let i = self.msb.partition_point(|r| r.at < t);
        i.checked_sub(1).map(|i| self.msb[i])
    }

    /// The billable reading nearest after `t`.
    fn after(&self, t: Timestamp) -> Option<&MeterReading> {
        let i = self.msb.partition_point(|r| r.at <= t);
        self.msb.get(i).copied()
    }

    /// The chain from Prio 1 to Prio 7; `None` leaves the Null-Differenz.
    fn form(&self, t: Timestamp) -> Option<Formed> {
        self.state(t)
            .or_else(|| self.tariff(t))
            .or_else(|| self.load(t))
            .or_else(|| self.interpolate(t))
            .or_else(|| self.daily_average(t))
            .or_else(|| self.forecast(t))
            .or_else(|| self.new_plant(t))
    }

    /// `value` rounded, if it lies within the billable readings around `t`, is
    /// not below the last formed reading and is not negative.
    fn fits(&self, t: Timestamp, value: Decimal) -> Option<Decimal> {
        let value = value.round_dp_with_strategy(SUBSTITUTE_DP, SUBSTITUTE_STRATEGY);
        let above_prev = self.before(t).is_none_or(|p| value >= p.value);
        let below_next = self.after(t).is_none_or(|n| value <= n.value);
        let above_formed = self.formed.is_none_or(|(_, f)| value >= f);
        (value >= Decimal::ZERO && above_prev && above_formed && below_next).then_some(value)
    }

    /// One procedure pair: `energy(from, to)` added to the last reading
    /// (`before`), else subtracted from the next (`after`, at least zero where
    /// `floor`).
    fn sided(
        &self,
        t: Timestamp,
        (before, after): (Procedure, Procedure),
        floor: bool,
        energy: impl Fn(Timestamp, Timestamp) -> Option<Decimal>,
    ) -> Option<Formed> {
        let endwert = self.before(t).and_then(|a| {
            let v = a.value.checked_add(energy(a.at, t)?)?;
            Some((self.fits(t, v)?, before, vec![a.at]))
        });
        endwert.or_else(|| {
            let n = self.after(t)?;
            let mut v = n.value.checked_sub(energy(t, n.at)?)?;
            if floor && v < Decimal::ZERO {
                v = Decimal::ZERO;
            }
            Some((self.fits(t, v)?, after, vec![n.at]))
        })
    }

    /// Prio 1 — `MVE016`, `MVE017`: a stated reading held.
    fn state(&self, t: Timestamp) -> Option<Formed> {
        if let Some(r) = self.policy.removal.as_ref().filter(|r| r.at <= t) {
            return Some((r.value, Procedure::ReadingDecommissioned, vec![r.at]));
        }
        self.policy
            .blocked
            .iter()
            .find(|(r, until)| r.at <= t && t < *until)
            .map(|(r, _)| (r.value, Procedure::ReadingBlocked, vec![r.at]))
    }

    /// Prio 3 — `MVE019`; `MVE020`, `MVE021`.
    fn tariff(&self, t: Timestamp) -> Option<Formed> {
        let (role, registers) = self.policy.tariffs.as_ref()?;
        let sum = |at: Timestamp| -> Option<Decimal> {
            registers
                .values()
                .try_fold(Decimal::ZERO, |s, values| s.checked_add(*values.get(&at)?))
        };
        if registers.is_empty() {
            return None;
        }
        match role {
            TariffUse::Sum => {
                let v = self.fits(t, sum(t)?)?;
                Some((v, Procedure::TariffSum, vec![t]))
            }
            TariffUse::Advance => self.sided(
                t,
                (
                    Procedure::TariffAdvanceBefore,
                    Procedure::TariffAdvanceAfter,
                ),
                true,
                |from, to| sum(to)?.checked_sub(sum(from)?),
            ),
        }
    }

    /// Prio 4 — `MVE022`, `MVE023`: the Lastgang energy over `[from, to)`,
    /// every slot present and billable.
    fn load(&self, t: Timestamp) -> Option<Formed> {
        let load = self.load.as_ref()?;
        self.sided(
            t,
            (Procedure::LoadBefore, Procedure::LoadAfter),
            false,
            |from, to| load.energy(from, to),
        )
    }

    /// Prio 5 — `MVE024`: by position between the billable readings around
    /// the run where the instants are evenly spaced, the Hinweis's example
    /// dividing months of different length equally; else by calendar time.
    fn interpolate(&self, t: Timestamp) -> Option<Formed> {
        let (p, n) = (self.before(t)?, self.after(t)?);
        if self
            .missing
            .range(p.at..n.at)
            .nth(self.policy.short)
            .is_some()
        {
            return None;
        }
        // Positions count every instant between the two, a kept reading too.
        let between: BTreeSet<Timestamp> = self
            .missing
            .range(p.at..n.at)
            .chain(self.kept.range(p.at..n.at))
            .copied()
            .collect();
        let (position, steps) = if evenly_spaced(p.at, &between, n.at) {
            let position = between.range(..=t).count();
            (Decimal::from(position), Decimal::from(between.len() + 1))
        } else {
            (
                Decimal::from(civil_seconds(p.at, t)?),
                Decimal::from(civil_seconds(p.at, n.at)?),
            )
        };
        let advance = n.value.checked_sub(p.value)?;
        let v = p
            .value
            .checked_add(advance.checked_mul(position)?.checked_div(steps)?)?;
        Some((
            self.fits(t, v)?,
            Procedure::ReadingInterpolation,
            vec![p.at, n.at],
        ))
    }

    /// Prio 6.1 — `MVE025`, `MVE026`: the daily average of the readings at
    /// most 366 days from the anchor, when they lie more than 90 days apart
    /// and no stated Sperre falls between.
    fn daily_average(&self, t: Timestamp) -> Option<Formed> {
        // The daily average as advance and seconds, divided last.
        let average = |anchor: &MeterReading, forward: bool| {
            let far = self.farthest_within(anchor, forward)?;
            let (old, young) = if forward {
                (anchor, far)
            } else {
                (far, anchor)
            };
            let span = civil_seconds(old.at, young.at)?;
            if span <= MIN_SPAN_DAYS * DAY_SECS || young.value < old.value {
                return None;
            }
            let blocked = self
                .policy
                .blocked
                .iter()
                .any(|(r, until)| r.at < young.at && old.at < *until);
            if blocked {
                return None;
            }
            Some((young.value.checked_sub(old.value)?, span, far.at))
        };
        let energy = |advance: Decimal, span: i64, from, to| {
            advance
                .checked_mul(Decimal::from(civil_seconds(from, to)?))?
                .checked_div(Decimal::from(span))
        };
        let endwert = self.before(t).and_then(|a| {
            let (advance, span, far) = average(a, false)?;
            let v = a.value.checked_add(energy(advance, span, a.at, t)?)?;
            Some((
                self.fits(t, v)?,
                Procedure::ReadingDailyAverageBefore,
                vec![far, a.at],
            ))
        });
        endwert.or_else(|| {
            let n = self.after(t)?;
            let (advance, span, far) = average(n, true)?;
            let used = energy(advance, span, t, n.at)?;
            let v = n.value.checked_sub(used)?.max(Decimal::ZERO);
            Some((
                self.fits(t, v)?,
                Procedure::ReadingDailyAverageAfter,
                vec![n.at, far],
            ))
        })
    }

    /// The billable reading farthest from `anchor` within the Ermittlungszeitraum.
    fn farthest_within(&self, anchor: &MeterReading, forward: bool) -> Option<&MeterReading> {
        let within = |r: &MeterReading| {
            let (a, b) = if forward {
                (anchor.at, r.at)
            } else {
                (r.at, anchor.at)
            };
            civil_seconds(a, b).is_some_and(|s| s <= WINDOW_DAYS * DAY_SECS)
        };
        let i = self.msb.partition_point(|r| r.at <= anchor.at);
        if forward {
            self.msb[i..]
                .iter()
                .take_while(|r| within(r))
                .last()
                .copied()
        } else {
            let j = self.msb.partition_point(|r| r.at < anchor.at);
            self.msb[..j]
                .iter()
                .rev()
                .take_while(|r| within(r))
                .last()
                .copied()
        }
    }

    /// Prio 6.2 — `MVE027`, `MVE028`.
    fn forecast(&self, t: Timestamp) -> Option<Formed> {
        self.sided(
            t,
            (
                Procedure::ReadingForecastBefore,
                Procedure::ReadingForecastAfter,
            ),
            true,
            |from, to| self.forecast_energy(from, to),
        )
    }

    /// The forecast's share of `[from, to)`: per part between year starts and
    /// forecast dates, `annual × days ÷ days of the year`, unrounded.
    fn forecast_energy(&self, from: Timestamp, to: Timestamp) -> Option<Decimal> {
        let forecasts = &self.policy.forecasts;
        let (start, end) = (wall(from), wall(to));
        let mut cursor = start;
        let mut total = Decimal::ZERO;
        while cursor < end {
            let day = cursor.date();
            let annual = forecasts.iter().rev().find(|(d, _)| *d <= day)?.1;
            let year_end = Date::new(day.year().checked_add(1)?, 1, 1)
                .ok()?
                .to_datetime(Time::midnight());
            let next_forecast = forecasts
                .iter()
                .map(|(d, _)| d.to_datetime(Time::midnight()))
                .find(|d| *d > cursor);
            let part_end = [Some(end), Some(year_end), next_forecast]
                .into_iter()
                .flatten()
                .min()?;
            let secs = part_end.duration_since(cursor).as_secs();
            let year_secs = i64::from(day.days_in_year()) * DAY_SECS;
            let share = annual
                .checked_mul(Decimal::from(secs))?
                .checked_div(Decimal::from(year_secs))?;
            total = total.checked_add(share)?;
            cursor = part_end;
        }
        Some(total)
    }

    /// Prio 7 — `MVE029`: the first needed reading of a new plant, nothing before it.
    fn new_plant(&self, t: Timestamp) -> Option<Formed> {
        (self.policy.new_plant && self.first_needed == Some(t) && self.before(t).is_none())
            .then(|| (Decimal::ZERO, Procedure::NewPlant, Vec::new()))
    }
}

/// Whether the instants from `from` over `between` to `to` are one cadence: the
/// longest step at most a quarter longer than the shortest, which holds for
/// months and across a clock change.
fn evenly_spaced(from: Timestamp, between: &BTreeSet<Timestamp>, to: Timestamp) -> bool {
    let mut previous = from;
    let (mut shortest, mut longest) = (i64::MAX, 0);
    for at in between.iter().chain([&to]) {
        let step = at.duration_since(previous).as_secs();
        shortest = shortest.min(step);
        longest = longest.max(step);
        previous = *at;
    }
    longest.saturating_mul(4) <= shortest.saturating_mul(5)
}

/// `t` on the German wall clock.
fn wall(t: Timestamp) -> DateTime {
    berlin().to_datetime(t)
}

/// Seconds from `a` to `b` on the German wall clock, so a calendar day is
/// always 86 400; `None` unless `a ≤ b`.
fn civil_seconds(a: Timestamp, b: Timestamp) -> Option<i64> {
    let d: SignedDuration = wall(b).duration_since(wall(a));
    (!d.is_negative()).then(|| d.as_secs())
}
