//! Fixed-seed property tests.

#![cfg(feature = "bson")]

mod bson_support;

use std::collections::BTreeSet;

use bson_support::{Rng, random_document};
use pawells_core::bson::{
    BsonDocument, BsonValue, Limits, PathSet, decode, encode, paths, remove_paths, retain_paths,
    validate,
};

const CASES: usize = 300;

fn limits() -> Limits {
    Limits::default()
}

#[test]
fn round_trip_and_canonical_bytes() {
    let mut rng = Rng::new(0xA11CE);
    for _ in 0..CASES {
        let document = random_document(&mut rng);
        let bytes = encode(&document, &limits()).unwrap();
        assert!(validate(&bytes, &limits()).is_ok());
        let decoded = decode(&bytes, &limits()).unwrap();
        assert_eq!(decoded, document);
        assert_eq!(encode(&decoded, &limits()).unwrap(), bytes);
    }
}

#[test]
fn insertion_order_does_not_change_the_bytes() {
    let mut rng = Rng::new(7);
    for _ in 0..CASES {
        let document = random_document(&mut rng);
        let mut reversed = BsonDocument::new();
        for (key, value) in document.iter().collect::<Vec<_>>().into_iter().rev() {
            reversed.insert_field(key.clone(), value.clone()).unwrap();
        }
        assert_eq!(
            encode(&document, &limits()).unwrap(),
            encode(&reversed, &limits()).unwrap()
        );
    }
}

#[test]
fn mutated_bytes_are_rejected_or_stay_canonical() {
    let mut rng = Rng::new(0xBEEF);
    for _ in 0..60 {
        let original = encode(&random_document(&mut rng), &limits()).unwrap();
        for position in 0..original.len() {
            for _ in 0..3 {
                let mut mutated = original.clone();
                let replacement = rng.below(256) as u8;
                mutated[position] = replacement;
                let decoded = decode(&mutated, &limits());
                assert_eq!(decoded.is_ok(), validate(&mutated, &limits()).is_ok());
                if let Ok(document) = decoded {
                    // Accepted input is already canonical: no normalisation.
                    assert_eq!(encode(&document, &limits()).unwrap(), mutated);
                }
            }
        }
    }
}

