"""XenoLink desktop observatory — Real space-weather telemetry, live hardware drivers & Geoscape.
Runs with python -P or through xenolink gui.
"""

import ctypes
import datetime as dt
import io
import json
import math
import os
import queue
import re
import statistics
import subprocess as sp
import sys
import threading
import time
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox, ttk

import psutil
from PIL import Image

try:
    import winsound
except ImportError:
    winsound = None

FROZEN = getattr(sys, "frozen", False)


def asset_bytes(name):
    if "embedded" in globals() and name in globals()["embedded"]:
        return globals()["embedded"][name]
    base = Path(sys._MEIPASS) if FROZEN else Path(__file__).resolve().parents[1]
    return (base / "assets" / name).read_bytes()


def brand(name):
    return Image.open(io.BytesIO(asset_bytes(name)))


def tk_photo(image):
    """Use Tk's PNG decoder even when Pillow lacks its optional Tk extension."""
    with io.BytesIO() as buffer:
        image.save(buffer, format="PNG", compress_level=1)
        return tk.PhotoImage(data=buffer.getvalue(), format="png")


def apply_dark_titlebar(win):
    """Apply Windows 11/10 dark obsidian title bar & border via DWM API."""
    if sys.platform != "win32":
        return
    try:
        win.update_idletasks()
        hwnd = ctypes.windll.user32.GetParent(win.winfo_id()) or win.winfo_id()
        dwm = ctypes.windll.dwmapi.DwmSetWindowAttribute
        dark = ctypes.c_int(1)
        rc = dwm(hwnd, 20, ctypes.byref(dark), ctypes.sizeof(dark))
        if rc != 0:
            dwm(hwnd, 19, ctypes.byref(dark), ctypes.sizeof(dark))
        # COLORREF is 0x00BBGGRR
        cap = ctypes.c_int(0x00100B06)   # #060b10
        txt = ctypes.c_int(0x00FAF4E9)   # #e9f4fa
        bdr = ctypes.c_int(0x004C3A1E)   # #1e3a4c
        dwm(hwnd, 35, ctypes.byref(cap), ctypes.sizeof(cap))
        dwm(hwnd, 36, ctypes.byref(txt), ctypes.sizeof(txt))
        dwm(hwnd, 34, ctypes.byref(bdr), ctypes.sizeof(bdr))
    except Exception:
        pass


def _draw_blade(canvas, x1, y1, x2, y2, width, color, tip_ratio=1.35):
    """Draw a beveled Yautja laser-blade polygon on a Tk Canvas."""
    dx, dy = x2 - x1, y2 - y1
    length = math.hypot(dx, dy)
    if length < 0.5:
        return
    ux, uy = dx / length, dy / length
    nx, ny = -uy, ux
    hw = width * 0.5
    tip = min(hw * tip_ratio, length * 0.34)
    pts = [
        x1, y1,
        x1 + ux * tip + nx * hw, y1 + uy * tip + ny * hw,
        x2 - ux * tip + nx * hw, y2 - uy * tip + ny * hw,
        x2, y2,
        x2 - ux * tip - nx * hw, y2 - uy * tip - ny * hw,
        x1 + ux * tip - nx * hw, y1 + uy * tip - ny * hw,
    ]
    canvas.create_polygon(*pts, fill=color, outline="")


def flare_class(flux):
    if flux >= 1e-4:
        return f"X{flux / 1e-4:.1f}"
    if flux >= 1e-5:
        return f"M{flux / 1e-5:.1f}"
    if flux >= 1e-6:
        return f"C{flux / 1e-6:.1f}"
    if flux >= 1e-7:
        return f"B{flux / 1e-7:.1f}"
    return f"A{flux / 1e-8:.1f}"


def resolve_home():
    override = os.environ.get("XENOLINK_DATA_DIR", "").strip()
    if override:
        return Path(override).expanduser()
    if sys.platform == "win32":
        return Path.home() / "Documents" / "XenoLink"
    legacy = Path.home() / "Documents" / "XenoLink"
    if legacy.exists():
        return legacy
    xdg = os.environ.get("XDG_DATA_HOME", "").strip()
    base = Path(xdg).expanduser() if xdg else Path.home() / ".local" / "share"
    return base / "xenolink"


HOME = resolve_home()

# Tactical dark obsidian palette
BG = "#060b10"
PANEL = "#0b141d"
PANEL_ALT = "#0f1c28"
BAR = "#132333"
LINE = "#1e3a4c"
LINE_HI = "#2c5873"
INK = "#e9f4fa"
DIM = "#7fa3b8"
CYAN = "#38d9f5"
BLUE = "#5eb8ff"
GOLD = "#ffb84d"
MINT = "#4cf0a8"
RED = "#ff5252"
FONT = "Segoe UI" if sys.platform == "win32" else "DejaVu Sans"
MONO = "Consolas" if sys.platform == "win32" else "DejaVu Sans Mono"


def open_path(path):
    """Open a local folder or image using the platform default handler."""
    target = str(path)
    if sys.platform == "win32":
        os.startfile(target)
    elif sys.platform == "darwin":
        sp.Popen(["open", target])
    else:
        sp.Popen(["xdg-open", target])

FEEDS = ("primary", "secondary", "SDO", "kp", "proton", "mag")
SOLAR_FRAME_MAX_AGE = 2700
SOLAR_CLOCK_SKEW = 300
SOLAR_CORE_FEEDS = ("primary", "secondary", "SDO")

TOOLS = {
    "voyager": (
        "Filterbank HDF5",
        "Analyze any Blimpy/TurboSETI .h5 waterfall file for narrowband Doppler drift, or run the SHA-256 verified Berkeley Voyager 1 calibration fixture.",
    ),
    "seti-scan": (
        "SETI scan",
        "Real narrowband search via RTL-TCP SDR, cu8 I/Q file (optional off-source I/Q RFI veto), or hits CSV — or explicit --simulate benchmark.",
    ),
    "field-watch": (
        "Field watch",
        "Real ADS-B dump1090 check and multi-sensor CSV telemetry fusion — or explicit --simulate benchmark.",
    ),
    "entropy-epoch": (
        "Entropy trials",
        "Run paired entropy trials using live OS CSPRNG (BCryptGenRandom / /dev/urandom), CPU timing jitter, hardware device file, or PRNG simulation.",
    ),
    "sandbox-test": (
        "Sandbox",
        "Execute untrusted SKI/Rosetta payloads inside an OS-confined worker process (rlimit/Job Object), transmit over optical TCP with Shamir share quorum, or run the offline benchmark.",
    ),
    "null-manifold": (
        "Null manifold",
        "Train the β-VAE null manifold on real background/candidate CSV matrices, or run the synthetic hopping-drift benchmark (--simulate).",
    ),
    "entangled-litmus": (
        "Bell witness",
        "Compute Bell-CHSH S witness from a real trials CSV, or run the synthetic PAP vs. DAT litmus benchmark (--simulate).",
    ),
    "unitary-veto": (
        "Resolution veto",
        "Run unitary phase-preserving denoising and catalog cross-match on real CSVs, or run the synthetic WISE/VLASS benchmark (--simulate).",
    ),
    "quarantine-test": (
        "Quarantine",
        "Screen a real payload file with zero-semantics metrics (H, LZ77, Zipf, periodicity), or run the example payload (--simulate).",
    ),
    "neuro-loop": (
        "Neuro loop",
        "Evaluate blinded observation telemetry CSV, or run the synthetic sham-blinded benchmark (--simulate).",
    ),
    "demo": (
        "Sim suite",
        "Run all 9 offline verification benchmarks. All detections and numbers in this suite are synthetic (never trigger live alarms).",
    ),
}

# Simplified continent polylines (lat, lon in degrees) for orthographic 3D globe
CONTINENTS = [
    [
        (70, -162), (71, -140), (69, -120), (65, -95), (60, -80), (54, -57),
        (46, -60), (42, -70), (35, -75), (25, -80), (29, -85), (29, -95),
        (22, -97), (20, -87), (15, -84), (9, -78), (8, -83), (15, -93),
        (20, -105), (24, -110), (32, -117), (40, -124), (49, -125), (56, -135),
        (60, -148), (58, -162), (65, -168), (70, -162),
    ],
    [
        (60, -45), (65, -38), (75, -18), (82, -25), (82, -55), (75, -68),
        (67, -53), (60, -45),
    ],
    [
        (11, -74), (10, -62), (4, -52), (-2, -40), (-9, -35), (-18, -39),
        (-25, -48), (-35, -53), (-44, -64), (-54, -67), (-55, -72), (-46, -75),
        (-33, -72), (-18, -71), (-5, -81), (5, -77), (11, -74),
    ],
    [
        (36, -9), (43, -9), (48, -4), (51, 2), (55, 8), (58, 6), (64, 10),
        (70, 20), (70, 30), (66, 40), (60, 30), (54, 24), (46, 30), (41, 28),
        (38, 24), (40, 18), (44, 12), (40, 16), (38, 13), (44, 8), (43, 3),
        (36, -5), (36, -9),
    ],
    [(50, -5), (53, -3), (58, -5), (58, -2), (53, 1), (50, 0), (50, -5)],
    [
        (35, -6), (36, 10), (32, 15), (31, 32), (22, 37), (12, 44), (11, 51),
        (2, 45), (-10, 40), (-24, 35), (-34, 24), (-34, 18), (-22, 14),
        (-12, 13), (-3, 9), (5, 9), (5, -4), (10, -15), (20, -17), (30, -10),
        (35, -6),
    ],
    [(-12, 49), (-18, 49), (-25, 47), (-25, 44), (-16, 46), (-12, 49)],
    [
        (41, 28), (46, 38), (55, 45), (66, 40), (70, 60), (73, 95), (72, 135),
        (67, 175), (60, 165), (54, 142), (45, 136), (38, 129), (32, 121),
        (22, 114), (18, 108), (11, 109), (9, 102), (16, 97), (22, 91),
        (16, 81), (8, 77), (20, 72), (25, 62), (24, 57), (13, 44), (22, 38),
        (31, 33), (36, 36), (41, 28),
    ],
    [(31, 130), (35, 136), (38, 140), (43, 145), (44, 141), (36, 133), (31, 130)],
    [
        (-12, 131), (-14, 136), (-12, 142), (-20, 149), (-28, 153), (-37, 150),
        (-38, 141), (-33, 135), (-34, 115), (-22, 114), (-16, 123), (-12, 131),
    ],
    [(-35, 173), (-41, 175), (-46, 168), (-42, 171), (-35, 173)],
    [
        (-72, -180), (-70, -120), (-72, -65), (-68, -20), (-70, 30), (-68, 90),
        (-71, 150), (-72, 180),
    ],
]

# Live endpoints actually polled by XenoLink vs. passive reference observatories (no fake links).
LIVE_STATION_CODES = {"SWPC", "SDO"}
STATIONS = [
    ("SWPC", "NOAA Boulder (Live)", 40.01, -105.27, GOLD),
    ("SDO", "NASA GSFC (Live)", 38.99, -76.85, GOLD),
    ("GBT", "Green Bank (Ref)", 38.43, -79.84, DIM),
    ("DSN-G", "Goldstone (Ref)", 35.43, -116.89, DIM),
    ("DSN-M", "Madrid (Ref)", 40.43, -4.25, DIM),
    ("DSN-C", "Canberra (Ref)", -35.40, 148.98, DIM),
    ("PKES", "Parkes (Ref)", -33.00, 148.26, DIM),
    ("JODRL", "Jodrell Bank (Ref)", 53.24, -2.31, DIM),
    ("ALMA", "Atacama (Ref)", -23.02, -67.75, DIM),
]

# Only connect genuinely polled space-weather endpoints when the live monitor is running.
TOOL_LINKS = {
    "live": [("SWPC", "SDO")],
}

TOOL_HELP = {
    "geoscape": "Status globe & live telemetry overview.\n\nShows active NOAA/NASA space-weather endpoints (SWPC, SDO), recent run status, passive observatory reference pins, and lets you toggle straight to the live NASA SDO Sun view.",
    "live": "Live 6-feed NOAA/NASA poller.\n\nLogs GOES X-rays, SDO 171 A imagery, Kp index, proton flux, and DSCOVR magnetometer data to local JSONL with SHA-256 deduplication.",
    "voyager": "HDF5 filterbank & calibration analyzer.\n\nDecodes any Blimpy/TurboSETI .h5 waterfall file to measure narrowband Doppler drift, or downloads the SHA-256 verified Voyager 1 calibration fixture (-0.37411 Hz/s).",
    "seti-scan": "Narrowband RF candidate & RFI filter.\n\nConnects to an rtl_tcp SDR, reads raw cu8 I/Q files (with optional off-source I/Q RFI veto), or ingests hit CSVs to detect drifting peaks via radix-2 FFT and veto local interference.",
    "field-watch": "Multi-sensor anomaly & aircraft veto.\n\nQueries a local dump1090 ADS-B receiver and fuses CSV sensor telemetry to rule out passing aircraft or environmental spikes (CO) before flagging events.",
    "entropy-epoch": "Live randomness & bias testing.\n\nSamples OS CSPRNG (BCryptGenRandom / /dev/urandom), CPU timing jitter, or a hardware RNG device file to test for statistical bias across paired trials.",
    "sandbox-test": "OS-isolated payload VM & optical link.\n\nExecutes untrusted SKI/Rosetta payloads inside a confined child worker (Linux rlimit/no_new_privs/netns, Windows Job Object) and enforces Shamir quorum for optical TCP.",
    "null-manifold": "Spectral background anomaly scorer.\n\nTrains a lightweight beta-VAE on baseline CSV matrices to flag signals whose reconstruction error exceeds calibrated background noise.",
    "entangled-litmus": "Correlation & CHSH inequality checker.\n\nComputes the Bell-CHSH S statistic from a trials CSV to test whether paired measurement records violate classical correlation bounds.",
    "unitary-veto": "Blended-source & phase-preserving denoiser.\n\nApplies unitary denoising and cross-matches high-resolution catalog CSVs to reject false anomalies caused by overlapping background sources.",
    "quarantine-test": "Zero-semantics file complexity screen.\n\nMeasures Shannon entropy, LZ77 compressibility, Zipf slope, and periodicity on any local file without executing or parsing its contents.",
    "neuro-loop": "Blinded protocol evaluator.\n\nScores sham-blinded observation telemetry CSVs to test whether active epochs separate statistically from control epochs.",
    "demo": "Offline regression self-test.\n\nRuns all 9 synthetic benchmarks to verify the math pipeline end-to-end without hardware. Outputs are synthetic and never represent live detections.",
}

# Clearly separated REAL/LIVE vs LAB/SIM quick actions
QUICK_ACTIONS = [
    ("voyager", "✦ FILTERBANK / VOYAGER", True),
    ("entropy-os", "⚡ OS ENTROPY (LIVE)", False),
    ("entropy-jitter", "◈ CPU JITTER (LIVE)", False),
    ("open-live", "◉ SOLAR & SPACE VIEW", False),
    ("demo", "▶ SIM SUITE (DEMO)", False),
    ("seti-scan", "◈ SETI (OPEN LAB)", False),
    ("field-watch", "◇ FIELD (OPEN LAB)", False),
    ("null-manifold", "◎ NULL MANIFOLD", False),
    ("sandbox-test", "⬡ SANDBOX", False),
    ("quarantine-test", "⛨ QUARANTINE", False),
]


def start_of(folder):
    return (
        dt.datetime.strptime(folder.name, "%Y%m%dT%H%M%S%fZ")
        .replace(tzinfo=dt.UTC)
        .timestamp()
    )


def active():
    """Match old CLI sessions by parent command and worker start time, independent of PID files."""
    found = []
    for p in psutil.process_iter(["name"]):
        if (p.info["name"] or "").lower() not in (
            "xenolink.exe",
            "xenolink",
            Path(sys.executable).name.lower() if FROZEN else "",
        ):
            continue
        try:
            args = p.cmdline()
            if args[1:2] == ["--solar-worker"] and len(args) == 3:
                # A one-file app has a bootloader and a worker. Only the worker
                # owns a session. Reconnect by PID and start time across upgrades.
                candidate = (p, int(args[2]), p.create_time())
                if 1 <= candidate[1] <= 1440 and any(
                    match(folder, [candidate]) for folder in HOME.iterdir()
                    if re.fullmatch(r"\d{8}T\d{12}Z", folder.name)
                    and (folder / "session.json").is_file()
                ):
                    found.append(candidate)
                continue
            if args[1:2] != ["live"]:
                continue
            for child in p.children():
                if not child.name().lower().startswith("python"):
                    continue
                cmd = child.cmdline()
                if cmd[1:3] == ["-I", "-c"] and "monitor.jsonl" in cmd[3]:
                    found.append(
                        (
                            child,
                            int(args[2]) if len(args) > 2 else 3,
                            child.create_time(),
                        )
                    )
        except (psutil.Error, ValueError, IndexError, OSError):
            continue
    return found


def match(folder, workers):
    if not folder:
        return None
    stamp = start_of(folder)
    candidates = [w for w in workers if -0.1 <= stamp - w[2] < 5]
    if (folder / "session.json").is_file():
        try:
            pid = json.loads((folder / "session.json").read_text())["pid"]
            candidates = [w for w in candidates if w[0].pid == pid]
        except (OSError, ValueError, KeyError, TypeError):
            return None
    return candidates[0] if len(candidates) == 1 else None


def load_rows(folder):
    rows, bad = [], 0
    with (folder / "monitor.jsonl").open("rb") as stream:
        for line in stream:
            if not line.endswith(b"\n"):
                continue
            try:
                r = json.loads(line)
                if not isinstance(r, dict) or not isinstance(r.get("poll"), int):
                    raise TypeError
                if r["feed"] not in FEEDS or r["status"] not in (
                    "new",
                    "repeat",
                    "stale",
                    "error",
                ):
                    raise ValueError
                r["t"] = dt.datetime.fromisoformat(r["checked"]).timestamp()
                if r["status"] != "error":
                    r["sample"] = dt.datetime.fromisoformat(r["stamp"]).timestamp()
                    feed = r["feed"]
                    if feed in ("primary", "secondary"):
                        f = float(r["data"]["flux"])
                        if not math.isfinite(f) or f <= 0:
                            raise ValueError
                        r["data"]["flux"] = f
                    elif feed == "SDO":
                        if not re.fullmatch("[0-9a-f]{64}", r["data"]["sha256"]):
                            raise ValueError
                    elif feed == "kp":
                        kp = float(r["data"]["kp"])
                        if not math.isfinite(kp) or not 0.0 <= kp <= 9.0:
                            raise ValueError
                        r["data"]["kp"] = kp
                    elif feed == "proton":
                        pf = float(r["data"]["flux"])
                        if not math.isfinite(pf) or pf < 0.0:
                            raise ValueError
                        r["data"]["flux"] = pf
                    elif feed == "mag":
                        bt = float(r["data"]["bt"])
                        bz = float(r["data"]["bz_gsm"])
                        if not (math.isfinite(bt) and math.isfinite(bz)):
                            raise ValueError
                        r["data"]["bt"] = bt
                        r["data"]["bz_gsm"] = bz
                rows.append(r)
            except (ValueError, KeyError, TypeError, OverflowError, OSError):
                bad += 1
    return rows, bad


