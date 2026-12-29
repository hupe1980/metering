# Changelog

All notable changes to `metering` are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); the crate follows
semver, with the `serde` representation explicitly in scope (see the crate docs).

## [0.42.0] — 2026-12-29

An OBIS code names its commodity, and a series of another commodity, device or
register is refused where it was computed with. Gas registers have the Lastgang
and Vorschub codes the Codeliste lists.

### Added

- `ObisCode::sparte`: the commodity from value group A, `None` for a
  Heizkostenverteiler or an abstract code. With `ObisCode::unit` it tells whether
  a stored series is labelled right. `is_electricity`, `is_gas`, `is_heat`,
  `is_water`, `is_heat_cost_allocator` and `is_reactive` are `const`.
- `ObisCode::as_lastgang`, `as_zaehlerstand` and `as_vorschub` convert gas codes by
  the Codeliste v2.5c §§ 4.1 and 4.3: `7-0:3.0.0` → `7-0:99.23.15` and `7-0:3.21.0`.
  They answered `None`, and the documentation said no gas Lastgang code exists.
- `LastgangConfig::new`.

### Changed

- **Breaking:** `substitute` and `substitute_readings` refuse a code of another
  commodity than the policy's (`SubstituteError::Channel`,
  `ReadingsError::Channel`). `Policy::gas` put gas `STS+Z32` codes on electricity
  and heat, and the Strom reading chain formed heat readings. A series without a
  code is filled as before.
- **Breaking:** `verbrauchsinformation` refuses a code of another device
  (`HeizkostenError::Channel`, which replaces `Unit`). An electricity series was
  reported as heat, and multiplied by a Heizkostenverteiler factor.
- **Breaking:** a gas anchor counts only on the register of the series: the same
  quantity, status and direction, whatever the channel number. A Betriebsvolumen
  or an Einspeisung register scaled a Normvolumen Lastgang, because both are m³.
  It is now `RefusalReason::AnchorRegister`.
- **Breaking:** `ResultChannel::Derived` is the default and falls back to the
  register's Vorschub code: `1-0:1.8.1` gives `1-0:1.9.1`. The default left the
  code of a cumulative reading on a difference. `LastgangConfig::strom()` is gone,
  use `new()`; for the old default, `.channel(ResultChannel::Unchanged)`.
- **Breaking:** `ResultChannel::label` takes the interval's length: a gas Lastgang
  code is hourly.

### Fixed

- The documentation of value group E called the Fehlerregister a fault counter. It
  holds the energy no tariff register could take.

## [0.41.0] — 2026-12-29

An audit release: rules that answered where their source has no answer now
refuse, and two texts published in December 2026 are in. Most changes are
breaking.

### Added

- `billing::agnes`: the Netzentgelt quantities from 01.01.2029 (BNetzA
  GBK-25-01-1#3, *AgNes*, 22.12.2026). `split_at_capacity` divides each
  quarter-hour at the Bestellkapazität (AP1, AP2), `mindestbestellkapazitaet`
  is the 15 % floor, `exceeds_threshold` and `may_return_below_threshold` test
  100 000 kWh.
- **Breaking, wire too:** `Anlage::with_betreiber`: heat pumps and cooling are
  grouped per Betreiber (BK6-22-300 Anlage 1 Ziff. 2.4.2). Without a key every
  device is one Betreiber's, as before. The key is a new public field, so a
  struct literal names it; `SteuVe::betreiber` names the group's.
- `Gueltigkeit::covered_from`: the first day the Eichfrist covers.

### Changed — names

German stays only where a source defines the term. **Breaking:**

| was | is | wire |
|---|---|---|
| `Para14aParameters::gueltig_ab` | `valid_from` | yes |
| `GzfStufe::ab`, `faktor`; `EditionError::Gzf { ab }` | `from_count`, `factor`; `{ from_count }` | yes |
| `DeviceState::Stillgelegt`, `Gesperrt` | `Decommissioned`, `Blocked` | no |
| `Messstelle::einspeiseverzicht` | `feed_in_waiver` | no |
| `Monatsverbrauch::vollstaendig` | `complete` | no |
| `erster_tag`, `letzter_tag` of `Rumpfjahr` and `Zeitraum::Rumpfjahr` | `first_day`, `last_day` | no |
| `Zeitraum::ab` | `Zeitraum::governed_from` | no |
| `Geltung::ab` | `from` | no |
| `geltung::WIRKSAM_AB`, `EINVERSTAENDNIS_BIS` | `EFFECTIVE_FROM`, `CONSENT_UNTIL` | no |
| `NetworkLosses::verlust_prozent` | `verlust_pct` | no |

### Changed — MsbG from 01.01.2027 (BGBl. 2026 I Nr. 426 Art. 4)

- **Breaking:** `classify_rollout_obligation(&messstelle, on)` takes the day.
  From 2027 a plant above 2 kW is due (before: 7 kW) and no longer depends on
  the § 45 quotas. `PFLICHT_GENERATION_KW` is now `pflicht_generation_kw(on)`;
  `RolloutObligation::is_quota_conditional` is gone, read
  `RolloutAssessment::quota_conditional`.
- **Breaking, wire too:** `FeedInWaiver`'s conditions are `no_feed_in` and
  `declared` (were `feed_in_limited_to_zero`, `declared_in_textform`): from 2027
  the exemption is the Nulleinspeiseanlage's.

### Changed — validation, substitution and readings

- **Breaking, wire too:** `Report::fingerprint` covers every slot (grid,
  channel, value, quality). It replaces the length, first and last value, which
  missed a change in between.
- `Rule::Gap` reports slots that ended by `now`; the running slot is not
  missing. The Längsvergleich is skipped for readings of another register or not
  billable, and the seasonal rule for a history of another channel or grid.
- A stale run is found where it starts inside a shorter one.
- **Breaking:** `Policy::anchor` refuses readings of two registers
  (`PolicyError::AnchorRegisters`) or not billable (`AnchorNotBillable`); an
  anchor the gap cannot use leaves the fill as it would be without one.
- **Breaking:** `Policy::metering_code(land, reason)` is Strom only and takes no
  `Sparte`; gas is `Policy::gas`. `Policy::outage` returns a `Result`.
  `Policy::strom` refuses a grid other than quarter-hours
  (`SubstituteError::Resolution`). `SubstitutionReason::applies_to` is `false`
  for Wärme and Wasser.
- **Breaking:** a `Policy::history` of another channel, resolution or day
  boundary is refused (`SubstituteError::History`), and conflicting readings of a
  tariff register are too (`PolicyError::ConflictingReadings`). An anchor of a
  register the series does not count with, or one no slot can take, is reported
  as `RefusalReason::AnchorRegister` or `AnchorUnmet`.
- A gap at the head of the series is interpolated, held and split from the
  history before it, and `MVE007` is used where no usable value lies before the
  gap. A negative history value is no reference where the rules reject one.
- **Breaking:** `substitute_readings` refuses a Lastgang, tariff register or
  stated reading of another register (`ReadingsError::OtherRegister`).
- `MVE024` divides by position only where the needed instants are evenly spaced
  (months, quarters), else by time.
- **Breaking:** `backtest` takes spans in any order, refuses one outside the
  validated period (`BacktestError::OutsidePeriod`) and reports an `Overflow`.
- Filling a long outage takes linear time.
- Shares of a register advance or a daily average follow the largest remainder
  (`SUBSTITUTE_SHARE_STRATEGY`). The remainder went to the last substitute,
  which could turn negative.
- A formed register reading is never below the one formed before it.
- **Breaking, wire too:** `AnomalyKind::ConflictingReadings` replaces
  `ZeroLengthSpan`. Two equal readings at one instant are one; a billable one
  outranks a non-billable one; two that disagree are reported and neither is
  used. The answer no longer depends on input order.
- `Gueltigkeit` covers no day before its own start, and an application under
  § 38 MessEG made before the end no longer shortens the period. A second
  `with_application` never erases a recorded check; the earliest counts.

### Changed — quantities

- **Breaking:** `ObisCode::unit`, `kind` and `tariff` read gas codes by the
  Codeliste: gas energy is kWh, a mass or temperature has no unit, E is not a
  tariff, and a load-profile code is a Zählerstand (E 0, 2) or a Lastgang
  (E 15, 17). `is_lastgang` and its siblings follow `kind`.
- **Breaking:** `sum_by_direction` returns a `Result`: a register that does not
  count kWh is refused (`BalanceError`). `DirectionalEnergy::net` and `total`
  return an `Option`, `None` on overflow.
- **Breaking:** `Zaehlzeitdefinition::split_energy` takes a `&Series`.
- **Breaking:** `Unit::parse_scaled` refuses `mWh` and `mJ`; they were read as
  mega.
- **Breaking, wire too:** `assess_en50160` returns a `Result`: intervals that
  are not ten minutes long or that overlap are refused (`PowerQualityError`).
  `WeekOutcome::slots` replaces `covered_secs` and `week_secs`, a week is
  complete per measured parameter, `En50160Limits::frequency_absolute` replaces
  `frequency_band`, and frequency can fail a verdict but not carry one. A week
  missing between two others is `Unknown`. `unbalance_kva` and `excess_kva`
  return an `Option`.
- **Breaking:** forecasts compared on different grids are refused
  (`AccuracyError::Grid`), and a seasonal factor divides by twelve months, not
  by whatever the prior series held. A prior year that does not count kWh, or of
  another channel, is `ForecastError::Channel`.
- **Breaking, wire too:** `SlpTable` keys a season explicitly (`VdewSeason`,
  `insert_season`, `SlpTableError::Key`).
- **Breaking, wire:** deserializing refuses what the constructors do: a `Period`
  that ends before it starts, negative or incomplete gas `WeekdayFactors`, a
  repeated participant in an allocation key, a repeated key in a decimal map, a
  date not written `YYYY-MM-DD`, and a decimal with `_`.
- § 14a Modul 3: equally long tariff bands at other hours are not identical
  windows, and the two hours of Hochtarif are checked in every month billed.

### Changed — allocation and EEG

- **Breaking:** MiSpeL and EnFG § 46 inputs are refused for a hole
  (`EegError::Missing`) or a register of the wrong direction
  (`EegError::Channel`); the Pauschaloption needs its whole period. An empty
  input is `EegError::Empty`.
- **Breaking:** a formula refuses a MeLo series of the wrong channel
  (`FormulaError::WrongChannel`), and one that states a step twice is refused
  (`FormulaError::DuplicateStep`), on the wire too. A quotient is cut from its
  exact value, and deeply nested formulas no longer exhaust the stack.
- Charging sessions are prorated to the nanosecond; an overflow is
  `SessionError::Overflow`, not a panic.
- `AllocationKey::Cascading` goes on after a round that only filled members to
  their cap: the rest of the pool is offered to the others instead of staying
  residual.
- § 42c readiness: only a Pauschale rules a point out by its method; an SLP or
  TLP point is judged by its meter.
- The discriminants of `AccuracyError` and `EegError` moved, and
  `WeekOutcome::is_complete` is no longer `const`.
- Yearly § 42c totals and long register chains are summed once per quarter, not
  once per window.

### Changed — package

- The published crate carries `clippy.toml`, which one of its tests reads.

## [0.40.0] — 2026-12-22

### Added

- `HeatService::consumption_rate(choice)`: the fraction HeizkostenV applies
  and its `ShareRule`, without a roster. `cost_shares` starts from the same
  answer; § 9a Abs. 2 is still decided by the roster.
- `CostAllocation::consumption_shares` and `fixed_shares`: each user's exact
  fraction of the consumption part and of the area or volume part, in roster
  order, each summing to one; `None` for a part without weight. Every share is
  exactly `rate × consumption + (1 − rate) × fixed`.
- `CostShare::of(value, dp, strategy)`: the exact product of a quantity and a
  share, rounded once to `dp` places (up to 28) by any `RoundingStrategy`.
- `metering::bnum`, the re-exported wide integers behind `CostShare`.

### Changed

- **Breaking:** `bnum` 0.14 (was 0.12): `CostShare::numerator()` and
  `denominator()` return its `U1024`.
- `jiff` 1.1.1 or later, for its fixes to zoned day boundaries and rounding.
- `ConsumptionRate::Standard` documents, and a test holds, that a choice
  outside 0.50–0.70 is refused in a § 7 Abs. 1 Satz 2 building too.
- `ShareRounding` documents the decimal places of every credited quantity per
  key and rounding; `reduction_rights` documents why § 6a Abs. 1 Nr. 1 is the
  caller's.

## [0.39.0] — 2026-12-20

### Changed

- **Breaking:** `Procedure` names every MVE id of the VDE FNN Hinweis for the
  Messwertverarbeiter, MVE001 to MVE040, in id order, each with its `clause()`
  and `method()`. The new variants sit between the old ones, so the derived
  `Ord`, the discriminants and `Procedure::ALL` change. Ids the crate does not
  form (MVE030, MVE032–MVE040) are named so a value received from another
  Messwertverarbeiter can be read; no `Policy` produces them.
- **Breaking:** `Method::Calculated`, a value formed from other registers or
  series (MVE019–MVE023, MVE032, MVE033, MVE035, MVE036, MVE038). MSCONS has no
  `STS+Z32` code for it, so `market_code()` is `None`. `Method::ALL` has five
  entries.
- The Lok-und-Waggon check digit is cited as AWH *Identifikatoren in der
  Marktkommunikation* v1.3 § 9.1 (was § 6.1). The text claiming the NeLo-ID
  shares it is removed: the NeLo-ID uses the ASCII procedure of § 9.2.

### Added

- `vee::substitute::substitute_readings` fills missing Strom register readings
  after the Zählerstand chain of the FNN Hinweis (Kap. 3.2.4, MVE016–MVE029),
  then holds the last value (MVE031). The `ReadingPolicy` carries the inputs
  the Hinweis names but does not state: removal and Sperre readings, the tariff
  registers, the Lastgang, the Jahresenergieprognose and a new plant. Each
  `ReadingSubstitute` carries its `Procedure` and the readings it was formed
  from. An instant no step can fill, or whose value would fall outside the
  neighbouring MSB readings or below zero, is refused, not clamped. The four
  worked examples of Kap. 3.2.4 are reproduced in the tests. The forecast
  example's table selects Prio 6.1 by the Hinweis's own text; its printed
  figures follow once a Sperre rules Prio 6.1 out.
- `PolicyError::UnnamedRegister`: a tariff register without an OBIS code
  cannot be summed or advanced.
- `vee::validation::Plausibility`, the MVP ids MVP001 to MVP011 with their
  clause; `rule()` names the crate's `Rule` where one runs the check (MVP001,
  MVP007).
- `NeloId` and `LokationsbuendelId`: the NeLo-ID (`E` + 9 + check digit) and the
  LoBü-ID (`G` + 9 + check digit) of AWH *Identifikatoren* v1.3 § 4 and § 7,
  with the ASCII check digit of § 9.2. BNetzA BK6-24-210-1 requires both from
  1 October 2027. They parse, display and serialise like `MaloId`.

## [0.38.0] — 2026-12-20

### Changed

- **Breaking:** `Policy::strom(calendar, reason)` follows the Lastgang chain of
  the VDE FNN Hinweis for the Messwertverarbeiter (V1.0, December 2026):
  interpolation stops at 7 quarter-hours; longer gaps take the whole-day copy,
  the scaled daily average, the annual forecast or zero. It takes a
  `Fristenkalender` instead of a `Bundesland`. Gas keeps the MeteringCode 2006
  chain; `Policy::metering_code(sparte, land, reason)` replaces `Policy::new`
  and offers it for any Sparte.
- **Breaking:** `Policy::days` returns a `Result`, and `PolicyError::HoldNotCoded`
  is `PolicyError::NotFor`: an option of the other chain is refused.
- **Breaking:** `Rules::laengsvergleich` takes a `Tolerance`: `Relative` (the
  former share of the advance) or `Absolute`, with `Tolerance::MVP007`, 1,49 kWh
  over a month.
- A register anchor no longer scales a zero substitute (an outage).

### Added

- `vee::substitute::Procedure`, the `MVE` ids of the Lastgang chain, on
  `Substitute::procedure`; `Fristenkalender`, `DeviceState`, `Policy::state`
  and `Policy::forecast`.
- `DayBoundary::days(first, last)`, the Period of whole days.
- `eeg::schaetzung`: the minimum Sicherheitsaufschlag per estimation method
  under EnFG § 46 Abs. 3, as the transmission system operators state it
  (28.01.2026), `reuse_surcharge` and `with_surcharge`. Presets, applied only
  when called.

## [0.37.0] — 2026-12-20

### Added

- `heat::heizkosten::reduction_rights` assesses the two 3 % rights of
  HeizkostenV § 12 Abs. 1 for one user and billing period. Per device, it reports
  the § 5 sentence that sets its duty and the days it was in breach. A device
  installed after 1 December 2021 is in breach from installation; one installed
  by that day is in breach from 1 January 2027. Retrofitting or removal ends a
  breach. Per unit, it reports the § 6a months owed and missing. Without a
  remotely readable device nothing is owed. Each `Right` carries its clause and
  percentage.
- `vee::substitute::backtest` hides measured values span by span, fills them
  with a `Policy`, and reports hidden and filled energy, the methods, the largest
  slot error or the refusal. The `masked_gaps` example compares interpolation
  with the Vergleichswert for five gap lengths.
- `tests/fixtures/sharing/month.json` holds shared § 42c test months for checking
  another implementation: two plants, three members, surplus, supplementary
  supply, truncation, clamped readings, both DST days and one corrected delivery.
  `scripts/sharing-month.py` writes the file and its expected totals without
  metering, and the suite matches every total.
