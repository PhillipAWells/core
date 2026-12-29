//! Limits, path semantics, error hygiene and API behaviour.

#![cfg(feature = "bson")]

use pawells_core::bson::{
    BsonDocument, BsonError, BsonValue, Limits, PathSet, decode, encode, paths, remove_paths,
    retain_paths, validate,
};

fn limits() -> Limits {
    Limits::default()
}

fn doc(fields: Vec<(&str, BsonValue)>) -> BsonDocument {
    let mut document = BsonDocument::new();
    for (key, value) in fields {
        document.insert_field(key, value).unwrap();
    }
    document
}

/// A document with `levels` container levels, the root being level 1.
fn nested(levels: usize) -> BsonDocument {
    let mut current = BsonDocument::new();
    for _ in 1..levels {
        current = doc(vec![("d", BsonValue::Document(current))]);
    }
    current
}

#[test]
fn depth_32_is_accepted_and_33_rejected() {
    let ok = encode(&nested(32), &limits()).unwrap();
    assert!(decode(&ok, &limits()).is_ok());
    assert!(validate(&ok, &limits()).is_ok());
    assert!(matches!(
        encode(&nested(33), &limits()),
        Err(BsonError::DepthExceeded { .. })
    ));
    let too_deep = encode(&nested(33), &limits().with_max_depth(33)).unwrap();
    assert!(matches!(
        decode(&too_deep, &limits()),
        Err(BsonError::DepthExceeded { .. })
    ));
    assert!(matches!(
        validate(&too_deep, &limits()),
        Err(BsonError::DepthExceeded { .. })
    ));
}

#[test]
fn arrays_count_as_levels() {
    let mut value = BsonValue::Null;
    for _ in 0..31 {
        value = BsonValue::Array(vec![value]);
    }
    let document = doc(vec![("a", value)]);
    assert!(encode(&document, &limits()).is_ok());
    let deeper = doc(vec![(
        "a",
        BsonValue::Array(vec![BsonValue::Array(vec![]); 1]),
    )]);
    let tight = limits().with_max_depth(2);
    assert!(encode(&deeper, &tight).is_err());
}

#[test]
fn byte_limit_boundary() {
    let document = doc(vec![("a", BsonValue::String("x".repeat(100)))]);
    let bytes = encode(&document, &limits()).unwrap();
    let exact = limits().with_max_bytes(bytes.len());
    let short = limits().with_max_bytes(bytes.len() - 1);
    assert!(encode(&document, &exact).is_ok() && decode(&bytes, &exact).is_ok());
    assert!(matches!(
        encode(&document, &short),
        Err(BsonError::SizeExceeded { .. })
    ));
    assert!(matches!(
        decode(&bytes, &short),
        Err(BsonError::SizeExceeded { .. })
    ));
    assert!(matches!(
        validate(&bytes, &short),
        Err(BsonError::SizeExceeded { .. })
    ));
}

#[test]
fn element_limit_boundary() {
    let items = BsonValue::Array(vec![BsonValue::Null; 4]);
    let document = doc(vec![("a", items), ("b", BsonValue::Null)]);
    // 1 array + 4 items + 1 field = 6 elements.
    let exact = limits().with_max_elements(6);
    let short = limits().with_max_elements(5);
    let bytes = encode(&document, &exact).unwrap();
    assert!(decode(&bytes, &exact).is_ok());
    // The sixth element ("b", type byte at 24 after the 20-byte array element)
    // breaks the limit on both sides.
    assert_eq!(
        encode(&document, &short),
        Err(BsonError::SizeExceeded { offset: Some(24) })
    );
    let expected = validate(&bytes, &short).unwrap_err();
    assert_eq!(expected, BsonError::SizeExceeded { offset: Some(24) });
    assert_eq!(decode(&bytes, &short), Err(expected));
}

#[test]
fn default_limits() {
    let defaults = Limits::default();
    assert_eq!(defaults.max_bytes, 1 << 20);
    assert_eq!(defaults.max_depth, 32);
    assert_eq!(defaults.max_elements, 65_536);
}

