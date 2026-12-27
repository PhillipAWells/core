#![cfg(feature = "encoding")]

use pawells_common::encoding::{EncodingError, base64};

/// RFC 4648 section 10, base64 test vectors.
const RFC4648: &[(&str, &str)] = &[
    ("", ""),
    ("f", "Zg=="),
    ("fo", "Zm8="),
    ("foo", "Zm9v"),
    ("foob", "Zm9vYg=="),
    ("fooba", "Zm9vYmE="),
    ("foobar", "Zm9vYmFy"),
];

#[test]
fn rfc4648_vectors_both_ways() {
    for (plain, enc) in RFC4648 {
        assert_eq!(base64::encode(plain.as_bytes()), *enc);
        assert_eq!(base64::decode(enc).unwrap(), plain.as_bytes());
    }
}

#[test]
fn all_single_bytes_round_trip() {
    for b in 0..=255u8 {
        let text = base64::encode(&[b]);
        assert_eq!(text.len(), 4);
        assert_eq!(base64::decode(&text).unwrap(), [b]);
    }
}

#[test]
fn full_alphabet_golden() {
    // Bytes 0xfb 0xff 0xbf encode to the last two alphabet symbols.
    assert_eq!(base64::encode(&[0xfb, 0xff, 0xbf]), "+/+/");
    assert_eq!(base64::decode("+/+/").unwrap(), [0xfb, 0xff, 0xbf]);
}

#[test]
fn seeded_round_trip_lengths_0_to_64() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for len in 0..=64usize {
        let mut data = Vec::new();
        for _ in 0..len {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            data.push(state.to_le_bytes()[0]);
        }
        let text = base64::encode(&data);
        assert_eq!(text.len(), len.div_ceil(3) * 4);
        assert_eq!(base64::decode(&text).unwrap(), data);
    }
}

#[test]
fn rejects_length_not_multiple_of_four() {
    for (text, length) in [("Z", 1), ("Zg", 2), ("Zg=", 3), ("Zm9vYg", 6), ("Zm9vY", 5)] {
        assert_eq!(
            base64::decode(text),
            Err(EncodingError::InvalidLength { length })
        );
    }
}

#[test]
fn rejects_missing_padding() {
    assert_eq!(
        base64::decode("Zm9vYg"),
        Err(EncodingError::InvalidLength { length: 6 })
    );
}

#[test]
fn rejects_misplaced_padding() {
    let cases: &[(&str, usize)] = &[
        ("====", 0),
        ("Z===", 1),
        ("Zg=g", 2),
        ("Zg==Zm9v", 2),
        ("Zm9=Zm9v", 3),
        ("Zm9vZg=a", 6),
        ("=m9v", 0),
        ("Z=9v", 1),
    ];
    for (text, index) in cases {
        let err = base64::decode(text).unwrap_err();
        assert!(
            matches!(err, EncodingError::InvalidPadding { index: i } if i == *index),
            "{text}: {err:?}"
        );
    }
}

#[test]
fn rejects_characters_outside_the_alphabet() {
    let cases: &[(&str, usize)] = &[("Zm9*", 3), ("*m9v", 0), ("Zm9v*m9v", 4), ("Zm.v", 2)];
    for (text, index) in cases {
        assert_eq!(
            base64::decode(text),
            Err(EncodingError::InvalidCharacter { index: *index }),
            "{text}"
        );
    }
}

#[test]
fn rejects_url_safe_characters() {
    assert_eq!(
        base64::decode("-_-_"),
        Err(EncodingError::InvalidCharacter { index: 0 })
    );
    assert_eq!(
        base64::decode("Zm9_"),
        Err(EncodingError::InvalidCharacter { index: 3 })
    );
    assert_eq!(
        base64::decode("Zm-v"),
        Err(EncodingError::InvalidCharacter { index: 2 })
    );
}

#[test]
fn rejects_whitespace() {
    assert_eq!(
        base64::decode("Zm9v\n"),
        Err(EncodingError::InvalidLength { length: 5 })
    );
    assert_eq!(
        base64::decode("Zm9v\r\n\r\n"),
        Err(EncodingError::InvalidCharacter { index: 4 })
    );
    assert_eq!(
        base64::decode("Zm 9"),
        Err(EncodingError::InvalidCharacter { index: 2 })
    );
    assert_eq!(
        base64::decode("Zm9v Zm9v"),
        Err(EncodingError::InvalidLength { length: 9 })
    );
    assert_eq!(
        base64::decode("Zm9\nZm9v"),
        Err(EncodingError::InvalidCharacter { index: 3 })
    );
}

#[test]
fn rejects_non_zero_trailing_bits() {
    // "Zh==" has the low four bits of the second symbol set.
    assert_eq!(
        base64::decode("Zh=="),
        Err(EncodingError::NonCanonical { index: 1 })
    );
    // "Zm9=" has a non-zero low bit pair in the third symbol.
    assert_eq!(
        base64::decode("Zm9="),
        Err(EncodingError::NonCanonical { index: 2 })
    );
    assert_eq!(
        base64::decode("Zm9vZh=="),
        Err(EncodingError::NonCanonical { index: 5 })
    );
}

#[test]
fn errors_hold_no_part_of_the_input() {
    let sentinel = "SENTINELSECRETSENTINEL";
    let inputs = [
        format!("{sentinel}*"),
        format!("{sentinel}-_"),
        format!("{sentinel}=="),
        sentinel.to_owned(),
        format!("=={sentinel}"),
        "Zh==".to_owned(),
    ];
    for input in inputs {
        let err = base64::decode(&input).unwrap_err();
        for text in [err.to_string(), format!("{err:?}")] {
            for piece in ["SENTINEL", "SECRET", "Zh=="] {
                assert!(!text.contains(piece), "{text}");
            }
        }
    }
}
