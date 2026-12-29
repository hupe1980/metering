//! Quarter-hour settlement of several plant-specific sharing agreements.

use std::collections::{BTreeMap, BTreeSet};

use jiff::{
    Timestamp,
    civil::{Date, date},
};
use rust_decimal::Decimal;
#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

#[path = "stored.rs"]
mod stored;

use crate::allocation::community::arithmetic::residual;
use crate::allocation::community::{
    AllocationError, AllocationKey, AllocationSource, ShareRounding, check_key, checked_profiles,
    divide,
};
use crate::{MeloId, QualityFlag, Series, decimal::exact};

/// Relationship of a plant's DSO balancing area to the point of consumption.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaRelation {
    /// The same DSO balancing area.
    Same,
    /// Directly adjacent DSO and the same control area (Regelzone).
    DirectlyAdjacentSameControlArea,
    /// Any other relationship.
    Other,
}

impl AreaRelation {
    /// Whether § 42c Abs. 4 EnWG obliges the DSO to enable sharing on this
    /// German civil date. A contractual service may have a wider reach.
    #[must_use]
    pub fn sharing_required_on(self, day: Date) -> bool {
        match self {
            Self::Same => day >= date(2026, 6, 1),
            Self::DirectlyAdjacentSameControlArea => day >= date(2028, 6, 1),
            Self::Other => false,
        }
    }
}

/// One plant and the members entitled to its generation for the entire window.
/// A member may appear in several plants' agreements.
#[derive(Debug, Clone, Copy)]
pub struct Plant<'a> {
    /// Generation Messlokation.
    pub id: MeloId,
    /// Generation supplied for sharing, measured in kWh.
    pub generation: &'a Series,
    /// Consumption Messlokationen in this agreement.
    pub members: &'a [MeloId],
    /// The agreed distribution of this plant's generation (§ 42c Abs. 3 Nr. 2 EnWG).
    pub key: &'a AllocationKey,
}

/// A plant's output and the credit to each of its members, in kWh.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct PlantBalance {
    /// Signed metered generation.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub generation: Decimal,
    /// Generation available for sharing, clamped to zero in each quarter.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub pool: Decimal,
    /// Total credited to this plant's members.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub allocated: Decimal,
    /// Generation this plant's members did not take.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub residual: Decimal,
    /// This plant's credited energy by member.
    #[cfg_attr(
        feature = "serde",
        serde(
            serialize_with = "crate::wire::decimal_map::serialize",
            deserialize_with = "crate::wire::decimal_map::deserialize"
        )
    )]
    pub credits: BTreeMap<MeloId, Decimal>,
}

/// One member's consumption balance in kWh, across every contracted plant.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct MemberBalance {
    /// Signed metered import, before the per-quarter clamp.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub consumption: Decimal,
    /// Import available to settle, clamped to zero in each quarter.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub demand: Decimal,
    /// Energy credited across all the member's plant agreements.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub allocated: Decimal,
    /// Remaining demand to be met by the member's supplier (§ 42c Abs. 6 EnWG).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub supplementary_supply: Decimal,
}

/// Community, plant and member balances for one quarter or the whole window.
/// Each plant and the community satisfy `allocated + residual == pool`.
/// Each member satisfies `allocated + supplementary_supply == demand`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct SharingBalance {
    /// Sum of the plants' individually clamped pools (kWh).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub pool: Decimal,
    /// Energy credited (kWh).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub allocated: Decimal,
    /// Uncredited generation (kWh).
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub residual: Decimal,
    /// Generation, credits and surplus by plant.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::wire::unique_map"))]
    pub plants: BTreeMap<MeloId, PlantBalance>,
    /// Credits and supplementary supply by member.
    #[cfg_attr(feature = "serde", serde(deserialize_with = "crate::wire::unique_map"))]
    pub members: BTreeMap<MeloId, MemberBalance>,
}

/// The balance for a half-open quarter and the worst quality of its inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct SharingQuarter {
    /// Inclusive start.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub from: Timestamp,
    /// Exclusive end.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub to: Timestamp,
    /// Worst quality among all metered inputs for this quarter.
    pub quality: QualityFlag,
    /// Settlement in kWh.
    pub balance: SharingBalance,
}

/// An allocation in the contractual plant order with exact window totals.
///
/// With `serde`, deserialization checks quarter coverage, rosters and credit
/// balances, and verifies the archived totals against sums of the rows.
/// Reproducing the calculation requires the immutable agreement revision and
/// the original metered inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(try_from = "stored::RawAllocation"))]
pub struct SharingAllocation {
    plant_order: Vec<MeloId>,
    rounding: ShareRounding,
    rows: Vec<SharingQuarter>,
    totals: SharingBalance,
}

