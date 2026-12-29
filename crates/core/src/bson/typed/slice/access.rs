//! Sequence, map, enum and datetime accessors over the cursor.
//!
//! Each `visit_*` function takes the cursor, the frame that contains the
//! entry, the entry itself and the visitor. Entries are pulled lazily with
//! [`Cursor::next`]; after the visitor returns, entries it left unread are
//! validated and reported as [`BsonError::InvalidLength`]; so is a key whose
//! value the visitor never read (after that value is validated). An accessor
//! never reads past its own frame.

use serde::de::value::BorrowedStrDeserializer;
use serde::de::{
    DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};

use super::de::ValueDe;
use super::reader::{Cursor, Entry, Frame, Value};
use crate::bson::BsonError;
use crate::bson::typed::error::{ACCESS_ORDER, MISSING_KEY};
use crate::bson::typed::marker;

/// Validates and counts what is left of `frame` after a visitor returned.
///
/// `done` is true when the frame was already read to its end.
fn finish(cursor: &mut Cursor<'_>, frame: &mut Frame, done: bool) -> Result<(), BsonError> {
    if done {
        return Ok(());
    }
    match cursor.next(frame)? {
        None => Ok(()),
        Some(entry) => {
            cursor.skip(frame, entry)?;
            cursor.drain(frame)?;
            Err(BsonError::InvalidLength)
        }
    }
}

/// Deserializes `entry`, a child of `parent`, through `run`, then settles
/// the cursor at the end of the entry with [`Cursor::settle`].
///
/// The cursor is settled whether `run` succeeded or failed: a target that
/// swallows the error, or a seed that never used its deserializer, leaves the
/// parent's next entry at the right position. A failure taints the cursor, so
/// `from_slice` validates the whole input before it returns `Ok`.
///
/// # Errors
///
/// The error of `run`, or of validating the part of the subtree `run` left
/// unread.
pub(crate) fn read_entry<'de, R>(
    cursor: &mut Cursor<'de>,
    parent: &Frame,
    entry: Entry<'de>,
    run: impl FnOnce(ValueDe<'_, 'de>) -> Result<R, BsonError>,
) -> Result<R, BsonError> {
    let mark = cursor.elements;
    match run(ValueDe::new(cursor, parent, entry)) {
        Ok(value) => {
            cursor.settle(parent, entry, mark)?;
            Ok(value)
        }
        Err(error) => {
            cursor.tainted = true;
            // The error of `run` is the one reported; a byte-level error in
            // the skipped part taints the cursor and wins through `check`.
            if cursor.settle(parent, entry, mark).is_err() {
                cursor.tainted = true;
            }
            Err(error)
        }
    }
}

/// Drives `visitor` over the Array of `entry`.
pub(crate) fn visit_seq<'de, V: Visitor<'de>>(
    cursor: &mut Cursor<'de>,
    parent: &Frame,
    entry: Entry<'de>,
    visitor: V,
) -> Result<V::Value, BsonError> {
    let Value::Arr(pending) = entry.value else {
        return Err(BsonError::TypeMismatch);
    };
    let frame = cursor.open(parent, pending, true)?;
    let mut access = SeqAcc {
        cursor,
        frame,
        done: false,
    };
    let value = visitor.visit_seq(&mut access)?;
    finish(access.cursor, &mut access.frame, access.done)?;
    Ok(value)
}

/// Drives `visitor` over the Document of `entry`.
pub(crate) fn visit_map<'de, V: Visitor<'de>>(
    cursor: &mut Cursor<'de>,
    parent: &Frame,
    entry: Entry<'de>,
    visitor: V,
) -> Result<V::Value, BsonError> {
    let Value::Doc(pending) = entry.value else {
        return Err(BsonError::TypeMismatch);
    };
    let frame = cursor.open(parent, pending, false)?;
    let mut access = MapAcc {
        cursor,
        frame,
        done: false,
        value: None,
        abandoned: false,
    };
    let value = visitor.visit_map(&mut access)?;
    let unread = access.skip_pending()?;
    finish(access.cursor, &mut access.frame, access.done)?;
    if unread || access.abandoned {
        return Err(BsonError::InvalidLength);
    }
    Ok(value)
}

