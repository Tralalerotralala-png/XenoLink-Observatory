<p align="center">
  <img src="assets/mark.png" width="84" alt="XenoLink"><br>
  <img src="assets/wordmark.png" width="288" alt="XenoLink">
</p>

# XenoLink Observatory

**Dedicated software built to probe for alien, extraterrestrial, and otherworldly contact—without fooling yourself.**

XenoLink Observatory (`v0.6.4`) is a local-first toolkit for Windows and Linux with a desktop app and a command-line interface. It searches for signs of contact across **three distinct frontiers**—deep-space radio signals, unusual events in the sky and on the ground, and unexpected patterns in streams of random bits.

A promising signal can come from a solar storm, a nearby transmitter, a passing aircraft, or a software artifact. XenoLink helps you check those explanations first. It monitors six live NOAA and NASA space-weather feeds and can use `rtl_tcp` radio receivers and `dump1090` aircraft tracks. You can analyze Blimpy/TurboSETI HDF5 waterfalls, check the analysis against Voyager 1’s recorded radio carrier, test a hardware random number generator for bias, and run two-phase blinded field experiments.

For unfamiliar bitstreams, XenoLink can measure structure and complexity without interpreting a message. Its Aegis sandbox runs supported programs in a separate, OS-restricted process. Optical transmission requires a threshold of cryptographic shares by default. Monitoring never sends an automatic reply.

*Synthetic benchmarks have their own controls, including `--simulate`, `demo`, and dedicated buttons in the desktop app.*

[**Download XenoLink.exe for Windows x64**](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest/download/XenoLink.exe) · [**Download Linux x86_64 (.tar.gz)**](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest/download/xenolink-linux-x86_64.tar.gz) · [Release notes & checksums](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest) · [Build from source](docs/build.md)

## Start a Sun Watch

Geoscape is a mostly decorative globe. Drag it to explore feed locations and observatory landmarks. The highlighted locations show NOAA and NASA feed activity. Reference pins have no live telescope connection.

Choose **1–1,440 minutes** in the Operations Deck and click **Run Sun Watch**. The view switches to the Sun and checks six feeds every minute. Use **Globe** and **Sun** to switch views while the watch continues. **Stop** ends the watch after confirmation. Saved frames show the file time in UTC and a warning when stale.

![Sun Watch with NASA imagery and watch progress](docs/sun.png)

![Geoscape with the operations deck and space-weather measurements](docs/geoscape.png)

[Voyager calibration](docs/voyager.png) · [Simulation suite](docs/demo.png)

![Saved observations with GOES readings and an AIA 171 Å solar image](docs/solar.png)

*Solar imagery courtesy of NASA/SDO and the AIA science team. Space-weather feeds from NOAA SWPC.*

## What Each Tool Does

Every panel, Operations Deck button, live telemetry card, and run button in the desktop app includes a hover tooltip explaining what it does and whether it uses live data, hardware/files, or an offline test — and every completed run appends a **Plain-English Summary (What This Means)** explaining the numbers in everyday terms.

| Panel / Tool | Mode | What It Does & What It Achieves |
| :--- | :--- | :--- |
| **Geoscape** | Live / Ref | Switch between the globe and NASA’s Sun view. Start a watch directly from the Operations Deck. Shows active NOAA/NASA space-weather endpoints (`SWPC`, `SDO`), recent run status, and passive observatory reference pins (no decorative radio links). |
| **Solar monitor** | Live | Live 6-feed NOAA/NASA poller. Logs GOES X-rays, SDO 171 A imagery, Kp index, proton flux, and DSCOVR magnetometer data to local JSONL with SHA-256 deduplication. |
| **Filterbank HDF5** (`voyager`) | Real DSP | Decodes any Blimpy/TurboSETI `.h5` waterfall file with multi-peak de-drifting track search, or downloads the SHA-256 verified Berkeley Voyager 1 calibration fixture (`-0.37411 Hz/s`). |
| **SETI scan** | Hardware / File | Narrowband RF candidate & RFI filter. Connects to an `rtl_tcp` SDR or reads raw `cu8` I/Q files (up to 262,144-pt multi-slice waterfall FFT with DC removal, sub-bin parabolic peak interpolation, OLS Doppler drift, and optional `--off-source-iq` RFI veto). |
| **Field watch** | Hardware / File | Multi-sensor anomaly & 3D ADS-B sightline veto. Queries a local `dump1090` ADS-B receiver, matches aircraft tracks against sensor sightlines in local ENU coordinates, and runs sliding-window multi-modality coincidence fusion. |
| **Entropy trials** | Hardware / OS | Live randomness & bias testing. Defaults to live OS CSPRNG (`BCryptGenRandom` / `/dev/urandom`), with pure monotonic CPU timing jitter (Von Neumann debiased) and persistent hardware RNG device file modes. |
| **Sandbox** (`AegisVm`) | Isolated Worker / TCP | Executes untrusted SKI combinator and `ContactPacket` bitstreams inside an OS-confined child process (`xenolink --aegis-worker` with Linux `setrlimit`/`PR_SET_NO_NEW_PRIVS`/network-namespace unshare or Windows Job Object memory/process caps, arena allocation, and parent kill timeout). Enforces SHA-256 Shamir quorum (`--provision-shares` / `--shares-file`) before optical TCP transmission. |
| **Null manifold** | CSV / Offline | Spectral background anomaly scorer. Trains a min-max normalized β-VAE on arbitrary-scale baseline CSV matrices to flag off-manifold candidates. |
| **Bell witness** | CSV / Offline | Correlation & CHSH inequality checker. Computes the Bell-CHSH $S$ statistic, binomial standard error, and $\sigma$ above the classical bound ($S > 2$ at $\ge 3\sigma$ with $\ge 10$ trials per basis pair). |
| **Resolution veto** | CSV / Offline | Blended-source & phase-preserving denoiser. Uses radix-2 unitary FFT/IFFT with empirical median noise PSD and cross-matches high-resolution catalog CSVs against explicit candidate coordinates. |
| **Quarantine** | File / Offline | Zero-semantics streaming file complexity screen. Measures Shannon entropy, LZ77 compressibility, Zipf slope, and lag-autocorrelation periodicity directly on raw bytes without executing or parsing contents. |
| **Neuro loop** | Two-Phase Blinded CSV | True two-phase sham-blinded protocol: `--register` generates an OS-CSPRNG schedule sealed with SHA-256 before data collection; `--unblind` verifies the commitment and scores the observations CSV. |
| **Sim suite** (`demo`) | Offline Only | Regression self-test. Runs all 9 synthetic benchmarks to verify the math pipeline end-to-end without hardware. Outputs are synthetic and never represent live detections. |

