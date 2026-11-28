+++
title = "German energy metering for Rust"
description = "Validate meter profiles, allocate community generation and calculate billing quantities on the German market calendar."
template = "index.html"
+++

```rust
use metering::prelude::*;
use time::{Duration, macros::date};

// This autumn Liefertag spans 100 quarters.
let day = DayBoundary::Strom.day(date!(2026 - 10 - 25)).unwrap();
let slots = (0..i64::from(day.count(Resolution::QUARTER_HOUR).unwrap()))
    .map(|i| MeterInterval::quarter_hour(day.start() + Duration::minutes(15 * i), dec!(0.25), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();

let period = aggregate(&series, day).unwrap();
assert_eq!(period.arbeitsmenge, dec!(25));            // exact Decimal kWh
assert_eq!(period.spitzenleistung_kw, Some(dec!(1)));  // kW, from kWh × 3600 ÷ s
assert_eq!(period.coverage.pct(), Some(dec!(100)));    // against the declared day
```