def clock(t):
    return time.strftime("%H:%M:%S", time.gmtime(t))


def duration(s):
    return (
        time.strftime("%H:%M:%S", time.gmtime(max(0, s))) if s < 86400 else "24:00:00"
    )


def label(parent, text="", size=10, color=INK, bold=False, mono=False, **kw):
    return tk.Label(
        parent,
        text=text,
        font=(MONO if mono else FONT, size, "bold" if bold else "normal"),
        bg=parent["bg"],
        fg=color,
        anchor="w",
        **kw,
    )


def button(parent, text, fn, accent=False, danger=False):
    bg = GOLD if accent else (RED if danger else BAR)
    fg = BG if (accent or danger) else INK
    return tk.Button(
        parent,
        text=text,
        command=fn,
        bg=bg,
        fg=fg,
        activebackground=CYAN if not danger else GOLD,
        activeforeground=BG,
        relief="flat",
        bd=0,
        padx=12,
        pady=6,
        font=(FONT, 9, "bold"),
        cursor="hand2",
        highlightthickness=1,
        highlightbackground=GOLD if accent else (RED if danger else LINE),
        highlightcolor=CYAN,
        disabledforeground="#587082",
    )


def box(parent, bg=PANEL, border=None, **kwargs):
    if border:
        kwargs.setdefault("highlightthickness", 1)
        kwargs.setdefault("highlightbackground", border)
    return tk.Frame(parent, bg=bg, **kwargs)


def explain_result(key, raw_output, is_live=False, rc=0):
    """Return a concise, plain-English interpretation of what a tool run found."""
    src_note = (
        "REAL / LIVE DATA — computed from your hardware, files, OS entropy, or live feeds."
        if is_live
        else "OFFLINE SELF-TEST (SIMULATION) — synthetic data used only to verify the software math (not a real detection)."
    )
    if rc != 0:
        err_line = next(
            (ln.strip() for ln in raw_output.splitlines() if "Error:" in ln or "ERROR" in ln or "Failed" in ln),
            "The command exited with an error before completing.",
        )
        return (
            f"\n{'─' * 62}\n"
            f"PLAIN-ENGLISH SUMMARY (WHAT THIS MEANS)\n"
            f"• Source: {src_note}\n"
            f"• Status: Could not finish ({err_line[:160]}).\n"
            f"• Next step: Double-check your selected file, address, or input values and try again.\n"
        )

    lines = [f"• Source: {src_note}"]
    t = raw_output

    if key == "voyager":
        m_dr = re.search(r"drift\s*([+-]?[\d.]+)\s*Hz/s", t, re.I)
        m_res = re.search(r"max residual\s*([\d.]+)\s*Hz", t, re.I)
        is_cal = "Voyager 1 calibration fixture" in t
        if m_dr:
            drift = float(m_dr.group(1))
            lines.append(
                f"• Finding: Tracked a steady narrowband radio carrier drifting at {drift:+.4f} Hz/s"
                + (f" (max wobble {m_res.group(1)} Hz)." if m_res else ".")
            )
            lines.append(
                "• Meaning: "
                + (
                    "That matches the known reference recording from NASA's Voyager 1 probe — this confirms your signal-tracking pipeline is working accurately (it is a calibration file, not a new discovery)."
                    if is_cal
                    else "A tight residual means one consistent transmitter is slowly shifting pitch due to motion between Earth and the source (Doppler shift), like a passing siren. Next step: compare against an off-target recording to rule out local interference."
                )
            )
        else:
            lines.append("• Meaning: Finished reading the radio waterfall file. See the line above for frequency and drift measurements.")

    elif key == "seti-scan":
        promoted = len(re.findall(r"PromotedSignalOfInterest", t))
        vetoed = len(re.findall(r"Rejected\w+", t))
        m_peaks = re.search(r"->\s*(\d+)\s*peak\(s\)", t)
        if m_peaks:
            lines.append(f"• Finding: Found {m_peaks.group(1)} sharp radio spike(s) standing out above background noise ({promoted} passed all filters, {vetoed} rejected).")
        else:
            lines.append(f"• Finding: {promoted} signal(s) passed every interference filter; {vetoed} were rejected as likely noise or local radio interference.")
        if promoted > 0 and is_live:
            lines.append("• Meaning: One or more peaks stayed narrow, drifted slowly, and weren't matched to your off-source interference scan. Treat this as a candidate for independent follow-up — not confirmation.")
        elif promoted > 0:
            lines.append("• Meaning: In this synthetic test, the filter correctly kept the fake test signal and threw out the interference lookalike. This proves the filter logic works.")
        else:
            lines.append("• Meaning: No unusual sky candidates survived the checks. Everything looked like normal noise, stationary local electronics, or known interference.")

    elif key == "field-watch":
        m_sig = re.search(r"MultiSensorFusion:\s*(\w+)\s*\(([\d.]+)", t)
        if "BackgroundOrVetoed" in t:
            why = "an aircraft transponder (ADS-B) or elevated carbon monoxide (CO >= 9 ppm)" if ("ADS-B" in t or "carbon monoxide" in t.lower()) else "weak/uncorrelated sensor readings"
            lines.append(f"• Finding: Event vetoed / classified as background ({why}).")
            lines.append("• Meaning: Nothing unusual here — the system ruled out an ordinary explanation before raising an alarm.")
        elif m_sig and m_sig.group(1) == "ScientificAnomaly5Sigma":
            lines.append(f"• Finding: Multiple independent sensors spiked at the exact same moment ({m_sig.group(2)}σ combined strength).")
            lines.append("• Meaning: 5σ means less than a 1-in-3.5-million chance of random coincidence in normal noise. Check environmental notes and cross-check with nearby stations before drawing conclusions.")
        elif m_sig:
            lines.append(f"• Finding: Result tier is {m_sig.group(1)} ({m_sig.group(2)}σ).")
            lines.append("• Meaning: Mild or single-sensor blip — interesting to log, but not strong enough on its own to call an anomaly.")
        elif "ADS-B" in t:
            lines.append("• Finding: Polled the live local aircraft receiver (dump1090).")
            lines.append("• Meaning: Now XenoLink knows which planes are overhead so it won't mistake them for unexplained sky events.")

    elif key == "entropy-epoch":
        m_z = re.search(r"Corr Z:\s*([+-]?[\d.]+)", t)
        m_ctrl = re.search(r"Control Z:\s*([+-]?[\d.]+)", t)
        m_sd = re.search(r"trial_SD:\s*([\d.]+)/([\d.]+)", t)
        cal_failed = "cal_ok: false" in t.lower()
        sig = ">=5σ: true" in t.lower()
        if m_z:
            z = float(m_z.group(1))
            cz = float(m_ctrl.group(1)) if m_ctrl else 0.0
            sd_note = (
                f" | Trial SD = {m_sd.group(1)}/{m_sd.group(2)}" if m_sd else ""
            )
            bad_ctrl = cal_failed or abs(cz) >= 3.0 or (abs(z) >= 5.0 and not sig)
            lines.append(
                f"• Finding: Active Z-score = {z:+.2f} | Control Z-score = {cz:+.2f}{sd_note} | 5σ anomaly = {'YES' if sig else 'NO'}."
            )
            if sig:
                meaning = (
                    "This calibrated run crossed 5σ while the parallel control stayed quiet — "
                    "still verify hardware cabling/temperature and replicate with a single fresh pre-registered long epoch before drawing conclusions."
                )
            elif bad_ctrl:
                meaning = (
                    "CONTROL / CALIBRATION FAILURE — the control stream or within-trial variance drifted far outside healthy randomness "
                    "(common with coarse CPU timing jitter). Discard this run; use OS CSPRNG or a calibrated hardware RNG device instead."
                )
            else:
                meaning = (
                    "Think of Z-score like coin-flip luck. Between -2 and +2 is normal randomness; 5+ is wildly unlikely by chance. "
                    "Both active and control streams behaved normally with no statistically significant bias."
                )
            lines.append("• Meaning: " + meaning)

    elif key == "sandbox-test":
        m_iso = re.search(r"isolation=([^\s\)]+)", t)
        iso_txt = m_iso.group(1) if m_iso else "unknown"
        if "provisioned" in t.lower():
            lines.append("• Finding: Generated real 3-of-5 Shamir custodian shares using your OS cryptographic RNG.")
            lines.append("• Meaning: No single person can unlock transmission alone — any 3 shares must agree mathematically (verified by SHA-256). Hand each share to a separate trusted person and delete the master file.")
        elif "Hostile Omega bomb" in t and "execution terminated" in t:
            lines.append(f"• Finding: A benign logic program ran cleanly AND an infinite-loop attack ('Omega bomb') was forcibly halted inside {iso_txt}.")
            lines.append("• Meaning: Aegis really ran untrusted payloads inside a separate locked-down OS worker process (with memory, CPU, process-spawn, and UI limits) so malicious logic could not freeze or escape into XenoLink.")
        elif "Rejected" in t or "halted" in t.lower():
            lines.append(f"• Finding: The payload was stopped or rejected by the isolated sandbox ({iso_txt}).")
            lines.append("• Meaning: Safety limits worked — either the input wasn't valid SKI/Rosetta code or it tried to use too much memory, steps, or nesting depth.")
        elif "Transmitted" in t:
            lines.append("• Finding: Quorum check passed and data was sent over the optical TCP link.")
            lines.append("• Meaning: At least the required number of valid custodian shares matched the SHA-256 lock, so transmission was authorized.")
        else:
            lines.append(f"• Finding: Payload executed inside isolated worker ({iso_txt}).")
            lines.append("• Meaning: The logic reduced cleanly within strict step, memory, and time caps without touching the main app.")

    elif key == "null-manifold":
        anoms = len(re.findall(r"anomaly=true", t, re.I))
        lines.append(f"• Finding: Scored data against the learned baseline; flagged {anoms} off-manifold outlier(s).")
        lines.append(
            "• Meaning: The model learns what 'normal background noise' looks like. A low score means it blends into normal noise; a high score flagged as 'anomaly=true' means the pattern looks genuinely different from the baseline you provided."
        )

    elif key == "entangled-litmus":
        m_s = re.search(r"S=([\d.]+)", t)
        viol = "bell_violated=true" in t.lower() or "violated=true" in t.lower()
        if m_s:
            s = float(m_s.group(1))
            lines.append(f"• Finding: Bell-CHSH S = {s:.3f} (classical physics max is 2.000) | Violated = {'YES' if viol else 'NO'}.")
            lines.append(
                "• Meaning: Standard everyday randomness can never reliably beat S = 2.0. "
                + ("Scoring significantly above 2.0 confirms quantum-style correlations (strong enough for device-independent randomness)." if viol else "Staying at or below 2.0 means the file shows ordinary classical correlation or too few trials.")
            )
        if "DatSelectionSupported" in t:
            lines.append("• Takeaway (DAT vs PAP): Case A stays flat as sample size grows (consistent with sorting/selection, not a physical force); Case B grows linearly (consistent with an actual physical disturbance).")

    elif key == "unitary-veto":
        m_agg = re.search(r"Aggressive.*?([\d.]+)", t)
        m_uni = re.search(r"Unitary.*?([\d.]+)", t)
        veto = "VetoedPsfBlendBackgroundSource" in t
        if m_agg and m_uni:
            lines.append(f"• Finding: Denoiser distortion ('musical noise') — aggressive: {m_agg.group(1)} vs unitary: {m_uni.group(1)}.")
        if veto:
            lines.append("• Meaning: A blurry telescope detection overlapped a sharper known background source — so XenoLink correctly flagged it as a likely blend/mirage instead of a new object.")
        else:
            lines.append("• Meaning: Lower musical-noise scores mean fewer fake 'chirps' created by cleaning up noise. Surviving the catalog cross-check means no nearby sharp background source explains the spot.")

    elif key == "quarantine-test":
        m_h = re.search(r"H=([\d.]+)", t)
        m_lz = re.search(r"LZ77=([\d.]+)", t)
        passed = "pass=true" in t.lower()
        if m_h and m_lz:
            lines.append(f"• Finding: Entropy H={m_h.group(1)} bits/byte (max 8.0) | Compressibility LZ77={m_lz.group(1)} | Structured pass = {'YES' if passed else 'NO'}.")
        lines.append(
            "• Meaning: Without opening or running the file, XenoLink checks if it looks like flat noise, pure repetition, or structured information. "
            + ("It landed in the structured band (like language, code, or telemetry) — worth inspecting safely inside Aegis." if passed else "It looked like random noise, encrypted data, or simple repetition rather than structured symbolic content.")
        )

    elif key == "neuro-loop":
        if "PRE-REGISTERED SCHEDULE" in t:
            lines.append("• Finding: Created a tamper-evident blinded trial schedule locked with a SHA-256 fingerprint.")
            lines.append("• Meaning: Keep the schedule secret while logging field observations; later unblinding proves nobody changed the schedule after seeing the results.")
        elif "ExpectationBiasOrSatelliteFlareDominated" in t:
            lines.append("• Finding: Reports clustered during sham (decoy) trials or known satellite/aircraft flares.")
            lines.append("• Meaning: Expectation bias or ordinary sky traffic explains what was reported — no physical anomaly link showed up.")
        elif "ActiveCoherencePhysicalCorrelationCandidate" in t:
            lines.append("• Finding: Verified physical sensor hits occurred more often during real active trials than decoy trials.")
            lines.append("• Meaning: Interesting correlation candidate — repeat with a brand-new pre-registered blinded schedule to confirm it isn't a fluke.")
        else:
            lines.append("• Meaning: No significant difference showed up between active and decoy (sham) trials.")

    elif key == "demo":
        ok_aegis = "Hostile Omega bomb ->" in t and "execution terminated" in t
        lines.append(
            "• Finding: All 9 internal checks ran end-to-end (SETI filter, sensor fusion, entropy stats, "
            + ("OS-isolated Aegis VM halting the Omega bomb" if ok_aegis else "Aegis sandbox")
            + ", β-VAE, Bell-CHSH, unitary denoiser, quarantine, and blinded neuro-loop)."
        )
        lines.append("• Meaning: Everything passed using synthetic test inputs. This confirms XenoLink's math and safety locks work — it is NOT a real space or sensor detection.")

    if len(lines) == 1:
        lines.append("• Meaning: Run finished cleanly. Review the detailed readings above.")

    return (
        f"\n{'─' * 62}\n"
        f"PLAIN-ENGLISH SUMMARY (WHAT THIS MEANS)\n"
        + "\n".join(lines)
        + "\n"
    )


class HoverTip:
    """Reusable delayed hover tooltip for any Tk widget (buttons, cards, controls)."""

    def __init__(self, widget, title, body, badge=None, delay_ms=180):
        self.widget = widget
        self.title = title
        self.body = body
        self.badge = badge
        self.delay_ms = delay_ms
        self.tip = None
        self._after_id = None
        widget.bind("<Enter>", self._schedule, add="+")
        widget.bind("<Leave>", self._hide, add="+")
        widget.bind("<ButtonPress>", self._hide, add="+")
        widget.bind("<Destroy>", self._hide, add="+")

    def _schedule(self, _evt=None):
        self._cancel()
        self._after_id = self.widget.after(self.delay_ms, self._show)

    def _cancel(self):
        if self._after_id is not None:
            try:
                self.widget.after_cancel(self._after_id)
            except tk.TclError:
                pass
            self._after_id = None

    def _show(self, _evt=None):
        self._cancel()
        if self.tip or not (self.title or self.body):
            return
        try:
            tw = tk.Toplevel(self.widget)
            tw.wm_overrideredirect(True)
            try:
                tw.wm_attributes("-topmost", True)
            except tk.TclError:
                pass
            frame = tk.Frame(tw, bg=LINE_HI, padx=1, pady=1)
            frame.pack()
            inner = tk.Frame(frame, bg="#0b1118", padx=10, pady=8)
            inner.pack()
            if self.title or self.badge:
                top = tk.Frame(inner, bg="#0b1118")
                top.pack(fill="x", pady=(0, 3))
                if self.title:
                    tk.Label(
                        top,
                        text=self.title,
                        bg="#0b1118",
                        fg=GOLD,
                        font=(MONO, 8, "bold"),
                        anchor="w",
                    ).pack(side="left")
                if self.badge:
                    b_col = MINT if "LIVE" in self.badge else (CYAN if "FILE" in self.badge or "HARDWARE" in self.badge or "ISOLATED" in self.badge else GOLD)
                    tk.Label(
                        top,
                        text=f"  [{self.badge}]",
                        bg="#0b1118",
                        fg=b_col,
                        font=(MONO, 7, "bold"),
                        anchor="e",
                    ).pack(side="right", padx=(8, 0))
            tk.Label(
                inner,
                text=self.body,
                justify="left",
                wraplength=310,
                bg="#0b1118",
                fg=INK,
                bd=0,
                font=(FONT, 8),
                anchor="w",
            ).pack(anchor="w")
            tw.update_idletasks()
            tip_w, tip_h = tw.winfo_reqwidth(), tw.winfo_reqheight()
            scr_w, scr_h = self.widget.winfo_screenwidth(), self.widget.winfo_screenheight()
            x = self.widget.winfo_rootx() + 12
            y = self.widget.winfo_rooty() - tip_h - 6
            if y < 8:
                y = self.widget.winfo_rooty() + self.widget.winfo_height() + 6
            if x + tip_w > scr_w - 8:
                x = max(8, scr_w - tip_w - 8)
            if y + tip_h > scr_h - 8:
                y = max(8, scr_h - tip_h - 8)
            tw.wm_geometry(f"+{x}+{y}")
            self.tip = tw
        except tk.TclError:
            self.tip = None

    def _hide(self, _evt=None):
        self._cancel()
        if self.tip:
            try:
                self.tip.destroy()
            except tk.TclError:
                pass
            self.tip = None


