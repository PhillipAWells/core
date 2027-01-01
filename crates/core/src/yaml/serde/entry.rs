//! Entry points and the multi-document deserializer.
//!
//! The contract is `docs/spec-serde.md` (R301, R302, R324, R325).

use std::sync::{Arc, Mutex, PoisonError};

use ::serde::Deserializer as SerdeDeserializer;
use ::serde::de::{DeserializeOwned, Visitor};

use super::de::NodeDe;
use super::error::DeError;
use super::{from_tree, from_value as from_value_source};
use crate::yaml::compose::alias::Budget;
use crate::yaml::compose::node::Env;
use crate::yaml::limits::Limits;
use crate::yaml::options::Options;
use crate::yaml::span::{Location, Span};
use crate::yaml::stream::{Document, Documents, Stream};
use crate::yaml::value::Value;

/// Reads exactly one document of `text` as `T` under the default [`Options`].
///
/// # Errors
///
/// [`DeError`] when the text is not exactly one valid document or does not fit `T`.
///
/// # Examples
///
/// ```
/// use serde::Deserialize;
///
/// #[derive(Deserialize)]
/// struct Job {
///     image: String,
///     retries: u8,
/// }
///
/// let job: Job = pawells_core::yaml::from_str("image: rust\nretries: 2\n")?;
/// assert_eq!(job.image, "rust");
/// assert_eq!(job.retries, 2);
/// # Ok::<(), pawells_core::yaml::DeError>(())
/// ```
pub fn from_str<T: DeserializeOwned>(text: &str) -> Result<T, DeError> {
    from_str_with(text, &Options::new())
}

/// Reads exactly one document of `text` as `T` under `options`.
///
/// # Errors
///
/// [`DeError`] when the text is not exactly one valid document (none or
/// several is `Semantic(ExpectedOneDocument)` wrapped in `DeError::Yaml`) or
/// does not fit `T`.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{DeError, Options, YamlError};
///
/// let two = "a: 1\n---\na: 2\n";
/// let error = pawells_core::yaml::from_str_with::<serde::de::IgnoredAny>(two, &Options::new())
///     .expect_err("two documents");
/// assert!(matches!(error, DeError::Yaml(YamlError::Semantic { .. })));
/// ```
pub fn from_str_with<T: DeserializeOwned>(text: &str, options: &Options) -> Result<T, DeError> {
    let stream = Stream::parse(text, options)?;
    let mut documents = stream.documents();
    match (documents.next(), documents.next()) {
        // `run` locates the errors of the deserializer's own call. This
        // `map_err` locates the ones a `Deserialize` impl makes after that call
        // returned (a `try_from` conversion, a `custom` error); a located error
        // passes through unchanged.
        (Some(document), None) => T::deserialize(DocumentDeserializer {
            stream: &stream,
            document,
            budget: shared_budget(options),
        })
        .map_err(|error| attach_location(&stream, &document, error)),
        (None, _) => Err(DeError::Yaml(stream.one_document_error(text.len()))),
        (Some(_), Some(extra)) => Err(DeError::Yaml(stream.one_document_error(extra.span().start))),
    }
}

/// Reads every document of `text` as `T`, in order; the first error stops.
///
/// The node budget (`max_nodes`) and the budget of bytes copied by alias
/// expansion (`max_bytes`) span the whole stream, as for
/// [`parse_all`](crate::yaml::parse_all).
///
/// # Errors
///
/// [`DeError`] for the first document that is invalid or does not fit `T`.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::Options;
///
/// let all: Vec<u8> = pawells_core::yaml::from_str_all("1\n---\n2\n", &Options::new())?;
/// assert_eq!(all, [1, 2]);
/// # Ok::<(), pawells_core::yaml::DeError>(())
/// ```
pub fn from_str_all<T: DeserializeOwned>(text: &str, options: &Options) -> Result<Vec<T>, DeError> {
    let stream = Stream::parse(text, options)?;
    let mut out = Vec::new();
    for deserializer in DocumentDeserializers::new(&stream) {
        let document = deserializer.document;
        // As in `from_str_with`: errors made after the deserializer returned.
        out.push(
            T::deserialize(deserializer)
                .map_err(|error| attach_location(&stream, &document, error))?,
        );
    }
    Ok(out)
}

