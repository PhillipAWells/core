//! Path sets and the byte-level path operations.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::error::BsonError;
use super::limits::{Limits, MAX_DEPTH_CEILING};
use super::value::{MAX_KEY_BYTES, is_valid_key};
use super::walk::{Noop, Reader, Scalar, T_ARRAY, T_DOCUMENT, Visitor, push_index, walk};

/// Longest accepted path, in bytes: room for one key of the longest length
/// plus a separator or a `[]` marker at every level up to the depth ceiling,
/// so every path that [`paths`] returns is accepted by [`PathSet`].
const MAX_PATH_BYTES: usize = MAX_DEPTH_CEILING * (MAX_KEY_BYTES + 3);
/// Largest number of tokens (names and `[]` markers) in one path.
const MAX_PATH_TOKENS: usize = 512;

// `paths` emits one token per level below the root, so the token bound must
// cover the depth ceiling.
const _: () = assert!(MAX_PATH_TOKENS >= MAX_DEPTH_CEILING);
/// The token addressing every element of an array.
const ELEMENT: &str = "[]";

/// A trie node. Document keys and the array-element marker are separate
/// edges, so the marker needs no `"[]"` string per node.
#[derive(Clone, Default, PartialEq, Eq)]
struct Node {
    terminal: bool,
    children: BTreeMap<String, Node>,
    element: Option<Box<Node>>,
}

/// One token of a parsed path, borrowed from the path text.
#[derive(Clone, Copy)]
enum Token<'p> {
    /// A document key.
    Key(&'p str),
    /// The `[]` marker: every element of an array.
    Elem,
}

/// A set of field paths.
///
/// A path uses `.` separators between document keys (`user.name`). Array
/// elements are addressed with `[]` after the array's key (`items[].price`,
/// `grid[][]`). A path that names a container covers its descendants. A path
/// without `[]` does not reach into an array. Every name in a path follows the
/// document key rules, and a name must not end in `[]` itself.
///
/// `Debug` output shows only the number of paths.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::PathSet;
///
/// let mut set = PathSet::new();
/// assert!(set.insert("items[].price")?);
/// assert!(!set.insert("items[].price")?);
/// assert!(set.contains("items[].price"));
/// assert_eq!(set.len(), 1);
/// assert!(set.insert("a..b").is_err());
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PathSet {
    paths: BTreeSet<String>,
    root: Node,
}

impl fmt::Debug for PathSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PathSet(<len {}>)", self.paths.len())
    }
}

impl PathSet {
    /// An empty set.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// assert!(PathSet::new().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a set from paths.
    ///
    /// # Errors
    ///
    /// `InvalidPath` for the first path that is not accepted.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// let set = PathSet::from_paths(["a", "b.c"])?;
    /// assert_eq!(set.len(), 2);
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn from_paths<I, S>(paths: I) -> Result<Self, BsonError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut set = Self::new();
        for path in paths {
            set.insert(path.as_ref())?;
        }
        Ok(set)
    }

    /// Adds a path; returns whether it was new.
    ///
    /// # Errors
    ///
    /// `InvalidPath` when the path is empty, longer than 33 152 bytes
    /// (`MAX_DEPTH_CEILING` levels of a 256-byte key plus a separator or `[]`
    /// marker), has more than 512 tokens, has an empty segment, or a name that breaks the
    /// document key rules. The set is unchanged on error.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// let mut set = PathSet::new();
    /// assert!(set.insert("a.b")?);
    /// assert!(set.insert("").is_err());
    /// assert!(set.insert("$a").is_err());
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn insert(&mut self, path: &str) -> Result<bool, BsonError> {
        let tokens = tokens(path)?;
        if !self.paths.insert(path.to_owned()) {
            return Ok(false);
        }
        let mut node = &mut self.root;
        for token in tokens {
            node = match token {
                Token::Key(name) => node.children.entry(name.to_owned()).or_default(),
                Token::Elem => node.element.get_or_insert_with(Box::default),
            };
        }
        node.terminal = true;
        Ok(true)
    }

    /// Whether exactly this path was inserted.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// let set = PathSet::from_paths(["a.b"])?;
    /// assert!(set.contains("a.b"));
    /// assert!(!set.contains("a"));
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    #[must_use]
    pub fn contains(&self, path: &str) -> bool {
        self.paths.contains(path)
    }

    /// The number of distinct paths.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// assert_eq!(PathSet::new().len(), 0);
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Whether the set has no paths.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// assert!(PathSet::new().is_empty());
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// Iterates the paths in sorted order.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::PathSet;
    ///
    /// let set = PathSet::from_paths(["b", "a"])?;
    /// assert_eq!(set.iter().collect::<Vec<_>>(), ["a", "b"]);
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.paths.iter().map(String::as_str)
    }
}