#[test]
fn default_element_limit_boundary() {
    // One array element plus its items: 65 536 elements fit, 65 537 do not.
    let fits = doc(vec![("a", BsonValue::Array(vec![BsonValue::Null; 65_535]))]);
    let bytes = encode(&fits, &limits()).unwrap();
    assert_eq!(decode(&bytes, &limits()).unwrap(), fits);

    let over = doc(vec![("a", BsonValue::Array(vec![BsonValue::Null; 65_536]))]);
    assert!(matches!(
        encode(&over, &limits()),
        Err(BsonError::SizeExceeded { offset: Some(_) })
    ));
    let roomy = limits().with_max_elements(65_537);
    let bytes = encode(&over, &roomy).unwrap();
    let expected = validate(&bytes, &limits()).unwrap_err();
    assert!(matches!(
        expected,
        BsonError::SizeExceeded { offset: Some(_) }
    ));
    assert_eq!(decode(&bytes, &limits()), Err(expected));
    assert_eq!(paths(&bytes, &limits()), Err(expected));
}

#[test]
fn zero_limits_on_the_encoder() {
    let empty = BsonDocument::new();
    let one = doc(vec![("a", BsonValue::Null)]);
    let with = |max_bytes, max_depth, max_elements| {
        Limits::default()
            .with_max_bytes(max_bytes)
            .with_max_depth(max_depth)
            .with_max_elements(max_elements)
    };
    // No level at all: even the root is too deep.
    assert_eq!(
        encode(&empty, &with(1 << 20, 0, 10)),
        Err(BsonError::DepthExceeded { offset: Some(0) })
    );
    // No byte: the empty document is 5 bytes.
    assert_eq!(
        encode(&empty, &with(0, 32, 10)),
        Err(BsonError::SizeExceeded { offset: Some(5) })
    );
    // No element: the empty document fits, one field does not.
    assert_eq!(
        encode(&empty, &with(1 << 20, 32, 0)),
        Ok(vec![5, 0, 0, 0, 0])
    );
    assert_eq!(
        encode(&one, &with(1 << 20, 32, 0)),
        Err(BsonError::SizeExceeded { offset: Some(4) })
    );
    // The decoder agrees on the same limits.
    let bytes = encode(&one, &limits()).unwrap();
    for zero in [with(1 << 20, 0, 10), with(0, 32, 10), with(1 << 20, 32, 0)] {
        assert_eq!(decode(&bytes, &zero).err(), validate(&bytes, &zero).err());
        assert!(validate(&bytes, &zero).is_err());
    }
}

#[test]
fn path_operations_enforce_the_limits_with_the_errors_of_validate() {
    let bytes = items_document();
    let set = PathSet::from_paths(["items[].price"]).unwrap();
    let tight = [
        limits().with_max_bytes(bytes.len() - 1),
        limits().with_max_depth(2),
        limits().with_max_elements(5),
    ];
    for limits in tight {
        let expected = validate(&bytes, &limits).unwrap_err();
        assert_eq!(paths(&bytes, &limits), Err(expected), "{limits:?}");
        assert_eq!(
            retain_paths(&bytes, &set, &limits),
            Err(expected),
            "{limits:?}"
        );
        assert_eq!(
            remove_paths(&bytes, &set, &limits),
            Err(expected),
            "{limits:?}"
        );
    }
    let exact = limits()
        .with_max_bytes(bytes.len())
        .with_max_depth(3)
        .with_max_elements(12);
    assert!(validate(&bytes, &exact).is_ok());
    assert!(paths(&bytes, &exact).is_ok());
    assert!(retain_paths(&bytes, &set, &exact).is_ok());
    assert!(remove_paths(&bytes, &set, &exact).is_ok());
}

