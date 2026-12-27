#!/bin/sh
# Node checks, run by scripts/check.sh. Stops at the first failure.
set -eu

cd "$(dirname "$0")/.."

node scripts/check-manifest.mjs
yarn install --immutable
for script in format:check lint build test; do
  yarn run "$script"
done
