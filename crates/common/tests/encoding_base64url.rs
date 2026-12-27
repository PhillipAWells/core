#![cfg(feature = "encoding")]

use pawells_common::encoding::{EncodingError, base64url};

const VECTORS: &[(&[u8], &str)] = &[
    (b"", ""),
    (b"f", "Zg"),
    (b"fo", "Zm8"),
    (b"foo", "Zm9v"),
    (b"foob", "Zm9vYg"),
    (b"fooba", "Zm9vYmE"),
    (b"foobar", "Zm9vYmFy"),
    (&[0xfb, 0xff], "-_8"),
];

#[test]
fn vectors_round_trip() {
    for &(raw, text) in VECTORS {
        assert_eq!(base64url::encode_unpadded(raw), text);
        assert_eq!(base64url::decode(text).unwrap(), raw);
        assert_eq!(base64url::decode_bounded(text, raw.len()).unwrap(), raw);
    }
}

#[test]
fn rejects_padding() {
    assert_eq!(
        base64url::decode("Zg=="),
        Err(EncodingError::InvalidPadding { index: 2 })
    );
    assert_eq!(
        base64url::decode("Zm8="),
        Err(EncodingError::InvalidPadding { index: 3 })
    );
}

#[test]
fn rejects_standard_alphabet_and_whitespace() {
    assert_eq!(
        base64url::decode("+/8"),
        Err(EncodingError::InvalidCharacter { index: 0 })
    );
    assert_eq!(
        base64url::decode("Zm9 "),
        Err(EncodingError::InvalidCharacter { index: 3 })
    );
}

#[test]
fn rejects_single_symbol_tail() {
    assert_eq!(
        base64url::decode("Zm9vY"),
        Err(EncodingError::InvalidLength { length: 5 })
    );
}

#[test]
fn canonical_bits_are_enforced() {
    assert_eq!(
        base64url::decode("Zh"),
        Err(EncodingError::NonCanonical { index: 1 })
    );
    assert_eq!(
        base64url::decode("Zm9"),
        Err(EncodingError::NonCanonical { index: 2 })
    );
    assert_eq!(base64url::decode("Zg").unwrap(), b"f");
    assert_eq!(base64url::decode("Zm8").unwrap(), b"fo");
}

#[test]
fn bounded_checks_before_decoding() {
    assert_eq!(
        base64url::decode_bounded("Zm9vYg", 3),
        Err(EncodingError::TooLarge { max: 3 })
    );
    // Too large is reported from the length alone, even when the content is malformed.
    assert_eq!(
        base64url::decode_bounded("!!!!!!!!", 3),
        Err(EncodingError::TooLarge { max: 3 })
    );
    // Malformed within the bound stays a malformed error.
    assert_eq!(
        base64url::decode_bounded("!!!!", 3),
        Err(EncodingError::InvalidCharacter { index: 0 })
    );
    assert_eq!(base64url::decode_bounded("", 0).unwrap(), b"");
}

#[test]
fn errors_do_not_echo_input() {
    let err = base64url::decode("secret!!").unwrap_err();
    assert!(!err.to_string().contains("secret"));
}
