//! Shared typed samples and their seeded generator for the serde property tests.
#![allow(
    dead_code,
    reason = "shared by several test binaries; each uses a different subset"
)]

use std::collections::{BTreeMap, HashMap};

use pawells_core::bson::DateTime;
use serde::{Deserialize, Serialize};

use crate::bson_support::Rng;

/// An enum with all four variant kinds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Unit,
    Newtype(i64),
    Tuple(i32, String),
    Struct { flag: bool, note: Option<String> },
}

/// A struct mixing the supported field kinds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub wide: i64,
    pub small: u8,
    pub narrow: i32,
    pub float: f64,
    pub text: String,
    pub flag: bool,
    pub some: Option<i64>,
    pub none: Option<String>,
    pub list: Vec<i32>,
    pub tree: BTreeMap<String, i64>,
    pub hash: HashMap<String, i64>,
    pub when: DateTime,
    #[serde(with = "pawells_core::bson::bytes")]
    pub blob: Vec<u8>,
    pub kind: Kind,
}

/// The same content held in a `BTreeMap`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TreeMapped {
    pub map: BTreeMap<String, i64>,
}

/// The same content held in a `HashMap`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HashMapped {
    pub map: HashMap<String, i64>,
}

fn int(rng: &mut Rng) -> i64 {
    match rng.below(5) {
        0 => i64::from(i32::MIN) - 1,
        1 => i64::from(i32::MAX) + 1,
        2 => i64::try_from(rng.next_u64() >> 1).unwrap() - i64::MAX / 2,
        3 => i64::MIN,
        _ => i64::try_from(rng.below(200)).unwrap() - 100,
    }
}

fn int32(rng: &mut Rng) -> i32 {
    i32::try_from(int(rng) >> 33).unwrap()
}

fn float(rng: &mut Rng) -> f64 {
    loop {
        let value = f64::from_bits(rng.next_u64());
        if value.is_finite() {
            return value;
        }
    }
}

fn text(rng: &mut Rng) -> String {
    let alphabet = ['a', 'b', 'é', '☃', '\0', ' ', '0', '𝄞'];
    (0..rng.below(8))
        .map(|_| alphabet[rng.below(alphabet.len())])
        .collect()
}

fn maybe<T>(rng: &mut Rng, make: impl FnOnce(&mut Rng) -> T) -> Option<T> {
    if rng.chance(2) { Some(make(rng)) } else { None }
}

/// Valid-key map content (duplicates allowed; later entries win on collect).
pub fn map_content(rng: &mut Rng) -> Vec<(String, i64)> {
    (0..rng.below(8))
        .map(|_| (format!("k{}", rng.below(12)), int(rng)))
        .collect()
}

fn kind(rng: &mut Rng) -> Kind {
    match rng.below(4) {
        0 => Kind::Unit,
        1 => Kind::Newtype(int(rng)),
        2 => Kind::Tuple(int32(rng), text(rng)),
        _ => Kind::Struct {
            flag: rng.chance(2),
            note: maybe(rng, text),
        },
    }
}

pub fn sample(rng: &mut Rng) -> Sample {
    Sample {
        wide: int(rng),
        small: u8::try_from(rng.below(256)).unwrap(),
        narrow: int32(rng),
        float: float(rng),
        text: text(rng),
        flag: rng.chance(2),
        some: maybe(rng, int),
        none: maybe(rng, text),
        list: (0..rng.below(6)).map(|_| int32(rng)).collect(),
        tree: map_content(rng).into_iter().collect(),
        hash: map_content(rng).into_iter().collect(),
        when: DateTime::from_millis(int(rng)),
        blob: (0..rng.below(9))
            .map(|_| u8::try_from(rng.below(256)).unwrap())
            .collect(),
        kind: kind(rng),
    }
}
