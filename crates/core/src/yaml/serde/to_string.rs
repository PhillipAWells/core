//! `to_string`: serialize any `Serialize` type into YAML text.
//!
//! The text is [`to_value_with`] followed by [`emit`]; the contract is R358 and
//! R359 of `docs/spec-emit.md`.

use ::serde::Serialize;

use super::error::{SerError, SerKind};
use super::ser::to_value_with;
use crate::yaml::emit::emit;
use crate::yaml::emit::options::EmitOptions;

/// Serializes `value` into one YAML document under the default
/// [`EmitOptions`].
///
/// This is [`to_string_with`] under `EmitOptions::new()`.
///
/// For a type with derived `Serialize` and `Deserialize`, [`from_str`] reads
/// the returned text back as an equal value. The exceptions are:
///
/// - `Some(x)` in an `Option` where `x` serializes to null (`Some(())`,
///   `Some` of a unit struct, `Some(Value::Null)`, `Some(None)`, or a newtype
///   struct around one of these) reads back as `None`;
/// - `NaN` loses its sign and payload;
/// - types whose derived form does not round-trip through [`to_value`] and
///   [`from_value`], for example with attributes that skip a field in one
///   direction, or untagged variants that overlap.
///
/// Data with the reserved key `$pawells-yaml::tagged`, which `#[serde(flatten)]` on
/// a tagged node produces, is not written: it is
/// [`SerKind::ReservedKey`].
///
/// [`from_str`]: crate::yaml::from_str
/// [`from_value`]: crate::yaml::from_value
/// [`to_value`]: crate::yaml::to_value
///
/// # Errors
///
/// As [`to_string_with`].
///
/// # Examples
///
/// ```
/// use serde::{Deserialize, Serialize};
///
/// #[derive(Debug, PartialEq, Serialize, Deserialize)]
/// struct Job {
///     image: String,
///     retries: u8,
/// }
///
/// let job = Job {
///     image: "1.10".to_owned(),
///     retries: 2,
/// };
/// let text = pawells_core::yaml::to_string(&job)?;
/// assert_eq!(text, "image: '1.10'\nretries: 2\n");
/// assert_eq!(pawells_core::yaml::from_str::<Job>(&text)?, job);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn to_string<T: Serialize + ?Sized>(value: &T) -> Result<String, SerError> {
    to_string_with(value, &EmitOptions::new())
}

/// Serializes `value` into one YAML document under `options`.
///
/// The value is first serialized as [`to_value_with`] does it, under the limits
/// of `options`, and the result is then written as [`emit()`] writes it.
///
/// The first step has budgets of its own, which differ from those of
/// [`emit()`]: depth (capped at the smaller of `max_depth` and 256, as in
/// `emit`) also counts every tag directly inside another tag (a single tag adds
/// no level); more than 1024 `Some` and newtype struct wrappers on one path from
/// the root are a depth error, whatever `max_depth` is; every tagged node
/// counts two more values against `max_nodes` than `emit` counts (three in all
/// around a scalar); and the text of a tag is checked against
/// `max_scalar_bytes` before it is encoded.
///
/// [`to_value_with`]: crate::yaml::to_value_with
/// [`emit()`]: crate::yaml::emit()
///
/// # Errors
///
/// [`SerError`] without any part of the data. An error of the first step is the
/// one `to_value_with` returns. An error of the second step, an exceeded limit
/// included, has the kind [`SerKind::Emit`]: the value is outside what can be
/// written (see [`EmitError`](crate::yaml::EmitError)) or the text is beyond a limit.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{EmitError, EmitOptions, SerKind, Tag, Tagged, Value};
///
/// let options = EmitOptions::new().with_indent(4);
/// let text = pawells_core::yaml::to_string_with(&[[1, 2]], &options)?;
/// assert_eq!(text, "- - 1\n  - 2\n");
///
/// // Under a local tag a number would read back as a string.
/// let tagged = Value::Tagged(Box::new(Tagged::new(Tag::new("!x"), Value::from(1_i64))));
/// let error = pawells_core::yaml::to_string_with(&tagged, &options).expect_err("tagged number");
/// assert_eq!(error.kind(), SerKind::Emit(EmitError::TaggedScalar));
/// # Ok::<(), pawells_core::yaml::SerError>(())
/// ```
pub fn to_string_with<T: Serialize + ?Sized>(
    value: &T,
    options: &EmitOptions,
) -> Result<String, SerError> {
    let tree = to_value_with(value, options.limits())?;
    emit(&tree, options).map_err(|error| SerError::new(SerKind::Emit(error)))
}
