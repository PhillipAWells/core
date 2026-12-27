# foundation

Foundational Rust crates and npm packages.

[![Dev checks](https://github.com/PhillipAWells/foundation/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/PhillipAWells/foundation/actions/workflows/ci.yml?query=branch%3Adev)
[![GitHub release](https://img.shields.io/github/v/release/PhillipAWells/foundation)](https://github.com/PhillipAWells/foundation/releases/latest)
[![npm](https://img.shields.io/npm/v/%40pawells%2Ftypescript-common)](https://www.npmjs.com/package/@pawells/typescript-common)
[![License](https://img.shields.io/github/license/PhillipAWells/foundation)](LICENSE)
[![GitHub Sponsors](https://img.shields.io/github/sponsors/PhillipAWells)](https://github.com/sponsors/PhillipAWells)

## Packages

| Package | Path | Description |
| --- | --- | --- |
| `pawells-common` | [`crates/common`](crates/common/README.md) | Rust crate. Each module is behind a Cargo feature; none is on by default. |
| `@pawells/typescript-common` | [`packages/typescript-common`](packages/typescript-common/README.md) | npm package. General-purpose TypeScript utilities (ESM, Node 22 or later). |

All packages in this repository share one version. Version 4.0.0 is not published or tagged yet; npm still serves the 3.x releases of `@pawells/typescript-common`.

## Installation

### npm package

This installs the latest published release:

```sh
npm install @pawells/typescript-common
```

### Rust crate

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

```ts
import { LRUCache } from '@pawells/typescript-common';
```

The [package README](packages/typescript-common/README.md) documents the API.

## Development

The checks need Rust, Node 22.13 or later and Yarn Berry (through Corepack). Run them as CI and the `pre-push` hook do:

```sh
sh scripts/check.sh
```

Enable the hooks once per clone:

```sh
git config core.hooksPath .githooks
```

## License

[MIT](LICENSE)
