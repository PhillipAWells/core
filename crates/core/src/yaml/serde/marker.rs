//! Names of the marker struct that carries a `Value::Tagged` through serde.

/// The struct name of the tagged-value marker.
pub(crate) const TAGGED_STRUCT: &str = "$pawells-yaml::Tagged";

/// The single field of the tagged-value marker; its value is the pair `(tag, value)`.
pub(crate) const TAGGED_FIELD: &str = "$pawells-yaml::tagged";
