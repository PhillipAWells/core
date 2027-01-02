//! Shared test support: the vendored yaml-test-suite reader, the `test.event`
//! notation, a minimal JSON reader, a SplitMix64 generator, the value
//! generator of the emitter tests and the test-only value dump. Not part of the
//! public API.
#![allow(dead_code)]

pub mod dump;
pub mod events;
pub mod gen_value;
pub mod json_min;
pub mod splitmix;

use std::fs;
use std::path::{Path, PathBuf};

/// Decodes the escapes of the malformed table's `input` column into bytes:
/// `\n`, `\t`, `\r`, `\\`, `\xNN` (one raw byte) and `\u{HEX}` (the character
/// in UTF-8). Any other escape is an error. Other tables use their own,
/// smaller escape sets and keep local decoders.
pub fn unescape_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            continue;
        }
        match chars.next() {
            Some('n') => out.push(b'\n'),
            Some('t') => out.push(b'\t'),
            Some('r') => out.push(b'\r'),
            Some('\\') => out.push(b'\\'),
            Some('x') => {
                let hex: String = chars.by_ref().take(2).collect();
                out.push(u8::from_str_radix(&hex, 16).map_err(|_| "bad \\x escape".to_string())?);
            }
            Some('u') => {
                if chars.next() != Some('{') {
                    return Err("bad \\u escape".to_string());
                }
                let hex: String = chars.by_ref().take_while(|c| *c != '}').collect();
                let c = u32::from_str_radix(&hex, 16)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| "bad \\u escape".to_string())?;
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            _ => return Err("unknown escape".to_string()),
        }
    }
    Ok(out)
}

/// The vendored suite directory.
pub fn suite_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("yaml-test-suite")
}

/// One suite case: `ID` or `ID/NN`.
pub struct Case {
    pub id: String,
    pub dir: PathBuf,
}

impl Case {
    /// The bytes of a case file, or `None` when the case has no such file.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        fs::read(self.dir.join(name)).ok()
    }

    /// The text of a case file; `None` when absent or not UTF-8.
    pub fn read_text(&self, name: &str) -> Option<String> {
        String::from_utf8(self.read(name)?).ok()
    }

    /// Whether the input is invalid (the `error` marker exists).
    pub fn is_error(&self) -> bool {
        self.dir.join("error").is_file()
    }
}

fn is_case_dir(dir: &Path) -> bool {
    dir.join("in.yaml").is_file()
}

fn sorted_subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut found = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir()
                && let Some(name) = entry.file_name().to_str()
            {
                found.push((name.to_string(), path));
            }
        }
    }
    found.sort();
    found
}

/// Every case of the vendored suite, sorted by id.
pub fn cases() -> Vec<Case> {
    let mut all = Vec::new();
    for (id, dir) in sorted_subdirs(&suite_dir()) {
        if is_case_dir(&dir) {
            all.push(Case { id, dir });
            continue;
        }
        for (sub, sub_dir) in sorted_subdirs(&dir) {
            if is_case_dir(&sub_dir) {
                all.push(Case {
                    id: format!("{id}/{sub}"),
                    dir: sub_dir,
                });
            }
        }
    }
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

/// One line of `known-failures.txt`.
pub struct KnownFailure {
    pub id: String,
    pub reason: String,
    pub follow_up: String,
}

/// Reads `known-failures.txt`: lines of `id<TAB>reason<TAB>follow-up`; blank
/// lines and lines starting with `#` are skipped. A malformed line is an error.
pub fn known_failures() -> Result<Vec<KnownFailure>, String> {
    let text = fs::read_to_string(suite_dir().join("known-failures.txt"))
        .map_err(|_| "known-failures.txt unreadable".to_string())?;
    let mut list = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.split('\t');
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some(id), Some(reason), Some(follow_up), None)
                if !id.is_empty() && !reason.is_empty() && !follow_up.is_empty() =>
            {
                list.push(KnownFailure {
                    id: id.to_string(),
                    reason: reason.to_string(),
                    follow_up: follow_up.to_string(),
                });
            }
            _ => {
                return Err(format!(
                    "known-failures.txt line {}: expected 3 fields",
                    n + 1
                ));
            }
        }
    }
    Ok(list)
}
