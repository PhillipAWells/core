//! Fixed-seed byte mutation: no input may panic, and results stay split-independent.
#![cfg(all(feature = "http", feature = "testing"))]
// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod http_support;

use http_support::{run_requests, run_responses};
use pawells_core::http::{Limits, RequestHead, ResponseHead, upgrade};
use pawells_core::testing::{XorShift, property};

const SEEDS: &[&[u8]] = &[
    b"GET /a?b=c HTTP/1.1\r\nHost: h\r\nAccept: */*\r\n\r\n",
    b"POST /b HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\nhello",
    b"POST /c HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\nX-A: b\r\n\r\n",
    b"GET /ws HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
];

const RESP_SEEDS: &[&[u8]] = &[
    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello",
    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n",
    b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n",
];

const INTERESTING: &[u8] = b"\r\n \t:;,\0\xff\x7f0aF-";

fn mutate(rng: &mut XorShift, seed: &[u8]) -> Vec<u8> {
    let mut v = seed.to_vec();
    for _ in 0..=rng.below(4) {
        let len = v.len() as u64;
        let at = rng.below(len.max(1)) as usize;
        match rng.below(5) {
            0 => {
                if let Some(b) = v.get_mut(at) {
                    *b ^= 1 << rng.below(8);
                }
            }
            1 => {
                if at < v.len() {
                    v.remove(at);
                }
            }
            2 => {
                let b = INTERESTING[rng.below(INTERESTING.len() as u64) as usize];
                v.insert(at.min(v.len()), b);
            }
            3 => v.truncate(at),
            _ => {
                let b = rng.next_u32() as u8;
                if let Some(slot) = v.get_mut(at) {
                    *slot = b;
                }
            }
        }
    }
    v
}

fn small_limits() -> Limits {
    Limits::new()
        .with_max_head_bytes(256)
        .with_max_headers(8)
        .with_max_body_bytes(64)
}

#[test]
fn mutated_requests_never_panic_and_are_split_independent() {
    property::check(0xA11CE, 3000, |rng| {
        let seed = SEEDS[rng.below(SEEDS.len() as u64) as usize];
        let wire = mutate(rng, seed);
        let _ = RequestHead::parse(&wire, &small_limits());
        let whole = run_requests(&[&wire], small_limits());
        let at = rng.below(wire.len() as u64 + 1) as usize;
        let (a, b) = wire.split_at(at);
        let split = run_requests(&[a, b], small_limits());
        if whole == split {
            Ok(())
        } else {
            Err(format!(
                "split {at} differs for {wire:?}: {whole:?} vs {split:?}"
            ))
        }
    });
}

#[test]
fn mutated_responses_never_panic_and_are_split_independent() {
    property::check(0xB0B, 3000, |rng| {
        let seed = RESP_SEEDS[rng.below(RESP_SEEDS.len() as u64) as usize];
        let wire = mutate(rng, seed);
        let _ = ResponseHead::parse(&wire, &small_limits());
        let whole = run_responses("GET", &[&wire], small_limits());
        let at = rng.below(wire.len() as u64 + 1) as usize;
        let (a, b) = wire.split_at(at);
        let split = run_responses("GET", &[a, b], small_limits());
        if whole == split {
            Ok(())
        } else {
            Err(format!(
                "split {at} differs for {wire:?}: {whole:?} vs {split:?}"
            ))
        }
    });
}

#[test]
fn random_bytes_never_panic() {
    property::check(0xC0DE, 3000, |rng| {
        let len = rng.below(300) as usize;
        let wire: Vec<u8> = (0..len).map(|_| rng.next_u32() as u8).collect();
        let _ = RequestHead::parse(&wire, &small_limits());
        let _ = run_requests(&[&wire], small_limits());
        let _ = run_responses("HEAD", &[&wire], small_limits());
        Ok(())
    });
}