- A [Status](https://hupe1980.github.io/metering/docs/status/) page lists what
  the tests prove, how, and what they do not.

## [0.36.0] — 2026-12-10

### Added

- Restore a § 42c settlement from typed quarters with
  `SharingAllocation::from_rows` or deserialize an archive with the `serde`
  feature. Both paths validate rosters and credits and recompute window totals.

## [0.35.0] — 2026-12-10

### Added

- `allocation::sharing::allocate` settles multiple § 42c plants in contract
  order. Each quarter and window reports plant credits and surplus, plus each
  member’s supplementary supply. `AreaRelation::sharing_required_on` checks
  the dated DSO obligation.
- `heat::heizkosten::cost_shares` returns exact fractions for heating and hot
  water under HeizkostenV §§ 7–8, including the § 9a(2) fallback and § 10
  agreements. A share of 19/75 serializes as `{"numerator":"19","denominator":"75"}`.

### Changed — breaking

- For § 14a, replace `VERMUTUNG` with `Para14aConfig::bk6_22_300()` or
  `default()`. Replace the scaling-factor and GZF builders with
  `Para14aConfig::try_from(Para14aParameters { .. })`. The config owns its
  table. Use `clone()` where code previously relied on `Copy`. Its wire format includes the effective date,
  power values and GZF breakpoints. Group devices to construct a `SteuVe`,
  pass the edition to `is_scaled`, and handle `Option<Mindestleistung>` from
  direct control.
- Handle the named plant and community variants of `AllocationSource`. Plants
  take precedence over participants when both fail in the same quarter.
  Both allocators report incompatible OBIS channels as `QuarterError::WrongChannel`.
- Restoring a § 42b allocation validates billable quarters, credits, balances
  and the window roster before recomputing totals.
- Use `Verbrauchsschaetzung::affected_share` in place of `anteil_prozent`.
  It returns an exact fraction. Negative consumption estimates return an error.
  `warm_water_heat_kwh_unmetered` returns `Option<Decimal>`. Both § 9(2)
  helpers reject negative measures and unrepresentable heat quantities.

## [0.34.0] — 2026-12-07

The Zählzeitdefinition's rule, stated exactly.

### Changed

- `Zaehlzeitdefinition::register_for` and `split_energy` look a holiday up
  only when a weekday-restricted window would otherwise match. All-days
  definitions, such as every § 14a Modul 3 one, never compute the holiday
  calendar. Answers are unchanged; a minute-by-minute test over 2026 holds them.
- The module docs and the billing guide state the rule exactly: validity on
  the Berlin day, first match, the holiday clause, the fallback, both DST
  changes.

## [0.33.0] — 2026-12-07

The Eichfrist extended.

### Added

- `Gueltigkeit::with_extension(last_day)`: the authority's § 35 MessEV
  extension of a lot, as the day it decided. Call it again for a follow-up
  extension. `last_day()`, coverage and `latest_application_day()` follow the
  extended end, and `end_rule()` reports `Endregel::Verlaengerung`
  („MessEV § 35 Satz 1").
- `EichfristError::ExtensionNotLater` and
  `EichfristError::ExtensionAfterApplication`. Record an extension before an
  application for Eichung, because the extension moves the § 38 deadline.

### Changed — breaking

- `Endregel` has a new variant, `Verlaengerung`. A `match` over it needs an arm.

Citations stay spelled „Satz", as the statutes write it, in every rule.

## [0.32.0] — 2026-12-06

The Anlage 7 names in full.

### Changed — breaking

- `Gueltigkeit::start()` returns `Option<Beginn>` with `event_day` and `rule`
  instead of a `(Date, Beginnregel)` tuple. The day is the event the period
  runs from, not itself counted (§ 187 Abs. 1 BGB); it was never shifted.
- `Messgeraet::name()` names every device kind and flow bound of its MessEV
  Anlage 7 row. 5.6.3, for example, now reads „Balgengaszähler über 10 bis unter
  25 m³/h, Turbinenradgaszähler mit Schmierungseinrichtung bis 4 000 m³/h,
  Wirbelgaszähler". Most labels change; operating conditions (filter,
  battery, comparison schedule) stay in the variant docs.

## [0.31.0] — 2026-12-06

The Eichfrist says why.

### Changed — breaking

- `Gueltigkeit::new` refuses `Fristbeginn::Kennzeichnungsjahr` for a period in
  months of a year or more that is not whole years
  (`EichfristError::MarkingYearAmbiguous`): MessEV § 34 Abs. 2 Satz 2 presumes
  the year, and the day moves the end by a year. Pass
  `Fristbeginn::Inverkehrbringen(day)`. 0.30 counted from 31 December.

### Added

- `Gueltigkeit::start()` (the day counted from and its `Beginnregel`) and
  `end_rule()` (`Endregel`); each rule has a German `name()` and a
  `citation()` such as `"MessEV § 34 Abs. 1 Satz 3"`.
- `Gueltigkeit::latest_application_day()` (MessEG § 38: 70 days before the last
  day) and `application_timely()`.
- `Messgeraet::name()`: a German name per Anlage 7 row.

### Documentation

- The regulatory basis lists the Eichfrist. The site serves `llms.txt`, an
  index of the guides for answer engines.

## [0.30.0] — 2026-12-06

The Eichfrist, and two modules removed.

### Removed — breaking

- **`grid::ausfallarbeit`** (Redispatch 2.0, BilAReM Kap. 3) with
  `precision::AUSFALLARBEIT_DP` and `AUSFALLARBEIT_STRATEGY`.
- **`eeg::negative_prices`** (EEG § 51, § 51a) with `EegError::NotQuarterHour`
  and `EegError::Missing`, which only it returned.

### Added

- **`vee::eichfrist`**: until when a meter's values may be billed.
  `Gueltigkeit::new(Messgeraet::ElektronischerZaehler, Fristbeginn::Kennzeichnungsjahr(2026))`
  ends on 31.12.2034. It covers MessEV § 34 Abs. 1–3 (the year-end and
  month-end rules, the presumed marking year, a late re-verification counted
  from the old end, a restart after more than a year of disuse), the Anlage 7
  periods for water, gas, electricity, heat and gas-quality devices as
  `Messgeraet` (coded by Ordnungsnummer, `"6.3"`), MessEG § 37 Abs. 2
  (`ended_early`) and § 38 (`with_application`). It answers `last_day`, `end`,
  `covers`, `covers_day` and `covers_interval`, all judged in Europe/Berlin.
- `SECURITY.md`; `#![forbid(unsafe_code)]` in the downstream check crate.

### Documentation

- The site has a status section. The VEE guide covers the Eichfrist.

## [0.29.1] — 2026-11-29

### Documentation

- The `allocation::community` and `allocation::sharing` module docs no longer
  link to an external contract; the rules they state are unchanged.
- *Design*: the rounding table lists `MINDESTLEISTUNG_W_DP` (whole watts,
  rounded up), and the page no longer claims the crate has no procedural
  macro dependency (`thiserror` and `serde`'s derive are).
- The `zaehlzeit` module docs point at `Zaehlzeitdefinition::in_land`, the
  builder, rather than the field.

## [0.29.0] — 2026-11-29

The answers to the 0.28 reports from the consuming crates: a `dec!` that works
in a crate depending only on `metering`, one call for a Lastgang's direction,
and the community allocation's window totals.

### Changed — breaking

- **`dec!` is this crate's own macro**, `metering::dec!` (and in the prelude).
  It expands through `$crate`, so a crate with no direct `rust_decimal`
  dependency compiles it, and it is evaluated in a `const`. It takes a plain
  decimal literal: an exponent, a radix prefix or a type suffix is a compile
  error, as is a value `Decimal::from_str_exact` refuses. The
  `rust_decimal_macros` dependency is gone.
- **`rust_decimal` is a dependency without default features.** Its defaults
  enabled `rust_decimal/serde` in every build that used `metering`, even
  without this crate's `serde` feature. A consumer that relied on that for
  its own `Decimal` fields enables the feature itself.
- **`community::allocate` returns an `Allocation`** instead of
  `Vec<AllocationRow>`. It dereferences to the rows, so `out[0]`, `out.len()`
  and `for row in &out` are unchanged. It adds `window()`, `rounding()`,
  `totals()`, `participant(&MeloId)`, `rows()` and `into_rows()`.
- **`AllocationError::TotalOverflow { meter }`** is a new variant: a window
  total that a `Decimal` cannot hold, for the plant or a participant.
- **`serde`**: an `Allocation` is `{"from", "to", "rounding", "rows"}`.
  Reading one recomputes its totals, and rows that do not tile the window or
  do not share one roster are refused.

### Added

- `metering::rust_decimal`, re-exported, beside `metering::jiff`.
- `community::Totals` and `community::ParticipantTotal`: exact sums over the
  window of generation, pool, credited energy, residual, and per participant
  consumption, credited energy and net grid draw. `allocated + residual ==
  pool` holds over the window as on every row.
- `ObisCode::lastgang_direction` and `Series::lastgang_direction`: the
  direction of an electricity Wirkarbeit Lastgang (`1-0:1.29.x`,
  `1-0:2.29.x`), `None` for every other channel and for a series without one.
- The community and sharing module docs link the stack's energy-sharing
  contract.

## [0.28.0] — 2026-11-29

The date-time stack is `jiff` 1, as in the crates `metering` is used beside.
No calendar answer moved.

### Changed — breaking

- **`time` and `time-tz` are replaced by `jiff` 1**: `OffsetDateTime` →
  `jiff::Timestamp`, `Date`/`Time`/`PrimitiveDateTime`/`Weekday` → their
  `jiff::civil` counterparts, `Duration` → `jiff::SignedDuration`.
- Years are `i16` and months `i8` (1–12) everywhere — `FIRST_YEAR`,
  `DayBoundary::month(year, month)`, `DynamicSlpProfile::insert`,
  `Quarter::of_month`, `MonthDraw`, `heizkosten::verbrauchsinformation`, …;
  `WeekOutcome::iso_week` is `i8`.
- `calendar::berlin()` returns `&'static jiff::tz::TimeZone`, compiled in
  from `jiff-tzdb`; `calendar::to_berlin` returns `jiff::ZonedDateTime`.
- **`serde`**: instants (RFC 3339), dates (ISO 8601) and durations (ISO 8601,
  `"PT23H"`) are strings in **every** format, binary ones included. Reading
  takes only a string, normalises an offset and refuses a leap second
  (`23:59:60`). Re-serialise stored values. The feature no longer enables a
  feature of the date-time crate.
- Instants in messages and error texts print as RFC 3339.
- `para14a::mindestleistung_direktansteuerung` returns a `Mindestleistung`,
  `mindestleistung_ems` an `Option<Mindestleistung>`; `.kw()` is the old value.
- `negative_prices::volllastviertelstunden_of` returns `None` outside 1–12.

### Added

- `Mindestleistung::watts()` — the § 14a floor in whole watts, rounded
  **up**: the Mindestleistung is *"einen mindestens zu gewährenden
  netzwirksamen Leistungsbezug"* (BK6-22-300 Anlage 1 Ziff. 4.5), so
  0,4 × 20,001 kW answers 8 001 W, never 8 000.
- `Period::intervals(resolution)` — the slots tiling a period, in order.
- `calendar::from_berlin(DateTime)` — the instant of a Berlin wall-clock time.
- `metering::jiff` re-export; the prelude adds `Timestamp`, `SignedDuration`,
  `Date` and `date`.

## [0.27.0] — 2026-11-28

### Changed — breaking

- `community::allocate` takes an explicit electricity window and a
  `ShareRounding` policy. Pass `period.range()` for a Berlin day or month.
  For three uncapped shares of 10 kWh, `Quantity` credits 3.333333 kWh each
  and `Fraction` credits 3.333330 kWh each.
- `AllocationError::Unavailable` replaces `Misaligned` and identifies the
  source, instant and cause of the earliest unavailable quarter.

### Added

- `Series::billable_quarters` borrows the billable intervals in a complete
  electricity window.

### Fixed

- Community credits, residuals and net grid draws use exact intermediates.
  Unrepresentable results return `AllocationError::Overflow`.
- `DayBoundary::day_of` returns `None` when conversion to Berlin time would
  exceed the calendar range.

## [0.26.0] — 2026-11-20

MiSpeL applicability moves into the crate, and its effect date is corrected.

### Fixed

- **MiSpeL takes effect on 21.10.2026**, not 01.10.2026 (the adoption date): Tenorziffer 8 ties the effect to the Bekanntgabe, which the Amtsblatt notice of 07.10.2026 fixes two weeks later (§ 73 Abs. 1a EnWG).

### Added

- **`eeg::mispel::geltung`** — `geltung(Optionsart, Umstaende)` returns the first day the Festlegung governs a site and the Tenorziffer that set it (8, 9 a or 9 b), with `WIRKSAM_AB` and `EINVERSTAENDNIS_BIS` as constants. You pass the operators' consent and the state-aid approval date; `Umstaende` has no `Default`.
- **`Zeitraum::ab(jahr, erster_tag)`** — the Kalenderjahr or Rumpfjahr to evaluate, or `None`.
- **`EegError::NoStateAidApproval`** — the Pauschaloption without an approval date.

### Changed — breaking

- **`Pauschaljahr`**: new fields `p1`, `p3`, `p4` hold the applied limits — the Rumpfjahr's in a Rumpfjahr. `grenzen` is renamed **`kalenderjahr`**. Migrate `y.grenzen.p4` to `y.p4`, or to `y.kalenderjahr.p4` for the whole year's.

### Documentation

- The 0.25.0 migration table gains `local_day`, `local_gas_day` and `to_berlin`.

## [0.25.0] — 2026-10-09

A hard cut: the crate is rebuilt around a validated `Series`, every rounding
names its strategy, and wrong results found by an audit are fixed. Nothing is
kept for compatibility.

### Fixed — wrong results

- **Forecast** multiplied by the seasonal factor instead of dividing; missing intervals now lower the observed days, not the rate.
- **§ 14a** `mindestleistung_ems` now groups Fallgruppe b and c devices per BK6-22-300 Anlage 1 Ziff. 2.4.2 (three 5 kW heat pumps → one 15 kW device → 6,0 kW).
- **Modul 3**: restricting to billed quarters (permitted by the BDEW AWH) was reported as a violation; HT energy was booked in unbilled quarters.
- **EN 50160** pooled phases and weeks; an empty series was compliant.
- **Validation**: grade C without a finding; coverage above 100 %; zero runs ignoring gaps; rule V07 could never fire alone.
- **Substitution**: duplicates resolved by input order; coarser intervals double-counted; rejected values never replaced; long gaps carried a substitute forward as measured; `ZeroFill` interpolated.
- **Allocation**: a proportional § 42b share could exceed the generation; single-tenant and community paths disagreed; one negative value aborted a year.
- **§ 42c**: a non-operational gateway qualified; missing coverage counted as delivery.
- **Readings**: `consumption_between` ignored argument order and register.
- **OBIS**: power registers reported kWh; Zustandszahl and Brennwert reported m³; a Brennwert's period code was read as a tariff register.
- **Holidays** carry years of validity (no Frauentag before 2019, nationwide Reformationstag 2017 only); SLP-Strom day typing gives 24.12 and 31.12 the Saturday profile unless on a Sunday.
- **Calendar**: panics and inverted months at the edge of the date range; sub-daily buckets anchored to the Unix epoch instead of the local day.
- A non-ASCII resolution string panicked (reachable through serde).
- Resample and aggregation summed import and export together.
- SLP-Gas allocation-temperature weights use the Leitfaden's four decimals (−0,2399 °C in its worked example); h-values are not rounded.

### Changed — breaking

- **Modules** grouped: `series`, `time`, `ids`, `vee`, `billing`, `slp`, `gas`, `heat`, `grid`, `allocation`, `eeg`, `precision`, `prelude`; the root re-exports only the core nouns.
- **`Series`** is the pipeline input: sorted, unique, aligned to its `Resolution`, one channel. `MeterInterval` has private fields and a fallible constructor.
- **Calendar**: `Resolution` is a closed set; `DayBoundary`/`Period` is the only calendar API.
- **Validation**: `vee::validation::validate(&Series, &Rules) -> Report` (grade, findings, coverage).
- **Substitution**: `vee::substitute::substitute(&Series, &Report, &Policy) -> Filled` — gaps ≤ 2 h interpolated (Z92), longer gaps from comparable days (ZJ2 electricity, Z95 gas), rejected values replaced with the original kept, optional register anchor; carry-forward (Z93) gas-only and opt-in.
- **Aggregation**: `aggregate(&Series, Period)`, `resample(&Series, Resolution)`.
- **Allocation**: `allocation::formula::Formula` evaluates the UTILTS AHB 1.1 Berechnungsformel; one § 42b engine, `allocation::community::allocate`.
- **Rounding** names its strategy (`precision`): kaufmännisch where no source states a mode, half-to-even where the SLP-Gas Leitfaden says *mathematisch*, truncation for the § 42b share and the formula quotient.
  - Values change at ties: `SUBSTITUTE_DP`, `BENUTZUNGSDAUER_DP`, `FORECAST_DP`, `DYNAMIZATION_DP`, `DYNAMIZED_VALUE_DP`, the seasonal factor (were half-to-even).
  - Unchanged: `KUNDENWERT_DP`, `PERCENT_DP`, `ALLOCATION_DP`, G 685.
  - The dynamisation polynomial is exact `Decimal`; the SigLinDe sigmoid is the only float crossing.
- **Errors**: `ParseError` carries a kind; serde of every coded enum accepts what `FromStr` accepts.
- **`#[non_exhaustive]`** on errors, code lists, findings, configs and results.
- **Citations** move to EDI@Energy Allgemeine Festlegungen 6.1d and MSCONS MIG 2.5 / AHB 3.2 (binding 01.10.2026); no cited clause changed, no behaviour moved.
- **MSRV** 1.88; dependency floors as the minimal-versions job proves (`serde` 1.0.220).
- **Docs**: published statements corrected to match the code; a test refuses internal paths in published files.

- The published package holds only the crate, its tests, the example and the guide
  prose its doctests compile — no repository tooling.
### Migration

| Old | New |
|---|---|
| `validate_intervals`, `ValidationConfig` | `vee::validation::validate`, `Rules` |
| `fill_gaps`, `FillGapsConfig` | `vee::substitute::substitute`, `Policy` |
| `AggregationConfig` | `aggregate(&Series, Period)` |
| `IntervalResolution` | `time::resolution::Resolution` |
| `calendar::day_start_utc` and the `*_start_utc`/`*_end_utc`/`*_range_utc` family | `DayBoundary::{day, month, year}` → `Period` |
| `calendar::local_day(instant)`, `calendar::local_gas_day(instant)`, the method `DayBoundary::local_day` | `DayBoundary::{Strom, Gas}.day_of(instant)` — returns `Option<Date>` |
| `calendar::to_berlin` | `time::calendar::to_berlin` (not re-exported at the root) |
| `AggregationRule`, `compute_virtual_meter` | `allocation::formula::Formula` |
| `compute_ggv_allocation`, `compute_community_allocation` | `allocation::community::allocate` |
| `compute_imbalance`, `network_losses`, `blindmehrarbeit` | `ImbalanceSaldo::new`, `NetworkLosses::new`, `ReactiveBalance::new` |
| `MeterInterval { … }` literals | `MeterInterval::new` (or `quarter_hour`) |
| `measurement_series`, `measurement_point`, `lifecycle` | removed |

### Added

- `eeg::mispel` — MiSpeL (BNetzA 618-25-02, adopted 01.10.2026): Abgrenzungsoption (Anlage 1, A1–A11) and Pauschaloption (Anlage 2, P1–P5, Rumpfjahr).
- `eeg::negative_prices` — EEG § 51/§ 51a: zero-value quarter-hours, Vergütungszeitraum extension, Volllastviertelstunden, § 51 Abs. 3 energy.
- `eeg::zeitgleichheit` — EnFG § 46: per-interval Zeitgleichheit and the statutory worst-case estimate.
- `heat::heizkosten` — HeizkostenV § 6a monthly information, § 9 Abs. 3 fuel quantity, § 9a estimation.
- Validation rules: stale values, seasonal outlier, Längsvergleich (load curve against register advance).
- Forecast accuracy: `wape`, `mase`, `annual_energy_error`; an SLP-weighted projection.
- `grid::ausfallarbeit::spitz_fluktuierend_kwh` (BilAReM 3.2.2.1 / 3.2.4.1).
- CI: cargo-deny, minimal-versions, MSRV tests, PR mutation testing, trusted publishing with provenance and SBOM, OpenSSF Scorecard.

### Removed

- `lifecycle`, `measurement_point`, `measurement_series` and the provenance types — master-data and process state, not quantities.
- The forecast's Student-t prediction interval, which understated the spread.
- `virtual_meter`, `aggregation_rule`, the public Hampel functions, the calendar free functions, and duplicate parse/format helpers.

## [0.24.0] — 2026-09-18

Two new modules, a wider set of source scans, and corrections to several claims
the crate made about what it could not verify.

### Added

- **`ausfallarbeit`** — Redispatch 2.0 (BNetzA BK6-23-241, BilAReM Kap. 3). The
  Wert der Leistungslimitierung for the Aufforderungs- and Duldungsfall and the
  Referenzprofilverfahren; the Pauschal formulas for Wind, Solar and
  nicht-fluktuierende Erzeugung; the Spitzabrechnung for the last of those; the
  solar Anlagenfaktor table, which is in UTC+1; `p0_kw`, which requires
  `Measured` rather than `is_billable()`; and `PAUSCHAL_BESTANDSSCHUTZ_ENDE`
  (31.12.2028). The quantity is **signed**: a positive Redispatch yields
  Mehrarbeit as a negative Ausfallarbeit.

  The Spitz and vereinfachte Spitz variants for fluctuating plants need a power
  curve and a site model, so their theoretical series is an argument.

- **`allocation::allocate_cascading`** and **`AllocationKey::Cascading`** — a
  key where a share its holder cannot use passes to whoever still has room.
  Proportional by construction, with no pass limit and no
  `ProportionalCascading`.
- **`AllocationKey::EqualShares`** — [EnWG § 42b Abs. 5 Satz 3], equal division
  where the agreement is silent.
- **`aggregation::STROMNEV_AUSSERKRAFT`** (31.12.2028), referenced by
  `spitzenleistung_at` and `benutzungsdauer_h`. Nothing gates on it: the
  quantities stay correct, the basis for billing on them lapses.
- `BillingPeriod::{covered_secs, period_secs, coverage_overcounts}`,
  `AnnualForecast::{billable_count, excluded_count}`,
  `AllocatedPart::{capacity, at_capacity}`, `PERCENT_DP`, `DYNAMIZATION_DP`,
  `DYNAMIZED_VALUE_DP`.
- **`tests/arithmetic_conventions.rs`** — scans rejecting a quotient used as a
  factor, and a rounding width written as a literal.
- A **`cargo-semver-checks`** CI lane and `just semver`, with
  `--release-type patch`: without it a 0.x minor bump declares a major change
  and every lint is skipped.
- `specs/`: the BDEW Ausfallarbeit Leitfaden, the BK6-23-241 Beschluss and its
  BilAReM annex, the GaBi Gas 2.1 Beschluss, and the BDEW 2025 SLP workbook —
  all fetched by `just specs`.

### Fixed

- **`allocation::allocate` divided before multiplying** on the `Proportional`
  branch. Three tenants of 4 kWh against 9 kWh received 2.999999 each, while the
  per-tenant path beside it multiplied first.
- **`assess_en50160` reported the wrong worst sample** for the asymmetric
  absolute voltage limit, scoring by distance from nominal.
- **The forecast interval was computed over partial boundary days**, and
  **`seasonal_factor` halved itself** when the prior year reached only partway
  into the shifted window.
- **`validate_intervals` reported V01 as evaluated** over an empty series with
  no declared period.
- `to_lastgang` no longer writes a zero `register_capacity` into a `Rollover`.
- `voltage_out_of_range` guards `Un <= 0` and performs no division.
- Three further quotients used as factors: `delta_pct`, `network_losses`,
  `voltage_out_of_range`.
- Four quote-harness normalisation classes: a soft hyphen takes its line break
  with it; Mathematical Alphanumeric Symbols fold to ASCII; the comment marker
  is stripped before hyphenation is joined; a line break at a hyphen keeps it
  before a capital or a digit.

### Changed

- **`classify_messtyp` returns `Option<Messtyp>`** — an empty series returned
  `Slp`.
- **`warm_water_heat_kwh` returns `Option<Decimal>`** — below the 10 °C
  cold-water reference it returned a negative heat quantity.
- **`ImbalanceSaldo::contracted_kwh` → `bilanziert_kwh`**; GPKE Kap. 8.4 and
  GaBi Gas 2.1 Ziff. 3a both compare against what was *allocated*.
- **`IMBALANCE_PCT_DP` → `PERCENT_DP`**, shared with `network_losses`.
- **`ZustandszahlParams::niederdruck` → `::below_one_bar`**;
  `K_EINS_GRENZE_MBAR` is exclusive.
- `AllocatedPart::forgone()` is clamped at zero.
- **Dependency floors** raised to the oldest versions the suite runs against:
  `rust_decimal 1.37`, `time 0.3.47`.
- The README and every `site/content/` page are `include_str!`'d into a
  `#[cfg(doctest)]` module, so rustdoc runs every published block;
  `tests/doc_samples.rs` is removed.

### Removed

- `tests/doc_samples.rs`, superseded by the doctested pages above.

### Documentation

- **The opt-in validation-rule account was wrong in four places.** Four rules
  always run; seven hang off six settings; two of those have no default.
  `ValidationConfig::default()` **is** `rlm_strom_15min()`.
- **The 2025 SLP value tables are not licensed** — they are a free BDEW
  workbook. They are not embedded because the Anwendungshilfe lets a
  Netzbetreiber bill on the 2025 set, the 1999 set, its own, or a mixture.
- **The 2025 Dynamisierungsfunktion is published only as an image**, verified in
  both places BDEW publishes it.
- The EN 50160 share tolerance absorbs binary rounding rather than conceding to
  the standard; limits are cited as EN 50160:2022; `voltage_percentile` is a
  report line, not the conformance test.
- § 42c Abs. 3 Nr. 2 says nothing about a key's shape.
- New site page **Redispatch and Ausfallarbeit**; the four allocation keys and
  the cascade's design points documented.

## [0.23.0] — 2026-09-05

A full audit — of the arithmetic, of the vocabulary, and of every passage the
crate presents as verbatim source text. Three findings shaped the release.

**The Ersatzwert vocabulary was invented.** EDI@Energy publishes the list this
crate needs: `STS+Z40 Grund der Ersatzwertbildung` names 28 reasons and
`STS+Z32 Ersatzwertbildungsverfahren` 13 methods, in MSCONS MIG 2.4c. This
crate had seven reasons of its own devising, which every consumer building a
MSCONS had to map onto the real ones — a mapping that is not one-to-one, so the
reason changed meaning at the market boundary. The published list replaces it,
each variant carrying its code and its German title verbatim.

**Two divisions ran in the wrong order.** `demand_kw` and the GGV share divided
before multiplying, which rounds a quotient to 28 significant digits and then
scales the error up. Both multiply first now. The visible consequence: three
equal tenants against 9 kWh of generation now exhaust it exactly, where before
they came three millionths short.

**Three quotes did not match their sources.** A truncated sentence presented as
complete, a paraphrase (*"sowie"* for a numbering the Festlegung prints with
trailing dots), and an elision without an ellipsis. `just quotes` is the harness
that found them, and it is now a script in the repository rather than a
procedure in a notebook: it checks all 66 German passages against the PDFs in
`specs/`, and 65 of them verify mechanically.

### Added

- **`MeterInterval::measured`, `::quarter_hour`, `::hour`, `::with_quality`,
  `::with_obis`** — the hottest type in the crate no longer needs a five-field
  struct literal at every call site. Named after what they claim: there is no
  `new` that picks a quality nobody asked for, and `Unknown` — the `Default` —
  stays reachable only by asking for it.
- **`rollout::FeedInWaiver` and `RolloutAssessment`** — see *Fixed*.
- **`rollout::MME_DEADLINE`** — § 29 Abs. 3 MsbG: an Optionsfall is not "nothing
  is owed", it is a moderne Messeinrichtung by 31 December 2032.
- **`substitute::ReferenceDayMatch`** — the Vergleichstag rule. A public holiday
  is a Sunday in load terms, so averaging a 1 May gap over the previous working
  Fridays overstates it. `FillGapsConfig::matching_day_types(land)` switches the
  prior-period index from (weekday, time) to (SLP day type, time), which also
  widens the pool: a Wednesday gap draws on every Werktag of the reference week
  rather than on one Wednesday.
- **`tests/scale.rs`** — a settlement year (35 040 quarter-hours) and a
  minute-sampled day through the whole pipeline. Not a benchmark: a smoke alarm
  for accidental quadratic behaviour, which reading alone has already missed
  once.
- **`SubstitutionReason` is the market's list** — 28 variants from `STS+Z40`,
  MSCONS MIG 2.4c (binding since 03.04.2024; MIG 2.5, binding 01.10.2026,
  carries the identical list). Each has `code()` (`"Z75"`), `from_code()`,
  `description()` (the published German title) and `applies_to(Sparte)`.
- **`SubstituteMethod::market_code(Sparte)`** — the `STS+Z32`
  Ersatzwertbildungsverfahren, which depends on the commodity: interpolation is
  `Z92` for both, a prior-period average is `ZJ2` for Strom and `Z95` for Gas,
  and a held value is `Z93` for Gas and **has no Strom code at all**. A zero
  fill has none anywhere, because it is not an Ersatzwertbildung.
- **`QualityFlag::market_code()`** — the MSCONS `QTY` Mengen-Qualifier: `220`
  Wahrer Wert, `67` Ersatzwert, `187` Prognosewert, `Z18` Vorläufiger Wert, `20`
  Nicht verwendbarer Wert. `Calculated`, `Corrected` and `Unknown` return `None`,
  and the documentation says what the market uses instead.
- **`reactive`** — Blindmehrarbeit, the kvarh beyond the Netzbetreiber's
  Freigrenze: `blindmehrarbeit(wirkarbeit, blindarbeit, limit)` with
  `ReactiveLimit::half()` (the *50 % der Wirkarbeit* formulation) and
  `::cos_phi_0_9()`. Exact — one product, one difference, no division.
- **`BillingPeriod::benutzungsdauer_h`** — the Benutzungsstundenzahl
  § 17 Abs. 1 StromNEV makes the Netzentgelt depend on, and whose 2 500 h kink
  Anlage 4 zu § 17 Abs. 2 defines the Gleichzeitigkeitsgrad around. Cut to
  `BENUTZUNGSDAUER_DP`.
- **`BillingPeriod::uniform_resolution`** — `false` when the series mixes
  interval lengths, which makes the Spitzenleistung an upper bound rather than a
  measurement. The crate does not guess which resolution was meant and no longer
  stays silent about the question being mixed.
- **`FilledSeries::unplaced`** and `placed_everything()` — input intervals that
  landed on no grid slot. `fill_gaps` had dropped them and substituted their
  slots, which is the one outcome worse than refusing: a measured value silently
  replaced by an invented one.
- **`SUBSTITUTE_DP`, `IMBALANCE_PCT_DP`, `BENUTZUNGSDAUER_DP`** — the cuts for
  values that reach a report, alongside the existing `ALLOCATION_DP` and
  `FORECAST_DP`.
- **`scripts/verify_quotes.py`** and `just quotes`.
- `specs/` gained the MSCONS MIG 2.4c and 2.5, and `just specs` fetches them.

### Changed — breaking

- **`classify_rollout_obligation` returns a `RolloutAssessment`**, not a single
  `RolloutObligation`, and takes a fourth argument (the § 29 Abs. 5 waiver). The
  grounds of § 29 Abs. 1 are joined by *"sowie"* and are cumulative; a 9 000 kWh
  household with a heat pump is Nr. 1 **and** Nr. 2a, and returning the first
  match understated what is owed.
- **`Dynamization::factor` and `::apply` return `Option`.** The polynomial is a
  quartic fitted to a year: at `t = 400` the 1999 function has already fallen
  through zero. A day number outside 1..=366 is now refused rather than scaled
  by a plausible-looking value, and `DynamicSlpProfile::value_at` propagates the
  refusal.
- **`SubstitutionReason`'s variants are all new.** The nearest replacements:
  `NoMeasurementAvailable` → `NoAccess` (`Z74`), `MeterFault` →
  `MeteringEquipmentFault` (`Z81`), `GatewayCommFailure` →
  `CommunicationFailure` (`Z75`), `PlausibilityCheckFailed` →
  `ImplausibleValue` (`ZA1`), `MeterExchangeInterpolation` → `DeviceExchange`
  (`Z78`), `ManualCorrection` → `CalculationChanged` (`ZA5`) or
  `DataProcessingError` (`ZA7`) depending on which happened. `Other` has no
  replacement: the market list is closed, and a reason outside it cannot be
  transmitted.
- **`MeterInterval::demand_kw` computes `value × 3600 ÷ secs`**, one division
  instead of two. Unchanged for every interval length that divides 3 600 —
  which is every one the market uses — and more accurate for the rest.
  `resample` calls it rather than carrying a second copy of the formula.
- **The GGV proportional share multiplies before it divides.** Shares can move
  by up to one unit in the sixth decimal place, always towards the exact value.
- **A substituted value is cut to `SUBSTITUTE_DP`.** An interpolation across an
  awkward span and a prior-period average over a sample count that does not
  divide could both write a 28-digit quotient into the returned series.
- **`AnnualForecast::daily_average_kwh` is cut to `FORECAST_DP`, and the
  projection is computed from the cut value**, so the projection reproduces from
  the figures the report states — which is what MessEV § 25 Nr. 7 asks of *"die
  verwendeten Werte"*. Doubling every reading now doubles the projection to
  within a year's worth of the last reported place rather than exactly.
- **The prediction interval uses Student's t with n − 1 degrees of freedom**
  rather than the normal 1.96. σ is estimated from the same short window the
  projection is; at the seven days the crate will project from, the interval is
  25 % wider and the previous one was too narrow.
- **`ImbalanceSaldo::delta_pct` is cut to `IMBALANCE_PCT_DP`** (2), matching
  `NetworkLosses::verlust_prozent`.
- **`QualityConfig` gained `max_review_findings` and
  `min_review_coverage_pct`.** The `C`/`F` line was two literals in the grading
  expression; where "route this to review" ends and "reject it" begins depends
  on what a Klärfall queue can absorb, which is not this crate's decision.
- `FilledSeries` and `BillingPeriod` gained fields, so struct literals of either
  need updating.

### Fixed

- **§ 29 Abs. 1 Nr. 2 MsbG owes a Steuerungseinrichtung at *both* its letters.**
  The crate asked for one only where a § 14a agreement existed; a plant above
  7 kW needs one too, unless the Abs. 5 waiver applies — feed-in permanently
  limited to 0 % **and** declared in Textform, both or neither.
- **§ 29 Abs. 1 Nr. 2b is quota-conditional.** It applies *"soweit dies
  erforderlich ist"* to reach the § 45 Abs. 1 quotas, which depends on the
  Messstellenbetreiber's own portfolio. `RolloutObligation::is_quota_conditional`
  reports the condition instead of treating every plant above 7 kW as due today.
- **`ROLLOUT_MILESTONES` says which of the four § 45 Abs. 1 schedules it is** —
  Nr. 4, the ordinary Letztverbraucher track. Nr. 1 and Nr. 2 are measured in
  installed kilowatts and Nr. 3 splits by Einbaufallgruppe; presenting one table
  as *the* Fahrplan made four different denominators look like one.
- **§ 60 Abs. 2 MsbG places Ersatzwertbildung in the Smart-Meter-Gateway
  *conditionally*.** The duty depends on a BSI assessment and a BNetzA
  Festlegung, and until one exists Satz 2 expressly permits the preparation to
  happen outside the gateway. The crate had quoted the first half and described
  the placement as settled.
- **§ 60 Abs. 6 is owed *"unter Beachtung mess- und eichrechtlicher Vorgaben"*.**
  The three-year ceiling is not the only clause in the sentence.
- **V05 breaks a zero run at a discontinuity.** Zeros either side of a gap are
  two runs, not one: what happened in the hole is unknown, and reporting a stuck
  meter across it claims a measurement nobody took. Adjacency is the same test
  V01 uses, so the two rules cannot disagree about whether a series is
  continuous.
- **V01 no longer manufactures a gap behind an overlapping interval.** Sorted by
  `from`, a short interval swallowed by a long one is followed by a start
  earlier than the long one's end; the pairwise comparison reported the covered
  space as missing. Gaps are measured against the furthest end seen so far — the
  same correction V02 already had — at the head and tail as well.
- **HeizkostenV constants are `dec!` literals.** They were parsed from strings
  with `unwrap_or` fallbacks that would have silently computed with `2` instead
  of `2,5`, or dropped an adjustment factor to `1`.
- **`session::cumulative` no longer has a zero fallback** on an unreachable
  branch. A cumulative that drops to zero mid-series turns the next slot
  negative — an unreachable branch must not be the one that breaks the invariant
  the module rests on.
- **`gas_m3_to_kwh_hs`'s doc example** stated 1 029,90 kWh for an arithmetic
  that yields 1 030,102, and asserted only that the result exceeded 1 000.
- **`QualityFlag::Calculated`** was glossed *Vorläufiger Wert*, which is
  `Preliminary`'s term. It is a *Rechenwert*.
- The kW branch of `normalize_to_kwh` divides once rather than twice.
- Three misquotes: the Anwendungshilfe sentence in `virtual_meter` was cut short
  and closed with a full stop the source does not have; the § 14a Ziffern were
  cited without the dots the Festlegung prints; and the Ziff. 2.4.2 grouping
  sentence dropped *"im Sinne dieser Festlegung"* without an ellipsis.

## [0.22.0] — 2026-08-31

A consumer-feedback round from a workspace that upgraded `metering` 0.19 → 0.21
alongside `meterstore` 0.6 → 0.8. One report, and it is the kind a library
should take seriously: **`metering/serde` was changing a serde contract for
crates that never named `metering`.**

Cargo features are additive and global to a build graph. The `serde` feature
here enabled `rust_decimal/serde-str`, which replaces the *global*
`Deserialize` impl for `rust_decimal::Decimal` — so switching this crate on
made `{"price": 30.0}` stop deserialising in unrelated services in the same
workspace. In the reporting workspace, a crate with no dependency on `metering`
at all passed its own `cargo test -p …` and failed the workspace run, and the
deployed binary would have accepted a float that CI said it refused.

The mirror image was the worse half and nobody had hit it yet:
`rust_decimal/serde-float` enabled by **any** crate in the graph would have
turned this crate's quantities into `f64` on the way out — silently, in a
library whose entire claim is exact arithmetic.

Both are gone. `metering` now enables **no `rust_decimal` feature at all** and
writes the representation on its own fields.

A self-audit ran alongside it. Every German passage the crate quotes as
verbatim source text was re-checked against the published PDF, character by
character; six did not match, and one of those turned out to be two different
sentences from two different sections of the same document, spliced. The
Zustandszahl — the one link in the gas chain the crate demanded from its caller
without offering a way to derive it — is now computed. And the two
documentation conventions that were enforced by review became a test.

### Changed — breaking

- **The `serde` feature is `["dep:serde", "time/serde"]`.** It no longer
  enables `rust_decimal/serde-str`, or any other `rust_decimal` feature.

  Every `Decimal` field of every `serde` type in this crate carries
  `serde(with = "crate::wire::decimal")` (and the `_option`, `_vec`, `_array`,
  `_map` forms for the container-shaped ones). The bytes are unchanged — a
  quantity was already its exact decimal string, in JSON and in postcard — and
  they are now the same bytes under **every** feature combination anyone in the
  build graph can select, in both directions.

  *What this changes for you.* If you relied on `metering/serde` to make a
  **bare** `rust_decimal::Decimal` — one on your own type, not on a metering
  type — round-trip through bincode or postcard, or to refuse a JSON number,
  that no longer happens by accident. Enable `rust_decimal/serde-str` on your
  own workspace pin, where the decision is visible and yours. This crate's own
  types are unaffected: they behaved that way before and behave that way now.

- **Quantities are parsed exactly.** The deserialiser is
  `Decimal::from_str_exact`, so a string carrying more digits than a `Decimal`
  can hold is an error rather than a silent rounding, and scientific notation
  is no longer accepted. Anything this crate has ever written reads back — a
  proptest over the mantissa and scale extremes holds that in both formats,
  sign and reported precision included.

- **`TryFrom<String>` for `MaloId`, `MeloId`, `BdewCode` and `Eic`.** A generic
  `impl TryInto<BdewCode>` bound is satisfied by the caller's own type, not by
  a deref of it, so a caller holding a `String` had to write `.as_str()` at an
  `impl TryInto<…>` call site and `.parse()?` at the next one for the very same
  value. All four corners — `FromStr`, `TryFrom<&str>`, `TryFrom<String>`,
  `From<T> for String` — now exist on all four identifiers.

### Added

- **`conversion::zustandszahl` — the G 685-3 Zustandszahl, computed.** The
  Brennwert is operator data and this crate still refuses to invent one; `z` is
  a different thing, because it is *computable* from four inputs the rule names
  and two constants DIN 1343 fixes:

  ```text
  z = (T_n ÷ T_eff) × ((p_amb + p_eff) ÷ p_n) × (1 ÷ K)
  ```

  `ZustandszahlParams` carries the four, `hoehenzonen_luftdruck_mbar` is the
  `1016 − 0,12 × H` mbar of a Höhenzone, and `NORMTEMPERATUR_K`,
  `NORMDRUCK_MBAR` and `ABRECHNUNGSTEMPERATUR_C` are the fixed values.
  `ZustandszahlParams::niederdruck` fills in the two G 685-3 *fixes* rather than
  choices — `T_eff = 15 °C` and `K = 1` — and returns `None` at or above one
  bar, where `K = 1` stops being safe and G 685-6 has to be consulted: an
  assumption with a stated limit should refuse to be used past it.

  Evaluated as the single quotient `(T_n × p) ÷ (T_eff × p_n × K)`, so the
  products stay exact and there is one rounding instead of three, and returned
  **unrounded**: the four places `z` is quoted to are the market's rounding and
  `gas_m3_to_kwh_hs_rounded` already applies them at the point of use. Rounding
  here as well would round the same number twice, in the same direction, on
  every invoice in the Höhenzone.

  The worked example every Netzbetreiber Merkblatt prints is a test, end to
  end: 253 m, 22 mbar → `z = 0,9427`; 1 874 m³ at 11,316 kWh/m³ → 19 991,07 kWh.
  A proptest holds the direction in all three arguments, which is what a sign
  or a reciprocal in the wrong place would break while still producing a
  plausible number near 1.

### Fixed — documentation

Six passages quoted as verbatim source text did not match the source. Each was
re-checked against the published PDF and corrected; none changed any
computation, and one of them is a scope difference worth knowing about.

- **Allgemeine Festlegungen Kap. 3** reads *"ergeb**en**en Zeitpunkte"*, not
  *"ergebenden"*. A quotation a reader cannot find by searching the PDF is not
  doing its job.
- **BK6-22-300 Anlage 1 Ziff. 2.3** reads *"entnommenen **elektrischen**
  Leistung"* — a word was missing from the definition of the netzwirksamer
  Leistungsbezug.
- **BK6-22-300 Anlage 1 Ziff. 4.5.2** reads *"Anzahl aller **steuerbarer**
  Verbrauchseinrichtungen"*.
- **§ 42b Abs. 5 EnWG** reads *"wobei die rechnerisch aufteilbare Strommenge
  begrenzt ist auf die Strommenge…"*. The crate had reordered it into
  *"…Strommenge \[ist\] begrenzt …"*, which marks an insertion that was not one
  and hides a reordering that was.
- **BDEW AWH Modul 3** states the two-quarter rule **twice**, and the crate had
  spliced one sentence from each into a single quotation. They differ in scope:
  the overview says *"die drei Netzentgelttarife"*, the operative
  *Rahmenbedingungen* section says *"die Zeitfenster und Preisstufen für HT und
  NT"*. Both are now quoted where they stand.
- **BDEW AWH Modul 3**, again: *"Die Preisstufen und Zeitfenster müssen
  ganzjährig identisch sein"* is not the end of the sentence — it continues
  *", d. h. sie dürfen zwischen den einzelnen Quartalen nicht variieren."*

### Documentation

- **§ 25 Nr. 7 MessEV is now stated as the basis for the whole crate, not just
  for gas.** Almost nothing here is a measured value — a billing period is a
  sum, a register delta a difference, a gas kWh a product, an allocation share
  a quotient — and § 33 Abs. 1 MessEG would forbid all four. § 25 Nr. 7 is the
  exception that permits them, *"sofern die Art der Berechnung und die
  verwendeten Werte für den vorgesehenen Verwendungszweck geeignet sind"*. That
  closing clause is the reason `GasConversionParams` has no `Default`, a
  `QualityFlag` travels with every interval, `substitute` writes an audit trail,
  a validation result reports which rules ran, and a Netzbetreiber's rounding is
  a parameter. It was a footnote in one module; it is now in the crate docs and
  on the *Regulatory basis* page.
- DVGW G 685 is cited by **part** where a part is meant: Teil 2 Brennwert,
  Teil 3 Volumen im Normzustand, Teil 6 Kompressibilitätszahl (which absorbed
  G 486 in the 2020 restructuring).
- The crate docs link to the guides. There was no pointer from docs.rs to the
  documentation site at all, in a crate whose convention is that the long-form
  explanation lives there.
- `Eic::object_type` says what a caller does when their *own* downstream
  rejects an unlisted type letter: gate on `object_type().is_none()` and report
  it there. The parse stays tolerant — the type list is ENTSO-E's to extend —
  and the crate does not make that call in either direction on a consumer's
  behalf. Worth stating, because an EIC now commonly passes through two parsers
  in one process and the strict one runs first.

### Tests

- `tests/serde_representation.rs` grew three mechanical guards, replacing a
  scan that only walked `struct` bodies:
  - `no_timestamp_field_escapes_the_wire_format` and
    `no_decimal_field_escapes_the_wire_format` share one source scan that walks
    **enum variants too** and handles multi-line attributes. A `Decimal` in an
    enum variant was invisible to the old scan; `AggregationRule::fraction` is
    one, and both scans were mutation-checked against a removed attribute.
  - `the_crate_reaches_for_no_rust_decimal_serde_feature` reads `Cargo.toml`
    and fails if a `rust_decimal/serde*` feature comes back. The comment that
    used to explain why became a mechanism.
- `a_quantity_is_a_string_and_a_json_number_is_refused` and
  `quantities_in_containers_are_strings_too` pin the representation for the
  scalar, `Option`, sequence, fixed array and map shapes.
- `every_quantity_round_trips_through_json_and_postcard` is a proptest over the
  full mantissa range and every scale: a strict reader that cannot read its own
  writer is worse than a lenient one, and hand-picked values do not reach the
  extremes where an exact parse would fail.
- **`tests/doc_conventions.rs`** makes two documentation conventions mechanical
  that were enforced by review alone:
  - `no_item_doc_grows_into_a_chapter` — no `///` block over 60 lines. A block
    long enough to bury the item after it has stopped being documentation; the
    guides are where a chapter goes. Two blocks were over and are now trimmed.
  - `reference_docs_are_not_a_changelog` — no *"used to be"*, *"an earlier
    version"*, *"the bug that"* or release number in a reference doc, across
    `src/`, `tests/`, the site pages and the README. History belongs in this
    file. The one exception is `tests/serde_representation.rs`, where *which
    release a tag arrived in* is the fact being recorded.

  Four test doc comments named the defect they were written for rather than the
  property they guard, and are rewritten in the present tense.

## [0.21.0] — 2026-08-30

A round of consumer feedback from a workspace that allocates the
Netzgangzeitreihe of a charging Übergabestelle to sessions and fixed devices,
and then builds MaBiS BK-Summenzeitreihen from the result. Six requests; five
implemented, one already in the crate under another name.

The theme is **conservation**. Two operations sit either side of the settlement
grid — a total spread across slots, and a slot split across claims — and both
had to be arranged so that `Σ = the thing that was divided` is a theorem rather
than a check. Doing that properly meant giving the crate a single allocation
primitive and a single grid, instead of one per caller.

Every removal is a hard cut; no deprecated shims.

### Added

- **`session` — a charging session or device log placed on the metering grid.**
  `split_session(from, to, energy, &samples, &config)` returns one
  `MeterInterval` per grid slot, contiguous and ascending, summing to the
  session total **exactly**.

  Clock-aligned register readings (OCPP `MeterValues` on the
  `ClockAlignedDataInterval`) are used where they land on slot boundaries and
  the resulting slots come back `Measured`; spans that straddle a boundary are
  divided by wall-clock time and come back `Estimated`. That distinction is the
  point of the function: a supplier settling the energy needs to know which
  quarter-hours were measured and which were inferred from a constant-power
  assumption the session did not obey.

  The total cannot drift because the slots are **differences of a cumulative**,
  not a sum with a correction on the last one — so the series telescopes to
  `cum(end) − cum(start)`, whatever rounding the cumulative itself needed.
  Truncation toward zero preserves the order of a non-decreasing function, so no
  slot can come back negative. A register running backwards, a sample outside
  the span and a total the samples contradict are errors, not something absorbed
  into the nearest slot.

- **`allocation` — one pool across many claims, with the residual reported.**
  `allocate(total, parts, basis)` guarantees `Σ allocated + residual = total`,
  exactly, for every key. `AllocationBasis::Fraction` reads a weight as an
  absolute share (the § 42b constant key); `Proportional` normalises it (the
  § 42b proportional key, and anything else with a ratio). An
  `AllocationPart::capacity` is the `Pos()` ceiling of the BDEW Anwendungshilfe.

  Nothing redistributes the residual — no largest-remainder pass. Under § 42b it
  is the generation that fed the public grid, and turning it into a rounding
  correction on somebody's invoice would credit them energy they did not
  receive.

  `validate_key` runs the same checks without dividing anything, so a persisted
  allocation rule can be rejected when it is *stored* rather than a month later
  in a settlement run.

- **`ids::Eic` and `ids::EicType`** — the sixteen-character ENTSO-E Energy
  Identification Code, with its **check character enforced at the parse**.
  Unlike the BDEW-Codenummer, whose Bildungsvorschrift exempts GS1-issued GLNs,
  the EIC scheme has no carve-out, so a mistyped code is rejected where the
  message that carried it is still available to report.

  Verified against the two worked examples in the ENTSO-E *EIC Reference
  Manual* §5.1 (`10X168Y4E6H0041Z`, `10X---ENTSOE---L`), the four German
  Regelzonen and the German bidding zone. `issuing_office()` is a `&str` and
  `object_type()` an `Option<EicType>`: the LIO list and the type list are
  ENTSO-E's to extend, and a library that hard-fails on an entry added after its
  release rejects data the market has already issued.

- **`Direction`, `MeterInterval::direction()` and `ObisCode::direction()`** —
  the flow direction as one value instead of two booleans that can both be
  `false`. `None` covers both "no OBIS code" and "this register has no
  direction" (Blindarbeit, a gas volume, a Zustandszahl).

- **`aggregation::sum_by_direction` → `DirectionalEnergy`** — the conservation
  check for a bidirectional Zählpunkt: `NGZ_import − Σ alloc_import` is a
  subtraction. Three buckets, so an undirected interval is counted rather than
  dropped, and `net()` is `import − export`. It counts **every** interval,
  billable or not, because it answers a physical question where `aggregate`
  answers *"can this period be invoiced"*.

- **`MeasurementSource::ChargeDetailRecord` / `ClockAlignedMeterValue` /
  `DeviceLog`** — provenance for session-derived energy, so a series built from
  a CDR is never mistaken for one that came from the MSB.

- **`DayBoundary::bilanzierungsmonat(year, month)`** — the settlement month
  addressed the way the market addresses it (*"Juni 2021"*), as a half-open UTC
  range, on either boundary. EDI@Energy *Allgemeine Festlegungen* v6.1c Kap. 3.1
  is quoted on the type and defines both. With it, `day_range_utc`,
  `month_range_utc` and `year_range_utc` for a period identified by a date.

- **`DayBoundary::bucket_bounds(instant, resolution)`** — *"which slot of this
  resolution contains this instant"*, now public and now the **only**
  implementation of that question. `resample` and `split_session` share it; a
  second copy would drift and the two would then disagree about which slot a kWh
  belongs to.

- **`session::merge_sessions`** — add several series that share a grid, slot by
  slot, with **union** semantics. `compute_virtual_meter`'s `Sum` intersects,
  because a missing source there means the total would be wrong; a charge point
  that was idle contributes no intervals and that absence *is* zero. It is a
  separate function rather than a flag because choosing the wrong one silently
  produces a plausible number. Grouped by `(from, to, obis_code)`, so a
  bidirectional point's two registers do not collapse into one total; only
  touched slots appear, because inventing zeros is `fill_gaps`, which records
  what it invented.

- **`ids::Regelzone`** — the four German Regelzonen, with the letter each
  occupies position 4 of a Bilanzierungsgebiet EIC with, and the ENTSO-E
  control-area code for each. **`Eic::regelzone()`** reads it back off a code.

  BDEW *Anwendungshilfe Energy Identification Codes* v1.0 (18.12.2017) §2.2.2
  gives Bilanzierungsgebiete their own Bildungsvorschrift — a `Y` code in the
  EIC function *Metering Grid Area* whose position 4 identifies the Regelzone
  (`N` TenneT, `R` Amprion, `V` 50Hertz, `W` TransnetBW). An EIC function is
  registry metadata and is not encoded in the code, so a `Y` code cannot in
  general be told apart from a Bilanzkreis's — but this one can, because the
  same section's Praxishinweis says the Energie Codes und Services GmbH
  *excludes* those four letters at position 4 for every other `Y` function.
  §2.2.1 also pins `11` as the German LIO, which is now `Eic::GERMAN_LIO` and
  `Eic::is_german()`.

- **`MeasurementPoint::bilanzkreis` and `::bilanzierungsgebiet`**, both
  `Option<Eic>`, so a MaBiS Summenzeitreihe groups on a check-character-
  validated value instead of free text. `EicType` is deliberately not
  constrained on either: a Bilanzkreisverantwortlicher gets a `Y` code in the
  EIC function *Balance Group*, older Bilanzkreise carry an `X` code, and the
  ENTSO-E manual explicitly keeps that national usage valid for Germany.

- **`EnergyFlow::direction()`**, **`MeasurementPoint::direction()`** and
  **`MeasurementPoint::direction_conflict()`**.

### Changed — breaking

- **`ALLOCATION_DP` and `allocation_share` moved to the new `allocation`
  module** and are re-exported at the crate root as before.
  `compute_community_allocation` is now `allocate` applied once per
  quarter-hour, and `compute_ggv_allocation` shares the same cut and cap, so the
  `Pos()` operator and the residual are defined in exactly one place.
- **`VirtualMeterError::InvalidFractions` → `VirtualMeterError::Allocation`**,
  wrapping `AllocationError`. What counts as a valid key is now defined once, by
  the module that applies it.
- **`CommunityInterval::surplus_to_grid` is `total − Σ allocated`, unclamped.**
  It was clamped at zero, which could only ever hide a contradiction: with a
  non-negative generation the clamp never fired, and with a negative one it
  broke the identity the field exists to satisfy.
- **A negative `Proportional` weight is refused.** It does not merely take
  nothing — it shrinks the denominator and so **inflates** every other part's
  share. A silent over-allocation is precisely what this arithmetic exists to
  make impossible.
- **`MeterInterval::is_import_energy` / `is_export_energy` removed** in favour
  of `direction()`. Two booleans that can both be `false` cannot distinguish
  "this register has no direction" from "it counts the other way", and callers
  read the first as the second.
- **`MeasurementPoint::is_bezug` / `is_einspeisung` removed**, likewise, in
  favour of `direction()`. A gas volume at a `Bidirectional` point made both
  `false`, which said nothing.
- **`ObisCode::is_einspeisung` removed** — a second name for `is_export`, which
  is the duplication this crate deleted `SharingReadiness::label()` for.
  `ObisCode::direction()` is now the primitive and `is_import` / `is_export`
  are derived from it, so there is one implementation of value group C rather
  than three.

### Fixed

- **`split_session` scanned the whole segment list for every slot.** The
  cumulative lookup and the per-slot quality check were both `O(slots ×
  segments)`, so a day-long device log sampled every minute did ~138 000
  comparisons for an answer that needs ~1 500. Segments and slots both run
  forward, so one cursor now walks the segment list once across the whole
  session. Found by writing the case down, not by a benchmark; the dense-log
  test pins the result.
- **`MeasurementPoint` resolved a direction contradiction in silence.** The
  point states direction twice — as a directed OBIS code and as declared
  `EnergyFlow` — and the old predicates simply preferred the code. That
  redundancy cannot be removed, because `EnergyFlow` also distinguishes storage
  from load and marks a four-quadrant meter as `Bidirectional`, neither of which
  any OBIS code says. So the disagreement is now **reportable**:
  `direction_conflict()` returns `Some((measured, declared))`.
- **`SessionError::SampleTotalMismatch`'s message** described only one of the
  two situations it covers. It now states both numbers and says the two
  disagree, which is true whichever way round they are.

### Not added, and why

- **A `Zaehlpunktbezeichnung` type.** It exists: `MeloId` **is** the
  33-character Zählpunktbezeichnung of VDE-AR-N 4400 / DVGW G 2000. A
  Messlokation is identified by its Zählpunkt; the two names describe the same
  characters, and giving them two types would produce two columns holding one
  identifier. The module docs now say so in as many words.
- **A `direction` field on `MeterInterval`, or a `BidirectionalInterval`.** The
  direction is already in value group C of the OBIS code, and MSCONS carries one
  time series per register. A field would be a second, separately-mutable copy
  of a fact the type already holds — the same objection that keeps the *unit*
  off it — and it would grow the hottest type in the crate. `direction()` reads
  it; `sum_by_direction` balances it.
- **Signed intervals.** A negative kWh here means a Korrekturenergiemenge
  (EDI@Energy *Codeliste* v2.5c §2.1). Overloading the sign to mean "reversed
  flow" would make those two indistinguishable, and no amount of documentation
  fixes an ambiguity in the data itself.

### Tests

- `tests/quantity_invariants.rs` gains the two conservation laws (a session
  split conserves its total and tiles its span; an allocation conserves its
  pool), the directional partition, and the **exactness claim tested directly**:
  a slot that comes back `Measured` carries exactly the difference of the
  register readings on its own boundaries.
- `tests/order_independence.rs` gains `allocate`, `split_session`,
  `merge_sessions` and `sum_by_direction` — the four new entry points that
  promise it.
- The merge proptest found a documentation gap rather than a defect: two
  sessions with an idle hour between them leave that hour out, and the docs now
  say so and point at `fill_gaps`.
- `tests/string_canonicalisation.rs` gains the EIC: round-trip, injectivity,
  case normalisation, and that **every** single-character corruption of the body
  is caught (the weight is in 2..=16 and 37 is prime, so the shift is never a
  multiple of the modulus).
- `tests/code_contract.rs` gains `Direction`, `AllocationBasis` and `EicType`;
  `tests/serde_representation.rs` pins their tags and the new
  `MeasurementSource` shapes.

## [0.20.0] — 2026-08-30

Order independence, which the crate documents in five places, turned out to be
false in two of them — and both failures needed a **tie** to show, which is why
no example-based test had ever caught them. A `Vec<MeterInterval>` arrives
shuffled every time it is merged from two MSCONS files or read back without an
`ORDER BY`, so the promise is one consumers rely on without noticing. It is now
a proptest suite rather than a sentence.

Alongside that: a channel classifier that contradicted its own file's
documentation, a daily length check that had never learned about the Gastag the
crate added in 0.19.0, a stuck-meter finding that reported the threshold instead
of the run, and a mandatory dependency on a system entropy source in a library
whose first line is that it reads no ambient state.

Then a round of consumer feedback from a home-energy-management workspace, which
brought § 14a EnWG's two control quantities, a conformance check for the
hundreds of DSO tariff calendars such a system curates, and a community-level
view of the § 42b allocation. Writing the property test for that last one
uncovered a **false exactness claim** that had been in the crate since 0.19.0.
Three of the seven requests were declined, with reasons, in the notes below.
Every removal is a hard cut; no deprecated shims.

### Fixed

- **Instants and dates were unreadable and unqueryable on the wire.** Every
  `OffsetDateTime` in the crate travelled as `time`'s own nine-element tuple —
  `[2026, 152, 12, 0, 0, 0, 0, 0, 0]`, the year, the **ordinal day**, the clock
  and the offset. That is a stable and deliberately compact choice on `time`'s
  part, and it is unusable as a *stored* format: `WHERE from > '2026-06-01'` has
  no meaning against an ordinal tuple, no JSON Schema, OpenAPI document or
  Parquet column type recognises it, and nobody can read it in a log. A crate
  that documents its timestamps as always-UTC and expects them in databases and
  topics owes them the spelling those systems speak.

  An instant is now `"2026-06-01T12:00:00Z"` (RFC 3339) and a calendar date
  `"2026-06-01"` (ISO 8601) — **in a human-readable format**. In a binary one
  they keep the compact tuple, because `MeterInterval` carries two instants and
  is the hottest type here. `time`'s own `serde-human-readable` feature splits
  the same way and is not used: its string is `2026-06-01 12:00:00.0
  +00:00:00`, which is readable but is not RFC 3339 and so is not what a
  `TIMESTAMPTZ` cast or a `format: date-time` validator expects. The split lives
  in a private `wire` module. **This is a wire-format break for anyone storing
  timestamps.**

  The crate had been paying for `time/serde-well-known` — whose only
  contribution is the `time::serde::rfc3339` module — and using nothing from it,
  while that feature also pulled `time`'s serde into builds that had not asked
  for serde at all. `time/serde` now sits behind this crate's own `serde`
  feature.
- **The hot types could not survive a binary format, which the crate claimed
  they could.** `AggregationRule`'s docs said internal tagging costs
  bincode/postcard support and *"the hot types a binary format is chosen for
  (`MeterInterval`, `ObisCode`) are unaffected"*. `MeterInterval` carries a
  `Decimal`, whose default `Deserialize` calls `deserialize_any` — the one
  question a format without a self-describing wire cannot answer — so it did not
  round-trip through postcard at all. `rust_decimal/serde-str` moves it to
  `deserialize_str`. The JSON is byte-identical, because a `Decimal` already
  travelled as its exact string. `postcard` is now a dev-dependency and a test
  holds **both** halves of the trade-off, including that the internally tagged
  types still deliberately fail.
- **`assess_modul_3` passed a calendar whose Niedertarif was unreachable.** A
  wrapping band written as a single `22:00–06:00` window — the mistake
  `ZaehlzeitFenster::spanning` exists to prevent — matches nothing, so NT was
  declared, never applied, and every other rule passed: three registers listed,
  the day fully covered by the ST fallback, HT untouched. The verdict was
  `Conforms` on a broken DSO calendar. New finding
  `Modul3Finding::RegisterNeverReached`.
- **…and the *ganzjährig identisch* check missed a seasonal NT/ST swap.** It
  compared only the Hochtarif and the uncovered minutes across the twelve
  months, so restricting the Niedertarif to the winter half — leaving the
  fallback to cover the summer — moved neither number and went unreported. The
  comparison is now over the whole per-register profile.

- **Three doc comments promised an exactness the arithmetic does not deliver.**
  Found by stating the identity and generating the numbers, which is the only
  way any of them could have been found — each needs a quotient that does not
  terminate, and a human writing an example picks numbers that divide cleanly.
  - `allocation_temperature` said *"the division is exact"*. The **weights**
    are exact — eighths, so the formula is `(8ϑ + 4ϑ + 2ϑ + ϑ) / 15` in
    integers and no float is involved — but `8/15` does not terminate, so
    `ϑ_allok × 15` does not recover the numerator. Left at full width, because
    its only consumer is `h_value`, which crosses into `f64` at once; the doc
    now says so and says to round before printing.
  - `UnitScale` said multiplying before dividing *"keeps the result exact"*. It
    keeps the **defining identities** exact — 3.6 GJ is 1 000 kWh and 3.6 × 10⁶ J
    is 1 kWh, to the digit, where a stored `277.777…8` factor would round twice
    and systematically — and rounds everything else once, at the end.
  - `AnnualForecast` rounded `projected_annual` and both interval bounds to
    three places and **said so nowhere**. Now [`FORECAST_DP`], documented, with
    the consequence named: a cut quantity is homogeneous only to its last
    reported place, so doubling every reading doubles the projection to within
    `2 × 10⁻³` kWh rather than exactly.

  The crate now states the contract once, at the top: **"exact" means no float,
  and one rounding at most.** Sums, differences and products of quantities do
  not round, which is why the conservation laws hold to the digit; division is
  where a choice has to be made, and the rule for making it is written down.
- **`QualityFlag::severity_rank` is a strict total order.** `Corrected` and
  `Substituted` shared rank 2, and `Faulty` and `Unknown` rank 5. `worse_of`
  keeps `self` on a tie, so the **worst quality of a set depended on the order
  the set arrived in** — a resampled bucket, a virtual meter, a differenced
  Lastgang and `MeasurementSeries::worst_quality` all took whichever of two
  equally-ranked flags the caller happened to list first. The eight flags now
  have eight distinct ranks, ordered by distance from a measurement:
  `Corrected` (2) has a measurement behind it and `Substituted` (3) does not;
  `Faulty` (6) is known bad and `Unknown` (7) is not even that.
- **`aggregate` breaks a tied peak by the earliest interval.** A flat load
  reaches its maximum in many quarter-hours, and `spitzenleistung_at` reported
  whichever of them came first *in the slice*. The Leistungspreis is the most
  disputed line on an RLM invoice, and "when?" is not allowed to depend on how
  the series was sorted on the way in.
- **`ObisCode::default_resolution` no longer contradicts the file it lives
  in.** `7-0:54.0.22` is documented three paragraphs above it as a **monthly**
  Brennwert mean — value group E selects the averaging period, 16 hourly,
  20 daily, 22 monthly — and was reported as an hourly channel. Separately, the
  reactive branch ignored value group D altogether, so `1-0:5.6.0` claimed a
  quarter-hour grid while `1-0:1.6.0`, the same Maximum register one Messgröße
  over, correctly claimed none. The function is now structured by medium and
  Messart: a Maximum (D = 6), a Vorschub (D = 9), a Momentanwert (D = 7) and
  the Fehlerregister are not equidistant series and answer `None`, active and
  reactive alike.
- **V06 knows a daily gas series is cut at 06:00.** The DST allowance that
  keeps a 23- or 25-hour daily interval from drawing a length warning tested for
  a Berlin *midnight*, so a daily series on the Gastag — the whole point of the
  `DayBoundary` added in 0.19.0 — drew a V06 warning on both transition days
  every year, for being exactly right. `ValidationConfig::day_boundary` and
  `ValidationConfig::on` carry the choice, and `QualityConfig::for_sparte(Gas)`
  sets it.
- **V05 reports the run, not the threshold.** The finding fired the moment the
  configured threshold was crossed and put *that* number in the message, so a
  meter frozen for three weeks was reported as "4 consecutive zero intervals" —
  the figure a reader acts on, wrong by two orders of magnitude. Each run is now
  reported once, when it closes, carrying the length it actually reached.
- **`ValidationConfig::enabled_rules` admits that `zero_run_threshold: 0`
  switches V05 off.** It reported the rule as armed, so a clean report claimed a
  stuck meter had been looked for when nothing had looked.
  `ValidationRuleId::enabling_field` now names `zero_run_threshold` for V05 and
  `negative_energy_is_error` for V03, the crate's two opt-*out* rules.
- **The GGV allocation identity was false, and is now true.** `GgvInterval`
  documented `consumption == allocated + net_grid_draw` as holding *"exactly:
  all three are `Decimal`"*. For the proportional key it did not. The share is
  a quotient — `consumption ÷ Σ consumption × generation` — carrying up to 28
  significant digits, so the `consumption − allocated` that follows needed more
  than a `Decimal` has and rounded: the identity came back a few 1e-27 kWh
  short. `ALLOCATION_DP` now cuts the derived share to six decimal places
  **toward zero**, which makes the identity exact, makes every share a number
  that fits in an invoice or an MSCONS field, and — because truncation only
  lowers a share — keeps `Σ allocated ≤ generation` so the § 42b Abs. 5 ceiling
  stays a theorem rather than becoming a clamp. A proptest over generated
  communities is what caught it; a unit test with round numbers never would.
- **§ 42c EnWG's dates.** The `sharing` module said Energy Sharing had been
  *"in force since 1 June 2026"*. The section itself entered into force on
  **22 December 2025** (BGBl. 2025 I Nr. 347); 1 June 2026 is when Abs. 4's duty
  on the Netzbetreiber begins. The distinction decides whether a delivery point
  that is `NotCapable` today is in breach of anything.
- **`AnnualForecast::seasonal_correction_applied` records whether the
  correction ran**, not whether the factor differs from 1. A prior year whose
  matching window happens to sit at the overall daily rate yields a factor of
  exactly `1` — a correct, fully corrected projection that reported itself as
  uncorrected, which is precisely the flag a caller uses to refuse to bill.

### Changed

- **`uuid` is no longer a dependency.** It existed for a single field —
  `MeasurementSource::RetroactiveCorrection { correction_id }` — that the crate
  never constructs, parses or validates, while every other external reference
  in the same enum is a `String`. It also pulled `getrandom` and its system
  entropy source into a library whose headline guarantee is that it reads no
  ambient state, and broke `wasm32` consumers for nothing. The field is now
  `correction_ref: String`. Four runtime dependencies remain.
- **`Zaehlzeitdefinition::split_energy` returns `BTreeMap<Option<&str>, _>`.**
  The keys borrow from the definition, so they are exactly the strings
  `registers()` lists and a lookup reads `split[&Some(HT)]` instead of
  `split[&Some(HT.to_owned())]`. A year of quarter-hours used to allocate a
  `String` per interval to produce three distinct keys.
- **`GasConversionParams::default_erdgas_h()` is gone**, replaced by
  `new(hs, z)` and `already_converted(hs)`. A Brennwert is operator data
  published per supply area and billing period, and it is a direct multiplier on
  a billed quantity: a 10.55 stand-in against a real 11.20 understates every gas
  invoice in the portfolio by 6 %, silently. It was the one place the crate
  invented a device property, against its own stated rule.
  `already_converted` is the useful half — it pins the Zustandszahl to 1 for a
  Normvolumen, where applying the real one a second time overstates the energy.
  The type also gained `Copy`, `PartialEq`, `Eq`, `Hash` and `serde`.
- **`sharing::combine` is `combine_readiness`** and is re-exported at the crate
  root, where the two functions producing its arguments already were.
- **`sharing::Finding` is exhaustive.** It was `#[non_exhaustive]`, the
  treatment this crate reserves for *errors*; a finding is routed, stored and
  displayed, and marking it also contradicted the `ALL` / `CODES` contract that
  promises exhaustive iteration. Exactly three types now carry the attribute,
  and all three are failure vocabularies.
- **`SharingReadiness::label()` is gone.** It returned the same string as
  `as_str()`, variant for variant — a second copy of a fact, in a crate whose
  design rules forbid one.
- **`mindestleistung_direktansteuerung` returns `Option<Decimal>`**, and
  `mindestleistung_ems` returns `None` for a set containing something that is
  not a steuVE. Ziff. 2.4.1 admits the four Fallgruppen only *"mit einer
  Netzanschlussleistung von mehr als 4,2 Kilowatt"*, so a smaller device is not
  counted by `n_steuVE` — and including one raises the floor for every other
  device in the set, quietly costing the Netzbetreiber reduction headroom it is
  entitled to. `SteuVe::is_steuerbar()` and `STEUVE_SCHWELLE_KW` say why; the
  latter is the *other* 4,2 kW, a different provision from
  `MINDESTLEISTUNG_KW` that happens to carry the same number.
- **`Modul3Context::at_delivery_point(bool, bool, bool)` is gone**, replaced by
  `with_modul_1`, `with_registrierende_leistungsmessung`,
  `with_intelligentes_messsystem` and the shorthand
  `at_a_conforming_delivery_point()`. Three positional booleans of which exactly
  one is an inverted condition is a call site nobody can read.
- **`sharing::Capability` is `Copy`** (and `Hash`), like every other verdict in
  that module. It is a discriminant plus an `EligibilityBasis`, which is itself
  `Copy`, and `basis()` already took `self` by value — so a caller who wanted
  both the basis and the verdict had to clone a two-word enum.
- **`ConversionError` is re-exported at the crate root**, like every other error
  type here. `normalize_to_kwh` was reachable as `metering::normalize_to_kwh`
  while the only error it returns needed `metering::conversion::ConversionError`.

### Added

- **`tests/order_independence.rs`** — proptest over `aggregate`, `resample`,
  `validate_intervals`, `score_intervals`, `fill_gaps`, `split_energy`,
  `to_lastgang` and `QualityFlag::worst_of`: a shuffled series gives an
  identical result. Half the generated series are drawn from a coarse half-kWh
  value grid, because a tie is what makes a maximum order-dependent and ties do
  not happen by accident in a fine-grained one — both defects above survive a
  generator that does not force them.
- **`code_contract::no_coded_enum_escapes_this_file`** — the contract file's own
  list said "adding an enum without adding it here is the only way to escape",
  which was a comment rather than a mechanism. The test now reads the crate
  source, collects every type `string_codes!` is applied to, and fails if one is
  missing from the list.
- **`IntervalResolution::from_observed_seconds`** — the tolerance table that
  maps a *measured* spacing onto a resolution, including the 23–25 hour band
  that makes a daily series a calendar `Day` rather than a fixed 86 400 s
  window. `classification::detect_interval_length` and
  `reading::detect_reading_cadence` held byte-identical copies of it, in a crate
  whose design rules forbid a second copy of a fact; both now call it.
- **`ValidationConfig::on(DayBoundary)`** and `ValidationConfig::day_boundary`.
- **A `para14a` module** — the two powers a § 14a netzorientierte Steuerung
  turns on, both in kW and both derived from nameplate figures, so quantities
  rather than money:
  - `mindestleistung_direktansteuerung` and `mindestleistung_ems` reproduce
    BK6-22-300 Anlage 1 Ziff. 4.5.1 / 4.5.2 verbatim, with the published
    Gleichzeitigkeitsfaktor table. Two traps in that formula are worth naming:
    its first term is `Max(0,4 × ΣP_WP; 0,4 × ΣP_Klima)`, a **maximum of two
    group sums** rather than `0,4 ×` everything — adding them overstates the
    floor on any installation carrying both a heat pump and room cooling, and a
    floor that is too high denies the Netzbetreiber headroom it is entitled to —
    and `n_steuVE` counts *all* controlled devices, Ladepunkte and Speicher
    included, not only the scaled ones.
  - `netzwirksamer_leistungsbezug` computes the share of Ziff. 2.3. That Ziffer
    *defines* the quantity and does not say how to split a grid draw local
    generation partly covered; VDE FNN's *Bewertung der Mindestleistung* (V1.0,
    April 2025) says the calculation is not its subject and points on to a text
    that is not freely citable. So the apportionment is a `Verursachungsregel`
    the caller picks, defaulting to the conservative one, with each convention's
    assumption written out — the treatment G 685's final rounding already gets.
- **`zaehlzeit::assess_modul_3`** — a conformance check against the BDEW
  *Anwendungshilfe für die Umsetzung von Modul 3* v1.1 (07.02.2025) §2, for
  refusing a bad DSO calendar before it reaches an optimiser. It checks the
  three tariffs, full coverage of the day, HT ≥ 2 h **per day class**, windows
  *ganzjährig identisch*, ≥ 2 billed quarters (not necessarily adjacent), a
  calendar-year validity, and the Modul 1 / iMSys / no-RLM preconditions.
  It deliberately does **not** check the HT and NT price corridors — this crate
  computes quantities, and it has no Arbeitspreis to compare against — nor the
  15.10. publication date, which is a Fristen question and which the AWH states
  for the first year rather than as a standing rule.
- **`Zaehlzeitdefinition::netzbetreiber`** and `published_by`. `id` is
  NB-assigned, so `HT/NT-1` from two operators are two calendars under one name.
  Deliberately **no** `year` field — that is `valid_from`/`valid_to` — and no
  `source` URL or hash, which is a property of the fetch, not of the calendar.
- **`ids::BdewCode`** and `CodeVergabestelle` — the 13-digit Marktpartner-ID,
  with the Bildungsvorschrift of BDEW *Identifikatoren in der
  Marktkommunikation* v1.2 §2.2 enforced. `MeasurementPoint::accountable_mp_id`
  and `MeasurementSource::Mscons`'s `sender_mp_id` are now typed rather than
  free text.

  The check digit is **reported, not enforced**: §2.3 names the same Lok- und
  Waggon-Verfahren as the MaLo-ID and then exempts GS1-issued GLNs, so a valid
  Marktpartner-ID may legitimately fail it. `has_bdew_check_digit()` says so
  without a library refusing data the market issued. The `MaloId` procedure,
  which has no such carve-out, stays enforced at the parse. That procedure now
  has one implementation serving both.
- **`compute_community_allocation`**, `AllocationKey`, `CommunityInterval` and
  `ParticipantAllocation` — the § 42b allocation for the whole community rather
  than one tenant at a time. The proportional denominator and the source index
  are formed once instead of once per tenant, so a year of quarter-hours across
  a twenty-flat building stops being quadratic in the tenant count; the surplus
  that fed the grid becomes a number rather than something to reconstruct; and
  the **§ 42b Abs. 5 pool ceiling becomes computable at all**, because it is
  defined over the whole participant set.

  It is reported (`CommunityInterval::pool_cap`) rather than applied: with
  fractions summing to at most 1 the per-participant `Pos()` cap already implies
  it, so clamping a second time would be a rule the statute does not contain.
  § 42c Energy Sharing uses the same arithmetic with a contractual
  Aufteilungsschlüssel — § 42c Abs. 3 Nr. 2 leaves the key to the contract and
  has no counterpart to Abs. 5, so `pool_cap` is an observation there rather
  than a ceiling.
- **`power_quality::PhaseApparentPower`**, `Phase` and `UNSYMMETRIE_LIMIT_KVA` —
  the VDE-AR-N 4100 Abschnitt 5.5.2 Unsymmetrieleistung, in **kVA**. The module
  refuses EN 50160's *voltage* unbalance for want of phase angles; load unbalance
  needs only three magnitudes and is a different question.
- **`tests/allocation_invariants.rs`** — proptest over generated communities:
  the three exact-arithmetic identities and the § 42b Abs. 5 ceiling.
- **Proptest coverage for the identifiers.** `BdewCode` joins the
  canonicalisation suite — round trip, injectivity, padding, the Vergabestelle
  read off the leading pair, and the advisory check digit — and `serde` is now
  asserted to write the same string as `Display` for `MaloId`, `MeloId` and
  `BdewCode`, which was pinned for `ObisCode` and `IntervalResolution` only.
- **`tags_added_in_0_20_are_pinned`** and four shape tests, so every type this
  release put on the wire is covered by the same semver commitment as the rest.
- **`tests/quantity_invariants.rs`** — the conservation laws and bounds of every
  arithmetic module, under generated input: differencing sums to the register
  difference, resampling preserves energy, a filled series is exactly its grid
  and every invented value is in the audit trail, the register split
  reconstructs the Arbeitsmenge, the Jahresprognose is its own formula, unit and
  gas conversion are exact where the quotient terminates and round once where it
  does not, the Allokationstemperatur is a bounded mean, Mehr and Minder are two
  halves of one signed delta, `P_min,14a` is monotone, the netzwirksamer
  Leistungsbezug is bounded by both sides, the Unsymmetrieleistung is a
  permutation-invariant spread, an EN 50160 outcome partitions its samples, and
  the § 42c decision table is total.

  This closes the last of the modules that were example-tested only. Every one
  of the three overstatements above, and the EN 50160 containment direction that
  turned out to be backwards in the *test*, came out of writing it.

### Build and CI

- **`postcard` is a dev-dependency with `default-features = false`.** Its default
  `heapless-cas` feature pulls `heapless` 0.7 and with it `atomic-polyfill`,
  which is unmaintained (RUSTSEC-2023-0089) and which the `cargo audit --deny
  warnings` lane rejects. Nothing here needs a `heapless::Vec`.
- **`.gitattributes` normalises every checkout to LF.** Two tests read the
  crate's own source — the coded-enum registry and the wire-format scan — and
  both now normalise line endings themselves as well: a `\r` in the middle of a
  line-shaped pattern makes such a scan report the wrong thing on one platform
  rather than fail loudly.

### Removed

- **The enum count in the README.** It said *"all thirty-four enums"*, which
  became forty-three this release. A hand-maintained tally of something the code
  already knows is exactly the second copy of a fact this crate's own design
  rules forbid; `code_contract::no_coded_enum_escapes_this_file` is the
  mechanism that keeps the list honest, and the prose now points at it.

### Not added, and why

Three requests were declined rather than half-built:

- **MiSpeL flow bookkeeping** (Abgrenzungs- and Pauschaloption). The arithmetic
  is quantity-shaped, but the quantities exist to size Umlageprivilegien (§ 21
  EnFG) and Marktprämien (§ 19 EEG) — the money boundary this crate draws — and
  the Arbeitsstand of 05.08.2026 still writes its own Bekanntgabe as
  `[01.10.2026]`, in square brackets, with part of it conditional on EU
  state-aid approval. A semver-stable library does not carry two regimes for a
  rule that is not yet a rule.
- **A `year` field on `Zaehlzeitdefinition`.** It is `valid_from` and
  `valid_to`. The crate's own design rule forbids a second copy of a fact.
- **Per-phase `MeterInterval`.** Asked for as L1/L2/L3 *active power* for the
  VDE-AR-N 4100 guard, and that guard is stated in **apparent** power: an
  inverter at cos φ < 1 — which VDE-AR-N 4105 requires it to be able to do —
  moves more kVA than kW, so a kW guard passes installations that breach the
  rule, and the error grows exactly when the grid asked for reactive support.
  The rule also covers only Erzeugungsanlagen, Speicher and Ladeeinrichtungen,
  so what the grid meter sees cannot answer it however many phases it carried.
  Tripling the crate's hottest type would not have delivered the check. The
  quantity lives in `power_quality` instead, where per-phase measurements
  already do.

## [0.19.0] — 2026-08-25

An audit of the invariants the crate states about itself, and of the two places
its DST correctness stopped short — followed by a round of consumer feedback
that found a rule which could not fire, a channel that could be mislabelled, and
twenty-eight enums whose wire form existed only through `serde`. Four defects were found where the code and
its own documentation disagreed, and one where a `serde` impl existed only at
compile time. The Gastag, added in 0.18.0 as a set of calendar functions,
becomes a boundary the daily calculations actually carry. Every removal is a
hard cut; no deprecated shims.

### Added

- **Every coded enum carries the whole contract**: `ALL`, `CODES`, `as_str`,
  `Display`, `FromStr`, and a `serde` tag that *is* the `as_str` code. The rule
  was already stated in the crate docs and held for six enums out of
  thirty-four; the other twenty-eight had a `serde` tag — so a wire form
  existed and consumers were storing it — with no way to reach that string
  without `serde`. `Debug` was the only handle left, and a rename upstream
  would have gone on writing rows, spelled differently, with nothing failing.
  `AnomalyKind` is the case that prompted it: it is the audit record for a span
  that could not be differenced, and a § 146 Abs. 4 AO trail built on `Debug`
  is a trail that can silently go missing.

  `CODES` is now *computed* from `ALL` in a `const` block, so the two cannot
  drift and a `CHECK` constraint generated from it cannot drift from what the
  crate writes. `tests/code_contract.rs` asserts all six properties for all
  thirty-four enums, and adding one without adding it there is the only escape.

  A **code** and a **description** stay separate where a type has both:
  `Holiday::as_str()` is `BUSS_UND_BETTAG` and `name()` is *"Buß- und Bettag"*;
  `RegisterUnit::as_str()` is `KILO_WATT_HOUR` and `symbol()` is `kWh`;
  `SubstituteMethod::as_str()` is `ZERO_FILL` and `description()` is the German
  prose an invoice annex prints.
- **`RuleSet`, `ValidationConfig::enabled_rules` / `disabled_rules`,
  `ValidationResult::evaluated` / `skipped`, `ValidationRuleId::enabling_field`,
  `QualityReport::evaluated` / `covers_every_rule` / `skipped_rules`.** Four of
  the eleven rules are opt-in — they need a grid spacing, an outlier threshold,
  a reference instant or a plant capacity, none of which this library will
  invent — and nothing said which were inert. A clean `ValidationResult` read
  the same whether a rule had run and found nothing or had never run at all.

  Concretely: `QualityConfig::for_sparte`, the documented way to configure per
  commodity, sets no `max_plant_power_kw`, so **V12 could not fire on that
  path** while a service built on it could describe V12 as an active
  Error-severity rule in its docs, its API responses and its operator guide.
  Declining to invent a nameplate capacity was right; leaving the inertness
  invisible was not. `disabled_rules()` answers before a run, `evaluated`
  after one, and the difference between the two is exactly "the data stopped
  it" rather than "the config did".
- **`compute_ggv_allocation` and `GgvInterval`.** `compute_virtual_meter`
  returns a GGV tenant's net grid draw; a § 42b or § 42c settlement is built on
  the **allocated** energy, and the only way to get it was
  `max(0, consumption − net)` — which meant re-reading and re-projecting the
  tenant's own consumption series purely to subtract it back out, and
  reproducing the `Pos()` cap in the caller where a change to it would never
  reach them. `GgvInterval` carries `consumption`, `generation`, `share`
  (before the cap), `allocated`, `net_grid_draw` and `quality`, with
  `capped()` and `surplus_to_grid()` derived from them. `consumption ==
  allocated + net_grid_draw` holds exactly in every interval, and
  `compute_virtual_meter` now *projects* from this result rather than
  recomputing, so the cap has one implementation.
- **`ObisCode::as_lastgang` / `as_zaehlerstand` / `as_vorschub`** — the Messart
  conversion a ZSG → Lastgang pipeline needs. `None` off the electricity axis
  (value group C is a Messgröße for gas, not a direction) and `None` for a
  tariff register, because the Codeliste v2.5c defines the Lastgang only as
  `1-b:1.29.0` and inventing `1-0:1.29.1` would silently collapse HT and NT
  onto one channel.
- **`reading::detect_reading_cadence`** — the median spacing of a
  Zählerstandsgang's timestamps. `detect_interval_length` medians each
  interval's *duration*, and a `MeterReading` is a point with no duration, so
  it could not answer "how often is this meter read?" — which is exactly the
  number `LastgangConfig::with_capacity_kw` needs.
- **`ResultChannel`** and `LastgangConfig::on_channel` — see the fix below.
- **`ValidationConfig::at_reference_instant`**, the builder for V08's `now`,
  matching `with_plant_capacity_kw` for V12.
- **`Rollover::duration`**, and re-exports for `consumption_between`,
  `detect_reading_cadence`, `ResultChannel` and `SlpValueTable`.
- **`calendar::DayBoundary`** — `Midnight` or `Gastag`, with the full period
  API on it (`day_start_utc`, `day_end_utc`, `local_day`, `day_length`,
  `intervals_in_day`, and the month and year equivalents). A Gastag is not a
  different *length* of day, it is the same day cut six hours later, so the
  choice is a boundary rather than a resolution — which is why it is not a new
  `IntervalResolution` variant, whose canonical string is an ISO 8601 duration
  and has nothing to say about phase.
- **`ResampleConfig::on` / `ResampleConfig::to_gas_daily`** and
  **`FillGapsConfig::on`** — the boundary carried into the two places a daily
  grid is actually built. It carries up to months and years too: a gas month
  runs 06:00 on the first to 06:00 on the first of the next, so a monthly gas
  total is a whole number of Gastage rather than a calendar month shifted.
- **`CustomSeconds`** — the opaque payload of `IntervalResolution::Custom`; see
  the breaking change below.
- **`QualityGrade: FromStr`**, `QualityGrade::CODES`, and the full
  `ALL` / `as_str` / `Display` / `FromStr` / `CODES` treatment for
  `MeterStatus` and `MeterLifecycleEventType`, which had none of it. A grade or
  a status written to a report column now reads back as itself, like every
  other code in the crate.
- **`MeterLifecycleEventType::breaks_register_continuity`** and
  **`MeterStatus::is_in_service`**.
- **`load_profile::SlpValueTable`** — a name for the 12 × 3 profile table.
- Re-exports at the crate root for the entry points that were reachable only
  through their modules: `assess_capability`, `assess_delivery`, `Finding`,
  `EligibilityBasis`, `MeteringCapabilityInput`, `DeliveryEvidenceInput`,
  `next_milestone`, `ROLLOUT_MILESTONES`, `RolloutMilestone`, `QuotaScope`,
  `voltage_percentile`, `exceedance_pct`, `gas_day_start_utc`, `local_gas_day`.
  `sharing` exported its enums and not the functions that produce them.

### Fixed

- **V07 now examines every fall-back day the series spans**, not only the one
  it starts on. The rule keyed off `local_day(first.from)`, so it fired for a
  single-day query and for nothing else: a month of MSCONS covering 25 October,
  an annual export, a MaBiS Summenzeitreihe — the deliveries where a collapsed
  repeated hour is least visible by eye — all passed it silently.
- **V01 reports any uncovered span, not only a whole missing interval.** A
  series of exactly-900-second intervals sitting off the grid
  (`00:00–00:15`, `00:20–00:35`, …) validated completely clean: V01 required a
  full `expected_interval_secs` before firing and V06 only measures each
  interval's own length, so five minutes of energy went unaccounted for in
  every slot with nothing to report it. A hole shorter than the grid says so in
  its message rather than claiming "0 intervals missing".
- **A skipped local time now resolves forward.** Turning a Berlin wall-clock
  time into an instant fell back to reinterpreting the naive time as UTC when
  the clocks had skipped it, which landed *before* the gap — `shift_back_days`
  asked for 02:30 on the spring Sunday and returned 01:30 local, while the doc
  claimed it returned "the instant the clock jumps". It is pushed forward by
  the length of the gap now (02:30 → 03:30), the convention `java.time`,
  `chrono` and Python's `zoneinfo` share, and the resolution happens in one
  place for `day_start_utc`, `gas_day_start_utc`, `shift_back_days` and
  `shift_back_one_year` alike.
- **`DynamicSlpProfile` can be serialised.** Its `values` field is a
  `BTreeMap` keyed by `(u8, SlpDayType)`, and a JSON object key has to be a
  string — so the derived impl compiled and then failed at run time with *"key
  must be a string"* on the format the licensed BDEW tables actually arrive in.
  The `serde` form is a list of `{ month, day_type, values }` records; the
  in-memory type is unchanged.
- **`LoadProfile::parse` trims.** Every other parser in the crate tolerates
  surrounding whitespace; this one rejected `" H0 "`, so a code arriving from a
  CSV cell or a fixed-width field was a parse failure rather than an H0.
- **`fill_gaps` labels substitutes with the earliest interval's OBIS code**,
  not `intervals[0]`'s. The input need not be sorted, and a label that depends
  on the caller's ordering is not a label.
- **`compute_virtual_meter`'s `Sum` takes the furthest contributor's end**,
  not the last one listed, so the result's interval length no longer depends on
  the order the ids appear in the rule.
- **A feed-in Zählerstandsgang is no longer relabelled as import.**
  `LastgangConfig::strom()` stamped a fixed `ObisCode::STROM_BEZUG_LASTGANG` on
  every interval it derived, so differencing a `1-0:2.8.0` series produced
  intervals labelled `1-0:1.29.0` — the values right, the channel a lie, and
  nothing downstream able to see it. `ResultChannel::Derived` relabels each
  interval from the register it actually came from, and is what `strom()` uses.

### Fixed (regulatory)

- **The `GHD` gas profile exists, and 0.18.0 was wrong to delete it.** That
  release removed `GasGHD` on the finding that *"no gas SLP is named GHD"* and
  made `parse("GHD")` a hard error — for a code the market uses. The EDI@Energy
  *Codeliste TUM- und BDEW-SLP Gas* v1.1 §6.3 lists
  *"Summenlastprofil Gewerbe, Handel, Dienstleistung"* under the TUM codes
  `HD3` / `HD4`, and the BDEW/VKU/GEODE Leitfaden publishes its SigLinDe row
  alongside the other fourteen: `GHD` is the *Stützpunkt* whose coefficients
  and weekday factors are a weighted mean over the eleven sector profiles, for
  a delivery point that fits none of them. `LoadProfile::GasGHD` is back, with
  `is_gas_aggregate()` to tell it from the sector types, and the gas profile
  count is **fifteen**.
- **`SigLinDe::DE_HEF34` no longer claims an EDI code.** Its doc read
  *"Ausprägung `+` (EDI code `1D4`)"*; `1D4` matches no code shape in the
  Codeliste, and the trailing `34` in the profile name is the SigLinDe
  **variant** (`33` and `34` differ in how much of the demand the linear part
  carries), not a Klasse/Ausprägung code. The coefficients themselves are
  unchanged and remain verified against the printed row by
  `h(8 °C) = 1.00000`.
- **Citations updated to the versions in force.** EDI@Energy *Codeliste der
  OBIS-Kennzahlen und Medien* **v2.5c** (was v2.4b) and *Allgemeine
  Festlegungen* **v6.1c** (was v6.1b), both binding since 01.04.2026; the
  BDEW/VKU/GEODE SLP-Gas Leitfaden **KoV XV, Stand 27.03.2026** (was
  28.10.2025). Every quoted passage was re-checked against the current text
  rather than carried forward.
- **`ValidationConfig::negative_energy_is_error` gains its primary source.**
  Codeliste v2.5c §2.1: *"Die Energieflussrichtung wird mittels der
  OBIS-Kennzahl definiert. Mit Ausnahme der Übermittlung von
  Korrekturenergiemengen (hier können die Werte auch negativ sein), sind die
  Mengenangaben nur mit positiven Werten oder 0 anzugeben."* The former
  `bidirectional()` rationale — "a bidirectional register" — was not the
  market's; direction lives in value group C, not in the sign.
- **`tests/regulatory_showcase.rs` pins the four day-start codings** the
  Allgemeine Festlegungen Kap. 3.1 prints — Strom `2300`/`2200`, Gas
  `0500`/`0400` — and the Bilanzierungsmonat worked example, which is the
  primary source for `DayBoundary`'s month behaviour.

### Changed (breaking)

- **`AggregationRule` is internally tagged** — `{"kind":
  "GGV_CONSTANT_ALLOCATION", "plant_melo_id": …}` — on
  `VirtualMeterKind`'s own spelling. The derived form was externally tagged
  with the Rust variant names, so one discriminator had two spellings
  (`GgvConstantAllocation` against `GGV_CONSTANT_ALLOCATION`) *and* two
  positions: a JSON key in one place, a JSON value in the other. Storing a rule
  as `jsonb` then meant a separate `rule_type` column, because a key cannot be
  indexed or queried as a value, and a recursive JSON path into the payload,
  because its depth depended on the variant.

  Stated plainly because it is a real trade: internal tagging needs a
  self-describing format, so `AggregationRule` will not round-trip through
  bincode or postcard. A rule is configuration, stored once per delivery point
  in a queryable document; the hot types a binary format is chosen for
  (`MeterInterval`, `ObisCode`) are untouched and stay format-agnostic.
- **`ValidationRuleId`'s `serde` tag is the `Vnn` code.** It serialised as
  `"GAP_DETECTED"` while `Display` wrote `"V01"` — one rule, two stored forms,
  neither able to read the other back. `code()` is renamed `as_str()` for
  consistency with every other coded enum; the string it returns is unchanged.
- **`Rollover` carries `from` and `to`**, not a single `at`. It and `Anomaly`
  describe the same shape — *what happened between two readings* — and are
  routinely logged into one audit table, where a row whose span was `from ==
  to` because the type only held one instant is not a span.
- **`LastgangConfig::result_obis: Option<ObisCode>` is now
  `result_channel: ResultChannel`**, with `Unchanged`, `Derived` and
  `Fixed(code)`. `labelled(code)` still sets `Fixed`.
- **`LastgangConfig::with_capacity_kw` takes an `IntervalResolution`**, not raw
  seconds — pair it with `detect_reading_cadence`. A **calendar** resolution
  derives the cap from the *longest* that period can be (25 hours for a day,
  366 days for a year): a ceiling must not reject a legitimate fall-back day,
  which a flat 24 would have done on every daily-read meter in the country.
- **`ProvenanceEventType` is `Copy` and `Hash`**, like every other coded enum.
- **`Sparte`, `Bundesland`, `MarktRolle` and `LoadProfile` accept input
  aliases** — `WÄRME`, `DE-BY`, `ÜNB`, and the pre-0.18 `EF`/`MF`. An alias is
  never written back and is deliberately absent from `CODES`.
  `MarktRolle::as_str()` is ASCII `UENB`; `abbreviation()` keeps the BDEW
  spelling `ÜNB`.
- **`IntervalResolution::Custom` carries an opaque `CustomSeconds`.**
  `Custom(900)` was constructible beside `QuarterHour`: two distinct values
  meaning one thing — two database keys for one 15-minute grid — and only one
  of them survived a round trip, since `Custom(900)` writes `"PT900S"` and
  `"PT900S"` parses back as `QuarterHour`. `CustomSeconds::new` refuses `0`,
  `900`, `1800` and `3600`, so `IntervalResolution::from_seconds` is the one
  way in and it normalises. The property tests could not see the hole because
  their strategy already went through `from_seconds`; they now assert it
  directly. `Custom(n)` in a pattern becomes `Custom(c) => c.get()`, and
  `Custom(7200)` in an expression becomes
  `IntervalResolution::from_seconds(7200).unwrap()`.
- **`MeterExchangeEvent::exchange_date` is a method, not a field.** It restated
  what `exchange_at` already determines and was free to contradict it —
  23:30 UTC on 14 June is already 15 June in Berlin. It is derived through
  `calendar::local_day` now.
- **`normalize_to_kwh` no longer accepts `"kvar"`.** Integrating a reactive
  power over an hour gives kvarh, not kWh; a function named `normalize_to_kwh`
  returning it put a kvarh figure in a kWh column with nothing to catch it.
  `"kW"` is unchanged.
- **`MeasurementPoint`, `MeterLifecycleEvent` and `MeterExchangeEvent` derive
  `PartialEq` / `Eq`.** Additive in practice, listed here because it adds
  bounds to the types' generic parameters — they have none, so nothing breaks.
- **`ResampleConfig` and `FillGapsConfig` gained a `day_boundary` field.**
  Struct-literal construction needs it; the constructors and builders default
  it to `Midnight`, which is the previous behaviour.

### Considered and declined

- **A `PlantCapacity` newtype shared by `LastgangConfig` and
  `ValidationConfig`.** The two *are* the same physical fact at two points in
  the pipeline — one prevents a bad value from being differenced into
  existence, the other flags one that arrived already formed — but a newtype
  over `Decimal` labels that relationship without enforcing anything: both
  already take kW, and there is nothing to mix them up with. What was missing
  was the second half of the ceiling, the interval it applies over, and that is
  now typed (`with_capacity_kw` takes an `IntervalResolution`). The two are
  cross-documented and a test asserts they agree on the same physical case.
- **A `capped: bool` field on `GgvInterval`.** It restates `share > allocated`,
  two numbers already in the struct, and a field that restates what is beside
  it is a field that can contradict it — the rule this release applied to
  `MeterExchangeEvent::exchange_date`. It is a method.

### Documentation

- `aggregate` no longer claims to sort its input. It never did, and does not
  need to: every quantity it computes is order-independent. A test now asserts
  that rather than the doc asserting it.
- `AggregationRule::PvSelfConsumption` documented three output series while the
  engine returned one signed net series. The doc states the one it returns and
  gives the three derivations that follow from it.
- The site's design page gains a **"No second copy of a fact"** section, which
  is the rule behind the derived register unit, the derived exchange date, the
  computed `worst_quality` and the audit trail that records what ran.
- The validation, calendar, gas, readings and Ersatzwerte pages are updated for
  the changes above, and every new snippet is mirrored in `tests/doc_samples.rs`.

## [0.18.0] — 2026-08-15

Two gaps closed and two identifiers typed. The crate validated OBIS codes to
the digit while carrying MaLo-IDs as unchecked strings — its own doc examples
used a MaLo whose check digit is wrong. And it modelled gas conversion, gas
quality configs and a gas balancing method while offering no way to compute
the one thing a gas SLP delivery point is settled on: the temperature-driven
daily profile. Every removal remains a hard cut; no deprecated shims.

### Added

- **`ids`** — [`MaloId`] and [`MeloId`]. `MaloId` enforces the full BDEW
  Bildungsvorschrift at the parse — eleven digits, Vergabestelle in 1–9, and
  the check digit of the Anwendungshilfe's "Lok- und
  Waggon-Kennzeichnungsverfahren", whose worked example (`4137355924` → `1`)
  the tests reproduce digit for digit. The docs state the scheme's one blind
  spot (a ±5 change in an even position) instead of implying Luhn-grade
  protection. `MeloId` validates the 33-character Zählpunktbezeichnung
  structurally and canonicalises to uppercase. Both serialise as their
  canonical strings.
- **`gas_slp`** — the published SigLinDe/TUM gas SLP arithmetic from the
  BDEW/VKU/GEODE Leitfaden *Abwicklung von Standardlastprofilen Gas*:
  `h(ϑ) = A/(1+(B/(ϑ−ϑ₀))^C) + D + max(mH·ϑ+bH, mW·ϑ+bW)`, the
  geometric-series Allokationstemperatur (exact — the weights are eighths),
  `Q(D) = KW·h(ϑ)·F_WT`, Kundenwert derivation, and weekday factors that must
  sum to 7.0000 and give Feiertage the Sunday factor (nationwide by default,
  per-Land on request) — each rule quoted from the Leitfaden. The published
  `DE_HEF34` coefficient row is embedded and its printed normalisation
  `h(8 °C) = 1.00000` is pinned by a test.
- **`calendar::gas_day_start_utc` / `gas_day_end_utc` / `local_gas_day`** —
  the 06:00–06:00 Gastag. Summing a gas Lastgang over the calendar day books
  six hours into the wrong Bilanzierungstag, every day. The 23/25-hour Gastag
  is the one named after the *Saturday* — the clocks change before 06:00 —
  which the tests pin.

### Changed (breaking)

- **The gas `LoadProfile` codes are now the real ones.** `GasEF`/`GasMF`
  (codes `EF`, `MF`) were not BDEW gas profile codes. The gas variants are now
  the published TUM/FfE types — `HEF`, `HMF`, `HKO` and the eleven Gewerbe
  profiles `GKO`, `GHA`, `GMK`, `GBD`, `GGA`, `GBH`, `GWA`, `GGB`, `GBA`,
  `GPD`, `GMF`. `parse` accepts `EF`/`MF` as lenient aliases.

  > ⚠️ **Corrected in 0.19.0.** This release also deleted `GasGHD` and made
  > `parse("GHD")` a hard error, on the finding that `GHD` "does not exist at
  > all". That was wrong — it is the Summenlastprofil Gewerbe, Handel,
  > Dienstleistung, TUM codes `HD3`/`HD4` — and 0.19.0 restores it. Anything
  > written against 0.18.0 that mapped `GHD` to an error should be revisited.
- **`LoadProfile` serde tags now equal the `as_str` codes** for every variant.
  The derived representation wrote the Rust variant names, so `GasEF`
  serialised as `"GasEF"` (not `"EF"`) and `Custom` as `"Custom"` (not
  `"CUSTOM"`) — two spellings per value, in violation of the crate's stated
  one-string rule. `tests/serde_representation.rs` now pins every tag.
- **`MeasurementPoint`, `MeasurementSeries` and the lifecycle events carry
  `MaloId` / `MeloId`** instead of `String`. `MeasurementSeries::new` takes a
  `MaloId`. Virtual-meter `SourceMap` keys deliberately stay `String` — they
  are arbitrary series labels, not asserted MaLo-IDs.
- **`MeasurementSource::is_billable_source` is removed.** Billability is a
  property of each interval's `QualityFlag` — only `Faulty` and `Unknown`
  block billing — never of provenance. The predicate said a manual entry and
  a GGV virtual-meter result were unbillable; both are billed every day. A
  second, contradictory notion of billability is worse than none.
- **`MarktRolle::is_mscons_receiver` now includes `Uenb`.** Under MaBiS the
  Netzbetreiber transmits the Bilanzierungs-Summenzeitreihen to the ÜNB as
  Bilanzkoordinator via MSCONS; reporting the ÜNB as a non-receiver was
  simply wrong.

### Fixed

- **`fill_gaps` Vergleichstag window vs. the autumn fall-back.** The
  `PriorPeriodAverage` reference window was a fixed `Duration::days(7)` —
  168 hours — while slots are matched on Berlin (weekday, hour, minute),
  which recurs every 7 *local* days. Across the October transition the
  matching slot is 169 UTC hours back, fell outside the window, and the
  configured method silently degraded to `LastValueCarryForward` for the week
  after every fall-back. The window is now seven Berlin calendar days
  (`calendar::shift_back_days`, new — the day-granular sibling of
  `shift_back_one_year`).
- **`fill_gaps` interpolation geometry across faulty slots.** The gap length
  was measured to the next *present* slot (quality-blind) while the closing
  value came from the next *billable* one — so with a present-but-faulty slot
  bordering a gap, the line reached the closing value at the faulty slot's
  position and every interior value sat at the wrong fraction. The mirror
  defect existed on the preceding side. Interpolation now anchors on the
  billable values either side at their **true grid-slot distances**, so all
  missing slots between two billable anchors land on one straight line
  however faulty slots partition them. Faulty slots themselves are still
  passed through untouched, never substituted.
- The sample MaLo-ID used across the documentation (`51238696780`) failed the
  BDEW check digit. It is now `51238696781`, which passes — and, since the
  fields are typed, could not have survived otherwise.

## [0.17.0] — 2026-08-10

A correctness release, and a large one. Several statutory citations were wrong —
one of them inverted the obligation it described. A validation rule could not
fire on the data model it validated, another diagnosed the wrong fault. Three
modules computed nothing or duplicated a fourth. Substitute-value interpolation
was off by one interval and the forecast interval was about five times too
narrow.

Every removal is a hard cut; there are no deprecated shims.

### Removed

- **`smgw`** — 570 lines of Smart-Meter-Gateway records: statuses, certificate
  metadata, CLS channels. Its entire computational content was two date
  subtractions, and nothing else in the crate referenced any of it. Certificate
  lifecycle is a PKI problem, and a module whose own docs say it does not parse
  X.509 has no business modelling it. The one metering-side concept — a gateway
  outage requiring an Ersatzwert — already exists as
  `SubstitutionReason::GatewayCommFailure`.
- **`tariff_window`** — `TariffWindow`, `TariffWindowDays` and `HtNtSchedule`.
  See *one tariff-register mechanism* below.
- **`register`** — merged into `measurement_point`. See *one measurement point*
  below.
- **`demand`** — after `DemandWindow` went, what remained was a `DemandInterval`
  nothing constructed and an `energy_to_demand_kw()` duplicating
  `MeterInterval::demand_kw`.
- **`validation` V10 (register rollover)** and its rule number, retired rather
  than recycled. It compared consecutive `value_kwh` for a drop over 50 000 kWh,
  but a `MeterInterval` carries interval energy, not a cumulative Zählerstand:
  for it to fire, one quarter-hour had to carry 50 MWh — 200 MW of average load.
  Rollover detection now lives in `reading`, where readings are. Leaving `V10`
  unused means a stored finding cannot be silently reinterpreted.
- **`quality::score_intervals_raw` and `score_intervals_f64`** — two more copies
  of gap detection, zero-run counting, interval consistency and coverage, each
  subtly different from the validation engine's. A series could grade `A` while
  validation reported errors on it. The `score_intervals_f64` docs also claimed
  SIMD auto-vectorisation of loops that allocate a `Vec` per window.
- **`forecast::substitute_values`, `ForecastMethod`, `SubstituteValueEntry`** —
  a second Ersatzwertbildung engine. See *one substitute engine* below.
- **`substitute::linear_interpolation`** — its time fraction was `mid/total`,
  which is always `0.5`: a midpoint average dressed up as an interpolation.
- **`AggregationConfig::include_ht_nt` / `ht_window` / `rlm_zweitarif`,
  `BillingPeriod::ht_nt`, `HtNtSplit`** — see *one tariff-register mechanism*.
- **`impl Default for PowerQualityInterval`** — it invented a zero-length
  interval at the Unix epoch. Use `PowerQualityInterval::empty(from, to)`.
- **`MeterRegister::register_number`** — duplicated OBIS value group E, was free
  to contradict it, and documented itself as 0–9 when E has run 0–62 since
  2023-10-01. Use `ObisCode::tariff_register()`.

### Fixed — statutory citations

These were wrong, not merely imprecise. Each module now states the correction in
its docs rather than quietly changing it.

- **§ 60 Abs. 6 MsbG was described backwards.** It was cited as *"3-year
  retention with full provenance for billing data"*. It is a **deletion** duty:
  personenbezogene Messwerte must be erased or anonymised as soon as they are no
  longer needed, *"spätestens jedoch nach drei Jahren ab dem Schluss des
  Kalenderjahres"*. Three years is a ceiling. A system built to retain for three
  years *because the law says so* has it inverted.
- **§ 60 Abs. 2 MsbG was over-read.** It names Plausibilisierung and
  Ersatzwertbildung and says they should happen in the Smart-Meter-Gateway. It
  prescribes no method, reference period or ranking — so claims such as
  *"prior-period same-slot average is the preferred method per § 60 Abs. 2"* are
  gone. The duty is § 60 Abs. 1; the procedures are BNetzA Festlegungen
  (BK6-24-174) and VDE-AR-N 4400.
- **`substitute` carried a self-contradictory sentence**: *"the MsbG was
  repealed by Art. 12 G. v. 29.08.2016 and folded into the MsbG"*.
- **Spitzenleistung was cited as § 12 StromNZV and § 18 Abs. 1 StromNEV.**
  Neither is about peak demand: § 12 StromNZV was *"Standardisierte Lastprofile;
  Zählerstandsgangmessung"* (repealed with effect from the end of 31.12.2025),
  and § 18 StromNEV is *"Entgelt für dezentrale Einspeisung"*. It is
  **§ 17 Abs. 2 StromNEV**.
- **BK6-22-024 was cited for GPKE, MaBiS and MMM billing.** It is the
  *Lieferantenwechsel in 24 Stunden* (LFW24) Festlegung. Replaced with
  BK6-06-009 (GPKE), BK6-07-002 (MaBiS) and the consolidated Lesefassung
  **BK6-24-174**.
- **§ 42a EEG was cited for residual-load metering.** No such provision exists;
  § 42a EnWG is *Mieterstromverträge*. Residual load is arithmetic the market
  does not legislate, so it now carries no citation.
- **§ 42b Abs. 5 EnWG was misquoted.** The quoted per-tenant sentence does not
  appear in it. Abs. 5 caps the **pool** at the lesser of generation and total
  participant consumption; the per-tenant `max(0, …)` is the BDEW
  Anwendungshilfe's `Pos()` operator. Both are now stated, separately.
- **§ 29 MsbG appeared with three different meanings** across `rollout`, `smgw`
  and `power_quality`. It is *"Ausstattung von Messstellen mit intelligenten
  Messsystemen …"*, and only `rollout` implements it.
- **§ 41a Abs. 2 EnWG was read as a 15-minute resolution mandate.** It obliges
  suppliers with more than 100 000 customers to *offer* a dynamic tariff to
  customers who have an iMSys.
- **Mehr-/Mindermengen were described as monthly.** They are **Jahres**mehr- und
  -mindermengen (GPKE Kap. 8.4).
- **`calendar` cited § 20 StromNZV** for German local time. Replaced with the
  EDI@Energy *Allgemeine Festlegungen* v6.1b, Kap. 3, which states the UTC /
  gesetzliche deutsche Zeit split directly.
- **`register` documented OBIS group D as the direction** (`8` = import,
  `9` = export), contradicting `obis`, which correctly places direction in
  group C. `9` is Vorschub.
- **`lifecycle` called the MeLo-ID 11 digits.** It is 33 characters; the MaLo-ID
  is 11 digits.
- **The 2025 SLP Dynamisierungsfunktion is no longer assumed.** The lookup
  applied the 1999 VDEW quartic to H25, P25 and S25 on the assumption that the
  revision retained it. The BDEW Anwendungshilfe publishes its function as an
  **image**, so the coefficients cannot be read out, quoted or compared.
  `Dynamization::vdew()` → **`vdew_1999()`**, documented as the 1999 function and
  only that; `DynamicSlpProfile` gains a `dynamization` field and `value_at`
  returns `None` for a profile that needs one and has none.

### Fixed — behaviour

- **V02 missed overlaps.** It compared each interval only against its immediate
  predecessor, so a long interval swallowing several short ones reported the
  first collision and passed the rest. It now tracks the furthest end seen.
- **V04 could not see a run of spikes.** It compared each value against the
  **mean of the whole series**, which the spikes inflate — so a run of bad
  values raised its own threshold and hid itself, and a global mean judged quiet
  hours against a threshold set by busy ones. Now a Hampel identifier (local
  median ± `t`·MAD·1.4826), whose 50 % breakdown point a spike cannot move.
- **V06 flagged the two correct days of the year.** `expected_interval_secs` is
  a fixed count and a German calendar day is 82 800 s in spring and 90 000 s in
  autumn, so a daily gas or water series drew a warning on both DST days for
  being exactly right.
- **V07 diagnosed the wrong fault.** It compared the whole day's covered
  duration against 25 hours, so *any* two missing quarter-hours on a fall-back
  day produced a confident "the repeated hour 02:00–03:00 was collapsed". It now
  looks only at the two-hour UTC window the two passes occupy, so a midday gap
  is a V01 gap and nothing else.
- **Substitute interpolation was off by one interval.** `forecast` placed the
  substitutes at fractions `0/n … (n-1)/n`, so the first synthesised value
  equalled the last *measured* one and the series never approached the closing
  value — a systematic bias on any rising or falling gap. The fractions are now
  interior: `1/(n+1) … n/(n+1)`.
- **The forecast prediction interval omitted the estimation error.** It computed
  `1.96·σ·√Y`, the spread of a realised year around a *known* daily mean. The
  mean is estimated from `n` observed days, so the variance is `Y²σ²/n + Yσ²`.
  At `Y = 365, n = 14` the missing term is twenty-six times the one present.
- **A long gap silently changed method past 100 intervals.** The gap-length scan
  was capped at 100, and the length was re-measured from a moving cursor, so the
  last `short_gap_threshold` intervals of every long gap reverted to
  interpolation. The length is now measured once, at the gap's first slot.
- **A daily gap fill drifted across DST.** Stepping a fixed 86 400 s puts every
  slot after the last Sunday in March an hour off its Liefertag, so measured
  values stop matching the grid and the remainder of the year is silently
  substituted. The grid is an `IntervalResolution` and walks calendar periods.
- **`normalize_interval_to_kwh` silently mis-scaled unknown units.** It fell
  through to *"assume already kWh"*, so `"MWh"` — which the crate's own
  `MeasurementUnit::parse_scaled` reads correctly — passed unconverted,
  understating the reading a thousandfold. Replaced by `normalize_to_kwh`,
  returning `Result<_, ConversionError>`.
- **`is_bezug` and `is_einspeisung` could both be true**, on both
  `MeasurementPoint` and `MeterRegister`: they combined the master-data
  direction and the OBIS code with `||`.
- **`MeterRegister::is_active` ignored `valid_from`**, so a configuration
  entered in advance took effect the moment it was recorded.
- **`MeterExchangeEvent` clamped backwards readings to zero** under the name
  *"rollover protection"*. It was concealment: a Jahresabrechnung whose old
  register had wrapped billed **0 kWh** for the whole pre-exchange span. The
  three consumption methods now return `Result` and delegate to
  `reading::consumption_between`, which reconstructs the wrap.
- **`ResampledBucket` reported unknown as perfect.** A calendar source
  resolution has no fixed count, which was stored as `0` — making
  `coverage_pct()` return 100 % and `is_complete()` return `true` for a bucket
  nobody could assess.
- **`aggregate` counted non-billable intervals** in `interval_count` while
  excluding them from the sum, and measured coverage against the extent of the
  data itself, so a month whose last week never arrived reported 100 %.
- **`virtual_meter` was quadratic.** Each aligned timestamp did a linear `find`
  per source series — 35 040² probes per source on a year of quarter-hours.
- **`power_quality` claimed EN 50160 conformance from one interval.** Every
  EN 50160 limit is a **share of 10-minute means over an observation window**;
  a week is 1 008 samples and up to 50 may sit outside `Un ± 10 %` with the
  supply conforming. The per-interval predicates are documented as triage
  indicators, and `assess_en50160` answers the standard's actual question.
- **docs.rs would have published the crate without any `serde` impls.** There
  was no `[package.metadata.docs.rs]`, so the hosted documentation would have
  built with default features — hiding the wire representation this crate
  documents as semver-covered.
- Two `as u32` casts could silently truncate a `usize`; a `usize` subtraction in
  V05 was guarded only by an invariant three lines away.

### Changed — one mechanism where there were two

- **One tariff-register mechanism.** `Zaehlzeitdefinition` now covers every
  time-of-use split, with `ht_nt()` for the classic Zweitarif and **`modul_3()`**
  for § 14a EnWG Modul 3. The removed `TariffWindow` could not do the job:
  **Modul 3 has three tariff levels and every Netzbetreiber has been obliged to
  offer it since 1 April 2025**, while `TariffWindow` had two outcomes and
  hour-granularity bounds. Two mechanisms for one question also meant two places
  to fix when Feiertage turned out to matter, and only one got fixed.

  `aggregate` no longer computes the split: it returns one Arbeitsmenge, and the
  breakdown is `Zaehlzeitdefinition::split_energy`, which handles any number of
  registers. The split always reconstructs the total — asserted across both DST
  transitions, where a 00:00–06:00 band holds 20, 24 or 28 quarter-hours.
- **One measurement point.** `MeterRegister` and `MeasurementPoint` modelled the
  same thing with **two different direction enums** that could disagree about
  one register. `EnergyDirection` is gone; `EnergyFlow` is the one direction
  enum and gains `draws_from_grid()`, `feeds_grid()` and `is_storage()`.
  `wandler_factor` and `apply_wandler()` survive on `MeasurementPoint`.
- **One substitute engine.** `forecast`'s Ersatzwertbildung is gone;
  `substitute::SubstituteEntry` carries the audit record, and its `method` field
  reports **what actually ran**, not what was requested.
- **One quality ranking.** `QualityFlag::severity_rank`, `worse_of` and
  `worst_of` replace three private copies in `resample`, `virtual_meter` and
  `measurement_series` that were free to drift apart.
- **One grading path.** `score_intervals` runs the validation engine and grades
  its output, so the two cannot disagree.
- **`RegisterUnit` moved to `obis` and is derived, not stored.**
  `ObisCode::register_unit()` reads it off the value groups: `1-0:3.8.0` is
  kvarh and `1-0:1.6.0` is kW whatever a field says.

### Changed — API

- **`MeterInterval::value_kwh` → `value`.** `Sparte::Wasser` is supported, water
  is billed in cubic metres, and a field named `_kwh` holding m³ is a lie the
  compiler cannot catch. Everything derived follows:
  `BillingPeriod::arbeitsmenge`, `HtNtSplit::{ht, nt}`,
  `ResampledBucket::total`, `MeasurementSeries::total()`, the `AnnualForecast`
  quantities, `MeterLifecycleEvent::reading`, `MeterExchangeEvent`'s readings,
  `ValidationIssue::affected_value`. `demand_kw`, `spitzenleistung_kw` and
  `peak_kw` **keep** their suffix — a power is only meaningful where the unit is
  energy. **This changes the `serde` wire format.**
- **`fill_gaps`** takes `(&[MeterInterval], &FillGapsConfig)` like every other
  entry point. The resolution and period are constructor arguments —
  `FillGapsConfig::new(resolution, from, to)` — because they are the two things
  a gap fill cannot proceed without and the two most easily got wrong.
  `fill_gaps_with_config` is gone; `fill_gaps` returns the `FilledSeries`.
- **`project_annual_consumption`** no longer takes a `malo_id` it never read,
  and `AnnualForecast` no longer carries one.
- **`classify_messtyp`** takes `Option<SeriesOrigin>` instead of `Option<&str>`.
  The old signature matched substrings, so `"LEGACY_NON_SMGW_IMPORT"` classified
  as iMSys and `"Gateway"` did not.
- **`sharing`** takes `Zaehlertyp` and `Bilanzierungsmethode` enums instead of
  `Option<String>` compared against literals, and returns `Vec<Finding>` instead
  of `Vec<String>` of German prose. A record whose source spelled a value
  differently was silently `Disqualified` — not `Unknown` — so a vocabulary
  mismatch looked like a finding rather than a bug.
- **`AggregationConfig`** presets collapse: `rlm_strom()` → **`rlm()`**;
  `slp_strom()` and `gas()`, which had become byte-identical, →
  **`arbeitsmenge_only()`**.
- **`MeasurementSource::VirtualMeter`** carries `rule: VirtualMeterKind` and
  `source_ids` instead of `rule_type: String`; `AggregationRule::rule_type()` →
  `kind()`.
- **`ValidationConfig`**: `spike_factor` → `outlier_sigma` / `outlier_window` /
  `outlier_min_sigma`; `rollover_threshold_kwh` removed; new `period` /
  `over_period()` extends V01 to the head and tail of the series. New rule
  `V12 ImplausiblePower`, split out of `ImpossibleSpike` (now
  `StatisticalOutlier`) so the two can be filtered apart.
- **`QualityConfig`** is `{ validation, max_zero_run_allowed, min_coverage_pct }`;
  `QualityReport` replaces its `Vec<String>` fields with counts plus typed
  `issues`. `QualityGrade` is now `Ord`, best-first.
- **`virtual_meter::SourceMap<S>`** — the source map is generic over its hasher,
  so a caller holding an `FxHashMap` need not rebuild it.
- **`TariffWindowDays`** → `zaehlzeit::DayGroup` (`WeekdaysOnly` → `Weekdays`).
- **`QualityFlag::is_billable` / `is_provisional`** take `self` and are `const`.

### Added

- **`reading`** — Zählerstände and the **Zählerstandsgang → Lastgang**
  conversion, the operation BNetzA **BK6-24-174** (*"Datenübermittlung ZSG"*,
  in force 6 June 2025) makes the Messstellenbetreiber's job. § 2 Satz 1 Nr. 27
  MsbG defines the input; the crate modelled only the output.

  `MeterReading`, `to_lastgang`, `consumption_between`, `Rollover`, `Anomaly`.
  This is where register rollover belongs. Two safeguards keep reconstruction
  from becoming a hazard: without a configured register width nothing is
  reconstructed, and a plausibility cap distinguishes a genuine wrap from an
  undocumented meter exchange. Where no honest difference exists the conversion
  emits **no interval**, so the hole becomes an ordinary V01 gap that
  `substitute` fills with an audit trail.
- **`holiday`** — a computed German statutory holiday calendar: `Bundesland`
  (all sixteen, ISO 3166-2:DE), `Holiday` (nineteen feasts with their Land
  scope), `easter_sunday`, `slp_day_type`. The crate defined `SlpDayType` and
  classified HT/NT by weekday but had no way to produce a day type or to put a
  Feiertag on the off-peak register. Easter is pinned against published dates
  from 2020 to 2285 and asserted to be a Sunday in 22 March – 25 April for 300
  consecutive years.

  It is deliberately **not** a Fristenkalender: counting Werktage to a GPKE
  deadline belongs in a process engine.
- **`power_quality::assess_en50160`** with `En50160Limits`, `En50160Report`,
  `LimitOutcome` and `voltage_percentile` — the statistical test the standard
  actually specifies. Unbalance is not assessed: it needs phase angles that
  three RMS magnitudes do not carry.
- **`calendar::dst_transition_utc(day)`** — the instant the UTC offset changes,
  and the anchor for the repeated hour.
- **`examples/pipeline.rs`** — one Liefertag end to end, on the 25-hour autumn
  DST day with a wrapped register and a corrupt reading planted in it. It
  asserts its own invariants, so CI runs it as a test.
- `ConversionError`, `FilledSeries`, `SubstituteEntry`, `VirtualMeterKind`,
  `ValidationRuleId::code`/`ALL`, `SubstituteMethod::ALL`/`description`,
  `SubstitutionReason::ALL`/`description`, `QualityGrade::ALL`,
  `MIN_OBSERVATION_DAYS`, `AnnualForecast::daily_average`,
  `ValidationResult::by_rule`, `Zaehlzeitdefinition::{registers, until, in_land}`,
  `ZaehlzeitFenster::{new, spanning, on_days, in_months}`,
  `DynamicSlpProfile::value_on`.
- Re-exports that were missing: `gas_m3_to_kwh_hs_rounded`, `G685Rounding`,
  `G685FinalRounding`, `Dynamization`, `DynamicSlpProfile`, `SlpDayType`,
  `Zaehlzeitdefinition`, `ZaehlzeitFenster`, `RolloutObligation`,
  `classify_rollout_obligation`, `Capability`, `Delivery`, `SharingReadiness`,
  `K_MAD`.
- `sharing`'s `Capability`, `Delivery` and `SharingReadiness` now derive
  `Deserialize` as well as `Serialize`; they could be written but not read back.

### Documentation

- **A documentation site** at `site/`, built with Zola and deployed to GitHub
  Pages. Twelve guides covering the calendar, readings, validation,
  Ersatzwertbildung, tariff registers, gas conversion, power quality, virtual
  meters, the full pipeline, the regulatory basis and the design constraints.
  `zola check` runs in CI, so a broken internal link fails the build.
- **The README is a README again** — from 44 KB to about 9 KB. Pitch,
  installation, one worked example, scope and pointers; the depth is on the
  site.
- `tests/readme_samples.rs` → **`tests/doc_samples.rs`**: every code block in
  the README *and* on the site is an executable assertion.
- The crate-level module table listed 18 of 27 modules and described
  `aggregation` as computing an HT/NT split it no longer computes. The opening
  line cited **GasGVV**, which never governed the gas conversion — MessEG and
  MessEV do.

## [0.16.0] — 2026-07-27

One theme: **a value must have exactly one string.** Two spellings of one value
is not a cosmetic problem — it produces two database keys, two map entries and
two "distinct" rows that mean the same thing, with no error raised anywhere.
Reported from production, where a correction failed to supersede the reading it
corrected and the billed total was overstated by the correction amount.

A second theme emerged while verifying the first against the authoritative
source — the EDI@Energy *Codeliste der OBIS-Kennzahlen und Medien* v2.4b.
Several `ObisCode` predicates were written from the IEC value-group *names*
rather than from how the German market *assigns* them, and the test suite
never exercised the difference.

### Fixed — OBIS value-group semantics

- **Direction was read from the wrong value group, so the Lastgang was neither
  import nor export.** `is_import()` required `C = 1 && D = 8`, but EDI@Energy
  §2.1 defines direction by C alone — "+ Bezug des Kunden aus dem Netz (z. B.
  `1-b:1.x.y`)", with `x`/`y` explicitly free. `1-0:1.29.0` — the Lastgang,
  the code MSCONS PID 13018 carries and the one a `MeterInterval` normally
  holds — therefore reported `is_import() == false`, and so did
  `MeterInterval::is_import_energy()`, `MeasurementPoint::is_bezug()` and
  `MeterRegister::is_import()`. Direction is now `A = 1 && C ∈ {1, 2}`, across
  every Messart.

