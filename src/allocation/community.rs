//! § 42b EnWG Gemeinschaftliche Gebäudeversorgung: one plant's generation
//! divided across the participants, per interval, with the rest reported.
//!
//! Start at [`allocate`]; a tenant's view is [`AllocationRow::share`], and its
//! [`net_grid_draw`](Share::net_grid_draw) under [`ShareRounding::Fraction`] follows
//! [`Formula::constant_share`](crate::allocation::formula::Formula::constant_share)
//! or [`Formula::proportional_share`](crate::allocation::formula::Formula::proportional_share).
//!
//! ```text
//! pool          = max(0, generation)
//! allocated_i   = min(max(0, consumption_i), nominal_share_i)
//! residual      = pool − Σ allocated_i
//! ```
//!
//! A constant key uses the agreed [`SplitFactor`] (UTILTS ZG6, AWH Beispiel 1).
//! For a proportional key (AWH Beispiel 3) the weight is positive consumption,
//! and for equal shares (§ 42b Abs. 5 Satz 3 EnWG) every weight is one.
//! [`ShareRounding::Fraction`] cuts the fraction to six places before multiplying
//! by the pool. [`ShareRounding::Quantity`] cuts the nominal kWh after division.
//! A cascading key re-offers unused energy according to the contracted weights.
//!
//! § 42b Abs. 5 caps the pool, verbatim: *"wobei die rechnerisch aufteilbare
//! Strommenge begrenzt ist auf die Strommenge, die innerhalb eines
//! 15-Minuten-Zeitintervalls in der Solaranlage erzeugt oder von allen
//! teilnehmenden Letztverbrauchern verbraucht wird, je nachdem welche dieser
//! Strommengen geringer ist."* The per-participant `Pos()` cap implies it:
//! `Σ min(cᵢ, shareᵢ) ≤ min(Σ cᵢ, pool)`.
//!
//! Negative consumption or generation is clamped to zero for that quarter.
//! [`Share::clamped`] and [`AllocationRow::clamped`] report the adjustment.

use std::collections::{BTreeMap, BTreeSet};

use rust_decimal::Decimal;
use time::OffsetDateTime;

#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};

use crate::allocation::formula::SplitFactor;
use crate::ids::MeloId;
use crate::series::interval::{MeterInterval, QualityFlag};
use crate::series::{QuarterError, Series};

// ── the key ───────────────────────────────────────────────────────────────────

/// How the generation is divided among the participants.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(
    feature = "serde",
    serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")
)]
pub enum AllocationKey {
    /// A fixed fraction per participant — the Aufteilungsfaktor (UTILTS ZG6);
    /// one per participant, summing to at most 1.
    Constant {
        /// Participant → fraction of the generation.
        fractions: BTreeMap<MeloId, SplitFactor>,
    },
    /// Proportional to each participant's consumption in the interval.
    Proportional,
    /// Equal shares — [§ 42b Abs. 5 Satz 3 EnWG]: *"Im Zweifel ist die durch
    /// die Gebäudestromanlage erzeugte elektrische Energie zu gleichen Teilen
    /// auf die teilnehmenden Letztverbraucher zu verteilen."* Each share is
    /// still capped at the participant's consumption.
    EqualShares,
    /// Relative weights ≥ 0, one per participant; what a cap refuses is
    /// re-offered to the participants still open until nothing moves. A
    /// contractual key: § 42b Abs. 5 Satz 2 and § 42c Abs. 3 Nr. 2 EnWG leave
    /// the key to the agreement.
    Cascading {
        /// Participant → relative weight.
        #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal_map"))]
        weights: BTreeMap<MeloId, Decimal>,
    },
}

// ── the rows ──────────────────────────────────────────────────────────────────

/// What one participant received in one interval.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct Share {
    /// The participant.
    pub participant: MeloId,
    /// The metered consumption, as supplied — negative when the meter said so.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub consumption: Decimal,
    /// The nominal share of the pool, before the `Pos()` cap. For
    /// [`Cascading`](AllocationKey::Cascading), the first pass's offer.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub share: Decimal,
    /// What was credited: `min(max(0, consumption), share)`, or for
    /// [`Cascading`](AllocationKey::Cascading) the sum over every pass.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub allocated: Decimal,
}

