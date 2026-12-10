+++
title = "Heating and hot-water cost shares (HeizkostenV)"
description = "HeizkostenV quantities: monthly consumption information, exact user shares for heating and hot water, warm-water heat and fuel quantities, and the 25 % estimation limit."
weight = 9
[extra]
group = "Tasks"
+++

Use `heat::heizkosten::cost_shares` to calculate each user’s fraction of one
heating or hot-water cost pool. The billing system applies the amount and rounds
to cents.

| Clause | Function | Quantity |
|---|---|---|
| § 6a Abs. 2 | `verbrauchsinformation` | the month's consumption and its two comparisons |
| §§ 7–8, § 9a Abs. 2, § 10 | `cost_shares` | exact user fractions for a heating or warm-water cost pool |
| § 9 Abs. 2 | `warm_water_heat_kwh`, `warm_water_heat_kwh_unmetered` | heat attributable to central warm water |
| § 9 Abs. 3 | `brennstoffverbrauch` | the fuel quantity B of the warm-water system |
| § 9a | `verbrauchsschaetzung` | whether an estimate is permitted |

## § 6a — monthly consumption information

The last month's consumption in kWh, compared with the previous month and the
same month of the previous year *"soweit diese Daten erhoben worden sind"*.
Months are Berlin calendar months; an interval across a month boundary is
refused; a partial month is marked incomplete. Heizkostenverteiler units need a
kWh factor, which is an argument. The comparison with a *"normierten oder durch
Vergleichstests ermittelten Durchschnittsnutzers derselben Nutzerkategorie"* is
undefined by the Verordnung; supply that figure yourself.

```rust
use metering::heat::heizkosten::{Erfassung, verbrauchsinformation};
use metering::prelude::*;

// Daily heat-meter values, 10 kWh a day, through February and March 2026.
let days = [2, 3]
    .into_iter()
    .flat_map(|month| DayBoundary::Strom.month(2026, month).unwrap().intervals(Resolution::Day))
    .map(|d| MeterInterval::new(d.start(), d.end(), dec!(10), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>().unwrap();
let series = Series::new(Resolution::Day, DayBoundary::Strom, days).unwrap();

let info = verbrauchsinformation(&series, Erfassung::Waermemenge, 2026, 3).unwrap();
let march = info.monat.unwrap();
assert_eq!(march.kwh, dec!(310));
assert!(march.vollstaendig);
assert_eq!(info.vormonat.unwrap().kwh, dec!(280));
assert!(info.vorjahresmonat.is_none()); // not recorded
```

## §§ 7–8 — each user's share

Pass one cost pool and its complete roster for the period. For hot water the fixed
measure is residential or usable floor area. For heating choose area or enclosed
volume and use the same basis for every row. Each user receives the sum of their
consumption-weighted and fixed-measure-weighted fractions. The numerator and
denominator stay exact through a split such as one third. With `serde`, a
`CostShare` serializes as, for example, `{"numerator":"19","denominator":"75"}`.
[§ 7 HeizkostenV](https://www.buzer.de/7_HeizkostenV.htm) · [§ 8 HeizkostenV](https://www.buzer.de/8_HeizkostenV.htm)

```rust
use metering::dec;
use metering::heat::heizkosten::{ConsumptionRate, HeatService, UnitInput, cost_shares};

// Each row gives the user's floor area in m² and hot-water consumption in m³.
let users = [
    UnitInput::measured(dec!(40), dec!(10)),
    UnitInput::measured(dec!(80), dec!(40)),
];
let split = cost_shares(HeatService::HotWater, ConsumptionRate::Standard(dec!(0.60)), &users)?;
assert_eq!(split.shares[0].to_string(), "19/75"); // 60% × 10/50 + 40% × 40/120
assert_eq!(split.shares[1].to_string(), "56/75");
# Ok::<(), metering::heat::heizkosten::CostShareError>(())
```

The ordinary consumption fraction runs from 0.50 to 0.70 inclusive. Central
heating requires 0.70 when the building falls short of the 1994 insulation
standard, uses oil or gas heating, and has predominantly insulated exposed
distribution pipes. Supplied heat follows § 7 Abs. 3. A higher share agreed for
the service under § 10 is an explicit `ConsumptionRate::HigherAgreement`. The result
reports the fraction and the legal basis actually used. [§ 10 HeizkostenV](https://www.buzer.de/10_HeizkostenV.htm)

Under § 7 Abs. 1 Sätze 3–4, a technically determined value counts as recorded
consumption when predominantly uninsulated exposed pipes leave a substantial
share of heat unrecorded. Supply that value in `UnitInput::consumption`.

For a § 9a measurement failure, put the affected part of each user's fixed
measure in `UnitInput::affected_measure`. Through 25% of the roster total, include
the admitted estimate in the user's consumption. Above 25%, all users share the
pool by the fixed measure alone. Consumption may then be absent.

## § 9 — warm water

§ 9 Abs. 2 Satz 1 requires a **Wärmezähler**. The two fallback calculations return `None` for
negative volume or area and for overflow.

| Function | Formula | When |
|---|---|---|
| `warm_water_heat_kwh` | `Q = 2,5 × V [m³] × (t_w − 10 °C)`; `t_w` < 10 °C refused | metering the heat *"nur mit einem unzumutbar hohen Aufwand"* |
| `warm_water_heat_kwh_unmetered` | `Q = 32 × A [m²]` | *"in Ausnahmefällen"* |

`WarmWaterAdjustments` applies the cumulative Satz 6 corrections (Erdgas
brennwertbezogen × 1,11; gewerbliche Wärmelieferung ÷ 1,15; monovalente
Wärmepumpe × 0,30). Both equations combine these factors before converting the
result to `Decimal`. Finite results must fit exactly. A recurring result from
division by 1.15 is rounded once to the nearest value at the greatest decimal
scale that fits. § 9 Abs. 3: `B = Q ÷ Hi`, with the supplier's Heizwert
first and the statutory table as fallback.

```rust
use metering::heat::heizkosten::{
    Brennstoff, Heizwert, WarmWaterAdjustments, brennstoffverbrauch, warm_water_heat_kwh,
};
use metering::dec;

// 40 m³ of warm water at 60 °C: 2,5 × 40 × 50.
let q = warm_water_heat_kwh(dec!(40), dec!(60), WarmWaterAdjustments::NONE).unwrap();
assert_eq!(q, dec!(5000));

// From Erdgas H at the statutory fallback of 10 kWh/m³.
let b = brennstoffverbrauch(q, Heizwert::Hilfsweise(Brennstoff::ErdgasH)).unwrap();
assert_eq!(b.menge, dec!(500)); // m³
```

## § 9a — estimation

On one of three named bases — comparable periods, comparable rooms, the
building's average. Above 25 % of the area (or volume) it is refused and the
costs follow the fixed-cost key alone; exactly 25 % is admitted — the limit
bites when the share *"überschreitet"* it. The estimate itself is your figure.

```rust
use metering::heat::heizkosten::{Schaetzgrundlage, SchaetzungError, verbrauchsschaetzung};
use metering::dec;

let ok = verbrauchsschaetzung(Schaetzgrundlage::VergleichbareZeitraeume, dec!(4200), dec!(25), dec!(100)).unwrap();
assert_eq!(ok.affected_share.to_string(), "1/4");

assert_eq!(
    verbrauchsschaetzung(Schaetzgrundlage::VergleichbareRaeume, dec!(4200), dec!(26), dec!(100)).unwrap_err(),
    SchaetzungError::UeberSchaetzgrenze,
);
```
