# Build and test

Use stable Rust 1.88 or newer with Cargo. The minimum supported version is declared as `rust-version` in `Cargo.toml` because the engine uses APIs stabilized in Rust 1.88, including `slice::as_chunks`. The Rust engine has no third-party crate dependencies. Its offline verification commands work without Python.

```powershell
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
cargo install --path . --locked
xenolink help
```

## CLI

For `live`, install Python 3.11+ as `python` (Windows) or `python3` (Linux). For `gui`, include Tk (`python3-tk` on Debian/Ubuntu) and install Pillow and psutil into that interpreter. The CLI uses `uv` to run HDF5 filterbank analysis with isolated, pinned Python packages. The Windows desktop download already includes the required runtime.

```powershell
python -m pip install Pillow psutil
xenolink gui
xenolink live 30
xenolink voyager
xenolink voyager .\my_observation.h5 --mask-center 5
xenolink seti-scan --target PROXCEN --snr 8 --inject-test --simulate
xenolink seti-scan --iq-file on.cu8 --off-source-iq off.cu8
xenolink field-watch --adsb-addr 127.0.0.1:8080 --telemetry-csv sensors.csv
xenolink field-watch --adsb-match --co-ppm 0 --simulate
xenolink entropy-epoch --trials 40 --mode os
xenolink sandbox-test --simulate
xenolink null-manifold --simulate
xenolink entangled-litmus --simulate
xenolink unitary-veto --simulate
xenolink quarantine-test --simulate
xenolink neuro-loop --simulate
xenolink demo
```

Keep the terminal open for CLI runs. `live` defaults to three minutes. Ctrl+C interrupts a run. Bare `xenolink` prints help; synthetic fallbacks require explicit `--simulate`.

## Package a Windows x64 executable

```powershell
uv venv --python 3.14 target/package-env
uv pip install --python target/package-env/Scripts/python.exe -r tools/requirements.txt
pwsh -NoProfile -File tools/build.ps1
target/package-env/Scripts/python.exe tools/notices.py
Get-FileHash dist/XenoLink.exe -Algorithm SHA256
```

To regenerate the classic split-X icons (`assets/mark.png`, `assets/mark.svg`, `assets/xenolink.ico`) and wordmark, run `python tools/brand.py` before building.

## Build on Linux x86_64

```bash
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
./target/release/xenolink help
# Optional GUI dependencies on Debian/Ubuntu:
# sudo apt install python3-tk python3-pil python3-psutil
./target/release/xenolink gui
```

To package the standalone Linux desktop, use Python 3.14 with Tk and run these commands in a virtual environment.

```bash
python -m pip install -r tools/requirements.txt
bash tools/build_linux.sh
tar -xzf dist/xenolink-linux-x86_64.tar.gz
./xenolink-linux-x86_64/XenoLink --smoke-test
```

Windows and Linux builds are tested, checksummed and staged as a release draft by [`.github/workflows/release.yml`](../.github/workflows/release.yml) whenever a `v*` tag is pushed.

## Verification

1. Run Rust tests and Clippy above. After the release build, run `python -B tests/desktop.py` (or `python3 -B tests/desktop.py`) with GUI dependencies installed. Add `--network` to start an isolated solar session and test a controlled stop.
2. Check `dist/ThirdPartyNotices.txt` and `SHA256SUMS.txt` before uploading.

## Source map

| Path | Role |
| --- | --- |
| `src/gui.py`, `src/windows.py` | Tk Geoscape interface, `(?)` tooltips, session discovery and shared one-file desktop entry point |
| `src/live.py`, `src/voyager.py` | 6-feed NOAA/NASA poller and Blimpy/TurboSETI HDF5 filterbank analyzer |
| `src/hardware.rs` | Radix-2 Cooley-Tukey FFT, `rtl_tcp`, `dump1090` HTTP 200 client, OS/device entropy and CSV parsers |
| `src/main.rs`, `src/lib.rs` | CLI, `--simulate` gating, embedded scripts, module exports and helpers |
| `src/medium_hal.rs`, `src/rosetta_compiler.rs`, `src/xeno_decoder.rs` | Transport models, signal encoding and matching experiments |
| `src/aegis_sandbox.rs`, `src/protocol_v2.rs`, `src/conjectures.rs` | Simulation limits, verification rules and experimental protocols |

## Update and recovery

Stop monitoring and close all viewers. Save a copy of the existing executable and any session folders you want to keep. Replace the executable at the same path and verify its SHA-256 hash against `SHA256SUMS.txt`. To roll back, close the app and restore the saved copy.
