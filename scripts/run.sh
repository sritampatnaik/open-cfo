#!/bin/sh
set -eu

if [ "$(uname -s)" != Darwin ]; then
    echo "Open CFO needs macOS 14 or later. Use swift test to test storage on Linux." >&2
    exit 1
fi

if ! xcrun --find swift >/dev/null 2>&1 || ! xcrun --sdk macosx --show-sdk-path >/dev/null 2>&1; then
    echo "Install Xcode 15 or later or the corresponding Command Line Tools (xcode-select --install)." >&2
    exit 1
fi

cd "$(dirname "$0")/.."
exec swift run OpenCFO
