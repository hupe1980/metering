//! How instants, dates and quantities travel, when the `serde` feature is on.
//!
//! One representation in **every** format — JSON, YAML, TOML, bincode,
//! postcard, MessagePack alike:
//!
//! | Instant | Date | Elapsed time | Quantity |
//! |---|---|---|---|
//! | `"2026-06-01T12:00:00Z"` — **RFC 3339**, UTC | `"2026-06-01"` — **ISO 8601** | `"PT23H"` — **ISO 8601** duration | `"12.345"` — the exact decimal string |
//!
//! Reading asks for a string, so a number is a type error rather than a guess
//! at its epoch. An instant reads RFC 3339 and `jiff`'s RFC 9557 superset; an
//! offset (`+02:00`) is normalised to the same instant, and a leap second
//! (`23:59:60`, which EDI@Energy *Allgemeine Festlegungen* 6.1d Kap. 3.9
//! admits) is **refused** — `jiff` would read it as `23:59:59`, one second
//! early and indistinguishable from it.
//!
//! Every timestamp and quantity field names one of these modules rather than
//! inheriting an impl whose format depends on feature unification.

#![cfg(feature = "serde")]

use core::fmt;
use serde::de;

/// A string-only visitor parsing with `parse`.
struct TextVisitor<T> {
    expecting: &'static str,
    parse: fn(&str) -> Result<T, String>,
}

impl<T> de::Visitor<'_> for TextVisitor<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<T, E> {
        (self.parse)(value).map_err(E::custom)
    }
}

/// `true` when the seconds field of the time after the date is `60`. The
/// time follows the first `T`, `t` or space; its first six digits are
/// `HHMMSS` in both the extended (`23:59:60`) and the basic (`235960`) form.
fn is_leap_second(text: &str) -> bool {
    let Some(separator) = text.find(['T', 't', ' ']) else {
        return false;
    };
    let digits: Vec<u8> = text[separator + 1..]
        .bytes()
        .take_while(|b| b.is_ascii_digit() || *b == b':')
        .filter(u8::is_ascii_digit)
        .take(6)
        .collect();
    digits.get(4..6) == Some(b"60".as_slice())
}

/// UTC instants as RFC 3339 strings.
pub(crate) mod rfc3339 {
    use jiff::Timestamp;
    use serde::{Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        value: &Timestamp,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(crate) fn parse(text: &str) -> Result<Timestamp, String> {
        if super::is_leap_second(text) {
            return Err(format!(
                "{text:?} is a leap second, which an instant here cannot represent"
            ));
        }
        text.parse().map_err(|e: jiff::Error| e.to_string())
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Timestamp, D::Error> {
        deserializer.deserialize_str(super::TextVisitor {
            expecting: "an RFC 3339 instant as a string, such as \"2026-06-01T12:00:00Z\"",
            parse,
        })
    }

    /// Carries this representation through `Option`'s own impls.
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(transparent)]
    pub(super) struct Ts(#[serde(with = "self")] pub(super) Timestamp);
}

/// [`rfc3339`] for an optional instant.
pub(crate) mod rfc3339_option {
    use super::rfc3339::Ts;
    use jiff::Timestamp;
    use serde::{Deserialize, Deserializer, Serializer};

    #[expect(
        clippy::ref_option,
        reason = "the signature `serde(with)` requires of a serialize function"
    )]
    pub(crate) fn serialize<S: Serializer>(
        value: &Option<Timestamp>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(instant) => serializer.serialize_some(&Ts(*instant)),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Timestamp>, D::Error> {
        Ok(Option::<Ts>::deserialize(deserializer)?.map(|w| w.0))
    }
}

/// Calendar dates as ISO 8601 strings (`2026-06-01`).
pub(crate) mod iso_date {
    use jiff::civil::Date;
    use serde::{Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(value: &Date, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Date, D::Error> {
        deserializer.deserialize_str(super::TextVisitor {
            expecting: "an ISO 8601 date as a string, such as \"2026-06-01\"",
            parse,
        })
    }

    /// `YYYY-MM-DD` only: `jiff` also reads a date out of a date-time and drops
    /// the time, which may lie on another day.
    pub(crate) fn parse(text: &str) -> Result<Date, String> {
        let shape = text.len() == 10
            && text.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            });
        if !shape {
            return Err(format!("{text:?} is not a date in the form 2026-06-01"));
        }
        text.parse().map_err(|e: jiff::Error| e.to_string())
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(transparent)]
    pub(super) struct Day(#[serde(with = "self")] pub(super) Date);
}

/// [`iso_date`] for an optional date.
pub(crate) mod iso_date_option {
    use super::iso_date::Day;
    use jiff::civil::Date;
    use serde::{Deserialize, Deserializer, Serializer};

