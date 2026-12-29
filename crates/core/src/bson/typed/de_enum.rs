//! Enum access over the value tree.

use serde::Deserializer;
use serde::de::value::BorrowedStrDeserializer;
use serde::de::{DeserializeSeed, EnumAccess, VariantAccess, Visitor};

use super::budget::Budget;
use super::de::{TreeDe, account, read_child};
use crate::bson::{BsonDocument, BsonError, BsonValue};

/// Drives `visitor` over an enum encoded as a String (unit variant) or a
/// one-entry Document (newtype, tuple and struct variants).
///
/// # Errors
///
/// `InvalidLength` for a document without exactly one entry, `TypeMismatch`
/// for any other value.
pub(crate) fn visit_enum<'de, V: Visitor<'de>>(
    value: &'de BsonValue,
    budget: &mut Budget,
    visitor: V,
) -> Result<V::Value, BsonError> {
    match value {
        BsonValue::String(name) => visitor.visit_enum(TreeEnum {
            name,
            payload: None,
            budget,
        }),
        BsonValue::Document(doc) => visit_document_enum(doc, budget, visitor),
        _ => Err(BsonError::TypeMismatch),
    }
}

/// Drives `visitor` over the one-entry document form of an enum, nested or
/// at the root of `from_document`.
///
/// The steps follow the borrowing path in its order, so both paths report
/// the same first error: the wrapper is entered as a container level, the
/// first entry is counted as an element (none is `InvalidLength`), the
/// visitor reads the variant name and the payload, and only then are further
/// entries counted (with their subtrees) and reported as `InvalidLength`.
///
/// # Errors
///
/// `InvalidLength` for a document without exactly one entry, the budget
/// errors, and the errors of the visitor (`UnknownVariant` for an unknown
/// name, `TypeMismatch` for a payload of the wrong kind).
pub(crate) fn visit_document_enum<'de, V: Visitor<'de>>(
    doc: &'de BsonDocument,
    budget: &mut Budget,
    visitor: V,
) -> Result<V::Value, BsonError> {
    budget.enter()?;
    let result = enum_entries(doc, budget, visitor);
    budget.leave();
    if result.is_err() {
        budget.taint();
    }
    result
}

fn enum_entries<'de, V: Visitor<'de>>(
    doc: &'de BsonDocument,
    budget: &mut Budget,
    visitor: V,
) -> Result<V::Value, BsonError> {
    let mut entries = doc.iter();
    let (name, payload) = entries.next().ok_or(BsonError::InvalidLength)?;
    budget.element()?;
    // A visitor that never reads the payload leaves it to be counted here,
    // as the borrowing path skips it.
    let value = read_child(payload, budget, |budget| {
        visitor.visit_enum(TreeEnum {
            name,
            payload: Some(payload),
            budget,
        })
    })?;
    let mut extra = false;
    for (_, rest) in entries {
        extra = true;
        budget.element()?;
        account(rest, budget)?;
    }
    if extra {
        Err(BsonError::InvalidLength)
    } else {
        Ok(value)
    }
}

/// Enum access: the variant name and its optional payload.
struct TreeEnum<'a, 'de> {
    name: &'de str,
    payload: Option<&'de BsonValue>,
    budget: &'a mut Budget,
}

impl<'a, 'de> EnumAccess<'de> for TreeEnum<'a, 'de> {
    type Error = BsonError;
    type Variant = TreeVariant<'a, 'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), BsonError> {
        let name = seed
            .deserialize(BorrowedStrDeserializer::<BsonError>::new(self.name))
            .inspect_err(|_| self.budget.taint())?;
        Ok((
            name,
            TreeVariant {
                payload: self.payload,
                budget: self.budget,
            },
        ))
    }
}

/// Variant access over the payload of one enum value.
struct TreeVariant<'a, 'de> {
    payload: Option<&'de BsonValue>,
    budget: &'a mut Budget,
}

impl<'de> VariantAccess<'de> for TreeVariant<'_, 'de> {
    type Error = BsonError;

    fn unit_variant(self) -> Result<(), BsonError> {
        match self.payload {
            None => Ok(()),
            Some(_) => {
                self.budget.taint();
                Err(BsonError::TypeMismatch)
            }
        }
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, BsonError> {
        match self.payload {
            Some(value) => read_child(value, self.budget, |budget| {
                seed.deserialize(TreeDe::new(value, budget))
            }),
            None => Err(BsonError::TypeMismatch),
        }
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, BsonError> {
        match self.payload {
            Some(value) => read_child(value, self.budget, |budget| {
                TreeDe::new(value, budget).deserialize_tuple(len, visitor)
            }),
            None => Err(BsonError::TypeMismatch),
        }
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        match self.payload {
            Some(value) => read_child(value, self.budget, |budget| {
                TreeDe::new(value, budget).deserialize_struct("", fields, visitor)
            }),
            None => Err(BsonError::TypeMismatch),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::fmt;

    use serde::de::{EnumAccess, VariantAccess};

    use super::*;
    use crate::bson::{BsonDocument, Limits};

    /// Reads the variant name, then applies `unit_variant`.
    struct UnitProbe;

    impl<'de> Visitor<'de> for UnitProbe {
        type Value = String;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("enum")
        }

        fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<String, A::Error> {
            let (name, variant) = data.variant::<String>()?;
            variant.unit_variant()?;
            Ok(name)
        }
    }

    /// Reads the variant name, then requires a payload via `tuple_variant`.
    struct TupleProbe;

    impl<'de> Visitor<'de> for TupleProbe {
        type Value = String;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("enum")
        }

        fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<String, A::Error> {
            let (name, variant) = data.variant::<String>()?;
            struct Any;
            impl<'de> Visitor<'de> for Any {
                type Value = ();
                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("any")
                }
            }
            variant.tuple_variant(0, Any)?;
            Ok(name)
        }
    }

    /// Reads the variant name, then a unit payload via `newtype_variant`.
    struct NewtypeUnitProbe;

    impl<'de> Visitor<'de> for NewtypeUnitProbe {
        type Value = String;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("enum")
        }

        fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<String, A::Error> {
            let (name, variant) = data.variant::<String>()?;
            variant.newtype_variant::<()>()?;
            Ok(name)
        }
    }

