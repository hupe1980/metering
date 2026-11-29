//! `dec!` gives exactly what `Decimal::from_str_exact` gives for the same
//! text, and refuses what it refuses.

use metering::dec;
use metering::decimal::{__try_parse, Refusal};
use proptest::prelude::*;
use rust_decimal::Decimal;

fn agrees(text: &str) {
    let ours = __try_parse(text);
    let theirs = Decimal::from_str_exact(&text.replace(['_', ' '], ""));
    match (ours, theirs) {
        (Ok(a), Ok(b)) => {
            assert_eq!(a, b, "{text}");
            assert_eq!(a.scale(), b.scale(), "{text}: scale");
            assert_eq!(a.is_sign_negative(), b.is_sign_negative(), "{text}: sign");
        }
        (Err(_), Err(_)) => {}
        (ours, theirs) => panic!("{text}: dec! {ours:?}, from_str_exact {theirs:?}"),
    }
}

#[test]
fn the_literals_a_consumer_writes() {
    assert_eq!(dec!(20.001), Decimal::new(20_001, 3));
    assert_eq!(dec!(-0.5), Decimal::new(-5, 1));
    assert_eq!(dec!(-0.5), Decimal::new(-5, 1));
    assert_eq!(dec!(1_000), Decimal::from(1000));
    assert_eq!(dec!(0.000001).scale(), 6);
    assert_eq!(
        dec!(1.0).scale(),
        1,
        "a trailing zero is kept, as the parser keeps it"
    );
    assert_eq!(dec!(79228162514264337593543950335), Decimal::MAX);
    assert_eq!(dec!(-79228162514264337593543950335), Decimal::MIN);
    assert_eq!(dec!(0.0000000000000000000000000001).scale(), 28);
    const IN_A_CONST: Decimal = dec!(0.4);
    assert_eq!(IN_A_CONST, Decimal::new(4, 1));
}

#[test]
fn what_the_macro_refuses() {
    for (text, why) in [
        ("", Refusal::Empty),
        ("-", Refusal::Empty),
        ("1.5e3", Refusal::Character),
        ("0x10", Refusal::Character),
        ("1.5f64", Refusal::Character),
        ("1.2.3", Refusal::Character),
        ("_1", Refusal::Character),
        (".5", Refusal::Character),
        ("0.00000000000000000000000000001", Refusal::Scale),
        ("79228162514264337593543950336", Refusal::Range),
    ] {
        assert_eq!(__try_parse(text), Err(why), "{text:?}");
    }
}

#[test]
fn edge_literals_agree_with_the_exact_parser() {
    for text in [
        "0",
        "-0",
        "+1",
        "1.",
        "1.0",
        "00012.3400",
        "0.0000000000000000000000000001",
        "79228162514264337593543950335",
        "79228162514264337593543950336",
        "7922816251426433759354395033.5",
        "-1_000.000_1",
    ] {
        agrees(text);
    }
}

proptest! {
    #[test]
    fn generated_literals_agree_with_the_exact_parser(
        sign in prop::sample::select(vec!["", "-", "+"]),
        int in "[0-9]{1,30}",
        frac in prop::option::of("[0-9]{0,30}"),
    ) {
        let text = match &frac {
            Some(f) => format!("{sign}{int}.{f}"),
            None => format!("{sign}{int}"),
        };
        agrees(&text);
    }
}
