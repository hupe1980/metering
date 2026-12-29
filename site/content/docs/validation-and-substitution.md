+++
title = "Validation and substitution"
description = "Validate a Lastgang and form Ersatzwerte after the VDE FNN chains (MVE and MVP ids) or MeteringCode 2006, with MSCONS codes and a backtest."
weight = 6
aliases = ["/docs/validation/", "/docs/substitute-values/"]
[extra]
group = "Tasks"
seo_title = "Ersatzwertbildung and Plausibilisierung in Rust (VDE FNN)"
+++

1. `validate(&series, &rules)` → `Report`: findings, the rules that ran,
   coverage of the declared period, a grade.
2. `substitute(&series, &report, &policy)` → `Filled`: the repaired series, one
   `Substitute` per slot, and the spans it refused.

## Validation

`Rules::strom(period, now, capacity_kw)`, `Rules::gas(…)` and
`Rules::new(sparte, …)` are presets. The period is the one the series is
**declared** to cover, so a gap at its head or tail is found.

| `Rule` | Severity | Catches | Runs | Basis |
|---|---|---|---|---|
| `Gap` | error | a slot of the period with no value | always | MeteringCode 2006 A7.1.2.1/A7.1.2.2 |
| `NonBillable` | error | a `Faulty` or `Unknown` value | always | A7.1.2.3 |
| `Negative` | error | a negative quantity | on; `without_negative()` | Codeliste OBIS 2.5c § 2.1 |
| `Capacity` | error | average power above the plant capacity | with a `capacity_kw` | A7.2 |
| `Future` | blocking | a slot not yet ended at `now` | always | — |
| `Laengsvergleich` | blocking | Σ load curve ≠ register advance beyond a `Tolerance` | opt-in: `laengsvergleich(start, end, tol)`; `Tolerance::MVP007` is 1,49 kWh a month | A7.2; VDE FNN MVP007; Elexon BSCP502 App. 4.1.5 |
| `OutsidePeriod` | warning | data outside the declared period | always | — |
| `ZeroRun` | warning | zeros for at least a set duration | on; `without_zero_run()` | A7.2 |
| `Stale` | warning | a non-zero value frozen over a window | Strom preset; `stale(…)` | pvanalytics `stale_values_diff` |
| `Spike` | warning | a value far from its neighbours (Hampel, MAD floor) | on; `without_spike()` | A7.2 |
| `Seasonal` | warning | a value far from the same slot on comparable days | opt-in: `seasonal(land, days)` | A7.2 |

The basis is VDN *MeteringCode 2006*, Anlage 7. It names the checks, not their
limits, so every threshold is a setter on `Rules` with a documented preset.

**The VDE FNN checks.** `Plausibility` names the eleven `MVP` ids of the
Hinweis for the Messwertverarbeiter, so a stored result can say which check it
is; `Plausibility::rule` gives the `Rule` that runs it:

| `Plausibility` | Kap. | Check | Here |
|---|---|---|---|
| `MVP001` | 2.2.1 | every expected value arrived | `Gap` |
| `MVP002`–`MVP005` | 2.3.1.1 | zeros under a stillgelegt or gesperrt device; its removal or Sperrzählerstand held | not run: needs the device state and its readings |
| `MVP006` | 2.3.1.1 | a Korrekturenergiemenge is not zero | not run: no Korrekturenergiemenge is modelled |
| `MVP007` | 2.3.1.1 | Längsvergleich, low voltage, 1,49 kWh a month | `Laengsvergleich` with `Tolerance::MVP007` |
| `MVP008`, `MVP009` | 2.3.1.1 | Längsvergleich, medium and high voltage | the Hinweis states no limit yet: *"wird eine maximale Abweichung nach Einführung von iRLM ergänzt"* |
| `MVP010` | 2.3.1.1 | old and new MSB's readings agree at a change | not run: needs both readings |
| `MVP011` | 2.3.2.1 | a difference the MV forms is not negative | `to_lastgang` refuses a backwards register as an `Anomaly` |

