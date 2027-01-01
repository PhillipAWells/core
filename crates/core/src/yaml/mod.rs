//! Strict YAML 1.2 core-schema parser with a lossless concrete syntax tree,
//! and an emitter.
//!
//! The module parses YAML text into a lossless CST (every input byte belongs
//! to exactly one node), composes it into a dynamic value, writes such a value
//! as new YAML text ([`emit()`], [`emit_all`]), and offers an optional typed
//! (serde) layer behind the `yaml-serde` feature, which reads text into typed data
//! and writes typed data as a value or as text. It performs no I/O and holds
//! no clock or entropy source.
//!
//! Every public item has exactly one path, `pawells_core::yaml::<Item>`; the modules are
//! private.
//!
//! ```
//! use pawells_core::yaml::{Options, Path, Stream};
//!
//! let text = "name: demo # app\nports: [80, 443]\n";
//! let stream = Stream::parse(text, &Options::new())?;
//! assert_eq!(stream.text(), text);
//! let doc = stream.documents().next().expect("one document");
//! let port = doc.get(&Path::root().key("ports").index(1)).expect("explicit entry");
//! assert_eq!(port.text(), "443");
//! assert!(doc.value()?.as_mapping().is_some());
//! # Ok::<(), pawells_core::yaml::YamlError>(())
//! ```
//!
//! The modules are not public:
//!
//! ```compile_fail,E0603
//! use pawells_core::yaml::stream::Stream;
//! ```
//!
//! The contract is in `docs/yaml/SPEC.md`.

mod compose;
mod cst;
mod emit;
mod error;
mod events;
mod limits;
mod options;
mod parser;
mod scanner;
#[cfg(feature = "yaml-serde")]
mod serde;
mod span;
mod stream;
mod value;

#[cfg(feature = "yaml-serde")]
pub use crate::yaml::serde::{
    entry::{
        DocumentDeserializer, DocumentDeserializers, from_str, from_str_all, from_str_with,
        from_value, from_value_with,
    },
    error::{Category, DataKind, DeError, SerError, SerKind},
    ser::{to_value, to_value_with},
    to_string::{to_string, to_string_with},
};
pub use cst::{NodeKind, ScalarStyle, TokenKind};
pub use emit::{emit, emit_all, error::EmitError, options::EmitOptions};
pub use error::{EncodingKind, LimitKind, SemanticKind, SyntaxKind, YamlError};
pub use events::{Event, EventKind};
pub use limits::Limits;
pub use options::{DuplicateKeys, Options};
pub use span::{LineIndex, Location, Position, Span};
pub use stream::{
    Document, Documents, EntryRef, Events, MappingRef, NodeRef, ScalarRef, SequenceRef, Stream,
    TokenRef, parse, parse_all,
};
pub use value::{Mapping, Number, Path, Segment, Tag, Tagged, Value};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/yaml/README.md")]
struct ReadmeDoctests;
