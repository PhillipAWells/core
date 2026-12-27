#![cfg(feature = "encoding")]

use pawells_common::encoding::{EncodingError, hex};

/// RFC 4648 section 10, base16 test vectors.
const RFC4648: &[(&str, &str)] = &[
    ("", ""),
    ("f", "66"),
    ("fo", "666f"),
    ("foo", "666f6f"),
    ("foob", "666f6f62"),
    ("fooba", "666f6f6261"),
    ("foobar", "666f6f626172"),
];

#[test]
fn rfc4648_vectors() {
    for (plain, enc) in RFC4648 {
        assert_eq!(hex::encode(plain.as_bytes()), *enc);
        assert_eq!(hex::encode_upper(plain.as_bytes()), enc.to_uppercase());
        assert_eq!(hex::decode(enc).unwrap(), plain.as_bytes());
        assert_eq!(hex::decode(&enc.to_uppercase()).unwrap(), plain.as_bytes());
    }
}

#[test]
fn all_bytes_round_trip() {
    let all: Vec<u8> = (0..=255u8).collect();
    let text = hex::encode(&all);
    assert_eq!(text.len(), 512);
    assert_eq!(hex::decode(&text).unwrap(), all);
}

#[test]
fn seeded_random_round_trip() {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for len in 0..200usize {
        let mut data = Vec::new();
        for _ in 0..len {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            data.push(state.to_le_bytes()[0]);
        }
        assert_eq!(hex::decode(&hex::encode(&data)).unwrap(), data);
    }
}

#[test]
fn rejection_table() {
    let cases: &[(&str, EncodingError)] = &[
        ("0", EncodingError::InvalidLength { length: 1 }),
        ("abc", EncodingError::InvalidLength { length: 3 }),
        ("zz", EncodingError::InvalidCharacter { index: 0 }),
        ("0z", EncodingError::InvalidCharacter { index: 1 }),
        ("00 0", EncodingError::InvalidCharacter { index: 2 }),
        ("0x00", EncodingError::InvalidCharacter { index: 1 }),
        ("00\n", EncodingError::InvalidLength { length: 3 }),
        ("00\n\n", EncodingError::InvalidCharacter { index: 2 }),
        ("é11", EncodingError::InvalidCharacter { index: 0 }),
        ("ab-c", EncodingError::InvalidCharacter { index: 2 }),
    ];
    for (input, expected) in cases {
        assert_eq!(hex::decode(input), Err(*expected), "input {input:?}");
    }
}

#[test]
fn errors_do_not_echo_the_input() {
    let err = hex::decode("secret-value!").unwrap_err();
    let shown = format!("{err} {err:?}");
    assert!(!shown.contains("secret"));
}

/// SplitMix64, local so the test runs with the `encoding` feature alone.
fn splitmix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[test]
fn decoders_never_panic_and_round_trip_on_seeded_arbitrary_text() {
    use pawells_common::encoding::base64;
    const PIECES: &[&str] = &[
        "0", "9", "a", "f", "A", "F", "g", "Z", "z", "+", "/", "=", "==", "-", "_", " ", "\n", "é",
        "😀", "\u{0}", "AAAA",
    ];
    let mut state = 0x0e_c0_de;
    let mut accepted = 0usize;
    for _ in 0..20_000 {
        let len = splitmix(&mut state) % 32;
        let text: String = (0..len)
            .map(|_| {
                let i = usize::try_from(splitmix(&mut state) % PIECES.len() as u64).unwrap();
                PIECES[i]
            })
            .collect();
        if let Ok(bytes) = hex::decode(&text) {
            assert_eq!(hex::encode(&bytes), text.to_ascii_lowercase());
            accepted += 1;
        }
        if let Ok(bytes) = base64::decode(&text) {
            assert_eq!(base64::encode(&bytes), text, "strict decode is canonical");
            accepted += 1;
        }
    }
    assert!(accepted > 0);
    assert_eq!(hex::decode(""), Ok(Vec::new()));
    assert_eq!(base64::decode(""), Ok(Vec::new()));
}