- **`D = 9` was modelled as a reverse-direction flag.** In the German market
  D is a *Messart*: 6 = Maximum, 8 = Zählerstand (Zeitintegral 1), 9 = Vorschub
  (Zeitintegral 2), 29 = Lastgang (Zeitintegral 5). The constants
  `STROM_REACTIVE_INDUCTIVE_EXPORT` / `..._CAPACITIVE_EXPORT` (`1-0:3.9.0`,
  `1-0:4.9.0`) were labelled "export direction" but denote *Blindarbeit
  positiv/negativ, Vorschub* — a different quantity, not a direction.

- **`is_demand()` claimed `D = 29` is maximum demand.** D = 29 is the Lastgang,
  an energy quantity in kWh per interval; the maximum is D = 6, a power in kW.
  Conflating them bills a 15-minute energy quantity as a Leistungspreis basis.
  Replaced by `is_lastgang()`, `is_maximum()`, `is_zaehlerstand()` and
  `is_vorschub()`, which name what each Messart is.

- **`is_reactive()` missed the four quadrant registers and claimed gas volume.**
  It tested `C ∈ {3, 4}` with no medium guard. Blindleistung is C = 3…8 —
  positiv, negativ and Q I…Q IV — so a quadrant register was read as active
  energy, putting kvarh into a kWh column. Without the medium guard,
  `GAS_VOLUME_M3` (`7-0:3.0.0`, C = 3) reported `is_reactive() == true`.
  Now `A = 1 && C ∈ 3..=8`.

