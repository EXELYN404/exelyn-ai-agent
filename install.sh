#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
prefix="${PREFIX:-$HOME/.local/bin}"
mkdir -p "$prefix"
install -m 755 target/release/exelyn "$prefix/exelyn"
ln -sf exelyn "$prefix/exelyn-agent"
printf 'Installed %s/exelyn (alias: exelyn-agent)\n' "$prefix"
