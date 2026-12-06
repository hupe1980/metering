# Security policy

## Supported versions

The latest minor release of `metering` receives fixes. Before 1.0 a fix ships
as the next patch or minor release; older minors are not patched.

## Reporting

Report privately through GitHub's
[private vulnerability reporting](https://github.com/hupe1980/metering/security/advisories/new).
Do not open a public issue. Expect an answer within a week.

A report is welcome for:

- **a wrong number**: a quantity, date or classification that differs from the
  cited clause for some input;
- **a panic** on any input to a public function or a `serde` payload;
- **a payload that deserializes into an invalid value**, e.g. a `Series` that
  breaks its own invariants.

## Threat model

`metering` is a pure library: no `unsafe` (`#![forbid(unsafe_code)]` in every
crate of the workspace), no I/O, no network, no clock, no global state. Its
results decide what is billed, so the asset it protects is **integrity**: a
number a caller hands on as settled.

| Threat | Control |
|---|---|
| A rule drifts from its source | Every rule cites its clause; quoted passages are checked against the published PDFs; the sources' worked examples are tests. |
| Rounding or overflow changes a billed quantity | Exact `Decimal` arithmetic, checked operations, one named rounding per result, an error instead of a saturated or wrapped value. |
| A serialized payload is read as a different value | One string representation per instant, date and decimal; parsing is exact and refuses what it cannot represent. |
| The calendar differs between machines | Europe/Berlin is compiled in; the host's time-zone database and the clock are never read. |
| A dependency is compromised | Few runtime dependencies, each justified in `Cargo.toml`; `cargo deny` checks advisories, licences and sources in CI. |

What a caller supplies — the device facts, the agreement's key, the
Netzbetreiber's parameters — is trusted as given. Validate it at your boundary.
