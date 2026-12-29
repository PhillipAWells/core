//! Shared helpers for the integration tests.
#![allow(dead_code)] // each test binary uses a different subset

use pawells_core::http::{Error, Event, Limits, Method, RequestDecoder, ResponseDecoder};

/// One normalized event: heads as their wire form, adjacent data runs merged.
pub type Transcript = Vec<String>;

fn push_data(out: &mut Transcript, d: &[u8]) {
    if d.is_empty() {
        return;
    }
    let text = format!("DATA {}", String::from_utf8_lossy(d).escape_debug());
    if let Some(last) = out.last_mut()
        && let Some(prev) = last.strip_prefix("DATA ")
    {
        *last = format!("DATA {prev}{}", text.trim_start_matches("DATA "));
        return;
    }
    out.push(text);
}

fn wire(head_out: Vec<u8>) -> String {
    format!("HEAD {}", String::from_utf8_lossy(&head_out).escape_debug())
}

/// Decodes requests from `chunks`; returns the transcript, or the transcript so far and the error.
pub fn run_requests(chunks: &[&[u8]], limits: Limits) -> (Transcript, Option<Error>) {
    let mut dec = RequestDecoder::new(limits);
    let mut out = Transcript::new();
    // The recommended buffer pattern: advance an offset per event and compact the buffer once
    // per read, never drain from the front per event.
    let mut pending: Vec<u8> = Vec::new();
    let mut pos = 0usize;
    for chunk in chunks {
        pending.drain(..pos);
        pos = 0;
        pending.extend_from_slice(chunk);
        loop {
            let (used, event) = match dec.decode(&pending[pos..]) {
                Ok(v) => v,
                Err(e) => return (out, Some(e)),
            };
            match event {
                Event::Head(h) => {
                    let mut w = Vec::new();
                    h.encode(&mut w);
                    out.push(wire(w));
                }
                Event::Data(d) => push_data(&mut out, d),
                Event::Trailers(t) => {
                    out.push(format!("TRAILERS {:?}", t.iter().collect::<Vec<_>>()))
                }
                Event::End => out.push("END".to_owned()),
                Event::NeedMore => {
                    pos += used;
                    break;
                }
                _ => {}
            }
            pos += used;
        }
    }
    if let Err(e) = dec.finish() {
        return (out, Some(e));
    }
    (out, None)
}

/// Decodes responses to `method` requests from `chunks`.
pub fn run_responses(
    method: &str,
    chunks: &[&[u8]],
    limits: Limits,
) -> (Transcript, Option<Error>) {
    let mut dec = ResponseDecoder::new(limits, Method::new(method).unwrap());
    let mut out = Transcript::new();
    // The recommended buffer pattern: advance an offset per event and compact the buffer once
    // per read, never drain from the front per event.
    let mut pending: Vec<u8> = Vec::new();
    let mut pos = 0usize;
    for chunk in chunks {
        pending.drain(..pos);
        pos = 0;
        pending.extend_from_slice(chunk);
        loop {
            let (used, event) = match dec.decode(&pending[pos..]) {
                Ok(v) => v,
                Err(e) => return (out, Some(e)),
            };
            match event {
                Event::Head(h) => {
                    let mut w = Vec::new();
                    h.encode(&mut w);
                    out.push(wire(w));
                }
                Event::Data(d) => push_data(&mut out, d),
                Event::Trailers(t) => {
                    out.push(format!("TRAILERS {:?}", t.iter().collect::<Vec<_>>()))
                }
                Event::End => out.push("END".to_owned()),
                Event::NeedMore => {
                    pos += used;
                    break;
                }
                _ => {}
            }
            pos += used;
        }
    }
    if let Err(e) = dec.finish() {
        return (out, Some(e));
    }
    (out, None)
}
