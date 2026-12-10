+++
title = "Grid: § 14a and rollout"
description = "The § 14a EnWG Mindestleistung with the Ziff. 2.4.2 grouping and the netzwirksamer Leistungsbezug; the § 29 MsbG rollout duty."
weight = 10
aliases = ["/docs/paragraph-14a/"]
[extra]
group = "Specialised"
+++

## § 14a EnWG — netzorientierte Steuerung

BNetzA **BK6-22-300** (27.11.2023, in force 01.01.2024): a Netzbetreiber may
reduce the netzwirksamer Leistungsbezug of steuerbare Verbrauchseinrichtungen
(steuVE) down to a floor, `P_min,14a`, both in kW. Modul 3's tariff windows are
under [Billing quantities](@/docs/billing-quantities.md#modul-3).

### Which devices are one steuVE

Anlage 1 Ziff. 2.4.2:

> Abweichend von Ziffer 2.4.1. ist in den Fallgruppen der Ziffern 2.4.1.b.
> und 2.4.1.c. beim Vorhandensein mehrerer Anlagen hinter einem
> Netzanschluss jeweils maßgeblich, ob die Summe der Netzanschlussleistungen
> aller Anlagen insgesamt 4,2 kW je Fallgruppe überschreitet.

All Wärmepumpen behind one Netzanschluss are **one** steuVE of their summed
power, all Raumkühlung another; a Ladepunkt or Stromspeicher is its own when it
alone exceeds 4,2 kW. `steuerbare_verbrauchseinrichtungen` groups;
`mindestleistung_ems` groups, then applies Ziff. 4.5.2's
Gleichzeitigkeitsfaktor.

```rust
use metering::grid::para14a::{Anlage, Para14aConfig, SteuVeFallgruppe as F, mindestleistung_ems};
use metering::dec;

let cfg = Para14aConfig::bk6_22_300();

// Three 5 kW heat pumps are one 15 kW steuVE: scaled, 0,4 × 15 = 6 kW.
let three_heat_pumps = [Anlage::new(F::Waermepumpe, dec!(5)); 3];
assert_eq!(mindestleistung_ems(&three_heat_pumps, &cfg).unwrap().kw(), dec!(6.0));

// Two 3 kW heat pumps are one 6 kW steuVE below 11 kW: the flat 4,2 kW.
let two_small = [Anlage::new(F::Waermepumpe, dec!(3)); 2];
assert_eq!(mindestleistung_ems(&two_small, &cfg).unwrap().watts(), Some(4_200));
```

`kw()` is the exact floor; `watts()` is the same floor in whole watts, rounded
**up**, since the Mindestleistung is *"einen mindestens zu gewährenden
netzwirksamen Leistungsbezug"*. A scaled connection is not always whole watts:

```rust
use metering::grid::para14a::{Anlage, Para14aConfig, SteuVeFallgruppe as F, mindestleistung_direktansteuerung, steuerbare_verbrauchseinrichtungen};
use metering::dec;

let steuve = steuerbare_verbrauchseinrichtungen(&[Anlage::new(F::Waermepumpe, dec!(20.001))]).unwrap();
let floor = mindestleistung_direktansteuerung(&steuve[0], &Para14aConfig::bk6_22_300()).unwrap();
assert_eq!(floor.kw(), dec!(8.0004));   // 0,4 × 20,001 kW
assert_eq!(floor.watts(), Some(8_001)); // 8 000,4 W, rounded up
```

### Select the edition for a control date

The default `Para14aConfig` is the published edition effective 1 January 2024.
Use `Para14aConfig::bk6_22_300()` to name it explicitly. The April 2025 FNN recommendation retains its scaling factor,
EMS formula and GZF table. A control service selects the edition for the
requested date and passes it to both floor calculations. The date travels
with the parameters as `gueltig_ab`. [VDE FNN, Tenorziffer 2f, section 4](https://www.vde.com/resource/blob/2384602/0cb47de901b1129acad8510257ecc582/vde-fnn-hinweis-mindestleistung-data.pdf)

For a different rule set, supply both kW values, the scaling factor and the
GZF breakpoints. This example uses illustrative values.

```rust
use metering::dec;
use metering::grid::para14a::{GzfStufe, Para14aConfig, Para14aParameters};

let edition = Para14aConfig::try_from(Para14aParameters {
    gueltig_ab: "2030-01-01".parse()?,
    mindestleistung_kw: dec!(5),
    skalierung_schwelle_kw: dec!(12),
    skalierungsfaktor: dec!(0.5),
    gleichzeitigkeitsfaktoren: vec![
        GzfStufe { ab: 2, faktor: dec!(0.6) },
        GzfStufe { ab: 10, faktor: dec!(0.3) },
    ],
})?;
assert_eq!(edition.gleichzeitigkeitsfaktor(9), Some(dec!(0.6)));
assert_eq!(edition.gleichzeitigkeitsfaktor(10), Some(dec!(0.3)));
# Ok::<(), Box<dyn std::error::Error>>(())
```

Each row covers counts from its own breakpoint up to the next. The last row
covers all larger counts. The edition governs the floor after qualification
under Ziff. 2.4. The 4.2 kW qualification threshold still applies when the
edition supplies a different floor. Both calculation paths return `None`
when the exact kW answer cannot fit in a `Decimal`.

### The netzwirksamer Leistungsbezug

Ziff. 2.3 defines the steuVE's share of the draw but not how to split a draw
local generation partly covers, so you choose a `Verursachungsregel`:
`SteuVeZuletzt` (steuVE served last — conservative) or `Anteilig` (pro rata,
which needs the rest of the installation's draw).

```rust
use metering::grid::para14a::{Verursachungsregel, netzwirksamer_leistungsbezug};
use metering::dec;

// 10 kW at the Netzanschluss, 6 kW of it steuVE.
assert_eq!(
    netzwirksamer_leistungsbezug(dec!(10), dec!(6), None, Verursachungsregel::SteuVeZuletzt),
    Some(dec!(6)),
);
assert_eq!(
    netzwirksamer_leistungsbezug(dec!(10), dec!(6), None, Verursachungsregel::Anteilig),
    None,
);
```

Without a sub-measurement (optional per Ziff. 4.7), the device's
Netzanschlussleistung is the conservative substitute.

## Rollout — § 29 and § 45 MsbG

`classify_rollout_obligation` returns every § 29 Abs. 1 ground that applies
(cumulative, strict thresholds): consumption above 6 000 kWh (mean of the last
three years, § 30 Abs. 4, or the Netzbetreiber's forecast), a § 14a agreement,
a plant above 7 kW. The Steuerungseinrichtung belongs to Nr. 2 as a whole;
Abs. 5 lifts it — only it — for a permanent 0 % feed-in declared in Textform.

```rust
use metering::grid::rollout::{FeedInWaiver, Jahresverbrauch, Messstelle, RolloutObligation, classify_rollout_obligation};
use metering::dec;

let roof = Messstelle::new(Jahresverbrauch::Prognose(dec!(2000))).installierte_leistung(dec!(12));
let a = classify_rollout_obligation(&roof);
assert_eq!(a.primary(), RolloutObligation::PflichtGeneration);
assert!(a.quota_conditional);

let waived = classify_rollout_obligation(&roof.einspeiseverzicht(FeedInWaiver::GRANTED));
assert!(waived.imsys_required());
assert!(!waived.steuerungseinrichtung_required);
```

Nr. 2b depends on the Messstellenbetreiber's portfolio, so it is reported as
`quota_conditional`, not decided. Everything else owes a moderne
Messeinrichtung by 31.12.2032 (`MME_DEADLINE`).
