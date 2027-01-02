//! Parse options.

use crate::yaml::limits::Limits;

/// What the composer does when a mapping repeats a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum DuplicateKeys {
    /// A repeated key is a semantic error (YAML 1.2 requires unique keys).
    #[default]
    Error,
    /// The first position is kept and the last value wins.
    LastWins,
}

/// Options for parsing and composing.
///
/// The defaults are the strict ones: default [`Limits`], duplicate keys are an
/// error and the `<<` merge key is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Options {
    limits: Limits,
    duplicate_keys: DuplicateKeys,
    merge_keys: bool,
}

impl Options {
    /// Creates the default options.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            limits: Limits::new(),
            duplicate_keys: DuplicateKeys::Error,
            merge_keys: true,
        }
    }

    /// Returns the options with the given resource limits.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Returns the options with the given duplicate-key policy.
    #[must_use]
    pub const fn with_duplicate_keys(mut self, policy: DuplicateKeys) -> Self {
        self.duplicate_keys = policy;
        self
    }

    /// Returns the options with merge keys (`<<`) applied (`true`) or treated
    /// as ordinary keys (`false`).
    #[must_use]
    pub const fn with_merge_keys(mut self, enabled: bool) -> Self {
        self.merge_keys = enabled;
        self
    }

    /// Returns the resource limits.
    #[must_use]
    pub const fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Returns the duplicate-key policy.
    #[must_use]
    pub const fn duplicate_keys(&self) -> DuplicateKeys {
        self.duplicate_keys
    }

    /// Returns whether merge keys are applied.
    #[must_use]
    pub const fn merge_keys(&self) -> bool {
        self.merge_keys
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::new()
    }
}
