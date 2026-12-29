//! Adversarial input shapes: nesting past the depth ceiling, many elements,
//! huge declared lengths, and a fixed-seed differential run that feeds the
//! same bytes to every entry point.

#![cfg(feature = "bson")]

mod bson_support;

use bson_support::{Rng, random_document};
use pawells_core::bson::{
    BsonDocument, BsonError, BsonValue, Limits, MAX_DEPTH_CEILING, PathSet, decode, encode, paths,
    remove_paths, retain_paths, validate,
};

/// Limits whose `max_depth` asks for no bound at all.
fn unbounded_depth() -> Limits {
    Limits::default().with_max_depth(usize::MAX)
}

/// `{"d": {"d": ... {}}}` with `levels` levels (the root is level 1), built
/// as bytes in one pass: every wrapper adds 8 bytes around the next level.
fn nested_bytes(levels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(levels * 8);
    for level in (2..=levels).rev() {
        let length = i32::try_from(5 + 8 * (level - 1)).unwrap();
        out.extend_from_slice(&length.to_le_bytes());
        out.extend_from_slice(&[0x03, b'd', 0]);
    }
    out.extend_from_slice(&[5, 0, 0, 0, 0]);
    out.extend(std::iter::repeat_n(0, levels.saturating_sub(1)));
    out
}

/// The same shape as a tree, built iteratively.
fn nested_document(levels: usize) -> BsonDocument {
    let mut current = BsonDocument::new();
    for _ in 1..levels {
        current = BsonDocument::new()
            .with_field("d", BsonValue::Document(current))
            .unwrap();
    }
    current
}

/// The error every byte-level entry point reports for input nested deeper
/// than the ceiling: the type byte of the first element beyond it.
fn beyond_ceiling() -> BsonError {
    BsonError::DepthExceeded {
        offset: Some(7 * (MAX_DEPTH_CEILING - 1) + 4),
    }
}

#[test]
fn nested_bytes_are_canonical() {
    for levels in [1, 2, 5] {
        let bytes = nested_bytes(levels);
        assert_eq!(
            encode(&nested_document(levels), &Limits::default()).unwrap(),
            bytes
        );
    }
}

#[test]
fn byte_entry_points_stop_at_the_ceiling_whatever_max_depth_says() {
    let limits = unbounded_depth();
    let at = nested_bytes(MAX_DEPTH_CEILING);
    assert!(validate(&at, &limits).is_ok());
    assert!(decode(&at, &limits).is_ok());
    assert!(paths(&at, &limits).is_ok());

    for levels in [MAX_DEPTH_CEILING + 1, 10_000] {
        let deep = nested_bytes(levels);
        let set = PathSet::from_paths(["d.d"]).unwrap();
        assert_eq!(validate(&deep, &limits), Err(beyond_ceiling()));
        assert_eq!(decode(&deep, &limits), Err(beyond_ceiling()));
        assert_eq!(paths(&deep, &limits), Err(beyond_ceiling()));
        assert_eq!(retain_paths(&deep, &set, &limits), Err(beyond_ceiling()));
        assert_eq!(remove_paths(&deep, &set, &limits), Err(beyond_ceiling()));
    }
}

#[test]
fn encode_stops_at_the_ceiling_whatever_max_depth_says() {
    let limits = unbounded_depth();
    assert_eq!(
        encode(&nested_document(MAX_DEPTH_CEILING), &limits).unwrap(),
        nested_bytes(MAX_DEPTH_CEILING)
    );
    assert!(matches!(
        encode(&nested_document(MAX_DEPTH_CEILING + 1), &limits),
        Err(BsonError::DepthExceeded { offset: Some(_) })
    ));
}

#[test]
fn paths_at_the_ceiling_with_the_longest_keys_fit_a_path_set() {
    // Every level carries a 256-byte key, the longest a key may be.
    let key = "k".repeat(256);
    let mut current = BsonDocument::new()
        .with_field(key.as_str(), BsonValue::Null)
        .unwrap();
    for _ in 2..=MAX_DEPTH_CEILING {
        current = BsonDocument::new()
            .with_field(key.as_str(), BsonValue::Document(current))
            .unwrap();
    }
    let limits = unbounded_depth();
    let bytes = encode(&current, &limits).unwrap();
    let all = paths(&bytes, &limits).unwrap();
    let longest = all.iter().map(String::len).max().unwrap();
    // One key per level and a `.` between levels: far beyond 4096 bytes.
    assert_eq!(longest, 256 * MAX_DEPTH_CEILING + (MAX_DEPTH_CEILING - 1));
    let set = PathSet::from_paths(&all).unwrap();
    assert_eq!(retain_paths(&bytes, &set, &limits).unwrap(), bytes);
    assert_eq!(
        remove_paths(&bytes, &set, &limits).unwrap(),
        [5, 0, 0, 0, 0]
    );
}

