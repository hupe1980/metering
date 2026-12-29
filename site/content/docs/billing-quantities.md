+++
title = "Billing quantities"
description = "Arbeitsmenge, Spitzenleistung, HT/NT tariff registers, § 14a Modul 3, the AgNes capacity split from 2029, Blindmehrarbeit and Mehr-/Mindermengen."
weight = 8
aliases = ["/docs/tariff-registers/"]
[extra]
group = "Tasks"
seo_title = "Arbeitsmenge, Spitzenleistung and HT/NT tariff registers"
+++

Quantities only — kWh, kW, kvarh, hours; prices are the Preisblatt's.

## Arbeitsmenge and Spitzenleistung

`aggregate(&series, period)` sums the **billable** intervals in the period and
takes the Spitzenleistung as the highest average power of one of them,
`kWh × 3600 ÷ s` — the Jahreshöchstleistung of § 17 Abs. 2 StromNEV. On a grid
coarser than an hour or a non-energy channel it is `None`.

```rust
use metering::prelude::*;

let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();
// The evening's last six hours never arrived.
let slots = day
    .intervals(Resolution::QUARTER_HOUR)
    .take(72)
    .map(|slot| MeterInterval::quarter_hour(slot.start(), dec!(0.5), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>().unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();

let period = aggregate(&series, day).unwrap();
assert_eq!(period.arbeitsmenge, dec!(36));
assert_eq!(period.spitzenleistung_kw, Some(dec!(2)));
assert_eq!(period.spitzenleistung_at, Some(day.start()));
assert_eq!(period.coverage.pct(), Some(dec!(75))); // of the declared day
```

Coverage is against the **declared** period. Import and export are two
channels, so two calls; `sum_by_direction` balances intervals by the direction
their OBIS code names.

**Benutzungsstundenzahl** — `BillingPeriod::benutzungsdauer_h()`, Arbeitsmenge
÷ Spitzenleistung, cut to `BENUTZUNGSDAUER_DP` (§ 17 Abs. 1 StromNEV, Anlage
4). StromNEV expires on 31.12.2028 (`STROMNEV_AUSSERKRAFT`); nothing gates on
the date.

## Netzentgelte from 2029 — AgNes {#agnes}

The BNetzA's *Allgemeine Netzentgeltsystematik Strom* (GBK-25-01-1#3) replaces
the Leistungspreis on the yearly peak by a booked capacity. `billing::agnes`
gives the quantities, never the prices:

| Function | Answers | Tenorziffer |
|---|---|---|
| `exceeds_threshold` | is a point in Niederspannung billed on capacity (> 100 000 kWh a year)? | 8.5 S. 1, 9 |
| `may_return_below_threshold` | three years in a row below: may it go back? | 8.5 S. 11 |
| `mindestbestellkapazitaet` | 15 % of the previous year's Jahreshöchstlast | 8.5 S. 3 |
| `split_at_capacity` | kWh within (AP1) and above (AP2) the Bestellkapazität | 8.6 |

A storage coupled with a generation plant (Tz. 8.7) and, on the Netznutzer's
waiver, interruptible shore power for seagoing ships (Tz. 8.8) book no capacity:
every kWh is AP2, `split_at_capacity` at zero, and the 15 % do not apply.

```rust
use metering::prelude::*;
use metering::billing::agnes::split_at_capacity;

let day = DayBoundary::Strom.day(date(2029, 1, 15)).unwrap();
let slots = day
    .intervals(Resolution::QUARTER_HOUR)
    .enumerate()
    .map(|(i, slot)| {
        let kwh = if i == 48 { dec!(25) } else { dec!(10) }; // 100 kW once, else 40 kW
        MeterInterval::quarter_hour(slot.start(), kwh, QualityFlag::Measured)
    })
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();
let split = split_at_capacity(&series, day, dec!(60)).unwrap();
assert_eq!(split.above, dec!(10));
assert_eq!(split.within, dec!(965));
```

Each quarter-hour is split on its own. A new point that booked nothing gets the
highest load of its first Abrechnungsmonat, which is `aggregate`'s
Spitzenleistung over that month; the capacity a Netzbetreiber derives for an
existing point is its own judgement and not computed here.

## Tariff registers

A `Zaehlzeitdefinition` is ordered windows over months × day group × **local**
time band, each naming a register, with a fallback — the Zweitarif, § 14a
Modul 3, or any definition transmitted over UTILTS. The first matching window
wins. `in_land` books the Land's holidays as Sundays: a holiday matches only an
all-days window.

Instants are read on the Berlin wall clock. On the autumn change 02:00–03:00
occurs twice and both instants book by their wall-clock minute; on the spring
change that hour does not exist, so a window inside it never matches that day.
Validity is judged on the Berlin day, both ends inclusive.

