//! Reads the cases shared with the TypeScript package, in `testdata/vectors/` at the repository
//! root. The files are read at run time, so only running these tests needs them.

use serde_json::Value;

/// The list `key` of the vector file `file`.
pub fn list(file: &str, key: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../testdata/vectors/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let document: Value = serde_json::from_str(&text).unwrap();
    let cases = document[key].as_array().unwrap().clone();
    assert!(!cases.is_empty(), "{file}: no {key}");
    cases
}

pub fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string in {case}"))
}
