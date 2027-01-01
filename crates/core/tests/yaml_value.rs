//! Value model tests. Failures report the case name only; no value is printed.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::cmp::Ordering;

use pawells_core::yaml::{Mapping, Number, Path, Segment, Tag, Tagged, Value};

const SECRET: &str = "S3CR3T-sentinel";

fn text(s: &str) -> Value {
    Value::from(s)
}

fn int(n: i64) -> Value {
    Value::from(n)
}

fn check(case: &str, ok: bool) {
    assert!(ok, "case failed: {case}");
}

fn secret_values() -> Vec<Value> {
    let mut map = Mapping::new();
    map.insert(text(SECRET), text(SECRET));
    vec![
        text(SECRET),
        Value::Sequence(vec![text(SECRET)]),
        Value::Mapping(map.clone()),
        Value::Tagged(Box::new(Tagged::new(Tag::new(SECRET), Value::Mapping(map)))),
        Value::Bool(true),
        Value::from(1_234_567_i64),
        Value::from(9_876_543.5_f64),
    ]
}

#[test]
fn debug_never_shows_content() {
    let mut rendered = Vec::new();
    for value in secret_values() {
        rendered.push(format!("{value:?}"));
        rendered.push(format!("{value:#?}"));
        if let Value::Mapping(map) = &value {
            rendered.push(format!("{map:?}"));
            rendered.push(format!("{map:#?}"));
        }
        if let Value::Tagged(tagged) = &value {
            rendered.push(format!("{tagged:?}"));
            rendered.push(format!("{:#?}", tagged.tag()));
        }
        if let Value::Number(number) = &value {
            rendered.push(format!("{number:?}"));
        }
    }
    let path = Path::root().key(SECRET).index(7);
    rendered.push(format!("{path:?}"));
    rendered.push(format!("{:?}", path.segments()));
    rendered.push(format!("{:?}", Segment::Key(SECRET.to_owned())));
    for line in &rendered {
        check("debug secret", !line.contains(SECRET));
        check(
            "debug digits",
            !line.contains("1234567") && !line.contains("9876543"),
        );
    }
    check(
        "debug string len",
        format!("{:?}", text("abcd")) == "String(<len 4>)",
    );
    check("debug null", format!("{:?}", Value::Null) == "Null");
    check(
        "debug bool",
        format!("{:?}", Value::Bool(false)) == "Bool(<redacted>)",
    );
}

#[test]
fn number_is_canonical() {
    check("u64 small", Number::from_u64(5) == Number::from_i64(5));
    check("u64 small as_i64", Number::from_u64(5).as_i64() == Some(5));
    check(
        "u64 max",
        Number::from_u64(u64::MAX).as_u64() == Some(u64::MAX),
    );
    check(
        "u64 max not i64",
        Number::from_u64(u64::MAX).as_i64().is_none(),
    );
    let edge = u64::try_from(i64::MAX).unwrap_or(0);
    check("i64 max", Number::from_u64(edge).as_i64() == Some(i64::MAX));
    check(
        "above i64 max",
        Number::from_u64(edge + 1).as_i64().is_none(),
    );
    check("negative as_u64", Number::from_i64(-1).as_u64().is_none());
    check("int vs float", Number::from_i64(1) != Number::from_f64(1.0));
    check(
        "float accessor",
        Number::from_f64(2.5).as_f64() == Some(2.5),
    );
    check("int not float", Number::from_i64(2).as_f64().is_none());
    check(
        "kinds",
        Number::from_i64(2).is_integer() && Number::from_f64(2.0).is_float(),
    );
}

#[test]
fn number_order_is_total() {
    let nan = Number::from_f64(f64::NAN);
    let same = nan;
    check("nan eq", nan == same);
    check("nan cmp", nan.cmp(&nan) == Ordering::Equal);
    check(
        "neg zero below zero",
        Number::from_f64(-0.0) < Number::from_f64(0.0),
    );
    check(
        "int below float",
        Number::from_i64(i64::MAX) < Number::from_f64(f64::NEG_INFINITY),
    );
    check(
        "int below uint",
        Number::from_i64(i64::MAX) < Number::from_u64(u64::MAX),
    );
    check(
        "uint below float",
        Number::from_u64(u64::MAX) < Number::from_f64(0.0),
    );
    check(
        "inf above",
        Number::from_f64(f64::INFINITY) > Number::from_f64(1e300),
    );
}