**Grade**: `A` no findings, `B` warnings only, `C` errors (repairable by
substitution), `F` anything blocking. `Report::evaluated` lists the rules that
ran and `skipped()` the rest, so "found nothing" and "never looked" differ.

```rust
use metering::prelude::*;
use metering::vee::validation::{Grade, Rule};

let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
let slots = day
    .intervals(Resolution::QUARTER_HOUR)
    .enumerate()
    .map(|(i, slot)| {
        let kwh = if i == 40 { dec!(-0.3) } else { dec!(1.2) };
        MeterInterval::quarter_hour(slot.start(), kwh, QualityFlag::Measured)
    })
    .collect::<Result<Vec<_>, _>>().unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();

let report = validate(&series, &Rules::strom(day, "2026-07-01T00:00Z".parse()?, None));
assert_eq!(report.grade(), Grade::C);
assert_eq!(report.by_rule(Rule::Negative).count(), 1);
assert!(report.skipped().contains(&Rule::Capacity)); // no capacity given
assert!(report.skipped().contains(&Rule::Seasonal)); // opt-in
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Report::coverage` counts delivered intervals; `BillingPeriod::coverage`
counts billable ones.

## Substitution

`substitute` replaces every slot an **error** finding covers and nothing else.
Each substitute records its method, the MSCONS `STS+Z32` method code, the
`STS+Z40` reason, the gap length, its reference instants, the original value of
a rejected slot, and — on the Strom chain — its VDE FNN procedure id.

### Strom: the VDE FNN chain

`Policy::strom(calendar, reason)` follows the Lastgang chain of the VDE FNN
Hinweis *Regelwerk zur Plausibilisierung, Ersatzwertbildung und Berechnung
durch den Messwertverarbeiter (MV)*, V1.0, December 2026, which supplements
VDE-AR-N 4400. The first procedure that applies fills the gap:

| Prio | `Procedure` | When | Fills with |
|---|---|---|---|
| 1 | `MVE001`, `MVE002` | `Policy::state(from, to, Decommissioned \| Blocked)` | zero |
| 3 | `MVE004`–`MVE007` | two register readings around the gap (`Policy::anchor`) | the rest energy over the weekday shape, or evenly |
| 4 | `MVE008` | at most 7 missing quarter-hours, MSB values on both sides | linear interpolation |
| 5.1 | `MVE009`–`MVE012` | one whole missing day | Einspeisegang: the day before or after; Lastgang: the same weekday a week before or after, unless either day is a holiday |
| 5.2 | `MVE013`, `MVE014` | more than 7 complete days of history | the daily average less the day's MSB values, shaped like the same weekday up to 4 weeks away (Einspeisegang: the day next to the gap) |
| 5.3 | `MVE015` | otherwise, with `Policy::forecast(from, annual)` | the Jahresenergieprognose spread evenly over the year's quarter-hours |
| — | `MVE031` | nothing applies | zero |

- **Before, then after.** The values before a gap serve first; those after only
  where the values before do not (`MVE013` before `MVE014`).
- **Lastgang or Einspeisegang** comes from the series' channel (OBIS value group
  C = 2 is an Einspeisegang); without a channel the Lastgang rules apply.
- **References** are MSB values only: measured or corrected, not rejected, not
  in an outage or a stated device state. A reference day must be as long as the
  gap day (no clock change between them).
- **The holidays** are yours: `Fristenkalender::new(days)` takes the holidays
  of the BDEW-Fristenkalender, which the Hinweis names without listing.

**Where the Hinweis is silent or ambiguous**, the crate reads it this way:

- **History for Prio 5.2.** Step 1 asks for *"min. 7 Tage"*, the heading for
  *"vorliegenden Werten (>7 Tage)"*, and Prio 5.3 covers *"zu wenig vorliegende
  Werte (≤ 7 Tage)"*: more than 7 complete days.
- **The daily average** is formed over complete days: every slot an MSB value,
  none in a stated device state.
- ***zeitgleiche Werte*** are those at the same position of a day of the same
  length; a day of another length (a clock change) is no reference.
