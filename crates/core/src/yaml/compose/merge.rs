//! Composer: the entries of a mapping, with duplicate keys and merge keys
//! (`<<`).
//!
//! [`resolve`] is the only statement of these rules. The projection to
//! `Value` and the typed layer both call it, each with its own [`Host`]: the
//! host owns the mapping under construction and defines key identity, and
//! what an entry carries is its [`Host::Node`]. The rules are in
//! `docs/spec-merge.md` and R207 of `docs/spec-compose.md`.

use crate::yaml::error::{SemanticKind, YamlError};
use crate::yaml::options::DuplicateKeys;
use crate::yaml::span::Span;
use crate::yaml::value::{Mapping, Value};

use super::node::{Env, Tree};

/// One level of a merge source, as far as the merge rules look into it.
pub(crate) enum Shape<M, N> {
    /// A mapping.
    Mapping(M),
    /// A sequence: its items.
    Sequence(Vec<N>),
    /// Anything else, including a tagged value.
    Other,
}

/// A mapping under construction.
pub(crate) trait Host {
    /// What a key or a value is carried as.
    type Node;
    /// A mapping found in a merge source.
    type Map;
    /// The entries of a [`Host::Map`], in their order.
    type Entries: IntoIterator<Item = (Self::Node, Self::Node)>;
    /// The error of the host.
    type Error: From<YamlError>;

    /// Sets an explicit entry and returns whether its key was already
    /// present. A present key keeps its position and takes the new value.
    ///
    /// # Errors
    ///
    /// Whatever the host rejects the key with.
    fn set(&mut self, key: Self::Node, value: Self::Node) -> Result<bool, Self::Error>;

    /// Appends a merged entry unless its key is already present.
    ///
    /// # Errors
    ///
    /// When the host cannot tell the identity of the key.
    fn add_missing(&mut self, key: Self::Node, value: Self::Node) -> Result<(), Self::Error>;

    /// The shape of a merge source or of one item of a source sequence.
    fn shape(&self, node: Self::Node) -> Shape<Self::Map, Self::Node>;

    /// The entries of a mapping that [`Host::shape`] returned.
    ///
    /// # Errors
    ///
    /// When the host no longer has the mapping.
    fn entries(&self, map: Self::Map) -> Result<Self::Entries, Self::Error>;
}

/// Puts the entries of one mapping node of `tree` into `host`.
///
/// `children` are the tree ids of the node's keys and values, alternating, and
/// `nodes` is what the host carries for each of them, in the same order.
///
/// The explicit entries go in first, in source order, under the
/// [`DuplicateKeys`] policy of the options. The values of the merge keys are
/// the merge sources. A source is a mapping or a sequence of mappings, and
/// every source is checked before any is applied, so an error does not depend
/// on earlier ones having been applied. The sources are then applied in source
/// order and add only keys that are missing: an explicit entry wins over a
/// merged one and an earlier source over a later one. A source that is itself
/// the result of a merge arrives with its merged entries in place, which gives
/// nested merges. The alias expansion that produced a source has already been
/// charged against the node budget, so the merge adds no nodes.
///
/// # Errors
///
/// The errors of the host; `Semantic(DuplicateKey)` at a repeated key under
/// `DuplicateKeys::Error`; `Semantic(BadMerge)` at the key of the first source
/// that is neither a mapping nor a sequence of mappings (a scalar, null, a
/// tagged value, a nested sequence); an `Internal` syntax error for a corrupt
/// tree.
pub(crate) fn resolve<H: Host>(
    host: &mut H,
    tree: &Tree,
    env: &Env<'_>,
    children: &[usize],
    nodes: impl IntoIterator<Item = H::Node>,
) -> Result<(), H::Error> {
    let policy = env.options.duplicate_keys();
    let mut sources: Vec<(H::Node, Span)> = Vec::new();
    let mut nodes = nodes.into_iter();
    for pair in children.chunks(2) {
        let (Some(key), Some(value)) = (nodes.next(), nodes.next()) else {
            return Err(env.internal().into());
        };
        let key_node = pair
            .first()
            .and_then(|&id| tree.nodes.get(id))
            .ok_or_else(|| env.internal())?;
        if key_node.merge_key {
            sources.push((value, key_node.span));
            continue;
        }
        if host.set(key, value)? && policy == DuplicateKeys::Error {
            return Err(env
                .semantic(SemanticKind::DuplicateKey, key_node.span)
                .into());
        }
    }

    let mut maps: Vec<H::Map> = Vec::new();
    for (source, at) in sources {
        let bad = || H::Error::from(env.semantic(SemanticKind::BadMerge, at));
        match host.shape(source) {
            Shape::Mapping(map) => maps.push(map),
            Shape::Sequence(items) => {
                for item in items {
                    let Shape::Mapping(map) = host.shape(item) else {
                        return Err(bad());
                    };
                    maps.push(map);
                }
            }
            Shape::Other => return Err(bad()),
        }
    }
    for map in maps {
        for (key, value) in host.entries(map)? {
            host.add_missing(key, value)?;
        }
    }
    Ok(())
}