    #[expect(
        clippy::ref_option,
        reason = "the signature `serde(with)` requires of a serialize function"
    )]
    pub(crate) fn serialize<S: Serializer>(
        value: &Option<Date>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(date) => serializer.serialize_some(&Day(*date)),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Date>, D::Error> {
        Ok(Option::<Day>::deserialize(deserializer)?.map(|w| w.0))
    }
}

/// Elapsed time as an ISO 8601 duration string (`"PT23H"`, `"-PT1M30S"`),
/// exact to the nanosecond.
pub(crate) mod duration {
    use jiff::SignedDuration;
    use serde::{Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        value: &SignedDuration,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<SignedDuration, D::Error> {
        deserializer.deserialize_str(super::TextVisitor {
            expecting: "an ISO 8601 duration as a string, such as \"PT23H\"",
            parse: |text| text.parse().map_err(|e: jiff::Error| e.to_string()),
        })
    }
}

/// Quantities as their exact decimal string, in **every** format.
///
/// Reading asks for a string, so a JSON number is a type error rather than a
/// trip through `f64`, and parses with
/// [`from_str_exact`](rust_decimal::Decimal::from_str_exact), so excess digits
/// are refused rather than rounded.
///
/// Not `rust_decimal`'s `serde` features: Cargo features unify across the
/// build graph, so `serde-str`/`serde-float` set anywhere would change these
/// quantities' format.
pub(crate) mod decimal {
    use core::fmt;
    use rust_decimal::Decimal;
    use serde::{Deserializer, Serializer, de};

    pub(crate) fn serialize<S: Serializer>(
        value: &Decimal,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        // `collect_str` lets the serialiser render `Display` without an
        // intermediate `String`.
        serializer.collect_str(value)
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Decimal, D::Error> {
        deserializer.deserialize_str(DecimalVisitor)
    }

    struct DecimalVisitor;

    impl de::Visitor<'_> for DecimalVisitor {
        type Value = Decimal;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an exact decimal quantity as a string, such as \"12.345\"")
        }

        fn visit_str<E: de::Error>(self, value: &str) -> Result<Decimal, E> {
            // `rust_decimal` skips digit separators; a quantity has none.
            Some(value)
                .filter(|v| !v.contains('_'))
                .and_then(|v| Decimal::from_str_exact(v).ok())
                .ok_or_else(|| E::invalid_value(de::Unexpected::Str(value), &self))
        }
    }

    /// Carries this representation through `serde`'s container impls (the
    /// option, sequence, array and map modules below).
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(transparent)]
    pub(super) struct Dec(#[serde(with = "self")] pub(super) Decimal);
}

/// [`decimal`] for an optional quantity.
pub(crate) mod decimal_option {
    use super::decimal::Dec;
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer, Serializer};

    #[expect(
        clippy::ref_option,
        reason = "the signature `serde(with)` requires of a serialize function"
    )]
    pub(crate) fn serialize<S: Serializer>(
        value: &Option<Decimal>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(quantity) => serializer.serialize_some(&Dec(*quantity)),
            None => serializer.serialize_none(),
        }
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Decimal>, D::Error> {
        Ok(Option::<Dec>::deserialize(deserializer)?.map(|d| d.0))
    }
}

/// [`decimal`] for a sequence of quantities.
pub(crate) mod decimal_vec {
    use super::decimal::Dec;
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S: Serializer>(
        values: &[Decimal],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(values.iter().map(|&q| Dec(q)))
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<Decimal>, D::Error> {
        Ok(Vec::<Dec>::deserialize(deserializer)?
            .into_iter()
            .map(|d| d.0)
            .collect())
    }
}

/// [`decimal`] for a fixed-length array of quantities.
pub(crate) mod decimal_array {
    use super::decimal::Dec;
    use core::fmt;
    use rust_decimal::Decimal;
    use serde::ser::SerializeTuple;
    use serde::{Deserializer, Serializer, de};

