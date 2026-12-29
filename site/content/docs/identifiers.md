+++
title = "Identifiers"
description = "Check digits of MaLo-ID, NeLo-ID, LoBü-ID, BDEW-Codenummer and EIC, the structure of a MeLo-ID, and the commodity, unit and direction of an OBIS code."
weight = 5
[extra]
group = "Concepts"
seo_title = "MaLo-ID, MeLo-ID, NeLo-ID, EIC and OBIS codes in Rust"
+++

Each identifier is a type that verifies what its scheme defines at the parse.
Parse at the boundary.

| Type | What | Check | Source |
|---|---|---|---|
| `MaloId` | Marktlokation, 11 digits | check digit, enforced | BDEW Anwendungshilfe *Die neue Marktlokations-Identifikationsnummer* v1.0, § 3.2 |
| `MeloId` | Messlokation = Zählpunktbezeichnung, 33 characters | structure only — there is no check digit | VDE-AR-N 4400 / DVGW G 2000 |
| `NeloId` | Netzlokation, `E` + 10 characters | ASCII check digit, enforced | BDEW *Identifikatoren in der Marktkommunikation* v1.3, § 4, § 9.2 |
| `LokationsbuendelId` | Lokationsbündel (LoBü-ID), `G` + 10 characters | ASCII check digit, enforced | BDEW *Identifikatoren in der Marktkommunikation* v1.3, § 7, § 9.2 |
| `BdewCode` | Marktpartner-ID, 13 digits | check digit, BDEW's or GS1's, one of them enforced | BDEW *Identifikatoren in der Marktkommunikation* v1.3, § 2.2, § 9.1 |
| `Eic` | ENTSO-E Energy Identification Code, 16 characters | check character, enforced | EIC Reference Manual § 5.1 |
| `ObisCode` | measurement channel `A-B:C.D.E` | value groups | EDI@Energy *Codeliste der OBIS-Kennzahlen und Medien* 2.5c |

## MaLo-ID

The check digit is the *Lok- und Waggon-Kennzeichnungsverfahren*: the sum of
the odd positions plus **twice the sum** of the even positions (not Luhn), to
the next multiple of ten. It misses a ±5 change in an even position and a
transposition of two digits five apart.

```rust
use metering::MaloId;

// The worked example of the BDEW Anwendungshilfe.
let malo: MaloId = "41373559241".parse().unwrap();
assert_eq!(malo.check_digit(), 1);

// A transposed pair no longer matches its check digit.
assert!("41373559214".parse::<MaloId>().is_err());
```

## MeLo-ID

The MeLo-ID **is** the Zählpunktbezeichnung: country code, six-digit
Netzbetreiber number, five characters of Postleitzahl, twenty assigned by the
Netzbetreiber.

```rust
use metering::MeloId;

let melo: MeloId = "DE00056266802AO6G56M11SN51G21M24S".parse().unwrap();
assert_eq!(melo.country(), "DE");
assert_eq!(melo.netzbetreiber_nr(), "000562");
assert!("not a zaehlpunkt".parse::<MeloId>().is_err());
```

## NeLo-ID and LoBü-ID

A NeLo-ID names a Netzlokation, a LoBü-ID a Lokationsbündel. Both are a
code-type letter (`E`, `G`), nine of `0–9`/`A–Z` and a check digit by the
*ASCII-Verfahren*: a letter counts as its ASCII code (`E` = 69), odd positions
once, even positions twice, to the next multiple of ten. It is not the MaLo-ID's
procedure, which takes digits only. From 1 October 2027 every Netzlokation
carries a NeLo-ID and the Lokationsbündel of GPKE Teil 1 Kap. 3.7 applies
(BNetzA BK6-24-210-1, Tenorziffer 9 c and d).

```rust
use metering::{LokationsbuendelId, NeloId};

// (69 + 1 + 7 + 5 + 9) + 2 × (1 + 3 + 3 + 5 + 2) = 119 → check digit 1.
let nelo: NeloId = "E1137355921".parse().unwrap();
assert_eq!(nelo.check_digit(), 1);
assert!("E1137355920".parse::<NeloId>().is_err());

// The code type tells the two apart.
assert!("E1137355921".parse::<LokationsbuendelId>().is_err());
```

## BDEW-Codenummer

The thirteenth digit follows the MaLo procedure **except** for a GS1 GLN, which
carries GS1's own. The type accepts a code that passes either and reports which
(`issuer`, `has_bdew_check_digit`).