/// The composer's host: entries are values and are moved, never copied.
impl Host for Mapping {
    type Node = Value;
    type Map = Mapping;
    type Entries = Mapping;
    type Error = YamlError;

    fn set(&mut self, key: Value, value: Value) -> Result<bool, YamlError> {
        Ok(self.insert(key, value).is_some())
    }

    fn add_missing(&mut self, key: Value, value: Value) -> Result<(), YamlError> {
        self.insert_if_absent(key, value);
        Ok(())
    }

    fn shape(&self, node: Value) -> Shape<Mapping, Value> {
        match node {
            Value::Mapping(map) => Shape::Mapping(map),
            Value::Sequence(items) => Shape::Sequence(items),
            _ => Shape::Other,
        }
    }

    fn entries(&self, map: Mapping) -> Result<Mapping, YamlError> {
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::compose::node::{Node, NodeData};
    use crate::yaml::error::SyntaxKind;
    use crate::yaml::options::Options;

    fn key(merge_key: bool) -> Node {
        Node {
            data: NodeData::Scalar {
                text: "k".to_owned(),
                value: None,
            },
            span: Span::new(0, 1),
            tag: None,
            wrap: false,
            merge_key,
            size: 1,
            height: 0,
            bytes: 1,
        }
    }

    fn run(nodes: Vec<Node>, children: &[usize], values: Vec<Value>) -> Result<Mapping, YamlError> {
        let options = Options::new();
        let tree = Tree {
            nodes,
            root: 0,
            produced: 0,
        };
        let env = Env {
            text: "k: v\n",
            options: &options,
            produced: 0,
        };
        let mut map = Mapping::new();
        resolve(&mut map, &tree, &env, children, values).map(|()| map)
    }

    fn kind_of(result: Result<Mapping, YamlError>) -> Option<String> {
        match result {
            Err(YamlError::Syntax { kind, .. }) => Some(format!("syntax {kind:?}")),
            Err(YamlError::Semantic { kind, .. }) => Some(format!("semantic {kind:?}")),
            _ => None,
        }
    }

    #[test]
    fn a_corrupt_child_list_is_an_internal_error() {
        let internal = Some(format!("syntax {:?}", SyntaxKind::Internal));
        type Case = (&'static str, Vec<Node>, Vec<usize>, Vec<Value>);
        let cases: Vec<Case> = vec![
            (
                "odd child list",
                vec![key(false)],
                vec![0],
                vec![Value::from("k")],
            ),
            (
                "fewer values than children",
                vec![key(false)],
                vec![0, 0],
                vec![Value::from("k")],
            ),
            (
                "key id missing from the tree",
                vec![key(false)],
                vec![4, 0],
                vec![Value::from("k"), Value::Null],
            ),
        ];
        for (name, nodes, children, values) in cases {
            assert_eq!(kind_of(run(nodes, &children, values)), internal, "{name}");
        }
    }

    #[test]
    fn a_merge_source_that_is_not_a_mapping_is_bad_merge() {
        let bad = Some(format!("semantic {:?}", SemanticKind::BadMerge));
        for source in [
            Value::Null,
            Value::from("text"),
            Value::Sequence(vec![Value::from(1_i64)]),
            Value::Sequence(vec![Value::Sequence(Vec::new())]),
        ] {
            let result = run(vec![key(true)], &[0, 0], vec![Value::from("<<"), source]);
            assert_eq!(kind_of(result), bad);
        }
    }

    #[test]
    fn merged_keys_never_replace_explicit_ones() {
        let source: Mapping = [
            (Value::from("a"), Value::from(1_i64)),
            (Value::from("b"), Value::from(2_i64)),
        ]
        .into_iter()
        .collect();
        let nodes = vec![key(true), key(false)];
        let values = vec![
            Value::from("<<"),
            Value::Mapping(source),
            Value::from("a"),
            Value::from(9_i64),
        ];
        let map = run(nodes, &[0, 0, 1, 1], values).expect("merges");
        assert_eq!(map.get_str("a"), Some(&Value::from(9_i64)));
        assert_eq!(map.get_str("b"), Some(&Value::from(2_i64)));
    }
}
