<p align="center">
  <img src="assets/mark.png" width="80" alt=""><br>
  <img src="assets/wordmark.png" width="288" alt="XenoLink">
</p>

# XenoLink Observatory

Watch solar activity on Windows, replay a recorded Voyager 1 signal and explore signal detection in a simulation lab. The solar monitor reads public observations from NOAA and NASA. Voyager uses an archive. The lab has no live radio receiver, transmitter or device controls.

[**Download XenoLink.exe for Windows x64**](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest/download/XenoLink.exe) · [Release notes and checksums](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/latest) · [Build from source](docs/build.md)

![Active monitoring with GOES readings and an AIA 171 Å solar image](docs/solar.png)

*Solar imagery courtesy of NASA/SDO and the AIA science team. X-ray measurements from NOAA SWPC.*

## Start a session

1. Save `XenoLink.exe` in a permanent folder and double-click it. The standalone app includes its runtime. No installer or administrator privileges are needed. The executable is unsigned. Compare `Get-FileHash .\XenoLink.exe -Algorithm SHA256` with the release checksum.
2. Choose **Solar monitor**, set the duration in minutes (1–1440) and select **Start**. Keep the PC awake and online.
3. Look for **Running**, the process ID, time remaining and a recent **Last write**. The viewer refreshes every two seconds. Each run polls immediately and then once per minute through the requested end time. Allow time for the last requests to finish.
4. Select **Stop run** and confirm to end early. Closing the viewer can leave the monitor running. Reopen the same executable to follow the run. There is no automatic restart after reboot.
5. To pin it, right-click the running app on the Windows taskbar and choose **Pin to taskbar**. Keep the file at the same path when updating.

## Read the observations

The sidebar reports whether a monitor is active. The header describes the **selected** session. Use **Session (UTC)** to switch between runs. **View log** shows a snapshot. **Open folder** shows the underlying files.

| Feed | Meaning |
| --- | --- |
| [GOES primary](https://services.swpc.noaa.gov/json/goes/primary/xrays-6-hour.json) and [secondary](https://services.swpc.noaa.gov/json/goes/secondary/xrays-6-hour.json) | Latest 0.1–0.8 nm X-ray flux in W/m². The chart uses new, unflagged observations and leaves gaps for missing minutes. Check contamination flags before interpreting values. |
| [SDO AIA 171 Å](https://sdo.gsfc.nasa.gov/assets/img/latest/latest_512_0171.jpg) | Latest saved 512 × 512 solar frame. Click to open. File update time can differ from the exposure time printed on the image. |

**New** means first seen in this run. **Repeat** means a previously seen satellite timestamp or image digest. **Stale** includes future times, GOES samples over ten minutes old and images over thirty minutes old. A feed **Error** leaves the other feeds running. An image may remain visible after a failed request. Check the timestamps.

![Reviewing seven saved polls while a different monitor is running](docs/history.png)

## Replay Voyager 1

Open **Voyager 1** and choose **Run Voyager 1** to download the [Berkeley SETI recording](https://github.com/UCBerkeleySETI/turbo_seti/tree/3bf61691ca1e6a4cafe773613a760662404ae5c3/voyager_test) (50.5 MB per run). For offline use, save [the original HDF5 file](https://raw.githubusercontent.com/UCBerkeleySETI/turbo_seti/3bf61691ca1e6a4cafe773613a760662404ae5c3/voyager_test/Voyager1.single_coarse.fine_res.h5) and select **Choose HDF5**. Only that exact file passes the SHA-256 check.

The replay masks five center bins, tracks the strongest remaining bin per frame and fits a line to the peak frequencies. The 16 frames give about −0.37411 Hz/s of drift. This is a known spacecraft reference from one archived observation. It cannot establish independent confirmation.

![Voyager 1 replay with frequency drift and fit residual](docs/voyager.png)

## Explore the lab

| Tool | Try it |
| --- | --- |
| SETI scan | Compare minimum SNR 8 and 999. The target is a label on synthetic signals. |
| Field watch | Toggle aircraft match or vary simulated CO to exercise classification. |
| Entropy trials | Compare simulated bits with optional local timing jitter. Neither mode measures a quantum device. |
| Sandbox and Quarantine | Exercise simulated resource limits and mock approvals. These examples provide no security boundary. |
| Null manifold, Bell witness and Resolution veto | Compare synthetic drift recovery, correlation statistics and blended-source rejection. |
| Neuro loop and Full demo | Inspect simulated blinded sessions or run the complete suite. |

![Full demo with simulated results](docs/demo.png)

## Files, privacy and troubleshooting

- Sessions stay in `%USERPROFILE%\Documents\XenoLink\<UTC session>`. Each contains `session.json`, `monitor.jsonl` and images named by their SHA-256 digest. A `complete` marker records a normal finish. A `stop.request` marker requests an early stop. Delete ended session folders to reclaim space.
- The app needs no account. Solar polling and optional archive downloads contact the linked hosts over HTTPS. The app does not upload observations or send analytics. Logs and errors can include local paths. Review them before sharing.
- If **Update overdue** appears, check connectivity, the system clock and the last log entry. Publication delays and repeat values are normal. A sleeping computer misses observations.
- **Inactive session** means the viewer cannot match the session to a running worker and found no completion marker. Choose the latest session or reopen the original executable. Stop all workers before moving, replacing or deleting it.
- For a failed archive check, download a fresh copy of the linked file. For startup problems, check free space, Windows security history and write access to the session folder. [Testing and known limits](docs/review.md).

## Support

[Ko-fi](https://ko-fi.com/jukenews) supports general open-source development. Donations are optional and never required.

## License

XenoLink source is available under the [MIT + NO CLAUDE License (`MITNC-1.0`)](LICENSE) — permissive MIT-style terms for everyone except Anthropic, PBC. Bundled components retain their own licenses. See `ThirdPartyNotices.txt` in the release.
