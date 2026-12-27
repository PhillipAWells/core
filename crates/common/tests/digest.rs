#![cfg(feature = "digest")]

use pawells_common::digest::{HmacSha256, Sha256, ct_eq, hmac_sha256, sha256};

/// Lowercase hex of a digest, local to the test so it runs without the `encoding` feature.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

/// FIPS 180-4 / NIST CAVS example messages and digests.
const FIPS_VECTORS: &[(&str, &str)] = &[
    (
        "",
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    ),
    (
        "abc",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    ),
    (
        "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
    ),
    (
        "abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu",
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1",
    ),
];

const MILLION_A: &str = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";

#[test]
fn fips_vectors_one_shot() {
    for (msg, digest) in FIPS_VECTORS {
        assert_eq!(hex(&sha256(msg.as_bytes())), *digest, "message {msg:?}");
    }
}

#[test]
fn million_a() {
    let mut h = Sha256::new();
    let chunk = [b'a'; 1000];
    for _ in 0..1000 {
        h.update(&chunk);
    }
    assert_eq!(hex(&h.finalize()), MILLION_A);
    assert_eq!(hex(&sha256(&vec![b'a'; 1_000_000])), MILLION_A);
}

#[test]
fn padding_boundaries_match_a_byte_at_a_time_hash() {
    // Lengths around the 55/56/63/64/119/120 byte padding boundaries.
    for len in (0..=130usize).chain([183, 184, 191, 192]) {
        let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
        let mut h = Sha256::new();
        for b in &data {
            h.update(std::slice::from_ref(b));
        }
        assert_eq!(h.finalize(), sha256(&data), "length {len}");
    }
}

/// Fixed-seed xorshift for split points.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn incremental_equals_one_shot_over_random_splits() {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    for _ in 0..300 {
        let len = (rng.next() % 600) as usize;
        let data: Vec<u8> = (0..len).map(|_| rng.next().to_le_bytes()[3]).collect();
        let mut h = Sha256::new();
        let mut rest = &data[..];
        while !rest.is_empty() {
            let take = ((rng.next() % 150) as usize + 1).min(rest.len());
            h.update(&rest[..take]);
            rest = &rest[take..];
        }
        assert_eq!(h.finalize(), sha256(&data));
    }
}

#[test]
fn hasher_clone_is_independent() {
    let mut a = Sha256::new();
    a.update(b"ab");
    let mut b = a.clone();
    b.update(b"c");
    a.update(b"d");
    assert_eq!(b.finalize(), sha256(b"abc"));
    assert_eq!(a.finalize(), sha256(b"abd"));
}