/// Drives `visitor` over an enum: a String or a one-entry Document.
pub(crate) fn visit_enum<'de, V: Visitor<'de>>(
    cursor: &mut Cursor<'de>,
    parent: &Frame,
    entry: Entry<'de>,
    visitor: V,
) -> Result<V::Value, BsonError> {
    match entry.value {
        Value::Str(name) => {
            visitor.visit_enum(BorrowedStrDeserializer::<'de, BsonError>::new(name))
        }
        Value::Doc(pending) => {
            let mut frame = cursor.open(parent, pending, false)?;
            visit_wrapper(cursor, &mut frame, visitor)
        }
        _ => Err(BsonError::TypeMismatch),
    }
}

/// Drives `visitor` over the open one-entry wrapper `frame` of an enum, nested
/// or at the root.
///
/// The steps follow the tree path: the first entry is read (none is
/// `InvalidLength`), the visitor reads the variant name and the payload, a
/// payload it never read is validated and skipped, and only then are further
/// entries reported as `InvalidLength`.
///
/// # Errors
///
/// `InvalidLength` for a wrapper without exactly one entry, the error of the
/// visitor, or of validating what it left unread.
pub(crate) fn visit_wrapper<'de, V: Visitor<'de>>(
    cursor: &mut Cursor<'de>,
    frame: &mut Frame,
    visitor: V,
) -> Result<V::Value, BsonError> {
    let Some(first) = cursor.next(frame)? else {
        return Err(BsonError::InvalidLength);
    };
    let key = first.key.ok_or(MISSING_KEY)?;
    let mut read = false;
    let value = visitor.visit_enum(EnumAcc {
        cursor: &mut *cursor,
        frame: *frame,
        key,
        payload: first,
        read: &mut read,
    })?;
    if !read {
        // The target dropped the variant: the cursor still stands at the
        // payload.
        cursor.skip(frame, first)?;
    }
    finish(cursor, frame, false)?;
    Ok(value)
}

/// Presents a DateTime as the one-entry map `("$date", i64)`.
pub(crate) fn visit_datetime<'de, V: Visitor<'de>>(
    entry: Entry<'de>,
    visitor: V,
) -> Result<V::Value, BsonError> {
    let Value::DateTime(millis) = entry.value else {
        return Err(BsonError::TypeMismatch);
    };
    marker::visit_datetime(millis, visitor)
}

/// Largest `size_hint` of a borrowing sequence, so a long array of small
/// elements cannot make a target reserve memory far beyond the input.
const SEQ_HINT_CAP: usize = 256;

/// The shortest array element: a type byte, a one-digit key and its NUL.
const MIN_ELEMENT_BYTES: usize = 3;

/// Sequence access over an open Array frame.
struct SeqAcc<'a, 'de> {
    cursor: &'a mut Cursor<'de>,
    frame: Frame,
    done: bool,
}

impl<'de> SeqAccess<'de> for SeqAcc<'_, 'de> {
    type Error = BsonError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, BsonError> {
        if self.done {
            return Ok(None);
        }
        match self.cursor.next(&mut self.frame)? {
            None => {
                self.done = true;
                Ok(None)
            }
            Some(entry) => {
                read_entry(self.cursor, &self.frame, entry, |de| seed.deserialize(de)).map(Some)
            }
        }
    }

    /// An upper bound from the bytes and element budget left, capped at
    /// [`SEQ_HINT_CAP`]: the array is not walked to count it.
    fn size_hint(&self) -> Option<usize> {
        if self.done {
            return Some(0);
        }
        let body = self.frame.end.saturating_sub(1);
        let fits = body.saturating_sub(self.cursor.pos) / MIN_ELEMENT_BYTES;
        let budget = self
            .cursor
            .limits
            .max_elements
            .saturating_sub(self.cursor.elements);
        Some(fits.min(budget).min(SEQ_HINT_CAP))
    }
}

/// Map access over an open Document frame.
struct MapAcc<'a, 'de> {
    cursor: &'a mut Cursor<'de>,
    frame: Frame,
    done: bool,
    /// The value of the key last delivered, until it is requested.
    value: Option<Entry<'de>>,
    /// Set when the visitor asked for a key while a value was unread; every
    /// later call is then `InvalidLength`, as on the tree path.
    abandoned: bool,
}

impl<'de> MapAcc<'_, 'de> {
    /// Validates a value whose key was delivered but whose value was not
    /// read; returns whether there was one.
    fn skip_pending(&mut self) -> Result<bool, BsonError> {
        match self.value.take() {
            Some(entry) => self.cursor.skip(&self.frame, entry).map(|()| true),
            None => Ok(false),
        }
    }
}