impl SharingAllocation {
    /// Half-open window the evidence covers.
    #[must_use]
    pub fn window(&self) -> (Timestamp, Timestamp) {
        (self.rows[0].from, self.rows[self.rows.len() - 1].to)
    }

    /// Plants in contractual settlement order.
    #[must_use]
    pub fn plant_order(&self) -> &[MeloId] {
        &self.plant_order
    }

    /// The selected truncation policy.
    #[must_use]
    pub const fn rounding(&self) -> ShareRounding {
        self.rounding
    }

    /// Quarter-hour results in time order.
    #[must_use]
    pub fn rows(&self) -> &[SharingQuarter] {
        &self.rows
    }

    /// Exact sums of every quarter, including each plant-to-member credit.
    #[must_use]
    pub const fn totals(&self) -> &SharingBalance {
        &self.totals
    }
}

/// An invalid agreement, incomplete evidence or unrepresentable result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SharingError {
    /// A restored allocation needs at least one complete quarter.
    #[error("the allocation has no quarters")]
    NoQuarters,
    /// The restored quarter fails a coverage, roster or balance check.
    #[error("{reason} at {at}")]
    InvalidQuarter {
        /// Expected quarter start.
        at: Timestamp,
        /// Failed check, with the affected meter when applicable.
        reason: String,
    },
    /// Sharing needs at least one generation profile.
    #[error("supply at least one plant")]
    NoPlants,
    /// A plant appeared twice in the agreed order.
    #[error("plant {0} appears more than once")]
    DuplicatePlant(MeloId),
    /// The plant has no agreement with any member.
    #[error("plant {0} has no members")]
    NoMembers(MeloId),
    /// The plant's roster refers to a member with no supplied series.
    #[error("plant {plant} names unknown member {member}")]
    UnknownMember {
        /// Generation MeLo.
        plant: MeloId,
        /// Missing consumption MeLo.
        member: MeloId,
    },
    /// A supplied member has no plant agreement.
    #[error("member {0} has no plant agreement")]
    NoAgreement(MeloId),
    /// A roster or distribution key for a particular plant is invalid.
    #[error("plant {plant}: {source}")]
    InvalidKey {
        /// Plant with the invalid agreement.
        plant: MeloId,
        /// Roster or key error.
        #[source]
        source: AllocationError,
    },
    /// A plant, member or community balance does not fit exactly in a quarter.
    #[error("the balance of {meter} cannot be represented at {at}")]
    Overflow {
        /// Meter or community responsible.
        meter: AllocationSource,
        /// Quarter start.
        at: Timestamp,
    },
    /// Settlement refusal with its meter, interval or total as applicable.
    #[error(transparent)]
    Allocation(#[from] AllocationError),
}

