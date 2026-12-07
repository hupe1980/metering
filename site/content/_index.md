+++
title = "German energy metering for Rust"
description = "Validate meter profiles, allocate community generation, calculate billing quantities and check a meter's Eichfrist on the German market calendar."
template = "index.html"
+++

```rust
use metering::prelude::*;

// This autumn Liefertag spans 100 quarters.
let day = DayBoundary::Strom.day(date(2026, 10, 25)).unwrap();
let slots = day
    .intervals(Resolution::QUARTER_HOUR)
    .map(|slot| MeterInterval::quarter_hour(slot.start(), dec!(0.25), QualityFlag::Measured))
    .collect::<Result<Vec<_>, _>>()
    .unwrap();
let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots).unwrap();

let period = aggregate(&series, day).unwrap();
assert_eq!(period.arbeitsmenge, dec!(25));            // exact Decimal kWh
assert_eq!(period.spitzenleistung_kw, Some(dec!(1)));  // kW, from kWh × 3600 ÷ s
assert_eq!(period.coverage.pct(), Some(dec!(100)));    // against the declared day
```
