//! `encode`, `decode` and `validate`.

use std::collections::BTreeMap;

use super::error::BsonError;
use super::limits::Limits;
use super::value::{BsonDocument, BsonValue};
use super::walk::{
    Noop, Scalar, T_ARRAY, T_BINARY, T_BOOL, T_DATETIME, T_DOCUMENT, T_DOUBLE, T_INT32, T_INT64,
    T_NULL, T_STRING, Visitor, push_index, walk,
};

/// Checks that `bytes` is one canonical document, without building a tree.
///
/// Succeeds exactly when [`decode`] succeeds on the same input and limits.
///
/// # Errors
///
/// The first rule the input breaks; see [`BsonError`]. The input is never
/// normalised.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{validate, Limits};
///
/// let empty = [5, 0, 0, 0, 0];
/// assert!(validate(&empty, &Limits::default()).is_ok());
/// assert!(validate(&empty[..4], &Limits::default()).is_err());
/// ```
pub fn validate(bytes: &[u8], limits: &Limits) -> Result<(), BsonError> {
    walk(bytes, limits, &mut Noop, false)
}

/// Decodes one canonical document.
///
/// The input must be exactly one document in canonical form; anything else is
/// rejected, never repaired. Allocation is proportional to the input (bounded
/// by `max_bytes` and `max_elements`), and recursion by
/// [`Limits::effective_max_depth`].
///
/// # Errors
///
/// The first rule the input breaks; see [`BsonError`].
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{decode, BsonValue, Limits};
///
/// // {"a": 1} with a as int32.
/// let bytes = [12, 0, 0, 0, 0x10, b'a', 0, 1, 0, 0, 0, 0];
/// let document = decode(&bytes, &Limits::default())?;
/// assert_eq!(document.get("a"), Some(&BsonValue::Int(1)));
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<BsonDocument, BsonError> {
    let mut builder = Builder {
        stack: vec![(None, Frame::Doc(Vec::new()))],
    };
    walk(bytes, limits, &mut builder, false)?;
    // The walk pairs every `begin` with an `end`, so only the root frame is
    // left; the fallback below is unreachable and kept panic-free.
    debug_assert_eq!(builder.stack.len(), 1, "decode left unbalanced frames");
    match builder.stack.pop() {
        Some((_, Frame::Doc(fields))) if builder.stack.is_empty() => Ok(document(fields)),
        _ => Err(BsonError::Malformed { offset: None }),
    }
}

/// Builds a document from fields the walk delivered: keys valid, strictly
/// ascending and unique, so the collect is a bulk build of a sorted run.
fn document(fields: Vec<(String, BsonValue)>) -> BsonDocument {
    BsonDocument::from_valid(fields.into_iter().collect())
}

enum Frame {
    /// Fields in arrival order, which the walk guarantees is ascending.
    Doc(Vec<(String, BsonValue)>),
    Arr(Vec<BsonValue>),
}

struct Builder<'a> {
    stack: Vec<(Option<&'a str>, Frame)>,
}

impl<'a> Builder<'a> {
    fn attach(&mut self, token: Option<&'a str>, value: BsonValue) -> Result<(), BsonError> {
        // The walk gives a key inside a document and none inside an array.
        debug_assert!(
            matches!(
                (self.stack.last(), token),
                (Some((_, Frame::Doc(_))), Some(_)) | (Some((_, Frame::Arr(_))), None)
            ),
            "decode attached a value to the wrong frame"
        );
        match (self.stack.last_mut(), token) {
            (Some((_, Frame::Doc(fields))), Some(key)) => {
                fields.push((key.to_owned(), value));
                Ok(())
            }
            (Some((_, Frame::Arr(items))), None) => {
                items.push(value);
                Ok(())
            }
            _ => Err(BsonError::Malformed { offset: None }),
        }
    }
}

