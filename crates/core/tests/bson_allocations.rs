//! Allocation behaviour promised by `docs/bson/SPEC.md`.
//!
//! `allocation_counter` replaces the global allocator of this test binary and counts per thread, so
//! the tests can run in parallel. It does not forward `realloc`: a growing buffer counts as one
//! allocation per step, and the old and the new buffer are both live while it is copied.
//!
//! Counts are exact only where the contract is exact (none, one, or independent of the number of
//! elements). Other bounds leave room for a different growth strategy in the standard library.
#![cfg(feature = "bson")]

use std::hint::black_box;

use allocation_counter::{AllocationInfo, measure};
use pawells_core::bson::{
    BsonDocument, BsonError, BsonValue, Limits, PathSet, decode, encode, paths, remove_paths,
    retain_paths, validate,
};

/// Peak bytes `decode` may hold per input byte. The worst measured shape (containers with one
/// small field each, which occupy a whole B-tree node) stays under half of it.
const DECODE_PEAK_PER_BYTE: u64 = 192;

/// Runs `work` and returns its result and what it allocated, the result included.
fn counted<T>(work: impl FnOnce() -> T) -> (T, AllocationInfo) {
    let mut result = None;
    let info = measure(|| result = Some(black_box(work())));
    (result.expect("measure runs the closure"), info)
}

fn size(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap()
}

fn wide_limits() -> Limits {
    Limits::default()
        .with_max_bytes(64 * 1024 * 1024)
        .with_max_depth(usize::MAX)
        .with_max_elements(usize::MAX)
}

fn bytes_of(document: &BsonDocument) -> Vec<u8> {
    encode(document, &wide_limits()).unwrap()
}

fn with_field(key: &str, value: BsonValue) -> BsonDocument {
    BsonDocument::new().with_field(key, value).unwrap()
}

/// `{"items": [value, value, ...]}`.
fn items(count: usize, value: &BsonValue) -> BsonDocument {
    with_field("items", BsonValue::Array(vec![value.clone(); count]))
}

/// A record with every kind of value, a nested document and a nested array.
fn record() -> BsonValue {
    let price = with_field("amount", BsonValue::Double(1.5))
        .with_field("currency", BsonValue::String("EUR".into()))
        .unwrap();
    let record = with_field("active", BsonValue::Bool(true))
        .with_field("blob", BsonValue::Binary(vec![7; 24]))
        .unwrap()
        .with_field("count", BsonValue::Int(12))
        .unwrap()
        .with_field("name", BsonValue::String("widget".into()))
        .unwrap()
        .with_field("none", BsonValue::Null)
        .unwrap()
        .with_field("price", BsonValue::Document(price))
        .unwrap()
        .with_field(
            "tags",
            BsonValue::Array(vec![BsonValue::String("tag".into()); 3]),
        )
        .unwrap()
        .with_field("when", BsonValue::DateTime(1))
        .unwrap();
    BsonValue::Document(record)
}

/// `{"d": {"d": ... {}}}` with `levels` levels, the root being level 1.
fn nested(levels: usize) -> BsonDocument {
    (1..levels).fold(BsonDocument::new(), |inner, _| {
        with_field("d", BsonValue::Document(inner))
    })
}

/// A document of `count` fields with short keys and null values.
fn wide(count: usize) -> BsonDocument {
    let mut document = BsonDocument::new();
    for index in 0..count {
        document
            .insert_field(format!("{index:x}"), BsonValue::Null)
            .unwrap();
    }
    document
}

/// The shapes with the most tree per input byte, at a size set by `scale`.
fn dense_shapes(scale: usize) -> Vec<(&'static str, BsonDocument)> {
    let single = BsonValue::Document(with_field("a", BsonValue::Null));
    let chain = BsonValue::Document(nested(100));
    vec![
        ("nulls in an array", items(64 * scale, &BsonValue::Null)),
        ("fields of one document", wide(64 * scale)),
        ("one-field documents", items(64 * scale, &single)),
        (
            "one-element arrays",
            items(64 * scale, &BsonValue::Array(vec![BsonValue::Null])),
        ),
        (
            "empty documents",
            items(64 * scale, &BsonValue::Document(BsonDocument::new())),
        ),
        ("nested documents", items(scale, &chain)),
        ("records", items(4 * scale, &record())),
    ]
}

/// `{"a": <ty> <declared length> ...}` whose payload is missing, so the declared length is a lie.
fn lying_length(ty: u8, declared: i32) -> Vec<u8> {
    let mut bytes = vec![0, 0, 0, 0, ty, b'a', 0];
    bytes.extend_from_slice(&declared.to_le_bytes());
    bytes.extend_from_slice(&[0, 0]);
    let length = i32::try_from(bytes.len()).unwrap();
    bytes[..4].copy_from_slice(&length.to_le_bytes());
    bytes
}

const STRING: u8 = 0x02;
const DOCUMENT: u8 = 0x03;
const ARRAY: u8 = 0x04;
const BINARY: u8 = 0x05;

