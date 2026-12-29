//! Sans-io HTTP/1.1 codec and WebSocket upgrade helpers.
//!
//! The module parses and writes message heads, decodes and encodes bodies as incremental state
//! machines and enforces request-smuggling and size limits. It performs no I/O, owns no sockets,
//! timers or threads and builds for `wasm32-unknown-unknown`.
//!
//! - [`RequestHead`], [`ResponseHead`], [`Method`], [`Version`] and [`HeaderMap`]: heads.
//! - [`RequestDecoder`] and [`ResponseDecoder`]: feed bytes, take [`Event`]s.
//! - [`BodyKind`], [`BodyDecoder`], [`ChunkedEncoder`], [`LengthEncoder`]: body framing.
//! - [`Limits`] and [`Error`].
//! - [`stats`] and [`Stats`]: process-wide decode counters for an observer.
//! - [`upgrade`]: WebSocket upgrade validation and the `101` response from a caller-supplied
//!   accept key.
//!
//! # Examples
//!
//! ```
//! use pawells_core::http::{Event, Limits, RequestDecoder, upgrade};
//!
//! let wire = b"GET /ws HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
//!              Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
//! let mut decoder = RequestDecoder::new(Limits::default());
//! let (used, event) = decoder.decode(wire)?;
//! assert_eq!(used, wire.len());
//! let Event::Head(head) = event else { panic!("a head") };
//! let request = upgrade::validate_request(&head)?;
//! // The caller hashes `request.key()` into the accept key; here a fixed value is used.
//! let response = upgrade::accept_response("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", None)?;
//! assert_eq!(response.status(), 101);
//! # let _ = request;
//! # Ok::<(), pawells_core::http::Error>(())
//! ```

mod body;
mod decoder;
mod error;
mod head;
mod headers;
mod limits;
mod observer;
pub mod upgrade;

pub use body::{BodyDecoder, BodyEvent, BodyKind, ChunkedEncoder, LengthEncoder};
pub use decoder::{Event, RequestDecoder, RequestEvent, ResponseDecoder, ResponseEvent};
pub use error::Error;
pub use head::{Method, RequestHead, ResponseHead, Version};
pub use headers::HeaderMap;
pub use limits::Limits;
pub use observer::{Stats, stats};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/http/README.md")]
struct ReadmeDoctests;
