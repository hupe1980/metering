//! An exported macro names only what every consumer has.
//!
//! A `#[macro_export]` macro expands in the consumer's crate. A path there that
//! starts with one of this crate's dependencies (`::rust_decimal::…`,
//! `bnum::…`) compiles in every test of this crate, which links those
//! dependencies, and fails in a consumer that depends on `metering` alone.
//! So every path in an exported macro starts at `$crate`, or at `core`, `std`
//! or `alloc`, which every crate has.

use super::src_files;

/// The roots a path in an exported macro may start from.
const ROOTS: [&str; 4] = ["$crate", "core", "std", "alloc"];

/// The paths in `body` whose first segment is not an allowed root.
fn foreign_paths(body: &str) -> Vec<String> {
    let path_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$' || c == ':';
    let mut found = Vec::new();
    for (at, _) in body.match_indices("::") {
        // Walk back to the start of the path this `::` belongs to.
        let start = body[..at]
            .char_indices()
            .rev()
            .find(|&(_, c)| !path_char(c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let end = body[at..]
            .find(|c: char| !path_char(c))
            .map_or(body.len(), |i| at + i);
        let path = &body[start..end];
        let root = path
            .trim_start_matches("::")
            .split("::")
            .next()
            .unwrap_or_default();
        if !ROOTS.contains(&root) && !found.iter().any(|p| p == path) {
            found.push(path.to_owned());
        }
    }
    found
}

/// The body of every `#[macro_export]` `macro_rules!` in `text`, by name.
fn exported_macros(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices("#[macro_export]") {
        let rest = &text[at..];
        let Some(start) = rest.find("macro_rules!") else {
            continue;
        };
        let rest = &rest[start + "macro_rules!".len()..];
        let Some(open) = rest.find('{') else { continue };
        let name = rest[..open].trim().to_owned();
        let mut depth = 0usize;
        let mut close = rest.len();
        for (i, c) in rest[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push((name, rest[open..close].to_owned()));
    }
    out
}

#[test]
fn every_exported_macro_names_only_crate_and_core_paths() {
    let mut offenders = Vec::new();
    let mut macros = 0usize;
    for (file, text) in src_files() {
        for (name, body) in exported_macros(&text) {
            macros += 1;
            for path in foreign_paths(&body) {
                offenders.push(format!("{file}: {name}! names `{path}`"));
            }
        }
    }
    assert!(
        macros > 0,
        "the scan found no exported macro, `dec!` included"
    );
    assert!(
        offenders.is_empty(),
        "an exported macro expands in the consumer, which may not depend on what this crate does:\n  {}",
        offenders.join("\n  ")
    );
}

#[test]
fn the_macro_scan_catches_planted_violations() {
    let planted = "#[macro_export]\nmacro_rules! lit {\n    ($x:tt) => {{\n        \
                   const V: ::rust_decimal::Decimal = $crate::decimal::__parse(::core::stringify!($x));\n        \
                   bnum::types::U512::MAX; V\n    }};\n}\n";
    let macros = exported_macros(planted);
    assert_eq!(macros.len(), 1);
    assert_eq!(macros[0].0, "lit");
    assert_eq!(
        foreign_paths(&macros[0].1),
        ["::rust_decimal::Decimal", "bnum::types::U512::MAX"]
    );
    assert!(foreign_paths("$crate::rust_decimal::Decimal; ::std::vec::Vec::new()").is_empty());
}