impl Share {
    /// What the participant still drew from the public grid:
    /// `max(0, consumption) − allocated` — the MaLo Verbrauch of the AWH.
    #[must_use]
    pub fn net_grid_draw(&self) -> Decimal {
        self.consumption.max(Decimal::ZERO) - self.allocated
    }

    /// `true` when the participant's own consumption bounded what they were
    /// credited (§ 42b Abs. 5 Satz 4), so part of the share stayed residual.
    #[must_use]
    pub fn capped(&self) -> bool {
        self.allocated < self.share
    }

    /// `true` when the metered consumption was negative and counted as zero.
    #[must_use]
    pub fn clamped(&self) -> bool {
        self.consumption < Decimal::ZERO
    }
}

/// One interval of a community allocation.
///
/// `Σ allocated + residual == pool()` holds exactly on every row.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[non_exhaustive]
pub struct AllocationRow {
    /// Interval start.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub from: OffsetDateTime,
    /// Interval end.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::rfc3339"))]
    pub to: OffsetDateTime,
    /// The plant's metered generation, as supplied.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub generation: Decimal,
    /// Per participant, in the order supplied.
    pub shares: Vec<Share>,
    /// The generation no participant took, which fed the public grid:
    /// `pool() − Σ allocated`.
    #[cfg_attr(feature = "serde", serde(with = "crate::wire::decimal"))]
    pub residual: Decimal,
    /// The worst quality of the plant and every participant.
    pub quality: QualityFlag,
}

impl AllocationRow {
    /// The pool that was divided: `max(0, generation)`.
    #[must_use]
    pub fn pool(&self) -> Decimal {
        self.generation.max(Decimal::ZERO)
    }

    /// `true` when the metered generation was negative and counted as zero.
    #[must_use]
    pub fn clamped(&self) -> bool {
        self.generation < Decimal::ZERO
    }

    /// The energy credited across every participant.
    #[must_use]
    pub fn allocated(&self) -> Decimal {
        self.pool() - self.residual
    }

    /// One participant's share — the single-tenant view of this row.
    #[must_use]
    pub fn share(&self, participant: &MeloId) -> Option<&Share> {
        self.shares.iter().find(|s| s.participant == *participant)
    }
}

// ── errors ────────────────────────────────────────────────────────────────────

/// The generation or consumption profile responsible for a settlement refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AllocationSource {
    /// Shared generation.
    Plant,
    /// Consumption at the named Messlokation.
    Participant(MeloId),
}

impl std::fmt::Display for AllocationSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Plant => f.write_str("plant"),
            Self::Participant(id) => write!(f, "participant {id}"),
        }
    }
}

/// Why an allocation could not be run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AllocationError {
    /// A participant is listed twice.
    #[error("{participant} is listed twice")]
    DuplicateParticipant {
        /// The participant.
        participant: MeloId,
    },
    /// A participant has no entry in a [`Constant`](AllocationKey::Constant)
    /// or [`Cascading`](AllocationKey::Cascading) key.
    #[error("{participant} has no entry in the allocation key")]
    NotInKey {
        /// The participant.
        participant: MeloId,
    },
    /// The key names a Messlokation that is not a participant.
    #[error("the allocation key names {melo}, which is not a participant")]
    NotAParticipant {
        /// The stray key entry.
        melo: MeloId,
    },
    /// Constant fractions summing above 1.
    #[error("the constant fractions sum to {sum}, above 1")]
    FractionsExceedOne {
        /// The sum.
        sum: Decimal,
    },
    /// A negative cascading weight.
    #[error("the weight of {participant} is {weight}; a weight cannot be negative")]
    NegativeWeight {
        /// The participant.
        participant: MeloId,
        /// The weight.
        weight: Decimal,
    },
    /// A source could not supply the requested settlement window.
    #[error("{meter}: {reason}")]
    Unavailable {
        /// Plant generation or participant consumption.
        meter: AllocationSource,
        /// The offending instant and why it cannot be settled.
        #[source]
        reason: QuarterError,
    },
    /// A required value cannot be represented exactly as a decimal.
    #[error("the allocation overflows at {at}")]
    Overflow {
        /// The interval start.
        at: OffsetDateTime,
    },
}

// ── allocate ──────────────────────────────────────────────────────────────────

