//! Error type for `pawells_common::secrets`.

use thiserror::Error;

/// The error returned by pattern registration and by `SecretScanner::check_options`.
///
/// Scanning, policy evaluation and redaction never fail.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum SecretsError {
    /// A pattern was registered with an id that is already in the registry (built-in or custom).
    #[error("Pattern id \"{pattern_id}\" is already registered.")]
    DuplicatePatternId {
        /// The id that collided.
        pattern_id: String,
    },
    /// [`ScanOptions`](crate::secrets::ScanOptions) carry confidence overrides for ids that name no
    /// pattern. Only the count is reported, never an id.
    #[error("{count} confidence override(s) name no known pattern.")]
    UnknownConfidenceOverride {
        /// How many overrides name no pattern of the checked registry or the options' additions.
        count: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn duplicate(id: &str) -> SecretsError {
        SecretsError::DuplicatePatternId {
            pattern_id: id.to_owned(),
        }
    }

    #[test]
    fn message_names_the_pattern_id() {
        assert_eq!(
            duplicate("aws-access-key-id").to_string(),
            "Pattern id \"aws-access-key-id\" is already registered."
        );
        assert_eq!(
            duplicate("stripe-secret-key").to_string(),
            "Pattern id \"stripe-secret-key\" is already registered."
        );
    }

    #[test]
    fn unknown_override_message_has_only_a_count() {
        let error = SecretsError::UnknownConfidenceOverride { count: 2 };
        assert_eq!(
            error.to_string(),
            "2 confidence override(s) name no known pattern."
        );
    }

    #[test]
    fn is_a_std_error() {
        fn assert_error<E: std::error::Error + Send + Sync + 'static>(_: &E) {}
        assert_error(&duplicate("x"));
    }
}
