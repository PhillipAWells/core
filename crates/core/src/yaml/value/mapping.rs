//! Insertion-ordered mapping with a lazy lookup index of sorted runs.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use super::Value;

/// Mappings up to this many entries are searched linearly.
const INDEX_MIN: usize = 16;

/// The lookup index: entry positions in sorted runs.
///
/// Every entry position is in exactly one run and each run is sorted by key.
/// Run lengths strictly decrease, so there are at most `log2(n) + 1` runs. An
/// append adds a run of one and then merges the last two runs while the
/// shorter one is not shorter than the one before it, as a binary counter
/// carries; every position is merged at most `log2(n)` times.
struct Index {
    runs: Vec<Vec<usize>>,
}

impl Index {
    /// Adds the position of an appended entry and restores the run lengths.
    fn push(&mut self, entries: &[(Value, Value)], position: usize) {
        self.runs.push(vec![position]);
        while let [.., before, last] = self.runs.as_slice() {
            if before.len() > last.len() {
                break;
            }
            let (Some(last), Some(before)) = (self.runs.pop(), self.runs.pop()) else {
                break;
            };
            self.runs.push(merge_runs(entries, &before, &last));
        }
    }
}

fn key_at(entries: &[(Value, Value)], position: usize) -> Option<&Value> {
    entries.get(position).map(|entry| &entry.0)
}

fn build_index(entries: &[(Value, Value)]) -> Box<Index> {
    let mut sorted: Vec<usize> = (0..entries.len()).collect();
    sorted.sort_by(|&a, &b| {
        tick();
        key_at(entries, a).cmp(&key_at(entries, b))
    });
    Box::new(Index { runs: vec![sorted] })
}

/// An insertion-ordered mapping from [`Value`] keys to [`Value`] values.
///
/// Keys are unique under the [`Value`] total order, so sequence and mapping
/// keys work and `NaN` is a usable key. Iteration is in insertion order.
/// Inserting an existing key keeps its position and replaces the value.
///
/// Lookup is linear up to 16 entries. Above that a position index is built
/// on first lookup: entry positions in sorted runs whose lengths strictly
/// decrease, so at most `log2(n) + 1` runs. A lookup binary-searches each run
/// (`O(log² n)` comparisons). An insert of a new key appends a run of one and
/// merges equal-sized runs as a binary counter carries, so the merges cost
/// amortised `O(log n)` comparisons per insert; with its lookup an insert
/// costs `O(log² n)`. A clone does not copy the index; the clone builds its
/// own on its first lookup.
///
/// Equality, ordering and hashing ignore insertion order: ordering compares
/// the entries sorted by key, and hashing visits them in that order. `Debug`
/// output shows only the entry count.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Mapping, Value};
///
/// let mut map = Mapping::new();
/// assert_eq!(map.insert(Value::from("a"), Value::from(1_i64)), None);
/// assert_eq!(map.insert(Value::from("a"), Value::from(2_i64)), Some(Value::from(1_i64)));
/// assert_eq!(map.get(&Value::from("a")), Some(&Value::from(2_i64)));
/// assert_eq!(format!("{map:?}"), "Mapping(<len 1>)");
/// ```
#[derive(Default)]
pub struct Mapping {
    entries: Vec<(Value, Value)>,
    /// Boxed, so that the index adds one pointer to every [`Value`].
    index: OnceLock<Box<Index>>,
}

// A `Mapping` is a vector and a boxed lazy index, which keeps `Value` small.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Mapping>() <= 40);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Value>() <= 40);

impl Clone for Mapping {
    /// Clones the entries; the clone builds its own index when a lookup
    /// needs one.
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            index: OnceLock::new(),
        }
    }
}

