//! Restore sharing evidence written by the settlement API.

use super::{
    ShareRounding, SharingAllocation, SharingBalance, SharingError, SharingQuarter, window_totals,
};
use crate::{DayBoundary, MeloId, Resolution, decimal::exact};
use rust_decimal::Decimal;
#[cfg(feature = "serde")]
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(feature = "serde")]
#[derive(Deserialize)]
pub(super) struct RawAllocation {
    plant_order: Vec<MeloId>,
    rounding: ShareRounding,
    rows: Vec<SharingQuarter>,
    totals: SharingBalance,
}

#[cfg(feature = "serde")]
impl TryFrom<RawAllocation> for SharingAllocation {
    type Error = String;

    fn try_from(raw: RawAllocation) -> Result<Self, Self::Error> {
        let allocation = Self::from_rows(raw.plant_order, raw.rounding, raw.rows)
            .map_err(|error| error.to_string())?;
        if allocation.totals != raw.totals {
            return Err("archived totals disagree with the quarters".into());
        }
        Ok(allocation)
    }
}

impl SharingAllocation {
    /// Restore the results for one agreement window and sum every balance.
    ///
    /// Supply plants in contractual priority order and quarters in time order.
    /// This checks the recorded credits against the remaining demand after
    /// each plant. To reproduce the offers under the contracted key, run
    /// [`allocate`](super::allocate) with the original agreement and inputs.
    ///
    /// # Errors
    ///
    /// Returns [`SharingError`] for a missing or repeated plant, an empty
    /// window, incomplete or non-billable quarters, inconsistent rosters or
    /// balances, or a total outside the exact decimal range.
    pub fn from_rows(
        plant_order: Vec<MeloId>,
        rounding: ShareRounding,
        rows: Vec<SharingQuarter>,
    ) -> Result<Self, SharingError> {
        let first = rows.first().ok_or(SharingError::NoQuarters)?;
        if plant_order.is_empty() {
            return Err(SharingError::NoPlants);
        }
        let mut plants = BTreeSet::new();
        for &plant in &plant_order {
            if !plants.insert(plant) {
                return Err(SharingError::DuplicatePlant(plant));
            }
        }
        let mut at = first.from;
        for row in &rows {
            let invalid = |reason| SharingError::InvalidQuarter { at, reason };
            if row.from != at
                || DayBoundary::Strom
                    .bucket(at, Resolution::QUARTER_HOUR)
                    .is_none_or(|q| q.range() != (at, row.to))
            {
                return Err(invalid(format!(
                    "expected a complete electricity quarter, found [{}, {})",
                    row.from, row.to
                )));
            }
            if !row.quality.is_billable() {
                return Err(invalid(format!("non-billable quality {}", row.quality)));
            }
            let balance = &row.balance;
            if balance.plants.keys().ne(plants.iter())
                || balance.members.keys().ne(first.balance.members.keys())
            {
                return Err(invalid("invalid plant or member roster".into()));
            }
            for (id, plant) in &balance.plants {
                if plant.credits.is_empty()
                    || plant
                        .credits
                        .keys()
                        .ne(first.balance.plants[id].credits.keys())
                {
                    return Err(invalid(format!("invalid credit roster for plant {id}")));
                }
            }
            check_balance(balance, &plant_order).map_err(invalid)?;
            at = row.to;
        }
        let totals = window_totals(&rows)?;
        Ok(Self {
            plant_order,
            rounding,
            rows,
            totals,
        })
    }
}

fn check_balance(balance: &SharingBalance, order: &[MeloId]) -> Result<(), String> {
    let mut remaining = BTreeMap::new();
    for id in order {
        let plant = &balance.plants[id];
        for (&member, &credit) in &plant.credits {
            let demand = balance
                .members
                .get(&member)
                .ok_or_else(|| format!("plant {id} credits member {member} outside the roster"))?
                .demand;
            let open = remaining.entry(member).or_insert(demand);
            if credit < Decimal::ZERO || credit > *open {
                return Err(format!(
                    "invalid plant-to-member credit from {id} to {member}"
                ));
            }
            *open = exact::sum(&[*open, -credit]).ok_or_else(|| {
                format!("unrepresentable remaining demand for member {member} after plant {id}")
            })?;
        }
        if plant.pool != plant.generation.max(Decimal::ZERO)
            || plant.residual < Decimal::ZERO
            || exact::sum(&plant.credits.values().copied().collect::<Vec<_>>())
                != Some(plant.allocated)
            || exact::sum(&[plant.allocated, plant.residual]) != Some(plant.pool)
        {
            return Err(format!("invalid plant balance for {id}"));
        }
    }
    for (id, member) in &balance.members {
        let open = remaining
            .get(id)
            .ok_or_else(|| format!("member {id} has no plant agreement"))?;
        if member.demand != member.consumption.max(Decimal::ZERO)
            || *open != member.supplementary_supply
            || exact::sum(&[member.allocated, *open]) != Some(member.demand)
        {
            return Err(format!("invalid member balance for {id}"));
        }
    }
    if super::plant_sums(&balance.plants)
        != Some((balance.pool, balance.allocated, balance.residual))
    {
        return Err("invalid community balance".into());
    }
    Ok(())
}