/// Reads `value` as `T` under the default [`Limits`].
///
/// # Errors
///
/// [`DeError`] when `value` does not fit `T` or a budget is exceeded.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::Value;
///
/// let value = Value::Sequence(vec![Value::from(1_i64), Value::from(2_i64)]);
/// let numbers: Vec<u8> = pawells_core::yaml::from_value(&value)?;
/// assert_eq!(numbers, [1, 2]);
/// assert!(pawells_core::yaml::from_value::<u8>(&Value::Null).is_err());
/// # Ok::<(), pawells_core::yaml::DeError>(())
/// ```
pub fn from_value<T: DeserializeOwned>(value: &Value) -> Result<T, DeError> {
    from_value_with(value, &Limits::new())
}

/// Reads `value` as `T` under `limits`.
///
/// Depth is capped at the smaller of `max_depth` and 256. It counts containers,
/// and every tag directly inside another tag (a single tag adds no level), as
/// [`to_value_with`](crate::yaml::to_value_with) does. Reading into `T`, from a value
/// or from text, also allows at most 1024 `Option` and newtype struct targets
/// on one path from the root, so a type that wraps itself ends in an error;
/// this does not cover what serde reads from its own buffer (untagged and
/// internally tagged enums, `flatten`, and an adjacently tagged enum with the
/// content before the tag). No stack size is guaranteed to be enough for every
/// accepted value.
///
/// # Errors
///
/// [`DeError`] when `value` does not fit `T` or a budget is exceeded.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Limits, Value};
///
/// let value = Value::String("text".to_owned());
/// let text: String = pawells_core::yaml::from_value_with(&value, &Limits::new())?;
/// assert_eq!(text, "text");
/// # Ok::<(), pawells_core::yaml::DeError>(())
/// ```
pub fn from_value_with<T: DeserializeOwned>(value: &Value, limits: &Limits) -> Result<T, DeError> {
    let source = from_value_source::build(value, limits)?;
    T::deserialize(NodeDe::new(&source))
}

/// Iterates the documents of a [`Stream`] as deserializers, composing each
/// one only when it is used.
///
/// The deserializers of one iterator share a node budget (`max_nodes`) and a
/// budget of bytes copied by alias expansion (`max_bytes`): together the
/// documents they compose stay within them, as for
/// [`parse_all`](crate::yaml::parse_all).
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{DocumentDeserializers, Options, Stream};
/// use serde::Deserialize;
///
/// let stream = Stream::parse("1\n---\n2\n", &Options::new())?;
/// let mut total = 0_u32;
/// for document in DocumentDeserializers::new(&stream) {
///     total += u32::deserialize(document)?;
/// }
/// assert_eq!(total, 3);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct DocumentDeserializers<'s> {
    stream: &'s Stream,
    documents: Documents<'s>,
    budget: Arc<Mutex<Budget>>,
}

impl<'s> DocumentDeserializers<'s> {
    /// A deserializer over the documents of `stream`.
    #[must_use]
    pub fn new(stream: &'s Stream) -> Self {
        Self {
            stream,
            documents: stream.documents(),
            budget: shared_budget(stream.options()),
        }
    }
}

/// A fresh budget under the limits of `options`, to share between documents.
fn shared_budget(options: &Options) -> Arc<Mutex<Budget>> {
    Arc::new(Mutex::new(Budget::for_limits(options.limits())))
}

impl std::fmt::Debug for DocumentDeserializers<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentDeserializers")
            .finish_non_exhaustive()
    }
}

impl<'s> Iterator for DocumentDeserializers<'s> {
    type Item = DocumentDeserializer<'s>;

    fn next(&mut self) -> Option<Self::Item> {
        self.documents.next().map(|document| DocumentDeserializer {
            stream: self.stream,
            document,
            budget: Arc::clone(&self.budget),
        })
    }
}

/// A `serde::Deserializer` over one document; one call consumes it.
///
/// The document is composed when a `deserialize_*` method runs. Parse and
/// compose errors surface from that call as `DeError::Yaml`.
pub struct DocumentDeserializer<'s> {
    stream: &'s Stream,
    document: Document<'s>,
    /// The budget shared with the other documents of the iterator.
    budget: Arc<Mutex<Budget>>,
}