#[test]
fn signed_zero_has_two_values_and_two_byte_forms() {
    let positive = doc(vec![("d", BsonValue::Double(0.0))]);
    let negative = doc(vec![("d", BsonValue::Double(-0.0))]);
    // Equal values have equal bytes: the two zeros are different values.
    assert_ne!(positive, negative);
    let positive_bytes = encode(&positive, &limits()).unwrap();
    let negative_bytes = encode(&negative, &limits()).unwrap();
    assert_ne!(positive_bytes, negative_bytes);
    assert_eq!(
        negative_bytes.get(7..15),
        Some(&(-0.0_f64).to_le_bytes()[..])
    );
    for (document, bytes) in [(&positive, &positive_bytes), (&negative, &negative_bytes)] {
        assert_eq!(validate(bytes, &limits()), Ok(()));
        let decoded = decode(bytes, &limits()).unwrap();
        assert_eq!(&decoded, document);
        assert_eq!(&encode(&decoded, &limits()).unwrap(), bytes);
        assert_eq!(paths(bytes, &limits()).unwrap(), ["d"]);
    }
    // Equality implies equal bytes for the same zero.
    let again = doc(vec![("d", BsonValue::Double(-0.0))]);
    assert_eq!(again, negative);
    assert_eq!(encode(&again, &limits()).unwrap(), negative_bytes);
}

#[test]
fn an_oversized_string_or_binary_fails_before_it_is_copied() {
    let small = limits().with_max_bytes(64);
    // The length prefix of the payload starts at byte 7 (after the document
    // length, the type byte, the key "s" and its NUL).
    let at_prefix = Err(BsonError::SizeExceeded { offset: Some(7) });
    let text = doc(vec![("s", BsonValue::String("x".repeat(1 << 20)))]);
    assert_eq!(encode(&text, &small), at_prefix);
    let binary = doc(vec![("s", BsonValue::Binary(vec![0; 1 << 20]))]);
    assert_eq!(encode(&binary, &small), at_prefix);
    // A document that ends exactly at the limit is accepted: {"s": 51 x} is
    // 4 + 1 + 2 + 4 + 51 + 1 + 1 = 64 bytes.
    let fits = doc(vec![("s", BsonValue::String("x".repeat(51)))]);
    assert_eq!(encode(&fits, &small).map(|bytes| bytes.len()), Ok(64));
    // One more byte: the payload itself still fits, the document terminator
    // does not, so the check after the write reports the output length.
    let over = doc(vec![("s", BsonValue::String("x".repeat(52)))]);
    assert_eq!(
        encode(&over, &small),
        Err(BsonError::SizeExceeded { offset: Some(65) })
    );
    // A payload that alone passes the limit is rejected before the copy.
    let payload_over = doc(vec![("s", BsonValue::String("x".repeat(53)))]);
    assert_eq!(encode(&payload_over, &small), at_prefix);
}

#[test]
fn integers_use_the_smallest_form() {
    let small = encode(&doc(vec![("a", BsonValue::Int(5))]), &limits()).unwrap();
    assert_eq!(small.get(4), Some(&0x10));
    let large = encode(&doc(vec![("a", BsonValue::Int(1 << 40))]), &limits()).unwrap();
    assert_eq!(large.get(4), Some(&0x12));
    let edge = encode(
        &doc(vec![("a", BsonValue::Int(i64::from(i32::MAX) + 1))]),
        &limits(),
    )
    .unwrap();
    assert_eq!(edge.get(4), Some(&0x12));
}

#[test]
fn keys_are_checked_on_entry() {
    let mut document = BsonDocument::new();
    for bad in ["", "a.b", "$a", "a\0b", &"k".repeat(257)] {
        assert!(matches!(
            document.insert_field(bad, BsonValue::Null),
            Err(BsonError::InvalidKey { .. })
        ));
    }
    assert!(
        document
            .insert_field("k".repeat(256), BsonValue::Null)
            .is_ok()
    );
    assert_eq!(document.len(), 1);
}