QUICK_ACTION_HELP = {
    "voyager": (
        "Filterbank HDF5 / Voyager 1",
        "Downloads & verifies NASA's real Voyager 1 calibration recording (SHA-256 checked) and tracks its -0.37411 Hz/s radio drift to confirm your DSP pipeline works accurately.",
        "LIVE / ARCHIVE",
    ),
    "entropy-os": (
        "OS Randomness Test",
        "Samples live cryptographic randomness directly from your OS (BCryptGenRandom on Windows, /dev/urandom on Linux) and checks for bias with Z-scores.",
        "LIVE",
    ),
    "entropy-jitter": (
        "CPU Timing Jitter Test",
        "Measures tiny nanosecond timing variations in your own CPU clock (Von Neumann debiased, zero fake PRNG mixing) and scores randomness vs. chance.",
        "LIVE HARDWARE",
    ),
    "open-live": (
        "Solar & Space-Weather View",
        "Opens the live 6-feed NOAA/NASA dashboard showing the latest Sun EUV image (SDO 171 Å), X-ray flares, geomagnetic Kp storm index, protons, and solar wind IMF.",
        "LIVE FEEDS",
    ),
    "demo": (
        "Full Offline Self-Test Suite",
        "Runs all 9 math, RFI-filter, sensor-fusion, and OS-isolated Aegis sandbox tests using synthetic data so you can verify everything works without extra hardware.",
        "SIMULATION",
    ),
    "seti-scan": (
        "SETI Narrowband Radio Lab",
        "Opens the radio scanner lab where you can connect an rtl_tcp SDR dongle, load recorded I/Q files (with off-source RFI cancellation), or test hit CSVs.",
        "HARDWARE / FILE",
    ),
    "field-watch": (
        "Field Sensor & ADS-B Lab",
        "Opens the multi-sensor coincidence lab to check live local aircraft (dump1090), fuse sensor CSV logs, and rule out planes or CO before flagging events.",
        "HARDWARE / FILE",
    ),
    "null-manifold": (
        "Null Manifold Anomaly Scorer",
        "Opens the β-VAE background-noise learner. Give it a baseline CSV of normal readings and a candidate CSV to see which patterns stand out unusually far.",
        "FILE / LAB",
    ),
    "sandbox-test": (
        "Aegis OS-Isolated VM",
        "Opens the locked-down child-process worker (Linux rlimit/no_new_privs/netns or Windows Job Object + ACG + UI lock) for running untrusted SKI/Rosetta payloads & Shamir optical links.",
        "ISOLATED VM",
    ),
    "quarantine-test": (
        "Zero-Semantics Quarantine",
        "Opens the file inspector that measures entropy, compressibility, Zipf slope, and periodicity on raw bytes WITHOUT executing or parsing the file.",
        "FILE / LAB",
    ),
}

INTEL_CARD_HELP = {
    "XRAY": (
        "Solar X-Ray Flare Class",
        "Live 0.1–0.8 nm X-ray flux from NOAA GOES satellites. Scale: A (quiet), B (low), C (minor flare — alert threshold), M (moderate), X (major radio-blackout flare).",
        "LIVE FEED",
    ),
    "KP": (
        "Geomagnetic Storm Index (Kp)",
        "Planetary magnetic disturbance from 0 (calm) to 9 (extreme storm). Kp 5+ (G1 storm) triggers auroras at lower latitudes and GPS/radio disturbance alerts.",
        "LIVE FEED",
    ),
    "PROTON": (
        "Solar Radiation Protons (>=10 MeV)",
        "High-energy solar proton flux in pfu. Values >=10 pfu (NOAA S1 radiation storm) trigger alerts for polar radio and satellite exposure.",
        "LIVE FEED",
    ),
    "IMF": (
        "Solar Wind Magnetic Field (Bt / Bz)",
        "Total field strength (Bt) and north-south tilt (Bz) in nT at L1 (DSCOVR/ACE). Strong Bt (>=15 nT) or southward Bz (<=-10 nT) fuels geomagnetic storms.",
        "LIVE FEED",
    ),
    "WATCH": (
        "Background Monitor Status",
        "Shows whether the 6-feed NOAA/NASA poller is currently running (ACTIVE), finished (COMPLETE), or waiting to be started (IDLE).",
        "STATUS",
    ),
}


def output(parent, height=3):
    wrap = box(parent, PANEL, border=LINE)
    wrap.pack(fill="both", expand=True)
    bar = ttk.Scrollbar(wrap)
    bar.pack(side="right", fill="y")
    area = tk.Text(
        wrap,
        bg=PANEL,
        fg=INK,
        insertbackground=CYAN,
        bd=0,
        padx=12,
        pady=8,
        height=height,
        width=30,
        font=(MONO, 9),
        wrap="word",
        state="disabled",
        yscrollcommand=bar.set,
    )
    area.tag_config("hdr", foreground=CYAN, font=(MONO, 9, "bold"))
    area.tag_config("ok", foreground=MINT)
    area.tag_config("warn", foreground=GOLD)
    area.tag_config("alert", foreground=RED, font=(MONO, 9, "bold"))
    area.tag_config("dim", foreground=DIM)
    area.tag_config("explain", foreground="#b7f0ff", font=(FONT, 9))
    area.tag_config("explain_hdr", foreground=GOLD, font=(MONO, 9, "bold"))
    area.pack(fill="both", expand=True)
    bar.config(command=area.yview)
    return area


def _tag_for_line(line):
    if line.startswith("PLAIN-ENGLISH SUMMARY"):
        return "explain_hdr"
    if line.startswith("• ") or line.startswith("─"):
        return "explain"
    u = line.upper()
    if any(k in u for k in ("HOSTILE", "BLOCKED", "FAILED", "ERROR", "OMEGA BOMB", "VETO", "ANOMALY DETECTED")):
        return "alert"
    if any(k in u for k in ("PROMOTED", "SIGNAL OF INTEREST", "COMPLETED", "VIOLATED=TRUE", "PERSISTENT")):
        return "ok"
    if any(k in u for k in ("===", "[SETI", "[FIELD", "[ENTROPY", "[SANDBOX", "[CONJECTURE", "[NEURO", "[QUARANTINE", "[LIVE")):
        return "hdr"
    if any(k in u for k in ("WARNING", "STALE", "PENDING", "FLAGGED", "UNILATERAL", "SIMULATED", "SIMULATION")):
        return "warn"
    return None


def write(area, text):
    area.config(state="normal")
    area.delete("1.0", "end")
    for line in text.splitlines(True):
        tag = _tag_for_line(line)
        area.insert("end", line, tag if tag else ())
    area.config(state="disabled")


def append_line(area, line):
    area.config(state="normal")
    tag = _tag_for_line(line)
    area.insert("end", line, tag if tag else ())
    area.see("end")
    area.config(state="disabled")


def _project(lat_deg, lon_deg, center_lat, center_lon, radius, cx, cy):
    """Orthographic projection of (lat, lon) onto canvas (cx, cy). Returns (x, y, z)."""
    lat = math.radians(lat_deg)
    lon = math.radians(lon_deg)
    c_lat = math.radians(center_lat)
    c_lon = math.radians(center_lon)
    cos_lat = math.cos(lat)
    sin_lat = math.sin(lat)
    d_lon = lon - c_lon
    cos_dl = math.cos(d_lon)
    z = math.sin(c_lat) * sin_lat + math.cos(c_lat) * cos_lat * cos_dl
    x = cx + radius * cos_lat * math.sin(d_lon)
    y = cy - radius * (math.cos(c_lat) * sin_lat - math.sin(c_lat) * cos_lat * cos_dl)
    return x, y, z


def _great_circle(lat1, lon1, lat2, lon2, steps=22):
    p1 = (
        math.cos(math.radians(lat1)) * math.cos(math.radians(lon1)),
        math.cos(math.radians(lat1)) * math.sin(math.radians(lon1)),
        math.sin(math.radians(lat1)),
    )
    p2 = (
        math.cos(math.radians(lat2)) * math.cos(math.radians(lon2)),
        math.cos(math.radians(lat2)) * math.sin(math.radians(lon2)),
        math.sin(math.radians(lat2)),
    )
    dot = max(-1.0, min(1.0, sum(a * b for a, b in zip(p1, p2))))
    omega = math.acos(dot)
    if omega < 1e-4:
        return [(lat1, lon1), (lat2, lon2)]
    sin_o = math.sin(omega)
    pts = []
    for i in range(steps + 1):
        t = i / steps
        w1 = math.sin((1 - t) * omega) / sin_o
        w2 = math.sin(t * omega) / sin_o
        x = w1 * p1[0] + w2 * p2[0]
        y = w1 * p1[1] + w2 * p2[1]
        z = w1 * p1[2] + w2 * p2[2]
        lat = math.degrees(math.atan2(z, math.hypot(x, y)))
        lon = math.degrees(math.atan2(y, x))
        pts.append((lat, lon))
    return pts


GLOBE_INFO_TEXT = (
    "Geoscape is a mostly decorative status globe. Drag to rotate it or pause the spin. "
    "The highlighted NOAA and NASA locations show feed activity. Dim observatory pins "
    "are landmarks only. The globe does not track satellites or locate signals.\n\n"
    "Choose a duration and select Run Sun Watch to collect six feeds once a minute. "
    "Switch between Globe and Sun without interrupting the watch."
)

SUN_INFO_TEXT = (
    "The latest saved NASA SDO (with automatic NOAA GOES SUVI 171 Å fallback when SDO is delayed) "
    "shows the Sun in extreme ultraviolet at 171 Å. Click it to open the original frame. "
    "A watch checks for updates once a minute. Feeds can return the same frame several times; "
    "check its file date and the watch status."
)


