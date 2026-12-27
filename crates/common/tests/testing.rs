#![cfg(feature = "testing")]

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use pawells_common::testing::golden::{self, GoldenError, GoldenOutcome};
use pawells_common::testing::{
    ContractReport, MAX_POLLS, TempDir, TempDirOptions, XorShift, assert_debug_no_sentinel,
    assert_error_no_sentinel, assert_error_no_sentinels, assert_no_sentinel, assert_no_sentinels,
    block_on, block_on_bounded, debug_text, error_text, poll_interleaved, poll_interleaved_bounded,
    poll_once, property,
};

/// Pending for `n` polls, then ready.
struct Countdown(u32);
impl Future for Countdown {
    type Output = u32;
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<u32> {
        if self.0 == 0 {
            Poll::Ready(7)
        } else {
            self.0 -= 1;
            Poll::Pending
        }
    }
}

#[test]
fn block_on_ready_and_pending_futures() {
    assert_eq!(block_on(async { 5 }), 5);
    assert_eq!(block_on(Countdown(25)), 7);
    assert_eq!(
        block_on(async {
            let a = Countdown(3).await;
            let b = Countdown(2).await;
            a + b
        }),
        14
    );
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default()
}

#[test]
fn a_never_ready_future_panics_under_block_on() {
    let payload = std::panic::catch_unwind(|| block_on(std::future::pending::<()>())).unwrap_err();
    assert_eq!(
        panic_message(payload),
        format!("future did not complete after {MAX_POLLS} polls")
    );
}

#[test]
fn block_on_bounded_counts_polls() {
    assert_eq!(block_on_bounded(Countdown(3), 4), 7);
    let payload = std::panic::catch_unwind(|| block_on_bounded(Countdown(4), 4)).unwrap_err();
    assert_eq!(
        panic_message(payload),
        "future did not complete after 4 polls"
    );
}

#[test]
fn a_never_ready_future_panics_under_poll_interleaved() {
    let payload =
        std::panic::catch_unwind(|| poll_interleaved(async { 1 }, std::future::pending::<()>()))
            .unwrap_err();
    assert_eq!(
        panic_message(payload),
        format!("future did not complete after {MAX_POLLS} polls")
    );
    let payload = std::panic::catch_unwind(|| {
        poll_interleaved_bounded(std::future::pending::<()>(), async { 2 }, 3)
    })
    .unwrap_err();
    assert_eq!(
        panic_message(payload),
        "future did not complete after 3 polls"
    );
    assert_eq!(
        poll_interleaved_bounded(Countdown(2), Countdown(1), 3),
        (7, 7)
    );
}

#[test]
fn poll_interleaved_alternates_deterministically() {
    let log = RefCell::new(Vec::new());
    let a = async {
        for i in 0..3 {
            log.borrow_mut().push(format!("a{i}"));
            Countdown(1).await;
        }
        "a-done"
    };
    let b = async {
        for i in 0..2 {
            log.borrow_mut().push(format!("b{i}"));
            Countdown(1).await;
        }
        "b-done"
    };
    let (x, y) = poll_interleaved(a, b);
    assert_eq!((x, y), ("a-done", "b-done"));
    assert_eq!(*log.borrow(), ["a0", "b0", "a1", "b1", "a2"]);
}

#[test]
fn poll_interleaved_keeps_the_early_output() {
    // `a` finishes first; its output must survive until `b` completes.
    let (x, y) = poll_interleaved(async { 1 }, Countdown(10));
    assert_eq!((x, y), (1, 7));
}

// ---- XorShift ----

#[test]
fn xorshift_stored_stream() {
    let mut rng = XorShift::new(1);
    assert_eq!(rng.next_u64(), 0x4082_2041);
    assert_eq!(rng.next_u64(), 0x1000_4106_0c01_1441);
    assert_eq!(rng.next_u64(), 0x9b1e_842f_6e86_2629);
    assert_eq!(rng.next_u64(), 0xf554_f503_555d_8025);
    // Zero seed is remapped, not stuck.
    assert_eq!(XorShift::new(0).next_u64(), 0xdc1b_77ae_0bf3_4dad);
}