#[test]
fn mutated_upgrade_requests_never_panic() {
    property::check(0xD00D, 2000, |rng| {
        let wire = mutate(rng, SEEDS[3]);
        if let Ok(Some((head, _))) = RequestHead::parse(&wire, &Limits::default()) {
            let _ = upgrade::validate_request(&head);
        }
        Ok(())
    });
}

#[test]
fn encode_parse_roundtrip_property() {
    use pawells_core::http::{HeaderMap, Method, Version};
    property::check(0xE0E, 500, |rng| {
        let mut headers = HeaderMap::new();
        headers.append("Host", "h").map_err(|e| e.to_string())?;
        for i in 0..rng.below(6) {
            let value: String = (0..rng.below(12))
                .map(|_| char::from(b'a' + rng.below(26) as u8))
                .collect();
            headers
                .append(&format!("X-H{i}"), &value)
                .map_err(|e| e.to_string())?;
        }
        let head = RequestHead::new(
            Method::new("PUT").map_err(|e| e.to_string())?,
            "/p/q?r=1",
            Version::Http11,
            headers,
        )
        .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        head.encode(&mut out);
        match RequestHead::parse(&out, &Limits::default()) {
            Ok(Some((parsed, used))) if parsed == head && used == out.len() => Ok(()),
            other => Err(format!("{other:?}")),
        }
    });
}

/// Iterations of the long property run, from `PAWELLS_HTTP_LONG_FUZZ` (default 200).
fn long_fuzz_iterations() -> usize {
    std::env::var("PAWELLS_HTTP_LONG_FUZZ")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(200)
}

/// Splits `wire` at up to four sorted random points.
fn random_splits<'a>(rng: &mut XorShift, wire: &'a [u8]) -> Vec<&'a [u8]> {
    let mut cuts: Vec<usize> = (0..rng.below(5))
        .map(|_| rng.below(wire.len() as u64 + 1) as usize)
        .collect();
    cuts.sort_unstable();
    let mut parts = Vec::new();
    let mut from = 0;
    for cut in cuts {
        parts.push(&wire[from..cut]);
        from = cut;
    }
    parts.push(&wire[from..]);
    parts
}

/// A long, seeded property run over both decoders: mutated seeds or random bytes, fed whole
/// and in random pieces. Set `PAWELLS_HTTP_LONG_FUZZ=<iterations>` for a long run; the default is
/// a short smoke run.
#[test]
fn long_property_run_is_split_independent() {
    let iterations = long_fuzz_iterations();
    let methods = ["GET", "HEAD", "POST", "CONNECT"];
    property::check(0xF00D_F00D, iterations, |rng| {
        let (wire, request) = match rng.below(3) {
            0 => {
                let seed = SEEDS[rng.below(SEEDS.len() as u64) as usize];
                (mutate(rng, seed), true)
            }
            1 => {
                let seed = RESP_SEEDS[rng.below(RESP_SEEDS.len() as u64) as usize];
                (mutate(rng, seed), false)
            }
            _ => {
                let len = rng.below(200) as usize;
                let bytes = (0..len).map(|_| rng.next_u32() as u8).collect();
                (bytes, rng.next_bool())
            }
        };
        // Pipelined input: sometimes append a second mutated message.
        let mut wire = wire;
        if rng.below(4) == 0 {
            let seed = SEEDS[rng.below(SEEDS.len() as u64) as usize];
            wire.extend(mutate(rng, seed));
        }
        let parts = random_splits(rng, &wire);
        let limits = if rng.next_bool() {
            small_limits()
        } else {
            Limits::default()
        };
        let (whole, split) = if request {
            (run_requests(&[&wire], limits), run_requests(&parts, limits))
        } else {
            let method = methods[rng.below(methods.len() as u64) as usize];
            (
                run_responses(method, &[&wire], limits),
                run_responses(method, &parts, limits),
            )
        };
        if whole == split {
            Ok(())
        } else {
            Err(format!(
                "splits {:?} differ for {wire:?}: {whole:?} vs {split:?}",
                parts.iter().map(|p| p.len()).collect::<Vec<_>>()
            ))
        }
    });
}