impl std::fmt::Debug for DocumentDeserializer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentDeserializer")
            .finish_non_exhaustive()
    }
}

impl DocumentDeserializer<'_> {
    /// Composes the document, builds its arena and runs `f` on the root,
    /// attaching a location to a data error.
    fn run<T>(self, f: impl FnOnce(NodeDe<'_>) -> Result<T, DeError>) -> Result<T, DeError> {
        let tree = {
            // A poisoned lock still holds a valid count: charging is never
            // left half done.
            let mut budget = self.budget.lock().unwrap_or_else(PoisonError::into_inner);
            self.document.tree_in(&mut budget)?
        };
        let env = Env {
            text: self.stream.text(),
            options: self.document.options(),
            produced: tree.produced,
        };
        let result = from_tree::build(&tree, &env).and_then(|source| f(NodeDe::new(&source)));
        result.map_err(|error| attach_location(self.stream, &self.document, error))
    }
}

/// Gives a `Data` error without a location the span of its path in the
/// document: the longest addressable prefix of the path, else the document
/// start. Other errors are returned unchanged.
fn attach_location(stream: &Stream, document: &Document<'_>, error: DeError) -> DeError {
    if !matches!(error, DeError::Data { at: None, .. }) {
        return error;
    }
    let span = document.span_of_longest_prefix(&error.path());
    let span = span.unwrap_or_else(|| {
        let start = document.span().start;
        Span::new(start, start)
    });
    error.with_location(Location::new(span, stream.position(span.start)))
}

macro_rules! document_methods {
    ($($name:ident($($arg:ident: $ty:ty),*);)*) => {
        $(
            fn $name<V: Visitor<'de>>(
                self,
                $($arg: $ty,)*
                visitor: V,
            ) -> Result<V::Value, DeError> {
                self.run(|node| node.$name($($arg,)* visitor))
            }
        )*
    };
}

