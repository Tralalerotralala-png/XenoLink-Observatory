# Build and test

Use stable Rust with Cargo. The Rust engine has no third-party crate dependencies. Its simulation commands work without Python.

```powershell
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked
cargo install --path . --locked
xenolink --help
```

## CLI

For `live`, install Python 3.11+ as `python` on PATH. For `gui`, include Tk and install Pillow and psutil into that interpreter. The CLI uses uv to run the Voyager analysis with isolated, pinned Python packages. The Windows desktop download already includes the required runtime.

```powershell
python -m pip install Pillow psutil
xenolink gui
xenolink live 30
xenolink voyager
xenolink voyager .\target\voyager.h5
xenolink seti-scan --target PROXCEN --snr 8 --inject-test
xenolink field-watch --adsb-match --co-ppm 0
xenolink entropy-epoch --trials 40 --mode sim
xenolink sandbox-test
xenolink null-manifold
xenolink entangled-litmus
xenolink unitary-veto
xenolink quarantine-test
xenolink neuro-loop
xenolink demo
```

Keep the terminal open for CLI runs. `live` defaults to three minutes. Ctrl+C interrupts a run. The viewer discovers ordinary CLI monitors and its own packaged workers. Use the same copy of the app for the whole session.

## Package a Windows x64 executable

The release used CPython 3.14.10 x64 with Tk 9, uv, stable Rust (MSVC target), Visual Studio C++ build tools and PowerShell 7. Run from the project root in a clean checkout.

```powershell
uv venv --python 3.14 target/package-env
uv pip install --python target/package-env/Scripts/python.exe -r tools/requirements.txt
pwsh -NoProfile -File tools/build.ps1
target/package-env/Scripts/python.exe tools/notices.py
Get-FileHash dist/XenoLink.exe -Algorithm SHA256
```

The notices script expects the standard Windows Python layout with `LICENSE.txt` and `tcl/tk9.0/demos/license.terms`. Use the full path of a python.org installation for `uv venv --python` if necessary. To regenerate the checked-in icons and wordmark, run `target/package-env/Scripts/python.exe tools/brand.py` before building.

## Verification

1. Run the Rust tests and Clippy above. After the release build run `python -B tests/desktop.py` on Windows with the GUI dependencies installed. Add `--network` to start an isolated solar session and test a controlled stop. Voyager is skipped unless the [original recording](https://raw.githubusercontent.com/UCBerkeleySETI/turbo_seti/3bf61691ca1e6a4cafe773613a760662404ae5c3/voyager_test/Voyager1.single_coarse.fine_res.h5) is saved as `target/voyager.h5`.
2. Run `cargo audit` and `uvx pip-audit --path target/package-env/Lib/site-packages`. Review the release notices and the selected files before uploading.
3. Open `dist/XenoLink.exe` without development tools on PATH. Start a short session, verify all three feeds, close the viewer and reopen it. Check the running PID, saved polls and final state. Test Voyager and Full demo. Confirm the taskbar icon and shortcut resolve to the executable.
4. Keep the executable and notices together. Publish the executable checksum with the tagged source. The normal build is checksummed, with no guarantee of byte-for-byte reproduction.

## Source map

| Path | Role |
| --- | --- |
| `src/gui.py`, `src/windows.py` | Tk interface, session discovery and one-file Windows entry point |
| `src/live.py`, `src/voyager.py` | Public feed polling and integrity-checked spacecraft replay |
| `src/main.rs`, `src/lib.rs` | CLI, embedded scripts, module exports and simulation helpers |
| `src/medium_hal.rs`, `src/rosetta_compiler.rs`, `src/xeno_decoder.rs` | Transport models, signal encoding and matching experiments |
| `src/aegis_sandbox.rs`, `src/protocol_v2.rs`, `src/conjectures.rs` | Simulation limits, verification rules and experimental protocols |

## Update and recovery

Stop monitoring and close all viewers. Save a copy of the existing executable and any session folders you want to keep. Replace the executable at the same path and verify its hash. To roll back, close the app and restore the saved copy. To restore data, copy whole UTC session directories back to the session root without merging or overwriting other runs. Reopen the viewer to check the saved records.