### § 14a Modul 3 {#modul-3}

HT, NT and ST, mandatory for every Netzbetreiber from 1 April 2025 (BNetzA
BK8-22/010-A). HT/NT may be restricted to single quarters (BDEW AWH Modul 3
v1.1, § 2: *"Der Netzbetreiber hat das Wahlrecht, den Gültigkeitszeitraum auf
einzelne Quartale zu beschränken"*); outside them everything books into ST.

```rust
use metering::billing::zaehlzeit::{
    HT, NT, ST, Modul3Conformance, Modul3Context, Quarter, Zaehlzeitdefinition, assess_modul_3,
};
use metering::time::holiday::Bundesland;
use jiff::civil::date;

let zzd = Zaehlzeitdefinition::modul_3(
    "NB-14A-3",
    date(2026, 1, 1),
    (17 * 60, 20 * 60), // HT 17:00–20:00 local
    (22 * 60, 6 * 60),  // NT 22:00–06:00, across midnight
    &[Quarter::Q1, Quarter::Q4],
)
.unwrap()
.in_land(Bundesland::Nw)
.until(date(2026, 12, 31));

assert_eq!(zzd.register_for("2026-01-05T17:00Z".parse()?), Some(HT)); // 18:00 MEZ
assert_eq!(zzd.register_for("2026-01-05T02:00Z".parse()?), Some(NT));
assert_eq!(zzd.register_for("2026-07-06T16:00Z".parse()?), Some(ST)); // Q3

let assessment = assess_modul_3(&zzd, &Modul3Context::new().at_a_conforming_delivery_point());
assert_eq!(assessment.verdict, Modul3Conformance::Conforms);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`assess_modul_3` checks the AWH rules — three reachable registers covering
every instant, HT ≥ 2 h on every day class, identical windows across whole
billed quarters, at least two, one calendar year — and the `Modul3Context`
preconditions (Modul 1, iMSys, no RLM). An unstated precondition is `Unknown`.
Price corridors and the publication deadline are not checked.

### Splitting energy

`split_energy` books each billable interval of a series into its register;
`Σ per_register + Σ straddling + Σ unassigned` is the billable energy exactly.
An interval across a band boundary is `straddling`.

```rust
use metering::billing::zaehlzeit::{HT, Zaehlzeitdefinition};
use metering::prelude::*;

// HT from 06:30: the hour from 06:00 local holds both registers.
let zzd = Zaehlzeitdefinition::ht_nt("NB-1", date(2026, 1, 1), 6 * 60 + 30, 22 * 60)?;
let across = MeterInterval::hour("2026-01-05T05:00Z".parse()?, dec!(1), QualityFlag::Measured)?;
let midday = MeterInterval::hour("2026-01-05T09:00Z".parse()?, dec!(3), QualityFlag::Measured)?;
let series = Series::new(Resolution::Hour, DayBoundary::Strom, vec![across, midday])?;

let split = zzd.split_energy(&series).unwrap();
assert_eq!(split.per_register[HT], dec!(3));
assert_eq!(split.straddling.len(), 1);
assert!(!split.is_complete());
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Blindmehrarbeit

`Blindmehrarbeit = max(0, Blindarbeit − ratio × Wirkarbeit)`. The ratio is the
Netzbetreiber's (§ 17 Abs. 1 StromNEV); `ReactiveLimit::HALF` and
`COS_PHI_0_9` are the published practice, neither a default.

```rust
use metering::billing::reactive::{ReactiveBalance, ReactiveLimit};
use metering::dec;

let b = ReactiveBalance::new(dec!(100000), dec!(62000), ReactiveLimit::HALF).unwrap();
assert_eq!(b.blindmehrarbeit_kvarh(), dec!(12000.0));

let strict = ReactiveBalance::new(dec!(100000), dec!(62000), ReactiveLimit::COS_PHI_0_9).unwrap();
assert_eq!(strict.blindmehrarbeit_kvarh(), dec!(13570.0000));
```

## Mehr-/Mindermengen, losses, forecast

| Item | Computes | Basis |
|---|---|---|
| `ImbalanceSaldo` | metered − **bilanzierte** energy, annual; a Mehrmenge is credited, a Mindermenge invoiced (Netzbetreiber's side) | GPKE (BK6-24-174) Kap. 8.4; GaBi Gas 2.1 Tenorziffer 3a |
| `NetworkLosses` | Σ Einspeisung − Σ Entnahme over a grid area; an indicator, not a settlement quantity | § 22 Abs. 1 EnWG |
| `project_annual_consumption`, `project_annual_slp` | a year from a partial one, by daily rate (optionally prior-year shaped) or SLP-weighted; a missing slot lowers coverage, not the rate | — |
| `wape`, `mase`, `annual_energy_error` | forecast accuracy against metered values; no prediction interval | — |
