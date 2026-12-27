#![cfg(feature = "version")]

use std::cmp::Ordering;

use pawells_common::version::{MAX_LEN, VersionError, compare, parse, parse_req, satisfies};

#[test]
fn parse_returns_fields() {
    let p = parse("1.2.3-rc.1+build.5").unwrap();
    assert_eq!((p.major, p.minor, p.patch), (1, 2, 3));
    assert_eq!(p.pre, "rc.1");
    assert_eq!(p.build, "build.5");
    assert_eq!(p.to_string(), "1.2.3-rc.1+build.5");

    let plain = parse("0.0.0").unwrap();
    assert_eq!((plain.pre.as_str(), plain.build.as_str()), ("", ""));
    assert_eq!(plain.to_string(), "0.0.0");
}

#[test]
fn prerelease_precedence_chain_from_semver_org() {
    let chain = [
        "1.0.0-alpha",
        "1.0.0-alpha.1",
        "1.0.0-alpha.beta",
        "1.0.0-beta",
        "1.0.0-beta.2",
        "1.0.0-beta.11",
        "1.0.0-rc.1",
        "1.0.0",
    ];
    for (i, a) in chain.iter().enumerate() {
        for (j, b) in chain.iter().enumerate() {
            assert_eq!(compare(a, b).unwrap(), i.cmp(&j), "{a} vs {b}");
        }
    }
}

#[test]
fn numeric_ordering_is_not_lexical() {
    assert_eq!(compare("1.9.0", "1.10.0").unwrap(), Ordering::Less);
    assert_eq!(compare("2.0.0", "1.99.99").unwrap(), Ordering::Greater);
}

#[test]
fn build_metadata_is_ignored_in_compare() {
    assert_eq!(compare("1.0.0+a", "1.0.0+b").unwrap(), Ordering::Equal);
    assert_eq!(compare("1.0.0+z", "1.0.0").unwrap(), Ordering::Equal);
    assert_eq!(
        compare("1.0.0-rc.1+z", "1.0.0-rc.1+a").unwrap(),
        Ordering::Equal
    );
}

#[test]
fn requirement_table() {
    let table: &[(&str, &str, bool)] = &[
        ("1.2.3", "^1.2.3", true),
        ("1.9.0", "^1.2.3", true),
        ("2.0.0", "^1.2.3", false),
        ("1.2.2", "^1.2.3", false),
        ("0.2.5", "^0.2.3", true),
        ("0.3.0", "^0.2.3", false),
        ("1.2.9", "~1.2.3", true),
        ("1.3.0", "~1.2.3", false),
        ("1.2.3", "=1.2.3", true),
        ("1.2.4", "=1.2.3", false),
        ("1.2.4", ">1.2.3", true),
        ("1.2.3", ">1.2.3", false),
        ("1.2.3", ">=1.2.3", true),
        ("1.2.2", ">=1.2.3", false),
        ("1.2.2", "<1.2.3", true),
        ("1.2.3", "<1.2.3", false),
        ("1.2.3", "<=1.2.3", true),
        ("1.2.4", "<=1.2.3", false),
        ("1.5.0", ">=1.2, <2", true),
        ("2.0.0", ">=1.2, <2", false),
        ("1.1.0", ">=1.2, <2", false),
        ("1.2.3", "*", true),
        ("9.9.9", "*", true),
        ("1.7.0", "1.*", true),
        ("2.0.0", "1.*", false),
        ("1.2.7", "1.2.*", true),
        ("1.3.0", "1.2.*", false),
    ];
    for (v, r, want) in table {
        assert_eq!(satisfies(v, r).unwrap(), *want, "{v} vs {r}");
    }
}

