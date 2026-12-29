+++
title = "Electricity allocation and energy sharing"
description = "Allocate electricity under §§ 42b and 42c EnWG in Rust: plant credits and member demand per quarter-hour, the UTILTS Berechnungsformel, archived settlements."
weight = 13
aliases = ["/docs/virtual-meters/", "/docs/sessions-and-allocation/"]
[extra]
group = "Specialised"
seo_title = "§ 42b and § 42c EnWG energy sharing in Rust"
+++

## The Berechnungsformel

A Marktlokation that is not one Messlokation is computed by a formula the
Netzbetreiber transmits (UTILTS AHB 1.1, MIG 1.1e, PID 25001).
`allocation::formula::Formula` is that vocabulary and its evaluator; parsing
the message is the EDIFACT layer's job. Each Rechenschritt is one of:

| `Step` | Operators | Value per interval |
|---|---|---|
| `Sum` | Z69 Addition / Z70 Subtraktion | `Σ ±operand` |
| `Quotient` | one Z81 Dividend, one Z80 Divisor | `dividend ÷ divisor`, cut toward zero to `FORMULA_QUOTIENT_DP` |
| `Product` | Z82 Faktor | `Π operand` |
| `Positive` | one Z83 Positivwert | `max(0, step)` |

An operand is another step or a Messlokation, whose Z87 Energieflussrichtung
selects the **register** (never a sign) and whose loss and split factors apply
first. A zero divisor gives 0 for that interval, reported — BDEW AWH
*Beispiele von Berechnungsformeln für das Solarpaket 1*: *"Ist die Energiemenge
einer Marktlokation zugeordneten Messlokation = 0, so ist auch der Verbrauch der
Marktlokation auf 0 zu setzen."* `Formula::new` refuses a missing or
self-referencing step, a cycle, an empty step, and an unreferenced step.

```rust
use metering::allocation::formula::{Formula, SplitFactor};
use metering::{DayBoundary, Direction, MeloId, MeterInterval, QualityFlag, Resolution, Series};
use jiff::Timestamp;
use metering::dec;

let plant: MeloId = "DE0001234567890000000000000000001".parse().unwrap();
let tenant: MeloId = "DE0001234567890000000000000000002".parse().unwrap();
let noon: Timestamp = "2026-06-01T12:00Z".parse()?;
let one = |kwh| {
    let iv = MeterInterval::quarter_hour(noon, kwh, QualityFlag::Measured).unwrap();
    Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, vec![iv]).unwrap()
};
let (generation, consumption) = (one(dec!(100)), one(dec!(20)));

// AWH Beispiel 1: MaLo Verbrauch = Pos(MeLo2 Verbrauch − 10 % MeLo1 Erzeugung).
let formula = Formula::constant_share(tenant, plant, SplitFactor::new(dec!(0.1)).unwrap()).unwrap();
let out = formula
    .eval(|melo, direction| match (*melo == plant, direction) {
        (true, Direction::Export) => Some(&generation),
        (false, Direction::Import) => Some(&consumption),
        _ => None,
    })
    .unwrap();
assert_eq!(out.series.as_slice()[0].value(), dec!(10.0));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## § 42b — Gemeinschaftliche Gebäudeversorgung

Supply the requested electricity window, plant export, and each participant’s
import in kWh to `community::allocate`. Bind each profile to its contracted
MeLo and direction before calling. A named OBIS channel must indicate active
electricity in kWh and agree with the source's direction. A differenced series
may retain its original register code. A fault register, a power maximum, gas
volume or opposite direction yields `QuarterError::WrongChannel`. Unlabelled
projections rely on the caller's binding. Use one recorded agreement covering
the whole window.

The allocator checks every elapsed quarter in `[from, to)`. A Berlin clock-change
day has 92 or 100 quarters. A measured zero and a billable Ersatzwert both
count. Matching gaps, hourly profiles, and faulty or unknown values refuse the
allocation. `AllocationError::Unavailable` identifies the plant or participant
and the earliest failing instant. Ties select the plant first, then the lowest
participant ID. Observations outside the requested window do not enter the result.

| Agreement key | Nominal share |
|---|---|
| `Constant` | Generation times the agreed factor (UTILTS ZG6, AWH example 1) |
| `Proportional` | Generation weighted by positive consumption (AWH example 3) |
| `EqualShares` | Equal weights (§ 42b Abs. 5 Satz 3 EnWG) |
| `Cascading` | Re-offer unused energy according to the contracted weights |

For proportional and equal keys, choose where to truncate to six places toward
zero. `ShareRounding::Fraction` cuts the fraction before multiplying by the pool,
as in the Berechnungsformel. `ShareRounding::Quantity` cuts the nominal kWh.
Each participant’s consumption caps its credit. Any uncredited generation
remains in the residual. The constant key multiplies by its agreed factor
exactly, with no cut; a cascading key truncates each quantity it offers.

So a credited quantity has at most six places only under `Quantity` and for a
cascade. Under `Fraction` it carries six plus the pool's places, under a
constant key the pool's plus the factor's, and a share capped at consumption
carries the consumption's own. Store them at full scale and round once where
the bill is made. `metering::precision::ALLOCATION_DP` and
`FORMULA_QUOTIENT_DP` name the two cuts, if you want to assert them at
start-up.

`allocate` returns an `Allocation`, which you index like its rows. It also
records the window and the rounding it was computed under, and holds exact
totals over the window: per participant (`consumption`, `allocated`,
`net_grid_draw`) and for the plant (`generation`, `pool`, `allocated`,
`residual`). A month is settled in one call; sum nothing yourself. A total
that a `Decimal` cannot hold refuses with `AllocationError::TotalOverflow`
naming the plant or the participant. It is never rounded to fit. With
`serde`, an `Allocation` stores its window, rounding and rows, and reading it
back recomputes the totals.

```rust
use metering::allocation::community::{AllocationKey, ShareRounding, allocate};
use metering::{DayBoundary, MeloId, MeterInterval, QualityFlag, Resolution, Series};
use metering::dec;

