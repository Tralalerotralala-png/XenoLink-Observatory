<p align="center">
  <img src="assets/mark.png" width="84" alt="XenoLink"><br>
  <img src="assets/wordmark.png" width="288" alt="XenoLink">
</p>

# XenoLink Observatory

**XenoLink Observatory** is a local-first space-weather monitor and signal-testing workbench for Windows, Linux, and CLI. It polls six live NOAA/NASA solar and geomagnetic feeds, connects directly to `rtl_tcp` SDRs and `dump1090` ADS-B receivers, samples OS or hardware entropy devices, and runs deterministic RFI-veto, triangulation, and spectral-anomaly checks on real I/Q, HDF5 filterbank, and CSV datasets. Optional synthetic benchmarks are included strictly for offline verification (`--simulate` / `demo`).

[**Download XenoLink.exe for Windows x64**](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest/download/XenoLink.exe) · [**Download Linux x86_64 (.tar.gz)**](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest/download/xenolink-linux-x86_64.tar.gz) · [Release notes & checksums](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest) · [Build from source](docs/build.md)

![Active monitoring with GOES readings and an AIA 171 Å solar image](docs/solar.png)

*Solar imagery courtesy of NASA/SDO and the AIA science team. Space-weather feeds from NOAA SWPC.*

## What Each Tool Does

Every panel in the desktop app includes an inline `(?)` hover tooltip matching this table:

| Panel / Tool | Mode | What It Does & What It Achieves |
| :--- | :--- | :--- |
| **Geoscape** | Live / Ref | Status globe & live telemetry overview. Shows active NOAA/NASA space-weather endpoints (`SWPC`, `SDO`), recent run status, and passive observatory reference pins (no decorative radio links). |
| **Solar monitor** | Live | Live 6-feed NOAA/NASA poller. Logs GOES X-rays, SDO 171 A imagery, Kp index, proton flux, and DSCOVR magnetometer data to local JSONL with SHA-256 deduplication. |
| **Filterbank HDF5** (`voyager`) | Real DSP | Decodes any Blimpy/TurboSETI `.h5` waterfall file to measure narrowband Doppler drift, or downloads the SHA-256 verified Berkeley Voyager 1 calibration fixture (`-0.37411 Hz/s`). |
| **SETI scan** | Hardware / File | Narrowband RF candidate & RFI filter. Connects to an `rtl_tcp` SDR, reads raw `cu8` I/Q files (with optional `--off-source-iq` RFI veto), or ingests hit CSVs to detect drifting peaks via radix-2 FFT and veto local interference. |
| **Field watch** | Hardware / File | Multi-sensor anomaly & aircraft veto. Queries a local `dump1090` ADS-B receiver and fuses CSV sensor telemetry to rule out passing aircraft or environmental spikes (CO) before flagging events. |
| **Entropy trials** | Hardware / OS | Live randomness & bias testing. Samples OS CSPRNG (`BCryptGenRandom` / `/dev/urandom`), CPU timing jitter, or a hardware RNG device file to test for statistical bias across paired trials. |
| **Sandbox** | File / TCP | Payload & optical link harness. Runs deterministic SKI combinator payloads or tests a raw TCP optical stream under strict step/memory limits (logical test harness, not an OS sandbox). |
| **Null manifold** | CSV / Offline | Spectral background anomaly scorer. Trains a lightweight beta-VAE on baseline CSV matrices to flag signals whose reconstruction error exceeds calibrated background noise. |
| **Bell witness** | CSV / Offline | Correlation & CHSH inequality checker. Computes the Bell-CHSH S statistic from a trials CSV to test whether paired measurement records violate classical correlation bounds. |
| **Resolution veto** | CSV / Offline | Blended-source & phase-preserving denoiser. Applies unitary denoising and cross-matches high-resolution catalog CSVs to reject false anomalies caused by overlapping background sources. |
| **Quarantine** | File / Offline | Zero-semantics file complexity screen. Measures Shannon entropy, LZ77 compressibility, Zipf slope, and periodicity on any local file without executing or parsing its contents. |
| **Neuro loop** | CSV / Offline | Blinded protocol evaluator. Scores sham-blinded observation telemetry CSVs to test whether active epochs separate statistically from control epochs. |
| **Sim suite** (`demo`) | Offline Only | Regression self-test. Runs all 9 synthetic benchmarks to verify the math pipeline end-to-end without hardware. Outputs are synthetic and never represent live detections. |

## Live Space-Weather Feeds

| Feed | Source & Purpose |
| :--- | :--- |
| **GOES primary & secondary X-rays** | [NOAA SWPC](https://services.swpc.noaa.gov/json/goes/primary/xrays-6-hour.json) 0.1–0.8 nm X-ray flux (W/m²) |
| **SDO AIA 171 Å** | [NASA SDO](https://sdo.gsfc.nasa.gov/assets/img/latest/latest_512_0171.jpg) latest 512 × 512 extreme-UV solar frame (SHA-256 deduplicated) |
| **Planetary Kp index** | [NOAA SWPC](https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json) geomagnetic storm index (0–9) |
| **Integral protons (>=10 MeV)** | [NOAA SWPC](https://services.swpc.noaa.gov/json/goes/primary/integral-protons-1-day.json) GOES solar radiation storm flux |
| **RTSW Magnetometer (`Bt`/`Bz`)** | [NOAA SWPC](https://services.swpc.noaa.gov/json/rtsw/rtsw_mag_1m.json) DSCOVR/ACE interplanetary magnetic field |

## Quick Start (Windows, Linux & CLI)

- **Windows GUI:** Save `XenoLink.exe` in a permanent folder and double-click it (standalone, unsigned — verify `Get-FileHash .\XenoLink.exe -Algorithm SHA256` against `SHA256SUMS.txt`). Session data stays in `%USERPROFILE%\Documents\XenoLink\<UTC session>`.
- **Linux x86_64:** Extract `xenolink-linux-x86_64.tar.gz` (`tar -xzf xenolink-linux-x86_64.tar.gz`). Run `./xenolink-linux-x86_64/xenolink help` for the standalone CLI, or install `python3-tk`, `pillow`, and `psutil` to launch `./xenolink-linux-x86_64/xenolink gui`.
- **CLI usage:** Bare `xenolink` prints help. Real hardware/file inputs are required by default; pass `--simulate` (or run `xenolink demo`) explicitly for offline synthetic benchmarks:
  - `xenolink live 60`
  - `xenolink seti-scan --rtl-tcp 127.0.0.1:1234 --freq-mhz 1420.405751`
  - `xenolink seti-scan --iq-file on.cu8 --off-source-iq off.cu8`
  - `xenolink field-watch --adsb-addr 127.0.0.1:8080 --telemetry-csv sensors.csv`
  - `xenolink entropy-epoch --trials 200 --mode os`
  - `xenolink voyager my_observation.h5` (or omit filename to run the SHA-256 verified Voyager 1 calibration fixture)

## Privacy & Troubleshooting

- No accounts, analytics, or outbound uploads. Only the linked NOAA/NASA feeds (and optional Berkeley calibration download) are contacted over HTTPS.
- Logs and error messages may include local paths; review files before sharing. See [docs/review.md](docs/review.md) for verification scope and limits.

## Support

[Ko-fi](https://ko-fi.com/jukenews) supports general open-source development. Donations are optional and never required.

## License

XenoLink source is available under the [MIT + NO CLAUDE License (`MITNC-1.0`)](LICENSE) — permissive MIT-style terms for everyone except Anthropic, PBC. Bundled components retain their own licenses. See `ThirdPartyNotices.txt` in the release.