/// A chain of `levels - 1` documents under 256-byte keys whose innermost
/// document is `leaf`.
fn under_long_keys(levels: usize, leaf: BsonDocument) -> BsonDocument {
    let key = "k".repeat(256);
    let mut current = leaf;
    for _ in 1..levels {
        current = BsonDocument::new()
            .with_field(key.as_str(), BsonValue::Document(current))
            .unwrap();
    }
    current
}

#[test]
fn paths_of_a_wide_leaf_under_a_deep_long_prefix_are_bounded() {
    // About 8 KB of prefix at depth 31, then a leaf of distinct 2-byte keys:
    // every leaf path repeats the prefix, so the output would be thousands of
    // times the input without the bound.
    let mut leaf = BsonDocument::new();
    for index in 0..4096_u32 {
        let key = format!("{:02x}", index % 256) + &format!("{:02x}", index / 256);
        leaf = leaf.with_field(key.as_str(), BsonValue::Null).unwrap();
    }
    let limits = Limits::default();
    let bytes = encode(&under_long_keys(limits.max_depth, leaf), &limits).unwrap();
    assert_eq!(
        paths(&bytes, &limits),
        Err(BsonError::SizeExceeded { offset: None })
    );

    // A byte-level error after the point where the bound stops the listing
    // still wins.
    // The last leaf element ends before one terminator per level; its key is
    // the 4 bytes before its NUL.
    let mut broken = bytes.clone();
    let last_key = broken.len() - limits.max_depth - 5;
    broken[last_key] = b'$';
    let expected = validate(&broken, &limits).unwrap_err();
    assert!(matches!(
        expected,
        BsonError::InvalidKey { offset: Some(_) }
    ));
    assert_eq!(paths(&broken, &limits), Err(expected));
}

#[test]
fn paths_output_stays_within_the_bound_and_parses_as_a_path_set() {
    // A deep long prefix over a wide scalar array: the array elements share
    // one path, so the output stays small.
    let items = vec![BsonValue::Int(1); 60_000];
    let leaf = BsonDocument::new()
        .with_field("a", BsonValue::Array(items))
        .unwrap();
    let limits = Limits::default();
    // The array is one level below the leaf, at the depth limit.
    let bytes = encode(&under_long_keys(limits.max_depth - 1, leaf), &limits).unwrap();
    let all = paths(&bytes, &limits).unwrap();
    assert_eq!(all.len(), limits.max_depth);
    let total: usize = all.iter().map(String::len).sum();
    assert!(total <= bytes.len() * limits.max_depth);
    assert_eq!(PathSet::from_paths(&all).unwrap().len(), all.len());
}

/// `{"a": [null, null, ...]}` with `count` items, as bytes.
fn wide_array(count: usize) -> Vec<u8> {
    let mut items = Vec::new();
    for index in 0..count {
        items.push(0x0A);
        items.extend_from_slice(index.to_string().as_bytes());
        items.push(0);
    }
    let array_length = i32::try_from(items.len() + 5).unwrap();
    let mut body = vec![0x04, b'a', 0];
    body.extend_from_slice(&array_length.to_le_bytes());
    body.extend_from_slice(&items);
    body.push(0);
    let length = i32::try_from(body.len() + 5).unwrap();
    let mut out = length.to_le_bytes().to_vec();
    out.extend_from_slice(&body);
    out.push(0);
    out
}

#[test]
fn many_elements_stop_at_max_elements_and_bound_the_output() {
    let count = 70_000;
    let bytes = wide_array(count);
    let limits = Limits::default();
    let expected = validate(&bytes, &limits).unwrap_err();
    assert!(matches!(
        expected,
        BsonError::SizeExceeded { offset: Some(_) }
    ));
    assert_eq!(decode(&bytes, &limits), Err(expected));
    assert_eq!(paths(&bytes, &limits), Err(expected));
    let set = PathSet::from_paths(["a"]).unwrap();
    assert_eq!(retain_paths(&bytes, &set, &limits), Err(expected));
    assert_eq!(remove_paths(&bytes, &set, &limits), Err(expected));

    // Under a large enough limit the output stays bounded by the input.
    let roomy = Limits::default().with_max_elements(count + 1);
    let document = decode(&bytes, &roomy).unwrap();
    match document.get("a") {
        Some(BsonValue::Array(items)) => assert_eq!(items.len(), count),
        other => panic!("array expected, got {other:?}"),
    }
    assert_eq!(paths(&bytes, &roomy).unwrap(), ["a", "a[]"]);
    assert_eq!(retain_paths(&bytes, &set, &roomy).unwrap(), bytes);
    assert!(remove_paths(&bytes, &set, &roomy).unwrap().len() <= bytes.len());
}