    fn one_key(name: &str, payload: BsonValue) -> BsonValue {
        BsonValue::Document(BsonDocument::new().with_field(name, payload).unwrap())
    }

    fn run<V: for<'de> Visitor<'de, Value = String>>(
        value: &BsonValue,
        probe: V,
    ) -> Result<String, BsonError> {
        let mut budget = Budget::new(&Limits::default());
        visit_enum(value, &mut budget, probe)
    }

    #[test]
    fn string_is_a_unit_variant() {
        let value = BsonValue::String("Unit".to_owned());
        assert_eq!(run(&value, UnitProbe), Ok("Unit".to_owned()));
    }

    #[test]
    fn unit_variant_with_payload_is_rejected() {
        let value = one_key("Unit", BsonValue::Null);
        assert_eq!(run(&value, UnitProbe), Err(BsonError::TypeMismatch));
    }

    #[test]
    fn non_unit_variant_without_payload_is_rejected() {
        let value = BsonValue::String("Tuple".to_owned());
        assert_eq!(run(&value, TupleProbe), Err(BsonError::TypeMismatch));
    }

    #[test]
    fn document_needs_exactly_one_entry() {
        let empty = BsonValue::Document(BsonDocument::new());
        assert_eq!(run(&empty, UnitProbe), Err(BsonError::InvalidLength));
        let two = BsonValue::Document(
            BsonDocument::new()
                .with_field("A", BsonValue::Null)
                .unwrap()
                .with_field("B", BsonValue::Null)
                .unwrap(),
        );
        // The payload is read first, as on the borrowing path: a readable
        // payload leaves the extra entry to be reported, a payload error wins.
        assert_eq!(run(&two, NewtypeUnitProbe), Err(BsonError::InvalidLength));
        assert_eq!(run(&two, UnitProbe), Err(BsonError::TypeMismatch));
    }

    #[test]
    fn other_values_are_a_type_mismatch() {
        for value in [
            BsonValue::Null,
            BsonValue::Int(1),
            BsonValue::Array(Vec::new()),
        ] {
            assert_eq!(run(&value, UnitProbe), Err(BsonError::TypeMismatch));
        }
    }

    #[test]
    fn wrapper_document_counts_against_depth_and_elements() {
        let value = one_key("Unit", BsonValue::Null);
        let depth = Limits {
            max_depth: 1,
            ..Limits::default()
        };
        // Level 1 is allowed: the wrapper fits and the probe succeeds.
        let mut budget = Budget::new(&depth);
        assert_eq!(
            visit_enum(&value, &mut budget, NewtypeUnitProbe),
            Ok("Unit".to_owned())
        );
        // The level is left again afterwards, on success and on error.
        assert_eq!(budget.enter(), Ok(()));
        let mut budget = Budget::new(&depth);
        assert_eq!(
            visit_enum(&value, &mut budget, TupleProbe),
            Err(BsonError::TypeMismatch)
        );
        assert_eq!(budget.enter(), Ok(()));
        // At max_depth 0 the wrapper itself is too deep.
        let mut budget = Budget::new(&Limits {
            max_depth: 0,
            ..Limits::default()
        });
        assert_eq!(
            visit_enum(&value, &mut budget, NewtypeUnitProbe),
            Err(BsonError::DepthExceeded { offset: None })
        );
        // A nested wrapper tree is bounded by max_depth.
        let nested = one_key("A", one_key("B", BsonValue::Null));
        let mut budget = Budget::new(&Limits {
            max_depth: 0,
            ..Limits::default()
        });
        assert_eq!(
            visit_enum(&nested, &mut budget, UnitProbe),
            Err(BsonError::DepthExceeded { offset: None })
        );
        let mut budget = Budget::new(&Limits {
            max_elements: 0,
            ..Limits::default()
        });
        assert_eq!(
            visit_enum(&value, &mut budget, UnitProbe),
            Err(BsonError::SizeExceeded { offset: None })
        );
        // The failed element count still leaves the level.
        assert_eq!(budget.enter(), Ok(()));
    }

    #[test]
    fn payload_reaches_the_tree_deserializer() {
        // The payload is handed to `TreeDe`, whose strict hint table rejects
        // an Int where a tuple (an Array) is expected.
        let value = one_key("Tuple", BsonValue::Int(1));
        assert_eq!(run(&value, TupleProbe), Err(BsonError::TypeMismatch));
        let value = one_key("Newtype", BsonValue::Null);
        assert_eq!(run(&value, NewtypeUnitProbe), Ok("Newtype".to_owned()));
    }
}
