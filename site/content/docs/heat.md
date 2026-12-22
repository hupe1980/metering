+++
title = "Heating and hot-water cost shares (HeizkostenV)"
description = "HeizkostenV in Rust: exact heating and hot-water cost shares for a Heizkostenabrechnung, split into Verbrauchskosten and Grundkosten, monthly consumption information, warm-water heat, the 25 % estimation limit and the § 12 3 % reduction rights."
weight = 9
[extra]
group = "Tasks"
+++

Use `heat::heizkosten::cost_shares` to calculate each user’s fraction of one
heating or hot-water cost pool, split into its consumption and base parts.
`CostShare::of` turns a fraction into an amount with the one rounding the
statement chooses.

| Clause | Function | Quantity |
|---|---|---|
| § 6a Abs. 2 | `verbrauchsinformation` | the month's consumption and its two comparisons |
| §§ 7–8, § 9a Abs. 2, § 10 | `cost_shares` | exact user fractions for a heating or warm-water cost pool |
| § 9 Abs. 2 | `warm_water_heat_kwh`, `warm_water_heat_kwh_unmetered` | heat attributable to central warm water |
| § 9 Abs. 3 | `brennstoffverbrauch` | the fuel quantity B of the warm-water system |
| § 9a | `verbrauchsschaetzung` | whether an estimate is permitted |
| § 12 Abs. 1 Sätze 2–3 | `reduction_rights` | whether a 3 % reduction right applies, per device and month |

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

