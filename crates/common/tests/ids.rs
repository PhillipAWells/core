#![cfg(feature = "ids")]

use pawells_common::ids::{
    Class, CryptoEntropy, Entropy, EntropyError, Id128, IdError, SeededEntropy, SharedEntropy,
    TimeOrderedId, TokenError, TokenRule, Uuid, UuidVariant, validate_token,
};

// ---- SeededEntropy: stored SplitMix64 vectors ----

#[test]
fn splitmix64_seed_zero_words() {
    // Published SplitMix64 reference outputs for seed 0.
    let e = SeededEntropy::new(0);
    assert_eq!(e.next_u64(), 0xe220_a839_7b1d_cdaf);
    assert_eq!(e.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(e.next_u64(), 0x06c4_5d18_8009_454f);
    assert_eq!(e.next_u64(), 0xf88b_b8a8_724c_81ec);
}

#[test]
fn fill_is_little_endian_words_and_partial_tail() {
    let e = SeededEntropy::new(1);
    let mut buf = [0u8; 12];
    e.fill(&mut buf);
    // Seed 1: the first word's little-endian bytes, then a 4-byte prefix of the second word.
    assert_eq!(
        buf,
        [
            0xc1, 0x5c, 0x02, 0x89, 0xec, 0x2d, 0x0a, 0x91, 0x67, 0xec, 0x8e, 0x65
        ]
    );
}

#[test]
fn same_seed_same_stream_different_seed_different_stream() {
    let (a, b, c) = (
        SeededEntropy::new(9),
        SeededEntropy::new(9),
        SeededEntropy::new(10),
    );
    let (mut x, mut y, mut z) = ([0u8; 100], [0u8; 100], [0u8; 100]);
    a.fill(&mut x);
    b.fill(&mut y);
    c.fill(&mut z);
    assert_eq!(x, y);
    assert_ne!(x, z);
}

#[test]
fn unit_f64_stored_value_and_range() {
    let e = SeededEntropy::new(0);
    // (0xe220a8397b1dcdaf >> 11) / 2^53
    assert_eq!(e.unit_f64(), 0.883_310_808_213_642_6);
    for _ in 0..10_000 {
        let v = e.unit_f64();
        assert!((0.0..1.0).contains(&v));
    }
}

#[test]
fn entropy_is_object_safe_without_send_sync() {
    let e: Box<dyn Entropy> = Box::new(SeededEntropy::new(3));
    let mut b = [0u8; 4];
    e.fill(&mut b);
    let by_ref: &dyn Entropy = &e;
    by_ref.fill(&mut b);
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<SeededEntropy>();
}

// ---- Id128 ----

#[test]
fn id128_hex_round_trip_and_conversions() {
    let id = Id128::from_bytes([
        0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
        0xff,
    ]);
    assert_eq!(id.to_hex(), "00112233445566778899aabbccddeeff");
    assert_eq!(id.to_string(), id.to_hex());
    assert_eq!(Id128::parse_hex(&id.to_hex()), Ok(id));
    assert_eq!(id.to_u128(), 0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);
    assert_eq!(Id128::from(id.to_u128()), id);
    assert_eq!(<[u8; 16]>::from(id), *id.as_bytes());
    assert_eq!(Id128::from(*id.as_bytes()), id);
    assert_eq!(format!("{id:?}"), "Id128(00112233445566778899aabbccddeeff)");
}

#[test]
fn display_writes_the_whole_text_into_any_formatter() {
    use std::fmt::Write as _;

    let id = Id128::from(u128::MAX - 1);
    let uuid = Uuid::from(id);
    let ordered = TimeOrderedId::from(id);
    let mut out = String::new();
    write!(out, "{id}|{uuid}|{ordered}").unwrap();
    assert_eq!(
        out,
        "fffffffffffffffffffffffffffffffe|ffffffff-ffff-ffff-ffff-fffffffffffe|7zzzzzzzzzzzzzzzzzzzzzzzzy"
    );
    assert_eq!(id.to_string(), "fffffffffffffffffffffffffffffffe");
    assert_eq!(uuid.to_string(), "ffffffff-ffff-ffff-ffff-fffffffffffe");
    assert_eq!(ordered.to_string(), "7zzzzzzzzzzzzzzzzzzzzzzzzy");
    assert_eq!(
        format!("{uuid:?}"),
        "Uuid(ffffffff-ffff-ffff-ffff-fffffffffffe)"
    );
    assert_eq!(
        format!("{ordered:?}"),
        "TimeOrderedId(7zzzzzzzzzzzzzzzzzzzzzzzzy)"
    );
}

#[test]
fn id128_rejection_table() {
    let upper = "00112233445566778899AABBCCDDEEFF";
    let cases: &[(&str, IdError)] = &[
        ("", IdError::InvalidLength { length: 0 }),
        ("00", IdError::InvalidLength { length: 2 }),
        (
            "00112233445566778899aabbccddeeff0",
            IdError::InvalidLength { length: 33 },
        ),
        (upper, IdError::InvalidCharacter { index: 20 }),
        (
            "g0112233445566778899aabbccddeeff",
            IdError::InvalidCharacter { index: 0 },
        ),
        (
            "0011223344556677-8899aabbccddeef",
            IdError::InvalidCharacter { index: 16 },
        ),
        (
            "0x112233445566778899aabbccddeeff",
            IdError::InvalidCharacter { index: 1 },
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(Id128::parse_hex(input), Err(*expected), "{input:?}");
    }
}

#[test]
fn id128_order_matches_u128_order() {
    let mut ids: Vec<Id128> = [5u128, 1, u128::MAX, 0, 1 << 100, 77]
        .into_iter()
        .map(Id128::from)
        .collect();
    ids.sort();
    let values: Vec<u128> = ids.iter().map(|i| i.to_u128()).collect();
    let mut sorted = values.clone();
    sorted.sort();
    assert_eq!(values, sorted);
}

// ---- Uuid ----

#[test]
fn uuid_v4_layout() {
    let e = SeededEntropy::new(0);
    let id = Uuid::v4(&e);
    // Stored: seed-0 words with version and variant bits forced.
    assert_eq!(id.to_string(), "afcd1d7b-39a8-40e2-b465-b9a16a9e786e");
    assert_eq!(id.simple(), "afcd1d7b39a840e2b465b9a16a9e786e");
    assert_eq!(id.version(), 4);
    assert_eq!(id.variant(), UuidVariant::Rfc4122);
}

#[test]
fn uuid_v4_bits_hold_for_many_seeds() {
    for seed in 0..2000u64 {
        let id = Uuid::v4(&SeededEntropy::new(seed));
        assert_eq!(id.version(), 4);
        assert_eq!(id.variant(), UuidVariant::Rfc4122);
        assert_eq!(Uuid::parse(&id.to_string()), Ok(id));
        assert_eq!(Uuid::parse(&id.simple()), Ok(id));
        assert_eq!(Uuid::parse_simple(&id.simple()), Ok(id));
    }
}

#[test]
fn uuid_parse_accepts_both_forms_and_either_case() {
    let want = Uuid::from_bytes([
        0x67, 0xe5, 0x50, 0x44, 0x10, 0xb1, 0x42, 0x6f, 0x92, 0x47, 0xbb, 0x68, 0x0e, 0x5f, 0xe0,
        0xc8,
    ]);
    assert_eq!(
        Uuid::parse("67e55044-10b1-426f-9247-bb680e5fe0c8"),
        Ok(want)
    );
    assert_eq!(
        Uuid::parse("67E55044-10B1-426F-9247-BB680E5FE0C8"),
        Ok(want)
    );
    assert_eq!(Uuid::parse("67e5504410b1426f9247bb680e5fe0c8"), Ok(want));
    assert_eq!(
        "67e55044-10b1-426f-9247-bb680e5fe0c8".parse::<Uuid>(),
        Ok(want)
    );
    assert_eq!(want.to_string(), "67e55044-10b1-426f-9247-bb680e5fe0c8");
}

#[test]
fn uuid_rejection_table() {
    let cases: &[(&str, IdError)] = &[
        ("", IdError::InvalidLength { length: 0 }),
        (
            "67e55044-10b1-426f-9247-bb680e5fe0c",
            IdError::InvalidLength { length: 35 },
        ),
        (
            "67e5504410b1-426f-9247-bb680e5fe0c8x",
            IdError::InvalidCharacter { index: 8 },
        ),
        (
            "67e55044_10b1-426f-9247-bb680e5fe0c8",
            IdError::InvalidCharacter { index: 8 },
        ),
        (
            "67e55044-10b1-426f-9247-bb680e5fe0cg",
            IdError::InvalidCharacter { index: 35 },
        ),
        (
            "67e55044-10b1-426f-92-7-bb680e5fe0c8",
            IdError::InvalidCharacter { index: 21 },
        ),
        (
            "{67e55044-10b1-426f-9247-bb680e5fe0c}",
            IdError::InvalidLength { length: 37 },
        ),
        (
            "67e5504410b1426f9247bb680e5fe0cz",
            IdError::InvalidCharacter { index: 31 },
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(Uuid::parse(input), Err(*expected), "{input:?}");
    }
    // The token form is lowercase only.
    assert!(Uuid::parse_simple("67E5504410B1426F9247BB680E5FE0C8").is_err());
    assert!(Uuid::parse_simple("67e55044-10b1-426f-9247-bb680e5fe0c8").is_err());
}

#[test]
fn uuid_variants() {
    let with = |b8: u8| {
        let mut bytes = [0u8; 16];
        bytes[8] = b8;
        Uuid::from_bytes(bytes).variant()
    };
    assert_eq!(with(0x00), UuidVariant::Ncs);
    assert_eq!(with(0x7f), UuidVariant::Ncs);
    assert_eq!(with(0x80), UuidVariant::Rfc4122);
    assert_eq!(with(0xbf), UuidVariant::Rfc4122);
    assert_eq!(with(0xc0), UuidVariant::Microsoft);
    assert_eq!(with(0xdf), UuidVariant::Microsoft);
    assert_eq!(with(0xe0), UuidVariant::Future);
    assert_eq!(with(0xff), UuidVariant::Future);
    assert_eq!(
        Uuid::NIL.to_string(),
        "00000000-0000-0000-0000-000000000000"
    );
    assert_eq!(Uuid::NIL.version(), 0);
}

// ---- TimeOrderedId ----

#[test]
fn time_ordered_stored_vectors() {
    let id = TimeOrderedId::from_parts(0x0123_4567_89ab, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9]).unwrap();
    assert_eq!(id.to_hex(), "0123456789ab00010203040506070809");
    assert_eq!(id.to_string(), "014d2pf2db000g40r40m30e209");
    assert_eq!(id.unix_ms(), 0x0123_4567_89ab);
    assert_eq!(TimeOrderedId::parse("014d2pf2db000g40r40m30e209"), Ok(id));
    assert_eq!(TimeOrderedId::parse_hex(&id.to_hex()), Ok(id));

    let max = TimeOrderedId::from_parts(TimeOrderedId::MAX_UNIX_MS, [0xff; 10]).unwrap();
    assert_eq!(max.to_string(), "7zzzzzzzzzzzzzzzzzzzzzzzzz");
    assert_eq!(TimeOrderedId::default().to_string(), "0".repeat(26));
}

#[test]
fn time_ordered_ids_sort_by_time_in_every_form() {
    let e = SeededEntropy::new(5);
    let times = [
        0u64,
        1,
        2,
        999,
        1_000,
        1 << 40,
        1_700_000_000_000,
        (1 << 48) - 1,
    ];
    let mut made = Vec::new();
    // Shuffle creation order deterministically: reverse.
    for &t in times.iter().rev() {
        made.push(TimeOrderedId::new(t, &e).unwrap());
    }
    made.sort();
    let sorted_times: Vec<u64> = made.iter().map(|i| i.unix_ms()).collect();
    assert_eq!(sorted_times, times);
    let texts: Vec<String> = made.iter().map(|i| i.to_string()).collect();
    let mut resorted = texts.clone();
    resorted.sort();
    assert_eq!(texts, resorted);
    let hexes: Vec<String> = made.iter().map(|i| i.to_hex()).collect();
    let mut resorted = hexes.clone();
    resorted.sort();
    assert_eq!(hexes, resorted);
}

#[test]
fn time_ordered_round_trip_and_rejections() {
    let e = SeededEntropy::new(11);
    for i in 0..500u64 {
        let id = TimeOrderedId::new(i * 7_919_000_003, &e).unwrap();
        assert_eq!(id.to_string().len(), 26);
        assert_eq!(id.to_string().parse::<TimeOrderedId>(), Ok(id));
    }
    assert_eq!(
        TimeOrderedId::new(1 << 48, &e),
        Err(IdError::TimestampOutOfRange)
    );
    let cases: &[(&str, IdError)] = &[
        ("", IdError::InvalidLength { length: 0 }),
        (
            "0000000000000000000000000",
            IdError::InvalidLength { length: 25 },
        ),
        ("8zzzzzzzzzzzzzzzzzzzzzzzzz", IdError::OutOfRange),
        (
            "0000000000000000000000000U",
            IdError::InvalidCharacter { index: 25 },
        ),
        (
            "000000000000000000000000ou",
            IdError::InvalidCharacter { index: 24 },
        ),
        (
            "0000000000000000000000000i",
            IdError::InvalidCharacter { index: 25 },
        ),
        (
            "0000000000000000000000000-",
            IdError::InvalidCharacter { index: 25 },
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(TimeOrderedId::parse(input), Err(*expected), "{input:?}");
    }
}

// ---- token grammar ----

#[test]
fn ident_rule_table() {
    let ok = ["a", "abc", "a1", "a_b_c", "workflow_1", &"a".repeat(64)];
    for s in ok {
        assert_eq!(validate_token(s, TokenRule::IDENT), Ok(()), "{s:?}");
    }
    let bad: &[(&str, TokenError)] = &[
        ("", TokenError::TooShort { min: 1, length: 0 }),
        ("1a", TokenError::InvalidFirst),
        ("_a", TokenError::InvalidFirst),
        ("A", TokenError::InvalidFirst),
        ("aB", TokenError::InvalidCharacter { index: 1 }),
        ("a-b", TokenError::InvalidCharacter { index: 1 }),
        ("a.b", TokenError::InvalidCharacter { index: 1 }),
        ("a b", TokenError::InvalidCharacter { index: 1 }),
        ("aé", TokenError::InvalidCharacter { index: 1 }),
        ("é", TokenError::InvalidFirst),
    ];
    for (s, expected) in bad {
        assert_eq!(validate_token(s, TokenRule::IDENT), Err(*expected), "{s:?}");
    }
    let long = "a".repeat(65);
    assert_eq!(
        validate_token(&long, TokenRule::IDENT),
        Err(TokenError::TooLong {
            max: 64,
            length: 65
        })
    );
}

#[test]
fn subject_token_and_uuid32_rules() {
    assert!(validate_token("a_1", TokenRule::SUBJECT_TOKEN).is_ok());
    assert!(validate_token("1_a", TokenRule::SUBJECT_TOKEN).is_ok());
    assert!(validate_token("_", TokenRule::SUBJECT_TOKEN).is_ok());
    assert_eq!(
        validate_token("a.b", TokenRule::SUBJECT_TOKEN),
        Err(TokenError::InvalidCharacter { index: 1 })
    );
    assert_eq!(
        validate_token("", TokenRule::SUBJECT_TOKEN),
        Err(TokenError::TooShort { min: 1, length: 0 })
    );

    let id = Uuid::v4(&SeededEntropy::new(8));
    assert!(validate_token(&id.simple(), TokenRule::UUID32).is_ok());
    assert!(validate_token(&id.simple(), TokenRule::SUBJECT_TOKEN).is_ok());
    assert!(validate_token(&id.to_string(), TokenRule::UUID32).is_err());
    assert!(validate_token(&id.simple().to_uppercase(), TokenRule::UUID32).is_err());
    assert_eq!(
        validate_token(&"a".repeat(31), TokenRule::UUID32),
        Err(TokenError::TooShort {
            min: 32,
            length: 31
        })
    );
    assert_eq!(
        validate_token(&format!("{}g", "a".repeat(31)), TokenRule::UUID32),
        Err(TokenError::InvalidCharacter { index: 31 })
    );
}

#[test]
fn custom_rules_and_classes() {
    let rule = TokenRule {
        first: Class::UPPER,
        rest: Class::UPPER.or(Class::HYPHEN).or(Class::DOT),
        min: 2,
        max: 5,
    };
    assert!(validate_token("AB-.", rule).is_ok());
    assert!(validate_token("aB", rule).is_err());
    assert!(!Class::NONE.contains(b'a'));
    assert!(Class::HEX_LETTER.contains(b'f') && !Class::HEX_LETTER.contains(b'g'));
}

pawells_common::define_token_type! {
    /// A test identifier.
    pub struct TestId, TokenRule::IDENT
}

pawells_common::define_token_type! {
    struct TenantToken, TokenRule::UUID32
}

#[test]
fn macro_generated_newtype() {
    let id = TestId::new("abc_1").unwrap();
    assert_eq!(id.as_str(), "abc_1");
    assert_eq!(id.to_string(), "abc_1");
    assert_eq!(id.as_ref(), "abc_1");
    assert_eq!("abc_1".parse::<TestId>(), Ok(id.clone()));
    assert_eq!(id.clone().into_string(), "abc_1".to_string());
    assert_eq!(TestId::new(String::from("x")).unwrap().as_str(), "x");
    assert_eq!(TestId::new("Bad"), Err(TokenError::InvalidFirst));
    assert_eq!(TestId::RULE, TokenRule::IDENT);
    assert!(TestId::new("a").unwrap() < TestId::new("b").unwrap());

    let uuid = Uuid::v4(&SeededEntropy::new(4));
    assert!(TenantToken::new(uuid.simple()).is_ok());
}

#[test]
fn errors_never_echo_the_input() {
    let secret = "SECRETVALUE";
    let t = validate_token(secret, TokenRule::IDENT).unwrap_err();
    let u = Uuid::parse(secret).unwrap_err();
    let i = Id128::parse_hex(secret).unwrap_err();
    for shown in [
        format!("{t} {t:?}"),
        format!("{u} {u:?}"),
        format!("{i} {i:?}"),
    ] {
        assert!(!shown.contains("SECRET"), "{shown}");
    }
}

// ---- strict RFC 9562 forms ----

fn uuid_with(version: u8, variant_byte: u8) -> Uuid {
    let mut b = [0x11u8; 16];
    b[6] = (version << 4) | 0x0a;
    b[8] = variant_byte;
    Uuid::from_bytes(b)
}

#[test]
fn strict_accepts_versions_one_to_eight_in_both_forms() {
    for version in 1..=8u8 {
        for variant_byte in [0x80u8, 0x9f, 0xa0, 0xbf] {
            let u = uuid_with(version, variant_byte);
            assert_eq!(Uuid::parse_rfc9562(&u.to_string()), Ok(u));
            assert_eq!(Uuid::parse_rfc9562(&u.to_string().to_uppercase()), Ok(u));
            assert_eq!(Uuid::parse_simple_rfc9562(&u.simple()), Ok(u));
            assert_eq!(Uuid::try_from_id128(u.as_id128()), Ok(u));
        }
    }
}

#[test]
fn strict_rejects_nil_max_variants_and_versions() {
    let nil = Uuid::NIL;
    assert_eq!(Uuid::parse_rfc9562(&nil.to_string()), Err(IdError::NilUuid));
    assert_eq!(
        Uuid::parse_simple_rfc9562(&nil.simple()),
        Err(IdError::NilUuid)
    );
    assert_eq!(
        Uuid::try_from_id128(Id128::from_bytes([0; 16])),
        Err(IdError::NilUuid)
    );

    let max = Uuid::from_bytes([0xff; 16]);
    assert_eq!(
        Uuid::parse_rfc9562(&max.to_string()),
        Err(IdError::UnsupportedUuidVariant)
    );
    assert_eq!(
        Uuid::parse_simple_rfc9562(&max.simple()),
        Err(IdError::UnsupportedUuidVariant)
    );
    assert_eq!(
        Uuid::try_from_id128(max.as_id128()),
        Err(IdError::UnsupportedUuidVariant)
    );

    // One byte per variant class: 0xxx, 110x, 111x.
    for variant_byte in [0x00u8, 0x7f, 0xc0, 0xdf, 0xe0, 0xff] {
        let u = uuid_with(4, variant_byte);
        assert_eq!(
            Uuid::parse_rfc9562(&u.to_string()),
            Err(IdError::UnsupportedUuidVariant)
        );
        assert_eq!(
            Uuid::parse_simple_rfc9562(&u.simple()),
            Err(IdError::UnsupportedUuidVariant)
        );
        assert_eq!(
            Uuid::try_from_id128(u.as_id128()),
            Err(IdError::UnsupportedUuidVariant)
        );
    }

    for version in [0u8, 9, 10, 11, 12, 13, 14, 15] {
        let u = uuid_with(version, 0x80);
        assert_eq!(
            Uuid::parse_rfc9562(&u.to_string()),
            Err(IdError::UnsupportedUuidVersion)
        );
        assert_eq!(
            Uuid::parse_simple_rfc9562(&u.simple()),
            Err(IdError::UnsupportedUuidVersion)
        );
        assert_eq!(
            Uuid::try_from_id128(u.as_id128()),
            Err(IdError::UnsupportedUuidVersion)
        );
    }
}

#[test]
fn strict_rejects_what_the_lenient_parsers_reject() {
    let u = Uuid::v4(&SeededEntropy::new(9));
    let hyphenated = u.to_string();
    // The 32-digit form is not the hyphenated strict form, and vice versa.
    assert_eq!(
        Uuid::parse_rfc9562(&u.simple()),
        Err(IdError::InvalidLength { length: 32 })
    );
    assert_eq!(
        Uuid::parse_simple_rfc9562(&hyphenated),
        Err(IdError::InvalidLength { length: 36 })
    );
    assert_eq!(
        Uuid::parse_simple_rfc9562("A0000000000040008000000000000000"),
        Err(IdError::InvalidCharacter { index: 0 })
    );
    let bad = hyphenated.replacen('-', "_", 1);
    assert_eq!(
        Uuid::parse_rfc9562(&bad),
        Err(IdError::InvalidCharacter { index: 8 })
    );
    let nonhex = format!("g{}", &hyphenated[1..]);
    assert_eq!(
        Uuid::parse_rfc9562(&nonhex),
        Err(IdError::InvalidCharacter { index: 0 })
    );
    assert_eq!(
        Uuid::parse_rfc9562(""),
        Err(IdError::InvalidLength { length: 0 })
    );
}

#[test]
fn strict_round_trips_v4_and_lenient_parsers_stay_lenient() {
    let u = Uuid::v4(&SeededEntropy::new(5));
    assert_eq!(Uuid::parse_rfc9562(&u.to_string()), Ok(u));
    assert_eq!(Uuid::parse_simple_rfc9562(&u.simple()), Ok(u));
    assert_eq!(Uuid::try_from_id128(u.as_id128()), Ok(u));

    // Pin: the lenient parsers still accept nil, max and version 0, and `From` is unchecked.
    assert_eq!(Uuid::parse(&Uuid::NIL.to_string()), Ok(Uuid::NIL));
    let max = Uuid::from_bytes([0xff; 16]);
    assert_eq!(Uuid::parse(&max.to_string()), Ok(max));
    assert_eq!(Uuid::parse_simple(&max.simple()), Ok(max));
    assert_eq!(Uuid::from(max.as_id128()), max);
}

#[test]
fn strict_errors_never_echo_the_input() {
    let e = Uuid::parse_rfc9562("00000000-0000-0000-0000-000000000000").unwrap_err();
    assert_eq!(format!("{e}"), "nil uuid is not allowed");
}

// ---- SharedEntropy ----

fn assert_shared_entropy<T: SharedEntropy + ?Sized>() {}

#[test]
fn shared_entropy_is_implemented_for_thread_safe_sources() {
    assert_shared_entropy::<SeededEntropy>();
    assert_shared_entropy::<std::sync::Arc<SeededEntropy>>();
    assert_shared_entropy::<dyn SharedEntropy>();
    let e = SeededEntropy::new(3);
    let r: &dyn SharedEntropy = &e;
    assert!(r.unit_f64() < 1.0);
}

#[test]
fn arc_dyn_shared_entropy_coerces() {
    use std::sync::Arc;
    fn takes(e: Arc<dyn Entropy>) -> f64 {
        e.unit_f64()
    }
    fn takes_send_sync(e: Arc<dyn Entropy + Send + Sync>) -> f64 {
        e.unit_f64()
    }
    let shared: Arc<dyn SharedEntropy> = Arc::new(SeededEntropy::new(9));
    assert!(takes(shared.clone()) < 1.0);
    assert!(takes_send_sync(shared) < 1.0);
}

// ---- parser edge cases and seeded arbitrary text ----

/// Builds arbitrary text from pieces that sit near the grammars: hex digits of both cases,
/// base-32 letters, hyphens, braces, whitespace, controls and multi-byte characters.
fn arbitrary_text(entropy: &SeededEntropy, max_chars: u64) -> String {
    const PIECES: &[&str] = &[
        "0", "7", "9", "a", "f", "A", "F", "g", "z", "Z", "u", "i", "o", "-", "_", "{", "}", " ",
        "\t", "\n", "\0", "é", "Ω", "😀", "\u{feff}", "ａ", "8",
    ];
    let len = entropy.next_u64() % (max_chars + 1);
    (0..len)
        .map(|_| {
            let index = usize::try_from(entropy.next_u64() % PIECES.len() as u64).unwrap();
            PIECES[index]
        })
        .collect()
}

#[test]
fn id_parsers_reject_non_ascii_and_boundary_lengths() {
    // 32 bytes, but one multi-byte character inside: rejected at its first byte.
    let non_ascii = format!("{}é{}", "0".repeat(10), "0".repeat(20));
    assert_eq!(non_ascii.len(), 32);
    assert_eq!(
        Id128::parse_hex(&non_ascii),
        Err(IdError::InvalidCharacter { index: 10 })
    );
    assert_eq!(
        Uuid::parse(&non_ascii),
        Err(IdError::InvalidCharacter { index: 10 })
    );
    let hyphenated = "67e55044-10b1-426f-9247-bb680e5fe0é";
    assert_eq!(hyphenated.len(), 36);
    assert_eq!(
        Uuid::parse(hyphenated),
        Err(IdError::InvalidCharacter { index: 34 })
    );
    let base32 = format!("{}é", "0".repeat(24));
    assert_eq!(base32.len(), 26);
    assert_eq!(
        TimeOrderedId::parse(&base32),
        Err(IdError::InvalidCharacter { index: 24 })
    );
    // The largest accepted values sit exactly at the boundary.
    assert_eq!(
        Id128::parse_hex(&"f".repeat(32)).map(Id128::to_u128),
        Ok(u128::MAX)
    );
    assert_eq!(
        TimeOrderedId::parse(&format!("7{}", "z".repeat(25))).map(|id| id.to_string()),
        Ok(format!("7{}", "z".repeat(25)))
    );
    assert_eq!(
        validate_token(&"a".repeat(65), TokenRule::IDENT),
        Err(TokenError::TooLong {
            max: 64,
            length: 65
        })
    );
    assert!(validate_token("aé", TokenRule::IDENT).is_err());
}

#[test]
fn id_parsers_never_panic_and_round_trip_on_seeded_arbitrary_text() {
    let entropy = SeededEntropy::new(0x1d5_f022);
    let mut accepted = 0usize;
    for _ in 0..20_000 {
        let text = arbitrary_text(&entropy, 40);
        if let Ok(id) = Id128::parse_hex(&text) {
            assert_eq!(id.to_hex(), text);
            accepted += 1;
        }
        if let Ok(id) = Uuid::parse(&text) {
            assert_eq!(Uuid::parse(&id.to_string()), Ok(id));
            assert_eq!(Uuid::parse_simple(&id.simple()), Ok(id));
            accepted += 1;
        }
        let _ = Uuid::parse_simple(&text);
        if let Ok(id) = Uuid::parse_rfc9562(&text) {
            assert_eq!(Uuid::parse_rfc9562(&id.to_string()), Ok(id));
        }
        let _ = Uuid::parse_simple_rfc9562(&text);
        if let Ok(id) = TimeOrderedId::parse(&text) {
            assert_eq!(id.to_string().parse::<TimeOrderedId>(), Ok(id));
            accepted += 1;
        }
        let _ = TimeOrderedId::parse_hex(&text);
        if validate_token(&text, TokenRule::IDENT).is_ok() {
            assert!(text.is_ascii() && !text.is_empty());
        }
    }
    // Pieces of exactly the right length are also fed, so the accept paths are reached.
    for _ in 0..2_000 {
        let mut bytes = [0u8; 16];
        entropy.fill(&mut bytes);
        let id = Id128::from_bytes(bytes);
        assert_eq!(Id128::parse_hex(&id.to_hex()), Ok(id));
        let uuid = Uuid::from_bytes(bytes);
        assert_eq!(Uuid::parse(&uuid.to_string()), Ok(uuid));
        accepted += 1;
    }
    assert!(accepted >= 2_000);
}

// ---- try_fill and CryptoEntropy ----

struct Failing;
impl Entropy for Failing {
    fn fill(&self, dest: &mut [u8]) {
        dest.fill(0);
    }
    fn try_fill(&self, _: &mut [u8]) -> Result<(), EntropyError> {
        Err(EntropyError::new())
    }
}
impl CryptoEntropy for Failing {}

struct Os(SeededEntropy);
impl Entropy for Os {
    fn fill(&self, dest: &mut [u8]) {
        self.0.fill(dest);
    }
}
impl CryptoEntropy for Os {}

#[test]
fn try_fill_defaults_to_fill_and_forwards_through_pointers() {
    let seeded = SeededEntropy::new(5);
    let mut a = [0u8; 20];
    seeded.try_fill(&mut a).unwrap();
    let mut b = [0u8; 20];
    SeededEntropy::new(5).fill(&mut b);
    assert_eq!(a, b);

    let boxed: Box<dyn Entropy> = Box::new(Failing);
    assert_eq!(boxed.try_fill(&mut a), Err(EntropyError::new()));
    let shared = std::sync::Arc::new(Failing);
    assert_eq!(Entropy::try_fill(&shared, &mut a), Err(EntropyError::new()));
    assert_eq!(EntropyError::new().to_string(), "entropy source failed");
}

#[test]
fn try_v4_needs_a_crypto_source_and_reports_failure() {
    assert_eq!(Uuid::try_v4(&Failing), Err(EntropyError::new()));
    let id = Uuid::try_v4(&Os(SeededEntropy::new(9))).unwrap();
    assert_eq!(id, Uuid::v4(&SeededEntropy::new(9)));
    assert_eq!(id.version(), 4);
    assert_eq!(id.variant(), UuidVariant::Rfc4122);
    // Forwarded through `Box` and `Arc`.
    let boxed: Box<dyn CryptoEntropy> = Box::new(Os(SeededEntropy::new(9)));
    assert_eq!(Uuid::try_v4(&boxed), Ok(id));
}
