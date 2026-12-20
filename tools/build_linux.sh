#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}"

ARCH="$(uname -m)"
export RUSTFLAGS="--remap-path-prefix=${ROOT}=."

echo "[1/3] Testing, linting, and building Rust engine (release, --locked)..."
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
./target/release/xenolink --help > /dev/null
./target/release/xenolink demo > /dev/null

mkdir -p dist

echo "[2/3] Packaging Linux ${ARCH} release archive..."
STAGE="dist/xenolink-linux-${ARCH}"
rm -rf "${STAGE}"
mkdir -p "${STAGE}/assets"
cp target/release/xenolink "${STAGE}/xenolink"
chmod +x "${STAGE}/xenolink"
cp assets/mark.png assets/mark.svg "${STAGE}/assets/"
cp README.md LICENSE "${STAGE}/"
cp packaging/linux/xenolink-observatory.desktop "${STAGE}/xenolink.desktop"
cp packaging/linux/xenolink-live@.service "${STAGE}/xenolink-live@.service"
tar -C dist -czf "dist/xenolink-linux-${ARCH}.tar.gz" "xenolink-linux-${ARCH}"
sha256sum "dist/xenolink-linux-${ARCH}.tar.gz" > "dist/xenolink-linux-${ARCH}.tar.gz.sha256"

echo "[3/3] Done:"
cat "dist/xenolink-linux-${ARCH}.tar.gz.sha256"
