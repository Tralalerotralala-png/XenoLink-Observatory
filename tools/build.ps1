$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)
$python = "target\package-env\Scripts\python.exe"
if (!(Test-Path $python)) { throw "Create target/package-env and install tools/requirements.txt first." }
$env:RUSTFLAGS = "--remap-path-prefix=$((Get-Location).Path)=."
cargo build --release --locked
if ($LASTEXITCODE) { throw "Rust build failed" }
Copy-Item target/release/xenolink.exe target/engine.exe
& $python -m PyInstaller --noconfirm --onefile --windowed --noupx --name XenoLink --icon "$PWD\assets\xenolink.ico" --distpath dist --workpath target/pyi --specpath target --add-data "$PWD\assets;assets" --add-binary "$PWD\target\engine.exe;." --collect-all hdf5plugin --log-level WARN src/windows.py
if ($LASTEXITCODE) { throw "Package failed" }
Get-FileHash dist/XenoLink.exe | Format-List
