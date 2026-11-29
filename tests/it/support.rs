//! Literals the tests share.

use jiff::Timestamp;

/// An instant written as RFC 3339 — `ts("2026-01-14T23:00Z")`; panics on a
/// malformed literal.
pub(crate) fn ts(rfc3339: &str) -> Timestamp {
    rfc3339.parse().expect("an RFC 3339 instant")
}

// `ts` parses at run time, so a `const` instant is spelled in Unix seconds;
// `const_instants_say_what_their_names_say` holds each to its RFC 3339 form.

/// 2025-12-31T23:00Z — local midnight opening 2026 in Berlin.
pub(crate) const BERLIN_2026: Timestamp = Timestamp::constant(1_767_222_000, 0);
/// 2026-06-01T00:00Z.
pub(crate) const JUNE_2026: Timestamp = Timestamp::constant(1_780_272_000, 0);
/// 2026-06-01T10:00Z.
pub(crate) const JUNE_2026_10H: Timestamp = Timestamp::constant(1_780_308_000, 0);
/// 2027-01-01T00:00Z.
pub(crate) const UTC_2027: Timestamp = Timestamp::constant(1_798_761_600, 0);

#[test]
fn const_instants_say_what_their_names_say() {
    assert_eq!(BERLIN_2026, ts("2025-12-31T23:00Z"));
    assert_eq!(JUNE_2026, ts("2026-06-01T00:00Z"));
    assert_eq!(JUNE_2026_10H, ts("2026-06-01T10:00Z"));
    assert_eq!(UTC_2027, ts("2027-01-01T00:00Z"));
}