#[test]
fn the_counter_sees_allocations() {
    let (_, info) = counted(|| vec![0u8; 100]);
    assert_eq!((info.count_total, info.bytes_total), (1, 100));
}

#[test]
fn validate_allocates_nothing() {
    for (name, document) in dense_shapes(16) {
        let bytes = bytes_of(&document);
        let (result, info) = counted(|| validate(&bytes, &wide_limits()));
        assert_eq!(result, Ok(()), "{name}");
        assert_eq!(info, AllocationInfo::default(), "{name}");
    }
}

#[test]
fn validate_allocates_nothing_when_it_rejects() {
    let mut late = bytes_of(&items(100, &record()));
    // The terminator of the `items` array.
    let end = late.len() - 2;
    late[end] = 1;
    let deep = bytes_of(&nested(40));
    for (bytes, limits) in [
        (&late, Limits::default()),
        (&deep, Limits::default()),
        (&lying_length(STRING, i32::MAX), Limits::default()),
        (&deep, Limits::default().with_max_bytes(8)),
    ] {
        let (result, info) = counted(|| validate(bytes, &limits));
        assert!(result.is_err());
        assert_eq!(info, AllocationInfo::default());
    }
}

#[test]
fn decode_holds_memory_in_proportion_to_the_input() {
    for scale in [1, 8, 64] {
        for (name, document) in dense_shapes(scale) {
            let bytes = bytes_of(&document);
            let (decoded, info) = counted(|| decode(&bytes, &wide_limits()).unwrap());
            assert_eq!(decoded, document, "{name}");
            let bound = DECODE_PEAK_PER_BYTE * size(&bytes);
            assert!(
                info.bytes_max <= bound,
                "{name} x{scale}: {} bytes held for {} bytes of input",
                info.bytes_max,
                bytes.len()
            );
        }
    }
}

#[test]
fn decode_copies_each_key_and_payload_once() {
    const COUNT: usize = 200;
    const LENGTH: usize = 1000;
    for value in [
        BsonValue::String("x".repeat(LENGTH)),
        BsonValue::Binary(vec![1; LENGTH]),
    ] {
        let bytes = bytes_of(&items(COUNT, &value));
        let (_, info) = counted(|| decode(&bytes, &wide_limits()).unwrap());
        // One allocation per payload, and a few for the key, the containers and their growth.
        let payloads = u64::try_from(COUNT).unwrap();
        assert!((payloads..payloads + 32).contains(&info.count_total));
        // A second copy of the payloads would take the total past twice the input.
        assert!(info.bytes_total < size(&bytes) * 3 / 2);
    }
}

#[test]
fn decode_ignores_a_declared_length_the_input_does_not_have() {
    for ty in [STRING, BINARY, DOCUMENT, ARRAY] {
        for declared in [i32::MAX, 1_000_000, -1] {
            let bytes = lying_length(ty, declared);
            let (result, info) = counted(|| decode(&bytes, &wide_limits()));
            assert!(result.is_err());
            assert!(
                info.bytes_max <= 1024,
                "type {ty}, length {declared}: {} bytes",
                info.bytes_max
            );
        }
    }
}

#[test]
fn decode_allocates_nothing_lasting_when_it_rejects() {
    let mut bytes = bytes_of(&items(100, &record()));
    let end = bytes.len() - 2;
    bytes[end] = 1;
    let (result, info) = counted(|| decode(&bytes, &Limits::default()));
    assert!(result.is_err());
    assert_eq!((info.count_current, info.bytes_current), (0, 0));
}

#[test]
fn encode_allocates_only_its_output_buffer() {
    for scale in [1, 64] {
        for (name, document) in dense_shapes(scale) {
            let (bytes, info) = counted(|| encode(&document, &wide_limits()).unwrap());
            // Only the returned vector is left, and only its growth came before it.
            assert_eq!(info.count_current, 1, "{name}");
            assert!(info.count_total <= 32, "{name}: {}", info.count_total);
            assert!(info.bytes_total <= 4 * size(&bytes) + 64, "{name}");
        }
    }
}

#[test]
fn encode_rejects_an_oversized_payload_before_copying_it() {
    let limits = Limits::default().with_max_bytes(1000);
    for value in [
        BsonValue::String("x".repeat(1_000_000)),
        BsonValue::Binary(vec![1; 1_000_000]),
    ] {
        let document = with_field("a", value);
        let (result, info) = counted(|| encode(&document, &limits));
        assert!(matches!(result, Err(BsonError::SizeExceeded { .. })));
        assert!(info.bytes_total <= 1000, "{} bytes", info.bytes_total);
    }
}

#[test]
fn projections_allocate_one_buffer_of_the_input_size() {
    let set = PathSet::from_paths(["items[].price.amount", "items[].tags", "missing"]).unwrap();
    for count in [1, 1000] {
        let bytes = bytes_of(&items(count, &record()));
        for project in [retain_paths, remove_paths] {
            let (_, info) = counted(|| project(&bytes, &set, &wide_limits()).unwrap());
            assert_eq!((info.count_total, info.bytes_total), (1, size(&bytes)));
        }
    }
}

