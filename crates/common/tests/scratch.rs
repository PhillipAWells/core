#![cfg(all(feature = "scratch", not(target_arch = "wasm32")))]

//! `ScratchDir` creation, uniqueness, removal on drop and `keep`.

use pawells_common::scratch::ScratchDir;

fn base() -> ScratchDir {
    // The test base is itself a scratch directory in the default location.
    ScratchDir::new("scratch-test-base").unwrap()
}

#[test]
fn creates_a_directory_and_removes_it_with_its_contents_on_drop() {
    let base = base();
    let dir = ScratchDir::new_in(base.path(), "one").unwrap();
    let path = dir.path().to_path_buf();
    assert!(path.is_dir());
    std::fs::create_dir_all(path.join("a/b")).unwrap();
    std::fs::write(path.join("a/b/file.txt"), "x").unwrap();
    drop(dir);
    assert!(!path.exists());
}

#[test]
fn names_are_unique_and_the_prefix_is_sanitized() {
    let base = base();
    let first = ScratchDir::new_in(base.path(), "a/b c").unwrap();
    let second = ScratchDir::new_in(base.path(), "a/b c").unwrap();
    assert_ne!(first.path(), second.path());
    let name = first
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("a-b-c-"), "{name}");
    assert_eq!(first.path().parent(), Some(base.path()));
}

#[test]
fn keep_leaves_the_directory_in_place() {
    let base = base();
    let kept = ScratchDir::new_in(base.path(), "kept").unwrap().keep();
    assert!(kept.is_dir());
    drop(base);
    assert!(!kept.exists(), "removing the base removes the kept child");
}

#[test]
fn a_missing_base_is_created_and_removed_with_its_scratch_directory_only() {
    let base = base();
    let nested = base.path().join("x/y");
    let dir = ScratchDir::new_in(&nested, "n").unwrap();
    assert!(dir.path().starts_with(&nested));
    drop(dir);
    assert!(nested.is_dir());
}

#[test]
fn a_base_that_is_a_file_is_an_error() {
    let base = base();
    let file = base.path().join("file");
    std::fs::write(&file, "x").unwrap();
    assert!(ScratchDir::new_in(&file, "n").is_err());
}