impl<'a> Visitor<'a> for Builder<'a> {
    fn begin(&mut self, token: Option<&'a str>, array: bool) -> Result<(), BsonError> {
        let frame = if array {
            Frame::Arr(Vec::new())
        } else {
            Frame::Doc(Vec::new())
        };
        self.stack.push((token, frame));
        Ok(())
    }

    fn end(&mut self) -> Result<(), BsonError> {
        // Every `end` closes a container opened by `begin` above the root.
        debug_assert!(self.stack.len() > 1, "decode closed the root frame");
        let (token, frame) = self
            .stack
            .pop()
            .ok_or(BsonError::Malformed { offset: None })?;
        let value = match frame {
            Frame::Doc(fields) => BsonValue::Document(document(fields)),
            Frame::Arr(items) => BsonValue::Array(items),
        };
        self.attach(token, value)
    }

    fn scalar(&mut self, token: Option<&'a str>, value: Scalar<'a>) -> Result<(), BsonError> {
        let value = match value {
            Scalar::Null => BsonValue::Null,
            Scalar::Bool(flag) => BsonValue::Bool(flag),
            Scalar::Int(number) => BsonValue::Int(number),
            Scalar::Double(number) => BsonValue::Double(number),
            Scalar::Str(text) => BsonValue::String(text.to_owned()),
            Scalar::Bin(bytes) => BsonValue::Binary(bytes.to_vec()),
            Scalar::DateTime(millis) => BsonValue::DateTime(millis),
        };
        self.attach(token, value)
    }
}

/// Encodes a document to its one canonical byte form.
///
/// Keys are written in sorted order, integers in their smallest form
/// (int32 when the value fits, otherwise int64), and the same limits the
/// decoder applies are enforced, so the output always decodes under `limits`.
///
/// # Errors
///
/// `DepthExceeded`, `SizeExceeded` (bytes or elements) or `InvalidValue` for a
/// non-finite `Double`. The offset is the position in the output written so
/// far. A string or binary that cannot fit in `max_bytes` is rejected before
/// it is copied, at the offset of its length prefix.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{encode, BsonDocument, BsonValue, Limits};
///
/// let document = BsonDocument::new().with_field("a", BsonValue::Int(1))?;
/// let bytes = encode(&document, &Limits::default())?;
/// assert_eq!(bytes, [12, 0, 0, 0, 0x10, b'a', 0, 1, 0, 0, 0, 0]);
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
pub fn encode(doc: &BsonDocument, limits: &Limits) -> Result<Vec<u8>, BsonError> {
    // A small estimate (at least the 5-byte empty document), never above
    // `max_bytes`; the vector grows as needed.
    let estimate = doc
        .len()
        .saturating_mul(16)
        .saturating_add(5)
        .min(limits.max_bytes);
    let mut encoder = Encoder {
        out: Vec::with_capacity(estimate),
        limits,
        count: 0,
    };
    encoder.document(doc.fields(), 1)?;
    Ok(encoder.out)
}

struct Encoder<'l> {
    out: Vec<u8>,
    limits: &'l Limits,
    count: usize,
}