let window = ("2026-06-01T12:00Z".parse()?, "2026-06-01T12:15Z".parse()?);
let one = |kwh| {
    let iv = MeterInterval::quarter_hour(window.0, kwh, QualityFlag::Measured)?;
    Ok::<_, Box<dyn std::error::Error>>(Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, vec![iv])?)
};
let plant = one(dec!(10))?;
let imports = [one(dec!(4))?, one(dec!(4))?, one(dec!(4))?];
let ids: [MeloId; 3] = [
    "DE0001234567890000000000000000001".parse()?,
    "DE0001234567890000000000000000002".parse()?,
    "DE0001234567890000000000000000003".parse()?,
];
let participants: Vec<_> = ids.into_iter().zip(&imports).collect();
let out = allocate(window, &plant, &participants, &AllocationKey::EqualShares, ShareRounding::Quantity)?;
let row = &out[0];
assert_eq!(row.shares[0].allocated, dec!(3.333333));
assert_eq!(row.residual, dec!(0.000001));
assert_eq!(row.allocated() + row.residual, row.pool());

let tenant = out.participant(&ids[0]).unwrap();       // the window, for one invoice
assert_eq!((tenant.allocated, tenant.net_grid_draw), (dec!(3.333333), dec!(0.666667)));
assert_eq!(out.rounding(), ShareRounding::Quantity);   // the evidence names its policy
# Ok::<(), Box<dyn std::error::Error>>(())
```

## § 42c — Energy sharing across plants

Abs. 1 admits a point only when consumption and generation are measured by
*"Zählerstandsgangmessung nach § 2 Satz 1 Nummer 27 des
Messstellenbetriebsgesetzes oder durch eine viertelstündliche registrierende
Leistungsmessung"* — so an RLM meter qualifies, and an iMSys not configured for
Zählerstandsgangmessung does not. Dates are under [Regulatory
basis](@/docs/regulatory-basis.md).

| Question | Function | From |
|---|---|---|
| Can the point produce quarter-hour values? | `assess_capability` (refuses contradictory input) | master data |
| Is it producing them? | `assess_delivery` (billable quarter-hours against the window's real length) | the observed series |
| Both | `combine_readiness` → `SharingReadiness` | — |

For the DSO's geographic obligation, call `AreaRelation::sharing_required_on`
with the German civil date. The duty starts on 1 June 2026 in the same balancing
area and on 1 June 2028 for a directly adjacent DSO's balancing area in the same
control area. [§ 42c Abs. 4 EnWG](https://www.buzer.de/42c_EnWG.htm)

Use `sharing::allocate` when the agreements specify a priority among plants.
Give each plant its generation MeLo, its signed generation series, its eligible
members and its contracted key. For a bidirectional MeLo, bind its export
register to its plant profile and its import register to its member profile.
Pass the plants in the priority order that applies for the whole window. Each plant
settles its members' still-open demand. A proportional key uses that demand
for its weights. Each plant applies the selected rounding to its own offers.

For example, one plant supplies a member with 5 kWh of demand. A second plant
serves that member and a neighbour with 3 kWh of demand. The first plant's 4 kWh
leaves 1 kWh open. With 2 kWh and a proportional key, the second plant supplies
0.5 kWh to the first member and 1.5 kWh to the neighbour.

```rust
use metering::allocation::community::{AllocationKey, ShareRounding};
use metering::allocation::sharing::{Plant, allocate};
use metering::{dec, DayBoundary, MeloId, MeterInterval, QualityFlag, Resolution, Series};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let window = ("2026-06-01T12:00Z".parse()?, "2026-06-01T12:15Z".parse()?);
    let series = |value| {
        let quarter = MeterInterval::quarter_hour(window.0, value, QualityFlag::Measured)?;
        Ok::<_, Box<dyn std::error::Error>>(Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, vec![quarter])?)
    };
    let id = |n: u32| format!("DE0001234567890000000000000{n:06}").parse::<MeloId>();
    let (a, b, east, west) = (id(1)?, id(2)?, id(3)?, id(4)?);
    let (first, second) = (series(dec!(4))?, series(dec!(2))?);
    let plants = [
        Plant { id: east, generation: &first, members: &[a], key: &AllocationKey::EqualShares },
        Plant { id: west, generation: &second, members: &[a, b], key: &AllocationKey::Proportional },
    ];
    let (home_a, home_b) = (series(dec!(5))?, series(dec!(3))?);
    let out = allocate(window, &plants, &[(a, &home_a), (b, &home_b)], ShareRounding::Quantity)?;
    let total = out.totals();
    assert_eq!(total.plants[&west].credits[&a], dec!(0.5));
    assert_eq!(total.members[&a].supplementary_supply, dec!(0.5));
    assert_eq!(total.members[&b].supplementary_supply, dec!(1.5));
    assert_eq!((total.pool, total.allocated, total.residual), (dec!(6), dec!(6), dec!(0)));

    Ok(())
}
```

The same balances are available on every `out.rows()[i].balance`. Each member
chooses a supplier for supplementary supply under § 42c Abs. 6. The service
provider may handle several generating and consuming market locations.
Pass the agreed key, plant order and rounding policy explicitly.
[§ 42c EnWG, BGBl. 2025 I Nr. 347](https://www.recht.bund.de/bgbl/1/2025/347/VO.html) ·
[BNetzA Mitteilung 73](https://www.bundesnetzagentur.de/1111070) ·
[BDEW guidance](https://www.bdew.de/service/bdew-anwendungshilfe-zum-energy-sharing/)

### The shared test months

`tests/fixtures/sharing/month.json` is a § 42c file for checking an
implementation against this one: two plants in contract order (a proportional
and a constant key), members served by both, surplus, supplementary supply, truncation of
three equal offers, clamped negative readings, October 2026 with its 25-hour
day, March 2027 with its 23-hour day, and one corrected delivery. Its `rules`
field states the arithmetic. `scripts/sharing-month.py` writes the file and its
expected totals with exact fractions, without metering; the crate's suite
matches every total to the last decimal place, for the first and the corrected
delivery. A program that computes the file and disagrees has found a defect in
one of the two.

### Reading an archived settlement

Enable `metering/serde` in your application’s `serde` feature and deserialize the original bytes directly into
`SharingAllocation`. The reader checks the quarter sequence, rosters and
plant-to-member credits, recomputes window totals and verifies the archived totals.

```rust
use metering::allocation::sharing::SharingAllocation;

