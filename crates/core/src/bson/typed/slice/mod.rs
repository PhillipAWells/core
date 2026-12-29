//! The borrowing read path: a pull cursor over the input bytes.
//!
//! `reader` holds the validating cursor, `de` the serde deserializer and
//! `from_slice`, `access` the sequence, map, enum and datetime accessors.

pub(crate) mod access;
pub(crate) mod de;
pub(crate) mod reader;
