//! The typed (serde) layer, behind the `yaml-serde` feature.
//!
//! Private module: every public item is re-exported at the crate root by
//! `lib.rs` through `crate::yaml::serde::`. Inside this module the extern crate is
//! always written `::serde::`, because the module name shadows it.
//!
//! The contract is `docs/spec-serde.md`.

pub(crate) mod access;
pub(crate) mod de;
pub(crate) mod de_enum;
pub(crate) mod entry;
pub(crate) mod error;
pub(crate) mod from_tree;
pub(crate) mod from_value;
pub(crate) mod marker;
pub(crate) mod ser;
pub(crate) mod source;
pub(crate) mod to_string;
pub(crate) mod value_impls;
