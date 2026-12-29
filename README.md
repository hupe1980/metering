# metering

[![Crates.io](https://img.shields.io/crates/v/metering.svg)](https://crates.io/crates/metering)
[![Docs.rs](https://docs.rs/metering/badge.svg)](https://docs.rs/metering)
[![CI](https://github.com/hupe1980/metering/actions/workflows/ci.yml/badge.svg)](https://github.com/hupe1980/metering/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.88-blue.svg)](#install)
[![License](https://img.shields.io/crates/l/metering.svg)](#contributing-and-license)

`metering` is a Rust library for German energy metering. Validate readings,
fill gaps with Ersatzwerte, settle shared electricity per quarter-hour, and
calculate heating and hot-water cost shares. Energy, volume and power use
decimal arithmetic on the Europe/Berlin market calendar.

[Guides](https://hupe1980.github.io/metering) · [API reference](https://docs.rs/metering) · [Status](https://hupe1980.github.io/metering/docs/status/) · [Changelog](CHANGELOG.md)

## Install

```bash
cargo add metering
cargo add metering --features serde   # wire formats for the inputs, codes and results
```

Enable `serde` for RFC 3339 instants, ISO dates and exact decimal strings.
The crate requires Rust 1.88 or later (edition 2024). It re-exports
`rust_decimal`, `jiff` and `bnum`. The prelude includes the compile-time `dec!` literal.
[Wire formats](https://hupe1980.github.io/metering/docs/design/#serde)

## Quick start

A day of quarter-hours with one value missing: validate, substitute, aggregate.

```rust
use metering::prelude::*;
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

    // Substitute (VDE FNN chain): up to 7 missing quarter-hours are
    // interpolated (MVE008, STS+Z32 code Z92).
    let policy = Policy::strom(Fristenkalender::default(), SubstitutionReason::CommunicationFailure);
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
| Series, time, IDs | `series` (intervals, `Series`, readings, resampling), `time` (`DayBoundary`, `Period`, holidays), `ids` (MaLo, MeLo, NeLo, LoBü, EIC, BDEW codes, OBIS with commodity, unit and direction) | [Time](https://hupe1980.github.io/metering/docs/time-and-calendar/) · [Series and readings](https://hupe1980.github.io/metering/docs/series-and-readings/) · [Identifiers](https://hupe1980.github.io/metering/docs/identifiers/) |
| VEE | `vee` — validation, grading, Ersatzwertbildung of Lastgang slots and register readings after the VDE FNN chains (`MVE` ids) with MSCONS codes, a backtest on hidden values, the Eichfrist (MessEV §§ 34, 35, Anlage 7) | [Validation and substitution](https://hupe1980.github.io/metering/docs/validation-and-substitution/) · [Eichfrist](https://hupe1980.github.io/metering/docs/eichfrist/) |
| Billing | `billing` — Arbeitsmenge, Spitzenleistung, the AgNes capacity split from 2029, tariff registers and § 14a Modul 3, Blindmehrarbeit, Mehr-/Mindermengen, losses, forecast | [Billing quantities](https://hupe1980.github.io/metering/docs/billing-quantities/) |
| SLP | `slp` — BDEW SLP Strom, SigLinDe SLP Gas | [Gas and units](https://hupe1980.github.io/metering/docs/gas-and-units/) |
| Gas | `gas` — m³ → kWh_Hs, Zustandszahl (DVGW G 685) | [Gas and units](https://hupe1980.github.io/metering/docs/gas-and-units/) |
| Heat | `heat::heizkosten` — exact HeizkostenV cost shares split into Verbrauchskosten and Grundkosten, monthly information, § 9a estimates, § 12 reduction rights | [Heat](https://hupe1980.github.io/metering/docs/heat/) |
| Grid | `grid` — dated § 14a power floors, EN 50160, rollout | [Grid](https://hupe1980.github.io/metering/docs/grid/) · [Power quality](https://hupe1980.github.io/metering/docs/power-quality/) |
| Allocation | `allocation` — UTILTS Berechnungsformel, § 42b building allocation, § 42c multi-plant settlement, supplementary supply and [archive restoration](https://hupe1980.github.io/metering/docs/allocation/#reading-an-archived-settlement), sessions | [Allocation](https://hupe1980.github.io/metering/docs/allocation/) |
| EEG | `eeg` — MiSpeL (in effect from 21.10.2026), EnFG § 46 | [EEG and EnFG](https://hupe1980.github.io/metering/docs/eeg/) |

## Scope

Metering supplies quantities and fractions. The billing system applies prices
and rounds currency. Market messages, process deadlines and device management
belong to their respective services. The [regulatory basis](https://hupe1980.github.io/metering/docs/regulatory-basis/)
lists the provisions and editions used for each calculation.

## Testing

```bash
just ci          # the CI gate: fmt, clippy, purity, tests, docs, example, package, deny
just references  # fetch the primary sources the citations are checked against
just quotes      # check every quoted German passage against those PDFs
```

The Rust blocks in this README and on the guide pages run as doctests.
`python3 scripts/sharing-month.py --check` reproduces the shared § 42c test
months, whose expected totals the suite matches. What the tests prove, and what
they do not, is on the [Status](https://hupe1980.github.io/metering/docs/status/) page.
`just quotes` needs `pdftotext` and the fetched corpus; it is not a CI job.

## Contributing and license

Issues and pull requests welcome; a change to a regulated calculation cites the
provision it implements. Report a security issue privately: [SECURITY.md](SECURITY.md).

Licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at your option.