#[test]
fn projections_allocate_nothing_for_invalid_input() {
    let mut bytes = bytes_of(&items(100, &record()));
    let end = bytes.len() - 2;
    bytes[end] = 1;
    let set = PathSet::from_paths(["items"]).unwrap();
    for project in [retain_paths, remove_paths] {
        let (result, info) = counted(|| project(&bytes, &set, &wide_limits()));
        assert!(result.is_err());
        assert_eq!(info, AllocationInfo::default());
    }
}

#[test]
fn paths_allocates_nothing_for_repeated_paths() {
    let list = |count| {
        let bytes = bytes_of(&items(count, &record()));
        counted(|| paths(&bytes, &wide_limits()).unwrap())
    };
    let (one, one_info) = list(1);
    let (many, many_info) = list(1000);
    assert_eq!(one, many);
    assert_eq!(one_info, many_info);
}

#[test]
fn paths_stops_at_its_output_bound() {
    // 20 levels of 256-byte keys above 2000 fields: about 10 MB of paths for a 15 kB input.
    let prefix = "k".repeat(256);
    let document = (0..20).fold(wide(2000), |inner, _| {
        with_field(&prefix, BsonValue::Document(inner))
    });
    let bytes = bytes_of(&document);
    let limits = Limits::default();
    let (result, info) = counted(|| paths(&bytes, &limits));
    assert_eq!(result, Err(BsonError::SizeExceeded { offset: None }));
    let bound = size(&bytes) * u64::try_from(limits.effective_max_depth()).unwrap();
    // The paths themselves, plus the set that holds them.
    assert!(info.bytes_max <= 2 * bound, "{} of {bound}", info.bytes_max);
}

#[cfg(feature = "bson-serde")]
mod typed {
    use pawells_core::bson::{from_slice, to_vec};
    use serde::de::IgnoredAny;
    use serde::{Deserialize, Serialize};

    use super::*;

    #[derive(Deserialize)]
    struct Borrowed<'a> {
        #[serde(borrow)]
        blob: &'a [u8],
        count: i32,
        name: &'a str,
        #[serde(borrow)]
        price: BorrowedPrice<'a>,
    }

    #[derive(Deserialize)]
    struct BorrowedPrice<'a> {
        amount: f64,
        currency: &'a str,
    }

    #[derive(Serialize, Deserialize)]
    struct Text {
        text: String,
    }

    fn one_record() -> Vec<u8> {
        let BsonValue::Document(document) = record() else {
            unreachable!("a record is a document")
        };
        bytes_of(&document)
    }

    #[test]
    fn from_slice_borrows_without_allocating() {
        let bytes = one_record();
        let (value, info) =
            counted(|| from_slice::<Borrowed<'_>>(&bytes, &Limits::default()).unwrap());
        assert_eq!(info, AllocationInfo::default());
        assert_eq!(
            (value.blob, value.count, value.name),
            (&[7; 24][..], 12, "widget")
        );
        assert_eq!((value.price.amount, value.price.currency), (1.5, "EUR"));
    }

    #[test]
    fn from_slice_skips_ignored_input_without_allocating() {
        for (name, document) in dense_shapes(16) {
            let bytes = bytes_of(&document);
            let (_, info) = counted(|| from_slice::<IgnoredAny>(&bytes, &wide_limits()).unwrap());
            assert_eq!(info, AllocationInfo::default(), "{name}");
        }
    }

    #[test]
    fn from_slice_builds_no_tree_for_an_owned_target() {
        let text = "x".repeat(10_000);
        let bytes = bytes_of(&with_field("text", BsonValue::String(text.clone())));
        let (value, info) = counted(|| from_slice::<Text>(&bytes, &Limits::default()).unwrap());
        assert_eq!(value.text, text);
        // The one string of the target.
        assert_eq!((info.count_total, info.bytes_total), (1, 10_000));
    }

    #[test]
    fn from_slice_ignores_a_declared_length_the_input_does_not_have() {
        for ty in [STRING, BINARY, DOCUMENT, ARRAY] {
            let bytes = lying_length(ty, i32::MAX);
            let (result, info) = counted(|| from_slice::<BsonValue>(&bytes, &wide_limits()));
            assert!(result.is_err());
            assert!(info.bytes_max <= 1024, "type {ty}: {}", info.bytes_max);
        }
    }

    #[test]
    fn to_vec_rejects_an_oversized_payload_before_copying_it() {
        let value = Text {
            text: "x".repeat(1_000_000),
        };
        let limits = Limits::default().with_max_bytes(1000);
        let (result, info) = counted(|| to_vec(&value, &limits));
        assert!(matches!(result, Err(BsonError::SizeExceeded { .. })));
        assert!(info.bytes_total <= 1024, "{} bytes", info.bytes_total);
    }
}