#[test]
fn xorshift_helpers() {
    let mut rng = XorShift::new(99);
    for bound in [1u64, 2, 3, 10, 1000, u64::MAX] {
        for _ in 0..200 {
            assert!(rng.below(bound) < bound);
        }
    }
    assert_eq!(rng.below(0), 0);
    for _ in 0..1000 {
        assert!((0.0..1.0).contains(&rng.next_f64()));
    }
    assert_eq!(rng.bytes(13).len(), 13);
    let mut a = XorShift::new(5);
    let mut b = XorShift::new(5);
    assert_eq!(a.bytes(33), b.bytes(33));
    let mut seen = [false; 2];
    for _ in 0..64 {
        seen[usize::from(a.next_bool())] = true;
    }
    assert_eq!(seen, [true, true]);
    let _ = a.next_u32();
}

#[test]
fn below_covers_every_residue() {
    let mut rng = XorShift::new(3);
    let mut hit = [false; 7];
    for _ in 0..500 {
        hit[rng.below(7) as usize] = true;
    }
    assert!(hit.iter().all(|h| *h));
}

#[test]
fn property_check_runs_all_cases_and_reports_seed() {
    let mut count = 0;
    property::check(1, 50, |_| {
        count += 1;
        Ok(())
    });
    assert_eq!(count, 50);

    let result = std::panic::catch_unwind(|| {
        property::check(0xAB, 10, |rng| {
            if rng.below(2) < 2 {
                Err("always".to_string())
            } else {
                Ok(())
            }
        });
    });
    let payload = result.unwrap_err();
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(message.contains("seed 0xab"), "{message}");
    assert!(message.contains("case 0"), "{message}");
    assert!(message.contains("always"), "{message}");
}

// ---- sentinels ----

#[test]
fn sentinel_passes_and_fails_without_echoing_the_secret() {
    assert_no_sentinel("password=[redacted]", "hunter2");
    let result = std::panic::catch_unwind(|| assert_no_sentinel("x hunter2 y", "hunter2"));
    let payload = result.unwrap_err();
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(message.contains("byte 2"), "{message}");
    assert!(!message.contains("hunter2"), "{message}");
    assert!(std::panic::catch_unwind(|| assert_no_sentinel("abc", "")).is_err());
}

#[derive(Debug)]
struct Leaky {
    token: &'static str,
}

impl Leaky {
    fn token(&self) -> &str {
        self.token
    }
}

#[derive(Debug)]
struct Wrapped(Cause);
impl std::fmt::Display for Wrapped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("wrapped failure")
    }
}
impl std::error::Error for Wrapped {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[derive(Debug)]
struct Cause(&'static str);
impl std::fmt::Display for Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cause {}", self.0)
    }
}
impl std::error::Error for Cause {}

#[test]
fn debug_and_error_paths_are_covered() {
    let ok = Leaky {
        token: "[redacted]",
    };
    assert_debug_no_sentinel(&ok, "sk-live-1");
    let leaky = Leaky { token: "sk-live-1" };
    assert_eq!(leaky.token(), "sk-live-1");
    assert!(debug_text(&leaky).contains("sk-live-1"));
    assert!(std::panic::catch_unwind(|| assert_debug_no_sentinel(&leaky, "sk-live-1")).is_err());

    let err = Wrapped(Cause("sk-live-1"));
    let text = error_text(&err);
    assert!(text.contains("wrapped failure"), "{text}");
    assert!(
        text.contains("cause sk-live-1"),
        "source chain missing: {text}"
    );
    assert!(std::panic::catch_unwind(|| assert_error_no_sentinel(&err, "sk-live-1")).is_err());
    assert_error_no_sentinel(&err, "never-present");
}

// ---- golden ----

#[test]
fn golden_file_matches() {
    golden::assert_str("tests/data/testing_golden.txt", "alpha\nbeta\ngamma\n");
    golden::assert_bytes("tests/data/testing_golden.bin", &[0, 1, 2, 254, 255]);
}

#[test]
fn golden_diff_reports_the_first_difference() {
    assert_eq!(golden::diff_str("a\nb\n", "a\r\nb\r\n"), None);
    let diff = golden::diff_str("a\nb\nc", "a\nB\nc").unwrap();
    assert!(diff.contains("line 2") && diff.contains("expected: b") && diff.contains("actual: B"));
    let diff = golden::diff_str("a\n", "a\nextra").unwrap();
    assert!(diff.contains("line 2"), "{diff}");
    assert!(golden::diff_bytes(b"abc", b"abc").is_none());
    assert!(
        golden::diff_bytes(b"abc", b"abd")
            .unwrap()
            .contains("byte 2")
    );
    assert!(
        golden::diff_bytes(b"ab", b"abc")
            .unwrap()
            .contains("byte 2")
    );
}