impl Encoder<'_> {
    fn check_size(&self) -> Result<(), BsonError> {
        if self.out.len() > self.limits.max_bytes {
            Err(BsonError::SizeExceeded {
                offset: Some(self.out.len()),
            })
        } else {
            Ok(())
        }
    }

    fn open(&mut self, depth: usize) -> Result<usize, BsonError> {
        if depth > self.limits.effective_max_depth() {
            return Err(BsonError::DepthExceeded {
                offset: Some(self.out.len()),
            });
        }
        let start = self.out.len();
        self.out.extend_from_slice(&[0; 4]);
        Ok(start)
    }

    fn close(&mut self, start: usize) -> Result<(), BsonError> {
        self.out.push(0);
        let size = BsonError::SizeExceeded {
            offset: Some(self.out.len()),
        };
        let length = i32::try_from(self.out.len().saturating_sub(start)).map_err(|_| size)?;
        if let Some(slot) = self.out.get_mut(start..start.saturating_add(4)) {
            for (target, byte) in slot.iter_mut().zip(length.to_le_bytes()) {
                *target = byte;
            }
        }
        self.check_size()
    }

    fn document(
        &mut self,
        fields: &BTreeMap<String, BsonValue>,
        depth: usize,
    ) -> Result<(), BsonError> {
        let start = self.open(depth)?;
        for (key, value) in fields {
            self.element(Key::Name(key), value, depth)?;
        }
        self.close(start)
    }

    fn array(&mut self, items: &[BsonValue], depth: usize) -> Result<(), BsonError> {
        let start = self.open(depth)?;
        for (index, value) in items.iter().enumerate() {
            self.element(Key::Index(index), value, depth)?;
        }
        self.close(start)
    }

    /// Fails with `SizeExceeded` at the current output offset when `extra`
    /// more bytes would take the output past `max_bytes`; called before a
    /// variable-length payload is copied.
    fn reserve(&self, extra: usize) -> Result<(), BsonError> {
        if self.out.len().saturating_add(extra) > self.limits.max_bytes {
            Err(BsonError::SizeExceeded {
                offset: Some(self.out.len()),
            })
        } else {
            Ok(())
        }
    }

    fn element(&mut self, key: Key<'_>, value: &BsonValue, depth: usize) -> Result<(), BsonError> {
        self.count = self.count.saturating_add(1);
        if self.count > self.limits.max_elements {
            return Err(BsonError::SizeExceeded {
                offset: Some(self.out.len()),
            });
        }
        let ty = match value {
            BsonValue::Null => T_NULL,
            BsonValue::Bool(_) => T_BOOL,
            BsonValue::Int(number) if i32::try_from(*number).is_ok() => T_INT32,
            BsonValue::Int(_) => T_INT64,
            BsonValue::Double(_) => T_DOUBLE,
            BsonValue::String(_) => T_STRING,
            BsonValue::Binary(_) => T_BINARY,
            BsonValue::DateTime(_) => T_DATETIME,
            BsonValue::Array(_) => T_ARRAY,
            BsonValue::Document(_) => T_DOCUMENT,
        };
        self.out.push(ty);
        match key {
            Key::Name(name) => self.out.extend_from_slice(name.as_bytes()),
            Key::Index(index) => push_index(&mut self.out, index),
        }
        self.out.push(0);
        match value {
            BsonValue::Null => {}
            BsonValue::Bool(flag) => self.out.push(u8::from(*flag)),
            BsonValue::Int(number) => match i32::try_from(*number) {
                Ok(small) => self.out.extend_from_slice(&small.to_le_bytes()),
                Err(_) => self.out.extend_from_slice(&number.to_le_bytes()),
            },
            BsonValue::Double(number) => {
                if !number.is_finite() {
                    return Err(BsonError::InvalidValue {
                        offset: Some(self.out.len()),
                    });
                }
                self.out.extend_from_slice(&number.to_le_bytes());
            }
            BsonValue::String(text) => {
                let size = BsonError::SizeExceeded {
                    offset: Some(self.out.len()),
                };
                // Length prefix, bytes and terminator.
                self.reserve(text.len().saturating_add(5))?;
                let length = text
                    .len()
                    .checked_add(1)
                    .and_then(|length| i32::try_from(length).ok())
                    .ok_or(size)?;
                self.out.extend_from_slice(&length.to_le_bytes());
                self.out.extend_from_slice(text.as_bytes());
                self.out.push(0);
            }
            BsonValue::Binary(bytes) => {
                let size = BsonError::SizeExceeded {
                    offset: Some(self.out.len()),
                };
                // Length prefix, subtype and bytes.
                self.reserve(bytes.len().saturating_add(5))?;
                let length = i32::try_from(bytes.len()).map_err(|_| size)?;
                self.out.extend_from_slice(&length.to_le_bytes());
                self.out.push(0);
                self.out.extend_from_slice(bytes);
            }
            BsonValue::DateTime(millis) => self.out.extend_from_slice(&millis.to_le_bytes()),
            // `depth` passed `open`, so it is at most `MAX_DEPTH_CEILING`.
            BsonValue::Array(items) => self.array(items, depth.saturating_add(1))?,
            BsonValue::Document(document) => {
                self.document(document.fields(), depth.saturating_add(1))?;
            }
        }
        self.check_size()
    }
}

/// The key of an element: a document key, or an array index written as
/// decimal digits without an intermediate `String`.
#[derive(Clone, Copy)]
enum Key<'k> {
    Name(&'k str),
    Index(usize),
}