impl Mapping {
    /// An empty mapping.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty mapping with room for `capacity` entries.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: Vec::with_capacity(capacity),
            index: OnceLock::new(),
        }
    }

    /// The number of entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the mapping has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn find(&self, key: &Value) -> Option<usize> {
        self.find_by(|candidate| candidate.cmp(key))
    }

    /// The position of the key for which `order` (the order of a stored key
    /// against the wanted one) is `Equal`.
    fn find_by(&self, order: impl Fn(&Value) -> Ordering) -> Option<usize> {
        let order = |candidate: &Value| {
            tick();
            order(candidate)
        };
        if self.entries.len() <= INDEX_MIN {
            return self.scan(&order, 0);
        }
        let index = self.index.get_or_init(|| build_index(&self.entries));
        index.runs.iter().find_map(|run| {
            run.binary_search_by(|&position| {
                key_at(&self.entries, position).map_or(Ordering::Greater, order)
            })
            .ok()
            .and_then(|slot| run.get(slot).copied())
        })
    }

    fn scan(&self, order: &impl Fn(&Value) -> Ordering, from: usize) -> Option<usize> {
        self.entries
            .iter()
            .enumerate()
            .skip(from)
            .find(|(_, entry)| order(&entry.0) == Ordering::Equal)
            .map(|(position, _)| position)
    }

    /// The value for `key`.
    #[must_use]
    pub fn get(&self, key: &Value) -> Option<&Value> {
        let position = self.find(key)?;
        self.entries.get(position).map(|entry| &entry.1)
    }

    /// The value for a string key.
    ///
    /// The same as [`Mapping::get`] with a [`Value::String`] key, without
    /// building one.
    #[must_use]
    pub fn get_str(&self, key: &str) -> Option<&Value> {
        let position = self.find_by(|candidate| order_against_str(candidate, key))?;
        self.entries.get(position).map(|entry| &entry.1)
    }

    /// A mutable reference to the value for `key`.
    pub fn get_mut(&mut self, key: &Value) -> Option<&mut Value> {
        let position = self.find(key)?;
        self.entries.get_mut(position).map(|entry| &mut entry.1)
    }

    /// Whether `key` is present.
    #[must_use]
    pub fn contains_key(&self, key: &Value) -> bool {
        self.find(key).is_some()
    }

    /// Inserts an entry and returns the value it replaced.
    ///
    /// An existing key keeps its position.
    pub fn insert(&mut self, key: Value, value: Value) -> Option<Value> {
        if let Some(position) = self.find(&key) {
            return self
                .entries
                .get_mut(position)
                .map(|entry| std::mem::replace(&mut entry.1, value));
        }
        self.push(key, value);
        None
    }

    /// Appends the entry unless `key` is present, with one lookup; returns
    /// whether it was appended. A present key keeps its value.
    pub(crate) fn insert_if_absent(&mut self, key: Value, value: Value) -> bool {
        if self.find(&key).is_some() {
            return false;
        }
        self.push(key, value);
        true
    }

    /// Appends an entry whose key is known to be absent.
    fn push(&mut self, key: Value, value: Value) {
        let position = self.entries.len();
        self.entries.push((key, value));
        if let Some(index) = self.index.get_mut() {
            index.push(&self.entries, position);
        }
    }

    /// Removes the entry for `key` and returns its value.
    ///
    /// The other entries keep their insertion order, so the cost is linear in
    /// the entries after the removed one. The lookup index is dropped and
    /// rebuilt by the next lookup that needs it.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Mapping, Value};
    ///
    /// let mut map: Mapping = [("a", 1_i64), ("b", 2), ("c", 3)]
    ///     .into_iter()
    ///     .map(|(k, v)| (Value::from(k), Value::from(v)))
    ///     .collect();
    /// assert_eq!(map.remove(&Value::from("b")), Some(Value::from(2_i64)));
    /// assert_eq!(map.remove(&Value::from("b")), None);
    /// let keys: Vec<_> = map.keys().filter_map(Value::as_str).collect();
    /// assert_eq!(keys, ["a", "c"]);
    /// ```
    pub fn remove(&mut self, key: &Value) -> Option<Value> {
        let position = self.find(key)?;
        if position >= self.entries.len() {
            return None;
        }
        let (_, value) = self.entries.remove(position);
        self.index = OnceLock::new();
        Some(value)
    }

    /// Keeps only the entries for which `keep` returns `true`, in insertion
    /// order; `keep` may change the values it sees.
    ///
    /// When an entry is removed the lookup index is dropped and rebuilt by the
    /// next lookup that needs it.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Mapping, Value};
    ///
    /// let mut map: Mapping = (1_i64..=4).map(|n| (Value::from(n), Value::from(n))).collect();
    /// map.retain(|_, value| value.as_number().and_then(|n| n.as_i64()).is_some_and(|n| n % 2 == 0));
    /// assert_eq!(map.len(), 2);
    /// assert!(map.contains_key(&Value::from(2_i64)));
    /// ```
    pub fn retain(&mut self, mut keep: impl FnMut(&Value, &mut Value) -> bool) {
        let before = self.entries.len();
        self.entries
            .retain_mut(|entry| keep(&entry.0, &mut entry.1));
        if self.entries.len() != before {
            self.index = OnceLock::new();
        }
    }

    /// The positions of every entry in key order: the single run when there
    /// is one (the index is built here when there is none), else a merge of
    /// the runs.
    fn sorted_positions(&self) -> Cow<'_, [usize]> {
        let index = self.index.get_or_init(|| build_index(&self.entries));
        let mut runs = index.runs.iter().rev();
        let Some(smallest) = runs.next() else {
            return Cow::Borrowed(&[]);
        };
        let mut merged = Cow::Borrowed(smallest.as_slice());
        for run in runs {
            merged = Cow::Owned(merge_runs(&self.entries, run, &merged));
        }
        merged
    }

    /// The entries in key order.
    fn sorted_entries(&self) -> impl Iterator<Item = &(Value, Value)> {
        SortedEntries {
            entries: &self.entries,
            positions: self.sorted_positions(),
            next: 0,
        }
    }

    /// Entries in insertion order, as a slice (the typed layer walks it
    /// without collecting).
    #[cfg(feature = "yaml-serde")]
    pub(crate) fn entries(&self) -> &[(Value, Value)] {
        &self.entries
    }

    /// Entries in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.entries.iter().map(split)
    }

    /// Entries in insertion order, with mutable values. Keys cannot change,
    /// so the lookup index stays valid.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Mapping, Value};
    ///
    /// let mut map: Mapping = [(Value::from("a"), Value::from(1_i64))].into_iter().collect();
    /// for (_, value) in map.iter_mut() {
    ///     *value = Value::Null;
    /// }
    /// assert_eq!(map.get_str("a"), Some(&Value::Null));
    /// ```
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&Value, &mut Value)> {
        self.entries.iter_mut().map(split_mut)
    }

    /// Keys in insertion order.
    pub fn keys(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().map(|entry| &entry.0)
    }

    /// Values in insertion order.
    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().map(|entry| &entry.1)
    }

    /// Mutable values in insertion order.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut Value> {
        self.entries.iter_mut().map(|entry| &mut entry.1)
    }
}

