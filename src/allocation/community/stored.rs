//! Restore settlement evidence from its wire representation.

use super::{Allocation, AllocationRow, Share, ShareRounding, Totals, arithmetic};
use crate::{DayBoundary, MeloId, QualityFlag, Resolution};
use jiff::Timestamp;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Deserialize)]
pub(super) struct RawShare {
    participant: MeloId,
    #[serde(with = "crate::wire::decimal")]
    consumption: Decimal,
    #[serde(with = "crate::wire::decimal")]
    share: Decimal,
    #[serde(with = "crate::wire::decimal")]
    allocated: Decimal,
}

impl TryFrom<RawShare> for Share {
    type Error = String;

    fn try_from(raw: RawShare) -> Result<Self, Self::Error> {
        let cap = raw.consumption.max(Decimal::ZERO);
        // Cascading can credit more than the first offer after redistribution.
        if raw.share < Decimal::ZERO
            || raw.allocated < cap.min(raw.share)
            || raw.allocated > cap
            || arithmetic::check_net_draw(cap, raw.allocated).is_none()
        {
            return Err(format!("invalid credit for {}", raw.participant));
        }
        Ok(Self {
            participant: raw.participant,
            consumption: raw.consumption,
            share: raw.share,
            allocated: raw.allocated,
        })
    }
}

#[derive(Deserialize)]
pub(super) struct RawRow {
    #[serde(with = "crate::wire::rfc3339")]
    from: Timestamp,
    #[serde(with = "crate::wire::rfc3339")]
    to: Timestamp,
    #[serde(with = "crate::wire::decimal")]
    generation: Decimal,
    shares: Vec<Share>,
    #[serde(with = "crate::wire::decimal")]
    residual: Decimal,
    quality: QualityFlag,
}

impl TryFrom<RawRow> for AllocationRow {
    type Error = String;

    fn try_from(raw: RawRow) -> Result<Self, Self::Error> {
        let at = raw.from;
        let quarter = DayBoundary::Strom.bucket(at, Resolution::QUARTER_HOUR);
        if quarter.is_none_or(|q| q.range() != (at, raw.to)) {
            return Err(format!("expected a complete electricity quarter at {at}"));
        }
        if !raw.quality.is_billable() {
            return Err(format!("non-billable quality at {at}"));
        }
        let mut roster = BTreeSet::new();
        if raw.shares.iter().any(|s| !roster.insert(s.participant)) {
            return Err(format!("duplicate participant at {at}"));
        }
        let pool = raw.generation.max(Decimal::ZERO);
        let credits: Vec<_> = raw.shares.iter().map(|s| s.allocated).collect();
        if arithmetic::residual(pool, &credits) != Some(raw.residual) {
            return Err(format!("the credits and residual do not balance at {at}"));
        }
        if !arithmetic::offers_fit(pool, &raw.shares) {
            return Err(format!("the nominal shares exceed generation at {at}"));
        }
        Ok(Self {
            from: at,
            to: raw.to,
            generation: raw.generation,
            shares: raw.shares,
            residual: raw.residual,
            quality: raw.quality,
        })
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct RawAllocation {
    #[serde(with = "crate::wire::rfc3339")]
    from: Timestamp,
    #[serde(with = "crate::wire::rfc3339")]
    to: Timestamp,
    rounding: ShareRounding,
    rows: Vec<AllocationRow>,
}

impl From<Allocation> for RawAllocation {
    fn from(a: Allocation) -> Self {
        Self {
            from: a.window.0,
            to: a.window.1,
            rounding: a.rounding,
            rows: a.rows,
        }
    }
}

impl TryFrom<RawAllocation> for Allocation {
    type Error = String;

    fn try_from(raw: RawAllocation) -> Result<Self, Self::Error> {
        let mut at = raw.from;
        let Some(first) = raw.rows.first() else {
            return Err("the allocation has no quarters".into());
        };
        for row in &raw.rows {
            if row.from != at {
                return Err(format!("expected the next quarter at {at}"));
            }
            if row
                .shares
                .iter()
                .map(|s| s.participant)
                .ne(first.shares.iter().map(|s| s.participant))
            {
                return Err(format!("the roster changed at {at}"));
            }
            at = row.to;
        }
        if at != raw.to {
            return Err(format!(
                "the rows do not cover the window [{}, {})",
                raw.from, raw.to
            ));
        }
        let totals = Totals::of(&raw.rows).map_err(|e| e.to_string())?;
        Ok(Self {
            window: (raw.from, raw.to),
            rounding: raw.rounding,
            rows: raw.rows,
            totals,
        })
    }
}