The ordinary consumption fraction runs from 0.50 to 0.70 inclusive, for every
service. Central heating requires 0.70 (§ 7 Abs. 1 Satz 2) when the building
falls short of the 1994 insulation standard, uses oil or gas heating, and has
predominantly insulated exposed distribution pipes: a choice inside the band
then becomes 0.70, one outside it is refused. Supplied heat follows § 7 Abs. 3.
A higher share agreed under § 10 is `ConsumptionRate::HigherAgreement`. The
result reports the fraction and the legal basis used.
[§ 10 HeizkostenV](https://www.buzer.de/10_HeizkostenV.htm)

`HeatService::consumption_rate(choice)` gives that fraction and its `ShareRule`
without a roster, for example when the order is read. The roster can still make
the pool fixed-only under § 9a Abs. 2, so print the rule from the allocation.

Under § 7 Abs. 1 Sätze 3–4, a technically determined value counts as recorded
consumption when predominantly uninsulated exposed pipes leave a substantial
share of heat unrecorded. Supply that value in `UnitInput::consumption`.

For a § 9a measurement failure, put the affected part of each user's fixed
measure in `UnitInput::affected_measure`. Through 25% of the roster total, include
the admitted estimate in the user's consumption. Above 25%, all users share the
pool by the fixed measure alone, and consumption may be absent.

### Verbrauchskosten, Grundkosten and the amounts

A Heizkostenabrechnung prints consumption costs (Verbrauchskosten) and base
costs (Grundkosten) as separate lines. `consumption_shares` holds each user's
fraction of the consumption part and `fixed_shares` of the area or volume part,
in roster order, each summing to one. A part without weight is `None`: the
consumption part when § 9a Abs. 2 applies, the fixed part under a § 10
agreement of 100 %. Every share is exactly `rate × consumption + (1 − rate) × fixed`.

`CostShare::of(amount, places, strategy)` multiplies exactly and rounds once,
by the `RoundingStrategy` you name.

```rust
use metering::dec;
use metering::heat::heizkosten::{ConsumptionRate, HeatService, UnitInput, cost_shares};
use metering::rust_decimal::RoundingStrategy::MidpointAwayFromZero as CENTS;

let users = [
    UnitInput::measured(dec!(40), dec!(10)),
    UnitInput::measured(dec!(80), dec!(40)),
];
let split = cost_shares(HeatService::HotWater, ConsumptionRate::Standard(dec!(0.60)), &users)?;

let costs = dec!(1000.00);
let verbrauchskosten = costs * split.consumption_rate; // 600.00
let grundkosten = costs - verbrauchskosten; // 400.00
let by_use = split.consumption_shares.as_ref().unwrap();
let by_area = split.fixed_shares.as_ref().unwrap();
assert_eq!(by_use[0].of(verbrauchskosten, 2, CENTS), Some(dec!(120.00))); // 10/50
assert_eq!(by_area[0].of(grundkosten, 2, CENTS), Some(dec!(133.33))); // 40/120
assert_eq!(split.shares[0].of(costs, 2, CENTS), Some(dec!(253.33))); // 19/75
# Ok::<(), metering::heat::heizkosten::CostShareError>(())
```

Two separately rounded lines can differ by a cent from the rounded total;
which the statement shows is its choice.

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

## § 12 — the 3 % reduction rights

A user may cut their share by 3 % where a device is not remotely readable as
§ 5 requires (§ 12 Abs. 1 Satz 2), and where the § 6a information is not, or
not completely, communicated (Satz 3). `reduction_rights` answers both for one
user and one billing period, from the devices the bill depends on and the months
for which complete monthly information was sent.

| Device | Must be remotely readable | Clause |
|---|---|---|
| installed after 1 December 2021 | from installation | § 5 Abs. 2 Satz 1 |
| installed by 1 December 2021 | from 1 January 2027 | § 5 Abs. 3 Satz 1 |
| replacing or completing a meter of a non-remote overall system | from 1 January 2027 | § 5 Abs. 2 Satz 4, Abs. 3 Satz 1 |
| retrofitting impossible or an undue hardship | never | § 5 Abs. 3 Satz 2 |

Each device finding names its sentence and the first and last day of the period
on which it was in breach; retrofitting or removal ends the breach. Monthly
information is owed from January 2022 for each month of the period on every day
of which a remotely readable device served (§ 6a Abs. 1 Nr. 2). Without one,
nothing is owed. A month in which a remote device served only some days is listed
as `partly_served` and not judged.

```rust
use jiff::civil::date;
use metering::heat::heizkosten::{reduction_rights, Device, Right};

// A heat cost allocator from 2018, replaced by a remote one on 1 March 2027.
let old = Device::new(date(2018, 4, 1)).removed(date(2027, 3, 1));
let new = Device::new(date(2027, 3, 1)).remote();
let delivered: Vec<(i16, i8)> = (3..=11).map(|m| (2027, m)).collect(); // December is missing

let rights = reduction_rights(&[old, new], date(2027, 1, 1), date(2027, 12, 31), &delivered)?;
assert_eq!(rights.devices[0].breach, Some((date(2027, 1, 1), date(2027, 2, 28))));
assert_eq!(rights.information.missing, [(2027, 12)]);
let cited: Vec<_> = rights.rights().map(Right::citation).collect();
assert_eq!(cited, ["HeizkostenV § 12 Abs. 1 Satz 2", "HeizkostenV § 12 Abs. 1 Satz 3"]);
# Ok::<(), metering::heat::heizkosten::ReductionError>(())
```

The statute leaves these to you: whether the two rights add up, whether a
breach on some days of the period reduces the whole bill, the other § 6a duties,
and owners in a Wohnungseigentümergemeinschaft (§ 12 Abs. 1 Satz 4). Among the
§ 6a duties, Abs. 1 Nr. 1 (quarterly on request, otherwise at least twice a
year, for periods from 1 December 2021) is not judged: from January 2022 the
monthly duty of Nr. 2 covers it, so it can matter only in December 2021 or in a
`partly_served` month, where "twice a year" has no answer. A device
that is remotely readable but cannot be connected to a Smart-Meter-Gateway
(§ 5 Abs. 2 Satz 3, Abs. 4) is no ground for the Satz 2 right.
[§ 5 HeizkostenV](https://www.buzer.de/5_HeizkostenV.htm) · [§ 6a HeizkostenV](https://www.buzer.de/6a_HeizkostenV.htm) · [§ 12 HeizkostenV](https://www.buzer.de/12_HeizkostenV.htm)