/// Splits an entry into references to its key and value.
const fn split(entry: &(Value, Value)) -> (&Value, &Value) {
    (&entry.0, &entry.1)
}

/// Splits an entry into its key and a mutable reference to its value.
const fn split_mut(entry: &mut (Value, Value)) -> (&Value, &mut Value) {
    (&entry.0, &mut entry.1)
}

/// The order of `key` against the string `text`, as [`Value`]'s `Ord` would
/// order it against `Value::String(text)`: variants order as declared, so
/// null, booleans and numbers are below every string and the rest above.
fn order_against_str(key: &Value, text: &str) -> Ordering {
    match key {
        Value::Null | Value::Bool(_) | Value::Number(_) => Ordering::Less,
        Value::String(own) => own.as_str().cmp(text),
        Value::Sequence(_) | Value::Mapping(_) | Value::Tagged(_) => Ordering::Greater,
    }
}

/// Two sorted runs merged into one; on equal keys `left` comes first.
fn merge_runs(entries: &[(Value, Value)], left: &[usize], right: &[usize]) -> Vec<usize> {
    let mut merged = Vec::with_capacity(left.len().saturating_add(right.len()));
    let mut left = left.iter().copied().peekable();
    let mut right = right.iter().copied().peekable();
    loop {
        let take_left = match (left.peek(), right.peek()) {
            (Some(&a), Some(&b)) => {
                tick();
                key_at(entries, a) <= key_at(entries, b)
            }
            (Some(_), None) => true,
            (None, Some(_)) => false,
            (None, None) => break,
        };
        let next = if take_left { left.next() } else { right.next() };
        if let Some(position) = next {
            merged.push(position);
        }
    }
    merged
}

