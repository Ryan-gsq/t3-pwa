#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

echo "==> [1/4] Rust Clippy (zero warnings across all targets)"
cargo clippy --all-targets -- -D warnings

echo "==> [2/4] Rust Unit, Architecture Guard, and Integration Tests"
cargo test

echo "==> [3/4] Frontend JavaScript Syntax Check"
if command -v node >/dev/null 2>&1; then
  node --check assets/ios-adapt.js
  node --check assets/pwa-push.js
  node --check assets/sw.js
else
  echo "WARNING: node not installed; skipping JS syntax check"
fi

echo "==> [4/4] Shell Script Syntax Check"
bash -n scripts/package-app.sh
bash -n scripts/verify.sh

echo "==> All architecture & quality gates passed."
