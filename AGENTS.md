# core

<!-- >>> baseline -->
## Shared rules

- Do not commit on `main` or `dev`, except the first commit of a new repository. Work in a worktree on a `feature/` or `fix/` branch off `dev`, or a `hotfix/` branch off `main`.
- Use merge commits only. Merge hotfixes into both `main` and `dev`. Remove merged branches and worktrees.
- Merge into `main` only a commit that passed CI. Contributors who are not code owners use pull requests.
- Use Conventional Commits. Add no AI attribution or contributor credits.
- Run `sh scripts/check.sh` and pass it before pushing.
- Never use `--no-verify`, force-push or `git add -A`.
- Create release or dev release tags only when asked.
- Do not hand-edit `CHANGELOG.md`, files listed in `baseline.lock` or text between baseline markers.
- Update `README.md`, `SPEC.md` and `AGENTS.md` in the same change as the code they describe.
- Keep `AGENTS.md` to direct instructions. Point to documents by path.
- Never commit secrets.
- Read `CHANGELOG.md` and `git log` when you need history.
- Read `SPEC.md`, if present, before changing public behaviour.
- Read `docs/CONVENTIONS.md` before releasing, publishing, adding a dependency, or changing licensing, badges or repository settings.

### Node

- Use TypeScript in strict mode, with ESM.
- Use Yarn Berry only.
- Support all Node LTS versions that are not end-of-life.
- Publish only through CI.

### Rust

- Use the latest stable Rust.
- Format with `rustfmt`.
- Treat Clippy warnings as errors.
- Publish nothing to crates.io.
<!-- <<< baseline -->

## Project

Foundational Rust crates and npm packages. The Rust crates `pawells-core` (`crates/core`) and `pawells-core-native` (`crates/core-native`) share the version; the npm package `@pawells/core` is in `packages/core`.

- This repository is public. Never add private information, private repository names, email addresses or machine-specific paths.
- Check: `sh scripts/check.sh` (project checks in `scripts/check.project.sh`)
- Hook setup, once per clone, run by the user: `git config core.hooksPath .githooks`
- All packages share one version: `[workspace.package] version` and the `=X.Y.Z` requirements between members in `[workspace.dependencies]` of `Cargo.toml`, and `version` in each `packages/*/package.json`. Change them together.
- The crates go to the `pawells` registry (`.cargo/config.toml`), which builds them from a release tag. A published version is permanent, its metadata and README included.
- `rust-toolchain.toml` declares the Rust components and extra targets that the checks need.
- Node tasks run through Nx from the root: `yarn lint`, `yarn test`, `yarn build`, `yarn format:check`.
- `testdata/vectors/*.json` is shared by both packages. After changing a file there, run the Rust and the TypeScript tests.

## Crate rules

- `pawells-core` depends on no other crate in this repository. `pawells-core-native` depends on it by path; never the reverse, dev-dependencies included.
- A crate that is published has `publish = ["pawells"]` (inherited from the workspace) and must be listed in `sources.json` of `PhillipAWells/cargo-registry`; any other member sets `publish = false`. Each published crate keeps its own `LICENSE`, and nothing its build needs lies outside its directory.
- `pawells-core` holds only code that runs on `wasm32-unknown-unknown`, codecs included, with no target-specific code. Anything that needs the operating system goes in `pawells-core-native`.
- `crates/core/clippy.toml` denies platform calls, and `scripts/check.project.sh` builds and lints core for wasm32. Allow them only in test code.
- Each module sits behind a Cargo feature of its name; there are no default features and every feature builds alone.
- Modules of `pawells-core` do not depend on one another, except that `resilience` enables `clock` (the circuit breaker reads a `Clock`), `bson-serde` extends `bson` and `yaml-serde` extends `yaml`. The only cross-feature code is the hex helpers in `digest` (`digest`, `encoding`) and `testing::ManualTimer` (`testing`, `resilience`, `clock`). `resilience` also compiles `sync` privately.
- In `pawells-core-native`, `entropy` enables `pawells-core/ids` and `http-client` enables `pawells-core/http`; `https` needs `tls` too.
- A new `pawells-core` module needs a feature in `Cargo.toml`, a gated `pub mod` line in `src/lib.rs`, a row in the crate `README.md` and `SPEC.md` tables, a `docs/<name>/` set and its feature sets in `scripts/check.project.sh`.
- `version` and `sync` are single files specified in the core `SPEC.md`, with no `docs/` set. `pawells-core-native` is specified in its `SPEC.md` and `docs/<name>.md`.
- A module root re-exports the items of its private submodules; that is the only public path of each item.
- Name integration tests after their module (`tests/<module>.rs` or `tests/<module>_*.rs`) and gate the whole file on the features it needs.
- Put `#[must_use]` on constructors, getters and pure functions that return a value.
- Do not index with `[]`, unwrap or expect in library code.
- Hand-write errors in `encoding`, `ids`, `testing` and `version` (no `thiserror`).
- README `rust` blocks run as doctests; hide helper lines with `# `. In `sync.rs` doctests, keep the hidden `cfg(feature = "sync")` block.
- Do not add print macros or logging.
- A stored BSON vector in `crates/core/tests/data/` is part of the format; change one only with a deliberate format change.
- `crates/core-native/tests/fixtures/` holds throwaway test certificates and keys. Regenerate them with the commands in its `README.md`, keep subjects generic test names and LF endings, and never add a real certificate or key.

## Package rules

- Update the export snapshot only for an intended change to the public API.
- List every package whose types the public declarations import under `dependencies`.

## Read on demand

- `packages/core/README.md`: before changing its public API.
- `README.md`, `crates/core/README.md`, `crates/core-native/README.md`: before changing installation or usage.
- `crates/core/SPEC.md`: before changing features, `version` or `sync`.
- `crates/core-native/SPEC.md` and `docs/<module>.md`: before changing that crate.
- `crates/core/docs/<module>/RULES.md` and `SPEC.md`: before changing that module.