    // A tuple, as `[T; N]`'s own impls spell it, so a binary format omits the
    // length; both halves must agree or postcard misreads the count.
    pub(crate) fn serialize<S: Serializer, const N: usize>(
        values: &[Decimal; N],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let mut tuple = serializer.serialize_tuple(N)?;
        for quantity in values {
            tuple.serialize_element(&Dec(*quantity))?;
        }
        tuple.end()
    }

    pub(crate) fn deserialize<'de, D: Deserializer<'de>, const N: usize>(
        deserializer: D,
    ) -> Result<[Decimal; N], D::Error> {
        deserializer.deserialize_tuple(N, ArrayVisitor::<N>)
    }

    struct ArrayVisitor<const N: usize>;

    impl<'de, const N: usize> de::Visitor<'de> for ArrayVisitor<N> {
        type Value = [Decimal; N];

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "{N} exact decimal quantities, each a string")
        }

        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut values = [Decimal::ZERO; N];
            for (index, slot) in values.iter_mut().enumerate() {
                *slot = seq
                    .next_element::<Dec>()?
                    .ok_or_else(|| de::Error::invalid_length(index, &self))?
                    .0;
            }
            Ok(values)
        }
    }
}

/// Read an identity-keyed map without losing repeated entries.
pub(crate) fn unique_map<'de, K, V, D>(de: D) -> Result<std::collections::BTreeMap<K, V>, D::Error>
where
    K: serde::Deserialize<'de> + Ord,
    V: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    use serde::de::{Error, MapAccess, Visitor};
    use std::{collections::BTreeMap, fmt, marker::PhantomData};

    struct Entries<K, V>(PhantomData<(K, V)>);
    impl<'de, K: serde::Deserialize<'de> + Ord, V: serde::Deserialize<'de>> Visitor<'de>
        for Entries<K, V>
    {
        type Value = BTreeMap<K, V>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map of distinct identities")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Self::Value, A::Error> {
            let mut values = BTreeMap::new();
            while let Some((id, value)) = entries.next_entry()? {
                if values.insert(id, value).is_some() {
                    return Err(A::Error::custom("repeated identity"));
                }
            }
            Ok(values)
        }
    }

    de.deserialize_map(Entries(PhantomData))
}

/// [`decimal`] for a map of quantities, refusing a repeated key.
pub(crate) mod decimal_map {
    use super::decimal::Dec;
    use rust_decimal::Decimal;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    pub(crate) fn serialize<K: Serialize, S: Serializer>(
        values: &BTreeMap<K, Decimal>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_map(values.iter().map(|(key, &q)| (key, Dec(q))))
    }

    pub(crate) fn deserialize<'de, K: Deserialize<'de> + Ord, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<BTreeMap<K, Decimal>, D::Error> {
        Ok(super::unique_map(deserializer)?
            .into_iter()
            .map(|(key, Dec(d))| (key, d))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::{decimal, is_leap_second, iso_date};
    use serde::de::IntoDeserializer;
    use serde::de::value::{Error, StrDeserializer};

    #[test]
    fn a_leap_second_is_found_in_both_forms_and_only_in_the_seconds() {
        assert!(is_leap_second("2016-12-31T23:59:60Z"));
        assert!(is_leap_second("2016-12-31 23:59:60.5+00:00"));
        assert!(is_leap_second("20161231T235960Z"));
        assert!(!is_leap_second("2016-12-31T23:59:59Z"));
        assert!(!is_leap_second("2016-12-31T23:59Z"));
        assert!(!is_leap_second("2016-12-31T23:59:06Z"));
        assert!(!is_leap_second("2016-12-31"));
    }

    /// A time of day is not dropped and a digit separator not skipped.
    #[test]
    fn dates_and_quantities_have_one_spelling() {
        assert_eq!(
            iso_date::parse("2026-06-01"),
            Ok(jiff::civil::date(2026, 6, 1))
        );
        for text in [
            "2026-06-01T23:30:00",
            "2026-06-01 23:30",
            "20260601",
            "2026-13-01",
            " 2026-06-1",
        ] {
            assert!(iso_date::parse(text).is_err(), "{text}");
        }
        let quantity = |text: &'static str| {
            let de: StrDeserializer<'_, Error> = text.into_deserializer();
            decimal::deserialize(de)
        };
        assert_eq!(quantity("1000.5"), Ok(crate::dec!(1000.5)));
        assert!(quantity("1_000.5").is_err());
    }
}