impl<'de> MapAccess<'de> for MapAcc<'_, 'de> {
    type Error = BsonError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, BsonError> {
        if self.abandoned {
            return Err(BsonError::InvalidLength);
        }
        if self.skip_pending()? {
            // The visitor asked for the next key without reading the value.
            self.abandoned = true;
            return Err(BsonError::InvalidLength);
        }
        if self.done {
            return Ok(None);
        }
        let Some(entry) = self.cursor.next(&mut self.frame)? else {
            self.done = true;
            return Ok(None);
        };
        let key = entry.key.ok_or(MISSING_KEY)?;
        self.value = Some(entry);
        seed.deserialize(BorrowedStrDeserializer::<'de, BsonError>::new(key))
            .map(Some)
    }

    fn next_value_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<T::Value, BsonError> {
        if self.abandoned {
            return Err(BsonError::InvalidLength);
        }
        let entry = self.value.take().ok_or(ACCESS_ORDER)?;
        read_entry(self.cursor, &self.frame, entry, |de| seed.deserialize(de))
    }
}

/// Enum access over a one-entry Document: the entry key names the variant.
struct EnumAcc<'a, 'de> {
    cursor: &'a mut Cursor<'de>,
    frame: Frame,
    key: &'de str,
    payload: Entry<'de>,
    /// Set once the payload is handed to a deserializer.
    read: &'a mut bool,
}

impl<'a, 'de> EnumAccess<'de> for EnumAcc<'a, 'de> {
    type Error = BsonError;
    type Variant = VariantAcc<'a, 'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), BsonError> {
        let variant = seed.deserialize(BorrowedStrDeserializer::<'de, BsonError>::new(self.key))?;
        Ok((
            variant,
            VariantAcc {
                cursor: self.cursor,
                frame: self.frame,
                payload: self.payload,
                read: self.read,
            },
        ))
    }
}

/// The payload of a Document-form variant.
struct VariantAcc<'a, 'de> {
    cursor: &'a mut Cursor<'de>,
    frame: Frame,
    payload: Entry<'de>,
    read: &'a mut bool,
}

impl<'de> VariantAccess<'de> for VariantAcc<'_, 'de> {
    type Error = BsonError;

    fn unit_variant(self) -> Result<(), BsonError> {
        // A unit variant is written as a String; the Document form carries a
        // payload the variant does not have.
        Err(BsonError::TypeMismatch)
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, BsonError> {
        *self.read = true;
        read_entry(self.cursor, &self.frame, self.payload, |de| {
            seed.deserialize(de)
        })
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, BsonError> {
        *self.read = true;
        read_entry(self.cursor, &self.frame, self.payload, |de| {
            de.deserialize_tuple(len, visitor)
        })
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        *self.read = true;
        read_entry(self.cursor, &self.frame, self.payload, |de| {
            de.deserialize_struct("", fields, visitor)
        })
    }
}

#[cfg(test)]
mod tests {
    use core::fmt;

    use serde::de::Error as _;

    use super::*;
    use crate::bson::Limits;

    /// Collects the one `("$date", i64)` entry of a map.
    struct DateVisitor;

    impl<'de> Visitor<'de> for DateVisitor {
        type Value = (String, i64);

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a datetime map")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let key: String = map
                .next_key()?
                .ok_or_else(|| A::Error::invalid_length(0, &self))?;
            let millis: i64 = map.next_value()?;
            if map.next_key::<String>()?.is_some() {
                return Err(A::Error::invalid_length(2, &self));
            }
            Ok((key, millis))
        }
    }

    /// Reads the key only and leaves the value unread.
    struct KeyOnlyVisitor;

    impl<'de> Visitor<'de> for KeyOnlyVisitor {
        type Value = String;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            map.next_key()?
                .ok_or_else(|| A::Error::invalid_length(0, &self))
        }
    }

    /// Reads up to `take` integers of a sequence and returns them.
    struct SeqVisitor {
        take: usize,
    }