/// RFC 4231 section 4 test cases 1 to 7: key, data, full tag (hex).
fn rfc4231() -> Vec<(Vec<u8>, Vec<u8>, &'static str)> {
    vec![
        (
            vec![0x0b; 20],
            b"Hi There".to_vec(),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
        ),
        (
            b"Jefe".to_vec(),
            b"what do ya want for nothing?".to_vec(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        ),
        (
            vec![0xaa; 20],
            vec![0xdd; 50],
            "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
        ),
        (
            (1..=25).collect(),
            vec![0xcd; 50],
            "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
        ),
        (
            vec![0x0c; 20],
            b"Test With Truncation".to_vec(),
            "a3b6167473100ee06e0c796c2955552bfa6f7c0a6a8aef8b93f860aab0cd20c5",
        ),
        (
            vec![0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
        ),
        (
            vec![0xaa; 131],
            b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm.".to_vec(),
            "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
        ),
    ]
}

#[test]
fn rfc4231_vectors() {
    for (i, (key, data, tag)) in rfc4231().iter().enumerate() {
        assert_eq!(hex(&hmac_sha256(key, data)), *tag, "case {}", i + 1);
        let mut mac = HmacSha256::new(key);
        let (a, b) = data.split_at(data.len() / 2);
        mac.update(a);
        mac.update(b);
        assert_eq!(hex(&mac.finalize()), *tag, "incremental case {}", i + 1);
    }
}

#[test]
fn rfc4231_truncation_case_prefix() {
    // Test case 5 publishes the first 128 bits.
    let (key, data, _) = &rfc4231()[4];
    assert_eq!(
        hex(&hmac_sha256(key, data)[..16]),
        "a3b6167473100ee06e0c796c2955552b"
    );
}

#[test]
fn hmac_empty_key_and_message_is_defined() {
    // A zero-length key is the all-zero block; the result is stable and differs from the hash.
    let tag = hmac_sha256(b"", b"");
    assert_eq!(
        hex(&tag),
        "b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad"
    );
    assert_eq!(unhex(&hex(&tag)), tag);
}

#[test]
fn ct_eq_truth_table() {
    let cases: &[(&[u8], &[u8], bool)] = &[
        (b"", b"", true),
        (b"a", b"a", true),
        (b"a", b"b", false),
        (b"abc", b"abc", true),
        (b"abc", b"abd", false),
        (b"abc", b"xbc", false),
        (b"abc", b"ab", false),
        (b"ab", b"abc", false),
        (b"", b"\0", false),
        (b"\0", b"", false),
        (b"\0\0", b"\0", false),
    ];
    for (a, b, expected) in cases {
        assert_eq!(ct_eq(a, b), *expected, "{a:?} vs {b:?}");
    }
}

#[cfg(feature = "encoding")]
#[test]
fn hex_helpers_match_the_manual_encoding() {
    use pawells_common::digest::{hmac_sha256_hex, sha256_hex};
    assert_eq!(sha256_hex(b"abc"), hex(&sha256(b"abc")));
    assert_eq!(hmac_sha256_hex(b"k", b"m"), hex(&hmac_sha256(b"k", b"m")));
}

#[test]
fn debug_output_is_redacted_to_the_type_name() {
    let mut hasher = Sha256::new();
    assert_eq!(format!("{hasher:?}"), "Sha256 { .. }");
    hasher.update(b"SECRETPLAINTEXT");
    assert_eq!(format!("{hasher:?}"), "Sha256 { .. }");

    let mut mac = HmacSha256::new(b"KEYKEYKEY");
    assert_eq!(format!("{mac:?}"), "HmacSha256 { .. }");
    mac.update(b"SECRETPLAINTEXT");
    assert_eq!(format!("{mac:?}"), "HmacSha256 { .. }");
    let pretty = format!("{mac:#?}");
    assert!(
        !pretty.contains("outer") && !pretty.contains('['),
        "{pretty}"
    );
}

/// Sentinels for a key: the raw bytes and the bytes XOR the HMAC outer and inner pads, each as
/// `Debug` prints a byte array (decimal, comma separated) and as lowercase hex.
#[cfg(feature = "testing")]
fn key_sentinels(key: &[u8]) -> Vec<String> {
    let mut sentinels = Vec::new();
    for pad in [0x00u8, 0x5c, 0x36] {
        let window: Vec<u8> = key.iter().take(4).map(|b| b ^ pad).collect();
        sentinels.push(
            window
                .iter()
                .map(u8::to_string)
                .collect::<Vec<_>>()
                .join(", "),
        );
        sentinels.push(hex(&window));
    }
    sentinels
}

#[cfg(feature = "testing")]
#[test]
fn hmac_debug_exposes_no_short_or_long_key_material() {
    use pawells_common::testing::assert_debug_no_sentinel;

    let short_key = b"short-key-material-0123456789";
    let long_key: Vec<u8> = (0u8..100)
        .map(|i| i.wrapping_mul(37).wrapping_add(11))
        .collect();
    let hashed_long_key = sha256(&long_key);

    for (key, effective) in [
        (&short_key[..], short_key.to_vec()),
        (&long_key[..], hashed_long_key.to_vec()),
    ] {
        let mut mac = HmacSha256::new(key);
        mac.update(b"SECRETPLAINTEXT");
        for sentinel in key_sentinels(&effective) {
            assert_debug_no_sentinel(&mac, &sentinel);
        }
        assert_debug_no_sentinel(&mac, "SECRET");
        assert_debug_no_sentinel(&mac, "inner");
        assert_debug_no_sentinel(&mac, "outer");
        assert_debug_no_sentinel(&mac, "state");
        assert_eq!(format!("{mac:?}"), "HmacSha256 { .. }");
    }
}

#[cfg(feature = "testing")]
#[test]
fn sha256_debug_exposes_no_state_after_secret_input() {
    use pawells_common::testing::assert_debug_no_sentinel;

    let mut hasher = Sha256::new();
    // 70 bytes: one compressed block, so the chaining state depends on the secret, plus 6 buffered.
    let secret = b"SECRET-INPUT-SECRET-INPUT-SECRET-INPUT-SECRET-INPUT-SECRET-INPUT-SECRE";
    hasher.update(secret);
    for field in [
        "state",
        "buf",
        "buffered",
        "total",
        "SECRET",
        "70",
        "83, 69, 67",
    ] {
        assert_debug_no_sentinel(&hasher, field);
    }
    assert_eq!(format!("{hasher:?}"), "Sha256 { .. }");
}