#[cfg(feature = "serde")]
fn restore(bytes: &[u8], max_bytes: usize) -> Result<SharingAllocation, Box<dyn std::error::Error>> {
    if bytes.len() > max_bytes {
        return Err("sharing archive exceeds the application's size limit".into());
    }
    Ok(serde_json::from_slice(bytes)?)
}
```

Choose the byte limit for your settlement window. Parsing into `serde_json::Value`
first can discard duplicate meter IDs before the reader sees them. For typed
database rows, `SharingAllocation::from_rows(plant_order, rounding, rows)`
performs the same row checks with the default crate features.

Compare the restored window, plant order and rounding with the expected agreement.
To reproduce the calculation, run `sharing::allocate` with the immutable
agreement revision and original generation and import series.

## Sessions on the grid

`split_session` places register readings over a span (a Charge Detail Record,
a device log) on the grid; `merge_sessions` adds sessions on one grid.
`Σ slot energy = last reading − first reading`, exactly. A slot bracketed by
readings is `Measured`; one split pro rata is `Estimated`. Slots come from
`DayBoundary::bucket`, so the autumn's repeated hour is there.

```rust
use metering::allocation::session::{MeterSample, SessionSplitConfig, split_session};
use metering::QualityFlag;
use metering::dec;

// Meter start 12:07, clock-aligned values at 12:15 and 12:30, stop 12:37.
let samples = [
    MeterSample::new("2026-06-01T12:07Z".parse()?, dec!(998)),
    MeterSample::new("2026-06-01T12:15Z".parse()?, dec!(1000)),
    MeterSample::new("2026-06-01T12:30Z".parse()?, dec!(1006)),
    MeterSample::new("2026-06-01T12:37Z".parse()?, dec!(1008)),
];
let series = split_session(&samples, &SessionSplitConfig::quarter_hourly()).unwrap();
assert_eq!(series.as_slice()[1].value(), dec!(6));
assert!(series.iter().all(|s| s.quality() == QualityFlag::Measured));
assert_eq!(series.billable_total(), Some(dec!(10)));
# Ok::<(), Box<dyn std::error::Error>>(())
```