#[test]
fn prerelease_matching_rules() {
    // A pre-release is excluded unless a comparator names a pre-release of the same triple.
    assert!(!satisfies("1.3.0-alpha", "^1.2").unwrap());
    assert!(!satisfies("1.3.0-alpha", "*").unwrap());
    assert!(!satisfies("2.0.0-alpha", "<2.0.0").unwrap());
    assert!(satisfies("1.3.0-alpha.2", ">=1.3.0-alpha.1").unwrap());
    assert!(!satisfies("1.4.0-alpha.2", ">=1.3.0-alpha.1").unwrap());
    assert!(satisfies("1.3.0", ">=1.3.0-alpha.1").unwrap());
    assert!(satisfies("1.0.0-rc.1", "=1.0.0-rc.1").unwrap());
}

#[test]
fn parse_req_returns_canonical_text() {
    assert_eq!(parse_req("^1.2").unwrap(), "^1.2");
    assert_eq!(parse_req(">=1.2, <2").unwrap(), ">=1.2, <2");
    assert_eq!(parse_req("*").unwrap(), "*");
}

#[test]
fn malformed_versions_are_rejected() {
    let cases: &[(&str, VersionError)] = &[
        ("", VersionError::Empty),
        (" 1.0.0", VersionError::Whitespace),
        ("1.0.0 ", VersionError::Whitespace),
        ("\t1.0.0\n", VersionError::Whitespace),
        ("01.0.0", VersionError::InvalidVersion),
        ("1.00.0", VersionError::InvalidVersion),
        ("1.0.00", VersionError::InvalidVersion),
        ("1.0.0-01", VersionError::InvalidVersion),
        ("1.0", VersionError::InvalidVersion),
        ("1", VersionError::InvalidVersion),
        ("v1.0.0", VersionError::InvalidVersion),
        ("1.0.0-", VersionError::InvalidVersion),
        ("1.0.0+", VersionError::InvalidVersion),
        ("1.0.0-a..b", VersionError::InvalidVersion),
        ("1. 0.0", VersionError::InvalidVersion),
        ("1.0.0-é", VersionError::InvalidVersion),
        ("-1.0.0", VersionError::InvalidVersion),
        ("99999999999999999999.0.0", VersionError::InvalidVersion),
    ];
    for (input, want) in cases {
        assert_eq!(parse(input).unwrap_err(), *want, "{input:?}");
        assert_eq!(compare(input, "1.0.0").unwrap_err(), *want, "{input:?}");
        assert_eq!(satisfies(input, "*").unwrap_err(), *want, "{input:?}");
    }
}

#[test]
fn malformed_requirements_are_rejected() {
    let cases: &[(&str, VersionError)] = &[
        ("", VersionError::Empty),
        (" ^1.0", VersionError::Whitespace),
        ("^1.0 ", VersionError::Whitespace),
        ("^", VersionError::InvalidRequirement),
        ("^01.0", VersionError::InvalidRequirement),
        (">=1.0,", VersionError::InvalidRequirement),
        (",>=1.0", VersionError::InvalidRequirement),
        ("1.0.0.0", VersionError::InvalidRequirement),
        ("~>1.0", VersionError::InvalidRequirement),
        ("latest", VersionError::InvalidRequirement),
    ];
    for (input, want) in cases {
        assert_eq!(parse_req(input).unwrap_err(), *want, "{input:?}");
        assert_eq!(satisfies("1.0.0", input).unwrap_err(), *want, "{input:?}");
    }
}

#[test]
fn overlong_input_is_rejected() {
    let long_version = format!("1.0.0-{}", "a".repeat(MAX_LEN));
    assert_eq!(parse(&long_version).unwrap_err(), VersionError::TooLong);
    let long_req = format!("^1.0.0-{}", "a".repeat(MAX_LEN));
    assert_eq!(parse_req(&long_req).unwrap_err(), VersionError::TooLong);

    let at_limit = format!("1.0.0-{}", "a".repeat(MAX_LEN - 6));
    assert_eq!(at_limit.len(), MAX_LEN);
    assert!(parse(&at_limit).is_ok());
}