- **A shape that sums to zero** is used as it is: the Skalierungsfaktor is
  undefined, and the shape says nothing flows.
- **The day's values** subtracted from the average are the MSB's; substitutes
  an earlier priority formed are not.
- **An edge gap of up to 7 values**, which cannot be interpolated, goes to
  Prio 5.2 like a longer one.

### Strom register readings: the Zählerstand chain

`substitute_readings(&readings, &needed, &ReadingPolicy::strom(reason))` forms
every reading of one register missing at an instant market communication needs,
by Kap. 3.2.4 of the same Hinweis. A reading present at a needed instant is
kept, an implausible one too: the Hinweis reclaims it and forms no substitute.

| Prio | `Procedure` | Input | Forms |
|---|---|---|---|
| 1 | `MVE016`, `MVE017` | `decommissioned(removal)`, `blocked(sperre, until)` | the removal reading from its instant on; the Sperrzählerstand up to `until` |
| 3 | `MVE019` | `tariff_sum(registers)` | the sum of an iMS's multi-tariff registers at the instant, Fehlerregister included |
| 3 | `MVE020`, `MVE021` | `tariff_advance(registers)` | an mME reading: the last one plus the advance of the tariff sum, else the next less it |
| 4 | `MVE022`, `MVE023` | `load(lastgang)` | the last reading plus the Lastgang energy since, else the next less the energy until it |
| 5 | `MVE024` | — | at most 7 missing readings between two (`short`), linearly |
| 6.1 | `MVE025`, `MVE026` | — | the daily average of readings more than 90 and at most 366 days apart, per day |
| 6.2 | `MVE027`, `MVE028` | `forecast(from, annual)` | the Jahresenergieprognose's daily share, per day |
| 7 | `MVE029` | `new_plant()` | zero, for a new plant's first reading |
| — | `MVE031` | — | the previous value (*Null-Differenz*); with none, the instant is refused |

```rust
use jiff::civil::date;
use metering::dec;
use metering::prelude::*;
use metering::series::reading::MeterReading;
use metering::vee::substitute::{Procedure, ReadingPolicy, SubstitutionReason, substitute_readings};

// The Hinweis's example: a forecast of 19 000 kWh for 2025, the reading of
// 1 October known, 1 September missing — 2203,802 − 30 × 19000/365.
let midnight = |d| DayBoundary::Strom.day(d).unwrap().start();
let known = [MeterReading::measured(midnight(date(2025, 10, 1)), dec!(2203.802))];
let policy = ReadingPolicy::strom(SubstitutionReason::CommunicationFailure)
    .forecast(date(2025, 1, 1), dec!(19000))?;
let filled = substitute_readings(&known, &[midnight(date(2025, 9, 1))], &policy)?;
assert_eq!(filled.substitutes[0].procedure, Procedure::ReadingForecastAfter); // MVE028
assert_eq!(filled.substitutes[0].value.round_dp(3), dec!(642.158));
# Ok::<(), Box<dyn std::error::Error>>(())
```

- **Before, then after**, as for the Lastgang: each procedure forms from the
  reading before (*fehlender Endwert*), else from the one after (*fehlender
  Anfangswert*), a negative result taken as zero where the Hinweis says so
  (`MVE021`, `MVE026`, `MVE028`).
- **Only the MSB's readings** anchor: a formed reading is never the base of
  another, and a formed reading outside the billable readings around it is
  not used — the next procedure tries, as the Hinweis asks of a formed value a
  later MSB value undercuts.
- **The Lastgang** is complete first (Kap. 3.2.1); `MVE022` needs every slot
  between the two instants billable. Multi-tariff registers need every
  register at each instant read, and an OBIS code each.

**Where the Hinweis is silent or ambiguous**, the crate reads it this way:

- **90 days.** The body of Prio 6.1 says *"mindestens 90 Tagen"*, the
  headings *">90 Tage"* and *"≤90 Tage"*. The headings agree, so exactly 90
  days is Prio 6.2.
- **The Ermittlungszeitraum** runs from the anchor reading at most 366 days
  away from the gap, to the farthest reading inside it.
