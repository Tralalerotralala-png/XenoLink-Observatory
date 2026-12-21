#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT}"

ARCH="$(uname -m)"
export RUSTFLAGS="--remap-path-prefix=${ROOT}=."

cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
./target/release/xenolink --help
./target/release/xenolink demo > /dev/null

# Freeze the desktop and its worker together. The CLI remains separately usable.
mkdir -p dist
STAGE="$(mktemp -d "$ROOT/target/linux-stage.XXXXXX")"
APP="$STAGE/xenolink-linux-$ARCH"
mkdir -p "$APP/assets"
cp target/release/xenolink target/engine.exe
python -m PyInstaller --noconfirm --onefile --noupx --name XenoLink \
  --distpath "$APP" --workpath target/pyi --specpath target \
  --add-data "$ROOT/assets:assets" --add-binary "$ROOT/target/engine.exe:." \
  --collect-all hdf5plugin --log-level WARN src/windows.py
cp target/release/xenolink "$APP/xenolink"
cp assets/mark.png assets/mark.svg "$APP/assets/"
cp README.md LICENSE "$APP/"
python tools/notices.py
cp dist/ThirdPartyNotices.txt "$APP/"
cp packaging/linux/xenolink-observatory.desktop "$APP/xenolink.desktop"
cp packaging/linux/xenolink-live@.service "$APP/"
chmod +x "$APP/XenoLink" "$APP/xenolink"
tar -C "$STAGE" -czf "dist/xenolink-linux-$ARCH.tar.gz" "xenolink-linux-$ARCH"