/// `{"a": <ty> <payload>}` with the outer length prefix fixed up.
fn one_element(ty: u8, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![ty, b'a', 0];
    body.extend_from_slice(payload);
    let length = i32::try_from(body.len() + 5).unwrap();
    let mut out = length.to_le_bytes().to_vec();
    out.extend_from_slice(&body);
    out.push(0);
    out
}

/// Whether an error is of the expected kind.
type KindCheck = dyn Fn(BsonError) -> bool;

#[test]
fn huge_declared_lengths_are_rejected_without_reading_them() {
    let limits = unbounded_depth();
    let max = i32::MAX.to_le_bytes();
    let negative = (-1_i32).to_le_bytes();
    let truncated = |error| matches!(error, BsonError::Truncated { offset: Some(_) });
    let malformed = |error| matches!(error, BsonError::Malformed { offset: Some(7) });
    let cases: [(Vec<u8>, &KindCheck); 6] = [
        // String, binary and container lengths far beyond the input.
        (one_element(0x02, &max), &truncated),
        (
            one_element(0x05, &[max.as_slice(), &[0]].concat()),
            &truncated,
        ),
        (one_element(0x03, &max), &truncated),
        (one_element(0x04, &max), &truncated),
        // Negative lengths.
        (one_element(0x02, &negative), &malformed),
        (one_element(0x03, &negative), &malformed),
    ];
    let set = PathSet::from_paths(["a"]).unwrap();
    for (bytes, expected_kind) in cases {
        let expected = validate(&bytes, &limits).unwrap_err();
        assert!(expected_kind(expected), "{expected:?}");
        assert_eq!(decode(&bytes, &limits), Err(expected), "{bytes:?}");
        assert_eq!(paths(&bytes, &limits), Err(expected), "{bytes:?}");
        assert_eq!(
            retain_paths(&bytes, &set, &limits),
            Err(expected),
            "{bytes:?}"
        );
        assert_eq!(
            remove_paths(&bytes, &set, &limits),
            Err(expected),
            "{bytes:?}"
        );
    }
    // A root that declares more than the input holds.
    let mut root = vec![0; 5];
    root[..4].copy_from_slice(&max);
    assert_eq!(
        validate(&root, &limits),
        Err(BsonError::Truncated { offset: Some(5) })
    );
}

/// Mutates `bytes` in place: overwrite, insert or delete at random offsets.
fn mutate(rng: &mut Rng, bytes: &mut Vec<u8>) {
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(bytes.len().max(1));
        match rng.below(3) {
            0 if !bytes.is_empty() => bytes[at] = rng.below(256) as u8,
            1 => bytes.insert(at.min(bytes.len()), rng.below(256) as u8),
            _ if !bytes.is_empty() => {
                bytes.remove(at);
            }
            _ => {}
        }
    }
}

/// Whether `error` is the path operations' extra rule (a key ending in `[]`).
fn bracket_rule(error: BsonError) -> bool {
    matches!(error, BsonError::InvalidKey { .. })
}

#[test]
fn every_entry_point_agrees_on_mutated_input() {
    let mut rng = Rng::new(0x5EED_F022);
    let limits = Limits::default()
        .with_max_depth(6)
        .with_max_elements(64)
        .with_max_bytes(4096);
    let set = PathSet::from_paths(["a", "b[]", "items[].price"]).unwrap();
    for _ in 0..3_000 {
        let mut bytes = encode(&random_document(&mut rng), &Limits::default()).unwrap();
        mutate(&mut rng, &mut bytes);
        let verdict = validate(&bytes, &limits);
        let decoded = decode(&bytes, &limits);
        assert_eq!(
            decoded.as_ref().map(|_| ()).map_err(|e| *e),
            verdict,
            "{bytes:?}"
        );
        if let Ok(document) = &decoded {
            // Accepted input is canonical: no normalisation.
            assert_eq!(encode(document, &limits).as_ref(), Ok(&bytes));
        }
        let listed = paths(&bytes, &limits);
        let retained = retain_paths(&bytes, &set, &limits);
        let removed = remove_paths(&bytes, &set, &limits);
        assert_eq!(listed.as_ref().err(), retained.as_ref().err(), "{bytes:?}");
        assert_eq!(listed.as_ref().err(), removed.as_ref().err(), "{bytes:?}");
        match (&verdict, &listed) {
            (Ok(()), Ok(_)) => {
                assert!(retained.unwrap().len() <= bytes.len());
                assert!(removed.unwrap().len() <= bytes.len());
            }
            (Ok(()), Err(error)) => assert!(bracket_rule(*error), "{error:?}"),
            (Err(_), Ok(_)) => panic!("paths accepted what validate rejects: {bytes:?}"),
            (Err(want), Err(got)) => assert!(want == got || bracket_rule(*got), "{bytes:?}"),
        }
        #[cfg(feature = "bson-serde")]
        typed::agrees(&bytes, &limits, &decoded);
    }
}