/// Settle agreements in the order the parties chose. Each plant can credit
/// only the demand still open after the preceding plants in the same quarter.
/// For a proportional key, this open demand also provides the weights.
///
/// Pass generation and imports bound to their named MeLos and directions.
/// A bidirectional MeLo may supply one export profile as a plant and a
/// separate import profile as a member. IDs are unique within each role.
/// When a series carries an OBIS channel, settlement checks its direction
/// and active-energy unit. The caller binds any unlabelled projection.
/// The caller establishes the agreements, geography, suppliers and order for
/// this window. [§ 42c Abs. 3 EnWG](https://www.gesetze-im-internet.de/enwg_2005/__42c.html)
/// leaves the key to the contract. BNetzA's [Mitteilung 73](https://www.bundesnetzagentur.de/1111070)
/// describes the service-provider model with several generating MaLos.
///
/// # Errors
///
/// Refuses duplicate or unknown identities, empty agreements, invalid keys,
/// the earliest unusable source quarter, and any unrepresentable balance.
pub fn allocate(
    window: (Timestamp, Timestamp),
    plants: &[Plant<'_>],
    participants: &[(MeloId, &Series)],
    rounding: ShareRounding,
) -> Result<SharingAllocation, SharingError> {
    if plants.is_empty() {
        return Err(SharingError::NoPlants);
    }
    let mut member_positions = BTreeMap::new();
    for (index, &(participant, _)) in participants.iter().enumerate() {
        if member_positions.insert(participant, index).is_some() {
            return Err(AllocationError::DuplicateParticipant { participant }.into());
        }
    }
    let mut plant_ids = BTreeSet::new();
    let mut assigned = BTreeSet::new();
    let mut rosters = Vec::with_capacity(plants.len());
    for plant in plants {
        if !plant_ids.insert(plant.id) {
            return Err(SharingError::DuplicatePlant(plant.id));
        }
        if plant.members.is_empty() {
            return Err(SharingError::NoMembers(plant.id));
        }
        check_key(plant.members, plant.key).map_err(|source| SharingError::InvalidKey {
            plant: plant.id,
            source,
        })?;
        let mut positions = Vec::with_capacity(plant.members.len());
        for member in plant.members {
            positions.push(
                *member_positions
                    .get(member)
                    .ok_or(SharingError::UnknownMember {
                        plant: plant.id,
                        member: *member,
                    })?,
            );
            assigned.insert(*member);
        }
        rosters.push(positions);
    }
    if let Some(id) = member_positions.keys().find(|id| !assigned.contains(id)) {
        return Err(SharingError::NoAgreement(*id));
    }

    let sources = plants
        .iter()
        .map(|p| (AllocationSource::NamedPlant(p.id), p.generation))
        .chain(
            participants
                .iter()
                .map(|&(id, series)| (AllocationSource::Participant(id), series)),
        );
    let profiles = checked_profiles(window, sources)?;
    let (generation, imports) = profiles.split_at(plants.len());
    let mut rows = Vec::with_capacity(generation[0].len());
    for (i, first) in generation[0].iter().enumerate() {
        let overflow = |meter| SharingError::Overflow {
            meter,
            at: first.from(),
        };
        let demand: Vec<_> = imports
            .iter()
            .map(|slots| slots[i].value().max(Decimal::ZERO))
            .collect();
        let mut remaining = demand.clone();
        let mut balances = BTreeMap::new();
        for ((plant, positions), slots) in plants.iter().zip(&rosters).zip(generation) {
            let metered = slots[i].value();
            let pool = metered.max(Decimal::ZERO);
            let caps: Vec<_> = positions.iter().map(|&index| remaining[index]).collect();
            let plant_overflow = || overflow(AllocationSource::NamedPlant(plant.id));
            let (_, credits) = divide(pool, plant.members, &caps, plant.key, rounding)
                .ok_or_else(plant_overflow)?;
            let residual = residual(pool, &credits).ok_or_else(plant_overflow)?;
            for (&index, &credit) in positions.iter().zip(&credits) {
                // divide() verified the exact representability of each net draw.
                remaining[index] -= credit;
            }
            balances.insert(
                plant.id,
                PlantBalance {
                    generation: metered,
                    pool,
                    allocated: pool - residual,
                    residual,
                    credits: plant.members.iter().copied().zip(credits).collect(),
                },
            );
        }
        let mut members = BTreeMap::new();
        for (index, &(member, _)) in participants.iter().enumerate() {
            let demand = demand[index];
            let supplementary_supply = remaining[index];
            let allocated = exact::sum(&[demand, -supplementary_supply])
                .ok_or_else(|| overflow(AllocationSource::Participant(member)))?;
            members.insert(
                member,
                MemberBalance {
                    consumption: imports[index][i].value(),
                    demand,
                    allocated,
                    supplementary_supply,
                },
            );
        }
        let balance = community_balance(balances, members)
            .ok_or_else(|| overflow(AllocationSource::Community))?;
        rows.push(SharingQuarter {
            from: first.from(),
            to: first.to(),
            quality: profiles
                .iter()
                .fold(first.quality(), |q, slots| q.worse_of(slots[i].quality())),
            balance,
        });
    }
    let totals = window_totals(&rows)?;
    Ok(SharingAllocation {
        plant_order: plants.iter().map(|p| p.id).collect(),
        rounding,
        rows,
        totals,
    })
}

fn community_balance(
    plants: BTreeMap<MeloId, PlantBalance>,
    members: BTreeMap<MeloId, MemberBalance>,
) -> Option<SharingBalance> {
    let (pool, allocated, residual) = plant_sums(&plants)?;
    Some(SharingBalance {
        pool,
        allocated,
        residual,
        plants,
        members,
    })
}

fn plant_sums(plants: &BTreeMap<MeloId, PlantBalance>) -> Option<(Decimal, Decimal, Decimal)> {
    let column =
        |f: fn(&PlantBalance) -> Decimal| exact::sum(&plants.values().map(f).collect::<Vec<_>>());
    Some((
        column(|p| p.pool)?,
        column(|p| p.allocated)?,
        column(|p| p.residual)?,
    ))
}

/// The sum of every column over the rows. All rows hold the same plants, the
/// same credits per plant and the same members, so the columns run in key order.
fn window_totals(rows: &[SharingQuarter]) -> Result<SharingBalance, AllocationError> {
    let first = &rows[0].balance;
    let mut plants: Vec<([exact::Sum; 4], Vec<exact::Sum>)> = first
        .plants
        .values()
        .map(|p| {
            (
                Default::default(),
                vec![exact::Sum::default(); p.credits.len()],
            )
        })
        .collect();
    let mut members: Vec<[exact::Sum; 4]> = vec![Default::default(); first.members.len()];
    let add = |sums: &mut [exact::Sum; 4], values: [Decimal; 4]| {
        for (sum, value) in sums.iter_mut().zip(values) {
            sum.add(value);
        }
    };
    for row in rows {
        for ((columns, credits), p) in plants.iter_mut().zip(row.balance.plants.values()) {
            add(columns, [p.generation, p.pool, p.allocated, p.residual]);
            for (sum, credit) in credits.iter_mut().zip(p.credits.values()) {
                sum.add(*credit);
            }
        }
        for (columns, m) in members.iter_mut().zip(row.balance.members.values()) {
            add(
                columns,
                [m.consumption, m.demand, m.allocated, m.supplementary_supply],
            );
        }
    }
    let total = |sum: exact::Sum, meter| sum.get().ok_or(AllocationError::TotalOverflow { meter });
    let plants = first
        .plants
        .iter()
        .zip(plants)
        .map(
            |((&id, plant), ([generation, pool, allocated, residual], credits))| {
                let total = |sum| total(sum, AllocationSource::NamedPlant(id));
                Ok((
                    id,
                    PlantBalance {
                        generation: total(generation)?,
                        pool: total(pool)?,
                        allocated: total(allocated)?,
                        residual: total(residual)?,
                        credits: plant
                            .credits
                            .keys()
                            .zip(credits)
                            .map(|(&member, sum)| Ok((member, total(sum)?)))
                            .collect::<Result<_, AllocationError>>()?,
                    },
                ))
            },
        )
        .collect::<Result<_, AllocationError>>()?;
    let members = first
        .members
        .keys()
        .zip(members)
        .map(|(&id, [consumption, demand, allocated, supply])| {
            let total = |sum| total(sum, AllocationSource::Participant(id));
            Ok((
                id,
                MemberBalance {
                    consumption: total(consumption)?,
                    demand: total(demand)?,
                    allocated: total(allocated)?,
                    supplementary_supply: total(supply)?,
                },
            ))
        })
        .collect::<Result<_, AllocationError>>()?;
    community_balance(plants, members).ok_or(AllocationError::TotalOverflow {
        meter: AllocationSource::Community,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::allocation::formula::SplitFactor;
    use crate::series::QuarterError;
    use crate::{DayBoundary, MeterInterval, Resolution, dec};
    use jiff::SignedDuration;
    use proptest::prelude::*;

    fn melo(n: u32) -> MeloId {
        format!("DE0001234567890000000000000{n:06}")
            .parse()
            .unwrap()
    }

    fn instant() -> Timestamp {
        "2026-10-25T00:45Z".parse().unwrap()
    }

    // The second quarter falls after the Berlin autumn clock change.
    fn quarters(values: &[Decimal]) -> Series {
        let intervals = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                MeterInterval::quarter_hour(
                    instant() + SignedDuration::from_mins(15 * i as i64),
                    *v,
                    QualityFlag::Measured,
                )
                .unwrap()
            })
            .collect();
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, intervals).unwrap()
    }

    fn labelled(values: &[Decimal], channel: crate::ObisCode) -> Series {
        let intervals = quarters(values)
            .as_slice()
            .iter()
            .cloned()
            .map(|iv| iv.with_obis(channel))
            .collect();
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, intervals).unwrap()
    }

    #[test]
    fn overlapping_plants_conserve_each_quarter_and_window() {
        let (p, q, a, b) = (melo(9), melo(8), melo(1), melo(2));
        let g1 = quarters(&[dec!(9), dec!(-1), dec!(0)]);
        let g2 = quarters(&[dec!(7), dec!(8), dec!(4)]);
        let a_import = quarters(&[dec!(8), dec!(6), dec!(-2)]);
        let b_import = quarters(&[dec!(4), dec!(8), dec!(0)]);
        let members = [(a, &a_import), (b, &b_import)];
        let fixed = AllocationKey::Constant {
            fractions: [(a, SplitFactor::new(Decimal::ONE).unwrap())].into(),
        };
        let plants = [
            Plant {
                id: p,
                generation: &g1,
                members: &[a],
                key: &fixed,
            },
            Plant {
                id: q,
                generation: &g2,
                members: &[a, b],
                key: &AllocationKey::Proportional,
            },
        ];
        let out = allocate(
            g1.span().unwrap(),
            &plants,
            &members,
            ShareRounding::Quantity,
        )
        .unwrap();
        assert_eq!(out.plant_order(), &[p, q]);
        assert_eq!(out.rounding(), ShareRounding::Quantity);
        assert_eq!(out.window(), g1.span().unwrap());
        let first = &out.rows()[0].balance;
        assert_eq!(
            (first.pool, first.allocated, first.residual),
            (dec!(16), dec!(12), dec!(4))
        );
        assert_eq!(first.plants[&p].credits[&a], dec!(8));
        assert_eq!(first.plants[&q].credits[&a], dec!(0));
        assert_eq!(first.plants[&q].credits[&b], dec!(4));
        let second = &out.rows()[1].balance;
        assert_eq!(second.plants[&p].generation, dec!(-1));
        assert_eq!(
            (second.pool, second.allocated, second.residual),
            (dec!(8), dec!(7.999999), dec!(0.000001))
        );
        assert_eq!(second.members[&a].supplementary_supply, dec!(2.571429));
        let total = out.totals();
        assert_eq!(total.members[&a].consumption, dec!(12));
        assert_eq!(total.members[&a].demand, dec!(14));
        assert_eq!(
            (total.pool, total.allocated, total.residual),
            (dec!(28), dec!(19.999999), dec!(8.000001))
        );
        assert_eq!(total.plants[&p].generation, dec!(8));
        for bal in out.rows().iter().map(|r| &r.balance).chain([total]) {
            assert_eq!(bal.pool, bal.allocated + bal.residual);
            for plant in bal.plants.values() {
                assert_eq!(plant.pool, plant.allocated + plant.residual);
                assert_eq!(plant.allocated, plant.credits.values().sum());
            }
            for member in bal.members.values() {
                assert_eq!(
                    member.demand,
                    member.allocated + member.supplementary_supply
                );
            }
        }
        let reversed = [plants[1], plants[0]];
        let out = allocate(
            g1.span().unwrap(),
            &reversed,
            &members,
            ShareRounding::Quantity,
        )
        .unwrap();
        assert_eq!(out.rows()[0].balance.plants[&q].credits[&a], dec!(4.666666));
        assert_eq!(out.rows()[0].balance.plants[&p].credits[&a], dec!(3.333334));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn archived_sharing_checks_rows_and_rebuilds_window_totals() {
        use serde_json::{Value, json};

        let (p, q, a, b) = (melo(9), melo(8), melo(1), melo(2));
        let profile = quarters(&[dec!(2.5), dec!(-1)]);
        let plant = Plant {
            id: p,
            generation: &profile,
            members: &[a, b],
            key: &AllocationKey::EqualShares,
        };
        let out = allocate(
            profile.span().unwrap(),
            &[
                plant,
                Plant {
                    id: q,
                    members: &[a],
                    ..plant
                },
            ],
            &[(a, &profile), (b, &profile)],
            ShareRounding::Fraction,
        )
        .unwrap();
        let archive = serde_json::to_value(&out).unwrap();
        assert_eq!(
            serde_json::from_value::<SharingAllocation>(archive.clone()).unwrap(),
            out
        );
        let bytes = postcard::to_stdvec(&out).unwrap();
        assert_eq!(
            postcard::from_bytes::<SharingAllocation>(&bytes).unwrap(),
            out
        );

        let rejects = |path: &str, replacement: Value, reason: &str| {
            let mut damaged = archive.clone();
            *damaged.pointer_mut(path).unwrap() = replacement;
            let error = serde_json::from_value::<SharingAllocation>(damaged).unwrap_err();
            assert!(error.to_string().contains(reason), "{path}: {error}");
        };
        rejects("/rows", json!([]), "no quarters");
        rejects("/plant_order", json!([]), "at least one plant");
        rejects(
            "/rows/1/quality",
            json!(QualityFlag::Faulty),
            "non-billable quality",
        );
        rejects(
            "/rows/0/to",
            json!("2026-10-25T00:55:00Z"),
            "complete electricity quarter",
        );
        rejects("/plant_order/1", json!(p), "appears more than once");
        rejects(
            "/rows/1/from",
            archive["rows"][0]["from"].clone(),
            "complete electricity quarter",
        );
        rejects(
            "/rows/1/balance/plants",
            json!({}),
            "plant or member roster",
        );
        rejects(
            "/rows/1/balance/members",
            json!({}),
            "plant or member roster",
        );
        rejects(
            &format!("/rows/1/balance/plants/{q}/credits"),
            json!({b.to_string(): "0"}),
            "credit roster",
        );
        rejects(
            &format!("/rows/0/balance/plants/{q}/credits/{a}"),
            json!("-1"),
            "plant-to-member credit",
        );
        rejects(
            &format!("/rows/0/balance/plants/{q}/allocated"),
            json!("0"),
            "plant balance",
        );
        rejects(
            &format!("/rows/0/balance/members/{a}/allocated"),
            json!("0"),
            "member balance",
        );
        rejects("/rows/0/balance/pool", json!("0"), "community balance");
        rejects("/totals/allocated", json!("0"), "archived totals");

        let archive = serde_json::to_string(&out).unwrap();
        let first = &out.rows()[0].balance;
        for (map, key, value) in [
            (
                "plants",
                q,
                serde_json::to_value(&first.plants[&q]).unwrap(),
            ),
            (
                "members",
                a,
                serde_json::to_value(&first.members[&a]).unwrap(),
            ),
            (
                "credits",
                a,
                json!(first.plants[&q].credits[&a].to_string()),
            ),
        ] {
            let start = format!(r#""{map}":{{"{key}":"#);
            let duplicate = archive.replacen(&start, &format!(r#"{start}{value},"{key}":"#), 1);
            let error = serde_json::from_str::<SharingAllocation>(&duplicate).unwrap_err();
            assert!(
                error.to_string().contains("repeated identity"),
                "{map}: {error}"
            );
        }
    }

    #[test]
    fn archived_credits_must_leave_exact_demand_in_contract_order() {
        let (large, small, member) = (melo(9), melo(8), melo(1));
        let demand = quarters(&[dec!(8000000000000000000000000000)]);
        let large_credit = quarters(&[dec!(1000000000000000000000000000.5)]);
        let half = quarters(&[dec!(0.5)]);
        let plant = Plant {
            id: large,
            generation: &large_credit,
            members: &[member],
            key: &AllocationKey::EqualShares,
        };
        let out = allocate(
            demand.span().unwrap(),
            &[
                plant,
                Plant {
                    id: small,
                    generation: &half,
                    ..plant
                },
            ],
            &[(member, &demand)],
            ShareRounding::Quantity,
        )
        .unwrap();
        let restore =
            |order| SharingAllocation::from_rows(order, out.rounding(), out.rows().to_vec());
        assert_eq!(restore(vec![large, small]).unwrap(), out);
        // All plant, member and window totals still balance in reverse order.
        // Subtracting the half kWh first would need a 97-bit decimal mantissa.
        let error = restore(vec![small, large]).unwrap_err();
        assert_eq!(
            error,
            SharingError::InvalidQuarter {
                at: instant(),
                reason: format!(
                    "unrepresentable remaining demand for member {member} after plant {small}"
                ),
            }
        );
        #[cfg(feature = "serde")]
        {
            let mut archive = serde_json::to_value(&out).unwrap();
            archive["plant_order"].as_array_mut().unwrap().reverse();
            let wire_error = serde_json::from_value::<SharingAllocation>(archive).unwrap_err();
            assert_eq!(wire_error.to_string(), error.to_string());
        }
    }

    #[test]
    fn archived_rows_can_balance_individually_and_still_overflow_the_window() {
        let (p, a) = (melo(9), melo(1));
        let generation = quarters(&[Decimal::MAX]);
        let imports = quarters(&[dec!(0)]);
        let plant = Plant {
            id: p,
            generation: &generation,
            members: &[a],
            key: &AllocationKey::EqualShares,
        };
        let out = allocate(
            generation.span().unwrap(),
            &[plant],
            &[(a, &imports)],
            ShareRounding::Quantity,
        )
        .unwrap();
        let first = &out.rows()[0];
        let mut next = first.clone();
        next.from = first.to;
        next.to = first.to + SignedDuration::from_mins(15);
        assert_eq!(
            SharingAllocation::from_rows(vec![p], out.rounding(), vec![first.clone(), next]),
            Err(AllocationError::TotalOverflow {
                meter: AllocationSource::NamedPlant(p)
            }
            .into()),
        );
    }

    #[test]
    fn refuses_duplicate_identity_and_incomplete_evidence() {
        let (p, a) = (melo(9), melo(1));
        let source = quarters(&[dec!(1), dec!(2)]);
        let short = quarters(&[dec!(1)]);
        let missing = quarters(&[]);
        let plant = Plant {
            id: p,
            generation: &source,
            members: &[a],
            key: &AllocationKey::EqualShares,
        };
        let run = |plants: &[Plant<'_>], members: &[(MeloId, &Series)]| {
            allocate(
                source.span().unwrap(),
                plants,
                members,
                ShareRounding::Quantity,
            )
        };
        assert_eq!(run(&[], &[]), Err(SharingError::NoPlants));
        assert_eq!(
            run(&[plant, plant], &[(a, &source)]),
            Err(SharingError::DuplicatePlant(p))
        );
        assert_eq!(
            run(&[plant], &[(a, &source), (a, &source)]),
            Err(AllocationError::DuplicateParticipant { participant: a }.into())
        );
        assert_eq!(
            run(&[plant], &[]),
            Err(SharingError::UnknownMember {
                plant: p,
                member: a
            })
        );
        assert_eq!(
            run(&[plant], &[(a, &source), (melo(3), &source)]),
            Err(SharingError::NoAgreement(melo(3)))
        );
        assert_eq!(
            run(
                &[Plant {
                    members: &[],
                    ..plant
                }],
                &[]
            ),
            Err(SharingError::NoMembers(p))
        );
        assert!(matches!(
            run(
                &[Plant {
                    members: &[a, a],
                    ..plant
                }],
                &[(a, &source)]
            ),
            Err(SharingError::InvalidKey {
                source: AllocationError::DuplicateParticipant { .. },
                ..
            })
        ));
        let gap = AllocationError::Unavailable {
            meter: AllocationSource::Participant(a),
            reason: QuarterError::Missing { at: instant() },
        };
        assert_eq!(
            run(
                &[Plant {
                    generation: &short,
                    ..plant
                }],
                &[(a, &missing)]
            ),
            Err(gap.into())
        );
        let tie = AllocationError::Unavailable {
            meter: AllocationSource::NamedPlant(p),
            reason: QuarterError::Missing { at: instant() },
        };
        assert_eq!(
            run(
                &[Plant {
                    generation: &missing,
                    ..plant
                }],
                &[(a, &missing)]
            ),
            Err(tie.into())
        );
    }

    #[test]
    fn one_melo_can_export_and_receive_on_distinct_profiles() {
        let (both, member, other_plant) = (melo(1), melo(2), melo(3));
        let generation = labelled(&[dec!(9)], crate::ObisCode::STROM_EINSPEISUNG_LASTGANG);
        let import = labelled(&[dec!(6)], crate::ObisCode::STROM_BEZUG_TOTAL);
        let neighbour = quarters(&[dec!(4)]);
        let plants = [
            Plant {
                id: both,
                generation: &generation,
                members: &[member],
                key: &AllocationKey::EqualShares,
            },
            Plant {
                id: other_plant,
                generation: &neighbour,
                members: &[both],
                key: &AllocationKey::EqualShares,
            },
        ];
        let result = allocate(
            generation.span().unwrap(),
            &plants,
            &[(both, &import), (member, &neighbour)],
            ShareRounding::Quantity,
        )
        .unwrap();
        let balance = result.totals();
        assert_eq!(
            (
                balance.plants[&both].allocated,
                balance.plants[&both].residual
            ),
            (dec!(4), dec!(5))
        );
        assert_eq!(
            (
                balance.members[&both].allocated,
                balance.members[&both].supplementary_supply
            ),
            (dec!(4), dec!(2))
        );
    }

    #[test]
    fn both_allocators_check_the_labelled_quantity_and_direction() {
        use crate::allocation::community;
        use crate::{Direction, ObisCode};
        let (p, a) = (melo(9), melo(1));
        let key = AllocationKey::Proportional;
        let rounding = ShareRounding::Quantity;
        let import = labelled(&[dec!(4)], ObisCode::STROM_BEZUG_VORSCHUB);
        let window = import.span().unwrap();
        for code in [
            "7-0:3.0.0",
            "6-0:1.0.0",
            "1-0:4.29.0",
            "1-0:2.6.0",
            "1-0:2.29.63",
            "1-0:1.29.0",
            "1-0:2.0.0",
        ] {
            let channel: ObisCode = code.parse().unwrap();
            let bad = labelled(&[dec!(8)], channel);
            let reason = QuarterError::WrongChannel {
                at: window.0,
                expected: Direction::Export,
                channel,
            };
            assert_eq!(
                community::allocate(window, &bad, &[(a, &import)], &key, rounding),
                Err(AllocationError::Unavailable {
                    meter: AllocationSource::Plant,
                    reason
                })
            );
            let plant = Plant {
                id: p,
                generation: &bad,
                members: &[a],
                key: &key,
            };
            assert_eq!(
                allocate(window, &[plant], &[(a, &import)], rounding),
                Err(AllocationError::Unavailable {
                    meter: AllocationSource::NamedPlant(p),
                    reason
                }
                .into())
            );
        }
        let export = labelled(&[dec!(6)], ObisCode::STROM_EINSPEISUNG_TOTAL);
        assert!(community::allocate(window, &export, &[(a, &import)], &key, rounding).is_ok());
        let bad = labelled(&[dec!(4)], ObisCode::STROM_EINSPEISUNG_LASTGANG);
        // A contradictory channel affects the start even if its own series
        // and a different source are both missing the second quarter.
        let two = quarters(&[dec!(0), dec!(0)]);
        let two_quarters = two.span().unwrap();
        let other = melo(2);
        for members in [[(a, &bad), (other, &two)], [(other, &two), (a, &bad)]] {
            let reason = QuarterError::WrongChannel {
                at: window.0,
                expected: Direction::Import,
                channel: ObisCode::STROM_EINSPEISUNG_LASTGANG,
            };
            assert_eq!(
                community::allocate(two_quarters, &export, &members, &key, rounding),
                Err(AllocationError::Unavailable {
                    meter: AllocationSource::Participant(a),
                    reason
                })
            );
        }
    }

    #[test]
    fn aggregate_overflow_is_refused() {
        let (a, p, q) = (melo(1), melo(8), melo(9));
        let max = quarters(&[Decimal::MAX]);
        let tiny = quarters(&[dec!(0.1)]);
        let empty = quarters(&[dec!(0)]);
        let plants = [
            Plant {
                id: p,
                generation: &max,
                members: &[a],
                key: &AllocationKey::EqualShares,
            },
            Plant {
                id: q,
                generation: &tiny,
                members: &[a],
                key: &AllocationKey::EqualShares,
            },
        ];
        assert_eq!(
            allocate(
                max.span().unwrap(),
                &plants,
                &[(a, &empty)],
                ShareRounding::Quantity
            ),
            Err(SharingError::Overflow {
                meter: AllocationSource::Community,
                at: instant()
            })
        );
        let gen_a = quarters(&[Decimal::MAX, dec!(0)]);
        let gen_b = quarters(&[dec!(0), dec!(0.1)]);
        let demand = quarters(&[dec!(0), dec!(0)]);
        let plants = [
            Plant {
                generation: &gen_a,
                ..plants[0]
            },
            Plant {
                generation: &gen_b,
                ..plants[1]
            },
        ];
        assert_eq!(
            allocate(
                gen_a.span().unwrap(),
                &plants,
                &[(a, &demand)],
                ShareRounding::Quantity
            ),
            Err(AllocationError::TotalOverflow {
                meter: AllocationSource::Community
            }
            .into())
        );
    }

    #[test]
    fn geographic_duty_uses_both_inclusive_dates() {
        use AreaRelation::{DirectlyAdjacentSameControlArea as Adjacent, Other, Same};
        assert!(!Same.sharing_required_on(date(2026, 5, 31)));
        assert!(Same.sharing_required_on(date(2026, 6, 1)));
        assert!(!Adjacent.sharing_required_on(date(2028, 5, 31)));
        assert!(Adjacent.sharing_required_on(date(2028, 6, 1)));
        assert!(!Other.sharing_required_on(date(2030, 1, 1)));
    }

    proptest! {
        #[test]
        fn single_plant_matches_building_allocator(inputs in prop::collection::vec((-4i64..20, -4i64..20, -4i64..20), 1..8)) {
            let (a,b) = (melo(1),melo(2));
            let column = |f: fn(&(i64,i64,i64))->i64| quarters(&inputs.iter().map(|row| Decimal::from(f(row))).collect::<Vec<_>>());
            let (gen1, a_meter, b_meter) = (column(|t| t.0),column(|t| t.1),column(|t| t.2));
            let members = [(a,&a_meter),(b,&b_meter)];
            for key in [AllocationKey::EqualShares, AllocationKey::Proportional,
                AllocationKey::Constant {fractions:[(a,SplitFactor::new(dec!(0.2)).unwrap()),(b,SplitFactor::new(dec!(0.7)).unwrap())].into()},
                AllocationKey::Cascading {weights:[(a,dec!(1)),(b,dec!(3))].into()}] {
                for rounding in [ShareRounding::Fraction, ShareRounding::Quantity] {
                    let plant = Plant { id:melo(9), generation:&gen1, members:&[a,b], key:&key };
                    let building = crate::allocation::community::allocate(gen1.span().unwrap(), &gen1, &members, &key, rounding).unwrap();
                    let sharing = allocate(gen1.span().unwrap(), &[plant], &members, rounding).unwrap();
                    let restored = SharingAllocation::from_rows(sharing.plant_order().to_vec(), rounding, sharing.rows().to_vec()).unwrap();
                    prop_assert_eq!(&restored, &sharing);
                    for (left, row) in building.rows().iter().zip(sharing.rows()) {
                        prop_assert_eq!((left.pool(), left.allocated(), left.residual), (row.balance.pool, row.balance.allocated, row.balance.residual));
                        for share in &left.shares {
                            let member = &row.balance.members[&share.participant];
                            prop_assert_eq!((share.allocated, share.net_grid_draw()), (member.allocated, member.supplementary_supply));
                        }
                    }
                }
            }
        }
    }
}
