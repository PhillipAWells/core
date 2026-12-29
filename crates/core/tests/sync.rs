#![cfg(feature = "sync")]
// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use pawells_core::sync::{lock, read, write};
use std::sync::{Arc, Mutex, RwLock};

#[test]
fn lock_recovers_after_a_panicking_holder() {
    let m = Arc::new(Mutex::new(vec![1]));
    let p = Arc::clone(&m);
    let _ = std::thread::spawn(move || {
        let _g = p.lock().unwrap();
        panic!("poison");
    })
    .join();
    assert!(m.is_poisoned());
    lock(&m).push(2);
    assert_eq!(*lock(&m), vec![1, 2]);
}

#[test]
fn read_and_write_recover_after_a_panicking_writer() {
    let l = Arc::new(RwLock::new(String::from("a")));
    let p = Arc::clone(&l);
    let _ = std::thread::spawn(move || {
        let _g = p.write().unwrap();
        panic!("poison");
    })
    .join();
    assert!(l.is_poisoned());
    assert_eq!(*read(&l), "a");
    write(&l).push('b');
    assert_eq!(*read(&l), "ab");
}

#[test]
fn healthy_locks_behave_normally() {
    let m = Mutex::new(1);
    *lock(&m) += 1;
    assert_eq!(*lock(&m), 2);
    let l = RwLock::new(1);
    let (a, b) = (read(&l), read(&l));
    assert_eq!((*a, *b), (1, 1));
}
