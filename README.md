# metering

[![Crates.io](https://img.shields.io/crates/v/metering.svg)](https://crates.io/crates/metering)
[![Docs.rs](https://docs.rs/metering/badge.svg)](https://docs.rs/metering)
[![CI](https://github.com/hupe1980/metering/actions/workflows/ci.yml/badge.svg)](https://github.com/hupe1980/metering/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-blue.svg)](#install)
[![License](https://img.shields.io/crates/l/metering.svg)](#contributing-and-license)

Rust types and calculations for German energy metering. Validate meter
readings, fill gaps with Ersatzwerte, allocate generation, and compute billing
quantities in kWh, m³ and kW. The crate uses decimal arithmetic and the
Europe/Berlin market calendar, including the 06:00 Gastag boundary. Time is
[`jiff`](https://docs.rs/jiff) 1, with the Berlin zone compiled in.

[Guides](https://hupe1980.github.io/metering) · [API reference](https://docs.rs/metering) · [Changelog](CHANGELOG.md)

## Install

```bash
cargo add metering
cargo add metering --features serde   # wire formats for the inputs, codes and results
```

The `serde` feature writes instants, dates and quantities as strings (RFC 3339,
ISO 8601, exact decimal) in every format; see
[Design](https://hupe1980.github.io/metering/docs/design/#serde). **MSRV 1.88** (edition 2024), tested in CI; raising it is a
minor-version bump while 0.x.

`metering` is the only dependency you need. The prelude's `dec!` literal is
checked at compile time, and the crates the API speaks are re-exported as
`metering::rust_decimal` and `metering::jiff`.

## Quick start

A day of quarter-hours with one value missing: validate, substitute, aggregate.

```rust
use metering::prelude::*;
use metering::time::holiday::Bundesland;
use metering::vee::substitute::SubstitutionReason;
use metering::vee::validation::Grade;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The Liefertag 1 June 2026, 00:00 to 00:00 Europe/Berlin, as a UTC period.
    let day = DayBoundary::Strom.day(date(2026, 6, 1)).unwrap();

    // 96 quarter-hours of 0.5 kWh, except slot 50, which never arrived.
    let slots = day
        .intervals(Resolution::QUARTER_HOUR)
        .enumerate()
        .filter(|(i, _)| *i != 50)
        .map(|(_, slot)| MeterInterval::quarter_hour(slot.start(), dec!(0.5), QualityFlag::Measured))
        .collect::<Result<Vec<_>, _>>()?;
    let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;

    // Validate: the gap is an error finding, so the grade is C.
    let rules = Rules::strom(day, "2026-07-01T00:00Z".parse()?, None);
    let report = validate(&series, &rules);
    assert_eq!(report.grade(), Grade::C);

    // Substitute: a gap up to 2 h is interpolated (STS+Z32 code Z92).
    let policy = Policy::strom(Bundesland::Be, SubstitutionReason::CommunicationFailure);
    let filled = substitute(&series, &report, &policy)?;
    assert_eq!(filled.substitutes[0].code, Some("Z92"));

    // Aggregate: Arbeitsmenge and Spitzenleistung of the billed day.
    let period = aggregate(&filled.series, day)?;
    assert_eq!(period.arbeitsmenge, dec!(48));
    assert_eq!(period.spitzenleistung_kw, Some(dec!(2)));
    Ok(())
}
```

[`examples/pipeline.rs`](examples/pipeline.rs) runs the whole chain — readings,
validation, substitution, aggregation, tariff registers — on the 25-hour autumn
day: `cargo run --example pipeline`.

## What's in it

| Group | Modules | Guide |
|---|---|---|
| Series, time, IDs | `series` (intervals, `Series`, readings, resampling), `time` (`DayBoundary`, `Period`, holidays), `ids` (MaLo, MeLo, EIC, BDEW codes, OBIS) | [Time](https://hupe1980.github.io/metering/docs/time-and-calendar/) · [Series and readings](https://hupe1980.github.io/metering/docs/series-and-readings/) · [Identifiers](https://hupe1980.github.io/metering/docs/identifiers/) |
| VEE | `vee` — validation, grading, Ersatzwertbildung with MSCONS codes, the Eichfrist (MessEV §§ 34, 35, Anlage 7) | [Validation and substitution](https://hupe1980.github.io/metering/docs/validation-and-substitution/) |
| Billing | `billing` — Arbeitsmenge, Spitzenleistung, tariff registers and § 14a Modul 3, Blindmehrarbeit, Mehr-/Mindermengen, losses, forecast | [Billing quantities](https://hupe1980.github.io/metering/docs/billing-quantities/) |
| SLP | `slp` — BDEW SLP Strom, SigLinDe SLP Gas | [Gas and units](https://hupe1980.github.io/metering/docs/gas-and-units/) |
| Gas | `gas` — m³ → kWh_Hs, Zustandszahl (DVGW G 685) | [Gas and units](https://hupe1980.github.io/metering/docs/gas-and-units/) |
| Heat | `heat` — HeizkostenV § 6a, § 9, § 9a | [Heat](https://hupe1980.github.io/metering/docs/heat/) |
| Grid | `grid` — § 14a EnWG, EN 50160, rollout | [Grid](https://hupe1980.github.io/metering/docs/grid/) · [Power quality](https://hupe1980.github.io/metering/docs/power-quality/) |
| Allocation | `allocation` — UTILTS Berechnungsformel, § 42b community settlement per quarter with exact window totals, § 42c sharing, sessions | [Allocation](https://hupe1980.github.io/metering/docs/allocation/) |
| EEG | `eeg` — MiSpeL (in effect from 21.10.2026), EnFG § 46 | [EEG and EnFG](https://hupe1980.github.io/metering/docs/eeg/) |

## Scope

| Not here | Why | Where instead |
|---|---|---|
| Money — prices, Netzentgelte, Umlagen, invoices | the output is kWh, m³ and kW | your billing layer |
| EDIFACT / XML market messages | parsing a MSCONS or UTILTS is not arithmetic | [`mako`](https://github.com/hupe1980/mako) |
| Fristen — counting Werktage to a deadline | a process-engine concern; the holiday calendar here serves SLP day types and tariff registers | your process engine |
| SMGW certificates, device inventory, due-date scheduling | PKI and asset tracking, not quantities; the Eichfrist span is here, the reminder is not | your device management |

The [regulatory basis](https://hupe1980.github.io/metering/docs/regulatory-basis/)
lists every source and the version in force. Nothing here is legal advice.

## Testing

```bash
just ci          # the CI gate: fmt, clippy, purity, tests, docs, example, package, deny
just references  # fetch the primary sources the citations are checked against
just quotes      # check every quoted German passage against those PDFs
```

The Rust blocks in this README and on the guide pages run as doctests.
`just quotes` needs `pdftotext` and the fetched corpus; it is not a CI job.

## Contributing and license

Issues and pull requests welcome; a change to a regulated calculation cites the
provision it implements. Report a security issue privately: [SECURITY.md](SECURITY.md). Licensed under [Apache-2.0](LICENSE-APACHE) or
[MIT](LICENSE-MIT) at your option.