- **Interpolation is by position where the instants are evenly spaced**: the
  Hinweis's example divides October to February into equal quarters though the
  months differ in length. Where the longest step is more than a quarter longer
  than the shortest, the crate divides by time instead.
- **Days are calendar days** of German time; 1 March to 1 April 2026 is 31
  days across the clock change, as the example counts.
- **The forecast's share** of a day is that calendar year's forecast over its
  days; a span across a new year or a new forecast is summed per part, and
  rounded once at the end (the example's *"52,054"* is cut for print: its
  results need 19000/365 unrounded).
- **The forecast example** has readings 151 days apart, so its own text
  selects Prio 6.1. The text wins: the table alone gives `MVE026` 0 and
  `MVE025` 17087,940. With a Sperre in the window, which rules Prio 6.1 out,
  it gives the printed 642,158 and 16166,429.

### Each policy fills its own commodity

`Policy::strom`, `Policy::metering_code` and `ReadingPolicy::strom` take
electricity, `Policy::gas` takes gas. A series or register whose OBIS code belongs
to another commodity is an error that names the code. No source defines a
substitution for heat or water, so there is no policy for them. A series without
a code is taken at your word.

An anchor must be on the register the series was formed from. For gas that is the
same quantity, status and direction: `7-0:13.2.0` anchors `7-0:99.23.17`, a
Betriebsvolumen or an Einspeisung register does not.

### What the crate names but does not form

`Procedure` holds every `MVE` id of the Hinweis, so a value another
Messwertverarbeiter formed can be read and written. Some ids are named but
never formed here: `MVE003` and `MVE018` relabel a provisional value whose
deadline expired — yours to apply. `MVE030` (a Pauschalanlage's
Korrekturenergiemenge, Kap. 3.2.5), `MVE032` (the highest Leistungswert,
Kap. 3.2.7) and `MVE033`–`MVE040` (a negative energy, a missing formula,
parameter or datum, Kap. 4 and 5) work on the Netzbetreiber's formulas, which
the crate does not hold. `Procedure::method` says how each is reported;
`Method::Calculated` has no `STS+Z32` code.

### Gas: the MeteringCode chain

`Policy::gas(land, reason)` follows VDN MeteringCode 2006;
`Policy::metering_code(land, reason)` is the same chain for Strom:

| Situation | Method | Strom | Gas |
|---|---|---|---|
| gap ≤ 2 h, validated measured values on both sides | `Interpolation` | `Z92` | `Z92` |
| longer gap, or a gap at the edge of the data | `Vergleichswert` — mean of the same slot on the previous same-day-type days | `ZJ2` | `Z95` |
| gas only, chosen explicitly (`Policy::hold`) | `Hold` — the last measured value | — | `Z93` |
| a confirmed supply interruption (`Policy::outage`) | `Zero` | — | — |

- **2-hour line, two methods**: MeteringCode 2006 A8.2.2.1 (interpolation from
  checked values) and A8.2.2.2: *"Bei größeren Lücken (>2 Stunden) ist das
  Vergleichswertverfahren anzuwenden."* § 55 Abs. 2 Z 1 ElWG (AT) draws the
  same line. Inclusive; `Policy::short` sets it.
- **Comparable days**: the previous days of the same day class in the Land (a
  holiday counts as a Sunday), three by default (`Policy::days`), from the
  series or `Policy::history`, which must be of the same channel, resolution
  and day boundary.
- **References** are only validated measured values, the window anchored at the
  gap start.
- **Zeros** only for an established outage (A7.1.2.2). `Policy::hold` refuses
  any Sparte but gas, the only one with a code for it.
- **No applicable method**: the slot is refused with its reason
  (`NoComparableHistory`, `NoHeldValue`, …).

The reason is a `SubstitutionReason` (`STS+Z40`, MSCONS MIG 2.5), stated by the
caller. A value rejected by a plausibility rule carries `ZA1` *Messwert
unplausibel* instead.

### Measuring a policy