/// Splits a path into tokens: each name, followed by one `[]` per marker.
fn tokens(path: &str) -> Result<Vec<Token<'_>>, BsonError> {
    if path.is_empty() || path.len() > MAX_PATH_BYTES {
        return Err(BsonError::InvalidPath);
    }
    let mut tokens = Vec::new();
    for segment in path.split('.') {
        let mut name = segment;
        let mut markers = 0usize;
        while let Some(rest) = name.strip_suffix(ELEMENT) {
            name = rest;
            markers += 1;
        }
        if !is_valid_key(name) {
            return Err(BsonError::InvalidPath);
        }
        tokens.push(Token::Key(name));
        for _ in 0..markers {
            tokens.push(Token::Elem);
        }
        if tokens.len() > MAX_PATH_TOKENS {
            return Err(BsonError::InvalidPath);
        }
    }
    Ok(tokens)
}

/// Every leaf and container path of a canonical document.
///
/// Paths use the [`PathSet`] syntax: keys joined with `.`, and `[]` for array
/// elements. The result is sorted and has no duplicates, so the elements of
/// an array contribute the paths of all of them once. The document root has no
/// path.
///
/// Every returned path is accepted by [`PathSet`]: one token per level below
/// the root, and at most `MAX_DEPTH_CEILING` levels of a 256-byte key plus a
/// separator or `[]` marker. The output is bounded by the input: the summed
/// bytes of the returned paths may not exceed `bytes.len()` times
/// [`Limits::effective_max_depth`]. A chain of the longest keys nested to
/// that depth, the densest shape a legitimate document has, stays under half
/// of the bound; a wide container under a deep prefix of long keys, whose
/// paths repeat the prefix once per entry, exceeds it.
///
/// # Errors
///
/// Every error of [`validate`](crate::bson::validate), `InvalidKey` for a key
/// ending in `[]`, which the path syntax cannot address, and
/// `SizeExceeded { offset: None }` when the summed bytes of the paths would
/// exceed the output bound above and the input is otherwise valid (a
/// byte-level error anywhere in the input wins).
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{encode, paths, BsonDocument, BsonValue, Limits};
///
/// let item = BsonDocument::new().with_field("price", BsonValue::Int(3))?;
/// let document = BsonDocument::new()
///     .with_field("items", BsonValue::Array(vec![BsonValue::Document(item)]))?;
/// let bytes = encode(&document, &Limits::default())?;
/// assert_eq!(
///     paths(&bytes, &Limits::default())?,
///     ["items", "items[]", "items[].price"]
/// );
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
pub fn paths(bytes: &[u8], limits: &Limits) -> Result<Vec<String>, BsonError> {
    let mut visitor = Lister {
        current: String::new(),
        marks: Vec::new(),
        found: BTreeSet::new(),
        budget: bytes
            .len()
            .saturating_mul(limits.effective_max_depth().max(1)),
    };
    match walk(bytes, limits, &mut visitor, true) {
        Ok(()) => Ok(visitor.found.into_iter().collect()),
        // The output bound stopped the listing before the end of the input:
        // a byte-level error further on wins, as it does on every entry point.
        Err(BsonError::SizeExceeded { offset: None }) => {
            walk(bytes, limits, &mut Noop, true)?;
            Err(BsonError::SizeExceeded { offset: None })
        }
        Err(error) => Err(error),
    }
}

/// The path collector behind [`paths`].
struct Lister {
    current: String,
    marks: Vec<usize>,
    found: BTreeSet<String>,
    /// Bytes the not yet found paths may still add to the output.
    budget: usize,
}

