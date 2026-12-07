#!/bin/bash
# FreekTweak macOS build — run on a Mac with Rust + Xcode CLT installed.
# Produces .app and .dmg in src-tauri/target/release/bundle/.
set -e
cd "$(dirname "$0")"

if ! command -v cargo >/dev/null; then
  echo "Install Rust first: https://rustup.rs"; exit 1
fi

# strip machine-specific paths from the binary (same hygiene as the Windows build)
export RUSTFLAGS="--remap-path-prefix=$HOME=freek"

if ! cargo tauri --version >/dev/null 2>&1; then
  echo "Installing tauri-cli (one time)..."
  cargo install tauri-cli --version "^2" --locked
fi

cargo tauri build

echo
echo "Bundles:"
ls -1 src-tauri/target/release/bundle/macos/*.app 2>/dev/null || true
ls -1 src-tauri/target/release/bundle/dmg/*.dmg 2>/dev/null || true
echo
echo "Note: the app is unsigned — first launch requires right-click → Open,"
echo "or sign it with your Apple Developer certificate before distribution."
