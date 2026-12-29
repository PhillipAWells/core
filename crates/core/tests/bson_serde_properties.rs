//! Fixed-seed property tests of the typed layer (feature `serde`).
#![cfg(feature = "bson-serde")]

mod bson_support;
mod bson_typed_support;

use std::collections::{BTreeMap, HashMap};
use std::mem::discriminant;

use bson_support::{Rng, random_document};
use bson_typed_support::{HashMapped, Sample, TreeMapped, map_content, sample};
use pawells_core::bson::{
    BsonDocument, BsonValue, Limits, decode, encode, from_document, from_slice, from_value,
    to_document, to_value, to_vec, validate,
};

const CASES: usize = 400;
const SEED_DOCUMENTS: u64 = 0x5E2D_E001;
const SEED_VALUES: u64 = 0x5E2D_E002;
const SEED_SAMPLES: u64 = 0x5E2D_E003;
const SEED_MAPS: u64 = 0x5E2D_E004;
const SEED_MUTATIONS: u64 = 0x5E2D_E005;

fn limits() -> Limits {
    Limits::default()
}

#[test]
fn document_laws() {
    let mut rng = Rng::new(SEED_DOCUMENTS);
    for _ in 0..CASES {
        let document = random_document(&mut rng);
        let bytes = encode(&document, &limits()).unwrap();
        assert_eq!(to_vec(&document, &limits()).unwrap(), bytes);
        let borrowed = from_slice::<BsonDocument>(&bytes, &limits()).unwrap();
        assert_eq!(borrowed, decode(&bytes, &limits()).unwrap());
        assert_eq!(borrowed, document);
        let tree: BsonDocument = from_document(&document, &limits()).unwrap();
        assert_eq!(tree, document);
        assert_eq!(to_document(&document, &limits()).unwrap(), document);
    }
}

#[test]
fn value_laws() {
    let mut rng = Rng::new(SEED_VALUES);
    for _ in 0..CASES {
        let document = random_document(&mut rng);
        for field in document.fields().values() {
            assert_eq!(to_value(field, &limits()).unwrap(), *field);
            assert_eq!(from_value::<BsonValue>(field, &limits()).unwrap(), *field);
        }
        let value = BsonValue::Document(document);
        assert_eq!(to_value(&value, &limits()).unwrap(), value);
        assert_eq!(from_value::<BsonValue>(&value, &limits()).unwrap(), value);
    }
}

#[test]
fn typed_samples_round_trip_on_both_read_paths() {
    let mut rng = Rng::new(SEED_SAMPLES);
    for _ in 0..CASES {
        let sample = sample(&mut rng);
        let bytes = to_vec(&sample, &limits()).unwrap();
        assert!(validate(&bytes, &limits()).is_ok());
        assert_eq!(from_slice::<Sample>(&bytes, &limits()).unwrap(), sample);

        let decoded = decode(&bytes, &limits()).unwrap();
        assert_eq!(encode(&decoded, &limits()).unwrap(), bytes);
        assert_eq!(
            from_document::<Sample>(&decoded, &limits()).unwrap(),
            sample
        );
        assert_eq!(to_document(&sample, &limits()).unwrap(), decoded);

        let value = to_value(&sample, &limits()).unwrap();
        assert_eq!(from_value::<Sample>(&value, &limits()).unwrap(), sample);
    }
}

#[test]
fn hash_map_and_btree_map_give_equal_bytes() {
    let mut rng = Rng::new(SEED_MAPS);
    for _ in 0..CASES {
        let content = map_content(&mut rng);
        let tree = TreeMapped {
            map: content.iter().cloned().collect::<BTreeMap<_, _>>(),
        };
        let hash = HashMapped {
            map: content.iter().cloned().collect::<HashMap<_, _>>(),
        };
        let tree_bytes = to_vec(&tree, &limits()).unwrap();
        assert_eq!(tree_bytes, to_vec(&hash, &limits()).unwrap());
        assert!(validate(&tree_bytes, &limits()).is_ok());
        assert_eq!(
            from_slice::<HashMapped>(&tree_bytes, &limits()).unwrap(),
            hash
        );
        assert_eq!(
            from_slice::<TreeMapped>(&tree_bytes, &limits()).unwrap(),
            tree
        );
    }
}

#[test]
fn mutated_bytes_never_panic_and_accepted_ones_agree_with_decode() {
    let mut rng = Rng::new(SEED_MUTATIONS);
    let mut accepted = 0usize;
    for _ in 0..CASES * 10 {
        let original = to_vec(&sample(&mut rng), &limits()).unwrap();
        let mut mutated = original;
        match rng.below(3) {
            0 => {
                let at = rng.below(mutated.len());
                mutated[at] = u8::try_from(rng.below(256)).unwrap();
            }
            1 => {
                let at = rng.below(mutated.len());
                mutated.remove(at);
            }
            _ => mutated.truncate(rng.below(mutated.len())),
        }

        let decoded = decode(&mutated, &limits());
        assert_eq!(decoded.is_ok(), validate(&mutated, &limits()).is_ok());
        let document = from_slice::<BsonDocument>(&mutated, &limits());
        assert_eq!(document, decoded, "borrowing path agrees with decode");

        let typed = from_slice::<Sample>(&mutated, &limits());
        match decoded {
            Err(error) => assert_eq!(typed.unwrap_err(), error),
            Ok(decoded) => {
                accepted += 1;
                assert_eq!(encode(&decoded, &limits()).unwrap(), mutated);
                match (typed, from_document::<Sample>(&decoded, &limits())) {
                    (Ok(a), Ok(b)) => assert_eq!(a, b),
                    (Err(a), Err(b)) => assert_eq!(discriminant(&a), discriminant(&b)),
                    (a, b) => panic!("read paths disagree: {a:?} vs {b:?}"),
                }
            }
        }
    }
    assert!(accepted > 0, "some mutations stay valid");
}