- **`tariff_register()` reported the Fehlerregister as tariff 63.** EDI@Energy
  §2.2 lists "63 Fehlerregister" alongside the tariffs; it counts faults and is
  not a billable quantity. It now returns `None`, with `is_fehlerregister()` to
  distinguish it from the total register, and `default_resolution()` returns
  `None` for it rather than a 15-minute series.

- **Two power-quality OBIS codes were documented as L1 when they are the
  all-phase average.** Per-phase channels are 3x (L1), 5x (L2), 7x (L3); the 1x
  codes are the average across phases. `power_quality.rs` listed `1-0:12.7.0`
  as "Voltage L1" (it is the average — a different number on an unbalanced
  three-phase load) and `1-0:11.7.0` as "Current L1". The correct codes are
  `1-0:32.7.0` and `1-0:31.7.0`; the table now lists per-phase and average rows
  separately, and the missing L2/L3 current rows were added.

### Changed — OBIS constants renamed to what they denote

| Removed | Replacement | Why |
|---|---|---|
| `STROM_DEMAND_INTERVAL` | `STROM_BEZUG_LASTGANG` | `1-0:1.29.0` is a Lastgang in kWh, not a demand in kW |
| — | `STROM_BEZUG_MAXIMUM` | `1-0:1.6.0`, the actual Spitzenleistung register |
| — | `STROM_BEZUG_VORSCHUB` | `1-0:1.9.0`, Zeitintegral 2 |
| — | `STROM_EINSPEISUNG_LASTGANG` | `1-0:2.29.0` |
| `STROM_REACTIVE_INDUCTIVE` | `STROM_BLINDARBEIT_POSITIV` | C = 3 is "Blindleistung positiv"; inductive/capacitive is a quadrant property |
| `STROM_REACTIVE_CAPACITIVE` | `STROM_BLINDARBEIT_NEGATIV` | C = 4 is "Blindleistung negativ" |
| `STROM_REACTIVE_INDUCTIVE_EXPORT` | `STROM_BLINDARBEIT_Q1`…`Q4` | the old pair were Vorschub registers mislabelled as export |
| `STROM_REACTIVE_CAPACITIVE_EXPORT` | (as above) | |

