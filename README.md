# core

Foundational Rust crates and npm packages.

[![Dev checks](https://github.com/PhillipAWells/core/actions/workflows/ci.yml/badge.svg?branch=dev)](https://github.com/PhillipAWells/core/actions/workflows/ci.yml?query=branch%3Adev)
[![Release](https://github.com/PhillipAWells/core/actions/workflows/release.yml/badge.svg?event=push)](https://github.com/PhillipAWells/core/actions/workflows/release.yml)
[![GitHub release](https://img.shields.io/github/v/release/PhillipAWells/core)](https://github.com/PhillipAWells/core/releases/latest)
[![npm](https://img.shields.io/npm/v/%40pawells%2Fcore)](https://www.npmjs.com/package/@pawells/core)
[![License](https://img.shields.io/github/license/PhillipAWells/core)](LICENSE)
[![GitHub Sponsors](https://img.shields.io/github/sponsors/PhillipAWells)](https://github.com/sponsors/PhillipAWells)

## Packages

| Package | Path | Description |
| --- | --- | --- |
| `pawells-core` | [`crates/core`](crates/core/README.md) | Rust crate that also runs on `wasm32-unknown-unknown`: codecs (HTTP/1.1, BSON), ids, secrets, resilience and more. Each module is behind a Cargo feature; none is on by default. |
| `pawells-core-native` | [`crates/core-native`](crates/core-native/README.md) | Rust crate. Operating-system adapters for `pawells-core` (clock, entropy, TLS, HTTP client, files), each behind a Cargo feature. |
| `@pawells/core` | [`packages/core`](packages/core/README.md) | npm package. General-purpose TypeScript utilities (ESM, Node 22 or later). |

All packages in this repository share one version. There is no stable release yet; only dev builds are planned for now.

## Installation

### npm package

`@pawells/core` is not published yet. Once a dev build is published, install it from the `dev` dist-tag:

```sh
npm install @pawells/core@dev
```

### Rust crates

The crates are not published to crates.io. Add them as a Git dependency, pinned to the same release tag, and name the features you need:

```toml
[dependencies]
pawells-core = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["secrets", "uri"] }
pawells-core-native = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["http-client", "tls"] }
```

`v4.0.0-dev.2` is the next dev build and is not tagged yet.

Always use the same tag for both crates. With different tags Cargo builds two copies of `pawells-core`, and their traits (such as `Clock` and `Entropy`) do not match.

## Upgrading

- npm: [Upgrading from @pawells/typescript-common (3.x)](packages/core/README.md#upgrading-from-pawellstypescript-common-3x).
- Rust: [Upgrading from pawells-common](crates/core/README.md#upgrading-from-pawells-common).

## Usage

```rust,ignore
use pawells_core::secrets::redact_string;
use pawells_core::uri::secure_ws_uri;
```

The [core](crates/core/README.md) and [core-native](crates/core-native/README.md) READMEs list the features. `pawells-core` runs on `wasm32-unknown-unknown`; code that needs the operating system is in `pawells-core-native`.

```ts
import { LRUCache } from '@pawells/core';
```

The [package README](packages/core/README.md) documents the API.

## Development

The checks need Rust, Node 22.13 or later and Yarn Berry (through Corepack). Run them as CI and the `pre-push` hook do:

```sh
sh scripts/check.sh
```

Enable the hooks once per clone:

```sh
git config core.hooksPath .githooks
```

## Releases

Pushing a version tag runs the [release workflow](.github/workflows/release.yml), which checks the project, publishes the npm package and creates the GitHub release:

- `vX.Y.Z` on `main`: a release.
- `vX.Y.Z-dev.N` on `dev`: a dev release, published under the npm `dev` dist-tag (`previous-dev` when a newer dev release exists).

The crates are not published; the tag is what Git dependencies pin. [docs/CONVENTIONS.md](docs/CONVENTIONS.md#releasing) has the procedure, including the version bump and the checks to do before tagging.

## License

[MIT](LICENSE)
