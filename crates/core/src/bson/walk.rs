//! The strict byte walker shared by decode, validate and the path operations.

use super::error::BsonError;
use super::limits::Limits;
use super::value::is_valid_key;

pub(crate) const T_DOUBLE: u8 = 0x01;
pub(crate) const T_STRING: u8 = 0x02;
pub(crate) const T_DOCUMENT: u8 = 0x03;
pub(crate) const T_ARRAY: u8 = 0x04;
pub(crate) const T_BINARY: u8 = 0x05;
pub(crate) const T_BOOL: u8 = 0x08;
pub(crate) const T_DATETIME: u8 = 0x09;
pub(crate) const T_NULL: u8 = 0x0A;
pub(crate) const T_INT32: u8 = 0x10;
pub(crate) const T_INT64: u8 = 0x12;

/// A bounds-checked cursor over the input. `limit` is the exclusive end of the
/// container being read.
pub(crate) struct Reader<'a> {
    pub(crate) data: &'a [u8],
    pub(crate) pos: usize,
    pub(crate) limit: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            limit: data.len(),
        }
    }

    pub(crate) fn take(&mut self, count: usize) -> Result<&'a [u8], BsonError> {
        let truncated = BsonError::Truncated {
            offset: Some(self.pos),
        };
        let end = self
            .pos
            .checked_add(count)
            .filter(|end| *end <= self.limit)
            .ok_or(truncated)?;
        let slice = self.data.get(self.pos..end).ok_or(truncated)?;
        self.pos = end;
        Ok(slice)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, BsonError> {
        let offset = self.pos;
        self.take(1)?.first().copied().ok_or(BsonError::Truncated {
            offset: Some(offset),
        })
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], BsonError> {
        let offset = self.pos;
        <[u8; N]>::try_from(self.take(N)?).map_err(|_| BsonError::Truncated {
            offset: Some(offset),
        })
    }

    pub(crate) fn i32(&mut self) -> Result<i32, BsonError> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub(crate) fn i64(&mut self) -> Result<i64, BsonError> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    pub(crate) fn f64(&mut self) -> Result<f64, BsonError> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    /// A non-negative length prefix.
    pub(crate) fn length(&mut self) -> Result<usize, BsonError> {
        let offset = self.pos;
        usize::try_from(self.i32()?).map_err(|_| BsonError::Malformed {
            offset: Some(offset),
        })
    }

    /// A NUL-terminated UTF-8 key, bounded by the current limit.
    pub(crate) fn cstring(&mut self) -> Result<&'a str, BsonError> {
        let offset = self.pos;
        let rest = self
            .data
            .get(self.pos..self.limit)
            .ok_or(BsonError::Truncated {
                offset: Some(offset),
            })?;
        let length = rest
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(BsonError::Truncated {
                offset: Some(offset),
            })?;
        let text = rest
            .get(..length)
            .ok_or(BsonError::Truncated {
                offset: Some(offset),
            })
            .and_then(|bytes| {
                core::str::from_utf8(bytes).map_err(|_| BsonError::InvalidUtf8 {
                    offset: Some(offset),
                })
            })?;
        // `length` indexes `rest`, which ends at `self.limit`, so the sum is
        // at most `self.limit`; saturating keeps it panic-free regardless.
        self.pos = self.pos.saturating_add(length).saturating_add(1);
        Ok(text)
    }

    /// Advances over the value of an element of the given type without
    /// interpreting it.
    pub(crate) fn skip_value(&mut self, ty: u8) -> Result<(), BsonError> {
        let offset = self.pos;
        match ty {
            T_DOUBLE | T_DATETIME | T_INT64 => {
                self.take(8)?;
            }
            T_INT32 => {
                self.take(4)?;
            }
            T_BOOL => {
                self.take(1)?;
            }
            T_NULL => {}
            T_STRING => {
                let length = self.length()?;
                self.take(length)?;
            }
            T_BINARY => {
                let length = self.length()?;
                self.take(length.saturating_add(1))?;
            }
            T_DOCUMENT | T_ARRAY => {
                let length = self.length()?;
                let rest = length.checked_sub(4).ok_or(BsonError::Malformed {
                    offset: Some(offset),
                })?;
                self.take(rest)?;
            }
            _ => {
                return Err(BsonError::Malformed {
                    offset: Some(offset),
                });
            }
        }
        Ok(())
    }
}

