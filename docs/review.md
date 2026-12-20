# v0.4.0 release review

Windows 11 x64, CPython 3.14.10, Rust 1.100.1. This is a single-user desktop application. Scope covers the Windows build and public source. See [build instructions and recovery steps](build.md) and [privacy and retention](../README.md#files-privacy-and-troubleshooting).

## Security and privacy

| Check | Evidence and limits |
| --- | --- |
| HTTPS, API access, request rate, encryption in transit | [Solar worker](../src/live.py) uses three fixed HTTPS feeds with 15-second socket timeouts and one scheduled poll per minute. [Voyager](../src/voyager.py) uses a pinned HTTPS URL and a 30-second socket timeout. Requests are outbound only. Repeated manual downloads remain possible. |
| Input and form validation | [Desktop](../src/gui.py) checks duration, target, finite nonnegative numeric fields, trial counts, record status, image dimensions and digest filenames. CLI arguments are passed as a list. The Voyager reader verifies the recording digest before opening HDF5. |
| Secrets and environment | No service credentials or environment-specific API keys are required. Packaged workers reset PyInstaller state and inherit the local process environment. The release test used an isolated profile and a system-only PATH. The distribution excludes local settings and observation directories. |
| Authentication, password hashing, account sessions, authorization, roles and deletion | No application accounts or remote operators. Files use the current OS user's permissions. Session folders record observations only. A monitor is matched using process identity and start time. |
| SQL injection, database permissions, indexes and backups | No database or SQL. Local file recovery is covered below. |
| XSS, CSRF, CORS, webhooks, payments | No web renderer, web API, webhooks or checkout. The voluntary support link is external to the app. |
| Local encryption, privacy, retention and terms | No app-level encryption. Files remain until deleted by the user. Protect the Windows account and disk. No hosted service or additional account terms. See the MIT license, third-party notices and source providers for their respective terms. |
| Dependency scanning and licenses | `cargo audit` and `pip-audit` on the packaging environment reported no known vulnerabilities at build time. No external Rust crates. [Notices collector](../tools/notices.py) gathers installed license texts. Scans do not cover every native component or replace a legal review. |

## Reliability and delivery

| Check | Evidence and limits |
| --- | --- |
| Errors and logs | Feed failures are logged independently. Local error details may contain paths. No log uploader. Review files before sharing. |
| Uptime and performance | No hosted uptime target. Viewer refreshes every two seconds and flags overdue writes after 95 seconds. Network and analysis work runs outside the UI thread. No performance benchmark. |
| Cache, pagination and limits | Reads at most 2 MB per solar response and 50,549,228 bytes for Voyager. Repeated images share a filename per session. A normal 24-hour run has at most 4,323 records. Full-session logs are read locally without pagination. Session count and disk use across runs are unbounded. Only open trusted local session folders. |
| Load, staging and production configuration | Single-user local app with no shared server to load test or stage. Packaged smoke tests used an isolated directory. No cloud production configuration. Long-duration stress and high-DPI coverage remain open. |
| CI and deployment | [CI](../.github/workflows/ci.yml) runs Rust tests and Clippy on Linux. Windows packaging and publishing are manual. Required branch protection is unverified. |
| Rollback and recovery | Verified opening a copied seven-poll session in an isolated profile. Release artifacts are checksummed. No prior public version for a binary rollback drill. Back up saved runs before replacing the executable. |

## Verification and user experience

- **Unit and integration** — 18 Rust tests passed, Clippy passed with warnings denied. [Desktop test](../tests/desktop.py) exercised all eleven tools, candidate rejection, aircraft veto, three public feeds and confirmed stop.
- **End to end** — The packaged app displayed an active worker, replayed the downloaded Voyager archive and ran Full demo without developer tools on PATH. A two-minute worker continued after viewer exit and completed three polls with seven new readings, two repeats and no errors.
- **Security checks** — Reviewed published filenames, local path exposure, fixed feed addresses and digest gating. No independent penetration test or code signing. Verify the release checksum before use.
- **Images, loading and empty states** — Multi-size ICO and PNG artwork, bounded solar image display, waiting and running states, tool status and per-feed errors. Keyboard navigation was used in the packaged test. Screen reader and full accessibility testing remain open.
- **Mobile, browser compatibility and SEO** — Native Windows application with no mobile client, browser UI or hosted site.

The remaining checks above are unverified. No external assurance or risk sign-off is implied. Recheck them before a wider platform release or any hosted deployment.
