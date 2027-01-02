#!/bin/sh
# Project checks, run by scripts/check.sh after check.rust.sh (which covers all features).
# Stops at the first failure.
set -eu

cd "$(dirname "$0")/.."

# Each feature set must build and pass on its own.
for features in resilience secrets uri clock digest encoding canonical-json ids testing version sync http bson bson-serde yaml yaml-serde \
  digest,encoding testing,clock testing,resilience,clock http,testing; do
  cargo test --locked -p pawells-core --no-default-features --features "$features"
done

for features in clock scratch testing entropy tls http-client tls,http-client; do
  cargo test --locked -p pawells-core-native --no-default-features --features "$features"
  cargo clippy --locked -p pawells-core-native --all-targets --no-default-features --features "$features" -- -D warnings
done

cargo clippy --locked -p pawells-core --all-targets --no-default-features --features testing,resilience,clock -- -D warnings

# pawells-core runs on wasm32: build it there and lint the library against its clippy.toml.
# Fresh machines and CI runners do not have the wasm32 standard library.
wasm=wasm32-unknown-unknown
if [ ! -d "$(rustc --print target-libdir --target "$wasm")" ]; then
  rustup target add "$wasm"
fi
cargo build --locked -p pawells-core --target "$wasm" --all-features
for features in resilience secrets uri clock digest encoding canonical-json ids testing version sync http bson bson-serde yaml yaml-serde; do
  cargo check --locked -p pawells-core --target "$wasm" --no-default-features --features "$features"
done
cargo clippy --locked -p pawells-core --target "$wasm" --lib --all-features -- -D warnings

RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --no-deps