#[test]
fn path_syntax_is_validated() {
    for bad in [
        "",
        ".",
        "a.",
        ".a",
        "a..b",
        "$a",
        "a.$b",
        "[]",
        "a.[]",
        &"a.".repeat(2100),
    ] {
        assert_eq!(
            PathSet::new().insert(bad),
            Err(BsonError::InvalidPath),
            "{bad}"
        );
    }
    let mut set = PathSet::new();
    for good in ["a", "a.b", "a[]", "a[].b", "a[][]", "a[]b", "é.☃"] {
        assert_eq!(set.insert(good), Ok(true), "{good}");
    }
    assert_eq!(set.insert("a"), Ok(false));
}

fn items_document() -> Vec<u8> {
    let item = |price: i64, note: &str| {
        BsonValue::Document(doc(vec![
            ("note", BsonValue::String(note.to_owned())),
            ("price", BsonValue::Int(price)),
        ]))
    };
    let document = doc(vec![
        ("id", BsonValue::Int(1)),
        ("items", BsonValue::Array(vec![item(3, "x"), item(4, "y")])),
        (
            "owner",
            BsonValue::Document(doc(vec![("name", BsonValue::String("ada".into()))])),
        ),
        (
            "tags",
            BsonValue::Array(vec![BsonValue::String("t".into())]),
        ),
    ]);
    encode(&document, &limits()).unwrap()
}

#[test]
fn paths_lists_every_leaf_and_container_sorted() {
    assert_eq!(
        paths(&items_document(), &limits()).unwrap(),
        [
            "id",
            "items",
            "items[]",
            "items[].note",
            "items[].price",
            "owner",
            "owner.name",
            "tags",
            "tags[]"
        ]
    );
}

#[test]
fn retain_keeps_listed_subtrees_only() {
    let bytes = items_document();
    let set = PathSet::from_paths(["items[].price", "owner"]).unwrap();
    let out = decode(&retain_paths(&bytes, &set, &limits()).unwrap(), &limits()).unwrap();
    let price = |p: i64| BsonValue::Document(doc(vec![("price", BsonValue::Int(p))]));
    assert_eq!(
        out.get("items"),
        Some(&BsonValue::Array(vec![price(3), price(4)]))
    );
    assert!(out.contains_field("owner"));
    assert!(!out.contains_field("id") && !out.contains_field("tags"));
}

#[test]
fn retain_drops_emptied_containers_and_renumbers_arrays() {
    let bytes = items_document();
    let set = PathSet::from_paths(["owner.missing", "tags[].x"]).unwrap();
    let out = decode(&retain_paths(&bytes, &set, &limits()).unwrap(), &limits()).unwrap();
    assert!(out.is_empty());

    let array = doc(vec![(
        "a",
        BsonValue::Array(vec![
            BsonValue::Document(doc(vec![("k", BsonValue::Int(1))])),
            BsonValue::Document(doc(vec![("z", BsonValue::Int(2))])),
            BsonValue::Document(doc(vec![("k", BsonValue::Int(3))])),
        ]),
    )]);
    let bytes = encode(&array, &limits()).unwrap();
    let set = PathSet::from_paths(["a[].k"]).unwrap();
    let out = decode(&retain_paths(&bytes, &set, &limits()).unwrap(), &limits()).unwrap();
    let kept = |n: i64| BsonValue::Document(doc(vec![("k", BsonValue::Int(n))]));
    assert_eq!(
        out.get("a"),
        Some(&BsonValue::Array(vec![kept(1), kept(3)]))
    );
}

#[test]
fn remove_drops_listed_subtrees_and_keeps_empty_containers() {
    let bytes = items_document();
    let set = PathSet::from_paths(["items[].note", "owner.name", "tags", "id"]).unwrap();
    let out = decode(&remove_paths(&bytes, &set, &limits()).unwrap(), &limits()).unwrap();
    assert_eq!(
        out.get("owner"),
        Some(&BsonValue::Document(BsonDocument::new()))
    );
    assert!(!out.contains_field("tags") && !out.contains_field("id"));
    let price = |p: i64| BsonValue::Document(doc(vec![("price", BsonValue::Int(p))]));
    assert_eq!(
        out.get("items"),
        Some(&BsonValue::Array(vec![price(3), price(4)]))
    );

    let all = PathSet::from_paths(["items[]"]).unwrap();
    let out = decode(&remove_paths(&bytes, &all, &limits()).unwrap(), &limits()).unwrap();
    assert_eq!(out.get("items"), Some(&BsonValue::Array(vec![])));
}