#[test]
fn truncations_and_extensions_never_decode() {
    let mut rng = Rng::new(99);
    for _ in 0..60 {
        let bytes = encode(&random_document(&mut rng), &limits()).unwrap();
        for cut in 0..bytes.len() {
            assert!(decode(&bytes[..cut], &limits()).is_err());
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(decode(&longer, &limits()).is_err());
    }
}

#[test]
fn random_garbage_never_panics() {
    let mut rng = Rng::new(1234);
    for _ in 0..2000 {
        let length = rng.below(64);
        let mut bytes: Vec<u8> = (0..length).map(|_| rng.below(256) as u8).collect();
        if length >= 4 {
            // Make the prefix plausible so the walk goes deeper.
            let prefix = i32::try_from(length).unwrap().to_le_bytes();
            bytes[..4].copy_from_slice(&prefix);
            bytes[length - 1] = 0;
        }
        // decode and validate give the same verdict and the same error.
        let verdict = validate(&bytes, &limits());
        let decoded = decode(&bytes, &limits());
        assert_eq!(decoded.as_ref().err(), verdict.as_ref().err(), "{bytes:?}");
        if let Ok(document) = &decoded {
            assert_eq!(encode(document, &limits()).as_ref(), Ok(&bytes));
        }
        // The path operations agree with each other, and reject at least
        // what validate rejects.
        let listed = paths(&bytes, &limits());
        let set = PathSet::from_paths(["a", "b[]"]).unwrap();
        for projected in [
            retain_paths(&bytes, &PathSet::new(), &limits()),
            retain_paths(&bytes, &set, &limits()),
            remove_paths(&bytes, &set, &limits()),
        ] {
            assert_eq!(projected.as_ref().err(), listed.as_ref().err(), "{bytes:?}");
            if let Ok(out) = projected {
                assert!(out.len() <= bytes.len());
                assert!(validate(&out, &limits()).is_ok());
            }
        }
        if verdict.is_err() {
            assert!(listed.is_err(), "{bytes:?}");
        }
    }
}

fn subset(rng: &mut Rng, all: &[String]) -> PathSet {
    let mut set = PathSet::new();
    for path in all {
        if rng.chance(3) {
            set.insert(path).unwrap();
        }
    }
    set.insert("not.there[].at.all").unwrap();
    set
}

#[test]
fn path_operations_are_canonical_idempotent_subsets() {
    let mut rng = Rng::new(0xFACE);
    for _ in 0..CASES {
        let bytes = encode(&random_document(&mut rng), &limits()).unwrap();
        let all = paths(&bytes, &limits()).unwrap();
        let input: BTreeSet<&String> = all.iter().collect();
        let set = subset(&mut rng, &all);

        for retain in [true, false] {
            let apply = |from: &[u8]| {
                if retain {
                    retain_paths(from, &set, &limits()).unwrap()
                } else {
                    remove_paths(from, &set, &limits()).unwrap()
                }
            };
            let once = apply(&bytes);
            // Canonical: accepted by the strict decoder and re-encodes to itself.
            let decoded = decode(&once, &limits()).unwrap();
            assert_eq!(encode(&decoded, &limits()).unwrap(), once);
            // Idempotent.
            assert_eq!(apply(&once), once);
            // Path-subset of the input.
            for path in paths(&once, &limits()).unwrap() {
                assert!(input.contains(&path), "{path} not in input");
            }
        }
    }
}

#[test]
fn retaining_every_path_is_the_identity_and_removing_every_path_empties() {
    let mut rng = Rng::new(31337);
    for _ in 0..CASES {
        let bytes = encode(&random_document(&mut rng), &limits()).unwrap();
        let all = PathSet::from_paths(paths(&bytes, &limits()).unwrap()).unwrap();
        assert_eq!(retain_paths(&bytes, &all, &limits()).unwrap(), bytes);
        let emptied = remove_paths(&bytes, &all, &limits()).unwrap();
        assert_eq!(emptied, [5, 0, 0, 0, 0]);
        assert_eq!(
            retain_paths(&bytes, &PathSet::new(), &limits()).unwrap(),
            [5, 0, 0, 0, 0]
        );
    }
}

#[test]
fn retain_and_remove_split_the_top_level() {
    let mut rng = Rng::new(5);
    for _ in 0..CASES {
        let document = random_document(&mut rng);
        let bytes = encode(&document, &limits()).unwrap();
        let top: Vec<&String> = document.iter().map(|(key, _)| key).collect();
        let chosen: Vec<&&String> = top.iter().filter(|_| rng.chance(2)).collect();
        let set = PathSet::from_paths(chosen.iter().map(|key| key.as_str())).unwrap();
        let kept = decode(&retain_paths(&bytes, &set, &limits()).unwrap(), &limits()).unwrap();
        let rest = decode(&remove_paths(&bytes, &set, &limits()).unwrap(), &limits()).unwrap();
        for (key, value) in &document {
            let in_set = set.contains(key);
            assert_eq!(kept.get(key), in_set.then_some(value));
            assert_eq!(rest.get(key), (!in_set).then_some(value));
        }
    }
}

#[test]
fn encode_respects_limits_it_decodes_under() {
    let mut rng = Rng::new(77);
    for _ in 0..CASES {
        let document = random_document(&mut rng);
        let full = encode(&document, &limits()).unwrap();
        let tight = limits().with_max_bytes(full.len());
        assert_eq!(encode(&document, &tight).unwrap(), full);
        assert!(decode(&full, &tight).is_ok());
        let tighter = limits().with_max_bytes(full.len() - 1);
        assert!(encode(&document, &tighter).is_err());
        assert!(decode(&full, &tighter).is_err());
    }
}

#[test]
fn a_non_finite_double_is_never_encoded() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let document = BsonDocument::new()
            .with_field("d", BsonValue::Double(bad))
            .unwrap();
        assert!(encode(&document, &limits()).is_err());
    }
}
