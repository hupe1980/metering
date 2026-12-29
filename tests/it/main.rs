//! The integration tests, as one binary.
//!
//! One module per area of the crate. `published_examples` holds only the
//! tests that reproduce a number printed in a source document; `scanners`
//! holds the tests that read the repository's own files and hold a convention
//! there.

mod allocation;
mod backtest;
mod berechnungsformel;
mod billing;
mod calendar;
mod decimal_literal;
mod eeg;
mod fnn_chain;
mod heat_shares;
mod order_independence;
mod parameters;
mod published_examples;
mod quantity_invariants;
mod reading_chain;
mod reduction_rights;
mod scale;
mod scanners;
#[cfg(feature = "serde")]
mod serde_representation;
mod sharing_month;
mod string_canonicalisation;
mod support;
mod validation;
mod vee_inputs;