/// A scalar element value, borrowed from the input.
#[derive(Clone, Copy)]
pub(crate) enum Scalar<'a> {
    Null,
    Bool(bool),
    Int(i64),
    Double(f64),
    Str(&'a str),
    Bin(&'a [u8]),
    DateTime(i64),
}

/// Receives the events of a walk. `token` is the document key, or `None` for
/// an array element.
pub(crate) trait Visitor<'a> {
    fn begin(&mut self, token: Option<&'a str>, array: bool) -> Result<(), BsonError>;
    fn end(&mut self) -> Result<(), BsonError>;
    fn scalar(&mut self, token: Option<&'a str>, value: Scalar<'a>) -> Result<(), BsonError>;
}

/// A visitor that ignores every event.
pub(crate) struct Noop;

impl<'a> Visitor<'a> for Noop {
    fn begin(&mut self, _: Option<&'a str>, _: bool) -> Result<(), BsonError> {
        Ok(())
    }
    fn end(&mut self) -> Result<(), BsonError> {
        Ok(())
    }
    fn scalar(&mut self, _: Option<&'a str>, _: Scalar<'a>) -> Result<(), BsonError> {
        Ok(())
    }
}

/// Whether `key` is an array index in canonical decimal form equal to `index`.
///
/// Shared by the walker and the borrowing cursor of the typed layer.
pub(crate) fn is_index(key: &str, index: usize) -> bool {
    let bytes = key.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return false;
    }
    if bytes.len() > 1 && bytes.first() == Some(&b'0') {
        return false;
    }
    key.parse::<usize>() == Ok(index)
}

