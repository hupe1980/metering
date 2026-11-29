//! The zone is compiled in and the clock is the caller's.
//!
//! `just purity` makes clippy refuse the clock and every runtime time-zone
//! lookup in the library, through `clippy.toml`. These tests hold both halves:
//! that the bans are listed, and — independently of clippy — that no library
//! source calls one, so deleting a line from `clippy.toml` is not enough to let
//! a host-dependent Berlin answer in.

/// The calls that read the clock or look a zone up at runtime.
const BANNED: &[&str] = &[
    "jiff::Timestamp::now",
    "jiff::ZonedDateTime::now",
    "jiff::tz::TimeZone::system",
    "jiff::tz::TimeZone::try_system",
    "jiff::tz::TimeZone::get",
    "jiff::tz::db",
    "jiff::Timestamp::in_tz",
    "jiff::civil::DateTime::in_tz",
];

/// The source spellings of those calls.
const CALLS: &[&str] = &[
    "Timestamp::now(",
    "ZonedDateTime::now(",
    "TimeZone::system(",
    "TimeZone::try_system(",
    "TimeZone::get(",
    "tz::db(",
    ".in_tz(",
];

/// Lines of library code (before a module's `#[cfg(test)]`) calling one.
fn offending(name: &str, text: &str) -> Vec<String> {
    let body = text
        .split_once("#[cfg(test)]")
        .map_or(text, |(code, _)| code);
    body.lines()
        .enumerate()
        .filter(|(_, line)| {
            let code = line.trim_start();
            !code.starts_with("//") && CALLS.iter().any(|call| code.contains(call))
        })
        .map(|(n, line)| format!("{name}:{}: {}", n + 1, line.trim()))
        .collect()
}

#[test]
fn clippy_bans_the_clock_and_every_runtime_zone_lookup() {
    let config = super::read(&super::root().join("clippy.toml"));
    let missing: Vec<_> = BANNED
        .iter()
        .filter(|path| !config.contains(&format!("path = \"{path}\"")))
        .collect();
    assert!(missing.is_empty(), "clippy.toml no longer bans {missing:?}");
}

#[test]
fn no_library_source_reads_the_clock_or_looks_a_zone_up() {
    let files = super::src_files();
    assert!(files.len() > 20, "the scan read only {} files", files.len());
    let found: Vec<_> = files
        .iter()
        .flat_map(|(name, text)| offending(name, text))
        .collect();
    assert!(
        found.is_empty(),
        "the zone is compiled in:\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn the_purity_scan_catches_planted_violations() {
    for planted in [
        "let tz = TimeZone::get(\"Europe/Berlin\")?;",
        "let now = Timestamp::now();",
        "let z = instant.in_tz(\"Europe/Berlin\")?;",
    ] {
        assert_eq!(offending("planted.rs", planted).len(), 1, "{planted}");
    }
    // A doc line and test code may name them.
    assert!(offending("planted.rs", "/// never `Timestamp::now()`").is_empty());
    assert!(offending("planted.rs", "#[cfg(test)]\nlet now = Timestamp::now();").is_empty());
}