#[test]
fn remove_paths_is_a_deny_list_that_needs_brackets_for_arrays() {
    let entry = |secret: i64| {
        BsonValue::Document(doc(vec![
            ("public", BsonValue::Int(1)),
            ("secret", BsonValue::Int(secret)),
        ]))
    };
    let document = doc(vec![
        ("a", BsonValue::Array(vec![entry(7), entry(8)])),
        ("secret", BsonValue::Int(9)),
    ]);
    let bytes = encode(&document, &limits()).unwrap();

    // "secret" and "a.secret" leave the secrets inside the array elements.
    let shallow = PathSet::from_paths(["secret", "a.secret"]).unwrap();
    let out = remove_paths(&bytes, &shallow, &limits()).unwrap();
    assert_eq!(
        paths(&out, &limits()).unwrap(),
        ["a", "a[]", "a[].public", "a[].secret"]
    );
    // "a[].secret" reaches them.
    let deep = PathSet::from_paths(["secret", "a[].secret"]).unwrap();
    let out = remove_paths(&bytes, &deep, &limits()).unwrap();
    assert_eq!(paths(&out, &limits()).unwrap(), ["a", "a[]", "a[].public"]);
    // The allow list keeps only what is named.
    let keep = PathSet::from_paths(["a[].public"]).unwrap();
    let out = retain_paths(&bytes, &keep, &limits()).unwrap();
    assert_eq!(paths(&out, &limits()).unwrap(), ["a", "a[]", "a[].public"]);
}

#[test]
fn a_path_without_brackets_does_not_enter_arrays() {
    let bytes = items_document();
    let set = PathSet::from_paths(["items.price"]).unwrap();
    assert_eq!(remove_paths(&bytes, &set, &limits()).unwrap(), bytes);
    assert_eq!(
        retain_paths(&bytes, &set, &limits()).unwrap(),
        [5, 0, 0, 0, 0]
    );
}

#[test]
fn path_operations_reject_what_validate_rejects_and_bracket_keys() {
    let set = PathSet::from_paths(["a"]).unwrap();
    for bad in [
        &[1, 2, 3][..],
        &[5, 0, 0, 0, 0, 0],
        &[],
        &[6, 0, 0, 0, 0x0A, 0],
    ] {
        let expected = validate(bad, &limits()).unwrap_err();
        assert_eq!(paths(bad, &limits()), Err(expected), "{bad:?}");
        assert_eq!(retain_paths(bad, &set, &limits()), Err(expected), "{bad:?}");
        assert_eq!(remove_paths(bad, &set, &limits()), Err(expected), "{bad:?}");
    }
    let ambiguous = encode(&doc(vec![("a[]", BsonValue::Null)]), &limits()).unwrap();
    assert!(validate(&ambiguous, &limits()).is_ok());
    // The key starts after the length prefix and the type byte.
    let bracket = BsonError::InvalidKey { offset: Some(5) };
    assert_eq!(paths(&ambiguous, &limits()), Err(bracket));
    assert_eq!(retain_paths(&ambiguous, &set, &limits()), Err(bracket));
    assert_eq!(remove_paths(&ambiguous, &set, &limits()), Err(bracket));
}