/// The entries of a mapping in key order, read through a position list.
struct SortedEntries<'a> {
    entries: &'a [(Value, Value)],
    positions: Cow<'a, [usize]>,
    next: usize,
}

impl<'a> Iterator for SortedEntries<'a> {
    type Item = &'a (Value, Value);

    fn next(&mut self) -> Option<Self::Item> {
        let position = *self.positions.get(self.next)?;
        self.next = self.next.saturating_add(1);
        self.entries.get(position)
    }
}

#[cfg(test)]
thread_local! {
    /// Key comparisons of lookups, sorts and merges on this thread, for the
    /// complexity tests.
    static COMPARISONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Counts one key comparison (tests only).
#[inline]
fn tick() {
    #[cfg(test)]
    COMPARISONS.with(|count| count.set(count.get().saturating_add(1)));
}

impl PartialEq for Mapping {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .entries
                .iter()
                .all(|(key, value)| other.get(key) == Some(value))
    }
}

impl Eq for Mapping {}

impl PartialOrd for Mapping {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Mapping {
    /// Compares the entries sorted by key, lexicographically. The key order
    /// comes from the lookup index (built here when absent), so a comparison
    /// allocates at most one merged position list.
    fn cmp(&self, other: &Self) -> Ordering {
        self.sorted_entries().cmp(other.sorted_entries())
    }
}

impl Hash for Mapping {
    /// Hashes the length and the entries in key order, so that equal
    /// mappings hash equally whatever their insertion order.
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_usize(self.entries.len());
        for entry in self.sorted_entries() {
            entry.hash(state);
        }
    }
}

impl fmt::Debug for Mapping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Mapping(<len {}>)", self.entries.len())
    }
}

impl FromIterator<(Value, Value)> for Mapping {
    /// Collects entries; a repeated key keeps its first position and last value.
    fn from_iter<I: IntoIterator<Item = (Value, Value)>>(iter: I) -> Self {
        let mut mapping = Self::new();
        mapping.extend(iter);
        mapping
    }
}