## Live Space-Weather Feeds

| Feed | Source & Purpose |
| :--- | :--- |
| **GOES primary & secondary X-rays** | [NOAA SWPC](https://services.swpc.noaa.gov/json/goes/primary/xrays-6-hour.json) 0.1–0.8 nm X-ray flux (W/m²) |
| **SDO AIA / GOES SUVI 171 Å** | [NASA SDO](https://sdo.gsfc.nasa.gov/assets/img/latest/latest_512_0171.jpg) 512 × 512 extreme-UV solar frame with automatic [NOAA GOES SUVI 171 Å](https://services.swpc.noaa.gov/images/animations/suvi/primary/171/latest.png) fallback when SDO is delayed (SHA-256 deduplicated) |
| **Planetary Kp index** | [NOAA SWPC](https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json) geomagnetic storm index (0–9) |
| **Integral protons (>=10 MeV)** | [NOAA SWPC](https://services.swpc.nasa.gov/json/goes/primary/integral-protons-1-day.json) GOES solar radiation storm flux |
| **RTSW Magnetometer (`Bt`/`Bz`)** | [NOAA SWPC](https://services.swpc.nasa.gov/json/rtsw/rtsw_mag_1m.json) DSCOVR/ACE interplanetary magnetic field |

## Quick Start (Windows, Linux & CLI)

- **Windows GUI:** Save `XenoLink.exe` in a permanent folder and double-click it (standalone, unsigned — verify `Get-FileHash .\XenoLink.exe -Algorithm SHA256` against `SHA256SUMS.txt`). Session data stays in `%USERPROFILE%\Documents\XenoLink\<UTC session>` (override anywhere with `XENOLINK_DATA_DIR`; Linux defaults to `$XDG_DATA_HOME/xenolink` unless `~/Documents/XenoLink` already exists).
- **Linux x86_64** — Extract `xenolink-linux-x86_64.tar.gz` and run `./xenolink-linux-x86_64/XenoLink` on a glibc desktop system (built on Ubuntu 22.04). The capitalized launcher bundles Python, Tk and the analysis libraries. The lowercase `xenolink` executable is the CLI.
- **CLI usage:** Bare `xenolink` prints help. Real hardware/file inputs are required by default; pass `--simulate` (or run `xenolink demo`) explicitly for offline synthetic benchmarks:
  - `xenolink live 60`
  - `xenolink seti-scan --rtl-tcp 127.0.0.1:1234 --freq-mhz 1420.405751 --fft-size 65536 --slices 8`
  - `xenolink seti-scan --iq-file on.cu8 --off-source-iq off.cu8 --fft-size 65536`
  - `xenolink field-watch --adsb-addr 127.0.0.1:8080 --station-lat 20.67 --station-lon -101.35 --telemetry-csv sensors.csv`
  - `xenolink entropy-epoch --trials 200 --epochs 5 --mode os`
  - `xenolink sandbox-test --bits-file candidate.bin`
  - `xenolink sandbox-test --provision-shares custodian_shares.txt --threshold 3 --total 5`
  - `xenolink neuro-loop --register --trials 20 --out schedule.txt`
  - `xenolink neuro-loop --unblind --schedule schedule.txt --obs-csv field_obs.csv`
  - `xenolink voyager my_observation.h5` (or omit filename to run the SHA-256 verified Voyager 1 calibration fixture)

## Privacy & Troubleshooting

- No accounts, analytics, or outbound uploads. Public feeds and the optional Berkeley recording use HTTPS. Optional receiver, aircraft and optical connections can use unencrypted TCP or HTTP. Use trusted endpoints.
- Logs and error messages may include local paths; review files before sharing. See [docs/review.md](docs/review.md) for verification scope and limits.

## Support

[Ko-fi](https://ko-fi.com/jukenews) supports general open-source development. Donations are optional and never required.

- **[GoFundMe](https://gofund.me/267a0abd9)** — help me pay for my medical bills (optional and never required).

## License

XenoLink source is available under the [MIT + NO CLAUDE License (`MITNC-1.0`)](LICENSE) — permissive MIT-style terms for everyone except Anthropic, PBC. Bundled components retain their own licenses. See `ThirdPartyNotices.txt` in the release.
