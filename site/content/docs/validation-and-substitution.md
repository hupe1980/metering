+++
title = "Validation and substitution"
description = "Plausibilisierung, Ersatzwertbildung and the Eichfrist: validation rules and grade, substitution with MSCONS codes, a backtest that measures substitutes against hidden values, and until when a meter's values may be billed (MessEV §§ 34, 35, Anlage 7)."
weight = 6
aliases = ["/docs/validation/", "/docs/substitute-values/"]
[extra]
group = "Tasks"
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
| `Laengsvergleich` | blocking | Σ load curve ≠ register advance beyond a tolerance | opt-in: `laengsvergleich(start, end, tol)` | A7.2; Elexon BSCP502 § 4.1.5 |
| `OutsidePeriod` | warning | data outside the declared period | always | — |
| `ZeroRun` | warning | zeros for at least a set duration | on; `without_zero_run()` | A7.2 |
| `Stale` | warning | a non-zero value frozen over a window | Strom preset; `stale(…)` | pvanalytics `stale_values_diff` |
| `Spike` | warning | a value far from its neighbours (Hampel, MAD floor) | on; `without_spike()` | A7.2 |
| `Seasonal` | warning | a value far from the same slot on comparable days | opt-in: `seasonal(land, days)` | A7.2 |

The basis is VDN *MeteringCode 2006*, Anlage 7. It names the checks, not their
limits, so every threshold is a setter on `Rules` with a documented preset.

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
`STS+Z40` reason, the gap length, its reference instants, and the original
value of a rejected slot.

| Situation | Method | Strom | Gas |
|---|---|---|---|
| gap ≤ 2 h, validated measured values on both sides | `Interpolation` | `Z92` | `Z92` |
| longer gap, or a gap at the edge of the data | `Vergleichswert` — mean of the same slot on the previous same-day-type days | `ZJ2` | `Z95` |
| gas only, chosen explicitly (`Policy::hold`) | `Hold` — the last measured value | — | `Z93` |
| a confirmed supply interruption (`Policy::outage`) | `Zero` | — | — |

- **2-hour line, two methods**: MeteringCode 2006 A8.2.2.1 (interpolation from
  checked values) and A8.2.2.2 (Vergleichswertverfahren); § 55 Abs. 2 Z 1 ElWG
  (AT) and CPUC VEE Rev. 2.0 § 4.1 draw the same line. Inclusive;
  `Policy::short` sets it.
- **Comparable days**: the previous days of the same day class in the Land (a
  holiday counts as a Sunday), three by default (`Policy::days`), from the
  series or `Policy::history`.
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
use metering::vee::substitute::{backtest, Method, SubstitutionReason};

