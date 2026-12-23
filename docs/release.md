**Dedicated software built to probe for alien, extraterrestrial, and otherworldly contact—without fooling yourself.**

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:f97de1883966fdc8218b70110595f9252fed7d13d3365d4dc8e26bf8c04067bb -->

XenoLink Observatory brings radio signal analysis, live space-weather monitoring, sky/sensor verification, and random-bit experiments together in a single local-first desktop app and CLI for Windows and Linux.

Version 0.6.4 improves Sun Watch startup, saved frame freshness and image fallback when a provider reports a future timestamp.

<!-- /coderabbit-ai-generated:v1 -->

## What it does

- **Live Space-Weather & Sun Watch:** Polls six NOAA/NASA feeds once a minute (GOES primary & secondary X-rays, 171 Å extreme-UV solar imagery via NASA SDO with automatic NOAA GOES SUVI fallback, planetary Kp index, ≥10 MeV proton flux, and DSCOVR/RTSW magnetometer `Bt`/`Bz`) with local JSONL logging and SHA-256 frame deduplication.
- **Filterbank HDF5 & Voyager 1 Calibration:** Decodes Blimpy/TurboSETI `.h5` radio waterfalls with multi-peak Doppler de-drifting, or runs the SHA-256 verified Berkeley Voyager 1 carrier calibration reference (`-0.37411 Hz/s`).
- **Narrowband SETI Scan:** Connects to an `rtl_tcp` SDR or reads raw `cu8` I/Q recordings (with optional `--off-source-iq` RFI veto) using a radix-2 FFT waterfall and OLS Doppler drift fit.
- **Field Watch & 3D Aircraft Veto:** Queries a local `dump1090` ADS-B receiver, checks aircraft tracks against sensor sightlines in local ENU coordinates, and fuses multi-sensor telemetry.
- **Hardware Entropy & Blinded Protocols:** Runs live OS CSPRNG, CPU timing jitter, or hardware RNG bias trials, plus two-phase SHA-256-committed sham-blinded observation protocols.
- **OS-Isolated Aegis Sandbox & Quarantine:** Screens arbitrary files for raw-byte entropy and structure without executing them, and runs supported SKI/packet bitstreams inside an OS-confined worker process.
- **Offline Simulation Suite:** Dedicated synthetic benchmarks (`demo` / `--simulate`) to verify every filter and math stage without hardware.

## Standalone desktop downloads

Both desktop builds include the Rust engine, Python, Tk and HDF5 support. No separate Python installation is required.

- **[Windows x64 · XenoLink.exe](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.4/XenoLink.exe)** — save the unsigned executable in a permanent folder and double-click it.
- **[Linux x86_64 · tar.gz](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.4/xenolink-linux-x86_64.tar.gz)** — extract the archive on a desktop Linux system and run the capitalized `XenoLink` launcher. Built on Ubuntu 22.04 for glibc-based systems.

```sh
tar -xzf xenolink-linux-x86_64.tar.gz
./xenolink-linux-x86_64/XenoLink
```

The Linux archive also includes the lowercase `xenolink` CLI. A [Windows CLI ZIP](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.4/xenolink-cli-windows-x86_64.zip) is available separately. Verify your download against [SHA256SUMS.txt](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.4/SHA256SUMS.txt).

## How to use it

1. **Start a Sun Watch:** Open XenoLink, pick a duration (**1–1,440 minutes**) in the Operations Deck, and click **Run Sun Watch**. Switch between **Sun** and **Globe** at any time without interrupting the watch. Click the solar image to open the saved full-resolution frame, or click **Stop** to end early.
2. **Run a calibration check:** Click **Filterbank / Voyager** to verify the de-drifting pipeline against the recorded Voyager 1 carrier, or load your own `.h5` waterfall file.
3. **Connect local hardware or run offline benchmarks:** Use **SETI**, **Field**, **Entropy**, **Sandbox**, or **Quarantine** for live receivers and local files, or click **Sim Suite (Demo)** to exercise all nine verification stages offline. Every panel includes hover tooltips and a plain-English summary after each run.
4. **Use the CLI (optional):** Run `xenolink --help` for all commands (for example `xenolink live 60`, `xenolink voyager`, or `xenolink demo`).

![Sun Watch](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.4/docs/sun.png)

![Geoscape and the operations deck](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.4/docs/geoscape.png)

![Saved solar observations](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.4/docs/solar.png)

Solar imagery courtesy of NASA/SDO (AIA science team) and NOAA/NESDIS GOES SUVI. Space-weather measurements from NOAA SWPC.

![Voyager 1 carrier drift analysis](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.4/docs/voyager.png)

![Offline simulation results](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.4/docs/demo.png)

[User guide](https://github.com/Tralalerotralala-png/XenoLink-Observatory/blob/v0.6.4/README.md) · [Build instructions](https://github.com/Tralalerotralala-png/XenoLink-Observatory/blob/v0.6.4/docs/build.md) · [Verification and limitations](https://github.com/Tralalerotralala-png/XenoLink-Observatory/blob/v0.6.4/docs/review.md)
