#![cfg(feature = "uri")]

//! The URI cases shared with the TypeScript package, in `testdata/vectors/` at the repository
//! root. The files are read at run time, so only running this test needs them.

// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use pawells_core::uri::{
    HttpOptions, UriError, UriPolicy, classify_private_host, secure_http_uri, secure_uri,
    secure_ws_uri,
};
use serde_json::{Map, Value};

fn cases(file: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../testdata/vectors/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let mut document: Value = serde_json::from_str(&text).unwrap();
    let cases = document["cases"].take();
    let cases = cases.as_array().unwrap().clone();
    assert!(!cases.is_empty(), "{file}: no cases");
    cases
}

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string in {case}"))
}

/// A string or an explicit `null`; a missing key or any other value fails the test.
fn optional_text<'a>(case: &'a Value, key: &str) -> Option<&'a str> {
    match case.get(key) {
        Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value),
        _ => panic!("{key} is not a string or null in {case}"),
    }
}

#[test]
fn private_hosts() {
    let mut failures = Vec::new();
    for case in cases("private-hosts.json") {
        let found = classify_private_host(text(&case, "host"));
        let class = found.as_ref().map(|host| host.class.to_string());
        let embedded = found
            .and_then(|host| host.embedded_ipv4)
            .map(|ip| ip.to_string());
        if class.as_deref() != optional_text(&case, "class")
            || embedded.as_deref() != optional_text(&case, "embeddedIPv4")
        {
            failures.push(format!("{case}: got {class:?}, {embedded:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn strings(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry.as_str().unwrap())
        .collect()
}

/// Runs one case. An option this test does not know fails it, so that no case is half applied.
fn validate(uri: &str, policy: &Map<String, Value>) -> Result<(), UriError> {
    let entry = policy["entry"].as_str().unwrap();
    let options = policy.iter().filter(|(key, _)| *key != "entry");
    match entry {
        "http" => {
            let mut http = HttpOptions::default();
            for (key, value) in options {
                let allow = value.as_bool().unwrap();
                http = match key.as_str() {
                    "allowPrivateIpRanges" => http.with_allow_private_ip_ranges(allow),
                    "allowInsecureHttp" => http.with_allow_insecure_http(allow),
                    _ => panic!("unknown http option {key}"),
                };
            }
            secure_http_uri(uri, &http).map(drop)
        }
        "ws" => {
            assert_eq!(options.count(), 0, "ws takes no options");
            secure_ws_uri(uri).map(drop)
        }
        "uri" => {
            let mut general = UriPolicy::default();
            for (key, value) in options {
                general = match key.as_str() {
                    "allowedSchemes" => general.with_allowed_schemes(strings(value)),
                    "plaintextSchemes" => general.with_plaintext_schemes(strings(value)),
                    "allowPlaintext" => general.with_allow_plaintext(value.as_bool().unwrap()),
                    "blockPrivateHosts" => {
                        general.with_block_private_hosts(value.as_bool().unwrap())
                    }
                    _ => panic!("unknown uri option {key}"),
                };
            }
            secure_uri(uri, &general).map(drop)
        }
        _ => panic!("unknown entry {entry}"),
    }
}

fn outcome(result: &Result<(), UriError>) -> &'static str {
    match result {
        Ok(()) => "ok",
        Err(UriError::Invalid { .. }) => "invalid",
        Err(UriError::TooLong { .. }) => "too-long",
        Err(UriError::DisallowedScheme { .. }) => "disallowed-scheme",
        Err(UriError::Insecure { .. }) => "insecure",
        Err(UriError::PrivateHost(_)) => "private-host",
        Err(UriError::MissingHost { .. }) => "missing-host",
        Err(_) => "unknown",
    }
}

#[test]
fn secure_uris() {
    let mut failures = Vec::new();
    for case in cases("secure-uri.json") {
        let result = validate(text(&case, "uri"), case["policy"].as_object().unwrap());
        if outcome(&result) != text(&case, "outcome") {
            failures.push(format!("{case}: got {}", outcome(&result)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
