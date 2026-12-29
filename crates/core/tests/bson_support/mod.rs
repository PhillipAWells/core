//! Shared helpers: a fixed-seed generator and a random document builder.
#![allow(
    dead_code,
    reason = "shared by several test binaries; each uses a different subset"
)]

use pawells_core::bson::{BsonDocument, BsonValue};

/// Decodes a hex string (two digits per byte) into bytes.
pub fn from_hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// SplitMix64: deterministic, seedable, no dependencies.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next_u64() % u64::try_from(bound).unwrap()).unwrap()
    }

    pub fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }
}

const KEYS: &[&str] = &[
    "a", "b", "c", "id", "name", "items", "price", "Z", "z", "é", "☃", "k1", "k10", "a[", "x]",
    "x[]y",
];

fn text(rng: &mut Rng) -> String {
    let alphabet = ['a', 'b', 'é', '☃', '\0', ' ', '0', '𝄞'];
    (0..rng.below(8))
        .map(|_| alphabet[rng.below(alphabet.len())])
        .collect()
}

fn integer(rng: &mut Rng) -> i64 {
    match rng.below(6) {
        0 => i64::from(i32::MIN),
        1 => i64::from(i32::MAX),
        2 => i64::from(i32::MIN) - 1,
        3 => i64::from(i32::MAX) + 1,
        4 => i64::try_from(rng.next_u64() >> 1).unwrap() - i64::MAX / 2,
        _ => i64::try_from(rng.below(100)).unwrap() - 50,
    }
}

fn finite_double(rng: &mut Rng) -> f64 {
    loop {
        let value = f64::from_bits(rng.next_u64());
        if value.is_finite() {
            return value;
        }
    }
}

fn value(rng: &mut Rng, depth: usize) -> BsonValue {
    let kinds = if depth >= 5 { 7 } else { 9 };
    match rng.below(kinds) {
        0 => BsonValue::Null,
        1 => BsonValue::Bool(rng.chance(2)),
        2 => BsonValue::Int(integer(rng)),
        3 => BsonValue::Double(finite_double(rng)),
        4 => BsonValue::String(text(rng)),
        5 => BsonValue::Binary((0..rng.below(6)).map(|_| rng.below(256) as u8).collect()),
        6 => BsonValue::DateTime(integer(rng)),
        7 => BsonValue::Array((0..rng.below(4)).map(|_| value(rng, depth + 1)).collect()),
        _ => BsonValue::Document(document(rng, depth + 1)),
    }
}

pub fn document(rng: &mut Rng, depth: usize) -> BsonDocument {
    let mut document = BsonDocument::new();
    for _ in 0..rng.below(5) {
        let key = KEYS[rng.below(KEYS.len())];
        document.insert_field(key, value(rng, depth)).unwrap();
    }
    document
}

pub fn random_document(rng: &mut Rng) -> BsonDocument {
    document(rng, 0)
}
