//! The validating pull cursor: the second implementation of the acceptance
//! rules of `walk.rs`.
//!
//! A change to the rules in `walk.rs` is a change to this file and to the
//! differential tests in the same change.

use crate::bson::BsonError;
use crate::bson::Limits;
use crate::bson::value::is_valid_key;
use crate::bson::walk::{
    Reader, T_ARRAY, T_BINARY, T_BOOL, T_DATETIME, T_DOCUMENT, T_DOUBLE, T_INT32, T_INT64, T_NULL,
    T_STRING, is_index,
};

/// A read position over the input bytes with the limit counters.
pub(crate) struct Cursor<'de> {
    pub(crate) bytes: &'de [u8],
    pub(crate) pos: usize,
    pub(crate) limits: Limits,
    pub(crate) elements: usize,
    /// Set when the cursor returned an error or a deserializer failed on an
    /// entry. A target may swallow such an error and still succeed, so
    /// `from_slice` then validates the whole input before returning `Ok`.
    pub(crate) tainted: bool,
}

/// One open container.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    /// Nesting level; the root document is level 1.
    pub(crate) depth: usize,
    pub(crate) array: bool,
    pub(crate) index: usize,
    /// Byte range of the previous key of a document.
    pub(crate) previous_key: Option<(usize, usize)>,
    /// Exclusive end of the container, after its terminator.
    pub(crate) end: usize,
}

/// A decoded value; a container is a [`Pending`] whose header is not read yet.
#[derive(Clone, Copy)]
pub(crate) enum Value<'de> {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    Str(&'de str),
    Bin(&'de [u8]),
    DateTime(i64),
    Doc(Pending),
    Arr(Pending),
}

/// A container element whose header is not read yet.
#[derive(Clone, Copy)]
pub(crate) struct Pending {
    /// Byte offset of the element's type byte.
    pub(crate) type_offset: usize,
    /// Byte offset of the container's length prefix.
    pub(crate) start: usize,
}

/// One element: its key (absent for the root) and its value.
#[derive(Clone, Copy)]
pub(crate) struct Entry<'de> {
    pub(crate) key: Option<&'de str>,
    pub(crate) value: Value<'de>,
}

impl<'de> Cursor<'de> {
    /// Checks the size rules of the whole input and opens the root document
    /// (depth 1).
    ///
    /// # Errors
    ///
    /// The same variant and offset as [`crate::bson::validate`] gives for the same
    /// failure of the size, header or depth rules.
    pub(crate) fn new(bytes: &'de [u8], limits: &Limits) -> Result<(Self, Frame), BsonError> {
        if bytes.len() > limits.max_bytes {
            return Err(BsonError::SizeExceeded { offset: Some(0) });
        }
        let mut reader = Reader::new(bytes);
        let declared = usize::try_from(reader.i32()?)
            .ok()
            .filter(|length| *length >= 5)
            .ok_or(BsonError::Malformed { offset: Some(0) })?;
        if declared > bytes.len() {
            return Err(BsonError::Truncated {
                offset: Some(bytes.len()),
            });
        }
        if declared < bytes.len() {
            return Err(BsonError::TrailingBytes {
                offset: Some(declared),
            });
        }
        // The root document is level 1, checked here as `walk` does.
        if limits.effective_max_depth() < 1 {
            return Err(BsonError::DepthExceeded { offset: Some(0) });
        }
        let mut cursor = Self {
            bytes,
            pos: 0,
            limits: *limits,
            elements: 0,
            tainted: false,
        };
        let frame = cursor.header(0, 1, false, bytes.len())?;
        Ok((cursor, frame))
    }

