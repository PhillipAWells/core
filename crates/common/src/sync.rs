//! Poison-tolerant lock helpers.
//!
//! A panic while a lock is held poisons it, and `std` then makes every later `lock`, `read` or
//! `write` return an error. These helpers recover the guard instead, so one panicked holder never
//! turns every later caller into a panic. They suit state that stays valid after a panic: counters,
//! caches and small state machines. Do not use them where a half-applied update would be unsound.
//!
//! The module has no dependencies and compiles on wasm32.
//!
//! # Examples
//!
//! ```
//! # // Skipped when `resilience` alone compiles this module privately.
//! # #[cfg(feature = "sync")]
//! # {
//! use std::sync::{Mutex, RwLock};
//! use pawells_common::sync::{lock, read, write};
//!
//! let counter = Mutex::new(1);
//! *lock(&counter) += 1;
//! assert_eq!(*lock(&counter), 2);
//!
//! let cache = RwLock::new(String::from("a"));
//! write(&cache).push('b');
//! assert_eq!(*read(&cache), "ab");
//! # }
//! ```

use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Locks `mutex`, recovering the guard when the mutex is poisoned.
///
/// # Examples
///
/// ```
/// # // Skipped when `resilience` alone compiles this module privately.
/// # #[cfg(feature = "sync")]
/// # {
/// use std::sync::Mutex;
/// use pawells_common::sync::lock;
///
/// let m = Mutex::new(5);
/// assert_eq!(*lock(&m), 5);
/// # }
/// ```
pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes a shared read guard on `rwlock`, recovering it when the lock is poisoned.
///
/// # Examples
///
/// ```
/// # // Skipped when `resilience` alone compiles this module privately.
/// # #[cfg(feature = "sync")]
/// # {
/// use std::sync::RwLock;
/// use pawells_common::sync::read;
///
/// let l = RwLock::new(7);
/// assert_eq!(*read(&l), 7);
/// # }
/// ```
pub fn read<T: ?Sized>(rwlock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    rwlock.read().unwrap_or_else(PoisonError::into_inner)
}

/// Takes an exclusive write guard on `rwlock`, recovering it when the lock is poisoned.
///
/// # Examples
///
/// ```
/// # // Skipped when `resilience` alone compiles this module privately.
/// # #[cfg(feature = "sync")]
/// # {
/// use std::sync::RwLock;
/// use pawells_common::sync::{read, write};
///
/// let l = RwLock::new(1);
/// *write(&l) = 9;
/// assert_eq!(*read(&l), 9);
/// # }
/// ```
pub fn write<T: ?Sized>(rwlock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    rwlock.write().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn recovers_from_a_poisoned_mutex() {
        let mutex = Arc::new(Mutex::new(1));
        let poisoner = Arc::clone(&mutex);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.lock().unwrap();
            panic!("poison the mutex");
        })
        .join();
        assert!(mutex.is_poisoned());
        assert_eq!(*lock(&mutex), 1);
    }

    #[test]
    fn recovers_from_a_poisoned_rwlock() {
        let rw = Arc::new(RwLock::new(1));
        let poisoner = Arc::clone(&rw);
        let _ = std::thread::spawn(move || {
            let _guard = poisoner.write().unwrap();
            panic!("poison the rwlock");
        })
        .join();
        assert!(rw.is_poisoned());
        assert_eq!(*read(&rw), 1);
        *write(&rw) = 2;
        assert_eq!(*read(&rw), 2);
    }
}
