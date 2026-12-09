#!/usr/bin/env bash
set -euo pipefail

REPO="${EXELYN_REPO:-EXELYN404/exelyn-ai-agent}"
PREFIX="${PREFIX:-$HOME/.local/bin}"
VERSION="${EXELYN_VERSION:-}"
RELEASE_BASE_URL="${EXELYN_RELEASE_BASE_URL:-}"
FROM_SOURCE=0
TEMP_DIR=""
trap 'rm -rf "${TEMP_DIR:-}"' EXIT

usage() {
    cat <<'EOF'
Install EXELYN AGENT.

Usage:
  ./install.sh [--from-source] [--prefix DIR]
  curl -fsSL https://raw.githubusercontent.com/EXELYN404/exelyn-ai-agent/main/install.sh | bash

Options:
  --from-source   Build from this checkout instead of downloading a release.
  --prefix DIR    Install into DIR (default: ~/.local/bin).
  -h, --help      Show this help.

Environment:
  EXELYN_REPO              GitHub repository, default EXELYN404/exelyn-ai-agent.
  EXELYN_VERSION           Release tag to download, default latest release.
  EXELYN_RELEASE_BASE_URL  Mirror directory containing release assets.
  PREFIX                   Install directory, default ~/.local/bin.
EOF
}

log() { printf '%s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }

while [ "$#" -gt 0 ]; do
    case "$1" in
        --from-source|--build) FROM_SOURCE=1 ;;
        --prefix)
            [ "$#" -ge 2 ] || die "--prefix requires a directory"
            PREFIX="$2"
            shift
            ;;
        --prefix=*) PREFIX="${1#*=}" ;;
        -h|--help) usage; exit 0 ;;
        *) die "unknown option: $1 (use --help)" ;;
    esac
    shift
done

if [ -n "$VERSION" ]; then
    case "$VERSION" in
        v*) ;;
        *) VERSION="v$VERSION" ;;
    esac
fi

download() {
    url="$1"
    destination="$2"
    if command -v curl >/dev/null 2>&1; then
        curl --fail --location --retry 3 --connect-timeout 15 --silent --show-error \
            "$url" -o "$destination"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$destination" "$url"
    else
        return 1
    fi
}

sha256_file() {
    file="$1"
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$file" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$file" | awk '{print $1}'
    else
        return 1
    fi
}

install_binary() {
    source_binary="$1"
    [ -f "$source_binary" ] || die "binary not found: $source_binary"
    mkdir -p "$PREFIX"
    if command -v install >/dev/null 2>&1; then
        install -m 755 "$source_binary" "$PREFIX/exelyn"
    else
        cp "$source_binary" "$PREFIX/exelyn"
        chmod 755 "$PREFIX/exelyn"
    fi
    ln -sf exelyn "$PREFIX/exelyn-agent"

    if [ "$(uname -s 2>/dev/null || true)" = "Darwin" ] && command -v xattr >/dev/null 2>&1; then
        xattr -d com.apple.quarantine "$PREFIX/exelyn" 2>/dev/null || true
    fi

    log "Installed $PREFIX/exelyn (alias: exelyn-agent)"
    case ":$PATH:" in
        *":$PREFIX:"*) ;;
        *) log "Add this directory to PATH: export PATH=\"$PREFIX:\$PATH\"" ;;
    esac
}

install_from_source() {
    local script_dir root
    script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" 2>/dev/null && pwd || pwd)"
    root="$script_dir"
    if [ ! -f "$root/Cargo.toml" ] && [ -f "./Cargo.toml" ]; then
        root="$(pwd)"
    fi
    [ -f "$root/Cargo.toml" ] || die "source checkout not found; clone the repository or download a release"
    command -v cargo >/dev/null 2>&1 || die "cargo is required for --from-source; install Rust from https://rustup.rs"
    log "Building EXELYN AGENT from source..."
    (cd "$root" && cargo build --release --locked)
    install_binary "$root/target/release/exelyn"
}

detect_target() {
    os="$(uname -s 2>/dev/null || true)"
    arch="$(uname -m 2>/dev/null || true)"
    case "$os" in
        Linux)
            case "$arch" in
                x86_64|amd64) echo "x86_64-unknown-linux-musl" ;;
                aarch64|arm64) echo "aarch64-unknown-linux-gnu" ;;
                *) return 1 ;;
            esac
            ;;
        Darwin)
            case "$arch" in
                x86_64|amd64) echo "x86_64-apple-darwin" ;;
                arm64|aarch64) echo "aarch64-apple-darwin" ;;
                *) return 1 ;;
            esac
            ;;
        *) return 1 ;;
    esac
}

install_from_release() {
    local target asset url archive unpack expected actual
    target="$(detect_target)" || die "unsupported platform: $(uname -s 2>/dev/null) $(uname -m 2>/dev/null)"
    asset="exelyn-${target}.tar.gz"
    if [ -n "$RELEASE_BASE_URL" ]; then
        url="${RELEASE_BASE_URL%/}/${asset}"
    elif [ -n "$VERSION" ]; then
        url="https://github.com/${REPO}/releases/download/${VERSION}/${asset}"
    else
        url="https://github.com/${REPO}/releases/latest/download/${asset}"
    fi

    TEMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/exelyn-install.XXXXXX")"
    archive="$TEMP_DIR/$asset"
    log "Downloading $asset..."
    if ! download "$url" "$archive"; then
        return 1
    fi

    if download "${url%/*}/SHA256SUMS" "$TEMP_DIR/SHA256SUMS" 2>/dev/null; then
        expected="$(awk -v name="$asset" '$2 == name { print $1; exit }' "$TEMP_DIR/SHA256SUMS")"
        if [ -n "$expected" ]; then
            actual="$(sha256_file "$archive" || true)"
            if [ -n "$actual" ] && [ "$expected" != "$actual" ]; then
                die "checksum mismatch for $asset"
            fi
        fi
    else
        warn "SHA256SUMS unavailable; skipping checksum verification"
    fi

    unpack="$TEMP_DIR/unpack"
    mkdir -p "$unpack"
    tar -xzf "$archive" -C "$unpack"
    install_binary "$unpack/exelyn"
}

if [ "$FROM_SOURCE" -eq 1 ]; then
    install_from_source
    exit 0
fi

if install_from_release; then
    exit 0
fi

warn "no release binary available for $(uname -s 2>/dev/null) $(uname -m 2>/dev/null)"
if [ -f "./Cargo.toml" ] || { [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "$(dirname "${BASH_SOURCE[0]}")/Cargo.toml" ]; }; then
    install_from_source
else
    die "download a release from https://github.com/${REPO}/releases or run ./install.sh --from-source from a clone"
fi