#[cfg(feature = "bson-serde")]
mod typed {
    use pawells_core::bson::{BsonDocument, BsonError, BsonValue, Limits, from_slice};

    /// `from_slice` into a tree gives exactly the verdict of `decode`.
    pub fn agrees(bytes: &[u8], limits: &Limits, decoded: &Result<BsonDocument, BsonError>) {
        let value = from_slice::<BsonValue>(bytes, limits);
        match decoded {
            Ok(document) => assert_eq!(value, Ok(BsonValue::Document(document.clone()))),
            Err(error) => assert_eq!(value, Err(*error)),
        }
    }
}

#[cfg(feature = "bson-serde")]
mod typed_limits {
    use pawells_core::bson::{
        BsonError, BsonValue, Limits, MAX_DEPTH_CEILING, from_document, from_slice, from_value,
        to_value, to_vec, validate,
    };
    use serde::de::IgnoredAny;
    use serde::{Deserialize, Deserializer};

    use super::{beyond_ceiling, nested_bytes, nested_document, unbounded_depth};

    #[test]
    fn typed_entry_points_stop_at_the_ceiling_whatever_max_depth_says() {
        let limits = unbounded_depth();
        let at = nested_document(MAX_DEPTH_CEILING);
        let deep = nested_document(MAX_DEPTH_CEILING + 1);
        let tree_error = BsonError::DepthExceeded { offset: None };

        // Write side.
        assert!(to_value(&at, &limits).is_ok());
        assert_eq!(to_value(&deep, &limits), Err(tree_error));
        assert_eq!(to_vec(&deep, &limits), Err(tree_error));

        // Tree read side.
        let deep_value = BsonValue::Document(deep.clone());
        assert!(from_document::<BsonValue>(&at, &limits).is_ok());
        assert_eq!(
            from_value::<BsonValue>(&deep_value, &limits),
            Err(tree_error)
        );
        assert_eq!(from_document::<BsonValue>(&deep, &limits), Err(tree_error));
        assert_eq!(
            from_document::<IgnoredAny>(&deep, &limits).map(|_| ()),
            Err(tree_error)
        );

        // Borrowing read side, with the byte offset `validate` reports.
        assert!(from_slice::<BsonValue>(&nested_bytes(MAX_DEPTH_CEILING), &limits).is_ok());
        for levels in [MAX_DEPTH_CEILING + 1, 10_000] {
            let bytes = nested_bytes(levels);
            assert_eq!(
                from_slice::<BsonValue>(&bytes, &limits),
                Err(beyond_ceiling())
            );
            assert_eq!(
                from_slice::<IgnoredAny>(&bytes, &limits).map(|_| ()),
                Err(beyond_ceiling())
            );
        }
    }

    /// A target whose `Deserialize` never calls the deserializer.
    #[derive(Debug)]
    struct Untouched;

    impl<'de> Deserialize<'de> for Untouched {
        fn deserialize<D: Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
            Ok(Untouched)
        }
    }

    #[test]
    fn a_target_that_reads_nothing_still_validates_the_whole_input() {
        let limits = Limits::default();
        // Valid input that was never read: every entry is left over.
        let bytes = nested_bytes(3);
        assert_eq!(
            from_slice::<Untouched>(&bytes, &limits).map(|_| ()),
            Err(BsonError::InvalidLength)
        );
        // The root is never closed by the target, even when it is empty.
        assert_eq!(
            from_slice::<Untouched>(&[5, 0, 0, 0, 0], &limits).map(|_| ()),
            Err(BsonError::InvalidLength)
        );
        // Invalid input reports the byte error, even though nothing was read.
        let deep = nested_bytes(40);
        assert_eq!(
            from_slice::<Untouched>(&deep, &limits).map(|_| ()),
            Err(validate(&deep, &limits).unwrap_err())
        );
        let mut broken = nested_bytes(3);
        if let Some(last) = broken.last_mut() {
            *last = 1;
        }
        assert_eq!(
            from_slice::<Untouched>(&broken, &limits).map(|_| ()),
            Err(validate(&broken, &limits).unwrap_err())
        );
    }
}