#[test]
fn golden_check_mismatch_missing_and_update() {
    let scratch = TempDir::new("golden-check");
    let dir = &*scratch;
    let file = dir.join("nested").join("out.txt");

    let missing = golden::check_str(&file, "x", false).unwrap_err();
    assert!(matches!(missing, GoldenError::Read { .. }), "{missing:?}");
    assert!(
        missing.to_string().contains("PAWELLS_UPDATE_GOLDEN"),
        "{missing}"
    );

    assert_eq!(
        golden::check_str(&file, "one\n", true),
        Ok(GoldenOutcome::Updated)
    );
    assert_eq!(
        golden::check_str(&file, "one\r\n", false),
        Ok(GoldenOutcome::Matched)
    );
    let mismatch = golden::check_str(&file, "two\n", false).unwrap_err();
    assert!(
        matches!(mismatch, GoldenError::Differs { .. }),
        "{mismatch:?}"
    );
    assert!(mismatch.to_string().contains("line 1"), "{mismatch}");

    let bin = dir.join("out.bin");
    assert_eq!(
        golden::check_bytes(&bin, &[1, 2], true),
        Ok(GoldenOutcome::Updated)
    );
    assert_eq!(
        golden::check_bytes(&bin, &[1, 2], false),
        Ok(GoldenOutcome::Matched)
    );
    assert!(golden::check_bytes(&bin, &[1, 3], false).is_err());

    std::fs::write(&file, [0xff, 0xfe]).unwrap();
    assert!(matches!(
        golden::check_str(&file, "x", false),
        Err(GoldenError::NotUtf8 { .. })
    ));
}

#[test]
fn golden_reports_an_lfs_pointer() {
    let pointer = b"version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 5\n";
    assert!(golden::is_lfs_pointer(pointer));
    assert!(!golden::is_lfs_pointer(&[0, 1, 2, 254, 255]));

    let scratch = TempDir::new("golden-lfs");
    let file = scratch.join("fixture.bin");
    std::fs::write(&file, pointer).unwrap();
    let err = golden::check_bytes(&file, &[0, 1, 2], false).unwrap_err();
    assert!(matches!(err, GoldenError::LfsPointer { .. }), "{err:?}");
    assert!(err.to_string().contains("git lfs pull"), "{err}");
    assert!(matches!(
        golden::check_str(&file, "x", false),
        Err(GoldenError::LfsPointer { .. })
    ));
}

// ---- TempDir ----

#[test]
fn temp_dir_is_removed_on_drop_and_on_panic() {
    let dir = TempDir::new("drop");
    let path = dir.path().to_path_buf();
    std::fs::create_dir_all(path.join("x")).unwrap();
    assert!(path.is_dir());
    drop(dir);
    assert!(!path.exists());

    let path = std::panic::catch_unwind(|| {
        let scratch = TempDir::new("golden-panic");
        std::fs::create_dir_all(scratch.join("x")).unwrap();
        std::panic::panic_any(scratch.to_path_buf());
    })
    .unwrap_err()
    .downcast::<std::path::PathBuf>()
    .unwrap();
    assert!(!path.exists(), "{}", path.display());
}

#[test]
fn temp_dir_name_uses_the_sanitised_label_and_the_system_temp_dir() {
    let dir = TempDir::new("a b/c");
    assert!(dir.starts_with(std::env::temp_dir()));
    let name = dir.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("a-b-c-"), "{name}");
    assert_eq!(AsRef::<std::path::Path>::as_ref(&dir), dir.path());
}

#[test]
fn temp_dir_base_option_is_created_and_used() {
    let outer = TempDir::new("base");
    let base = outer.join("nested").join("base");
    let dir = TempDir::with_options("inner", &TempDirOptions::new().base(&base));
    assert!(dir.starts_with(&base));
    assert!(dir.is_dir());
}