#[test]
fn value_order_and_equality() {
    check("variant order", Value::Null < Value::Bool(false));
    check("bool before number", Value::Bool(true) < int(0));
    check("number before string", int(9) < text(""));
    check(
        "seq equality",
        Value::Sequence(vec![int(1), int(2)]) != Value::Sequence(vec![int(2), int(1)]),
    );
    check("string vs number", text("1") != int(1));
    check("null vs empty", Value::Null != text(""));
}

#[test]
fn mapping_equality_ignores_order() {
    let a: Mapping = [(text("x"), int(1)), (text("y"), int(2))]
        .into_iter()
        .collect();
    let b: Mapping = [(text("y"), int(2)), (text("x"), int(1))]
        .into_iter()
        .collect();
    check("equal", a == b);
    check("cmp equal", a.cmp(&b) == Ordering::Equal);
    let c: Mapping = [(text("x"), int(1)), (text("y"), int(3))]
        .into_iter()
        .collect();
    check("unequal", a != c);
    check(
        "cmp unequal",
        a.cmp(&c) != Ordering::Equal && a.cmp(&c) == c.cmp(&a).reverse(),
    );
    let d: Mapping = [(text("x"), int(1))].into_iter().collect();
    check("different len", a != d);
}

#[test]
fn mapping_insert_get_and_order() {
    let mut map = Mapping::new();
    check("empty", map.is_empty());
    check("first insert", map.insert(text("b"), int(1)).is_none());
    check("second insert", map.insert(text("a"), int(2)).is_none());
    check("replace", map.insert(text("b"), int(3)) == Some(int(1)));
    check("len", map.len() == 2);
    check(
        "order",
        map.keys().collect::<Vec<_>>() == vec![&text("b"), &text("a")],
    );
    check(
        "values",
        map.values().collect::<Vec<_>>() == vec![&int(3), &int(2)],
    );
    check("get", map.get(&text("a")) == Some(&int(2)));
    check("get_str", map.get_str("b") == Some(&int(3)));
    check(
        "missing",
        map.get(&text("zz")).is_none() && !map.contains_key(&text("zz")),
    );
    if let Some(slot) = map.get_mut(&text("a")) {
        *slot = int(9);
    }
    check("get_mut", map.get_str("a") == Some(&int(9)));
    let pairs: Vec<(Value, Value)> = map.clone().into_iter().collect();
    check(
        "into_iter",
        pairs.len() == 2 && pairs.first().map(|p| &p.0) == Some(&text("b")),
    );
    let collected: Mapping = [(text("k"), int(1)), (text("k"), int(2))]
        .into_iter()
        .collect();
    check(
        "collect last wins",
        collected.len() == 1 && collected.get_str("k") == Some(&int(2)),
    );
}

#[test]
fn mapping_complex_keys() {
    let mut map = Mapping::new();
    let seq_key = Value::Sequence(vec![int(1), text("a")]);
    let map_key = Value::Mapping([(text("k"), int(1))].into_iter().collect());
    map.insert(seq_key.clone(), text("seq"));
    map.insert(map_key.clone(), text("map"));
    check("sequence key", map.get(&seq_key) == Some(&text("seq")));
    check("mapping key", map.get(&map_key) == Some(&text("map")));
    let reordered = Value::Mapping([(text("k"), int(1))].into_iter().collect());
    check(
        "equal mapping key",
        map.get(&reordered) == Some(&text("map")),
    );
    check(
        "other seq",
        map.get(&Value::Sequence(vec![int(1)])).is_none(),
    );
}

#[test]
fn mapping_nan_keys() {
    let mut map = Mapping::new();
    check(
        "nan insert",
        map.insert(Value::from(f64::NAN), int(1)).is_none(),
    );
    check(
        "nan replace",
        map.insert(Value::from(f64::NAN), int(2)) == Some(int(1)),
    );
    check("nan get", map.get(&Value::from(f64::NAN)) == Some(&int(2)));
    check("nan len", map.len() == 1);
    check("int key distinct", map.get(&int(0)).is_none());
}