impl Extend<(Value, Value)> for Mapping {
    fn extend<I: IntoIterator<Item = (Value, Value)>>(&mut self, iter: I) {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

impl IntoIterator for Mapping {
    type Item = (Value, Value);
    type IntoIter = std::vec::IntoIter<(Value, Value)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<'a> IntoIterator for &'a Mapping {
    type Item = (&'a Value, &'a Value);
    type IntoIter = std::iter::Map<
        std::slice::Iter<'a, (Value, Value)>,
        fn(&'a (Value, Value)) -> (&'a Value, &'a Value),
    >;

    /// Entries in insertion order, as [`Mapping::iter`].
    fn into_iter(self) -> Self::IntoIter {
        let split: fn(&'a (Value, Value)) -> (&'a Value, &'a Value) = split;
        self.entries.iter().map(split)
    }
}

impl<'a> IntoIterator for &'a mut Mapping {
    type Item = (&'a Value, &'a mut Value);
    type IntoIter = std::iter::Map<
        std::slice::IterMut<'a, (Value, Value)>,
        fn(&'a mut (Value, Value)) -> (&'a Value, &'a mut Value),
    >;

    /// Entries in insertion order with mutable values, as
    /// [`Mapping::iter_mut`].
    fn into_iter(self) -> Self::IntoIter {
        let split: fn(&'a mut (Value, Value)) -> (&'a Value, &'a mut Value) = split_mut;
        self.entries.iter_mut().map(split)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comparisons() -> usize {
        COMPARISONS.with(std::cell::Cell::get)
    }

    /// Key comparisons to insert `n` distinct keys in a scrambled order and
    /// look each one up again.
    fn insert_and_lookup(n: i64) -> (usize, usize) {
        let mut map = Mapping::new();
        COMPARISONS.with(|count| count.set(0));
        for i in 0..n {
            map.insert(Value::from((i * 7919) % n), Value::from(i));
        }
        let inserts = comparisons();
        COMPARISONS.with(|count| count.set(0));
        for i in 0..n {
            assert!(map.get(&Value::from(i)).is_some());
        }
        (inserts, comparisons())
    }

    /// The run lengths of the index, largest first.
    fn run_lengths(map: &Mapping) -> Vec<usize> {
        map.index
            .get()
            .map(|index| index.runs.iter().map(Vec::len).collect())
            .unwrap_or_default()
    }

    #[test]
    fn building_costs_about_n_log_n_comparisons() {
        // An insert of a new key binary-searches at most log2(n) + 1 runs, and
        // every position is merged at most log2(n) times; measured, building
        // takes about 4.6 n log2(n) comparisons at 2^14 and 5.1 at 2^16. A
        // linear scan of an unindexed tail of up to sqrt(n) keys plus a full
        // rebuild every sqrt(n) inserts would take more than 6 n log2(n) at
        // 2^16 (sqrt(n) = 256 against 6 * 16 = 96 per key).
        for log in [14_usize, 16] {
            let n = 1_usize << log;
            let (inserts, lookups) = insert_and_lookup(i64::try_from(n).unwrap_or(0));
            assert!(inserts <= 6 * n * log, "n = 2^{log}: inserts {inserts}");
            assert!(
                lookups <= n * (log + 1) * (log + 1),
                "n = 2^{log}: lookups {lookups}"
            );
        }
        // Doubling the keys about doubles the work.
        let (insert_small, lookup_small) = insert_and_lookup(1 << 14);
        let (insert_large, lookup_large) = insert_and_lookup(1 << 15);
        assert!(
            insert_large <= insert_small * 5 / 2,
            "{insert_small} -> {insert_large}"
        );
        assert!(
            lookup_large <= lookup_small * 5 / 2,
            "{lookup_small} -> {lookup_large}"
        );
    }

    #[test]
    fn run_lengths_strictly_decrease_and_cover_every_entry() {
        let mut map = Mapping::new();
        for i in 0..1_000_i64 {
            map.insert(Value::from((i * 389) % 1_000), Value::Null);
            let runs = run_lengths(&map);
            assert!(
                runs.windows(2).all(|pair| pair.first() > pair.get(1)),
                "{runs:?}"
            );
            if map.len() > INDEX_MIN + 1 {
                assert_eq!(runs.iter().sum::<usize>(), map.len());
                assert!(runs.len() <= map.len().ilog2() as usize + 1);
            }
        }
        assert!(run_lengths(&map).len() > 1);
    }

    #[test]
    fn a_clone_builds_its_own_index() {
        let mut map: Mapping = (0..100_i64)
            .map(|i| (Value::from(i), Value::from(i)))
            .collect();
        assert!(!run_lengths(&map).is_empty());
        let mut clone = map.clone();
        assert!(run_lengths(&clone).is_empty());
        assert_eq!(clone, map);
        assert_eq!(clone.get(&Value::from(57_i64)), Some(&Value::from(57_i64)));
        assert_eq!(run_lengths(&clone), [100]);
        clone.insert(Value::from(100_i64), Value::Null);
        map.insert(Value::from(-1_i64), Value::Null);
        assert!(clone.contains_key(&Value::from(100_i64)));
        assert!(!clone.contains_key(&Value::from(-1_i64)));
        assert!(map.contains_key(&Value::from(-1_i64)));
        assert!(!map.contains_key(&Value::from(100_i64)));
    }

    #[test]
    fn mixed_inserts_and_lookups_match_a_model() {
        // Fixed-seed linear congruential generator over a small key space,
        // so that inserts replace, removes hit and lookups miss.
        let mut state: u64 = 0x5eed_1234_abcd_0001;
        let mut next = move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            state >> 33
        };
        let mut map = Mapping::new();
        let mut model: Vec<(i64, i64)> = Vec::new();
        for step in 0..20_000_i64 {
            let key = i64::try_from(next() % 3_000).unwrap_or(0);
            let op = next() % 16;
            let value = Value::from(key);
            if op < 10 {
                let replaced = map.insert(value, Value::from(step));
                let slot = model.iter_mut().find(|entry| entry.0 == key);
                let expected = slot.as_ref().map(|entry| Value::from(entry.1));
                assert_eq!(replaced, expected, "step {step}");
                match slot {
                    Some(entry) => entry.1 = step,
                    None => model.push((key, step)),
                }
            } else if op < 11 {
                let removed = map.remove(&value);
                let at = model.iter().position(|entry| entry.0 == key);
                let expected = at.map(|at| Value::from(model.remove(at).1));
                assert_eq!(removed, expected, "step {step}");
            } else {
                let expected = model
                    .iter()
                    .find(|entry| entry.0 == key)
                    .map(|entry| Value::from(entry.1));
                assert_eq!(map.get(&value).cloned(), expected, "step {step}");
            }
        }
        let keys: Vec<Value> = map.keys().cloned().collect();
        let expected: Vec<Value> = model.iter().map(|entry| Value::from(entry.0)).collect();
        assert_eq!(keys, expected);
        let mut sorted: Vec<i64> = model.iter().map(|entry| entry.0).collect();
        sorted.sort_unstable();
        let in_order: Vec<i64> = map
            .sorted_entries()
            .filter_map(|entry| entry.0.as_number().and_then(Number::as_i64))
            .collect();
        assert_eq!(in_order, sorted);
    }

    #[test]
    fn get_str_matches_get_and_borrows() {
        let mut map = Mapping::new();
        map.insert(Value::Null, Value::from(0_i64));
        map.insert(Value::from(1_i64), Value::from(1_i64));
        map.insert(Value::from("1"), Value::from(2_i64));
        map.insert(Value::Sequence(Vec::new()), Value::from(3_i64));
        for i in 0..40_i64 {
            map.insert(Value::from(format!("k{i}")), Value::from(i));
        }
        for key in ["1", "k0", "k39", "k40", ""] {
            assert_eq!(map.get_str(key), map.get(&Value::from(key)), "{key}");
        }
        for candidate in map.keys() {
            let expected = candidate.cmp(&Value::from("k1"));
            assert_eq!(order_against_str(candidate, "k1"), expected);
        }
    }

    #[test]
    fn comparing_reuses_the_index() {
        // Up to 16 entries no lookup builds an index, so the first comparison
        // builds one over every entry.
        let a: Mapping = (0..16_i64).map(|i| (Value::from(i), Value::Null)).collect();
        let b: Mapping = (0..16_i64)
            .rev()
            .map(|i| (Value::from(i), Value::Null))
            .collect();
        assert_eq!(a.cmp(&b), Ordering::Equal);
        // Both indexes now cover every entry: a second comparison sorts and
        // merges nothing and compares only the entries.
        COMPARISONS.with(|count| count.set(0));
        assert_eq!(a.cmp(&b), Ordering::Equal);
        assert_eq!(comparisons(), 0);
    }

    #[test]
    fn insert_if_absent_keeps_the_present_value() {
        let mut map = Mapping::new();
        assert!(map.insert_if_absent(Value::from("a"), Value::from(1_i64)));
        assert!(!map.insert_if_absent(Value::from("a"), Value::from(2_i64)));
        assert_eq!(map.get_str("a"), Some(&Value::from(1_i64)));
        assert_eq!(map.len(), 1);
    }

    #[test]
    fn sorted_order_across_several_runs() {
        // An index exists, then a few inserts leave several runs: the order
        // still covers every entry.
        let mut map: Mapping = (0..40_i64)
            .map(|i| (Value::from(i * 2), Value::Null))
            .collect();
        assert!(map.get(&Value::from(0_i64)).is_some());
        for i in 0..5_i64 {
            map.insert(Value::from(i * 2 + 1), Value::Null);
        }
        assert!(run_lengths(&map).len() > 1);
        let keys: Vec<i64> = map
            .sorted_entries()
            .filter_map(|entry| entry.0.as_number().and_then(Number::as_i64))
            .collect();
        let mut expected: Vec<i64> = (0..40)
            .map(|i| i * 2)
            .chain((0..5).map(|i| i * 2 + 1))
            .collect();
        expected.sort_unstable();
        assert_eq!(keys, expected);
    }

    use crate::yaml::value::Number;
}