#[test]
fn temp_dir_names_are_unique_across_threads() {
    let handles: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                (0..16)
                    .map(|_| {
                        let dir = TempDir::new("unique");
                        let path = dir.path().to_path_buf();
                        std::mem::forget(dir);
                        path
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let mut all: Vec<std::path::PathBuf> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    let total = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), total);
    for path in &all {
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn temp_dir_fail_if_exists_panics_on_existing_exact_name_and_reuse_succeeds() {
    let base = TempDir::new("exists");
    let reuse = TempDirOptions::new().base(&*base).exact_name("fixed");
    let strict = reuse.clone().fail_if_exists(true);
    // Fail-if-exists succeeds while the directory is missing.
    let first = TempDir::with_options("x", &strict);
    assert_eq!(first.path(), base.join("fixed"));
    std::fs::write(first.join("leftover"), "x").unwrap();
    // Strict creation over the existing directory panics and leaves it intact.
    assert!(std::panic::catch_unwind(|| TempDir::with_options("x", &strict)).is_err());
    assert!(first.join("leftover").exists());
    // Reuse succeeds on the same existing directory and keeps its contents.
    let reused = TempDir::with_options("x", &reuse);
    assert_eq!(reused.path(), first.path());
    assert!(reused.join("leftover").exists());
    std::mem::forget(reused);
    // Generated names stay distinct and unusable bases panic.
    let a = TempDir::with_options("x", &TempDirOptions::new().base(&*base));
    let b = TempDir::with_options("x", &TempDirOptions::new().base(&*base));
    assert_ne!(a.path(), b.path());
    let file = base.join("file");
    std::fs::write(&file, "x").unwrap();
    let broken = TempDirOptions::new().base(&file);
    assert!(std::panic::catch_unwind(|| TempDir::with_options("y", &broken)).is_err());
}

#[cfg(unix)]
#[test]
fn temp_dir_private_option_sets_mode_0700() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::with_options("private", &TempDirOptions::new().private(true));
    let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

// ---- poll_once and multi-needle sentinels ----

#[test]
fn poll_once_polls_a_single_step() {
    let mut future = std::pin::pin!(Countdown(1));
    assert_eq!(poll_once(future.as_mut()), Poll::Pending);
    assert_eq!(poll_once(future.as_mut()), Poll::Ready(7));
}

#[test]
fn assert_no_sentinels_passes_and_fails() {
    assert_no_sentinels("nothing here", &["alpha", "beta"]);
    assert_no_sentinels("anything", &[]);
    let message = std::panic::catch_unwind(|| {
        assert_no_sentinels("has beta inside", &["alpha", "beta"]);
    })
    .unwrap_err()
    .downcast::<String>()
    .unwrap();
    assert!(message.contains("sentinel 1 found at byte 4"), "{message}");
    assert!(!message.contains("beta"), "{message}");
    assert!(std::panic::catch_unwind(|| assert_no_sentinels("x", &["a", ""])).is_err());
}

#[test]
fn assert_error_no_sentinels_walks_the_source_chain() {
    #[derive(Debug)]
    struct Outer(std::io::Error);
    impl std::fmt::Display for Outer {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("outer")
        }
    }
    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    let clean = Outer(std::io::Error::other("refused"));
    assert_error_no_sentinels(&clean, &["sk-live-123", "hunter2"]);
    let leaky = Outer(std::io::Error::other("token sk-live-123"));
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            assert_error_no_sentinels(&leaky, &["hunter2", "sk-live-123"]);
        }))
        .is_err()
    );
}

// ---- ContractReport ----

#[test]
fn contract_report_counts_and_order() {
    let mut report = ContractReport::new("store");
    assert!(report.is_empty() && report.is_success());
    report.pass("a");
    report.fail("b", "boom");
    report.check("c", Ok(()));
    report.check("d", Err("bad".to_string()));
    assert_eq!(report.suite(), "store");
    assert_eq!(report.len(), 4);
    assert_eq!((report.passed(), report.failed()), (2, 2));
    assert!(!report.is_success());
    let names: Vec<&str> = report.outcomes().iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "c", "d"]);
    let failing: Vec<&str> = report.failures().map(|o| o.name.as_str()).collect();
    assert_eq!(failing, ["b", "d"]);
    assert_eq!(
        report.to_string(),
        "contract suite store: 2 passed, 2 failed\n  FAIL b: boom\n  FAIL d: bad"
    );
}

#[test]
fn contract_report_assert_success() {
    let mut ok = ContractReport::new("ok");
    ok.pass("x");
    ok.assert_success();

    let mut bad = ContractReport::new("bad");
    bad.fail("y", "nope");
    let payload = std::panic::catch_unwind(|| bad.assert_success()).unwrap_err();
    let message = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(message.contains("FAIL y: nope"), "{message}");
}