/// Allocate a complete electricity `window` (inclusive start, exclusive end).
/// Supply the plant's export and each named participant's import in kWh under
/// one agreement valid throughout the window. [`Series::billable_quarters`]
/// selects the observations to settle. Extra history outside the window is ignored.
///
/// # Errors
///
/// An invalid key refuses the request. For invalid meter evidence the earliest
/// failing instant wins, then the plant, then the lowest participant ID.
/// Arithmetic outside the representable range returns [`AllocationError::Overflow`].
///
/// ```rust
/// use metering::allocation::community::{AllocationKey, ShareRounding, allocate};
/// use metering::{DayBoundary, MeloId, MeterInterval, QualityFlag, Resolution, Series};
/// use rust_decimal::dec;
/// use time::macros::datetime;
///
/// let one = |kwh| -> Result<Series, Box<dyn std::error::Error>> {
///     let iv = MeterInterval::quarter_hour(datetime!(2026-06-01 12:00 UTC), kwh, QualityFlag::Measured)?;
///     Ok(Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, vec![iv])?)
/// };
/// let t1: MeloId = "DE0001234567890000000000000000001".parse()?;
/// let t2: MeloId = "DE0001234567890000000000000000002".parse()?;
/// let (plant, a, b) = (one(dec!(10))?, one(dec!(1))?, one(dec!(3))?);
///
/// let window = (datetime!(2026-06-01 12:00 UTC), datetime!(2026-06-01 12:15 UTC));
/// let rows = allocate(window, &plant, &[(t1, &a), (t2, &b)], &AllocationKey::Proportional, ShareRounding::Quantity)?;
/// let row = &rows[0];
/// assert_eq!(row.allocated(), dec!(4));        // both capped by their own draw
/// assert_eq!(row.residual, dec!(6));           // fed the grid
/// assert!(row.share(&t1).unwrap().capped());
/// assert_eq!(row.allocated() + row.residual, row.pool());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn allocate(
    window: (OffsetDateTime, OffsetDateTime),
    plant: &Series,
    participants: &[(MeloId, &Series)],
    key: &AllocationKey,
    rounding: ShareRounding,
) -> Result<Vec<AllocationRow>, AllocationError> {
    let ids = check_key(participants, key)?;
    let sources = std::iter::once((AllocationSource::Plant, plant)).chain(
        participants
            .iter()
            .map(|(id, series)| (AllocationSource::Participant(*id), *series)),
    );
    let mut generation_slots = &[][..];
    let mut profiles = Vec::with_capacity(participants.len());
    let mut failure: Option<(AllocationSource, QuarterError)> = None;
    for (meter, series) in sources {
        match series.billable_quarters(window) {
            Ok(slots) if meter == AllocationSource::Plant => generation_slots = slots,
            Ok(slots) => profiles.push(slots),
            Err(reason) => {
                if failure
                    .as_ref()
                    .is_none_or(|(previous, why)| (reason.at(), meter) < (why.at(), *previous))
                {
                    failure = Some((meter, reason));
                }
            }
        }
    }
    if let Some((meter, reason)) = failure {
        return Err(AllocationError::Unavailable { meter, reason });
    }

    let mut rows = Vec::with_capacity(generation_slots.len());
    for (k, generation) in generation_slots.iter().enumerate() {
        let at = generation.from();
        // All profiles cover exactly the same requested quarters.
        let metered = profiles.iter().map(|slots| &slots[k]);
        let quality = metered
            .clone()
            .fold(generation.quality(), |q, iv| q.worse_of(iv.quality()));
        let consumption: Vec<Decimal> = metered.map(MeterInterval::value).collect();
        let pool = generation.value().max(Decimal::ZERO);
        let (shares, allocated) = divide(pool, &ids, &consumption, key, rounding)
            .ok_or(AllocationError::Overflow { at })?;
        let residual =
            arithmetic::residual(pool, &allocated).ok_or(AllocationError::Overflow { at })?;
        rows.push(AllocationRow {
            from: at,
            to: generation.to(),
            generation: generation.value(),
            shares: ids
                .iter()
                .zip(consumption)
                .zip(shares.into_iter().zip(allocated))
                .map(|((participant, consumption), (share, allocated))| Share {
                    participant: *participant,
                    consumption,
                    share,
                    allocated,
                })
                .collect(),
            residual,
            quality,
        });
    }
    Ok(rows)
}