    impl<'de> Visitor<'de> for SeqVisitor {
        type Value = Vec<i64>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a sequence")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while out.len() < self.take {
                match seq.next_element::<i64>()? {
                    Some(value) => out.push(value),
                    None => break,
                }
            }
            Ok(out)
        }
    }

    /// Reads up to `take` entries of a map and returns them.
    struct MapVisitor {
        take: usize,
    }

    impl<'de> Visitor<'de> for MapVisitor {
        type Value = Vec<(String, i64)>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut out = Vec::new();
            while out.len() < self.take {
                match map.next_entry::<String, i64>()? {
                    Some(pair) => out.push(pair),
                    None => break,
                }
            }
            Ok(out)
        }
    }

    /// The payload form an [`EnumVisitor`] requests.
    #[derive(Clone, Copy)]
    enum Kind {
        Unit,
        Newtype,
        Tuple,
        Struct,
    }

    /// Returns the variant name and its integer payload.
    struct EnumVisitor {
        kind: Kind,
    }

    impl<'de> Visitor<'de> for EnumVisitor {
        type Value = (String, Vec<i64>);

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an enum")
        }

        fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<Self::Value, A::Error> {
            let (name, variant): (String, _) = data.variant()?;
            let payload = match self.kind {
                Kind::Unit => {
                    variant.unit_variant()?;
                    Vec::new()
                }
                Kind::Newtype => vec![variant.newtype_variant::<i64>()?],
                Kind::Tuple => variant.tuple_variant(2, SeqVisitor { take: 2 })?,
                Kind::Struct => variant
                    .struct_variant(&["a", "b"], MapVisitor { take: usize::MAX })?
                    .into_iter()
                    .map(|(_, value)| value)
                    .collect(),
            };
            Ok((name, payload))
        }
    }

    fn entry(value: Value<'_>) -> Entry<'_> {
        Entry {
            key: Some("k"),
            value,
        }
    }

    fn element(ty: u8, key: &str, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![ty];
        out.extend_from_slice(key.as_bytes());
        out.push(0);
        out.extend_from_slice(payload);
        out
    }

    fn int(key: &str, value: i32) -> Vec<u8> {
        element(0x10, key, &value.to_le_bytes())
    }

    fn text(key: &str, value: &str) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&(value.len() as i32 + 1).to_le_bytes());
        payload.extend_from_slice(value.as_bytes());
        payload.push(0);
        element(0x02, key, &payload)
    }

    /// An element with a type byte outside the accepted table.
    fn bad(key: &str) -> Vec<u8> {
        element(0x7F, key, &[])
    }

    fn document(elements: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = elements.concat();
        let mut out = Vec::new();
        out.extend_from_slice(&(body.len() as i32 + 5).to_le_bytes());
        out.extend_from_slice(&body);
        out.push(0);
        out
    }

    fn sub_doc(key: &str, elements: &[Vec<u8>]) -> Vec<u8> {
        element(0x03, key, &document(elements))
    }

    /// An Array element of `elements`, whose keys are the caller's `"0"`, `"1"`, ...
    fn sub_arr(key: &str, elements: &[Vec<u8>]) -> Vec<u8> {
        element(0x04, key, &document(elements))
    }

    /// An Array element of the integers `values`.
    fn ints(key: &str, values: &[i32]) -> Vec<u8> {
        let elements: Vec<Vec<u8>> = values
            .iter()
            .enumerate()
            .map(|(index, value)| int(&index.to_string(), *value))
            .collect();
        sub_arr(key, &elements)
    }

    /// Opens `{ "k": <element> }` through [`Cursor::new`] and hands the cursor,
    /// the root frame and the entry of `k` to `run`.
    fn with_entry<R>(
        element: Vec<u8>,
        run: impl for<'a> FnOnce(&mut Cursor<'a>, &Frame, Entry<'a>) -> R,
    ) -> R {
        let bytes = document(&[element]);
        let (mut cursor, mut root) = Cursor::new(&bytes, &Limits::default()).unwrap();
        let first = cursor.next(&mut root).unwrap().unwrap();
        run(&mut cursor, &root, first)
    }

    fn seq(element: Vec<u8>, take: usize) -> Result<Vec<i64>, BsonError> {
        with_entry(element, |cursor, frame, entry| {
            visit_seq(cursor, frame, entry, SeqVisitor { take })
        })
    }

    fn map(element: Vec<u8>, take: usize) -> Result<Vec<(String, i64)>, BsonError> {
        with_entry(element, |cursor, frame, entry| {
            visit_map(cursor, frame, entry, MapVisitor { take })
        })
    }

    fn key_only(element: Vec<u8>) -> Result<String, BsonError> {
        with_entry(element, |cursor, frame, entry| {
            visit_map(cursor, frame, entry, KeyOnlyVisitor)
        })
    }

    fn enumeration(element: Vec<u8>, kind: Kind) -> Result<(String, Vec<i64>), BsonError> {
        with_entry(element, |cursor, frame, entry| {
            visit_enum(cursor, frame, entry, EnumVisitor { kind })
        })
    }

    fn is_unsupported<T: fmt::Debug>(got: Result<T, BsonError>) -> bool {
        matches!(got, Err(BsonError::UnsupportedType { .. }))
    }

    #[test]
    fn datetime_is_one_date_entry() {
        let got = visit_datetime(entry(Value::DateTime(-42)), DateVisitor);
        assert_eq!(got, Ok(("$date".to_owned(), -42)));
    }

    #[test]
    fn datetime_unread_value_is_invalid_length() {
        let got = visit_datetime(entry(Value::DateTime(1)), KeyOnlyVisitor);
        assert_eq!(got, Err(BsonError::InvalidLength));
    }

    #[test]
    fn datetime_rejects_other_kinds() {
        let got = visit_datetime(entry(Value::Int(1)), DateVisitor);
        assert_eq!(got, Err(BsonError::TypeMismatch));
    }

    #[test]
    fn seq_pulls_elements_in_order() {
        assert_eq!(seq(ints("k", &[1, 2, 3]), 3), Ok(vec![1, 2, 3]));
        assert_eq!(seq(ints("k", &[]), 3), Ok(vec![]));
    }

    /// Returns the sequence's `size_hint`, then reads it to its end.
    struct HintVisitor;

    impl<'de> Visitor<'de> for HintVisitor {
        type Value = Option<usize>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a sequence")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let hint = seq.size_hint();
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(hint)
        }
    }

    fn hint(element: Vec<u8>) -> Result<Option<usize>, BsonError> {
        with_entry(element, |cursor, frame, entry| {
            visit_seq(cursor, frame, entry, HintVisitor)
        })
    }

    #[test]
    fn seq_size_hint_is_a_capped_upper_bound() {
        assert_eq!(hint(ints("k", &[])), Ok(Some(0)));
        // Three 7-byte elements: at most 21 / 3 of the shortest ones.
        assert_eq!(hint(ints("k", &[1, 2, 3])), Ok(Some(7)));
        let long = vec![0; 1000];
        assert_eq!(hint(ints("k", &long)), Ok(Some(SEQ_HINT_CAP)));
    }

    #[test]
    fn seq_leftover_entries_are_invalid_length() {
        assert_eq!(seq(ints("k", &[1, 2, 3]), 2), Err(BsonError::InvalidLength));
        assert_eq!(seq(ints("k", &[7, 8]), 0), Err(BsonError::InvalidLength));
    }

    #[test]
    fn seq_malformed_leftover_surfaces_the_byte_error() {
        let arr = sub_arr("k", &[int("0", 1), bad("1")]);
        assert!(is_unsupported(seq(arr, 1)));
        let arr = sub_arr("k", &[int("0", 1), sub_doc("1", &[bad("x")]), int("2", 3)]);
        assert!(is_unsupported(seq(arr, 1)));
    }

    #[test]
    fn map_keys_arrive_in_document_order() {
        let got = map(sub_doc("k", &[int("a", 1), int("b", 2)]), usize::MAX);
        assert_eq!(got, Ok(vec![("a".to_owned(), 1), ("b".to_owned(), 2)]));
        assert_eq!(map(sub_doc("k", &[]), usize::MAX), Ok(vec![]));
    }

    #[test]
    fn map_leftover_entries_are_invalid_length() {
        let got = map(sub_doc("k", &[int("a", 1), int("b", 2)]), 1);
        assert_eq!(got, Err(BsonError::InvalidLength));
        let got = key_only(sub_doc("k", &[int("a", 1), int("b", 2)]));
        assert_eq!(got, Err(BsonError::InvalidLength));
    }

    #[test]
    fn map_unread_value_is_validated_then_invalid_length() {
        assert_eq!(
            key_only(sub_doc("k", &[int("a", 1)])),
            Err(BsonError::InvalidLength)
        );
        let nested = sub_doc("a", &[bad("x")]);
        assert!(is_unsupported(key_only(sub_doc("k", &[nested]))));
    }

    #[test]
    fn map_malformed_leftover_surfaces_the_byte_error() {
        let got = key_only(sub_doc("k", &[int("a", 1), bad("b")]));
        assert!(is_unsupported(got));
        let nested = sub_doc("b", &[bad("x")]);
        let got = key_only(sub_doc("k", &[int("a", 1), nested]));
        assert!(is_unsupported(got));
    }

    #[test]
    fn newtype_variant_reads_the_single_entry() {
        let got = enumeration(sub_doc("k", &[int("V", 5)]), Kind::Newtype);
        assert_eq!(got, Ok(("V".to_owned(), vec![5])));
    }

    #[test]
    fn tuple_variant_reads_the_single_entry() {
        let got = enumeration(sub_doc("k", &[ints("V", &[1, 2])]), Kind::Tuple);
        assert_eq!(got, Ok(("V".to_owned(), vec![1, 2])));
    }

    #[test]
    fn struct_variant_reads_the_single_entry() {
        let payload = sub_doc("V", &[int("a", 1), int("b", 2)]);
        let got = enumeration(sub_doc("k", &[payload]), Kind::Struct);
        assert_eq!(got, Ok(("V".to_owned(), vec![1, 2])));
    }

    #[test]
    fn second_enum_entry_is_invalid_length() {
        let two = [int("A", 1), int("B", 2)];
        let got = enumeration(sub_doc("k", &two), Kind::Newtype);
        assert_eq!(got, Err(BsonError::InvalidLength));
        let two = [ints("A", &[1, 2]), ints("B", &[3, 4])];
        let got = enumeration(sub_doc("k", &two), Kind::Tuple);
        assert_eq!(got, Err(BsonError::InvalidLength));
        let two = [
            sub_doc("A", &[int("a", 1), int("b", 2)]),
            sub_doc("B", &[int("a", 3), int("b", 4)]),
        ];
        let got = enumeration(sub_doc("k", &two), Kind::Struct);
        assert_eq!(got, Err(BsonError::InvalidLength));
    }

    #[test]
    fn empty_enum_document_is_invalid_length() {
        let got = enumeration(sub_doc("k", &[]), Kind::Newtype);
        assert_eq!(got, Err(BsonError::InvalidLength));
    }

    #[test]
    fn unit_variant_in_document_form_is_a_type_mismatch() {
        let got = enumeration(sub_doc("k", &[int("V", 5)]), Kind::Unit);
        assert_eq!(got, Err(BsonError::TypeMismatch));
    }

    #[test]
    fn enum_malformed_leftover_surfaces_the_byte_error() {
        let got = enumeration(sub_doc("k", &[int("A", 1), bad("B")]), Kind::Newtype);
        assert!(is_unsupported(got));
    }

    #[test]
    fn string_is_a_unit_variant() {
        let got = enumeration(text("k", "Unit"), Kind::Unit);
        assert_eq!(got, Ok(("Unit".to_owned(), vec![])));
    }

    #[test]
    fn string_form_has_no_payload() {
        let got = enumeration(text("k", "Unit"), Kind::Newtype);
        assert_eq!(got, Err(BsonError::TypeMismatch));
    }

    #[test]
    fn enum_rejects_other_kinds() {
        let got = enumeration(int("k", 1), Kind::Unit);
        assert_eq!(got, Err(BsonError::TypeMismatch));
    }

    #[test]
    fn seq_and_map_reject_other_kinds() {
        let got = with_entry(element(0x0A, "k", &[]), |cursor, frame, entry| {
            visit_seq(cursor, frame, entry, KeyOnlyVisitor)
        });
        assert_eq!(got, Err(BsonError::TypeMismatch));
        assert_eq!(map(int("k", 1), 1), Err(BsonError::TypeMismatch));
    }
}
