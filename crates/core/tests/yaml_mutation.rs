//! Fixed-seed mutation test over the configuration corpus.
//!
//! Every corpus file is mutated by a single-byte replacement, a byte
//! deletion, a byte insertion, a truncation and a line swap (a fixed number of
//! mutants per file and operator, from a SplitMix64 generator with a fixed
//! seed). For every mutant: no panic; if the bytes are accepted, the stream
//! keeps text identity (I1), every document composes or errors without a
//! panic, and a second parse gives the same verdict; if they are rejected, the
//! error's location lies inside the input. There is no timing check: the
//! mutant budget is the bound, and a hang would stall the run.
//!
//! Failure output carries the file name, the operator and the mutant number,
//! never input bytes.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use common::splitmix::Rng;
use pawells_core::yaml::{Options, Stream, YamlError};

/// Mutants per file and operator.
const PER_OPERATOR: usize = 80;
const SEED: u64 = 0x005e_ed0f_ca11_ab1e;

/// Bytes worth inserting: structure, quoting, whitespace, controls, non-ASCII.
const INTERESTING: &[u8] = b"\n\r\t :-?#&*!|>'\"%@`{}[],\\\x00\x01\x7f\xc3\xa9\xef\xbb\xbf0.";

fn corpus() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("gitlab");
    let mut names: Vec<String> = fs::read_dir(dir.clone())
        .expect("corpus directory")
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let bytes = fs::read(dir.join(&name).join("in.yml")).expect("in.yml");
            (name, bytes)
        })
        .collect()
}

#[derive(Clone, Copy, Debug)]
enum Operator {
    Replace,
    Delete,
    Insert,
    Truncate,
    SwapLines,
}

const OPERATORS: [Operator; 5] = [
    Operator::Replace,
    Operator::Delete,
    Operator::Insert,
    Operator::Truncate,
    Operator::SwapLines,
];

fn mutate(input: &[u8], operator: Operator, rng: &mut Rng) -> Vec<u8> {
    let mut out = input.to_vec();
    if out.is_empty() {
        out.push(INTERESTING[rng.below(INTERESTING.len())]);
        return out;
    }
    let at = rng.below(out.len());
    match operator {
        Operator::Replace => {
            if let Some(b) = out.get_mut(at) {
                *b = INTERESTING[rng.below(INTERESTING.len())];
            }
        }
        Operator::Delete => {
            out.remove(at);
        }
        Operator::Insert => {
            out.insert(at, INTERESTING[rng.below(INTERESTING.len())]);
        }
        Operator::Truncate => out.truncate(at),
        Operator::SwapLines => {
            let mut lines: Vec<&[u8]> = input.split_inclusive(|b| *b == b'\n').collect();
            if lines.len() >= 2 {
                let a = rng.below(lines.len());
                let b = rng.below(lines.len());
                lines.swap(a, b);
            }
            out = lines.concat();
        }
    }
    out
}

/// The verdict of one parse: `Ok(documents)` or the error.
fn verdict(bytes: &[u8]) -> Result<usize, YamlError> {
    let stream = Stream::from_slice(bytes, &Options::new())?;
    if stream.text().as_bytes() != bytes {
        // Identity (I1) is the invariant under test.
        panic!("identity broken");
    }
    let mut documents = 0;
    for document in stream.documents() {
        document.value()?;
        documents += 1;
    }
    Ok(documents)
}

fn check(name: &str, operator: Operator, n: usize, bytes: &[u8]) -> Result<(), String> {
    let first = catch_unwind(AssertUnwindSafe(|| verdict(bytes)))
        .map_err(|_| format!("{name} {operator:?} #{n}: panic or identity broken"))?;
    let second = catch_unwind(AssertUnwindSafe(|| verdict(bytes)))
        .map_err(|_| format!("{name} {operator:?} #{n}: panic on second parse"))?;
    if first != second {
        return Err(format!(
            "{name} {operator:?} #{n}: verdict is not deterministic"
        ));
    }
    if let Err(error) = first
        && let Some(at) = error.location()
    {
        if at.span.start > bytes.len() || at.span.end > bytes.len() {
            return Err(format!(
                "{name} {operator:?} #{n}: location outside the input"
            ));
        }
        if at.position.line == 0 || at.position.column == 0 {
            return Err(format!("{name} {operator:?} #{n}: position is not 1-based"));
        }
    }
    Ok(())
}

#[test]
fn mutants_never_panic_and_keep_the_invariants() {
    let mut rng = Rng::new(SEED);
    let mut failures = Vec::new();
    let mut total = 0usize;
    for (name, input) in corpus() {
        for operator in OPERATORS {
            for n in 0..PER_OPERATOR {
                let mutant = mutate(&input, operator, &mut rng);
                total += 1;
                if let Err(message) = check(&name, operator, n, &mutant) {
                    failures.push(message);
                }
            }
        }
    }
    assert!(total >= 5_000, "only {total} mutants ran");
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_unmutated_corpus_is_accepted() {
    for (name, input) in corpus() {
        assert!(verdict(&input).is_ok(), "{name}: rejected");
    }
}

#[test]
fn every_prefix_of_a_small_file_is_handled() {
    let input = fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("data")
            .join("yaml")
            .join("gitlab")
            .join("script-blocks")
            .join("in.yml"),
    )
    .expect("in.yml");
    for len in 0..=input.len() {
        let prefix = input.get(..len).unwrap_or(&[]);
        if let Err(message) = check("script-blocks", Operator::Truncate, len, prefix) {
            panic!("{message}");
        }
    }
}