/// The participants in order, once the key is checked against them.
fn check_key(
    participants: &[(MeloId, &Series)],
    key: &AllocationKey,
) -> Result<Vec<MeloId>, AllocationError> {
    let mut seen = BTreeSet::new();
    for (participant, _) in participants {
        if !seen.insert(*participant) {
            return Err(AllocationError::DuplicateParticipant {
                participant: *participant,
            });
        }
    }
    let named: Option<Vec<MeloId>> = match key {
        AllocationKey::Constant { fractions } => Some(fractions.keys().copied().collect()),
        AllocationKey::Cascading { weights } => Some(weights.keys().copied().collect()),
        AllocationKey::Proportional | AllocationKey::EqualShares => None,
    };
    if let Some(named) = named {
        if let Some(stray) = named.iter().find(|m| !seen.contains(m)) {
            return Err(AllocationError::NotAParticipant { melo: *stray });
        }
        if let Some((missing, _)) = participants
            .iter()
            .find(|(p, _)| named.binary_search(p).is_err())
        {
            return Err(AllocationError::NotInKey {
                participant: *missing,
            });
        }
    }
    match key {
        AllocationKey::Constant { fractions } => {
            let sum: Decimal = fractions.values().map(|f| f.get()).sum();
            if sum > Decimal::ONE {
                return Err(AllocationError::FractionsExceedOne { sum });
            }
        }
        AllocationKey::Cascading { weights } => {
            if let Some((participant, weight)) = weights.iter().find(|(_, w)| **w < Decimal::ZERO) {
                return Err(AllocationError::NegativeWeight {
                    participant: *participant,
                    weight: *weight,
                });
            }
        }
        AllocationKey::Proportional | AllocationKey::EqualShares => {}
    }
    Ok(participants.iter().map(|(p, _)| *p).collect())
}

mod arithmetic;

/// Where a derived equal or proportional share is truncated toward zero.
/// A fixed key supplies its fraction. A cascade truncates each quantity offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "SCREAMING_SNAKE_CASE"))]
pub enum ShareRounding {
    /// Cut the fraction to six places, then multiply by the pool, as in a
    /// consumption-proportional Berechnungsformel.
    Fraction,
    /// Multiply the pool by the weight, divide by total weight and cut the
    /// nominal energy to six decimal places before capping it at consumption.
    Quantity,
}