/// Appends `index` in canonical decimal form (the array key) to `out`,
/// formatting it in a stack buffer instead of a `String`.
///
/// Shared by the encoder and the path projector.
pub(crate) fn push_index(out: &mut Vec<u8>, index: usize) {
    // `usize::MAX` has at most 20 decimal digits on every supported target.
    let mut digits = [0u8; 20];
    let mut rest = index;
    let mut used = 0usize;
    for slot in digits.iter_mut().rev() {
        // `rest % 10` is below 10, so the conversion never falls back.
        *slot = b'0'.saturating_add(u8::try_from(rest % 10).unwrap_or(0));
        used = used.saturating_add(1);
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    let start = digits.len().saturating_sub(used);
    out.extend_from_slice(digits.get(start..).unwrap_or_default());
}

/// Walks a whole document, enforcing every canonical rule.
pub(crate) struct Walk<'a, 'l, V> {
    reader: Reader<'a>,
    limits: &'l Limits,
    visitor: &'l mut V,
    count: usize,
    /// Reject keys ending in `[]`, which the path syntax cannot address.
    reject_brackets: bool,
}

/// Runs a strict walk over `bytes`.
pub(crate) fn walk<'a, V: Visitor<'a>>(
    bytes: &'a [u8],
    limits: &Limits,
    visitor: &mut V,
    reject_brackets: bool,
) -> Result<(), BsonError> {
    if bytes.len() > limits.max_bytes {
        return Err(BsonError::SizeExceeded { offset: Some(0) });
    }
    let mut reader = Reader::new(bytes);
    let declared = reader.i32()?;
    let declared = usize::try_from(declared)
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
    reader.pos = 0;
    // The root document is level 1; deeper levels are checked in `element`
    // before the visitor sees the container.
    if limits.effective_max_depth() < 1 {
        return Err(BsonError::DepthExceeded { offset: Some(0) });
    }
    let mut walker = Walk {
        reader,
        limits,
        visitor,
        count: 0,
        reject_brackets,
    };
    walker.container(1, false)
}

impl<'a, V: Visitor<'a>> Walk<'a, '_, V> {
    /// Walks the container at the cursor. `depth` is its level; the caller
    /// has checked it against the depth limit.
    fn container(&mut self, depth: usize, array: bool) -> Result<(), BsonError> {
        let start = self.reader.pos;
        let length = self.reader.length()?;
        let length = if length >= 5 {
            length
        } else {
            return Err(BsonError::Malformed {
                offset: Some(start),
            });
        };
        let end = start
            .checked_add(length)
            .filter(|end| *end <= self.reader.limit)
            .ok_or(BsonError::Truncated {
                offset: Some(start),
            })?;
        // `length >= 5`, so `end > start` and the subtraction cannot wrap.
        let terminator = end.saturating_sub(1);
        if self.reader.data.get(terminator) != Some(&0) {
            return Err(BsonError::Malformed {
                offset: Some(terminator),
            });
        }
        let outer_limit = self.reader.limit;
        self.reader.limit = terminator;
        let mut previous: Option<&'a str> = None;
        let mut index = 0usize;
        while self.reader.pos < self.reader.limit {
            let type_offset = self.reader.pos;
            let ty = self.reader.u8()?;
            if ty == 0 {
                return Err(BsonError::Malformed {
                    offset: Some(type_offset),
                });
            }
            let key_offset = self.reader.pos;
            let key = self.reader.cstring()?;
            let token = if array {
                if !is_index(key, index) {
                    return Err(BsonError::NonCanonical {
                        offset: Some(key_offset),
                    });
                }
                index += 1;
                None
            } else {
                if !is_valid_key(key) || (self.reject_brackets && key.ends_with("[]")) {
                    return Err(BsonError::InvalidKey {
                        offset: Some(key_offset),
                    });
                }
                if let Some(before) = previous {
                    match before.cmp(key) {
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
                previous = Some(key);
                Some(key)
            };
            self.count = self.count.saturating_add(1);
            if self.count > self.limits.max_elements {
                return Err(BsonError::SizeExceeded {
                    offset: Some(type_offset),
                });
            }
            self.element(ty, token, type_offset, depth)?;
        }
        self.reader.pos = end;
        self.reader.limit = outer_limit;
        Ok(())
    }

    fn element(
        &mut self,
        ty: u8,
        token: Option<&'a str>,
        type_offset: usize,
        depth: usize,
    ) -> Result<(), BsonError> {
        let value_offset = self.reader.pos;
        let scalar = match ty {
            T_DOUBLE => {
                let number = self.reader.f64()?;
                if !number.is_finite() {
                    return Err(BsonError::InvalidValue {
                        offset: Some(value_offset),
                    });
                }
                Scalar::Double(number)
            }
            T_STRING => {
                let length = self.reader.length()?;
                let bytes = self.reader.take(length)?;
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
                Scalar::Str(text)
            }
            T_DOCUMENT | T_ARRAY => {
                // `depth` is at most the effective limit (at most
                // `MAX_DEPTH_CEILING`), so the increment cannot overflow.
                let inner = depth.saturating_add(1);
                if inner > self.limits.effective_max_depth() {
                    return Err(BsonError::DepthExceeded {
                        offset: Some(type_offset),
                    });
                }
                self.visitor.begin(token, ty == T_ARRAY)?;
                self.container(inner, ty == T_ARRAY)?;
                return self.visitor.end();
            }
            T_BINARY => {
                let length = self.reader.length()?;
                let subtype_offset = self.reader.pos;
                if self.reader.u8()? != 0 {
                    return Err(BsonError::UnsupportedType {
                        offset: Some(subtype_offset),
                    });
                }
                Scalar::Bin(self.reader.take(length)?)
            }
            T_BOOL => match self.reader.u8()? {
                0 => Scalar::Bool(false),
                1 => Scalar::Bool(true),
                _ => {
                    return Err(BsonError::Malformed {
                        offset: Some(value_offset),
                    });
                }
            },
            T_DATETIME => Scalar::DateTime(self.reader.i64()?),
            T_NULL => Scalar::Null,
            T_INT32 => Scalar::Int(i64::from(self.reader.i32()?)),
            T_INT64 => {
                let number = self.reader.i64()?;
                if i32::try_from(number).is_ok() {
                    return Err(BsonError::NonCanonical {
                        offset: Some(value_offset),
                    });
                }
                Scalar::Int(number)
            }
            _ => {
                return Err(BsonError::UnsupportedType {
                    offset: Some(type_offset),
                });
            }
        };
        self.visitor.scalar(token, scalar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_index_matches_to_string() {
        for index in [0, 1, 9, 10, 99, 100, 65_535, 1_000_000, usize::MAX] {
            let mut out = vec![b'x'];
            push_index(&mut out, index);
            assert_eq!(out, format!("x{index}").into_bytes());
            assert!(is_index(&index.to_string(), index));
        }
    }

    /// Counts the container events it receives.
    #[derive(Default)]
    struct Counter {
        begins: usize,
        ends: usize,
    }

    impl<'a> Visitor<'a> for Counter {
        fn begin(&mut self, _: Option<&'a str>, _: bool) -> Result<(), BsonError> {
            self.begins += 1;
            Ok(())
        }
        fn end(&mut self) -> Result<(), BsonError> {
            self.ends += 1;
            Ok(())
        }
        fn scalar(&mut self, _: Option<&'a str>, _: Scalar<'a>) -> Result<(), BsonError> {
            Ok(())
        }
    }

    /// `{"d": {"d": ... {}}}` with `levels` levels, the root being level 1.
    fn nested(levels: usize) -> Vec<u8> {
        let mut bytes = vec![5, 0, 0, 0, 0];
        for _ in 1..levels {
            let mut body = vec![T_DOCUMENT, b'd', 0];
            body.extend_from_slice(&bytes);
            let length = i32::try_from(body.len() + 5).unwrap();
            bytes = length.to_le_bytes().to_vec();
            bytes.extend_from_slice(&body);
            bytes.push(0);
        }
        bytes
    }

    fn limits(max_depth: usize) -> Limits {
        Limits {
            max_depth,
            ..Limits::default()
        }
    }

    #[test]
    fn the_visitor_never_sees_a_container_beyond_the_depth_limit() {
        let bytes = nested(3);
        let mut counter = Counter::default();
        assert_eq!(walk(&bytes, &limits(3), &mut counter, false), Ok(()));
        assert_eq!((counter.begins, counter.ends), (2, 2));

        // Level 3 is too deep: its `begin` is never delivered.
        let mut counter = Counter::default();
        assert_eq!(
            walk(&bytes, &limits(2), &mut counter, false),
            Err(BsonError::DepthExceeded { offset: Some(11) })
        );
        assert_eq!((counter.begins, counter.ends), (1, 0));
    }

    #[test]
    fn the_root_is_checked_once_in_walk() {
        let mut counter = Counter::default();
        assert_eq!(
            walk(&nested(1), &limits(0), &mut counter, false),
            Err(BsonError::DepthExceeded { offset: Some(0) })
        );
        assert_eq!(counter.begins, 0);
        assert_eq!(walk(&nested(1), &limits(1), &mut Noop, false), Ok(()));
    }

    #[test]
    fn is_index_accepts_only_the_canonical_decimal() {
        assert!(is_index("0", 0));
        assert!(is_index("12", 12));
        assert!(!is_index("01", 1));
        assert!(!is_index("", 0));
        assert!(!is_index("+1", 1));
        assert!(!is_index("1", 2));
    }
}