```rust
use metering::ids::{BdewCode, Issuer};

let check = BdewCode::compute_check_digit("990098765432").unwrap();
let nb: BdewCode = format!("990098765432{check}").parse().unwrap();
assert_eq!(nb.issuer(), Issuer::Bdew);

let gln: BdewCode = "4012345000009".parse().unwrap();
assert_eq!(gln.issuer(), Issuer::Gs1);

assert!("9900987654321".parse::<BdewCode>().is_err()); // fails both
```

## EIC

Addresses Bilanzkreise, Bilanzierungsgebiete and Regelzonen; the check
character is enforced. A German Bilanzierungsgebiet names its Regelzone in
position 4 (`Eic::regelzone`).

```rust
use metering::ids::{Eic, EicType, Regelzone};

let regelzone: Eic = "10YDE-VE-------2".parse().unwrap();
assert_eq!(regelzone.object_type(), Some(EicType::Area));
assert!("10YED-VE-------2".parse::<Eic>().is_err()); // transposed pair

assert_eq!(Regelzone::Amprion.control_area_eic().to_string(), "10YDE-RWENET---I");
assert_eq!(Eic::compute_check_character("10X---ENTSOE---"), Some('L'));
```

## OBIS codes

`A-B:C.D.E`: A the medium, C the quantity and **direction** (1 Bezug, 2
Lieferung), D the Messart (8 Zählerstand, 29 Lastgang, 6 Maximum), E the tariff
(63 is the Fehlerregister, the energy no tariff register could take). Commodity,
kind, unit, tariff and default grid derive from one reading of the code.

```rust
use metering::{Direction, ObisCode, Resolution, Unit};

let bezug: ObisCode = "1-0:1.8.0*255".parse().unwrap();
assert_eq!(bezug.to_string(), "1-0:1.8.0"); // one canonical string
assert_eq!(bezug.direction(), Some(Direction::Import));
assert_eq!(bezug.unit(), Some(Unit::KiloWattHour));
assert_eq!(bezug.as_lastgang(), Some(ObisCode::STROM_BEZUG_LASTGANG));

// Accept only a Wirkarbeit Lastgang, and learn its direction, in one call.
assert_eq!(bezug.lastgang_direction(), None); // a Zählerstand
assert_eq!(ObisCode::STROM_BEZUG_LASTGANG.lastgang_direction(), Some(Direction::Import));

// A Brennwert's E names the averaging period, not a tariff.
assert_eq!(ObisCode::GAS_BRENNWERT_MONATSMITTEL.tariff(), None);
assert_eq!(ObisCode::GAS_BRENNWERT_MONATSMITTEL.default_resolution(), Some(Resolution::Month));
```

### Is a stored series labelled right?

Compare both the commodity (`sparte`) and the unit with the code. One is not
enough: electricity and heat share kWh, water and gas volumes m³, and gas is
counted in both.

```rust
use metering::{ObisCode, Sparte, Unit};

fn fits(code: ObisCode, sparte: Sparte, unit: Unit) -> bool {
    code.sparte() == Some(sparte) && code.unit() == Some(unit)
}

let gas_energy: ObisCode = "7-20:99.33.17".parse().unwrap();
assert!(fits(gas_energy, Sparte::Gas, Unit::KiloWattHour));
assert!(!fits(gas_energy, Sparte::Gas, Unit::CubicMetre));
assert!(!fits(ObisCode::STROM_BEZUG_LASTGANG, Sparte::Waerme, Unit::KiloWattHour));
```

Cooling (A = 5) counts as `Waerme`. A Heizkostenverteiler (A = 4) and an abstract
code have no commodity.

### Zählerstand, Lastgang, Vorschub

`as_zaehlerstand`, `as_lastgang` and `as_vorschub` give the code of the same
register as a reading, an equidistant series, or the difference over a period.
Gas follows the tables of the Codeliste (§§ 4.1, 4.3), where the Lastgang is
hourly:

| Register | Zählerstand | Lastgang | Vorschub |
|---|---|---|---|
| Strom, total | `1-0:1.8.0` | `1-0:1.29.0` | `1-0:1.9.0` |
| Strom, tariff 1 | `1-0:1.8.1` | none | `1-0:1.9.1` |
| Gas, Betriebsvolumen | `7-0:3.0.0` | `7-0:99.23.15` | `7-0:3.21.0` |
| Gas, Normvolumen umgewertet | `7-0:13.2.0` | `7-0:99.23.17` | `7-0:13.21.0` |
| Gas, Energiewert | `7-0:33.2.0` | `7-0:99.33.17` | none |

### One string

`Display` writes the reduced form — Codeliste § 2.3: *"Wertegruppe F wird für
die Kommunikation im deutschen Gasmarkt nicht verwendet"*. `{:#}` writes all
six groups; parsing accepts both, leading zeros and surrounding whitespace. Key
storage on the displayed form.