#[test]
fn mapping_large_lookup() {
    let count: i64 = 100_000;
    let mut map = Mapping::with_capacity(100_000);
    // A fixed permutation: multiplication by a prime coprime to `count`.
    for i in 0..count {
        let key = (i * 7919) % count;
        check("large insert fresh", map.insert(int(key), int(i)).is_none());
        if i % 20_000 == 0 {
            // Force index builds and merges while inserting.
            check("large probe", map.get(&int(key)) == Some(&int(i)));
        }
    }
    check("large len", map.len() == 100_000);
    let mut all_found = true;
    for i in 0..count {
        let key = (i * 7919) % count;
        all_found &= map.get(&int(key)) == Some(&int(i));
    }
    check("large lookup", all_found);
    check(
        "large missing",
        map.get(&int(count)).is_none() && map.get(&int(-1)).is_none(),
    );
    check(
        "large replace",
        map.insert(int(5), text("x")).is_some() && map.len() == 100_000,
    );
    let mut clone = map.clone();
    check("clone lookup", clone.get(&int(5)) == Some(&text("x")));
    check(
        "clone insert",
        clone.insert(int(count), int(0)).is_none() && clone.get(&int(count)).is_some(),
    );
    check("original untouched", map.get(&int(count)).is_none());
}

#[test]
fn mapping_iteration_order_is_deterministic() {
    let build = || {
        let mut map = Mapping::new();
        for i in 0..200_i64 {
            map.insert(int((i * 37) % 211), int(i));
        }
        map
    };
    let first: Vec<Value> = build().keys().cloned().collect();
    let second: Vec<Value> = build().keys().cloned().collect();
    check("same order", first == second);
    let expected: Vec<Value> = (0..200_i64).map(|i| int((i * 37) % 211)).collect();
    check("insertion order", first == expected);
    let mut lookups = build();
    check("probe", lookups.get(&int(0)).is_some());
    lookups.insert(int(1000), int(0));
    let after: Vec<Value> = lookups.keys().cloned().collect();
    check(
        "order kept after index",
        after.get(..200) == Some(expected.as_slice()),
    );
}

#[test]
fn tagged_and_tag() {
    let tag = Tag::new("!reference");
    check("tag text", tag.as_str() == "!reference");
    let tagged = Tagged::new(tag.clone(), text("v"));
    check(
        "tagged accessors",
        tagged.tag() == &tag && tagged.value() == &text("v"),
    );
    let value = Value::from(tagged.clone());
    check("as_tagged", value.as_tagged() == Some(&tagged));
    let (t, v) = tagged.into_parts();
    check("into_parts", t == tag && v == text("v"));
    check(
        "tag in equality",
        Value::from(Tagged::new(Tag::new("!a"), Value::Null))
            != Value::from(Tagged::new(Tag::new("!b"), Value::Null)),
    );
}

#[test]
fn value_accessors() {
    check("null", Value::Null.is_null() && !int(0).is_null());
    check(
        "bool",
        Value::Bool(true).as_bool() == Some(true) && int(1).as_bool().is_none(),
    );
    check(
        "number",
        int(3).as_number().and_then(Number::as_i64) == Some(3),
    );
    check(
        "str",
        text("a").as_str() == Some("a") && int(1).as_str().is_none(),
    );
    check(
        "seq",
        Value::from(vec![int(1)]).as_sequence().map(<[Value]>::len) == Some(1),
    );
    check(
        "map",
        Value::from(Mapping::new()).as_mapping().map(Mapping::len) == Some(0),
    );
    check("from u64", Value::from(7_u64) == int(7));
    check("from string", Value::from(String::from("a")) == text("a"));
}

#[test]
fn path_builder() {
    let path = Path::root().key("jobs").index(2).key("script");
    check("len", path.len() == 3 && !path.is_empty());
    check(
        "segments",
        path.segments()
            == [
                Segment::Key("jobs".to_owned()),
                Segment::Index(2),
                Segment::Key("script".to_owned()),
            ],
    );
    check(
        "root",
        Path::root().is_empty() && Path::root() == Path::default(),
    );
    check("clone eq", path.clone() == path);
}

fn hash_of(value: &impl std::hash::Hash) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(value)
}

fn mapping_of(keys: &[i64]) -> Mapping {
    keys.iter().map(|&k| (int(k), int(k * 10))).collect()
}