/// One interval: the nominal shares and what was allocated, per participant.
/// `None` when the exact output is outside Decimal's representation.
fn divide(
    pool: Decimal,
    ids: &[MeloId],
    consumption: &[Decimal],
    key: &AllocationKey,
    rounding: ShareRounding,
) -> Option<(Vec<Decimal>, Vec<Decimal>)> {
    let caps: Vec<Decimal> = consumption
        .iter()
        .map(|c| (*c).max(Decimal::ZERO))
        .collect();
    let cap_shares = |shares: Vec<Decimal>| {
        let allocated = shares.iter().zip(&caps).map(|(s, c)| *s.min(c)).collect();
        (shares, allocated)
    };
    let (shares, allocated) = match key {
        AllocationKey::Cascading { weights } => {
            let weights: Vec<Decimal> = ids
                .iter()
                .map(|id| weights.get(id).copied())
                .collect::<Option<_>>()?;
            arithmetic::cascade(pool, &weights, &caps)?
        }
        AllocationKey::Constant { fractions } => cap_shares(
            ids.iter()
                .map(|id| arithmetic::product(pool, fractions.get(id)?.get()))
                .collect::<Option<_>>()?,
        ),
        AllocationKey::Proportional => cap_shares(arithmetic::proportional(pool, &caps, rounding)?),
        AllocationKey::EqualShares => cap_shares(arithmetic::equal(pool, ids.len(), rounding)?),
    };
    for (cap, credit) in caps.iter().zip(&allocated) {
        arithmetic::check_net_draw(*cap, *credit)?;
    }
    Some((shares, allocated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::calendar::DayBoundary;
    use crate::time::resolution::Resolution;
    use rust_decimal::dec;
    use time::Duration;
    use time::macros::datetime;

    const T0: OffsetDateTime = datetime!(2026-06-01 0:00 UTC);

    fn qh(values: &[Decimal]) -> Series {
        let ivs = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                MeterInterval::quarter_hour(
                    T0 + Duration::minutes(15 * i as i64),
                    *v,
                    QualityFlag::Measured,
                )
                .unwrap()
            })
            .collect();
        Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, ivs).unwrap()
    }

    fn melo(n: u32) -> MeloId {
        format!("DE0001234567890000000000000{n:06}")
            .parse()
            .unwrap()
    }

    fn fraction(f: Decimal) -> SplitFactor {
        SplitFactor::new(f).unwrap()
    }

    #[test]
    fn a_constant_key_credits_its_fraction_capped_at_consumption() {
        let (plant, a, b) = (qh(&[dec!(10)]), qh(&[dec!(5)]), qh(&[dec!(2)]));
        let key = AllocationKey::Constant {
            fractions: BTreeMap::from([
                (melo(1), fraction(dec!(0.1))),
                (melo(2), fraction(dec!(0.9))),
            ]),
        };
        let row = &allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &a), (melo(2), &b)],
            &key,
            ShareRounding::Fraction,
        )
        .unwrap()[0];
        let (s1, s2) = (row.share(&melo(1)).unwrap(), row.share(&melo(2)).unwrap());
        assert_eq!(
            (s1.share, s1.allocated, s1.net_grid_draw()),
            (dec!(1), dec!(1), dec!(4))
        );
        assert_eq!(
            (s2.share, s2.allocated, s2.net_grid_draw()),
            (dec!(9), dec!(2), dec!(0))
        );
        assert!(s2.capped() && !s1.capped());
        assert_eq!(
            row.residual,
            dec!(7),
            "what the 90 % tenant could not use fed the grid"
        );
    }

    #[test]
    fn equal_shares_is_the_statutory_doubt_case() {
        let (plant, a, b, c) = (
            qh(&[dec!(9)]),
            qh(&[dec!(10)]),
            qh(&[dec!(1)]),
            qh(&[dec!(10)]),
        );
        let rows = allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &a), (melo(2), &b), (melo(3), &c)],
            &AllocationKey::EqualShares,
            ShareRounding::Fraction,
        )
        .unwrap();
        let row = &rows[0];
        // q = cut(1/3) = 0.333333, share = 2.999997 each; the second is capped.
        assert_eq!(row.share(&melo(1)).unwrap().allocated, dec!(2.999997));
        assert_eq!(row.share(&melo(2)).unwrap().allocated, dec!(1));
        assert_eq!(row.allocated() + row.residual, dec!(9));
    }

    #[test]
    fn a_cascade_re_offers_what_a_cap_refused() {
        let (plant, a, b, c) = (
            qh(&[dec!(9)]),
            qh(&[dec!(1)]),
            qh(&[dec!(10)]),
            qh(&[dec!(10)]),
        );
        let key = AllocationKey::Cascading {
            weights: BTreeMap::from([(melo(1), dec!(1)), (melo(2), dec!(1)), (melo(3), dec!(1))]),
        };
        let row = &allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &a), (melo(2), &b), (melo(3), &c)],
            &key,
            ShareRounding::Fraction,
        )
        .unwrap()[0];
        assert_eq!(row.share(&melo(1)).unwrap().allocated, dec!(1));
        assert_eq!(row.share(&melo(2)).unwrap().allocated, dec!(4));
        assert_eq!(row.share(&melo(3)).unwrap().allocated, dec!(4));
        assert_eq!(row.residual, dec!(0));
    }

    #[test]
    fn nobody_consuming_leaves_everything_residual() {
        let (plant, a) = (qh(&[dec!(3.5)]), qh(&[dec!(0)]));
        let row = &allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &a)],
            &AllocationKey::Proportional,
            ShareRounding::Fraction,
        )
        .unwrap()[0];
        assert_eq!((row.allocated(), row.residual), (dec!(0), dec!(3.5)));
    }

    /// A negative value is clamped in its own interval only.
    #[test]
    fn a_negative_consumption_is_clamped_and_never_aborts_the_run() {
        let mut values = vec![dec!(1); 96];
        values[40] = dec!(-0.001);
        let (plant, tenant) = (qh(&[dec!(2); 96]), qh(&values));
        let rows = allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &tenant)],
            &AllocationKey::Proportional,
            ShareRounding::Fraction,
        )
        .unwrap();
        assert_eq!(rows.len(), 96);
        let bad = &rows[40].shares[0];
        assert!(bad.clamped());
        assert_eq!((bad.allocated, bad.net_grid_draw()), (dec!(0), dec!(0)));
        assert_eq!(rows[40].residual, dec!(2));
        assert_eq!(rows[39].shares[0].allocated, dec!(1));
    }

    #[test]
    fn a_negative_generation_is_an_empty_pool() {
        let (plant, a) = (qh(&[dec!(-0.2)]), qh(&[dec!(1)]));
        let row = &allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &a)],
            &AllocationKey::EqualShares,
            ShareRounding::Fraction,
        )
        .unwrap()[0];
        assert!(row.clamped());
        assert_eq!(
            (row.pool(), row.allocated(), row.residual),
            (dec!(0), dec!(0), dec!(0))
        );
    }

    /// A 15-minute and an hourly series are never added slot by slot.
    #[test]
    fn a_participant_on_another_grid_is_refused() {
        let plant = qh(&[dec!(1); 4]);
        let hourly = Series::new(
            Resolution::Hour,
            DayBoundary::Strom,
            vec![MeterInterval::hour(T0, dec!(4), QualityFlag::Measured).unwrap()],
        )
        .unwrap();
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(1), &hourly)],
                &AllocationKey::Proportional,
                ShareRounding::Fraction
            ),
            Err(AllocationError::Unavailable {
                meter: AllocationSource::Participant(melo(1)),
                reason: QuarterError::WrongGrid {
                    at: T0,
                    resolution: Resolution::Hour,
                    boundary: DayBoundary::Strom
                }
            })
        );
        let short = qh(&[dec!(1); 3]);
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(1), &short)],
                &AllocationKey::Proportional,
                ShareRounding::Fraction
            ),
            Err(AllocationError::Unavailable {
                meter: AllocationSource::Participant(melo(1)),
                reason: QuarterError::Missing {
                    at: T0 + Duration::minutes(45)
                }
            })
        );
    }

    #[test]
    fn the_key_must_name_exactly_the_participants() {
        let (plant, a, b) = (qh(&[dec!(1)]), qh(&[dec!(1)]), qh(&[dec!(1)]));
        let only_one = AllocationKey::Constant {
            fractions: BTreeMap::from([(melo(1), fraction(dec!(0.5)))]),
        };
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(1), &a), (melo(2), &b)],
                &only_one,
                ShareRounding::Fraction
            ),
            Err(AllocationError::NotInKey {
                participant: melo(2)
            })
        );
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(2), &b)],
                &only_one,
                ShareRounding::Fraction
            ),
            Err(AllocationError::NotAParticipant { melo: melo(1) })
        );
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(1), &a), (melo(1), &b)],
                &AllocationKey::Proportional,
                ShareRounding::Fraction
            ),
            Err(AllocationError::DuplicateParticipant {
                participant: melo(1)
            })
        );
    }

    #[test]
    fn an_over_subscribed_or_negative_key_is_refused() {
        let (plant, a, b) = (qh(&[dec!(1)]), qh(&[dec!(1)]), qh(&[dec!(1)]));
        let over = AllocationKey::Constant {
            fractions: BTreeMap::from([
                (melo(1), fraction(dec!(0.6))),
                (melo(2), fraction(dec!(0.5))),
            ]),
        };
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(1), &a), (melo(2), &b)],
                &over,
                ShareRounding::Fraction
            ),
            Err(AllocationError::FractionsExceedOne { sum: dec!(1.1) })
        );
        let negative = AllocationKey::Cascading {
            weights: BTreeMap::from([(melo(1), dec!(-1))]),
        };
        assert_eq!(
            allocate(
                plant.span().unwrap(),
                &plant,
                &[(melo(1), &a)],
                &negative,
                ShareRounding::Fraction
            ),
            Err(AllocationError::NegativeWeight {
                participant: melo(1),
                weight: dec!(-1)
            })
        );
    }

    #[test]
    fn a_row_carries_the_worst_quality() {
        let plant = qh(&[dec!(1)]);
        let estimated = Series::new(
            Resolution::QUARTER_HOUR,
            DayBoundary::Strom,
            vec![MeterInterval::quarter_hour(T0, dec!(1), QualityFlag::Estimated).unwrap()],
        )
        .unwrap();
        let rows = allocate(
            plant.span().unwrap(),
            &plant,
            &[(melo(1), &estimated)],
            &AllocationKey::Proportional,
            ShareRounding::Fraction,
        )
        .unwrap();
        assert_eq!(rows[0].quality, QualityFlag::Estimated);
    }
}