#[test]
fn errors_are_value_free() {
    let sentinel = "SENTINEL-7f3a";
    let inputs = [
        sentinel.to_string(),
        format!("1.0.0-{sentinel}!"),
        format!(" {sentinel}"),
        format!("^{sentinel}"),
        format!("{}{sentinel}", "x".repeat(MAX_LEN)),
    ];
    for input in &inputs {
        for err in [
            parse(input).unwrap_err(),
            parse_req(input).unwrap_err(),
            satisfies(input, "*").unwrap_err(),
            compare("1.0.0", input).unwrap_err(),
        ] {
            let shown = format!("{err} {err:?}");
            assert!(!shown.contains(sentinel), "{shown}");
            assert!(!shown.contains("7f3a"), "{shown}");
        }
    }
}

#[test]
fn error_display_is_fixed_text() {
    assert_eq!(VersionError::Empty.to_string(), "version input is empty");
    assert_eq!(
        VersionError::InvalidVersion.to_string(),
        "invalid semantic version"
    );
    let _: &dyn std::error::Error = &VersionError::TooLong;
}

/// SplitMix64, local so the test runs with the `version` feature alone.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[usize::try_from(self.next() % items.len() as u64).unwrap()]
    }
}

#[test]
fn boundary_numbers_and_non_ascii_are_handled() {
    let max = format!("{0}.{0}.{0}", u64::MAX);
    let parts = parse(&max).unwrap();
    assert_eq!(
        (parts.major, parts.minor, parts.patch),
        (u64::MAX, u64::MAX, u64::MAX)
    );
    assert_eq!(parts.to_string(), max);
    let over = format!("{}0.0.0", u64::MAX);
    assert_eq!(parse(&over).unwrap_err(), VersionError::InvalidVersion);
    assert_eq!(parse("１.0.0").unwrap_err(), VersionError::InvalidVersion);
    assert_eq!(parse("1.0.0+é").unwrap_err(), VersionError::InvalidVersion);
    assert_eq!(
        parse_req("^1.0.é").unwrap_err(),
        VersionError::InvalidRequirement
    );
    // Unicode whitespace counts as leading whitespace.
    assert_eq!(parse("\u{a0}1.0.0").unwrap_err(), VersionError::Whitespace);
}

#[test]
fn parsers_never_panic_and_round_trip_on_seeded_arbitrary_text() {
    const PIECES: &[&str] = &[
        "0",
        "1",
        "9",
        "00",
        "18446744073709551615",
        ".",
        "-",
        "+",
        "^",
        "~",
        "=",
        ">",
        "<",
        "*",
        "x",
        ",",
        " ",
        "a",
        "Z",
        "rc",
        "é",
        "\u{0}",
        "\t",
        "😀",
        "..",
        "v",
    ];
    let mut rng = Rng(0x0005_e4e7);
    let mut parsed = 0usize;
    for _ in 0..20_000 {
        let len = rng.next() % 24;
        let text: String = (0..len).map(|_| rng.pick(PIECES)).collect();
        if let Ok(parts) = parse(&text) {
            let canonical = parts.to_string();
            assert_eq!(parse(&canonical).unwrap(), parts, "{text:?}");
            assert_eq!(compare(&text, &canonical), Ok(Ordering::Equal), "{text:?}");
            parsed += 1;
        }
        if let Ok(canonical) = parse_req(&text) {
            assert_eq!(
                parse_req(&canonical).as_deref(),
                Ok(canonical.as_str()),
                "{text:?}"
            );
        }
        let _ = satisfies(&text, "*");
        let _ = satisfies("1.0.0", &text);
    }
    // Well-formed versions built from the same generator always parse and round-trip.
    for _ in 0..2_000 {
        let text = format!("{}.{}.{}", rng.next() % 1000, rng.next(), rng.next() % 7);
        assert_eq!(parse(&text).unwrap().to_string(), text);
        parsed += 1;
    }
    assert!(parsed >= 2_000);
}