#[test]
fn mapping_remove_keeps_order_and_lookup() {
    for size in [5_i64, 40] {
        let keys: Vec<i64> = (0..size).map(|i| (i * 7) % size).collect();
        let mut map = mapping_of(&keys);
        check(
            "remove present",
            map.remove(&int(keys[2])) == Some(int(keys[2] * 10)),
        );
        check("remove absent", map.remove(&int(keys[2])).is_none());
        check("remove missing", map.remove(&int(size)).is_none());
        let expected: Vec<i64> = keys.iter().copied().filter(|&k| k != keys[2]).collect();
        let order: Vec<i64> = map.keys().filter_map(|k| k.as_number()?.as_i64()).collect();
        check("remove order", order == expected);
        let all = expected
            .iter()
            .all(|&k| map.get(&int(k)) == Some(&int(k * 10)));
        check("remove lookup", all && map.len() == expected.len());
        check(
            "remove reinsert",
            map.insert(int(keys[2]), int(0)).is_none(),
        );
        check(
            "remove reinsert last",
            map.keys().last() == Some(&int(keys[2])),
        );
    }
}

#[test]
fn mapping_retain_and_mutable_iteration() {
    for size in [6_i64, 50] {
        let mut map = mapping_of(&(0..size).collect::<Vec<_>>());
        map.retain(|key, value| {
            *value = int(-1);
            key.as_number()
                .and_then(Number::as_i64)
                .is_some_and(|k| k % 3 == 0)
        });
        let kept: Vec<i64> = map.keys().filter_map(|k| k.as_number()?.as_i64()).collect();
        check(
            "retain order",
            kept == (0..size).filter(|k| k % 3 == 0).collect::<Vec<_>>(),
        );
        check("retain values", map.values().all(|v| *v == int(-1)));
        check(
            "retain lookup",
            map.get(&int(3)) == Some(&int(-1)) && map.get(&int(4)).is_none(),
        );

        for (key, value) in map.iter_mut() {
            *value = key.clone();
        }
        check("iter_mut", map.iter().all(|(k, v)| k == v));
        for value in map.values_mut() {
            *value = Value::Null;
        }
        check("values_mut", map.values().all(Value::is_null));
        for (_, value) in &mut map {
            *value = text("x");
        }
        let mut seen = 0;
        for (key, value) in &map {
            seen += 1;
            check(
                "into_iter ref",
                *value == text("x") && map.get(key).is_some(),
            );
        }
        check("into_iter count", seen == map.len());
    }
}

#[test]
fn mapping_order_ignores_insertion_order() {
    for size in [3_i64, 20, 70] {
        let forward = mapping_of(&(0..size).collect::<Vec<_>>());
        let backward = mapping_of(&(0..size).rev().collect::<Vec<_>>());
        let scrambled = mapping_of(&(0..size).map(|i| (i * 11) % size).collect::<Vec<_>>());
        check("order equal", forward.cmp(&backward) == Ordering::Equal);
        check(
            "order equal scrambled",
            scrambled.cmp(&forward) == Ordering::Equal,
        );
        let mut bigger = backward.clone();
        bigger.insert(int(size), int(0));
        check("order prefix", forward.cmp(&bigger) == Ordering::Less);
        let mut changed = scrambled.clone();
        changed.insert(int(0), int(1));
        check("order value", forward.cmp(&changed) == Ordering::Less);
        check("hash equal", hash_of(&forward) == hash_of(&scrambled));
        check(
            "hash value",
            hash_of(&Value::Mapping(forward)) == hash_of(&Value::Mapping(backward)),
        );
    }
}

#[test]
fn hash_agrees_with_equality() {
    let pairs = [
        (Value::from(Number::from_u64(5)), int(5)),
        (Value::from(f64::NAN), Value::from(f64::NAN)),
        (text("a"), text("a")),
        (
            Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), int(1)))),
            Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), int(1)))),
        ),
    ];
    for (a, b) in &pairs {
        check("hash eq pair", a == b && hash_of(a) == hash_of(b));
    }
    // Different values that a careless hash could merge stay apart.
    check(
        "int vs float",
        hash_of(&int(1)) != hash_of(&Value::from(1.0_f64)),
    );
    check(
        "zero signs",
        hash_of(&Value::from(0.0_f64)) != hash_of(&Value::from(-0.0_f64)),
    );
    #[allow(
        clippy::mutable_key_type,
        reason = "the lazy lookup index of Mapping takes no part in Hash or Eq"
    )]
    let set: std::collections::HashSet<Value> =
        [int(1), int(1), Value::from(f64::NAN), Value::from(f64::NAN)]
            .into_iter()
            .collect();
    check("hash set", set.len() == 2);
}
