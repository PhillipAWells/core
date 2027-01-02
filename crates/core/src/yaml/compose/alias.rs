//! Composer: anchors, aliases and the expansion budget.
//!
//! `Anchors` maps the anchor names of one document to node ids, in document
//! order (a later anchor of the same name shadows an earlier one). `Budget`
//! counts the nodes and the copied scalar and tag bytes the composed
//! documents would have, alias expansions included, so an expansion is
//! rejected before any copying happens. One budget serves one document or, for
//! the stream entry points, every document of a stream. The rules are in
//! `docs/spec-compose.md`.

use std::collections::BTreeMap;

use crate::yaml::error::LimitKind;
use crate::yaml::limits::Limits;

/// The anchors defined so far in one document.
///
/// `Debug` shows the count only, never the names.
#[derive(Default)]
pub(super) struct Anchors {
    names: BTreeMap<String, usize>,
}

impl std::fmt::Debug for Anchors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Anchors")
            .field("count", &self.names.len())
            .finish()
    }
}

impl Anchors {
    /// Records `name` for node `id`, replacing an earlier anchor of that name.
    pub(super) fn define(&mut self, name: &str, id: usize) {
        self.names.insert(name.to_owned(), id);
    }

    /// Returns the node the latest anchor `name` is on.
    pub(super) fn lookup(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }
}

/// The node and byte budget of one document, or of every document of a
/// stream when the caller passes the same budget to each build.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Budget {
    produced: usize,
    copied_bytes: usize,
    max_nodes: usize,
    max_bytes: usize,
}

impl Budget {
    /// A budget of `max_nodes` composed nodes and `max_bytes` scalar bytes
    /// copied by alias expansion.
    pub(crate) const fn new(max_nodes: usize, max_bytes: usize) -> Self {
        Self {
            produced: 0,
            copied_bytes: 0,
            max_nodes,
            max_bytes,
        }
    }

    /// A fresh budget of `max_nodes` nodes and `max_bytes` copied bytes.
    pub(crate) const fn for_limits(limits: &Limits) -> Self {
        Self::new(limits.max_nodes(), limits.max_bytes())
    }

    /// Counts one node.
    ///
    /// # Errors
    ///
    /// `Nodes` when the document would have more than `max_nodes` nodes.
    pub(crate) fn node(&mut self) -> Result<(), LimitKind> {
        self.expand(1, 0)
    }

    /// Counts the expansion of an alias whose target has `nodes` nodes and
    /// `bytes` scalar and tag bytes.
    ///
    /// # Errors
    ///
    /// `Nodes` when the document would have more than `max_nodes` nodes,
    /// `ScalarBytes` when the copies would hold more than `max_bytes` bytes.
    pub(crate) fn expand(&mut self, nodes: usize, bytes: usize) -> Result<(), LimitKind> {
        let produced = self.produced.saturating_add(nodes);
        if produced > self.max_nodes {
            return Err(LimitKind::Nodes);
        }
        let copied = self.copied_bytes.saturating_add(bytes);
        if copied > self.max_bytes {
            return Err(LimitKind::ScalarBytes);
        }
        self.produced = produced;
        self.copied_bytes = copied;
        Ok(())
    }

    /// The number of nodes counted so far.
    pub(crate) const fn produced(&self) -> usize {
        self.produced
    }
}

#[cfg(test)]
mod tests {
    use super::Anchors;

    #[test]
    fn debug_omits_names() {
        let mut anchors = Anchors::default();
        anchors.define("SENTINEL_ANCHOR", 1);
        let shown = format!("{anchors:?}");
        assert!(!shown.contains("SENTINEL"), "{shown}");
    }
}
