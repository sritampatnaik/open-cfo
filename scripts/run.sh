#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
if ! command -v cargo >/dev/null 2>&1; then
    echo "Install stable Rust and Cargo from https://rustup.rs/ first." >&2
    exit 1
fi

if [ "$(uname -s)" != Darwin ]; then
    exec cargo run --locked -p open-cfo-desktop
fi

if ! xcrun --find swift >/dev/null 2>&1 || ! xcrun --sdk macosx --show-sdk-path >/dev/null 2>&1; then
    echo "Install Xcode 15 or later or the corresponding Command Line Tools (xcode-select --install)." >&2
    exit 1
fi

export OPEN_CFO_RUST_PROFILE=debug
cargo build --locked -p open-cfo-core --target-dir target
exec swift run OpenCFO
