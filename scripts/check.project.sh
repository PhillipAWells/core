#!/bin/sh
# Project checks, run by scripts/check.sh after check.rust.sh (which covers all features).
# Stops at the first failure.
set -eu

cd "$(dirname "$0")/.."

# Each feature set must build and pass on its own.
for features in resilience secrets uri clock digest encoding ids testing version sync scratch \
  digest,encoding testing,clock resilience,clock testing,resilience,clock; do
  cargo test --locked -p pawells-common --no-default-features --features "$features"
done

for features in testing,resilience,clock scratch; do
  cargo clippy --locked -p pawells-common --all-targets --no-default-features --features "$features" -- -D warnings
done

# Fresh machines and CI runners do not have the wasm32 standard library.
wasm=wasm32-unknown-unknown
if [ ! -d "$(rustc --print target-libdir --target "$wasm")" ]; then
  rustup target add "$wasm"
fi
for features in resilience resilience,clock clock digest encoding ids testing version sync \
  clock,digest,encoding,ids,testing; do
  cargo check --locked -p pawells-common --target "$wasm" --no-default-features --features "$features"
done

RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --no-deps