impl Lister {
    /// Appends `token` to the current path and records the path if it is
    /// new; returns the length to truncate back to.
    ///
    /// The path is cloned only when it is new, so the elements of an array,
    /// which share one path, cost no allocation after the first.
    fn enter(&mut self, token: Option<&str>) -> Result<usize, BsonError> {
        let mark = self.current.len();
        match token {
            Some(key) => {
                if !self.current.is_empty() {
                    self.current.push('.');
                }
                self.current.push_str(key);
            }
            None => self.current.push_str(ELEMENT),
        }
        if !self.found.contains(self.current.as_str()) {
            self.budget = self
                .budget
                .checked_sub(self.current.len())
                .ok_or(BsonError::SizeExceeded { offset: None })?;
            self.found.insert(self.current.clone());
        }
        Ok(mark)
    }
}

impl<'a> Visitor<'a> for Lister {
    fn begin(&mut self, token: Option<&'a str>, _: bool) -> Result<(), BsonError> {
        let mark = self.enter(token)?;
        self.marks.push(mark);
        Ok(())
    }

    fn end(&mut self) -> Result<(), BsonError> {
        // The walk pairs every `end` with a `begin`; the fallback is unreachable.
        debug_assert!(!self.marks.is_empty(), "paths closed an unopened container");
        let mark = self
            .marks
            .pop()
            .ok_or(BsonError::Malformed { offset: None })?;
        self.current.truncate(mark);
        Ok(())
    }

    fn scalar(&mut self, token: Option<&'a str>, _: Scalar<'a>) -> Result<(), BsonError> {
        let mark = self.enter(token)?;
        self.current.truncate(mark);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Retain,
    Remove,
}

/// Keeps only the listed paths of a canonical document.
///
/// The input is validated first (with the extra rule that no key may end in
/// `[]`). A listed path keeps the value it names and everything below it.
/// Unlisted paths are dropped, so an empty set yields the empty document.
/// A container left empty because nothing under it was kept is dropped too,
/// array elements included; surviving array elements are renumbered. The
/// output is canonical, a path-subset of the input, and projecting it again
/// with the same set returns it unchanged.
///
/// # Errors
///
/// Every error of [`validate`](crate::bson::validate) on the input, and
/// `InvalidKey` for a key ending in `[]`, which the path syntax cannot
/// address (the key rules of [`paths`], without its output bound).
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{decode, encode, retain_paths, BsonDocument, BsonValue, Limits, PathSet};
///
/// let limits = Limits::default();
/// let document = BsonDocument::new()
///     .with_field("a", BsonValue::Int(1))?
///     .with_field("b", BsonValue::Int(2))?;
/// let bytes = encode(&document, &limits)?;
/// let kept = retain_paths(&bytes, &PathSet::from_paths(["a"])?, &limits)?;
/// let expected = BsonDocument::new().with_field("a", BsonValue::Int(1))?;
/// assert_eq!(decode(&kept, &limits)?, expected);
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
pub fn retain_paths(bytes: &[u8], keep: &PathSet, limits: &Limits) -> Result<Vec<u8>, BsonError> {
    project(bytes, keep, limits, Mode::Retain)
}

/// Removes the listed paths from a canonical document.
///
/// The input is validated first (with the extra rule that no key may end in
/// `[]`). A listed path drops the value it names and everything below it.
/// Containers that become empty stay in place; surviving array elements are
/// renumbered. The output is canonical, a path-subset of the input, and
/// removing again with the same set returns it unchanged.
///
/// This is a deny list: it removes exactly the listed paths and nothing that
/// is merely named alike. A path without `[]` does not reach into arrays, so
/// `"a.secret"` leaves a `secret` inside the elements of an array `a`; only
/// `"a[].secret"` removes those. To keep confidential data out of the output,
/// prefer [`retain_paths`], an allow list that drops everything not listed.
///
/// # Errors
///
/// Every error of [`validate`](crate::bson::validate) on the input, and
/// `InvalidKey` for a key ending in `[]`, which the path syntax cannot
/// address (the key rules of [`paths`], without its output bound).
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{decode, encode, remove_paths, BsonDocument, BsonValue, Limits, PathSet};
///
/// let limits = Limits::default();
/// let document = BsonDocument::new()
///     .with_field("a", BsonValue::Int(1))?
///     .with_field("b", BsonValue::Int(2))?;
/// let bytes = encode(&document, &limits)?;
/// let rest = remove_paths(&bytes, &PathSet::from_paths(["a"])?, &limits)?;
/// let expected = BsonDocument::new().with_field("b", BsonValue::Int(2))?;
/// assert_eq!(decode(&rest, &limits)?, expected);
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
pub fn remove_paths(bytes: &[u8], drop: &PathSet, limits: &Limits) -> Result<Vec<u8>, BsonError> {
    project(bytes, drop, limits, Mode::Remove)
}

fn project(bytes: &[u8], set: &PathSet, limits: &Limits, mode: Mode) -> Result<Vec<u8>, BsonError> {
    walk(bytes, limits, &mut Noop, true)?;
    let mut projector = Projector {
        reader: Reader::new(bytes),
        mode,
    };
    let mut out = Vec::with_capacity(bytes.len());
    projector.container(&set.root, false, &mut out)?;
    Ok(out)
}

struct Projector<'a> {
    reader: Reader<'a>,
    mode: Mode,
}