    /// Reads the next element of `frame`, or `None` at its end (the frame is
    /// then closed).
    ///
    /// A container element is returned as a [`Pending`] whose header is not
    /// read; open it with [`Cursor::open`] or skip it with [`Cursor::skip`].
    ///
    /// # Errors
    ///
    /// The variant and offset [`crate::bson::validate`] gives for the first rule the
    /// element breaks.
    pub(crate) fn next(&mut self, frame: &mut Frame) -> Result<Option<Entry<'de>>, BsonError> {
        let result = self.read_entry(frame);
        self.tainted |= result.is_err();
        result
    }

    /// The body of [`Cursor::next`].
    fn read_entry(&mut self, frame: &mut Frame) -> Result<Option<Entry<'de>>, BsonError> {
        let limit = frame.end.saturating_sub(1);
        if self.pos >= limit {
            self.pos = frame.end;
            return Ok(None);
        }
        let mut reader = self.reader(limit);
        let type_offset = reader.pos;
        let ty = reader.u8()?;
        if ty == 0 {
            return Err(BsonError::Malformed {
                offset: Some(type_offset),
            });
        }
        let key_offset = reader.pos;
        let key = reader.cstring()?;
        let token = if frame.array {
            if !is_index(key, frame.index) {
                return Err(BsonError::NonCanonical {
                    offset: Some(key_offset),
                });
            }
            frame.index = frame.index.saturating_add(1);
            None
        } else {
            if !is_valid_key(key) {
                return Err(BsonError::InvalidKey {
                    offset: Some(key_offset),
                });
            }
            if let Some((from, to)) = frame.previous_key {
                // The range was recorded from a key read out of `self.bytes`.
                let before = self.bytes.get(from..to);
                debug_assert!(before.is_some(), "previous key range out of bounds");
                let before = before.unwrap_or_default();
                match before.cmp(key.as_bytes()) {
                    core::cmp::Ordering::Equal => {
                        return Err(BsonError::DuplicateKey {
                            offset: Some(key_offset),
                        });
                    }
                    core::cmp::Ordering::Greater => {
                        return Err(BsonError::UnsortedKey {
                            offset: Some(key_offset),
                        });
                    }
                    core::cmp::Ordering::Less => {}
                }
            }
            frame.previous_key = Some((key_offset, key_offset.saturating_add(key.len())));
            Some(key)
        };
        self.elements = self.elements.saturating_add(1);
        if self.elements > self.limits.max_elements {
            return Err(BsonError::SizeExceeded {
                offset: Some(type_offset),
            });
        }
        let value = Self::value(&mut reader, ty, type_offset)?;
        self.pos = reader.pos;
        Ok(Some(Entry { key: token, value }))
    }

    /// Opens the container of `pending` inside `parent`.
    ///
    /// # Errors
    ///
    /// `DepthExceeded` at the element's type offset when the container would
    /// exceed `max_depth`; otherwise the header errors of [`crate::bson::validate`].
    pub(crate) fn open(
        &mut self,
        parent: &Frame,
        pending: Pending,
        array: bool,
    ) -> Result<Frame, BsonError> {
        let depth = parent.depth.saturating_add(1);
        if depth > self.limits.effective_max_depth() {
            self.tainted = true;
            return Err(BsonError::DepthExceeded {
                offset: Some(pending.type_offset),
            });
        }
        let limit = parent.end.saturating_sub(1);
        let result = self.header(pending.start, depth, array, limit);
        self.tainted |= result.is_err();
        result
    }

    /// Validates and skips the subtree of `entry`.
    ///
    /// # Errors
    ///
    /// The errors of [`Cursor::open`] and [`Cursor::next`] inside the subtree.
    pub(crate) fn skip(&mut self, parent: &Frame, entry: Entry<'de>) -> Result<(), BsonError> {
        let (pending, array) = match entry.value {
            Value::Doc(pending) => (pending, false),
            Value::Arr(pending) => (pending, true),
            _ => return Ok(()),
        };
        let mut frame = self.open(parent, pending, array)?;
        self.drain(&mut frame)
    }

    /// Brings the cursor to the end of `entry` after a deserializer for it
    /// returned `Ok`, so that the parent's next entry is read at the right
    /// position.
    ///
    /// `mark` is the element count when the deserializer was handed the
    /// entry. A container whose subtree the deserializer read to its end
    /// leaves the cursor exactly at the container's end, and nothing is done.
    /// Otherwise the deserializer did not open the container (a seed that
    /// ignored its deserializer, a hint error it swallowed) or stopped inside
    /// it (an error it swallowed): the element count is reset to `mark` and
    /// the whole subtree is validated and skipped again from its start, so it
    /// is counted once and nothing of it is read as a sibling.
    ///
    /// # Errors
    ///
    /// The errors of [`Cursor::skip`] on the subtree.
    pub(crate) fn settle(
        &mut self,
        parent: &Frame,
        entry: Entry<'de>,
        mark: usize,
    ) -> Result<(), BsonError> {
        let pending = match entry.value {
            Value::Doc(pending) | Value::Arr(pending) => pending,
            _ => return Ok(()),
        };
        if self.pos > pending.start && self.end_of(pending) == Some(self.pos) {
            return Ok(());
        }
        self.pos = pending.start;
        self.elements = mark;
        self.skip(parent, entry)
    }

    /// The end its length prefix declares for the container of `pending`,
    /// if the prefix is readable and at least the minimum container length.
    ///
    /// Only compared with the position the cursor reached through the
    /// container; [`Cursor::open`] validates the header.
    fn end_of(&self, pending: Pending) -> Option<usize> {
        let prefix = self
            .bytes
            .get(pending.start..pending.start.checked_add(4)?)?;
        let length = i32::from_le_bytes(prefix.try_into().ok()?);
        let length = usize::try_from(length).ok().filter(|length| *length >= 5)?;
        pending.start.checked_add(length)
    }

    /// Validates the remaining entries of `frame`.
    ///
    /// # Errors
    ///
    /// The first error of [`Cursor::next`] or [`Cursor::skip`].
    pub(crate) fn drain(&mut self, frame: &mut Frame) -> Result<(), BsonError> {
        while let Some(entry) = self.next(frame)? {
            self.skip(frame, entry)?;
        }
        Ok(())
    }

    /// A bounds-checked reader at the current position.
    fn reader(&self, limit: usize) -> Reader<'de> {
        Reader {
            data: self.bytes,
            pos: self.pos,
            limit,
        }
    }

    /// Reads a container header at `start` inside `limit` and opens its frame
    /// at level `depth`, which the caller has checked against the limit.
    fn header(
        &mut self,
        start: usize,
        depth: usize,
        array: bool,
        limit: usize,
    ) -> Result<Frame, BsonError> {
        let mut reader = self.reader(limit);
        reader.pos = start;
        let length = reader.length()?;
        if length < 5 {
            return Err(BsonError::Malformed {
                offset: Some(start),
            });
        }
        let end = start
            .checked_add(length)
            .filter(|end| *end <= limit)
            .ok_or(BsonError::Truncated {
                offset: Some(start),
            })?;
        let terminator = end.saturating_sub(1);
        if self.bytes.get(terminator) != Some(&0) {
            return Err(BsonError::Malformed {
                offset: Some(terminator),
            });
        }
        self.pos = reader.pos;
        Ok(Frame {
            depth,
            array,
            index: 0,
            previous_key: None,
            end,
        })
    }

    /// Reads the value of an element of type `ty`.
    fn value(
        reader: &mut Reader<'de>,
        ty: u8,
        type_offset: usize,
    ) -> Result<Value<'de>, BsonError> {
        let value_offset = reader.pos;
        Ok(match ty {
            T_DOUBLE => {
                let number = reader.f64()?;
                if !number.is_finite() {
                    return Err(BsonError::InvalidValue {
                        offset: Some(value_offset),
                    });
                }
                Value::Double(number)
            }
            T_STRING => {
                let length = reader.length()?;
                let bytes = reader.take(length)?;
                let (last, body) = bytes.split_last().ok_or(BsonError::Malformed {
                    offset: Some(value_offset),
                })?;
                if *last != 0 {
                    return Err(BsonError::Malformed {
                        offset: Some(value_offset),
                    });
                }
                let text = core::str::from_utf8(body).map_err(|_| BsonError::InvalidUtf8 {
                    offset: Some(value_offset.saturating_add(4)),
                })?;
                Value::Str(text)
            }
            T_DOCUMENT => Value::Doc(Pending {
                type_offset,
                start: value_offset,
            }),
            T_ARRAY => Value::Arr(Pending {
                type_offset,
                start: value_offset,
            }),
            T_BINARY => {
                let length = reader.length()?;
                let subtype_offset = reader.pos;
                if reader.u8()? != 0 {
                    return Err(BsonError::UnsupportedType {
                        offset: Some(subtype_offset),
                    });
                }
                Value::Bin(reader.take(length)?)
            }
            T_BOOL => match reader.u8()? {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                _ => {
                    return Err(BsonError::Malformed {
                        offset: Some(value_offset),
                    });
                }
            },
            T_DATETIME => Value::DateTime(reader.i64()?),
            T_NULL => Value::Null,
            T_INT32 => Value::Int(i64::from(reader.i32()?)),
            T_INT64 => {
                let number = reader.i64()?;
                if i32::try_from(number).is_ok() {
                    return Err(BsonError::NonCanonical {
                        offset: Some(value_offset),
                    });
                }
                Value::Int(number)
            }
            _ => {
                return Err(BsonError::UnsupportedType {
                    offset: Some(type_offset),
                });
            }
        })
    }
}

