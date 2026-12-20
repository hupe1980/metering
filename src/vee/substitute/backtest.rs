//! Hide measured values, fill them with a policy, and measure the error.

use jiff::Timestamp;
use rust_decimal::Decimal;

use super::{Method, Policy, RefusalReason, SubstituteError, substitute};
use crate::series::Series;
use crate::vee::validation::{Rules, validate};
use crate::vee::{is_actual, slots};

/// One hidden span and how the policy filled it — [`backtest`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Masked {
    /// First instant (UTC).
    pub from: Timestamp,
    /// End (UTC, exclusive).
    pub to: Timestamp,
    /// Σ of the measured values that were hidden.
    pub hidden: Decimal,
    /// Σ of the substitutes; `None` when a slot was refused.
    pub filled: Option<Decimal>,
    /// The methods that filled the span, in time order, each once.
    pub methods: Vec<Method>,
    /// The largest |substitute − measured| of one slot; `None` when a slot was refused.
    pub max_slot_error: Option<Decimal>,
    /// Why the first refused slot was refused.
    pub refusal: Option<RefusalReason>,
}

impl Masked {
    /// `filled − hidden`: positive when the substitutes overstate the energy.
    #[must_use]
    pub fn error(&self) -> Option<Decimal> {
        self.filled.and_then(|f| f.checked_sub(self.hidden))
    }
}

/// Why a backtest could not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum BacktestError {
    /// A span is empty or does not start and end on the series' slot grid.
    #[error("the span {from}..{to} is empty or off the slot grid")]
    OffGrid {
        /// Span start.
        from: Timestamp,
        /// Span end.
        to: Timestamp,
    },
    /// Two spans overlap; each is evaluated on its own and must hide its own slots.
    #[error("the span starting {0} overlaps the previous one")]
    Overlap(Timestamp),
    /// A slot to hide is missing, or its value was not measured, so there is nothing to compare with.
    #[error("the slot at {0} has no measured value to hide")]
    Unknown(Timestamp),
    /// Substitution refused the masked series.
    #[error(transparent)]
    Substitute(#[from] SubstituteError),
}

/// Hide each span of measured values in turn, fill it with `policy`, and compare.
///
/// `series` holds the measured truth; `rules` validate the masked series (its
/// period must cover the spans). Each span is evaluated on its own, against
/// the full series, so spans never take each other's references. Run two
/// policies over the same spans to compare methods: the default interpolates up
/// to 2 h, `policy.short(SignedDuration::ZERO)` uses the Vergleichswert only.
///
/// A backtest measures a policy on the caller's data; it certifies nothing.
///
/// ```rust
/// use metering::prelude::*;
/// use metering::time::holiday::Bundesland;
/// use metering::vee::substitute::{backtest, Method, SubstitutionReason};
///
/// let june = DayBoundary::Strom.month(2026, 6).unwrap();
/// let slots = june
///     .intervals(Resolution::QUARTER_HOUR)
///     .enumerate()
///     .map(|(i, slot)| MeterInterval::quarter_hour(slot.start(), Decimal::from(i % 96), QualityFlag::Measured))
///     .collect::<Result<Vec<_>, _>>()?;
/// let series = Series::new(Resolution::QUARTER_HOUR, DayBoundary::Strom, slots)?;
/// let rules = Rules::strom(june, "2026-07-01T00:00Z".parse()?, None);
/// let policy = Policy::strom(Bundesland::Be, SubstitutionReason::CommunicationFailure);
///
/// let hour = series.as_slice()[3 * 96 + 40].from();
/// let span = (hour, hour + SignedDuration::from_hours(1));
/// let result = backtest(&series, &rules, &policy, &[span])?;
/// assert_eq!(result[0].methods, [Method::Interpolation]);
/// assert_eq!(result[0].error(), Some(Decimal::ZERO)); // a straight line is recovered exactly
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// [`BacktestError`] for a span that is empty, off the grid, overlapping
/// another, or covering a slot without a measured value.
pub fn backtest(
    series: &Series,
    rules: &Rules,
    policy: &Policy,
    spans: &[(Timestamp, Timestamp)],
) -> Result<Vec<Masked>, BacktestError> {
    let (boundary, resolution) = (series.boundary(), series.resolution());
    let mut previous_end: Option<Timestamp> = None;
    let mut checked = Vec::with_capacity(spans.len());
    for &(from, to) in spans {
        let grid: Vec<_> = slots(boundary, resolution, from, to).collect();
        let (Some(first), Some(last)) = (grid.first(), grid.last()) else {
            return Err(BacktestError::OffGrid { from, to });
        };
        if from >= to || first.start() != from || last.end() != to {
            return Err(BacktestError::OffGrid { from, to });
        }
        if previous_end.is_some_and(|end| from < end) {
            return Err(BacktestError::Overlap(from));
        }
        previous_end = Some(previous_end.map_or(to, |end| end.max(to)));
        let mut hidden = Decimal::ZERO;
        for slot in &grid {
            let known = series
                .get(slot.start())
                .filter(|iv| iv.to() == slot.end() && is_actual(iv.quality()))
                .ok_or(BacktestError::Unknown(slot.start()))?;
            hidden += known.value();
        }
        checked.push((from, to, hidden));
    }

    checked
        .into_iter()
        .map(|(from, to, hidden)| {
            let kept = series
                .iter()
                .filter(|iv| iv.to() <= from || iv.from() >= to)
                .cloned()
                .collect();
            let masked = Series::new(resolution, boundary, kept).map_err(SubstituteError::from)?;
            let report = validate(&masked, rules);
            let out = substitute(&masked, &report, policy)?;
            let refusal = out
                .refusals
                .iter()
                .find(|r| r.from < to && r.to > from)
                .map(|r| r.reason);
            let mut methods = Vec::new();
            let (mut filled, mut worst) = (Decimal::ZERO, Decimal::ZERO);
            for s in out
                .substitutes
                .iter()
                .filter(|s| s.from >= from && s.to <= to)
            {
                if !methods.contains(&s.method) {
                    methods.push(s.method);
                }
                filled += s.value;
                if let Some(truth) = series.get(s.from) {
                    worst = worst.max((s.value - truth.value()).abs());
                }
            }
            let complete = refusal.is_none();
            Ok(Masked {
                from,
                to,
                hidden,
                filled: complete.then_some(filled),
                methods,
                max_slot_error: complete.then_some(worst),
                refusal,
            })
        })
        .collect()
}