enum Action<'n> {
    Copy,
    Skip,
    Recurse(&'n Node),
}

impl Projector<'_> {
    /// Re-emits the container at the cursor; returns the number of elements
    /// written. The input has been validated first, so the reader errors
    /// propagated here (with their own variants and offsets) are unreachable
    /// for accepted input; the only reachable error is `SizeExceeded` when an
    /// output container would not fit an `i32` length prefix, which output no
    /// larger than the validated input cannot reach either.
    fn container(
        &mut self,
        node: &Node,
        array: bool,
        out: &mut Vec<u8>,
    ) -> Result<usize, BsonError> {
        let start = self.reader.pos;
        let length = self.reader.length()?;
        let end = start
            .checked_add(length)
            .filter(|end| *end <= self.reader.limit && length >= 5)
            .ok_or(BsonError::Malformed {
                offset: Some(start),
            })?;
        let outer_limit = self.reader.limit;
        // `length >= 5`, so `end > start` and the subtraction cannot wrap.
        self.reader.limit = end.saturating_sub(1);
        let out_start = out.len();
        out.extend_from_slice(&[0; 4]);
        let mut written = 0usize;
        while self.reader.pos < self.reader.limit {
            let ty = self.reader.u8()?;
            let key = self.reader.cstring()?;
            let value_start = self.reader.pos;
            self.reader.skip_value(ty)?;
            let value_end = self.reader.pos;
            let child = if array {
                node.element.as_deref()
            } else {
                node.children.get(key)
            };
            let is_container = ty == T_DOCUMENT || ty == T_ARRAY;
            let action = match (child, self.mode) {
                (None, Mode::Retain) => Action::Skip,
                (None, Mode::Remove) => Action::Copy,
                (Some(child), Mode::Retain) if child.terminal => Action::Copy,
                (Some(_), Mode::Retain) if !is_container => Action::Skip,
                (Some(child), Mode::Remove) if child.terminal => Action::Skip,
                (Some(_), Mode::Remove) if !is_container => Action::Copy,
                (Some(child), _) => Action::Recurse(child),
            };
            let mark = out.len();
            match action {
                Action::Skip => continue,
                Action::Copy | Action::Recurse(_) => {
                    out.push(ty);
                    if array {
                        push_index(out, written);
                    } else {
                        out.extend_from_slice(key.as_bytes());
                    }
                    out.push(0);
                }
            }
            if let Action::Recurse(child) = action {
                self.reader.pos = value_start;
                let inner = self.container(child, ty == T_ARRAY, out)?;
                self.reader.pos = value_end;
                if self.mode == Mode::Retain && inner == 0 {
                    out.truncate(mark);
                    continue;
                }
            } else {
                let value =
                    self.reader
                        .data
                        .get(value_start..value_end)
                        .ok_or(BsonError::Malformed {
                            offset: Some(value_start),
                        })?;
                out.extend_from_slice(value);
            }
            written += 1;
        }
        self.reader.pos = end;
        self.reader.limit = outer_limit;
        out.push(0);
        // `out_start` is a length `out` had before this container was written.
        let size = out.len().saturating_sub(out_start);
        let prefix = i32::try_from(size).map_err(|_| BsonError::SizeExceeded {
            offset: Some(start),
        })?;
        if let Some(slot) = out.get_mut(out_start..out_start.saturating_add(4)) {
            for (target, byte) in slot.iter_mut().zip(prefix.to_le_bytes()) {
                *target = byte;
            }
        }
        Ok(written)
    }
}