impl<'de> SerdeDeserializer<'de> for DocumentDeserializer<'_> {
    type Error = DeError;

    document_methods! {
        deserialize_any();
        deserialize_bool();
        deserialize_i8();
        deserialize_i16();
        deserialize_i32();
        deserialize_i64();
        deserialize_i128();
        deserialize_u8();
        deserialize_u16();
        deserialize_u32();
        deserialize_u64();
        deserialize_u128();
        deserialize_f32();
        deserialize_f64();
        deserialize_char();
        deserialize_str();
        deserialize_string();
        deserialize_bytes();
        deserialize_byte_buf();
        deserialize_option();
        deserialize_unit();
        deserialize_unit_struct(name: &'static str);
        deserialize_newtype_struct(name: &'static str);
        deserialize_seq();
        deserialize_tuple(len: usize);
        deserialize_tuple_struct(name: &'static str, len: usize);
        deserialize_map();
        deserialize_struct(name: &'static str, fields: &'static [&'static str]);
        deserialize_enum(name: &'static str, variants: &'static [&'static str]);
        deserialize_identifier();
        deserialize_ignored_any();
    }

    fn is_human_readable(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::error::{SemanticKind, YamlError};
    use crate::yaml::serde::error::DataKind;
    use crate::yaml::value::Path;

    fn data(path: &Path) -> DeError {
        let mut error = DeError::data(DataKind::Custom);
        for segment in path.segments().iter().rev() {
            error.push_front(segment.clone());
        }
        error
    }

    fn located(text: &str, path: &Path) -> Location {
        let stream = Stream::parse(text, &Options::new()).expect("parses");
        let document = stream.documents().next().expect("document");
        attach_location(&stream, &document, data(path))
            .location()
            .expect("located")
    }

    fn slice(text: &str, location: Location) -> &str {
        location.span.slice(text).expect("in range")
    }

    #[test]
    fn full_path_locates_the_value() {
        let text = "a:\n  - 1\n  - two\n";
        let at = located(text, &Path::root().key("a").index(1));
        assert_eq!(slice(text, at), "two");
        assert_eq!(at.position.line, 3);
    }

    #[test]
    fn missing_tail_falls_back_to_the_longest_prefix() {
        let text = "a:\n  b: 1\n";
        let at = located(text, &Path::root().key("a").key("zzz").index(4));
        assert_eq!(slice(text, at), "b: 1");
        assert_eq!(at.position.line, 2);
    }

    #[test]
    fn unknown_head_falls_back_to_the_root() {
        let text = "a: 1\n";
        let at = located(text, &Path::root().key("nope"));
        assert_eq!(at.position.line, 1);
        assert_eq!(slice(text, at), "a: 1");
    }

    #[test]
    fn empty_document_falls_back_to_its_empty_root() {
        let text = "---\n";
        let at = located(text, &Path::root().key("a"));
        assert!(at.span.is_empty());
        assert_eq!(at.position.line, 1);
    }

    #[test]
    fn alias_error_points_at_the_alias() {
        let text = "base: &b {x: 1}\nuse: *b\n";
        let at = located(text, &Path::root().key("use").key("x"));
        assert_eq!(slice(text, at), "*b");
    }

    #[test]
    fn existing_location_and_yaml_errors_are_kept() {
        let text = "a: 1\n";
        let stream = Stream::parse(text, &Options::new()).expect("parses");
        let document = stream.documents().next().expect("document");
        let with =
            data(&Path::root()).with_location(Location::new(Span::new(2, 3), stream.position(2)));
        let kept = attach_location(&stream, &document, with.clone());
        assert_eq!(kept, with);
        let yaml = DeError::Yaml(stream.one_document_error(0));
        assert_eq!(attach_location(&stream, &document, yaml.clone()), yaml);
    }

    #[test]
    fn from_str_requires_exactly_one_document() {
        let options = Options::new();
        for text in ["", "# only a comment\n", "a: 1\n---\nb: 2\n"] {
            let expected = crate::yaml::parse(text, &options).expect_err("not one document");
            assert!(matches!(
                expected,
                YamlError::Semantic {
                    kind: SemanticKind::ExpectedOneDocument,
                    ..
                }
            ));
            let error = from_str_with::<::serde::de::IgnoredAny>(text, &options)
                .expect_err("not one document");
            assert_eq!(error, DeError::Yaml(expected));
        }
    }

    #[test]
    fn from_str_all_of_no_documents_is_empty() {
        let all =
            from_str_all::<::serde::de::IgnoredAny>("# nothing\n", &Options::new()).expect("reads");
        assert!(all.is_empty());
    }

    #[test]
    fn syntax_errors_pass_through_unchanged() {
        let text = "a: [1, 2\n";
        let expected = crate::yaml::parse(text, &Options::new()).expect_err("syntax error");
        let error = from_str_all::<::serde::de::IgnoredAny>(text, &Options::new())
            .expect_err("syntax error");
        assert_eq!(error, DeError::Yaml(expected));
    }

    #[test]
    fn document_deserializer_is_human_readable() {
        let stream = Stream::parse("a: 1\n", &Options::new()).expect("parses");
        let document = DocumentDeserializers::new(&stream)
            .next()
            .expect("document");
        assert!(SerdeDeserializer::is_human_readable(&document));
        assert_eq!(format!("{document:?}"), "DocumentDeserializer { .. }");
    }
    /// Reads a `u8`, then fails with a `custom` error after the deserializer
    /// call has returned, as a `try_from` conversion does.
    #[derive(Debug)]
    struct Late;

    impl<'de> ::serde::Deserialize<'de> for Late {
        fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            let _ = <u8 as ::serde::Deserialize>::deserialize(deserializer)?;
            Err(<D::Error as ::serde::de::Error>::custom("late"))
        }
    }

    #[test]
    fn an_error_made_after_the_call_is_located_by_the_outer_map_err() {
        let text = "\n\n7\n";
        for error in [
            from_str_with::<Late>(text, &Options::new()).expect_err("late error"),
            from_str_all::<Late>(text, &Options::new()).expect_err("late error"),
        ] {
            let at = error.location().expect("located");
            assert_eq!(at.position.line, 3, "the root node, not the document start");
        }
    }

    #[test]
    fn the_longest_prefix_crosses_aliases_and_merges_in_one_walk() {
        let text = "base: &b {x: {y: 1}}\nuse:\n  <<: *b\n";
        let at = located(text, &Path::root().key("use").key("x").key("nope"));
        assert_eq!(slice(text, at), "*b");
        let at = located(text, &Path::root().key("base").key("x").key("y").index(3));
        assert_eq!(slice(text, at), "1");
    }
}
