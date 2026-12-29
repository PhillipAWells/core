//! The typed (serde) layer: serialization to and from the value model.
//!
//! Compiled only with the `bson-serde` feature. The public items of this module
//! tree are exported from `pawells_core::bson`; everything else is crate-private.

pub(crate) mod budget;
pub(crate) mod datetime;
pub(crate) mod de;
pub(crate) mod de_enum;
pub(crate) mod error;
pub(crate) mod hint;
pub(crate) mod key;
pub(crate) mod marker;
pub(crate) mod ser;
pub(crate) mod slice;
pub(crate) mod value_impls;

#[cfg(test)]
mod coverage;
