+++
title = "Status"
description = "What metering proves about its quantities, how each claim is checked, and what it does not prove."
weight = 17
[extra]
group = "Reference"
seo_title = "What metering's tests prove"
+++

metering is released before 1.0: every minor version may break the API and the
wire format, and the [changelog](https://github.com/hupe1980/metering/blob/main/CHANGELOG.md)
names each break.

## Proven, and how

| Claim | Checked by |
|---|---|
| Every quantity is exact: no float in the arithmetic, every rounding named and done once | Property tests over generated input; a source scan that refuses a bare rounding call and every float crossing except the SigLinDe sigmoid |
| Conservation: a split reconstructs its total, an allocation credits plus residual equals the pool | Property tests for every allocator, in every quarter and over the window |
| A day is 23, 24 or 25 hours, and the gas day starts at 06:00 | Calendar tests on the 23- and 25-hour days; a property test over generated days for the 06:00 cut |
| The crate reproduces the numbers its sources print | Worked-example tests from the BDEW, BNetzA, DVGW, EDI@Energy and VDE FNN documents |
| Every German passage presented as the source's wording is the source's wording | A quote harness matches each passage against the published PDF, character for character; a label inside a figure, which text extraction cannot read, is the one exception |
| Every rule cites its clause, and the codes are the market's code lists | Source scans and the coded-enum contract test |
| A test fails when the code it guards is wrong | Mutation testing on every pull request |
| Energy sharing agrees with a second program | The shared § 42c test months: metering matches totals computed independently, with exact fractions, to the last decimal place |
| The library is pure: no clock, no file system, no network, no `unsafe` | Clippy's disallowed-method lint on the library and `forbid(unsafe_code)` |
| Every snippet in the API docs, the README and this site compiles and runs | Doc tests |

## Not proven

- **Fitness for a purpose.** The crate states the method; the operator decides
  whether it is fit for the intended use (MessEV § 25 Nr. 7).
- **The caller's data and tables.** SLP tables, gas coefficients and every
  paywalled threshold are inputs. The crate checks their shape, not their
  values. A wrong device, ratio or clock is invisible to it.
- **The validation presets.** No source states the zero-run length, the stale
  window or the outlier thresholds. They are documented choices, not calibrated
  against measured data. The Strom substitution follows the VDE FNN chains; where
  they are silent, or an example contradicts the text, the crate's readings
  are listed in the API docs and the guide. Use
  `vee::substitute::backtest` to measure a policy on your own data.
- **What the statutes leave open.** Where a source stops, the crate asks for a
  parameter or reports the case unjudged, for example whether the two HeizkostenV
  § 12 reductions add up.
- **Drafts.** A consultation or working draft is recorded, not implemented,
  until it is adopted.