/// The standalone second validator: `Cursor::new`, then `drain`.
///
/// # Errors
///
/// Exactly the `Result` of [`crate::bson::validate`] for the same input.
pub(crate) fn check(bytes: &[u8], limits: &Limits) -> Result<(), BsonError> {
    let (mut cursor, mut root) = Cursor::new(bytes, limits)?;
    cursor.drain(&mut root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bson::{BsonDocument, BsonValue, encode, validate};

    fn limits() -> Limits {
        Limits::default()
    }

    fn doc(fields: Vec<(&str, BsonValue)>) -> Vec<u8> {
        let mut d = BsonDocument::new();
        for (k, v) in fields {
            d.insert_field(k, v).unwrap();
        }
        encode(&d, &limits()).unwrap()
    }

    fn same(bytes: &[u8], limits: &Limits) {
        assert_eq!(
            check(bytes, limits),
            validate(bytes, limits),
            "bytes {bytes:?}"
        );
    }

    fn corpus() -> Vec<Vec<u8>> {
        let nested = BsonValue::Document({
            let mut d = BsonDocument::new();
            d.insert_field("x", BsonValue::Null).unwrap();
            d
        });
        vec![
            doc(vec![]),
            doc(vec![("a", BsonValue::Int(1))]),
            doc(vec![
                ("a", BsonValue::Bool(true)),
                ("b", BsonValue::Int(1 << 40)),
                ("c", BsonValue::Double(1.5)),
                ("d", BsonValue::String("hé".into())),
            ]),
            doc(vec![
                ("bin", BsonValue::Binary(vec![1, 2, 3])),
                ("dt", BsonValue::DateTime(-7)),
                ("n", BsonValue::Null),
            ]),
            doc(vec![
                (
                    "arr",
                    BsonValue::Array(vec![BsonValue::Int(5), nested.clone(), BsonValue::Null]),
                ),
                ("doc", nested),
            ]),
        ]
    }

    #[test]
    fn yields_borrowed_values() {
        let bytes = doc(vec![
            ("a", BsonValue::String("hi".into())),
            ("b", BsonValue::Binary(vec![9, 8])),
        ]);
        let (mut cursor, mut root) = Cursor::new(&bytes, &limits()).unwrap();
        let range = bytes.as_ptr_range();
        let first = cursor.next(&mut root).unwrap().unwrap();
        let (Some(key), Value::Str(text)) = (first.key, first.value) else {
            panic!("string expected");
        };
        assert_eq!((key, text), ("a", "hi"));
        assert!(range.contains(&text.as_ptr()) && range.contains(&key.as_ptr()));
        let second = cursor.next(&mut root).unwrap().unwrap();
        let Value::Bin(bin) = second.value else {
            panic!("binary expected");
        };
        assert_eq!(bin, &[9, 8]);
        assert!(range.contains(&bin.as_ptr()));
        assert!(cursor.next(&mut root).unwrap().is_none());
        assert_eq!(cursor.pos, bytes.len());
    }

    #[test]
    fn open_walks_nested_containers() {
        let bytes = doc(vec![(
            "a",
            BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]),
        )]);
        let (mut cursor, mut root) = Cursor::new(&bytes, &limits()).unwrap();
        let entry = cursor.next(&mut root).unwrap().unwrap();
        let Value::Arr(pending) = entry.value else {
            panic!("array expected");
        };
        let mut frame = cursor.open(&root, pending, true).unwrap();
        assert!(matches!(
            cursor.next(&mut frame).unwrap().unwrap().value,
            Value::Int(1)
        ));
        assert!(matches!(
            cursor.next(&mut frame).unwrap().unwrap().value,
            Value::Int(2)
        ));
        assert!(cursor.next(&mut frame).unwrap().is_none());
        assert!(cursor.next(&mut root).unwrap().is_none());
    }

    #[test]
    fn rejects_by_rule() {
        let l = limits();
        let valid = doc(vec![("a", BsonValue::Int(1))]);
        assert_eq!(
            check(&valid[..3], &l),
            Err(BsonError::Truncated { offset: Some(0) })
        );
        let mut trailing = valid.clone();
        trailing.push(0);
        assert_eq!(
            check(&trailing, &l),
            Err(BsonError::TrailingBytes {
                offset: Some(valid.len())
            })
        );
        // Two null elements "a" and "b": type at 4, key at 5; type at 7, key at 8.
        let ab = doc(vec![("a", BsonValue::Null), ("b", BsonValue::Null)]);
        let mut unsorted = ab.clone();
        unsorted[5] = b'b';
        unsorted[8] = b'a';
        assert_eq!(
            check(&unsorted, &l),
            Err(BsonError::UnsortedKey { offset: Some(8) })
        );
        let mut dup = ab;
        dup[8] = b'a';
        assert_eq!(
            check(&dup, &l),
            Err(BsonError::DuplicateKey { offset: Some(8) })
        );
        same(&unsorted, &l);
        same(&dup, &l);
    }

    #[test]
    fn mutants_agree_with_validate() {
        let limits = limits();
        for bytes in corpus() {
            same(&bytes, &limits);
            for cut in 0..bytes.len() {
                same(&bytes[..cut], &limits);
            }
            for at in 0..bytes.len() {
                for value in 0..=255u8 {
                    let mut mutant = bytes.clone();
                    mutant[at] = value;
                    same(&mutant, &limits);
                }
                let mut deleted = bytes.clone();
                deleted.remove(at);
                same(&deleted, &limits);
                for value in [0u8, 1, 2, 5, 0x10, 0x7f, 0xff] {
                    let mut inserted = bytes.clone();
                    inserted.insert(at, value);
                    same(&inserted, &limits);
                }
            }
        }
    }

    #[test]
    fn limit_boundaries_agree_with_validate() {
        let mut value = BsonValue::Int(1);
        for _ in 0..4 {
            let mut d = BsonDocument::new();
            d.insert_field("k", value).unwrap();
            value = BsonValue::Document(d);
        }
        let BsonValue::Document(d) = value else {
            panic!("document expected");
        };
        let bytes = encode(&d, &limits()).unwrap();
        for max_depth in 0..7 {
            for max_elements in 0..7 {
                for max_bytes in [0, 4, 5, bytes.len() - 1, bytes.len(), bytes.len() + 1] {
                    same(
                        &bytes,
                        &Limits {
                            max_bytes,
                            max_depth,
                            max_elements,
                        },
                    );
                }
            }
        }
        let ok = Limits {
            max_depth: 4,
            ..limits()
        };
        assert_eq!(check(&bytes, &ok), Ok(()));
        let deep = Limits {
            max_depth: 3,
            ..limits()
        };
        assert!(matches!(
            check(&bytes, &deep),
            Err(BsonError::DepthExceeded { .. })
        ));
        let few = Limits {
            max_elements: 4,
            ..limits()
        };
        assert_eq!(check(&bytes, &few), Ok(()));
        let fewer = Limits {
            max_elements: 3,
            ..limits()
        };
        assert!(matches!(
            check(&bytes, &fewer),
            Err(BsonError::SizeExceeded { .. })
        ));
    }
}