#[test]
fn nothing_value_bearing_appears_in_errors_or_debug() {
    const SENTINEL: &str = "SENTINEL_KEY_VALUE";
    let mut outputs: Vec<String> = Vec::new();
    let mut record = |error: BsonError| {
        outputs.push(format!("{error} {error:?}"));
    };

    let secret = BsonValue::String(SENTINEL.to_owned());
    let document = doc(vec![
        (SENTINEL, secret.clone()),
        ("n", BsonValue::Double(f64::NAN)),
    ]);
    record(encode(&document, &limits()).unwrap_err());
    let deep = doc(vec![(SENTINEL, BsonValue::Document(nested(40)))]);
    record(encode(&deep, &limits()).unwrap_err());
    record(
        encode(
            &doc(vec![(SENTINEL, secret.clone())]),
            &limits().with_max_bytes(10),
        )
        .unwrap_err(),
    );
    record(
        PathSet::new()
            .insert(&format!("{SENTINEL}..x"))
            .unwrap_err(),
    );
    record(
        BsonDocument::new()
            .insert_field(format!("{SENTINEL}.x"), BsonValue::Null)
            .unwrap_err(),
    );

    // Hand-built malformed inputs that carry the sentinel in keys and strings.
    let element = |ty: u8, key: &str, value: &[u8]| {
        let mut out = vec![ty];
        out.extend_from_slice(key.as_bytes());
        out.push(0);
        out.extend_from_slice(value);
        out
    };
    let wrap = |parts: Vec<Vec<u8>>| {
        let body: Vec<u8> = parts.concat();
        let mut out = (i32::try_from(body.len() + 5).unwrap())
            .to_le_bytes()
            .to_vec();
        out.extend(body);
        out.push(0);
        out
    };
    let string = |text: &[u8]| {
        let mut out = (i32::try_from(text.len() + 1).unwrap())
            .to_le_bytes()
            .to_vec();
        out.extend_from_slice(text);
        out.push(0);
        out
    };
    let bad_inputs = vec![
        wrap(vec![element(0x0A, "z", &[]), element(0x0A, SENTINEL, &[])]),
        wrap(vec![
            element(0x0A, SENTINEL, &[]),
            element(0x0A, SENTINEL, &[]),
        ]),
        wrap(vec![element(0x07, SENTINEL, &[0; 12])]),
        wrap(vec![element(0x02, SENTINEL, &string(&[0xff, 0xfe]))]),
        wrap(vec![element(
            0x04,
            SENTINEL,
            &wrap(vec![element(0x0A, SENTINEL, &[])]),
        )]),
        wrap(vec![element(0x12, SENTINEL, &1i64.to_le_bytes())]),
        wrap(vec![element(0x0A, &format!("{SENTINEL}$"), &[])])
            .into_iter()
            .chain([0])
            .collect(),
    ];
    for input in bad_inputs {
        record(decode(&input, &limits()).unwrap_err());
        record(validate(&input, &limits()).unwrap_err());
    }
    for output in &outputs {
        assert!(!output.contains("SENTINEL"), "{output}");
    }
    assert!(outputs.len() > 10);

    let value = BsonValue::Array(vec![secret.clone(), BsonValue::Int(987_654)]);
    let document = doc(vec![(SENTINEL, value.clone())]);
    let set = PathSet::from_paths([SENTINEL]).unwrap();
    for text in [
        format!("{secret:?}"),
        format!("{value:?}"),
        format!("{document:?}"),
        format!("{set:?}"),
        format!("{:?}", BsonValue::Int(987_654)),
    ] {
        assert!(
            !text.contains("SENTINEL") && !text.contains("987654"),
            "{text}"
        );
    }
}

#[test]
fn document_api() {
    let mut document = doc(vec![("b", BsonValue::Null), ("a", BsonValue::Bool(true))]);
    assert_eq!(
        document.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(document.contains_field("a"));
    assert_eq!(document.remove("a"), Some(BsonValue::Bool(true)));
    assert_eq!(document.fields().len(), 1);
    assert_eq!(document.clone().into_fields().len(), 1);
    assert!(
        BsonDocument::from_fields(Default::default())
            .unwrap()
            .is_empty()
    );
    assert_eq!((&document).into_iter().count(), 1);
}
