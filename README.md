# foundation

Foundational Rust crates and npm packages. Today it holds the Rust crate `pawells-common`; an npm package is planned in `packages/typescript-common`.

[![Dev checks](https://github.com/PhillipAWells/foundation/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/PhillipAWells/foundation/actions/workflows/ci.yml?query=branch%3Adev)
[![GitHub release](https://img.shields.io/github/v/release/PhillipAWells/foundation)](https://github.com/PhillipAWells/foundation/releases/latest)
[![License](https://img.shields.io/github/license/PhillipAWells/foundation)](LICENSE)
[![GitHub Sponsors](https://img.shields.io/github/sponsors/PhillipAWells)](https://github.com/sponsors/PhillipAWells)

## Packages

| Package | Path | Description |
| --- | --- | --- |
| `pawells-common` | [`crates/common`](crates/common/README.md) | Rust crate. Each module is behind a Cargo feature; none is on by default. |

All packages in this repository share one version.

## Installation

The crate is not published to crates.io. Add it as a Git dependency, pinned to a release tag, and name the features you need:

```toml
[dependencies]
pawells-common = { git = "https://github.com/PhillipAWells/foundation", tag = "v4.0.0", features = ["secrets", "uri"] }
```

## Usage

```rust,ignore
use pawells_common::secrets::redact_string;
use pawells_common::uri::secure_ws_uri;
```

The [crate README](crates/common/README.md) lists the features and links the documentation of each module.

## Development

Run the checks, which CI and the `pre-push` hook also run:

```sh
sh scripts/check.sh
```

Enable the hooks once per clone:

```sh
git config core.hooksPath .githooks
```

## License

[MIT](LICENSE)
