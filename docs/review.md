# v0.6.3 release review

Windows x64 and Linux x86_64, Rust stable (zero external crates), Python 3.11+ (packaged with CPython 3.14 on both platforms). This is a single-user desktop and CLI application. See [build instructions and recovery steps](build.md) and [privacy and troubleshooting](../README.md#privacy--troubleshooting).

## Security and privacy

| Check | Evidence and limits |
| --- | --- |
| HTTPS, API access, request rate, encryption in transit | [Solar worker](../src/live.py) uses six fixed NOAA/NASA HTTPS feeds (GOES primary/secondary X-rays, SDO AIA 171 A with NOAA GOES SUVI 171 A fallback, Kp, >=10 MeV protons, RTSW magnetometer) with 15-second socket timeouts and one scheduled poll per minute. [Filterbank analyzer](../src/voyager.py) reads local HDF5 files or downloads the pinned Berkeley calibration fixture (30-second timeout, SHA-256 verified). Optional hardware connections use user-selected endpoints and can be unencrypted. Restrict these to trusted networks. Repeated manual downloads remain possible. |
| Input and form validation | [Desktop](../src/gui.py) checks duration, target, finite nonnegative numeric fields, trial counts, record status, image dimensions and digest filenames. CLI arguments are passed as a list. `dump1090` verifies HTTP 200 before parsing. Local HDF5 files support optional `--verify-sha256` / `--verify-voyager`; default downloads always enforce the Voyager SHA-256 digest. |
| Secrets and environment | No service credentials or environment-specific API keys are required. Packaged workers reset PyInstaller state and inherit the local process environment. Distribution archives exclude local settings and observation directories. |
| Authentication, password hashing, account sessions, authorization, roles and deletion | No application accounts or remote operators. Files use the current OS user's permissions. Session folders record observations only. A monitor is matched using process identity and start time. |
| SQL injection, database permissions, indexes and backups | No database or SQL. Local file recovery is covered below. |
| XSS, CSRF, CORS, webhooks, payments | No web renderer, web API, webhooks or checkout. The voluntary support link is external to the app. |
| Local encryption, privacy, retention and terms | No app-level encryption. Files remain until deleted by the user. Protect the OS account and disk. No hosted service or additional account terms. See the `MITNC-1.0` [LICENSE](../LICENSE), third-party notices and source providers for their respective terms. |
| Dependency scanning and licenses | No external Rust crates. [Notices collector](../tools/notices.py) gathers installed Python and Tcl/Tk license texts across Tk versions. Scans do not cover every native component or replace a legal review. |

## Reliability and delivery

| Check | Evidence and limits |
| --- | --- |
| Errors and logs | Feed failures are logged independently. Local error details may contain paths. No log uploader. Review files before sharing. |
| Uptime and performance | No hosted uptime target. Viewer refreshes every two seconds and flags overdue writes after 95 seconds. Network and analysis work runs outside the UI thread. Narrowband I/Q analysis uses an O(N log N) iterative radix-2 Cooley-Tukey FFT. |
| Cache, pagination and limits | Reads at most 2 MB per solar response, 50,549,228 bytes for the default Voyager download, and 512 MB for local HDF5 filterbank files. Repeated images share a filename per session. A normal 24-hour run has at most 8,646 records. Full-session logs are read locally without pagination. Only open trusted local session folders. |
| Load, staging and production configuration | Single-user local app with no shared server to load test or stage. Smoke tests use an isolated temp directory. Long-duration stress and high-DPI coverage remain open. |
| CI and deployment | [CI](../.github/workflows/ci.yml) runs Rust tests, strict Clippy, release build, and Python syntax checks on Linux plus Windows desktop smoke tests on `windows-latest`. [Release](../.github/workflows/release.yml) builds and stages checksummed Windows x64 (`XenoLink.exe`, CLI zip, `ThirdPartyNotices.txt`) and Linux x86_64 (`xenolink-linux-x86_64.tar.gz`) assets on `v*` tags. |
| Rollback and recovery | Release artifacts are checksummed via `SHA256SUMS.txt`. Back up saved session folders before replacing binaries. |

## Verification and user experience

- **Unit and integration** — 32 Rust unit tests plus four integration tests (including `hardware.rs` OS entropy, `rtl_tcp`/radix-2 FFT parity against naive DFT, `dump1090` HTTP 200 and non-200 rejection, and CSV parser suites). Clippy passes with warnings denied. [Desktop test](../tests/desktop.py) exercises all eleven tools, candidate rejection, aircraft veto, classic split-X icon loading, `HelpBadge` tooltip hover lifecycle, and Geoscape rendering.
- **CLI honesty** — Bare `xenolink` prints help. All simulation fallbacks require explicit `--simulate` (or `xenolink demo`). `field-watch --adsb-addr` returns cleanly after the live check instead of falling through into synthetic telemetry.
- **Security checks** — Reviewed published filenames, local path exposure, fixed feed addresses, HTTP 200 checking, and digest gating. No independent penetration test or code signing. Verify release checksums before use.
- **Images, loading and empty states** — Classic split-X multi-size ICO and PNG artwork, honest Geoscape showing only live `SWPC ↔ SDO` links when monitoring, bounded solar image display, filterbank drift summary card, and inline `(?)` tooltips with screen-edge clamping. Screen reader and full accessibility testing remain open.
- **Platform notes** — Both standalone builds include Python, Tk and HDF5. The packaging workflow launches each desktop and runs the embedded engine demo. Hardware tests, full recovery drills and distribution-wide Linux testing remain open. Browser, mobile and SEO checks do not apply to the native application.

No external assurance or risk sign-off is implied. Recheck open items before wider platform distribution or any hosted deployment.
