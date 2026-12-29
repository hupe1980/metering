+++
title = "Eichfrist"
description = "Until when a German meter's values may be billed: the Eichfrist per device kind under MessEV §§ 34, 35 and Anlage 7, extensions and § 38 MessEG."
weight = 7
[extra]
group = "Tasks"
seo_title = "Eichfrist of electricity, gas and heat meters in Rust"
+++

A value from a device past its Eichfrist may not be billed (MessEG § 37 Abs. 1).
`vee::eichfrist` computes the span from the device kind and the start.

## What you pass

| Input | Rule |
|---|---|
| `Messgeraet` — the MessEV Anlage 7 kind, coded by Ordnungsnummer (`"6.3"`); `name()` lists every kind and flow bound of the row | its period: 8 years for an electronic meter, 5 for a gas meter, none for an SMGW |
| `Eichfrist` — `Jahre`, `Monate`, `Unbefristet` | for a kind Anlage 7 does not list: `Eichfrist::STANDARD`, two years (§ 34 Abs. 1) |
| `Fristbeginn` | the Eichung day, the placing on the market, the marking year, or a re-verification |
| `with_extension(last_day)` | MessEV § 35: the authority extended the lot's Eichfrist to this day; call again for a follow-up extension |
| `ended_early(at)` | MessEG § 37 Abs. 2: the instant the device lost its Eichfrist |
| `with_application(applied, checked)` | MessEG § 38: applied for ten weeks before the end, covered until the check; of several recorded checks the earliest counts |

## When the period ends

A period of a year or more ends on 31 December, a shorter one at the month's
end (MessEV § 34 Abs. 2 and 3). A late re-verification counts from the old
end; it restarts on the day of Eichung only after more than a year of disuse.
The marking year fixes a year, not a day: with a period in months that is not
whole years it is refused (`MarkingYearAmbiguous`), and you pass the day.

## Why it ends that day

The span says why. `start()` gives a `Beginn`: the `event_day` the period runs
from (not itself counted, § 187 Abs. 1 BGB) and its `rule`; `end_rule()` the
`Endregel`. Each rule has a German `name()` and a `citation()`
("MessEV § 34 Abs. 1 Satz 3", always spelled „Satz"). `latest_application_day()`
is the last day an application for Eichung is timely, `application_timely()` the
outcome of the one you recorded. Whether a lot is extended is the authority's
decision on a sample; record the extension before an application, because it
moves the § 38 deadline.

```rust
use metering::prelude::*;
use metering::vee::eichfrist::{Endregel, Fristbeginn, Gueltigkeit, Messgeraet};

// An electronic meter marked 2026, re-verified late on 15 March 2035.
let g = Gueltigkeit::new(
    Messgeraet::ElektronischerZaehler,
    Fristbeginn::Nacheichung {
        eichung: date(2035, 3, 15),
        bisheriges_ende: date(2034, 12, 31),
        ungenutzt: false,
    },
)?;
assert_eq!(g.last_day(), Some(date(2042, 12, 31))); // not 2043
let start = g.start().unwrap();
assert_eq!(start.event_day, date(2034, 12, 31)); // the old last day
assert_eq!(start.rule.citation(), "MessEV § 34 Abs. 1 Satz 3");

// Coverage is judged at Berlin midnight: the last quarter-hour of 2042 is in.
let slot = DayBoundary::Strom.day(date(2042, 12, 31)).unwrap().end();
assert!(g.covers_interval(slot - SignedDuration::from_mins(15), slot));
assert!(!g.covers(slot));

// The authority extends the lot to 2047 (MessEV § 35); a follow-up is another call.
let g = g.with_extension(date(2047, 12, 31))?;
assert!(g.covers(slot));
assert_eq!(g.end_rule(), Some(Endregel::Verlaengerung));
# Ok::<(), Box<dyn std::error::Error>>(())
```

A Heizkostenverteiler has no Eichfrist (`ObisCode::is_heat_cost_allocator`).