class HelpBadge(tk.Canvas):
    """Compact (?) or (i) circle displaying a dark hover tooltip explaining purpose & goal."""

    def __init__(
        self,
        parent,
        text,
        bg=PANEL,
        symbol="?",
        title=None,
        badge=None,
        size=16,
        wraplength=290,
        fill_bg=None,
    ):
        super().__init__(
            parent,
            width=size,
            height=size,
            bg=bg,
            highlightthickness=0,
            cursor="question_arrow",
        )
        self.text = text
        self.title = title
        self.badge = badge
        self.symbol = symbol
        self.wraplength = wraplength
        self.tip = None
        pad = 1.5 if size >= 20 else 1
        self.ring = self.create_oval(
            pad,
            pad,
            size - pad,
            size - pad,
            fill=fill_bg if fill_bg else "",
            outline=CYAN,
            width=1.6 if size >= 20 else 1.2,
        )
        self.glyph_parts = []
        if symbol == "i":
            cx = size / 2.0
            dot_r = max(1.1, size * 0.068)
            dot_y = size * 0.30
            self.glyph_parts.append(
                self.create_oval(
                    cx - dot_r, dot_y - dot_r, cx + dot_r, dot_y + dot_r, fill=CYAN, outline=""
                )
            )
            stem_w = max(1.8, size * 0.095)
            self.glyph_parts.append(
                self.create_line(cx, size * 0.44, cx, size * 0.74, fill=CYAN, width=stem_w, capstyle="round")
            )
            self.glyph = self.glyph_parts[0]
        else:
            self.glyph = self.create_text(
                size / 2.0,
                size / 2.0,
                text=symbol,
                fill=CYAN,
                font=(MONO, max(8, size // 2), "bold"),
            )
            self.glyph_parts.append(self.glyph)
        self.bind("<Enter>", self._show)
        self.bind("<Leave>", self._hide)
        self.bind("<ButtonPress>", self._hide)
        self.bind("<Destroy>", self._hide)

    def configure_tip(self, text, title=None, badge=None):
        self.text = text
        if title is not None:
            self.title = title
        if badge is not None:
            self.badge = badge
        if self.tip:
            self._hide()

    def _set_color(self, color):
        self.itemconfigure(self.ring, outline=color)
        for part in self.glyph_parts:
            try:
                self.itemconfigure(part, fill=color)
            except tk.TclError:
                pass

    def _show(self, _evt=None):
        self._set_color(GOLD)
        if self.tip or not self.text:
            return
        tw = tk.Toplevel(self)
        tw.wm_overrideredirect(True)
        try:
            tw.wm_attributes("-topmost", True)
        except tk.TclError:
            pass
        frame = tk.Frame(tw, bg=LINE_HI, padx=1, pady=1)
        frame.pack()
        inner = tk.Frame(frame, bg="#0b1118", padx=10, pady=8)
        inner.pack()
        if self.title or self.badge:
            top = tk.Frame(inner, bg="#0b1118")
            top.pack(fill="x", pady=(0, 4))
            if self.title:
                tk.Label(
                    top,
                    text=self.title,
                    bg="#0b1118",
                    fg=GOLD,
                    font=(MONO, 8, "bold"),
                    anchor="w",
                ).pack(side="left")
            if self.badge:
                b_col = MINT if "LIVE" in self.badge else (CYAN if "MAP" in self.badge or "STATUS" in self.badge else GOLD)
                tk.Label(
                    top,
                    text=f"  [{self.badge}]",
                    bg="#0b1118",
                    fg=b_col,
                    font=(MONO, 7, "bold"),
                    anchor="e",
                ).pack(side="right", padx=(8, 0))
        tk.Label(
            inner,
            text=self.text,
            justify="left",
            wraplength=self.wraplength,
            bg="#0b1118",
            fg=INK,
            bd=0,
            font=(FONT, 8),
            anchor="w",
        ).pack(anchor="w")
        tw.update_idletasks()
        tip_w, tip_h = tw.winfo_reqwidth(), tw.winfo_reqheight()
        scr_w, scr_h = self.winfo_screenwidth(), self.winfo_screenheight()
        x = self.winfo_rootx() + self.winfo_width() + 8
        y = self.winfo_rooty() - 2
        if x + tip_w > scr_w - 8:
            x = max(8, self.winfo_rootx() - tip_w - 6)
        if y + tip_h > scr_h - 8:
            y = max(8, scr_h - tip_h - 8)
        tw.wm_geometry(f"+{x}+{y}")
        self.tip = tw

    def _hide(self, _evt=None):
        try:
            self._set_color(CYAN)
        except tk.TclError:
            pass
        if self.tip:
            try:
                self.tip.destroy()
            except tk.TclError:
                pass
            self.tip = None


class App:
    def __init__(self, root, exe, initial_view="globe", solar_minutes=420, auto_start_solar=False):
        self.root, self.exe = root, str(exe)
        self.view_mode = initial_view if initial_view in ("globe", "sun") else "globe"
        self.solar_duration_var = tk.StringVar(value=str(max(1, min(1440, int(solar_minutes)))))
        self._auto_start_solar = bool(auto_start_solar)
        self.geo_photo = None
        self.geo_photo_key = None
        self.geo_picture = None
        root.title("XenoLink  //  Geoscape Observatory")
        ico = brand("xenolink.ico").convert("RGBA")
        self.icons = [
            tk_photo(ico.resize((n, n), Image.Resampling.LANCZOS))
            for n in (32, 16, 20, 24, 40, 48, 64, 96, 128, 256)
        ]
        root.iconphoto(True, *self.icons)
        root.bind("<Escape>", lambda _e: self.dismiss_anomaly() if self.anomaly_popup else None)
        self.word = tk_photo(
            brand("wordmark.png").resize((125, 34), Image.Resampling.LANCZOS)
        )
        root.configure(bg=BG)
        root.geometry(
            f"{min(1340, root.winfo_screenwidth() - 40)}x{min(880, root.winfo_screenheight() - 75)}"
        )
        root.minsize(1000, 680)
        apply_dark_titlebar(root)
        HOME.mkdir(exist_ok=True, parents=True)

        self.folder = self.sig = self.worker = self.monitor = self.photo_key = None
        self.rows, self.workers, self.nav, self.help_badges, self.results = [], [], {}, {}, {}
        self.quick_tips, self.ui_tips = {}, []
        self.events = queue.Queue()
        self.stream_events = queue.Queue()
        self.busy = None
        self.active_proc = None
        self.active_is_live = False
        self.bad = 0
        self.active_op = None
        self.active_op_start = 0.0
        self.console_text = (
            "OBSERVATORY ONLINE // LAUNCH LIVE WATCH, REAL HARDWARE TOOLS, OR SIM SUITE.\n"
        )

        # Globe & real visualizer state
        self.lon = -42.0
        self.lat = 18.0
        self.auto_rotate = True
        self.drag_origin = None
        self.phase = 0.0
        self.sweep_angle = 0.0
        self.active_links = []
        self.blips = []
        self.intel = {
            "XRAY": ("NO DATA", DIM),
            "KP": ("NO DATA", DIM),
            "PROTON": ("NO DATA", DIM),
            "IMF": ("NO DATA", DIM),
            "WATCH": ("IDLE", DIM),
        }
        self.viz_tool_data = None  # dict parsed from real tool stdout when not in live mode
        self.live_metrics = {
            "xray": None,
            "kp": None,
            "proton": None,
            "bt": None,
            "bz": None,
        }

        # Anomaly popup & WAV SFX (materialized to real file so SND_FILENAME|SND_ASYNC always works!)
        self.anomaly_popup = None
        self.anomaly_box = None
        self.seen_anomalies = set()
        self.last_sfx_time = 0.0
        self.anomaly_wav_path = self._prepare_anomaly_wav()

        style = ttk.Style(self.root)
        style.theme_use("clam")
        style.configure(
            "Horizontal.TProgressbar",
            background=CYAN,
            troughcolor=BAR,
            bordercolor=LINE,
            lightcolor=CYAN,
            darkcolor=MINT,
            thickness=5,
        )
        style.configure(
            "TCombobox",
            fieldbackground=BAR,
            background=BAR,
            foreground=INK,
            bordercolor=LINE,
            arrowcolor=CYAN,
            padding=4,
        )
        style.map(
            "TCombobox",
            fieldbackground=[("readonly", BAR)],
            foreground=[("readonly", INK)],
            selectbackground=[("readonly", BAR)],
            selectforeground=[("readonly", INK)],
        )

        # Left tactical command rail
        rail = box(root, PANEL, border=LINE)
        rail.pack(side="left", fill="y")
        logo = tk.Canvas(rail, width=192, height=68, bg=PANEL, highlightthickness=0)
        logo.pack()
        logo.create_image(28, 34, image=self.icons[0])
        logo.create_image(118, 34, image=self.word)
        logo.create_line(14, 62, 178, 62, fill=LINE_HI, width=1)

        for key in ["geoscape", "live", *TOOLS]:
            section = {
                "geoscape": "COMMAND",
                "seti-scan": "EXPERIMENTS",
                "sandbox-test": "TEST LAB",
            }.get(key)
            if section:
                label(rail, section, 8, CYAN, True, mono=True).pack(
                    anchor="w", padx=14, pady=(10, 3)
                )
            title = (
                "Geoscape"
                if key == "geoscape"
                else ("Solar monitor" if key == "live" else TOOLS[key][0])
            )
            nav_row = box(rail, PANEL)
            nav_row.pack(fill="x", padx=4, pady=1)
            b = button(nav_row, title, lambda k=key: self.show(k))
            b.config(anchor="w", padx=12, pady=4, highlightthickness=0)
            b.pack(side="left", fill="x", expand=True)
            if key in TOOL_HELP:
                badge = HelpBadge(nav_row, TOOL_HELP[key], bg=PANEL)
                badge.pack(side="right", padx=(2, 6))
                self.help_badges[key] = badge
                self.ui_tips.append(HoverTip(b, title, TOOL_HELP[key]))
            self.nav[key] = b

        self.pulse = label(rail, "● STANDBY", 8, CYAN, True, mono=True)
        self.pulse.pack(side="bottom", pady=10, padx=14, anchor="w")
        self.utc_lbl = label(rail, "UTC 00:00:00", 8, DIM, mono=True)
        self.utc_lbl.pack(side="bottom", padx=14, anchor="w")

        # Main viewport
        self.main = box(root, BG)
        self.main.pack(fill="both", expand=True, padx=16, pady=12)
        self.geoscape = box(self.main, BG)
        self.live = box(self.main, BG)
        self.tools = box(self.main, BG)

        self.build_geoscape()
        self.build_live()
        self.solar_duration_var.trace_add("write", lambda *_a: self._update_stop_button())
        self.set_view_mode(self.view_mode)
        self.show("geoscape")

        self.refresh()
        self.receive()
        self.animate()
        if self._auto_start_solar:
            root.after(450, self._auto_start_live_watch)
        root.protocol("WM_DELETE_WINDOW", self.close)

    def _auto_start_live_watch(self):
        self.set_view_mode("sun")
        if not active() and not self.monitor:
            self.quick_solar(switch_to_sun=True)
        else:
            self._update_stop_button()
            self.draw_geo_sun()

    def _prepare_anomaly_wav(self):
        try:
            if "embedded" not in globals():
                base = Path(sys._MEIPASS) if FROZEN else Path(__file__).resolve().parents[1]
                direct = base / "assets" / "anomaly.wav"
                if direct.is_file():
                    return str(direct)
            raw = asset_bytes("anomaly.wav")
            HOME.mkdir(exist_ok=True, parents=True)
            out = HOME / ".anomaly.wav"
            out.write_bytes(raw)
            return str(out)
        except OSError:
            return None

    # ------------------------------------------------------------------
    # GEOSCAPE (Initial Observatory Situation Room)
    # ------------------------------------------------------------------
    def build_geoscape(self):
        hdr = box(self.geoscape, PANEL, border=LINE)
        hdr.pack(fill="x", pady=(0, 8))
        left_h = box(hdr, PANEL)
        left_h.pack(side="left", padx=12, pady=8)
        label(left_h, "SITUATION ROOM  //  GEOSCAPE", 14, INK, True).pack(anchor="w")
        self.geo_sub = label(
            left_h,
            "LIVE NOAA/NASA SPACE WEATHER  •  REAL SDR/CSV/OS-ENTROPY LAB  •  VERIFIED ARCHIVE",
            8,
            DIM,
            mono=True,
        )
        self.geo_sub.pack(anchor="w", pady=(1, 0))

        right_h = box(hdr, PANEL)
        right_h.pack(side="right", padx=12, pady=8)
        self.status_badge = tk.Label(
            right_h,
            text="  STANDBY  ",
            bg=BAR,
            fg=CYAN,
            font=(MONO, 10, "bold"),
            padx=10,
            pady=4,
            highlightthickness=1,
            highlightbackground=CYAN,
        )
        self.status_badge.pack(side="right")
        self.op_timer = label(right_h, "00:00", 10, DIM, True, mono=True)
        self.op_timer.pack(side="right", padx=(0, 12))

        body = box(self.geoscape, BG)
        body.pack(fill="both", expand=True)
        body.columnconfigure(0, weight=11, uniform="geo")
        body.columnconfigure(1, weight=10, uniform="geo")
        body.rowconfigure(0, weight=1)

        left = box(body, BG)
        left.grid(row=0, column=0, sticky="nsew", padx=(0, 8))

        globe_frame = box(left, "#04080c", border=LINE_HI)
        globe_frame.pack(fill="both", expand=True)
        gbar = box(globe_frame, PANEL_ALT)
        gbar.pack(fill="x")
        self.view_globe_btn = button(gbar, "GLOBE", lambda: self.set_view_mode("globe"), accent=(self.view_mode == "globe"))
        self.view_globe_btn.config(padx=9, pady=2, font=(MONO, 8, "bold"))
        self.view_globe_btn.pack(side="left", padx=(6, 2), pady=3)
        self.ui_tips.append(HoverTip(self.view_globe_btn, "Orbital Geoscape View", "Switch the main viewport to the 3D endpoint status globe (NOAA/NASA live feeds + reference observatory pins).", "VIEW"))
        self.view_sun_btn = button(gbar, "SUN", lambda: self.set_view_mode("sun"), accent=(self.view_mode == "sun"))
        self.view_sun_btn.config(padx=10, pady=2, font=(MONO, 8, "bold"))
        self.view_sun_btn.pack(side="left", padx=(2, 8), pady=3)
        self.ui_tips.append(HoverTip(self.view_sun_btn, "Live Solar View (SDO 171 Å)", "Switch the main viewport directly to the live NASA SDO extreme-UV Sun image and monitor solar activity right here without changing tabs.", "LIVE FEEDS"))
        self.geo_pane_title = label(gbar, "GEOSCAPE", 8, CYAN, True, mono=True)
        self.geo_pane_title.pack(side="left", padx=2, pady=5)
        self.rot_btn = button(gbar, "SPIN: ON", self.toggle_rotate)
        self.rot_btn.config(padx=7, pady=2, font=(MONO, 8, "bold"))
        self.rot_btn.pack(side="right", padx=6, pady=3)
        self.ui_tips.append(HoverTip(self.rot_btn, "Globe Rotation", "Toggles gentle automatic spinning of the 3D Geoscape globe. Drag the globe directly at any time to inspect stations.", "UI"))
        self.sun_open_btn = button(gbar, "OPEN JPG", lambda: self.open_geo_image())
        self.sun_open_btn.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        self.ui_tips.append(HoverTip(self.sun_open_btn, "Open Saved Solar Frame", "Opens the latest saved NASA SDO 171 Å JPEG saved on disk in your default image viewer.", "LIVE FILE"))
        self.test_alert_btn = button(
            gbar,
            "▲ ALERT",
            lambda: self.trigger_anomaly(
                "SIMULATED ALERT",
                "Simulated anomaly alert preview",
                38.43,
                -79.84,
                force=True,
            ),
            danger=True,
        )
        self.test_alert_btn.config(padx=7, pady=2, font=(MONO, 8, "bold"))
        self.test_alert_btn.pack(side="right", padx=(2, 4), pady=3)
        self.ui_tips.append(HoverTip(self.test_alert_btn, "Preview Alert Popup", "Shows a harmless test alert overlay and sound preview so you know what a real threshold alert looks like (click overlay or press Esc to dismiss).", "SIMULATION"))
        self.coords_lbl = label(gbar, "18°N 42°W", 8, GOLD, mono=True)
        self.coords_lbl.pack(side="right", padx=6)

        self.geo_hint = label(globe_frame, "", 9, DIM, justify="left")
        self.geo_hint.pack(fill="x", padx=10, pady=(4, 2))
        self.geo_hint.bind("<Configure>", lambda ev: self.geo_hint.config(wraplength=max(240, ev.width - 4)))
        self.stage = box(globe_frame, "#04080c")
        self.stage.pack(fill="both", expand=True)

        self.globe = tk.Canvas(self.stage, bg="#04080c", highlightthickness=0, width=420, height=340)
        self.globe.pack(fill="both", expand=True)
        self.globe.bind("<ButtonPress-1>", self.on_globe_press)
        self.globe.bind("<B1-Motion>", self.on_globe_drag)
        self.globe.bind("<ButtonRelease-1>", self.on_globe_release)

        self.geo_sun = tk.Canvas(self.stage, bg="#020508", highlightthickness=0, width=420, height=340)
        self.geo_sun.bind("<Configure>", lambda _e: self.draw_geo_sun())
        self.geo_sun.bind("<Button-1>", self.on_geo_sun_click)

        # Persistent (i) information symbol floating directly on top of the Globe / Sun canvas
        self.globe_info_badge = HelpBadge(
            self.stage,
            GLOBE_INFO_TEXT,
            bg="#04080c",
            symbol="i",
            title="ORBITAL GEOSCAPE",
            badge="STATUS MAP",
            size=24,
            wraplength=350,
            fill_bg="#0b1824",
        )
        self.globe_info_badge.place(x=20, y=20)
        self.help_badges["globe-info"] = self.globe_info_badge

        # Compact Solar Watch status bar inside the viewport frame so everything works from one screen
        solar_strip = box(globe_frame, PANEL_ALT)
        solar_strip.pack(fill="x", before=self.stage, side="bottom")
        self.geo_solar_status = label(
            solar_strip,
            "WATCH IDLE  •  CHOOSE MINUTES BELOW",
            8,
            DIM,
            mono=True,
        )
        self.geo_solar_status.pack(side="left", padx=6, pady=3)
        self.geo_folder_btn = button(solar_strip, "FOLDER", lambda: open_path(self.folder or HOME))
        self.geo_folder_btn.config(padx=7, pady=1, font=(MONO, 7, "bold"))
        self.geo_folder_btn.pack(before=self.geo_solar_status, side="right", padx=6, pady=2)
        self.ui_tips.append(HoverTip(self.geo_folder_btn, "Open Session Folder", "Opens the current Documents/XenoLink session folder containing monitor.jsonl and saved NASA SDO solar images.", "LOCAL"))
        self.geo_solar_progress = ttk.Progressbar(globe_frame, maximum=100)
        self.geo_solar_progress.pack(fill="x", before=self.stage, side="bottom")

        # Real data-driven signal & space-weather visualizer
        viz_frame = box(left, PANEL, border=LINE)
        viz_frame.pack(side="bottom", before=globe_frame, fill="x", pady=(8, 0))
        vbar = box(viz_frame, PANEL_ALT)
        vbar.pack(fill="x")
        self.viz_title = label(vbar, "TELEMETRY VISUALIZER  •  NO LIVE DATA", 8, CYAN, True, mono=True)
        self.viz_title.pack(side="left", padx=10, pady=3)
        self.viz_state = label(vbar, "REAL DATA ONLY", 8, DIM, mono=True)
        self.viz_state.pack(side="right", padx=10)
        self.viz = tk.Canvas(viz_frame, bg="#050a0f", highlightthickness=0, height=92)
        self.viz.pack(fill="x", padx=2, pady=(0, 2))

        # Right column: Live telemetry cards + Console
        right = box(body, BG)
        right.grid(row=0, column=1, sticky="nsew")

        cards = box(right, BG)
        cards.pack(fill="x", pady=(0, 8))
        self.intel_labels = {}
        for i, key in enumerate(("XRAY", "KP", "PROTON", "IMF", "WATCH")):
            c = box(cards, PANEL, border=LINE)
            c.pack(side="left", fill="x", expand=True, padx=(0 if i == 0 else 4, 0))
            lbl_k = label(c, key, 8, DIM, True, mono=True)
            lbl_k.pack(anchor="w", padx=7, pady=(5, 0))
            val = label(c, "NO DATA" if key != "WATCH" else "IDLE", 9, DIM, True, mono=True)
            val.pack(anchor="w", padx=7, pady=(1, 5))
            self.intel_labels[key] = val
            if key in INTEL_CARD_HELP:
                ht, hb, hg = INTEL_CARD_HELP[key]
                for w in (c, lbl_k, val):
                    self.ui_tips.append(HoverTip(w, ht, hb, hg))

        console_hdr = box(right, PANEL_ALT, border=LINE)
        console_hdr.pack(fill="x")
        label(console_hdr, "TACTICAL CONSOLE  //  TELEMETRY", 8, CYAN, True, mono=True).pack(
            side="left", padx=10, pady=5
        )
        clr = button(console_hdr, "CLEAR", self.clear_console)
        clr.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        clr.pack(side="right", padx=6, pady=3)
        self.ui_tips.append(HoverTip(clr, "Clear Console", "Clears the console display on screen. Saved session logs in Documents/XenoLink are never deleted.", "UI"))
        cp = button(console_hdr, "COPY", self.copy_console)
        cp.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        cp.pack(side="right", padx=2, pady=3)
        self.ui_tips.append(HoverTip(cp, "Copy Console Output", "Copies all console text and plain-English summaries to your clipboard.", "UI"))

        self.geo_area = output(right, height=12)
        write(self.geo_area, self.console_text)

        self.geo_progress = ttk.Progressbar(right, mode="indeterminate")
        self.geo_progress.pack(fill="x", pady=(6, 0))

        # Bottom Command Launch Deck
        deck = box(self.geoscape, PANEL, border=LINE)
        deck.pack(side="bottom", before=body, fill="x", pady=(8, 0))
        dtop = box(deck, PANEL_ALT)
        dtop.pack(fill="x")
        label(dtop, "OPERATIONS DECK  •  HOVER FOR INFO", 8, GOLD, True, mono=True).pack(
            side="left", padx=10, pady=4
        )
        self.geo_stop_btn = button(dtop, "■ STOP", self.stop_active, danger=True)
        self.geo_stop_btn.config(padx=12, pady=2, font=(MONO, 8, "bold"), state="disabled")
        self.geo_stop_btn.pack(side="right", padx=6, pady=2)
        self.ui_tips.append(HoverTip(self.geo_stop_btn, "Stop Active Run", "Stops whichever tool process or live solar monitor is currently running. Data already logged stays safely on disk.", "CONTROL"))
        self.solar_quick_btn = button(dtop, "☀ RUN SUN WATCH (420m)", self.quick_solar, accent=True)
        self.solar_quick_btn.config(padx=10, pady=2, font=(MONO, 8, "bold"))
        self.solar_quick_btn.pack(side="right", padx=4, pady=2)
        self.ui_tips.append(HoverTip(self.solar_quick_btn, "Run Sun Watch", "Starts polling 6 live NOAA/NASA feeds once per minute for the selected duration (420m = 7 hours) and switches the viewport straight to the live Sun image.", "LIVE FEEDS"))
        label(dtop, "min", 8, DIM, mono=True).pack(side="right", padx=(2, 6))
        self.geo_minutes = ttk.Combobox(
            dtop,
            textvariable=self.solar_duration_var,
            values=["3", "15", "30", "60", "420", "1440"],
            width=5,
            font=(MONO, 8),
        )
        self.geo_minutes.pack(side="right", pady=2)
        self.ui_tips.append(HoverTip(self.geo_minutes, "Solar Watch Duration (Minutes)", "Choose how long the live solar watch runs (1–1440 min). Presets: 3m quick check, 60m = 1h, 420m = 7h, 1440m = 24h.", "LIVE FEEDS"))

        row1 = box(deck, PANEL)
        row1.pack(fill="x", padx=8, pady=(6, 3))
        row2 = box(deck, PANEL)
        row2.pack(fill="x", padx=8, pady=(0, 6))
        self.quick_buttons = {}
        self.quick_tips = {}
        for idx, (action_key, caption, is_accent) in enumerate(QUICK_ACTIONS):
            parent_row = row1 if idx < 5 else row2
            btn = button(
                parent_row,
                caption,
                lambda k=action_key: self.handle_quick(k),
                accent=is_accent,
            )
            btn.config(font=(MONO, 8, "bold"), pady=6)
            btn.pack(side="left", fill="x", expand=True, padx=3)
            self.quick_buttons[action_key] = btn
            if action_key in QUICK_ACTION_HELP:
                ht, hb, hg = QUICK_ACTION_HELP[action_key]
                tip = HoverTip(btn, ht, hb, hg)
                self.quick_tips[action_key] = tip

    def set_view_mode(self, mode):
        mode = "sun" if mode == "sun" else "globe"
        self.view_mode = mode
        is_sun = mode == "sun"
        self.geo_hint.config(text=(
            "The latest saved NASA frame appears here. Run Sun Watch to check all six feeds every minute."
            if is_sun else
            "Geoscape is mostly decorative. Drag the globe to explore feed locations and observatory landmarks. Switch to Sun for NASA imagery."
        ))
        if is_sun:
            self.globe.pack_forget()
            self.geo_sun.pack(fill="both", expand=True)
            self.view_globe_btn.config(bg=BAR, fg=INK, highlightbackground=LINE)
            self.view_sun_btn.config(bg=GOLD, fg=BG, highlightbackground=GOLD)
            self.geo_pane_title.config(text="SDO 171 Å", fg=GOLD)
            self.rot_btn.pack_forget()
            self.coords_lbl.pack_forget()
            self.sun_open_btn.pack(side="right", padx=6, pady=3)
            self.globe_info_badge.config(bg="#020508")
            self.globe_info_badge.configure_tip(SUN_INFO_TEXT, title="NASA SDO SOLAR VIEW", badge="LIVE FEED")
            self.draw_geo_sun()
        else:
            self.geo_sun.pack_forget()
            self.globe.pack(fill="both", expand=True)
            self.view_sun_btn.config(bg=BAR, fg=INK, highlightbackground=LINE)
            self.view_globe_btn.config(bg=GOLD, fg=BG, highlightbackground=GOLD)
            self.geo_pane_title.config(text="GEOSCAPE", fg=CYAN)
            self.sun_open_btn.pack_forget()
            self.rot_btn.pack(side="right", padx=6, pady=3)
            self.coords_lbl.pack(side="right", padx=6)
            self.globe_info_badge.config(bg="#04080c")
            self.globe_info_badge.configure_tip(GLOBE_INFO_TEXT, title="ORBITAL GEOSCAPE", badge="STATUS MAP")
            self.draw_globe()
        self.globe_info_badge.place(x=20, y=20)
        tk.Misc.lift(self.globe_info_badge)

    def on_geo_sun_click(self, event):
        if self.anomaly_box:
            x0, y0, x1, y1 = self.anomaly_box
            if x0 <= event.x <= x1 and y0 <= event.y <= y1:
                self.dismiss_anomaly()
                return
        self.open_geo_image()

    def open_geo_image(self):
        if self.geo_picture and self.geo_picture.exists():
            open_path(self.geo_picture)

    def draw_geo_sun(self):
        c = self.geo_sun
        w, h = c.winfo_width(), c.winfo_height()
        if w < 40 or h < 40:
            return
        c.delete("all")
        # Subtle gold HUD corner brackets
        br = 18
        for bx, by, sx, sy in ((10, 10, 1, 1), (w - 10, 10, -1, 1), (10, h - 10, 1, -1), (w - 10, h - 10, -1, -1)):
            c.create_line(bx, by, bx + sx * br, by, fill=GOLD, width=2)
            c.create_line(bx, by, bx, by + sy * br, fill=GOLD, width=2)

        row = next(
            (r for r in reversed(self.rows) if r["feed"] == "SDO" and "sample" in r),
            None,
        )
        self.geo_picture = None
        c.configure(cursor="")
        starting = self.monitor and self.follow and not self.worker
        if not row or starting:
            last_sdo = self.latest_solar_image() if not starting else None
            active_run = bool(starting or self.worker or self.workers)
            if last_sdo and last_sdo["status"] == "error":
                msg = "SOLAR IMAGE FEED UNAVAILABLE"
                sub = "See Solar monitor for feed errors"
            elif active_run:
                msg = "FETCHING LATEST SOLAR IMAGE…"
                sub = "Waiting for NASA SDO or NOAA GOES SUVI"
            else:
                msg = "NO SOLAR IMAGE LOADED YET"
                sub = "Click 'RUN SUN WATCH' below to start live monitoring"
            c.create_oval(w / 2 - 58, h / 2 - 68, w / 2 + 58, h / 2 + 48, outline="#4a2e08", width=2, dash=(5, 4))
            c.create_text(w / 2, h / 2 - 12, text=msg, fill=GOLD if active_run else DIM, font=(MONO, 9, "bold"))
            c.create_text(w / 2, h / 2 + 12, text=sub, fill=DIM, font=(FONT, 8))
            self.draw_anomaly_popup(c, w, h)
            return

        ext = row["data"].get("ext", ".jpg")
        if ext not in (".jpg", ".png"):
            ext = ".jpg"
        path = self.folder / (row["data"]["sha256"] + ext)
        avail = max(60, min(w - 28, h - 42, 512))
        try:
            if self.geo_photo_key != (path, avail):
                with Image.open(path) as img:
                    if img.format not in ("JPEG", "PNG") or img.width != img.height or img.width > 2048:
                        raise ValueError
                    self.geo_photo = tk_photo(
                        img.resize((avail, avail), Image.Resampling.LANCZOS)
                    )
                    self.geo_photo_key = (path, avail)
            c.create_image(w / 2, (h - 18) / 2, image=self.geo_photo)
            c.configure(cursor="hand2")
            self.geo_picture = path
            caption, warning = self.solar_image_caption(row)
            c.create_text(
                w / 2,
                h - 11,
                text=caption,
                fill=GOLD if warning else DIM,
                font=(MONO, 7),
            )
        except (ValueError, OSError, Image.DecompressionBombError):
            c.create_text(w / 2, h / 2, text="Solar frame missing or unreadable", fill=GOLD, font=(MONO, 9, "bold"))

        self.draw_anomaly_popup(c, w, h)

    def toggle_rotate(self):
        self.auto_rotate = not self.auto_rotate
        self.rot_btn.config(
            text=f"SPIN: {'ON' if self.auto_rotate else 'OFF'}",
            fg=CYAN if self.auto_rotate else DIM,
        )

    def on_globe_press(self, event):
        if self.anomaly_box:
            x0, y0, x1, y1 = self.anomaly_box
            if x0 <= event.x <= x1 and y0 <= event.y <= y1:
                self.dismiss_anomaly()
                return
        self.drag_origin = (event.x, event.y, self.lon, self.lat)
        self.auto_rotate = False
        self.rot_btn.config(text="SPIN: OFF", fg=DIM)

    def on_globe_drag(self, event):
        if not self.drag_origin:
            return
        ox, oy, olon, olat = self.drag_origin
        self.lon = ((olon - (event.x - ox) * 0.45) + 180) % 360 - 180
        self.lat = max(-72.0, min(72.0, olat + (event.y - oy) * 0.40))

    def on_globe_release(self, _event):
        self.drag_origin = None

    def clear_console(self):
        self.console_text = ""
        write(self.geo_area, "")

    def copy_console(self):
        self.root.clipboard_clear()
        self.root.clipboard_append(self.geo_area.get("1.0", "end-1c"))

    def play_anomaly_sfx(self):
        if winsound is None or not self.anomaly_wav_path:
            return
        try:
            if not self.root.winfo_viewable():
                return
        except tk.TclError:
            return
        now = time.time()
        if now - self.last_sfx_time < 0.5:
            return
        self.last_sfx_time = now
        try:
            winsound.PlaySound(
                str(self.anomaly_wav_path),
                winsound.SND_FILENAME | winsound.SND_ASYNC,
            )
        except Exception:
            pass

    def trigger_anomaly(self, code, detail, lat=None, lon=None, force=False):
        if not force and code in self.seen_anomalies:
            return
        if not force:
            self.seen_anomalies.add(code)
        now = time.time()
        self.anomaly_popup = {
            "code": str(code)[:32],
            "detail": str(detail)[:110],
            "stamp": clock(now) + " UTC",
            "born": now,
        }
        if lat is not None and lon is not None:
            self.add_blip(lat, lon, str(code)[:18], RED)
        self.status_badge.config(
            text="  ANOMALY DETECTED  ",
            fg="#ff1014",
            highlightbackground="#ff1014",
        )
        append_line(self.geo_area, f"[ANOMALY DETECTED] {code}: {detail}\n")
        self.play_anomaly_sfx()

    def dismiss_anomaly(self):
        self.anomaly_popup = None
        self.anomaly_box = None
        self._update_status_badge()

    def _update_status_badge(self):
        if self.anomaly_popup:
            self.status_badge.config(
                text="  ANOMALY DETECTED  ",
                fg="#ff1014",
                highlightbackground="#ff1014",
            )
        elif self.busy:
            op = TOOLS.get(self.busy, (self.busy,))[0].upper()
            self.status_badge.config(
                text=f"  RUNNING • {op}  ",
                fg=GOLD,
                highlightbackground=GOLD,
            )
        elif self.workers:
            self.status_badge.config(
                text="  LIVE WATCH  ",
                fg=MINT,
                highlightbackground=MINT,
            )
        else:
            self.status_badge.config(
                text="  STANDBY  ",
                fg=CYAN,
                highlightbackground=CYAN,
            )

    def quick_solar(self, switch_to_sun=True):
        if self.workers or self.monitor:
            if not self.worker:
                self.follow = True
            if switch_to_sun:
                self.set_view_mode("sun")
            return
        try:
            n = int(self.solar_duration_var.get().strip())
            if not 1 <= n <= 1440:
                raise ValueError
        except ValueError:
            messagebox.showerror("Duration", "Enter 1–1440 whole minutes (420 = 7 hours).")
            return
        self.minutes.set(str(n))
        self.start()
        if not self.monitor:
            return
        if switch_to_sun:
            self.set_view_mode("sun")
        self.add_blip(40.01, -105.27, "NOAA-SWPC", GOLD)
        self.add_blip(38.99, -76.85, "SDO-AIA", GOLD)
        self.active_links = []
        self._set_intel("WATCH", "STARTING", GOLD)
        hrs = f" ({n / 60:.1f}h)" if n >= 60 else ""
        append_line(
            self.geo_area,
            f"\n[LIVE WATCH] Starting {n}-min{hrs} solar watch (GOES X-ray, SDO, Kp, Protons, RTSW IMF)…\n",
        )
        self._update_stop_button()

    def stop_active(self):
        """Stop either the active tool subprocess or the running live solar monitor."""
        if self.active_proc and self.active_proc.poll() is None:
            try:
                self.active_proc.terminate()
            except OSError:
                pass
            self.active_proc = None
            self.busy = None
            self._set_quick_busy(False)
            append_line(self.geo_area, f"=== [{clock(time.time())} UTC] STOPPED BY OPERATOR ===\n")
            return
        if self.workers and not self.worker:
            for folder in HOME.iterdir():
                if re.fullmatch(r"\d{8}T\d{12}Z", folder.name) and (folder / "monitor.jsonl").is_file() and match(folder, self.workers):
                    self.select(folder)
                    break
        if self.worker:
            self.stop()

    def _update_stop_button(self):
        if not hasattr(self, "geo_stop_btn"):
            return
        can_stop = bool(self.active_proc or self.worker or self.workers)
        self.geo_stop_btn.config(state="normal" if can_stop else "disabled")
        dur_txt = self.solar_duration_var.get().strip() or "420"
        if self.workers or self.monitor:
            self.geo_minutes.config(state="disabled")
            self.solar_quick_btn.config(
                text="☀ VIEW SUN WATCH",
                bg=MINT,
                fg=BG,
                highlightbackground=MINT,
            )
        else:
            self.geo_minutes.config(state="normal")
            self.solar_quick_btn.config(
                text=f"☀ RUN SUN WATCH ({dur_txt}m)",
                bg=GOLD,
                fg=BG,
                highlightbackground=GOLD,
            )

    def handle_quick(self, action_key):
        if action_key == "open-live":
            self.show("live")
        elif action_key in ("seti-scan", "field-watch", "null-manifold", "sandbox-test", "quarantine-test"):
            self.show(action_key)
        elif action_key == "entropy-os":
            self.run_quick("entropy-epoch", ["--trials", "40", "--mode", "os"], is_live=True, label_override="OS ENTROPY (LIVE)")
        elif action_key == "entropy-jitter":
            self.run_quick("entropy-epoch", ["--trials", "40", "--mode", "jitter"], is_live=True, label_override="CPU JITTER (LIVE)")
        elif action_key == "voyager":
            self.run_quick("voyager", [], is_live=True, label_override="VOYAGER 1 (ARCHIVE)")
        elif action_key == "demo":
            self.run_quick("demo", [], is_live=False, label_override="SIM SUITE")
        else:
            self.run_quick(action_key, [], is_live=False)

    def add_blip(self, lat, lon, text, color=CYAN):
        self.blips.append({"lat": lat, "lon": lon, "label": text, "color": color, "born": time.time()})
        if len(self.blips) > 10:
            self.blips = self.blips[-10:]

    def _set_intel(self, key, text, color):
        self.intel[key] = (text, color)
        if key in self.intel_labels:
            self.intel_labels[key].config(text=text, fg=color)

    def _parse_tool_viz(self, key, text):
        """Extract real numerical measurements from tool output for the visualizer."""
        if key == "seti-scan":
            snrs = [(m.group(1), float(m.group(2))) for m in re.finditer(r"(\S+)\s+[\d.]+\s+MHz\s+\|\s+SNR=([\d.]+)", text)]
            if snrs:
                self.viz_tool_data = {"kind": "bars", "title": "SETI PEAK SNR (LIVE)", "items": snrs[:12], "thresh": 8.0, "max": max(15.0, max(v for _, v in snrs) * 1.15)}
                return
        if key == "entropy-epoch":
            m_act = re.search(r"Active Z:\s*([+-]?[\d.]+)", text)
            m_cor = re.search(r"Corr Z:\s*([+-]?[\d.]+)", text)
            m_ctl = re.search(r"Control Z:\s*([+-]?[\d.]+)", text)
            if m_act and m_cor and m_ctl:
                vals = [("ACT Z", abs(float(m_act.group(1)))), ("CORR Z", abs(float(m_cor.group(1)))), ("CTRL Z", abs(float(m_ctl.group(1))))]
                self.viz_tool_data = {"kind": "bars", "title": "ENTROPY |Z| VS 5σ THRESHOLD", "items": vals, "thresh": 5.0, "max": max(6.0, max(v for _, v in vals) * 1.15)}
                return
        if key == "null-manifold":
            m_th = re.search(r"Calibrated null threshold:\s*([\d.]+)", text)
            m_nat = re.search(r"Natural loss:\s*([\d.]+)", text)
            m_hop = re.search(r"loss:\s*([\d.]+)\s*\(anomaly=", text)
            cands = [(f"C{m.group(1)}", float(m.group(2))) for m in re.finditer(r"Candidate #(\d+):\s*loss=([\d.]+)", text)]
            if m_th and cands:
                th = float(m_th.group(1))
                self.viz_tool_data = {"kind": "bars", "title": "NULL MANIFOLD LOSS VS THRESH", "items": cands[:12], "thresh": th, "max": max(th * 2.0, max(v for _, v in cands) * 1.15)}
                return
            if m_th and m_nat and m_hop:
                th = float(m_th.group(1))
                vals = [("NAT", float(m_nat.group(1))), ("HOP", float(m_hop.group(1)))]
                self.viz_tool_data = {"kind": "bars", "title": "NULL MANIFOLD [SIM] LOSS", "items": vals, "thresh": th, "max": max(th * 2.0, max(v for _, v in vals) * 1.15)}
                return
        if key == "voyager":
            m_src = re.search(r"Filterbank\s+(\S+)", text)
            m_dr = re.search(r"drift[^0-9+-]*([+-]?[\d.]+)\s*Hz/s", text, re.I)
            m_res = re.search(r"max residual\s*([\d.]+)\s*Hz", text, re.I)
            if m_dr:
                src = m_src.group(1) if m_src else "FILTERBANK"
                detail = f"DRIFT {m_dr.group(1)} Hz/s"
                if m_res:
                    detail += f"   •   MAX RESIDUAL {m_res.group(1)} Hz"
                self.viz_tool_data = {
                    "kind": "note",
                    "title": f"{src.upper()} FILTERBANK DRIFT",
                    "detail": detail,
                }

    def _parse_telemetry_line(self, line, is_live=False):
        u = line.upper()
        if "SOI-1420" in u and "PROMOTED" in u:
            self.add_blip(38.43, -79.84, "SOI-1420 (SIM)" if not is_live else "SOI-1420", MINT)
            if is_live:
                self.trigger_anomaly("SETI:SOI-1420", "Live candidate promoted above SNR & blc1 filter", 38.43, -79.84)
        elif "PROMOTEDSIGNALOFINTEREST" in u and is_live:
            self.trigger_anomaly("SETI:CANDIDATE", line.strip()[:96], 38.43, -79.84)
        elif "SCIENTIFICANOMALY5SIGMA" in u and is_live:
            self.trigger_anomaly("FIELD:5SIGMA", line.strip()[:96], -23.02, -67.75)
        elif ">=5Σ: TRUE" in u or ">=5σ: TRUE" in u:
            if is_live:
                self.trigger_anomaly("ENTROPY:5SIGMA", line.strip()[:96], 53.24, -2.31)
        elif "OFF_MANIFOLD_ANOMALY=TRUE" in u and is_live:
            self.trigger_anomaly("NULL-MANIFOLD", line.strip()[:96], 38.43, -79.84)
        elif "BELL_VIOLATED=TRUE" in u and is_live:
            self.trigger_anomaly("BELL-CHSH", line.strip()[:96], 53.24, -2.31)
        elif "CAPELLA-LOCAL-001" in u:
            self.add_blip(-23.02, -67.75, "CAPELLA (SIM)" if not is_live else "CAPELLA", GOLD)
        elif "OMEGA BOMB" in u:
            self.add_blip(18.34, -66.75, "OMEGA HALT", RED)
        elif "VOYAGER" in u and "DRIFT" in u:
            self.add_blip(35.43, -116.89, "VOYAGER-1", CYAN)

    def _set_quick_busy(self, running, _label_text=""):
        for b in self.quick_buttons.values():
            b.config(state="disabled" if running else "normal")
        if running:
            self.geo_progress.start(14)
        else:
            self.geo_progress.stop()
        self._update_status_badge()
        self._update_stop_button()

    def run_quick(self, key, extra_args=(), is_live=False, label_override=None):
        if self.busy:
            return
        self.busy = key
        self.active_is_live = is_live
        self.active_op = key
        self.active_op_start = time.time()
        self.viz_tool_data = None
        if is_live:
            self.seen_anomalies = {k for k in self.seen_anomalies if str(k).startswith("SOLAR:")}
        self.active_links = list(TOOL_LINKS.get(key, []))
        op_name = (label_override or TOOLS[key][0]).upper()
        self._set_quick_busy(True, op_name)

        tag = "LIVE/REAL" if is_live else "SIMULATION"
        append_line(self.geo_area, f"\n=== [{clock(time.time())} UTC] LAUNCHING {op_name} [{tag}] ===\n")

        args = [self.exe, key, *extra_args]
        if not is_live and key not in ("voyager", "demo", "entropy-epoch") and "--simulate" not in args:
            args.append("--simulate")

        def stream_exec():
            lines = []
            try:
                if FROZEN and key == "voyager":
                    from voyager import replay

                    out = replay(list(extra_args))
                    self.stream_events.put(("line", (out + "\n", is_live)))
                    self.stream_events.put(("done", (key, "Completed\n\n" + out, 0, is_live)))
                    return
                proc = sp.Popen(
                    args,
                    cwd=HOME,
                    stdout=sp.PIPE,
                    stderr=sp.STDOUT,
                    encoding="utf8",
                    errors="replace",
                    bufsize=1,
                    creationflags=getattr(sp, "CREATE_NO_WINDOW", 0),
                )
                self.active_proc = proc
                for line in proc.stdout:
                    lines.append(line)
                    self.stream_events.put(("line", (line, is_live)))
                rc = proc.wait()
                prefix = "Completed" if rc == 0 else f"Failed ({rc})"
                self.stream_events.put(("done", (key, prefix + "\n\n" + "".join(lines), rc, is_live)))
            except Exception as exc:
                self.stream_events.put(("line", (f"ERROR: {exc}\n", is_live)))
                self.stream_events.put(("done", (key, f"Failed: {exc}", 1, is_live)))
            finally:
                self.active_proc = None

        threading.Thread(target=stream_exec, daemon=True).start()

    # ------------------------------------------------------------------
    # ANIMATION LOOP (Globe rotation + radar sweep + REAL telemetry redraw)
    # ------------------------------------------------------------------
    def animate(self):
        try:
            self.phase += 0.08 if self.busy else (0.04 if self.workers else 0.022)
            self.sweep_angle = (self.sweep_angle + (6.0 if self.busy else 1.8)) % 360.0
            if self.auto_rotate and not self.drag_origin:
                self.lon = ((self.lon + (0.8 if self.busy else 0.25)) + 180) % 360 - 180
            now = time.time()
            self.utc_lbl.config(text=f"UTC {clock(now)}")
            if self.busy and self.active_op_start:
                self.op_timer.config(text=duration(now - self.active_op_start)[3:], fg=GOLD)
            else:
                self.op_timer.config(text="00:00", fg=DIM)

            if self.key == "geoscape":
                if self.view_mode == "sun":
                    if self.anomaly_popup:
                        self.draw_geo_sun()
                else:
                    self.draw_globe()
                self.draw_visualizer()
        finally:
            self.root.after(55, self.animate)

    def draw_globe(self):
        c = self.globe
        w, h = c.winfo_width(), c.winfo_height()
        if w < 40 or h < 40:
            return
        c.delete("all")
        cx, cy = w / 2.0, h / 2.0
        r = max(30.0, min(w, h) * 0.43)

        for gx in range(0, w, 44):
            c.create_line(gx, 0, gx, h, fill="#0a1620")
        for gy in range(0, h, 44):
            c.create_line(0, gy, w, gy, fill="#0a1620")

        br = 18
        for bx, by, sx, sy in ((10, 10, 1, 1), (w - 10, 10, -1, 1), (10, h - 10, 1, -1), (w - 10, h - 10, -1, -1)):
            c.create_line(bx, by, bx + sx * br, by, fill=CYAN, width=2)
            c.create_line(bx, by, bx, by + sy * br, fill=CYAN, width=2)

        glow_col = "#ff1014" if self.anomaly_popup else (GOLD if self.busy else (MINT if self.workers else CYAN))
        c.create_oval(cx - r - 12, cy - r - 12, cx + r + 12, cy + r + 12, outline="#143245", width=1, dash=(4, 5))
        c.create_oval(cx - r - 5, cy - r - 5, cx + r + 5, cy + r + 5, outline=glow_col, width=1)
        c.create_oval(cx - r, cy - r, cx + r, cy + r, fill="#07131d", outline="#285873", width=2)

        for lat_g in (-60, -30, 0, 30, 60):
            seg = []
            for lon_g in range(-180, 185, 10):
                x, y, z = _project(lat_g, lon_g, self.lat, self.lon, r, cx, cy)
                if z >= 0:
                    seg.extend((x, y))
                else:
                    if len(seg) >= 4:
                        c.create_line(*seg, fill="#112b3d" if lat_g else "#1a4259", width=1)
                    seg = []
            if len(seg) >= 4:
                c.create_line(*seg, fill="#112b3d" if lat_g else "#1a4259", width=1)

        for lon_g in range(-180, 180, 30):
            seg = []
            for lat_g in range(-80, 85, 8):
                x, y, z = _project(lat_g, lon_g, self.lat, self.lon, r, cx, cy)
                if z >= 0:
                    seg.extend((x, y))
                else:
                    if len(seg) >= 4:
                        c.create_line(*seg, fill="#112b3d", width=1)
                    seg = []
            if len(seg) >= 4:
                c.create_line(*seg, fill="#112b3d", width=1)

        for poly in CONTINENTS:
            seg = []
            for lat_p, lon_p in poly:
                x, y, z = _project(lat_p, lon_p, self.lat, self.lon, r, cx, cy)
                if z >= -0.02:
                    seg.extend((x, y))
                else:
                    if len(seg) >= 4:
                        c.create_line(*seg, fill="#30a8c7", width=1.6)
                    seg = []
            if len(seg) >= 4:
                c.create_line(*seg, fill="#30a8c7", width=1.6)

        ang = math.radians(self.sweep_angle)
        c.create_line(cx, cy, cx + math.cos(ang) * r, cy + math.sin(ang) * r, fill=glow_col, width=1, dash=(3, 3))

        station_map = {s[0]: s for s in STATIONS}
        live_active = bool(self.workers or self.monitor)
        if live_active:
            arc_color = MINT
            for a_code, b_code in TOOL_LINKS["live"]:
                sa, sb = station_map.get(a_code), station_map.get(b_code)
                if not sa or not sb:
                    continue
                pts = _great_circle(sa[2], sa[3], sb[2], sb[3], steps=18)
                seg = []
                for idx_p, (lat_p, lon_p) in enumerate(pts):
                    alt = 1.0 + 0.04 * math.sin(math.pi * (idx_p / max(1, len(pts) - 1)))
                    x, y, z = _project(lat_p, lon_p, self.lat, self.lon, r * alt, cx, cy)
                    if z >= 0:
                        seg.extend((x, y))
                    else:
                        if len(seg) >= 4:
                            c.create_line(*seg, fill=arc_color, width=1.2, dash=(4, 3))
                        seg = []
                if len(seg) >= 4:
                    c.create_line(*seg, fill=arc_color, width=1.2, dash=(4, 3))

        for code, _name, slat, slon, scol in STATIONS:
            x, y, z = _project(slat, slon, self.lat, self.lon, r, cx, cy)
            if z < 0.05:
                continue
            is_live_ep = code in LIVE_STATION_CODES
            if is_live_ep:
                ep_col = MINT if live_active else GOLD
                rr = 4.2 if live_active else 3.2
                c.create_oval(x - rr, y - rr, x + rr, y + rr, outline=ep_col, width=1.2)
                c.create_oval(x - 2, y - 2, x + 2, y + 2, fill=ep_col, outline="")
                c.create_text(x + 7, y - 6, text=code, fill=INK, font=(MONO, 7, "bold"), anchor="w")
            else:
                c.create_oval(x - 1.8, y - 1.8, x + 1.8, y + 1.8, fill=scol, outline="")
                c.create_text(x + 6, y - 5, text=code, fill=DIM, font=(MONO, 7), anchor="w")

        # Honest endpoint legend
        lx, ly = 16, h - 14
        ep_dot = MINT if live_active else GOLD
        c.create_oval(lx, ly - 3, lx + 6, ly + 3, fill=ep_dot, outline="")
        c.create_text(lx + 11, ly, text="LIVE ENDPOINT", fill=INK, font=(MONO, 7), anchor="w")
        c.create_oval(lx + 102, ly - 2, lx + 106, ly + 2, fill=DIM, outline="")
        c.create_text(lx + 111, ly, text="REF PIN", fill=DIM, font=(MONO, 7), anchor="w")

        now = time.time()
        self.blips = [b for b in self.blips if now - b["born"] < 14.0]
        for b in self.blips:
            x, y, z = _project(b["lat"], b["lon"], self.lat, self.lon, r, cx, cy)
            if z < 0.0:
                continue
            age = (now - b["born"]) % 2.0
            ring_r = 5.0 + age * 11.0
            c.create_oval(x - ring_r, y - ring_r, x + ring_r, y + ring_r, outline=b["color"], width=1.6)
            c.create_line(x - 7, y, x + 7, y, fill=b["color"], width=1)
            c.create_line(x, y - 7, x, y + 7, fill=b["color"], width=1)
            c.create_text(x + 10, y + 8, text=b["label"], fill=b["color"], font=(MONO, 7, "bold"), anchor="w")

        ns = "N" if self.lat >= 0 else "S"
        ew = "E" if self.lon >= 0 else "W"
        self.coords_lbl.config(text=f"{abs(self.lat):.0f}°{ns} {abs(self.lon):.0f}°{ew}")

        self.draw_anomaly_popup(c, w, h)

    def draw_anomaly_popup(self, c, w, h):
        if not self.anomaly_popup:
            self.anomaly_box = None
            return
        pop = self.anomaly_popup
        pulse = 0.5 + 0.5 * math.sin((time.time() - pop["born"]) * 7.5)
        border_col = "#ff1014" if pulse > 0.35 else "#990a10"
        hot_col = "#ff6652" if pulse > 0.45 else "#ff2820"

        pw = min(max(300, int(w * 0.80)), 430)
        ph = 116
        x0 = (w - pw) / 2.0
        y0 = max(14.0, (h - ph) / 2.0 - 8.0)
        x1 = x0 + pw
        y1 = y0 + ph
        self.anomaly_box = (x0, y0, x1, y1)

        c.create_rectangle(x0 - 3, y0 - 3, x1 + 3, y1 + 3, fill="", outline="#5c0408", width=4)
        c.create_rectangle(x0, y0, x1, y1, fill="#05070a", outline=border_col, width=2)

        br = 16
        for bx, by, sx, sy in ((x0 - 6, y0 - 6, 1, 1), (x1 + 6, y0 - 6, -1, 1), (x0 - 6, y1 + 6, 1, -1), (x1 + 6, y1 + 6, -1, -1)):
            c.create_line(bx, by, bx + sx * br, by, fill=hot_col, width=2)
            c.create_line(bx, by, bx, by + sy * br, fill=hot_col, width=2)

        tx, ty = x0 + 54, y0 + ph / 2.0
        top = (tx, ty - 34)
        bl = (tx - 34, ty + 28)
        brp = (tx + 34, ty + 28)
        for (ax, ay), (bx, by) in ((top, bl), (top, brp), (bl, brp)):
            _draw_blade(c, ax, ay, bx, by, 10.5, "#6e060b", tip_ratio=1.35)
            _draw_blade(c, ax, ay, bx, by, 6.2, border_col, tip_ratio=1.35)
            _draw_blade(c, ax, ay, bx, by, 2.0, hot_col, tip_ratio=1.35)
        _draw_blade(c, tx, ty - 16, tx, ty + 10, 6.2, border_col, tip_ratio=1.3)
        _draw_blade(c, tx, ty - 15, tx, ty + 9, 2.2, hot_col, tip_ratio=1.3)
        _draw_blade(c, tx, ty + 16, tx, ty + 22, 6.2, border_col, tip_ratio=1.1)
        _draw_blade(c, tx, ty + 17, tx, ty + 21, 2.2, hot_col, tip_ratio=1.1)

        text_x = x0 + 104
        c.create_text(text_x, y0 + 24, text="▲  ANOMALY DETECTED", fill=hot_col, font=(MONO, 11, "bold"), anchor="w")
        c.create_text(text_x, y0 + 48, text=pop["code"], fill=INK, font=(MONO, 11, "bold"), anchor="w")
        c.create_text(text_x, y0 + 70, text=pop["detail"], fill=DIM, font=(MONO, 8), anchor="w", width=pw - 118)
        c.create_text(text_x, y0 + 96, text=pop["stamp"], fill="#b84a4e", font=(MONO, 8), anchor="w")
        c.create_text(x1 - 12, y0 + 96, text="[ ACKNOWLEDGE ]", fill=GOLD, font=(MONO, 8, "bold"), anchor="e")

    def draw_visualizer(self):
        """100% REAL data-driven visualizer — zero fake bouncing bars or random sine waves."""
        c = self.viz
        w, h = c.winfo_width(), c.winfo_height()
        if w < 60 or h < 24:
            return
        c.delete("all")

        # Mode 1: Real tool measurement bars (after SETI, Entropy, Null Manifold, Voyager run)
        if self.viz_tool_data and self.viz_tool_data["kind"] == "bars":
            td = self.viz_tool_data
            self.viz_title.config(text=td["title"], fg=CYAN)
            self.viz_state.config(text="MEASURED OUTPUT", fg=MINT)
            items = td["items"]
            vmax = max(1e-6, td["max"])
            thresh = td["thresh"]
            pad_l, pad_r, top_y, bot_y = 12, 12, 12, h - 18
            # Threshold line
            ty = bot_y - (bot_y - top_y) * min(1.0, thresh / vmax)
            c.create_line(pad_l, ty, w - pad_r, ty, fill=RED, dash=(4, 3))
            c.create_text(w - pad_r, max(10, ty - 7), text=f"THRESH {thresh:.3g}", fill=RED, font=(MONO, 7), anchor="e")
            bw = (w - pad_l - pad_r) / max(1, len(items))
            for i, (name, val) in enumerate(items):
                frac = max(0.02, min(1.0, val / vmax))
                x0 = pad_l + i * bw + 4
                x1 = x0 + max(6, bw - 8)
                y0 = bot_y - (bot_y - top_y) * frac
                col = RED if val >= thresh else MINT
                c.create_rectangle(x0, y0, x1, bot_y, fill=col, outline="")
                c.create_text((x0 + x1) / 2, bot_y + 9, text=str(name)[:7], fill=DIM, font=(MONO, 7))
                c.create_text((x0 + x1) / 2, max(8, y0 - 6), text=f"{val:.2f}", fill=INK, font=(MONO, 7))
            return

        # Mode 1b: Measured scalar summary card (e.g. Filterbank HDF5 / Voyager drift)
        if self.viz_tool_data and self.viz_tool_data["kind"] == "note":
            td = self.viz_tool_data
            self.viz_title.config(text=td["title"], fg=CYAN)
            self.viz_state.config(text="MEASURED OUTPUT", fg=MINT)
            mid = h / 2.0
            c.create_line(14, mid - 18, w - 14, mid - 18, fill=LINE)
            c.create_line(14, mid + 18, w - 14, mid + 18, fill=LINE)
            c.create_text(
                w / 2.0,
                mid,
                text=td.get("detail", td["title"]),
                fill=MINT,
                font=(MONO, 10, "bold"),
            )
            return

        # Mode 2: Real Live Space-Weather Telemetry (GOES X-ray sparkline + 4 real meters)
        has_live_rows = any(r.get("feed") in ("primary", "secondary", "kp", "proton", "mag") and r.get("status") != "error" for r in self.rows)
        if not has_live_rows:
            self.viz_title.config(text="TELEMETRY VISUALIZER  •  NO LIVE DATA", fg=DIM)
            self.viz_state.config(text="REAL DATA ONLY", fg=DIM)
            mid = h / 2.0
            c.create_line(14, mid, w - 14, mid, fill=LINE_HI, dash=(4, 4))
            c.create_text(
                w / 2.0,
                mid - 12,
                text="NO LIVE SIGNAL  —  START LIVE WATCH OR RUN AN OBSERVATION",
                fill=DIM,
                font=(MONO, 8),
            )
            return

        self.viz_title.config(text="LIVE TELEMETRY  •  GOES X-RAY + SPACE WEATHER METERS", fg=MINT)
        split_x = int(w * 0.60)
        pad_l, top_y, bot_y = 46, 12, h - 18

        # Left panel: Real GOES log10 X-ray flux sparkline (1e-8 .. 1e-4 W/m²)
        lo_log, hi_log = -8.0, -4.0
        for val_log, lbl in ((-8.0, "A1"), (-7.0, "B1"), (-6.0, "C1"), (-5.0, "M1"), (-4.0, "X1")):
            y = bot_y - (bot_y - top_y) * (val_log - lo_log) / (hi_log - lo_log)
            c.create_line(pad_l, y, split_x - 10, y, fill=RED if val_log == -6.0 else LINE, dash=(3, 3) if val_log == -6.0 else ())
            c.create_text(pad_l - 6, y, text=lbl, fill=RED if val_log == -6.0 else DIM, font=(MONO, 7), anchor="e")

        series = [
            [(r["sample"], r["data"]["flux"]) for r in self.rows if r["feed"] == name and r["status"] != "error" and "sample" in r]
            for name in ("primary", "secondary")
        ]
        all_t = [t for s in series for t, _ in s]
        if all_t:
            tmin, tmax = min(all_t), max(all_t)
            tspan = max(1.0, tmax - tmin)
            for s, col in zip(series, (MINT, BLUE)):
                if not s:
                    continue
                pts = []
                for t, v in sorted(s)[-120:]:
                    lx = max(lo_log, min(hi_log, math.log10(max(1e-9, v))))
                    x = pad_l + (split_x - 10 - pad_l) * ((t - tmin) / tspan) if len(s) > 1 else (pad_l + split_x - 10) / 2
                    y = bot_y - (bot_y - top_y) * (lx - lo_log) / (hi_log - lo_log)
                    pts.extend((x, y))
                if len(pts) >= 4:
                    c.create_line(*pts, fill=col, width=1.6)
                elif len(pts) == 2:
                    c.create_oval(pts[0] - 2.5, pts[1] - 2.5, pts[0] + 2.5, pts[1] + 2.5, fill=col, outline="")
            self.viz_state.config(text=f"{len(all_t)} REAL SAMPLES", fg=MINT)

        # Divider
        c.create_line(split_x, 8, split_x, h - 8, fill=LINE_HI)

        # Right panel: 4 real physical telemetry meters
        m = self.live_metrics
        xray_v = m["xray"]
        kp_v = m["kp"]
        prot_v = m["proton"]
        bt_v = m["bt"]
        bz_v = m["bz"]

        meters = [
            (
                "XRAY",
                (max(-8.0, min(-4.0, math.log10(max(1e-9, xray_v)))) + 8.0) / 4.0 if xray_v else 0.0,
                flare_class(xray_v) if xray_v else "—",
                bool(xray_v and xray_v >= 1e-6),
            ),
            (
                "KP",
                min(1.0, kp_v / 9.0) if kp_v is not None else 0.0,
                f"{kp_v:.1f}" if kp_v is not None else "—",
                bool(kp_v is not None and kp_v >= 5.0),
            ),
            (
                "PROT",
                (max(-2.0, min(3.0, math.log10(max(0.01, prot_v)))) + 2.0) / 5.0 if prot_v is not None else 0.0,
                f"{prot_v:.1f}" if prot_v is not None else "—",
                bool(prot_v is not None and prot_v >= 10.0),
            ),
            (
                "IMF",
                min(1.0, (bt_v or 0.0) / 25.0) if bt_v is not None else 0.0,
                f"{bt_v:.1f}" if bt_v is not None else "—",
                bool((bz_v is not None and bz_v <= -10.0) or (bt_v is not None and bt_v >= 15.0)),
            ),
        ]
        avail_w = w - split_x - 16
        bw = avail_w / len(meters)
        for i, (mname, frac, vtxt, alert) in enumerate(meters):
            x0 = split_x + 10 + i * bw + 3
            x1 = x0 + max(8, bw - 8)
            c.create_rectangle(x0, top_y, x1, bot_y, fill="#0c1722", outline=LINE)
            if vtxt != "—":
                y0 = bot_y - (bot_y - top_y) * max(0.04, frac)
                c.create_rectangle(x0 + 1, y0, x1 - 1, bot_y - 1, fill=RED if alert else CYAN, outline="")
            c.create_text((x0 + x1) / 2, bot_y + 9, text=mname, fill=DIM, font=(MONO, 7))
            c.create_text((x0 + x1) / 2, top_y - 5, text=vtxt, fill=RED if alert else INK, font=(MONO, 7, "bold"))

    # ------------------------------------------------------------------
    # SOLAR & SPACE WEATHER MONITOR (existing live tab, upgraded to 6 feeds)
    # ------------------------------------------------------------------
    def build_live(self):
        title = box(self.live, BG)
        title.pack(fill="x")
        label(title, "Solar & space-weather monitor", 18, INK, True).pack(side="left")
        self.session = ttk.Combobox(
            title, state="readonly", width=25, font=(MONO, 10)
        )
        self.session.pack(side="right", pady=6)
        self.session.bind(
            "<<ComboboxSelected>>", lambda e: self.select(HOME / self.session.get())
        )
        label(title, "Session (UTC)  ", 10, DIM).pack(side="right")
        self.state = label(self.live, "", 11, MINT, True, mono=True)
        self.state.pack(fill="x", pady=(5, 4))
        self.progress = ttk.Progressbar(self.live, maximum=100)
        self.progress.pack(fill="x", pady=(0, 10))
        controls = box(self.live, BG)
        controls.pack(fill="x")
        self.minutes = ttk.Combobox(
            controls, textvariable=self.solar_duration_var, values=["3", "15", "30", "60", "420", "1440"], width=6, font=(FONT, 11)
        )
        self.minutes.pack(side="left")
        label(controls, " minutes   ", 10, DIM).pack(side="left")
        self.start_button = button(controls, "Start", self.start, True)
        self.start_button.pack(side="left")
        self.stop_button = button(controls, "Stop run", self.stop)
        self.stop_button.pack(side="left", padx=7)
        button(controls, "Open folder", lambda: open_path(self.folder or HOME)).pack(
            side="right"
        )
        button(controls, "View log", self.log).pack(side="right", padx=7)
        area = box(self.live, BG)
        area.pack(fill="both", expand=True, pady=(14, 8))
        area.columnconfigure(0, weight=5, uniform="panes")
        area.columnconfigure(1, weight=6, uniform="panes")
        area.rowconfigure(0, weight=1)
        sun = box(area, "#000000", border=LINE)
        sun.grid(row=0, column=0, sticky="nsew", padx=(0, 10))
        sun.grid_propagate(False)
        sun.pack_propagate(False)
        label(sun, "NASA SDO   /   AIA 171 Å", 10, GOLD, True, mono=True).pack(
            anchor="w", padx=14, pady=9
        )
        self.caption = label(sun, "", 9, DIM)
        self.caption.pack(side="bottom", pady=7)
        self.image = tk.Canvas(sun, bg="black", highlightthickness=0, width=1, height=1)
        self.image.pack(fill="both", expand=True)
        self.image.bind("<Configure>", lambda e: self.draw_image())
        self.image.bind("<Button-1>", lambda e: self.open_image())
        data = box(area, PANEL, border=LINE)
        data.grid(row=0, column=1, sticky="nsew")
        label(data, "Solar X-ray flux", 14, INK, True).pack(
            anchor="w", padx=14, pady=(11, 0)
        )
        label(data, "NOAA GOES   /   0.1–0.8 nm   /   W/m²", 9, DIM, mono=True).pack(
            anchor="w", padx=14
        )
        self.readings = []
        for color in (MINT, BLUE):
            line = label(data, "", 11, color, True, mono=True)
            line.pack(fill="x", padx=14, pady=(8, 0))
            self.readings.append(line)
        self.graph = tk.Canvas(data, bg=PANEL, highlightthickness=0, width=1, height=1)
        self.graph.pack(fill="both", expand=True, padx=10, pady=10)
        self.graph.bind("<Configure>", lambda e: self.chart())
        self.info = label(self.live, "", 10, DIM, mono=True)
        self.info.pack(fill="x", pady=(0, 6))
        self.feedlines = []
        for _feed in FEEDS:
            l = label(self.live, "", 9, mono=True)
            l.pack(fill="x", pady=1)
            self.feedlines.append(l)

    def select(self, folder):
        self.folder, self.sig, self.rows, self.bad = folder, None, [], 0
        self.session.set(folder.name)
        self.update_data()

    def update_data(self):
        if self.folder:
            stat = (self.folder / "monitor.jsonl").stat()
            sig = (stat.st_size, stat.st_mtime_ns)
            if sig != self.sig:
                self.rows, self.bad = load_rows(self.folder)
                self.sig = sig
                self.chart()
        self.worker = match(self.folder, self.workers)
        if self.key == "live":
            self.draw_image()
        if self.worker:
            p, minutes, start = self.worker
            if self.solar_duration_var.get() != str(minutes):
                self.solar_duration_var.set(str(minutes))
            elapsed = time.time() - start
            remaining = f"Running   /   PID {p.pid}    •    {duration(elapsed)} elapsed    •    {duration(minutes * 60 - elapsed)} left"
            self.progress["value"] = min(100, 100 * elapsed / (60 * minutes))
        else:
            complete = self.folder and (self.folder / "complete").exists()
            self.progress["value"] = 100 if complete else 0
            remaining = (
                ("Completed" if complete else "Inactive session")
                if self.folder
                else "Ready to start"
            )
        self.state.config(text=remaining, fg=MINT if self.worker else DIM)
        if hasattr(self, "geo_solar_status"):
            short_polls = len({r.get("poll") for r in self.rows})
            if self.worker:
                p, minutes, start = self.worker
                elapsed = time.time() - start
                self.geo_solar_status.config(
                    text=f"WATCH ACTIVE  •  {duration(minutes * 60 - elapsed)} left  •  {short_polls} polls",
                    fg=MINT,
                )
                self.geo_solar_progress["value"] = min(100, 100 * elapsed / (60 * minutes))
            elif self.folder and (self.folder / "complete").exists():
                self.geo_solar_status.config(
                    text=f"WATCH COMPLETE  •  {short_polls} polls saved",
                    fg=CYAN,
                )
                self.geo_solar_progress["value"] = 100
            else:
                self.geo_solar_status.config(
                    text=f"SOLAR WATCH: IDLE  •  {short_polls} saved polls" if short_polls else "SOLAR WATCH: IDLE  •  READY TO START",
                    fg=DIM,
                )
                self.geo_solar_progress["value"] = 0
        if self.view_mode == "sun":
            self.draw_geo_sun()
        self.pulse.config(
            text="● LIVE WATCH" if self.workers else ("● RUNNING" if self.busy else "● STANDBY"),
            fg=GOLD if self.busy else (MINT if self.workers else CYAN),
        )
        self._set_intel(
            "WATCH",
            "ACTIVE" if self.workers else ("COMPLETE" if (self.folder and (self.folder / "complete").exists()) else "IDLE"),
            MINT if self.workers else DIM,
        )
        self._update_status_badge()
        self._update_stop_button()
        self.start_button.config(
            state="disabled" if self.workers or self.monitor else "normal"
        )
        self.start_button.config(bg=BAR if self.workers or self.monitor else GOLD)
        self.stop_button.config(state="normal" if self.worker else "disabled")

        last = self.rows[-1]["t"] if self.rows else None
        count = len({r.get("poll") for r in self.rows})
        err_count = sum(r["status"] == "error" for r in self.rows)
        msg = f"{count} polls   /   {len(self.rows)} records   /   {err_count} errors"
        if self.bad:
            msg += f"   /   {self.bad} unreadable"
        if last:
            msg += f"   /   Last write {clock(last)} UTC"
        late = self.worker and time.time() - (last or self.worker[2]) > 95
        self.info.config(
            text=msg + ("   •   Update overdue" if late else ""),
            fg=GOLD if late or self.bad else DIM,
        )

        # Only trigger error-burst alert for active worker with >= 6 consecutive errors
        if self.worker and len(self.rows) >= 6 and all(r["status"] == "error" for r in self.rows[-6:]):
            self.trigger_anomaly(
                "SOLAR:ERR-BURST",
                "6+ consecutive feed errors during live monitoring",
                40.01,
                -105.27,
            )

        feed_labels = ["GOES primary", "GOES secondary", "SDO image", "NOAA Kp", "GOES Protons", "RTSW IMF"]
        stale_limits = [600, 600, SOLAR_FRAME_MAX_AGE, 25200, 1800, 1800]
        latest_xray = None

        for i, feed_key in enumerate(FEEDS):
            row = next((r for r in reversed(self.rows) if r["feed"] == feed_key), None)
            name = feed_labels[i]
            status = "Waiting" if self.worker else "No data"
            color = DIM
            if i < 2:
                self.readings[i].config(text=name + "    —")
            if row:
                status = row["status"].capitalize()
                if status == "Error":
                    status += "   " + str(row.get("error", "Feed unavailable"))[:68]
                    color = GOLD
                else:
                    stamp = row["sample"]
                    if not -SOLAR_CLOCK_SKEW <= time.time() - stamp <= stale_limits[i]:
                        status = "Stale"
                    if status == "Stale":
                        color = GOLD
                    current = self.worker and status != "Stale"
                    d = row["data"]
                    if i == 2 and "SUVI" in str(d.get("source", "")).upper():
                        name = "GOES SUVI 171Å"
                    if i < 2:
                        name = "GOES-" + str(d.get("satellite", "?"))
                        flag = d.get("electron_contaminaton", d.get("electron_contamination"))
                        flux = d["flux"]
                        cls = flare_class(flux)
                        self.readings[i].config(
                            text=f"{name}      {flux:.4e} ({cls})" + ("   Flagged" if flag else "")
                        )
                        if i == 0 or latest_xray is None:
                            latest_xray = flux
                        self._set_intel("XRAY", f"{cls}", RED if flux >= 1e-6 else MINT)
                        if flag:
                            color = GOLD
                            status += " (contamination)"
                            if current:
                                self.trigger_anomaly(
                                    f"SOLAR:{name}:CONTAM",
                                    f"{name} electron contamination flagged at {clock(stamp)} UTC",
                                    40.01,
                                    -105.27,
                                )
                        if current and not flag and flux >= 1e-6:
                            self.trigger_anomaly(
                                f"SOLAR:{name}:{cls}:{clock(stamp)}",
                                f"Live {name} flare: {flux:.2e} W/m² ({cls})",
                                40.01,
                                -105.27,
                            )
                        elif current and not flag:
                            prior = [r["data"]["flux"] for r in self.rows if r["feed"] == feed_key and r["status"] != "error" and "data" in r][-15:-1]
                            if len(prior) >= 5:
                                med = statistics.median(prior)
                                if med > 0 and flux >= med * 3.0 and flux >= 3e-7:
                                    self.trigger_anomaly(
                                        f"SOLAR:{name}:SURGE:{clock(stamp)}",
                                        f"{name} X-ray surge {flux / med:.1f}× baseline ({cls})",
                                        40.01,
                                        -105.27,
                                    )
                    elif feed_key == "kp":
                        kp = d["kp"]
                        self.live_metrics["kp"] = kp
                        status += f"  Kp={kp:.2f}"
                        self._set_intel("KP", f"{kp:.2f}", RED if kp >= 5.0 else MINT)
                        if current and kp >= 5.0:
                            self.trigger_anomaly(
                                f"SOLAR:KP:{kp:.1f}:{clock(stamp)}",
                                f"Geomagnetic storm Kp={kp:.2f} (NOAA G1+ threshold)",
                                40.01,
                                -105.27,
                            )
                    elif feed_key == "proton":
                        pf = d["flux"]
                        self.live_metrics["proton"] = pf
                        status += f"  {pf:.2f} pfu (>=10 MeV)"
                        self._set_intel("PROTON", f"{pf:.1f}", RED if pf >= 10.0 else MINT)
                        if current and pf >= 10.0:
                            self.trigger_anomaly(
                                f"SOLAR:PROTON:{clock(stamp)}",
                                f"Solar radiation storm >=10 MeV protons: {pf:.1f} pfu (NOAA S1+)",
                                40.01,
                                -105.27,
                            )
                    elif feed_key == "mag":
                        bt, bz = d["bt"], d["bz_gsm"]
                        self.live_metrics["bt"] = bt
                        self.live_metrics["bz"] = bz
                        status += f"  Bt={bt:.1f} nT  Bz={bz:+.1f} nT ({d.get('source', 'RTSW')})"
                        alert = bz <= -10.0 or bt >= 15.0
                        self._set_intel("IMF", f"{bt:.1f}/{bz:+.1f}", RED if alert else MINT)
                        if current and alert:
                            self.trigger_anomaly(
                                f"SOLAR:IMF:{clock(stamp)}",
                                f"Interplanetary shock/southward IMF: Bt={bt:.1f} nT, Bz={bz:+.1f} nT",
                                40.01,
                                -105.27,
                            )
                    status += f"    /    {'File updated' if i == 2 else 'Observed'} {clock(stamp)} UTC"
                status += f"    /    Checked {clock(row['t'])} UTC"
            self.feedlines[i].config(text=f"{name:15s}  {status}", fg=color)

        self.live_metrics["xray"] = latest_xray

    def latest_solar_image(self):
        return next((r for r in reversed(self.rows) if r["feed"] == "SDO"), None)

    def solar_image_caption(self, row):
        last = self.latest_solar_image()
        stale = row["status"] == "stale" or not (
            -SOLAR_CLOCK_SKEW <= time.time() - row["sample"] <= SOLAR_FRAME_MAX_AGE
        )
        failed = last["status"] == "error"
        if stale:
            freshness = "STALE"
        elif self.worker and not failed:
            freshness = row["status"].upper()
        else:
            freshness = "SAVED"
        if failed:
            freshness += " • FEED ERROR"
        source = "GOES SUVI 171 Å" if "SUVI" in str(row["data"].get("source", "")).upper() else "SDO 171 Å"
        stamp = time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime(row["sample"]))
        return f"{freshness}  •  {source}  •  File updated {stamp}", stale or failed

    def draw_image(self):
        c = self.image
        w, h = c.winfo_width(), c.winfo_height()
        row = next(
            (r for r in reversed(self.rows) if r["feed"] == "SDO" and "sample" in r),
            None,
        )
        self.picture = None
        c.delete("all")
        last = self.latest_solar_image()
        failed = last and last["status"] == "error"
        self.caption.config(
            text="Solar image feed unavailable" if failed else "Waiting for a solar image",
            fg=GOLD if failed else DIM,
        )
        if not row or min(w, h) < 10:
            return
        ext = row["data"].get("ext", ".jpg")
        if ext not in (".jpg", ".png"):
            ext = ".jpg"
        path = self.folder / (row["data"]["sha256"] + ext)
        try:
            if self.photo_key != (path, w, h):
                with Image.open(path) as img:
                    if img.format not in ("JPEG", "PNG") or img.width != img.height or img.width > 2048:
                        raise ValueError
                    size = min(w, h, 512)
                    self.photo = tk_photo(
                        img.resize((size, size), Image.Resampling.LANCZOS)
                    )
                    self.photo_key = (path, w, h)
            c.create_image(w / 2, h / 2, image=self.photo)
            c.configure(cursor="hand2")
            self.picture = path
            caption, warning = self.solar_image_caption(row)
            self.caption.config(text=caption, fg=GOLD if warning else DIM)
        except (ValueError, OSError, Image.DecompressionBombError):
            self.caption.config(text="Frame missing or unreadable")

    def open_image(self):
        if getattr(self, "picture", None) and self.picture.exists():
            open_path(self.picture)

    def chart(self):
        c = self.graph
        c.delete("all")
        w, h = c.winfo_width() - 15, c.winfo_height() - 30
        series = [
            {
                r["sample"]: r["data"]["flux"]
                for r in self.rows
                if r["feed"] == name
                and r["status"] == "new"
                and not r["data"].get(
                    "electron_contaminaton", r["data"].get("electron_contamination")
                )
            }
            for name in ("primary", "secondary")
        ]
        points = [p for s in series for p in s.items()]
        if not points or h < 35:
            c.create_text(
                10, 15, text="Waiting for valid samples", fill=DIM, anchor="w"
            )
            return
        xs, ys = zip(*points)
        lo, hi = min(ys), max(ys)
        pad = max((hi - lo) * 0.15, hi * 0.01)
        lo, hi = lo - pad, hi + pad
        span = max(xs) - min(xs)
        for j in range(3):
            y = 12 + (h - 12) * j / 2
            c.create_line(83, y, w, y, fill=LINE)
            c.create_text(
                77,
                y,
                text=f"{hi - (hi - lo) * j / 2:.3e}",
                font=(MONO, 9),
                anchor="e",
                fill=DIM,
            )
        for s, color in zip(series, (MINT, BLUE)):
            prev = None
            for t, v in sorted(s.items()):
                x = 83 + (w - 83) * (t - min(xs)) / span if span else (w + 83) / 2
                y = 12 + (h - 12) * (hi - v) / (hi - lo)
                if prev and t - prev[0] <= 90:
                    c.create_line(*prev[1:], x, y, fill=color, width=2)
                if len(s) < 70 or not prev or t - prev[0] > 90:
                    c.create_oval(x - 3, y - 3, x + 3, y + 3, fill=color, outline="")
                prev = t, x, y
        c.create_text(83, h + 15, text=clock(min(xs)) + " UTC", anchor="w", fill=DIM)
        if span:
            c.create_text(w, h + 15, text=clock(max(xs)), anchor="e", fill=DIM)

    def refresh(self):
        try:
            self.workers = active()
            if self.monitor and self.monitor.poll() is not None:
                code = self.monitor.returncode
                self.monitor = None
                if code:
                    messagebox.showerror(
                        "Monitor exited",
                        f"Exit {code}. Check Python and write access to {HOME}.",
                    )
            folders = sorted(
                (
                    f
                    for f in HOME.iterdir()
                    if re.fullmatch(r"\d{8}T\d{12}Z", f.name)
                    and f.is_dir()
                    and (f / "monitor.jsonl").is_file()
                ),
                reverse=True,
            )
            self.session["values"] = [f.name for f in folders]
            if folders and (
                self.folder not in folders or getattr(self, "follow", False)
            ):
                f = next((x for x in folders if match(x, self.workers)), folders[0])
                self.select(f)
                if self.worker:
                    self.follow = False
            if not folders:
                self.folder = None
                self.rows = []
                self.session.set("")
                self.chart()
                self.draw_image()
            self.update_data()
        except (OSError, ValueError, psutil.Error) as exc:
            self.state.config(text=f"Unable to refresh: {exc}", fg=GOLD)
        finally:
            self.root.after(2000, self.refresh)

    def receive(self):
        try:
            while not self.stream_events.empty():
                kind, payload = self.stream_events.get()
                if kind == "line":
                    line, is_live = payload
                    append_line(self.geo_area, line)
                    self._parse_telemetry_line(line, is_live=is_live)
                elif kind == "done":
                    key, result, rc, is_live = payload
                    summary = explain_result(key, result, is_live=is_live, rc=rc)
                    full_result = result + summary
                    self.results[key] = full_result
                    self.busy = None
                    self._parse_tool_viz(key, result)
                    self._set_quick_busy(False)
                    status = "COMPLETE" if rc == 0 else f"FAILED ({rc})"
                    append_line(self.geo_area, summary)
                    append_line(
                        self.geo_area,
                        f"=== [{clock(time.time())} UTC] {TOOLS[key][0].upper()} {status} ===\n",
                    )
                    if self.key not in ("live", "geoscape") and hasattr(self, "run_button"):
                        self.run_button.config(state="normal")
                        if getattr(self, "benchmark_button", None) is not None:
                            self.benchmark_button.config(state="normal")
                        if self.key == key:
                            write(self.area, full_result)

            while not self.events.empty():
                key, result = self.events.get()
                is_live = self.active_is_live
                rc = 0 if result.startswith("Completed") else 1
                summary = explain_result(key, result, is_live=is_live, rc=rc)
                full_result = result + summary
                self.results[key] = full_result
                self.busy = None
                self._parse_tool_viz(key, result)
                self._set_quick_busy(False)
                if is_live:
                    for line in result.splitlines():
                        self._parse_telemetry_line(line, is_live=True)
                if self.key not in ("live", "geoscape") and hasattr(self, "run_button"):
                    self.run_button.config(state="normal")
                    if getattr(self, "benchmark_button", None) is not None:
                        self.benchmark_button.config(state="normal")
                    if self.key == key:
                        write(self.area, full_result)
        finally:
            self.root.after(100, self.receive)

    def start(self):
        try:
            n = int(self.minutes.get())
            if not 1 <= n <= 1440:
                raise ValueError
            if active() or self.monitor:
                return
            self.monitor = sp.Popen(
                [sys.executable, "--solar-worker", str(n)]
                if FROZEN
                else [self.exe, "live", str(n)],
                env={**os.environ, "PYINSTALLER_RESET_ENVIRONMENT": "1"}
                if FROZEN
                else None,
                cwd=HOME,
                creationflags=getattr(sp, "CREATE_NO_WINDOW", 0),
                start_new_session=(os.name != "nt"),
                stdin=sp.DEVNULL,
                stdout=sp.DEVNULL,
                stderr=sp.DEVNULL,
            )
            self.start_button.config(state="disabled")
            self.follow = True
            self.state.config(text="Starting live monitor…")
        except ValueError:
            messagebox.showerror("Duration", "Enter 1–1440 whole minutes.")
        except OSError as e:
            messagebox.showerror("Could not start", str(e))

    def stop(self):
        current = self.worker
        folder = self.folder
        if not current or not messagebox.askyesno(
            "Stop monitoring?",
            f"Stop {folder.name} (PID {current[0].pid})?\nThis also ends its CLI run. Saved readings stay on disk.",
        ):
            return
        if current != match(folder, active()) or not current[0].is_running():
            return
        try:
            if (folder / "session.json").exists():
                (folder / "stop.request").touch()
            else:
                current[0].terminate()
            self.state.config(text="Stopping after current request…")
        except (OSError, psutil.Error) as e:
            messagebox.showerror("Could not stop", str(e))

    def close(self):
        if (
            self.monitor
            and self.monitor.poll() is None
            and not messagebox.askyesno(
                "Leave monitoring running?",
                "The monitor will continue in the background. Reopen XenoLink to stop it. Close the viewer?",
            )
        ):
            return
        self.root.destroy()

    def log(self):
        if not self.folder:
            return
        win = tk.Toplevel(self.root)
        win.title("Poll log  /  " + self.folder.name)
        win.geometry("830x460")
        win.configure(bg=BG)
        apply_dark_titlebar(win)
        area = output(win)
        write(
            area,
            "\n".join(
                json.dumps(
                    {k: v for k, v in r.items() if k not in ("t", "sample")},
                    ensure_ascii=False,
                )
                for r in reversed(self.rows)
            ),
        )

    def show(self, key):
        self.key = key
        for k, b in self.nav.items():
            b.config(bg=LINE if k == key else PANEL, fg=GOLD if k == key else INK)
        self.geoscape.pack_forget()
        self.live.pack_forget()
        self.tools.pack_forget()
        if key == "geoscape":
            self.geoscape.pack(fill="both", expand=True)
            return
        if key == "live":
            self.live.pack(fill="both", expand=True)
            self.draw_image()
            return
        for widget in self.tools.winfo_children():
            widget.destroy()
        self.tools.pack(fill="both", expand=True)
        name, desc = TOOLS[key]
        label(self.tools, name.upper(), 18, CYAN, True).pack(anchor="w")
        label(self.tools, desc, 10, DIM, wraplength=740, justify="left").pack(
            anchor="w", pady=(5, 14)
        )
        form = box(self.tools, BG)
        form.pack(fill="x", pady=(0, 6))
        live_row = box(self.tools, BG)
        live_row.pack(fill="x", pady=(0, 4))
        self.fields = {}
        self.file_vars = {}

        def field(parent, title, value, choices=None, width=12):
            label(parent, title, 9, DIM).pack(side="left", padx=(0, 5))
            widget = (
                ttk.Combobox(parent, values=choices, state="readonly", width=width)
                if choices
                else tk.Entry(parent, width=width, font=(MONO, 10), bg=BAR, fg=INK, insertbackground=CYAN, relief="flat")
            )
            if choices:
                widget.set(value)
            else:
                widget.insert(0, value)
            widget.pack(side="left", padx=(0, 12))
            self.fields[title] = widget

        def file_picker(parent, title, filetypes):
            var = tk.StringVar()
            self.file_vars[title] = var

            def pick():
                chosen = filedialog.askopenfilename(filetypes=filetypes)
                if chosen:
                    var.set(chosen)

            button(parent, title, pick).pack(side="left", padx=(0, 6))
            lbl = label(parent, "", 8, MINT, mono=True)
            lbl.pack(side="left", padx=(0, 10))

            def update_lbl(*_a):
                val = var.get()
                lbl.config(text=Path(val).name if val else "")

            var.trace_add("write", update_lbl)

        self.option = tk.BooleanVar()
        self.archive = tk.StringVar()
        if key == "voyager":
            def browse():
                self.archive.set(filedialog.askopenfilename(filetypes=[("Filterbank HDF5", "*.h5"), ("All files", "*.*")]))

            button(form, "Choose HDF5", browse).pack(side="left")
            button(form, "Use Voyager 1 calibration", lambda: self.archive.set("")).pack(side="left", padx=8)
            archive_lbl = label(self.tools, "Default: download SHA-256 verified Voyager 1 calibration fixture (50.5 MB)", wraplength=640, mono=True, color=DIM, size=8)
            archive_lbl.pack(anchor="w")

            def _upd_archive(*_a):
                val = self.archive.get().strip()
                if val:
                    archive_lbl.config(text=val, fg=MINT)
                else:
                    archive_lbl.config(text="Default: download SHA-256 verified Voyager 1 calibration fixture (50.5 MB)", fg=DIM)

            self.archive.trace_add("write", _upd_archive)
        if key == "seti-scan":
            field(form, "Target", "PROXCEN")
            field(form, "Min SNR", "8", width=6)
            field(form, "Freq MHz", "1420.405751", width=11)
            field(form, "FFT Size", "65536", width=7)
            field(form, "Slices", "8", width=4)
            file_picker(live_row, "IQ / Hits CSV", [("IQ / Hits CSV", "*.cu8 *.iq *.bin *.csv"), ("All files", "*.*")])
            file_picker(live_row, "Off-source IQ", [("IQ file", "*.cu8 *.iq *.bin"), ("All files", "*.*")])
            field(live_row, "RTL-TCP", "", width=16)
        if key == "field-watch":
            field(form, "CO (ppm)", "0", width=7)
            field(form, "Station Lat", "", width=8)
            field(form, "Station Lon", "", width=8)
            field(live_row, "dump1090", "", width=16)
            file_picker(live_row, "Telemetry CSV", [("CSV", "*.csv"), ("All files", "*.*")])
        if key in ("seti-scan", "field-watch"):
            tk.Checkbutton(
                form,
                text="Synthetic injection" if key == "seti-scan" else "Aircraft match",
                variable=self.option,
                bg=BG,
                fg=INK,
                selectcolor=BAR,
                activebackground=BG,
                activeforeground=GOLD,
            ).pack(side="left")
        if key == "entropy-epoch":
            field(form, "Trials", "40", width=8)
            field(form, "Mode", "os", ["os", "jitter", "device", "sim"], width=9)
            file_picker(live_row, "Device file", [("All files", "*.*")])
        if key == "sandbox-test":
            field(form, "Bits", "", width=22)
            field(live_row, "Optical TCP", "", width=16)
            file_picker(live_row, "Bits file", [("All files", "*.*")])
            file_picker(live_row, "Shares file", [("Text / Shares", "*.txt *.shares"), ("All files", "*.*")])
            button(form, "Provision 3/5 Shares…", self._provision_shares_dialog).pack(side="left", padx=(6, 0))
        if key == "null-manifold":
            file_picker(live_row, "Background CSV", [("CSV", "*.csv"), ("All files", "*.*")])
            file_picker(live_row, "Candidate CSV", [("CSV", "*.csv"), ("All files", "*.*")])
        if key == "entangled-litmus":
            file_picker(live_row, "Trials CSV", [("CSV", "*.csv"), ("All files", "*.*")])
        if key == "unitary-veto":
            field(form, "Cand RA\"", "", width=8)
            field(form, "Cand Dec\"", "", width=8)
            field(form, "PSF\"", "6.5", width=5)
            file_picker(live_row, "Signal CSV", [("CSV", "*.csv"), ("All files", "*.*")])
            file_picker(live_row, "Catalog CSV", [("CSV", "*.csv"), ("All files", "*.*")])
        if key == "quarantine-test":
            file_picker(live_row, "Payload file", [("All files", "*.*")])
        if key == "neuro-loop":
            file_picker(live_row, "Schedule file", [("Schedule", "*.txt *.sched"), ("All files", "*.*")])
            file_picker(live_row, "Observations CSV", [("CSV", "*.csv"), ("All files", "*.*")])
            button(form, "Register Schedule…", self._register_schedule_dialog).pack(side="left")

        runbar = box(self.tools, BG)
        runbar.pack(fill="x", pady=12)
        if key in ("voyager", "demo", "entropy-epoch"):
            self.run_button = button(runbar, "Run " + name, lambda: self.run(simulate=False), True)
            self.run_button.pack(side="left")
            HoverTip(self.run_button, f"Run {name}", TOOLS[key][1], "LIVE" if key != "demo" else "SIMULATION")
            self.benchmark_button = None
        else:
            self.run_button = button(runbar, "Run Live " + name, lambda: self.run(simulate=False), True)
            self.run_button.pack(side="left")
            HoverTip(self.run_button, f"Run Live {name}", "Runs against the real hardware address, device, or file you selected above. Refuses to silently substitute fake data.", "HARDWARE / FILE")
            self.benchmark_button = button(runbar, "Run Offline Benchmark", lambda: self.run(simulate=True))
            self.benchmark_button.pack(side="left", padx=(8, 0))
            HoverTip(self.benchmark_button, "Run Offline Benchmark", "Runs the built-in synthetic self-test so you can verify the math pipeline and safety gates without hardware.", "SIMULATION")
        if self.busy:
            self.run_button.config(state="disabled")
            if self.benchmark_button is not None:
                self.benchmark_button.config(state="disabled")
        button(runbar, "Back to Geoscape", lambda: self.show("geoscape")).pack(side="right", padx=(6, 0))
        button(runbar, "Copy output", self.copy).pack(side="right")
        self.area = output(self.tools)
        write(self.area, self.results.get(key, "Ready. Results will appear here."))

    def _provision_shares_dialog(self):
        out = filedialog.asksaveasfilename(
            title="Save 3-of-5 Shamir Custodian Shares",
            defaultextension=".shares",
            initialfile="custodian_shares.shares",
            filetypes=[("Shares file", "*.shares *.txt"), ("All files", "*.*")],
        )
        if not out:
            return
        res = sp.run(
            [self.exe, "sandbox-test", "--provision-shares", out, "--threshold", "3", "--total", "5"],
            check=False,
            cwd=HOME,
            encoding="utf8",
            errors="replace",
            stdout=sp.PIPE,
            stderr=sp.STDOUT,
            creationflags=getattr(sp, "CREATE_NO_WINDOW", 0),
        )
        if "Shares file" in self.file_vars and res.returncode == 0:
            self.file_vars["Shares file"].set(out)
        summary = explain_result("sandbox-test", res.stdout, is_live=True, rc=res.returncode)
        write(self.area, ("Completed\n\n" if res.returncode == 0 else f"Failed ({res.returncode})\n\n") + res.stdout + summary)

    def _register_schedule_dialog(self):
        out = filedialog.asksaveasfilename(
            title="Save Pre-Registered Blinded Schedule",
            defaultextension=".sched",
            initialfile="blinded_schedule.sched",
            filetypes=[("Schedule file", "*.sched *.txt"), ("All files", "*.*")],
        )
        if not out:
            return
        res = sp.run(
            [self.exe, "neuro-loop", "--register", "--trials", "10", "--out", out],
            check=False,
            cwd=HOME,
            encoding="utf8",
            errors="replace",
            stdout=sp.PIPE,
            stderr=sp.STDOUT,
            creationflags=getattr(sp, "CREATE_NO_WINDOW", 0),
        )
        if "Schedule file" in self.file_vars and res.returncode == 0:
            self.file_vars["Schedule file"].set(out)
        summary = explain_result("neuro-loop", res.stdout, is_live=True, rc=res.returncode)
        write(self.area, ("Completed\n\n" if res.returncode == 0 else f"Failed ({res.returncode})\n\n") + res.stdout + summary)

    def copy(self):
        self.root.clipboard_clear()
        self.root.clipboard_append(self.area.get("1.0", "end-1c"))

    def arguments(self, simulate=False):
        key = self.key
        args = [self.exe, key]
        values = {k: v.get().strip() for k, v in self.fields.items()}
        fvals = {k: v.get().strip() for k, v in getattr(self, "file_vars", {}).items()}
        is_live = False

        if key == "voyager":
            is_live = True
            if self.archive.get():
                args.append(self.archive.get())
        if key == "entropy-epoch":
            n = int(values["Trials"])
            if not 10 <= n <= 10000:
                raise ValueError("Choose 10–10000 trials.")
            mode = values["Mode"]
            args += ["--trials", str(n), "--mode", mode]
            if mode == "device":
                dev = fvals.get("Device file", "")
                if not dev:
                    raise ValueError("Choose a device file for mode 'device'.")
                args += ["--device", dev]
                is_live = True
            elif mode in ("os", "jitter"):
                is_live = True
        if key in ("seti-scan", "field-watch"):
            scan = key == "seti-scan"
            if scan:
                if not re.fullmatch(r"[A-Za-z0-9][\w .+-]{0,63}", values["Target"]):
                    raise ValueError(
                        "Use a short target name starting with a letter or number."
                    )
                args += ["--target", values["Target"]]
            num = float(values["Min SNR" if scan else "CO (ppm)"])
            if not math.isfinite(num) or num < 0:
                raise ValueError("Enter a finite nonnegative number.")
            args += ["--snr" if scan else "--co-ppm", str(num)]
            if self.option.get():
                args.append("--inject-test" if scan else "--adsb-match")
            if scan and not simulate:
                if values.get("Freq MHz"):
                    fm = float(values["Freq MHz"])
                    if not math.isfinite(fm) or fm <= 0:
                        raise ValueError("Enter a positive frequency in MHz.")
                    args += ["--freq-mhz", str(fm)]
                if values.get("FFT Size"):
                    args += ["--fft-size", str(int(values["FFT Size"]))]
                if values.get("Slices"):
                    args += ["--slices", str(int(values["Slices"]))]
                if values.get("RTL-TCP"):
                    args += ["--rtl-tcp", values["RTL-TCP"]]
                    is_live = True
                iq_or_csv = fvals.get("IQ / Hits CSV", "")
                if iq_or_csv:
                    flag = "--hits-csv" if iq_or_csv.lower().endswith(".csv") else "--iq-file"
                    args += [flag, iq_or_csv]
                    is_live = True
                off_iq = fvals.get("Off-source IQ", "")
                if off_iq:
                    args += ["--off-source-iq", off_iq]
                    is_live = True
            elif not scan and not simulate:
                if values.get("dump1090"):
                    args += ["--adsb-addr", values["dump1090"]]
                    is_live = True
                if values.get("Station Lat") and values.get("Station Lon"):
                    args += [
                        "--station-lat", str(float(values["Station Lat"])),
                        "--station-lon", str(float(values["Station Lon"])),
                    ]
                if fvals.get("Telemetry CSV"):
                    args += ["--telemetry-csv", fvals["Telemetry CSV"]]
                    is_live = True
        if key == "sandbox-test" and not simulate:
            if values.get("Bits"):
                clean_bits = re.sub(r"[^01]", "", values["Bits"])
                if not clean_bits:
                    raise ValueError("Enter binary 0 and 1 characters in Bits.")
                args += ["--bits", clean_bits]
                is_live = True
            if values.get("Optical TCP"):
                args += ["--optical-tcp", values["Optical TCP"]]
                if fvals.get("Shares file"):
                    args += ["--shares-file", fvals["Shares file"]]
                is_live = True
            if fvals.get("Bits file"):
                args += ["--bits-file", fvals["Bits file"]]
                is_live = True
        if key == "null-manifold" and not simulate:
            if fvals.get("Background CSV") and fvals.get("Candidate CSV"):
                args += ["--bg-csv", fvals["Background CSV"], "--candidate-csv", fvals["Candidate CSV"]]
                is_live = True
        if key == "entangled-litmus" and not simulate and fvals.get("Trials CSV"):
            args += ["--trials-csv", fvals["Trials CSV"]]
            is_live = True
        if key == "unitary-veto" and not simulate:
            if fvals.get("Signal CSV"):
                args += ["--signal-csv", fvals["Signal CSV"]]
                is_live = True
            if fvals.get("Catalog CSV"):
                if not values.get("Cand RA\"") or not values.get("Cand Dec\""):
                    raise ValueError("Enter Candidate RA\" and Dec\" when using a Catalog CSV.")
                args += [
                    "--catalog-csv", fvals["Catalog CSV"],
                    "--candidate-ra", str(float(values["Cand RA\""])),
                    "--candidate-dec", str(float(values["Cand Dec\""])),
                ]
                if values.get("PSF\""):
                    args += ["--psf-arcsec", str(float(values["PSF\""]))]
                is_live = True
        if key == "quarantine-test" and not simulate and fvals.get("Payload file"):
            args += ["--payload-file", fvals["Payload file"]]
            is_live = True
        if key == "neuro-loop" and not simulate and fvals.get("Observations CSV"):
            if not fvals.get("Schedule file"):
                raise ValueError("Choose a pre-registered Schedule file alongside Observations CSV.")
            args += ["--unblind", "--schedule", fvals["Schedule file"], "--obs-csv", fvals["Observations CSV"]]
            is_live = True

        if simulate:
            args.append("--simulate")
            is_live = False
        elif not is_live and key not in ("voyager", "demo", "entropy-epoch"):
            raise ValueError(
                "Provide a live hardware/file input above, or click 'Run Offline Benchmark' for the synthetic self-test."
            )
        self._next_is_live = is_live
        return args

    def run(self, simulate=False):
        try:
            args = self.arguments(simulate=simulate)
        except ValueError as e:
            messagebox.showerror("Check inputs", str(e))
            return
        key = self.key
        self.busy = key
        self.active_is_live = getattr(self, "_next_is_live", False)
        self.active_op = key
        self.active_op_start = time.time()
        self.active_links = list(TOOL_LINKS.get(key, []))
        self.run_button.config(state="disabled")
        if getattr(self, "benchmark_button", None) is not None:
            self.benchmark_button.config(state="disabled")
        self._set_quick_busy(True, TOOLS[key][0].upper())
        self.results[key] = "Running " + TOOLS[key][0] + "…"
        write(self.area, self.results[key])

        def execute():
            try:
                if FROZEN and key == "voyager":
                    from voyager import replay

                    self.events.put((key, "Completed\n\n" + replay(args[2:])))
                    return
                result = sp.run(
                    args,
                    check=False,
                    cwd=HOME,
                    encoding="utf8",
                    errors="replace",
                    stdout=sp.PIPE,
                    stderr=sp.STDOUT,
                    creationflags=getattr(sp, "CREATE_NO_WINDOW", 0),
                )
                text = (
                    (
                        "Completed"
                        if result.returncode == 0
                        else f"Failed ({result.returncode})"
                    )
                    + "\n\n"
                    + result.stdout
                )
            except Exception as e:
                text = f"Failed: {e}"
            self.events.put((key, text))

        threading.Thread(target=execute, daemon=True).start()


if __name__ == "__main__":
    if sys.platform.startswith("linux") and not (
        os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")
    ):
        sys.exit(
            "No Linux display server found (DISPLAY / WAYLAND_DISPLAY unset). "
            "Run headless CLI subcommands instead (e.g. xenolink live 30, xenolink seti-scan, xenolink demo)."
        )
    import argparse

    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("exe", nargs="?")
    parser.add_argument("--view", choices=["globe", "sun"], default="globe")
    parser.add_argument("--solar-minutes", type=int, default=420)
    parser.add_argument("--start-solar", action="store_true")
    opts, _unknown = parser.parse_known_args()
    default_exe = Path(globals().get("__file__", "gui.py")).resolve().parents[1] / "target" / "release" / (
        "xenolink.exe" if sys.platform == "win32" else "xenolink"
    )
    App(
        root := tk.Tk(),
        Path(opts.exe) if opts.exe else default_exe,
        initial_view=opts.view,
        solar_minutes=opts.solar_minutes,
        auto_start_solar=opts.start_solar,
    )
    root.mainloop()
