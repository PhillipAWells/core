#![cfg(feature = "canonical-json")]

use pawells_core::canonical_json::{CanonicalJsonError, MAX_DEPTH, MAX_INTEGER, canonicalize};

fn nested(depth: usize) -> String {
    format!("{}{}", "[".repeat(depth), "]".repeat(depth))
}

#[test]
fn depth_is_limited_without_overflowing_the_stack() {
    let deepest = nested(MAX_DEPTH);
    assert_eq!(canonicalize(&deepest), Ok(deepest.clone()));
    assert_eq!(
        canonicalize(&nested(MAX_DEPTH + 1)),
        Err(CanonicalJsonError::TooDeep)
    );
    assert_eq!(
        canonicalize(&"[".repeat(1_000_000)),
        Err(CanonicalJsonError::TooDeep)
    );
    assert_eq!(
        canonicalize(&r#"{"a":"#.repeat(MAX_DEPTH + 1)),
        Err(CanonicalJsonError::TooDeep)
    );
    // Siblings do not add up.
    let wide = format!("[{}]", vec!["[]"; 1000].join(","));
    assert_eq!(canonicalize(&wide), Ok(wide.clone()));
}

#[test]
fn the_integer_limit_applies_to_integers_only() {
    let limit = MAX_INTEGER.to_string();
    assert_eq!(canonicalize(&limit), Ok(limit.clone()));
    assert_eq!(canonicalize(&format!("-{limit}")), Ok(format!("-{limit}")));
    for integer in [
        (MAX_INTEGER + 1).to_string(),
        format!("-{}", MAX_INTEGER + 1),
        u64::MAX.to_string(),
        "1".repeat(400),
    ] {
        assert_eq!(
            canonicalize(&integer),
            Err(CanonicalJsonError::IntegerOutOfRange)
        );
    }
    assert_eq!(
        canonicalize("9007199254740992.0").as_deref(),
        Ok("9007199254740992")
    );
}

#[test]
fn every_truncation_of_a_document_is_refused() {
    let text = r#"{"k\u00e9y": [1.5e3, -0, true, false, null, "a\ud83d\ude00b"], "z": {}}"#;
    assert!(canonicalize(text).is_ok());
    for end in (0..text.len()).filter(|end| text.is_char_boundary(*end)) {
        assert!(canonicalize(&text[..end]).is_err(), "{}", &text[..end]);
    }
}

#[test]
fn every_control_character_is_escaped_and_refused_unescaped() {
    for code in 0..0x20_u32 {
        let escaped = canonicalize(&format!("\"\\u{code:04X}\"")).unwrap();
        let expected = match code {
            0x08 => r#""\b""#.to_owned(),
            0x09 => r#""\t""#.to_owned(),
            0x0a => r#""\n""#.to_owned(),
            0x0c => r#""\f""#.to_owned(),
            0x0d => r#""\r""#.to_owned(),
            _ => format!("\"\\u{code:04x}\""),
        };
        assert_eq!(escaped, expected);
        let raw = format!("\"{}\"", char::from_u32(code).unwrap());
        assert_eq!(canonicalize(&raw), Err(CanonicalJsonError::Syntax));
    }
}

#[test]
fn serialized_rust_values_canonicalize() {
    let value = serde_json::json!({ "b": 0.1, "a": [1e20, 9_007_199_254_740_991_u64], "c": "é" });
    assert_eq!(
        canonicalize(&value.to_string()).as_deref(),
        Ok(r#"{"a":[100000000000000000000,9007199254740991],"b":0.1,"c":"é"}"#)
    );
    assert_eq!(
        canonicalize(&serde_json::json!(u64::MAX).to_string()),
        Err(CanonicalJsonError::IntegerOutOfRange)
    );
}

#[test]
fn errors_do_not_echo_the_input() {
    let error = canonicalize(r#"{"hunter2":1,"hunter2":2}"#).unwrap_err();
    assert!(!format!("{error} {error:?}").contains("hunter2"));
}