`ObisCode::TARIFF_FEHLERREGISTER` (63) was added alongside `STORAGE_UNUSED`.

### Fixed

- **`ObisCode` was not string-stable: `FromStr` → `Display` was not the
  identity.** Parsing defaulted the storage group F to 255 and `Display` always
  printed it, so `"1-0:1.8.0"` — the spelling MSCONS carries and people type —
  came back out as `"1-0:1.8.0*255"`. A reading written through one path and a
  correction written through another produced different keys for one channel,
  so the correction superseded nothing and both rows survived resolution.

  `Display` now writes the **reduced form**, omitting `*F` when F is 255 ("not
  applicable", IEC 62056-6-1 Annex A). A storage group that carries information
  is never elided: `1-0:1.8.0*1` keeps its suffix and stays a distinct code.

- **`ObisCode` could not be deserialised by any non-borrowing deserialiser.**
  `serde(try_from = "&str")` required the deserialiser to hand out a borrowed
  `&str`, so `serde_json::from_reader`, bincode, postcard and MessagePack all
  failed with `invalid type: string "1-0:1.8.0*255", expected a borrowed string`
  regardless of what the payload said — streaming a file of intervals was simply
  impossible. Replaced with a visitor-based `Deserialize`, and a `Serialize` that
  writes through `collect_str` without an intermediate `String`.

- **The OBIS parser accepted signed value groups.** `u8::from_str` accepts a
  leading `+`, so `+1-0:1.8.0*+255` parsed and then rendered under the canonical
  spelling — a second spelling entering through the front door. Value groups are
  now ASCII digits or nothing.

### Changed

- **BREAKING — `ObisCode`'s string and `serde` form is now `"1-0:1.8.0"`**, not
  `"1-0:1.8.0*255"`. Both spellings still *parse*, so archives written under
  either form still read; only what the crate *writes* changed. See "Migrating
  stored OBIS codes" below.

- **BREAKING — `IntervalResolution`'s `serde` form is now its ISO 8601 duration**
  — `"PT15M"`, `"P1D"`, `"PT300S"` — instead of the derived Rust variant names
  `"QuarterHour"`, `"Day"`, `{"Custom":300}`. This is the same defect one type
  over: the value had a canonical string *and* a parallel serde encoding, and
  the serde one was a variant rename away from silently invalidating stored
  data. ISO 8601 is an external standard, so the new form cannot be renamed by
  any refactor here. `Display` / `FromStr` are unchanged.

- `ObisCode` now derives `PartialOrd` + `Ord`, ordering lexicographically by
  value group (A, then B, … then F) — it is routinely used as a sort and merge
  key.

- The OBIS parser now tolerates surrounding whitespace and leading zeros, so
  `"  01-00:01.08.00 "` from an EDIFACT segment normalises onto `"1-0:1.8.0"`.

### Added

- **`ObisCode::normalize(&str) -> Result<String, ParseError>`** — canonicalise a
  raw string without building a value first, for consumers holding a database
  column, a CSV cell or an MSCONS segment. Idempotent.
- **`ObisCode::to_full_string()`** and the `{:#}` alternate format — the explicit
  six-group form `1-0:1.8.0*255`, for systems that demand it. Parses back to the
  same value.
- `ObisCode::STORAGE_UNUSED` (255) and `ObisCode::has_unused_storage()`.
- `ObisCode::MAX_LEN` (23) — the longest string a code can render as, for sizing
  a fixed-width column. The canonical form is at most 19.
- `ObisCode`'s `Display` now honours width, fill and alignment (`{:>13}`). It
  wrote straight to the formatter before, so padding was silently dropped and
  codes would not line up in a table. Rendering stays allocation-free.
- Gas constants `GAS_NORMVOLUMEN_UMGEWERTET` (`7-0:13.2.0`), `GAS_ZUSTANDSZAHL`
  (`7-0:52.0.22`) and `GAS_BRENNWERT_MONATSMITTEL` (`7-0:54.0.22`), plus a
  warning on `GAS_VOLUME_M3` and in `conversion`: `gas_m3_to_kwh_hs` expects a
  **Betriebsvolumen**. Passing an already-converted Normvolumen applies the
  Zustandszahl twice and overstates the energy by a few percent, silently.
- `tests/string_canonicalisation.rs` — stability, totality, idempotence and
  injectivity under `proptest`, for the string form and the `serde` form, over
  both `ObisCode` and `IntervalResolution`.
- An `obis::mako_semantics_tests` module pinning every value-group rule above
  against the EDI@Energy Codeliste, and README/rustdoc sections stating the
  three rules that are read wrong most often: direction is C alone, D is a
  Messart, E = 63 is the Fehlerregister.

### Migrating stored OBIS codes

Only rows written by this crate need rewriting, and only if you store the string
rather than the six groups. The change is a suffix strip:

```sql
UPDATE readings
   SET obis_code = left(obis_code, length(obis_code) - 4)
 WHERE obis_code LIKE '%*255';
```

Run it over every table that keys on the code, then rebuild any index or
materialised view derived from it. If you enforce the canonical shape with a
check constraint, update it to reject a `*255` suffix rather than require one.
Rows that already hold the short spelling are already canonical, and rows with a
real storage group (`*0`, `*1`, …) must be left alone — the `WHERE` clause above
does that.

For `IntervalResolution`, map the old tags with
`'QuarterHour' → 'PT15M'`, `'HalfHour' → 'PT30M'`, `'Hour' → 'PT1H'`,
`'Day' → 'P1D'`, `'Month' → 'P1M'`, `'Year' → 'P1Y'`, and `{"Custom":n}` →
`'PT{n}S'`.

## [0.15.0] — 2026-07-27

A deliberate hard cut. Several fixes could not be made compatibly without
leaving the wrong behaviour reachable, so they were made breaking instead.
Every change below is mechanical to apply; the table at the end maps each old
call to its replacement.

### Added

- **`calendar` module** — Europe/Berlin calendar arithmetic, the piece every
  consumer was otherwise reimplementing: `local_day`, `local_month`,
  `local_year`, `day_start_utc`, `day_end_utc`, `month_start_utc`,
  `month_end_utc`, `year_start_utc`, `year_end_utc`, `day_length`,
  `month_length`, `year_length`, `day_kind` (`DayKind::{Normal, ShortDay,
  LongDay}`), `intervals_in_day`, `intervals_in_month`, `intervals_in_year`,
  `intervals_between`, `days_between`, `shift_back_one_year`, `days_in_month`,
  `days_in_year`, `is_leap_year`, `to_berlin`, `berlin`. Rules come from the IANA
  tz database, so historical transitions are correct.
- **`error::ParseError`** — one error type for every `FromStr` in the crate,
  replacing `ObisParseError`, `IntervalResolutionParseError`, `ParseCodeError`
  and `LoadProfile`'s `type Err = String`. Opaque, with `type_name()`,
  `input()` and `expected_values()` accessors, so added context is never
  breaking. A decoder can now parse several types in one `?` chain.
- `LoadProfile::{ALL, CODES}`.
- `MeterInterval::berlin_day()` — the correct grouping key for daily aggregation.
- `Display` + `FromStr` for `Sparte`, `MeasurementUnit`, `QualityFlag` and
  `IntervalResolution`, plus `QualityFlag::as_str` (previously absent) and
  `ALL` / `CODES` constants. `IntervalResolution` uses ISO 8601 durations
  (`PT15M`, `P1D`, `PT300S`), so `Custom(n)` round-trips.
- `IntervalResolution::{fixed_seconds, nominal_seconds, is_fixed, is_calendar, to_iso8601}`.
- `AggregationConfig::{with_ht_window, default}`, `ResampleConfig::{new, default}`,
  `MeasurementSeries::{with_melo_id, with_resolution, worst_quality,
  has_unbillable_intervals, record_event_with_note}`.
- `ObisCode::{KAELTE_ENERGY, WASSER_KALT_VOLUME, WASSER_WARM_VOLUME}`.
- **V11 `ValidationRuleId::UnorderedSeries`** — `validate_intervals` is now
  order-independent (see Fixed) and reports an out-of-order input as its own
  warning-level finding.
- `tests/berlin_calendar.rs` and `tests/serde_representation.rs`; a `purity`
  check (justfile recipe + CI job) asserting no clock read, I/O or `unsafe`
  reaches non-comment source.

### Fixed

- **`resample()` bucketed `Day`/`Month`/`Year` on UTC boundaries.** A German
  settlement period starts at 00:00 Europe/Berlin — 23:00 UTC the previous day in
  winter — so the first hour of every day and every month was booked into the
  preceding period. This made every §13 StromNZV monthly Mehr-/Mindermengensaldo
  wrong, not only at the DST transitions. Buckets are now Berlin calendar periods.
- **`expected_count` assumed a fixed day length.** It now follows the bucket's
  real duration: 92 quarter-hours on the spring-forward day, 100 on the fall-back
  day. Previously a complete autumn day of 100 intervals was indistinguishable
  from 96, so a genuine four-interval gap was masked every October.
- **`IntervalResolution::as_seconds()` returned wrong values** for `Month`
  (30 days), `Year` (365 days) and `Day` (24 h, wrong twice a year). Replaced by
  `fixed_seconds() -> Option<u32>`, which returns `None` for all three rather
  than guessing, and `nominal_seconds()` for sizing only.
- **`HtHours::is_ht` mixed timezones** — the hour was read in Europe/Berlin but
  the weekday in UTC, so the hours either side of local midnight were classified
  against the wrong day at week boundaries. `AggregationConfig` now holds a
  `TariffWindow`, which reads both locally.
- **`ObisCode::WAERME_ENERGY` was `8-0:1.0.0` — medium 8 is cold water, not
  heat.** A heat register therefore reported `is_water() == true`,
  `is_heat() == false`, and inherited water's daily default resolution instead of
  hourly. It is now `6-0:1.0.0`, and a test asserts every named constant
  satisfies the predicate its name implies.
- **The annual projection always scaled to 365 days**, understating a leap-year
  Jahresprognose by one day (0.27 %). It now uses the target year's real length,
  and groups daily sums by Berlin calendar day.
- **`observed_days` was computed as `(last_to - first_from).whole_days()`**,
  which truncates: fourteen calendar days spanning the spring transition are 335
  hours, so integer division reported thirteen. The daily average — and the
  projection built on it — came out **7.7 % too high** for any window containing
  a spring transition. Now counted in Berlin calendar days via
  `calendar::days_between`. The same truncation affected the seasonal factor's
  `period_days`.
- **`compute_seasonal_factor` shifted the comparison window back by a fixed 365
  days**, which drifts by a day across a leap year and lands an hour off across a
  DST transition — so "the same two weeks of March" silently compared different
  windows. It now shifts by a calendar year (`calendar::shift_back_one_year`,
  29 February → 28 February), and divides the prior year's total by that year's
  real length rather than 365.
- **`IntervalLengthClass::seconds()` carried the same approximation bug as the
  old `as_seconds()`** — `Daily => 86_400`, `Monthly => 86_400 * 30`. The type
  was a near-duplicate of `IntervalResolution`, so it was removed rather than
  patched; the bug is gone by construction.
- **`validate_intervals` silently required pre-sorted input** — the one function
  most likely to be handed messy data. Unsorted input produced a cascade of
  spurious V01 gap and V02 overlap errors, which are billing-blocking, on data
  that was merely shuffled. The adjacency rules now evaluate in timestamp order
  regardless of input order, `interval_index` still refers to the caller's slice,
  and the disorder itself is reported once as V11.
- **`LoadProfile::Custom` did not round-trip**: `as_str()` emitted `"CUSTOM"` but
  `parse("CUSTOM")` returned `None`, so a stored `Custom` profile failed to read
  back. Caught by the new `ALL`/`CODES` consistency test.
- **`MeasurementSeries::new`, `record_event` and the SMGW fault checks read the
  system clock**, making construction non-deterministic — two series built from
  identical inputs never compared equal, so no storage layer could write a
  round-trip test. All timestamps are now parameters; the crate contains no clock
  read at all, enforced by CI.
- `MeasurementUnit`'s `serde` tag (`KILO_WATT_HOUR`) disagreed with its
  `as_str()` code (`KWH`). There is now exactly one string per value.

### Changed (breaking)

| 0.14 | 0.15 |
|---|---|
| `aggregate(&ivs, config)` | `aggregate(&ivs, &config)` |
| `AggregationConfig { ht_hours: HtHours { .. } }` | `AggregationConfig { ht_window: TariffWindow { .. } }` |
| `MeterInterval { obis_code: Some("1-0:1.8.0".into()) }` | `MeterInterval { obis_code: Some("1-0:1.8.0".parse()?) }` |
| `iv.parsed_obis_code()` | `iv.obis_code` |
| `res.as_seconds()` | `res.fixed_seconds()` (`Option`) / `calendar::day_length` |
| `IntervalResolution::from_seconds(86_400)` → `Day` | → `Custom(86_400)`; a calendar day is not 86 400 s |
| `ResampleConfig { source_interval_seconds: 900 }` | `ResampleConfig { source_resolution: IntervalResolution::QuarterHour }` |
| `MeasurementSeries::new(malo, obis, ivs, src)` | `MeasurementSeries::new(malo, obis, ivs, src, ingested_at)` |
| `series.worst_quality` (field) | `series.worst_quality()` (method) |
| `series.recompute_quality()` | removed — the value is always derived |
| `series.record_event(kind, actor)` | `series.record_event(kind, actor, occurred_at)` |
| `gw.hours_since_last_contact()` | `gw.hours_since_last_contact(now)` |
| `gw.is_communication_fault(hours)` | `gw.is_communication_fault(now, hours)` |
| `IntervalResolution`'s `Display` (`"900s (15-Minuten)"`) | ISO 8601 (`"PT15M"`); `label()` still gives the German name |
| `MeasurementUnit` serde tag `KILO_WATT_HOUR` / `CUBIC_METRE` | `KWH` / `M3` |
| `ObisCode::WAERME_ENERGY` = `8-0:1.0.0*255` | `6-0:1.0.0*255` |
| `IntervalLengthClass` | removed — use `IntervalResolution` |
| `detect_interval_length() -> Option<IntervalLengthClass>` | `-> Option<IntervalResolution>` |
| `DeliveryEvidenceInput::interval_class` | `::resolution`, typed `Option<IntervalResolution>` |
| `ObisParseError`, `IntervalResolutionParseError`, `ParseCodeError` | all replaced by `ParseError` |
| `ObisParseError(pub String)` field access | `err.input()` |
| `ParseCodeError { type_name, input, expected }` fields | `err.type_name()`, `err.input()`, `err.expected_values()` |
| `<LoadProfile as FromStr>::Err = String` | `= ParseError` |
| `ValidationRuleId` | gained `UnorderedSeries` (V11) — breaking for exhaustive matches |

Callers that previously grouped by `iv.from.date()` should move to
`iv.berlin_day()`; those that assumed 96 intervals per day should call
`calendar::intervals_in_day(day, IntervalResolution::QuarterHour)`.

`MeasurementSeries` gained `PartialEq`/`Eq` (as did `ProvenanceEntry`), so
storage round-trip tests can assert equality directly. No `Default` impl was
added: `MeasurementSource` has no meaningful default, and inventing one would put
a fabricated provenance record into every test fixture. Use `new(...)` — now
total and deterministic — with the `with_*` builders.

### Enum exhaustiveness policy

Domain enums stay **exhaustive**; only error enums are `#[non_exhaustive]`
(currently `VirtualMeterError`). The reasoning is in the crate docs and the
README: a consumer mapping this crate's vocabulary onto their own storage codes
should get a build break when a new `Messtyp` or `SubstituteMethod` appears, not
a silent wildcard that files the reading under the wrong one.

The trade-off, stated so it is not a surprise: **adding a variant to a domain
enum is a breaking change here** and will be released as one.

## [0.14.0]

Initial published version.
