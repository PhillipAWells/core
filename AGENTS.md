# foundation

<!-- >>> baseline -->
## Shared rules

- Do not commit on `main` or `dev`. Work in a worktree on a `feature/` or `fix/` branch off `dev`, or a `hotfix/` branch off `main`.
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

### Rust

- Use the latest stable Rust.
- Format with `rustfmt`.
- Treat Clippy warnings as errors.
- Publish nothing to crates.io.
<!-- <<< baseline -->

## Project

Foundational Rust crates and npm packages. The Rust crate `pawells-common` is in `crates/common`; put the planned npm package in `packages/typescript-common`.

- This repository is public. Never add private information, private repository names, email addresses or machine-specific paths.
- Check: `sh scripts/check.sh` (project checks in `scripts/check.project.sh`)
- Hook setup, once per clone, run by the user: `git config core.hooksPath .githooks`
- All packages share one version: `[workspace.package] version` in `Cargo.toml`.

## Crate rules

- Depend on no other crate in this repository.
- Each module sits behind a Cargo feature of its name; there are no default features and every feature builds alone.
- Modules do not depend on one another. The only cross-feature code is the hex helpers in `digest` (`digest`, `encoding`), `CircuitBreaker::with_clock` (`resilience`, `clock`) and `testing::ManualTimer` (`testing`, `resilience`, `clock`). `resilience` also compiles `sync` privately.
- A new module needs a feature in `Cargo.toml`, a gated `pub mod` line in `src/lib.rs`, a row in the crate `README.md` and `SPEC.md` tables, a `docs/<name>/` set and its feature sets in `scripts/check.project.sh`.
- `version`, `sync` and `scratch` are single files specified in the crate `SPEC.md`, with no `docs/` set.
- A module root re-exports the items of its private submodules; that is the only public path of each item.
- Name integration tests `tests/<feature>.rs` or `tests/<feature>_*.rs` and start them with `#![cfg(feature = "<feature>")]`.
- Put `#[must_use]` on constructors, getters and pure functions that return a value.
- Do not index with `[]`, unwrap or expect in library code.
- Hand-write errors in `encoding`, `ids`, `testing` and `version` (no `thiserror`).
- README `rust` blocks run as doctests; hide helper lines with `# `. In `sync.rs` doctests, keep the hidden `cfg(feature = "sync")` block.
- Do not add print macros or logging.

## Read on demand

- `README.md`, `crates/common/README.md`: before changing installation or usage.
- `crates/common/SPEC.md`: before changing features, `version`, `sync` or `scratch`.
- `crates/common/docs/<module>/RULES.md` and `SPEC.md`: before changing that module.