`backtest` hides measured values span by span, fills each with a policy, and
reports the hidden energy, the filled energy, the methods, the largest slot error
or the refusal. Run two policies over the same spans to compare the methods; the
`masked_gaps` example does that for several gap lengths. A span must lie on the
slot grid and cover only measured values, or it is refused.

```rust
use metering::prelude::*;
use metering::time::holiday::Bundesland;
use metering::vee::substitute::{backtest, Method, Procedure, SubstitutionReason};

let june = DayBoundary::Strom.month(2026, 6).unwrap();
let slots = june
    .intervals(Resolution::QUARTER_HOUR)
    .enumerate()
    .map(|(i, slot)| MeterInterval::quarter_hour(slot.start(), Decimal::from(i % 96 / 8), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>()?;
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
let rules = Rules::strom(june, "2026-07-01T00:00Z".parse()?, None);
let reason = SubstitutionReason::CommunicationFailure;
let fnn = Policy::strom(Fristenkalender::default(), reason);
let metering_code = Policy::metering_code(Bundesland::Be, reason);

// Two hours hidden: more than 7 quarter-hours, so the FNN chain takes the daily
// average shaped like last week, where the MeteringCode chain interpolates.
let hour = series.as_slice()[10 * 96 + 70].from();
let spans = [(hour, hour + SignedDuration::from_hours(2))];
let a = backtest(&series, &rules, &fnn, &spans)?;
let b = backtest(&series, &rules, &metering_code, &spans)?;
assert_eq!(a[0].methods, [Method::Vergleichswert]);
assert_eq!(b[0].methods, [Method::Interpolation]);
assert_eq!(a[0].error(), Some(Decimal::ZERO)); // the day repeats, so the shape is exact
assert!(b[0].error().unwrap() != Decimal::ZERO); // a straight line misses the steps
# Ok::<(), Box<dyn std::error::Error>>(())
```

A backtest measures a policy on your data; it does not make the policy fit for
a purpose.

### The register anchor

Two register readings bracketing the gap (`Policy::anchor`) scale the
substitutes so the series sums to the register advance **exactly** —
MeteringCode A8.2.2.2 *Skalierung*, FNN Prio 3 (`MVE004`–`MVE007`). Each share is
cut down to `SUBSTITUTE_DP`, and the units left over go to the shares that lost
most, so no share turns negative. A zero (an outage, a device state) stays zero.
Both readings must be billable and on the register of the series, or the anchor
is refused; one the gap cannot use leaves the fill as it is without an anchor
and is reported. If no slot can take the missing energy, the report says how much
(`RefusalReason::AnchorUnmet`).

```rust
use metering::prelude::*;
use metering::vee::substitute::{Procedure, SubstitutionReason};

let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
let at = |i: i64| day.start() + SignedDuration::from_mins(15 * i);
let slots = (0..96)
    .filter(|i| !(40..44).contains(i)) // one hour missing
    .map(|i| MeterInterval::quarter_hour(at(i), dec!(1), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>().unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();
let report = validate(&series, &Rules::strom(day, "2026-07-01T00:00Z".parse()?, None));

// The register advanced 6 kWh over 09:30–11:30 local. Four measured slots hold
// 4 kWh, so the four substitutes share the other 2 kWh — evenly, as one day of
// data holds no weekday shape (MVE005).
let policy = Policy::strom(Fristenkalender::default(), SubstitutionReason::CommunicationFailure)
    .anchor(MeterReading::measured(at(38), dec!(100)), MeterReading::measured(at(46), dec!(106)))
    .unwrap();
let filled = substitute(&series, &report, &policy).unwrap();

let substituted: Decimal = filled.substitutes.iter().map(|s| s.value).sum();
assert_eq!(substituted, dec!(2));
assert!(filled.substitutes.iter().all(|s| s.scaled));
assert_eq!(filled.substitutes[0].procedure, Some(Procedure::RegisterEvenBefore));
# Ok::<(), Box<dyn std::error::Error>>(())
```

A filled series is an ordinary `Series`: re-validate it, then resample.

Whether a meter's values may be billed at all depends on its
[Eichfrist](@/docs/eichfrist.md).
