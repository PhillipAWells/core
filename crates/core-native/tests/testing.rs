#![cfg(feature = "testing")]

use pawells_core_native::testing::golden::{self, GoldenError, GoldenOutcome};
use pawells_core_native::testing::{TempDir, TempDirOptions};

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