let june = DayBoundary::Strom.month(2026, 6).unwrap();
let slots = june
    .intervals(Resolution::QUARTER_HOUR)
    .enumerate()
    .map(|(i, slot)| MeterInterval::quarter_hour(slot.start(), Decimal::from(i % 96 / 8), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>()?;
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
let rules = Rules::strom(june, "2026-07-01T00:00Z".parse()?, None);
let default = Policy::strom(Bundesland::Be, SubstitutionReason::CommunicationFailure);
let vergleichswert = default.clone().short(SignedDuration::ZERO);

let hour = series.as_slice()[10 * 96 + 70].from();
let spans = [(hour, hour + SignedDuration::from_hours(2))];
let a = backtest(&series, &rules, &default, &spans)?;
let b = backtest(&series, &rules, &vergleichswert, &spans)?;
assert_eq!(a[0].methods, [Method::Interpolation]);
assert_eq!(b[0].methods, [Method::Vergleichswert]);
assert_eq!(b[0].error(), Some(Decimal::ZERO)); // the day repeats, so the comparable days are exact
assert!(a[0].error().unwrap() != Decimal::ZERO); // a straight line misses the steps
# Ok::<(), Box<dyn std::error::Error>>(())
```

A backtest measures a policy on your data; it does not make the policy fit for
a purpose.

### The register anchor

Two register readings bracketing the gap (`Policy::anchor`) rescale the
substitutes so the series sums to the register advance **exactly** —
MeteringCode A8.2.2.2 *Skalierung*, Elexon BSCP502 § 4.2, NL Meetcode § 5.4.3.
One cut to `SUBSTITUTE_DP`; the remainder goes on the last substitute.

```rust
use metering::prelude::*;
use metering::time::holiday::Bundesland;
use metering::vee::substitute::SubstitutionReason;

let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
let at = |i: i64| day.start() + SignedDuration::from_mins(15 * i);
let slots = (0..96)
    .filter(|i| !(40..44).contains(i)) // one hour missing
    .map(|i| MeterInterval::quarter_hour(at(i), dec!(1), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>().unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();
let report = validate(&series, &Rules::strom(day, "2026-07-01T00:00Z".parse()?, None));

// The register advanced 6 kWh over 09:30–11:30 local. Four measured slots hold
// 4 kWh, so the four substitutes are scaled to share the other 2 kWh.
let policy = Policy::strom(Bundesland::Be, SubstitutionReason::CommunicationFailure)
    .anchor(MeterReading::measured(at(38), dec!(100)), MeterReading::measured(at(46), dec!(106)))
    .unwrap();
let filled = substitute(&series, &report, &policy).unwrap();

let substituted: Decimal = filled.substitutes.iter().map(|s| s.value).sum();
assert_eq!(substituted, dec!(2));
assert!(filled.substitutes.iter().all(|s| s.scaled));
# Ok::<(), Box<dyn std::error::Error>>(())
```

A filled series is an ordinary `Series`: re-validate it, then resample.

## Eichfrist

A value from a device past its Eichfrist may not be billed (MessEG § 37 Abs. 1).
`vee::eichfrist` computes the span from the device kind and the start.

| Input | Rule |
|---|---|
| `Messgeraet` — the MessEV Anlage 7 kind, coded by Ordnungsnummer (`"6.3"`); `name()` lists every kind and flow bound of the row | its period: 8 years for an electronic meter, 5 for a gas meter, none for an SMGW |
| `Eichfrist` — `Jahre`, `Monate`, `Unbefristet` | for a kind Anlage 7 does not list: `Eichfrist::STANDARD`, two years (§ 34 Abs. 1) |
| `Fristbeginn` | the Eichung day, the placing on the market, the marking year, or a re-verification |
| `with_extension(last_day)` | MessEV § 35: the authority extended the lot's Eichfrist to this day; call again for a follow-up extension |
| `ended_early(at)` | MessEG § 37 Abs. 2: the instant the device lost its Eichfrist |
| `with_application(applied, checked)` | MessEG § 38: applied for ten weeks before the end, covered until the check |

A period of a year or more ends on 31 December, a shorter one at the month's
end (MessEV § 34 Abs. 2 and 3). A late re-verification counts from the old
end; it restarts on the day of Eichung only after more than a year of disuse.
The marking year fixes a year, not a day: with a period in months that is not
whole years it is refused (`MarkingYearAmbiguous`), and you pass the day.

The span says why. `start()` gives a `Beginn`: the `event_day` the period runs
from (not itself counted, § 187 Abs. 1 BGB) and its `rule`; `end_rule()` the
`Endregel`. Each rule has a German `name()` and a `citation()`
("MessEV § 34 Abs. 1 Satz 3", always spelled „Satz"). `latest_application_day()`
is the last day an application for Eichung is timely, `application_timely()` the
outcome of the one you recorded. Whether a lot is extended is the authority's
decision on a sample; record the extension before an application, because it
moves the § 38 deadline.

```rust
use metering::prelude::*;
use metering::vee::eichfrist::{Endregel, Fristbeginn, Gueltigkeit, Messgeraet};

// An electronic meter marked 2026, re-verified late on 15 March 2035.
let g = Gueltigkeit::new(
    Messgeraet::ElektronischerZaehler,
    Fristbeginn::Nacheichung {
        eichung: date(2035, 3, 15),
        bisheriges_ende: date(2034, 12, 31),
        ungenutzt: false,
    },
)?;
assert_eq!(g.last_day(), Some(date(2042, 12, 31))); // not 2043
let start = g.start().unwrap();
assert_eq!(start.event_day, date(2034, 12, 31)); // the old last day
assert_eq!(start.rule.citation(), "MessEV § 34 Abs. 1 Satz 3");

// Coverage is judged at Berlin midnight: the last quarter-hour of 2042 is in.
let slot = DayBoundary::Strom.day(date(2042, 12, 31)).unwrap().end();
assert!(g.covers_interval(slot - SignedDuration::from_mins(15), slot));
assert!(!g.covers(slot));

// The authority extends the lot to 2047 (MessEV § 35); a follow-up is another call.
let g = g.with_extension(date(2047, 12, 31))?;
assert!(g.covers(slot));
assert_eq!(g.end_rule(), Some(Endregel::Verlaengerung));
# Ok::<(), Box<dyn std::error::Error>>(())
```

A Heizkostenverteiler has no Eichfrist (`ObisCode::is_heat_cost_allocator`).
