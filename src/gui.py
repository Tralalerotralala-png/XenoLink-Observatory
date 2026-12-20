"""XenoLink desktop observatory — XCOM: Enemy Within tactical Geoscape & command deck.
Runs with python -P or through xenolink gui.
"""

import datetime as dt
import io
import json
import math
import os
import queue
import random
import re
import subprocess as sp
import sys
import threading
import time
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox, ttk

import psutil
from PIL import Image, ImageTk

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


HOME = Path.home() / "Documents" / "XenoLink"

# XCOM: Enemy Within Geoscape / Situation Room palette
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
FONT = "Segoe UI"
MONO = "Consolas"
FEEDS = ("primary", "secondary", "SDO")

TOOLS = {
    "voyager": (
        "Voyager 1",
        "Replay Berkeley’s archived spacecraft signal. Choose the original HDF5 file or download 50.5 MB from Berkeley SETI’s GitHub archive.",
    ),
    "seti-scan": (
        "SETI scan",
        "Synthetic radio signals. The target is a label. Change the signal threshold to see which candidates survive.",
    ),
    "field-watch": (
        "Field watch",
        "Simulated sensor fusion. Test how aircraft and carbon monoxide readings affect classification.",
    ),
    "entropy-epoch": (
        "Entropy trials",
        "Compare simulated bits or local timing jitter in paired trials. Neither mode uses a quantum device.",
    ),
    "sandbox-test": ("Sandbox", "Exercise the simulated VM limits and approval gate."),
    "null-manifold": (
        "Null manifold",
        "Compare synthetic signal recovery under drift and frequency hopping.",
    ),
    "entangled-litmus": (
        "Bell witness",
        "Compare simulated correlations and a CHSH witness.",
    ),
    "unitary-veto": (
        "Resolution veto",
        "Test simulated denoising and blended sources.",
    ),
    "quarantine-test": (
        "Quarantine",
        "Exercise the example payload and mock approval quorum. All approvals here are simulated.",
    ),
    "neuro-loop": (
        "Neuro loop",
        "Simulated blinded sessions and telemetry checks. No device is connected.",
    ),
    "demo": (
        "Full demo",
        "Run all built-in simulations. All detections, approvals and observations in this demo are synthetic.",
    ),
}

# Simplified continent polylines (lat, lon in degrees) for orthographic 3D globe
CONTINENTS = [
    # North America
    [
        (70, -162), (71, -140), (69, -120), (65, -95), (60, -80), (54, -57),
        (46, -60), (42, -70), (35, -75), (25, -80), (29, -85), (29, -95),
        (22, -97), (20, -87), (15, -84), (9, -78), (8, -83), (15, -93),
        (20, -105), (24, -110), (32, -117), (40, -124), (49, -125), (56, -135),
        (60, -148), (58, -162), (65, -168), (70, -162),
    ],
    # Greenland
    [
        (60, -45), (65, -38), (75, -18), (82, -25), (82, -55), (75, -68),
        (67, -53), (60, -45),
    ],
    # South America
    [
        (11, -74), (10, -62), (4, -52), (-2, -40), (-9, -35), (-18, -39),
        (-25, -48), (-35, -53), (-44, -64), (-54, -67), (-55, -72), (-46, -75),
        (-33, -72), (-18, -71), (-5, -81), (5, -77), (11, -74),
    ],
    # Europe
    [
        (36, -9), (43, -9), (48, -4), (51, 2), (55, 8), (58, 6), (64, 10),
        (70, 20), (70, 30), (66, 40), (60, 30), (54, 24), (46, 30), (41, 28),
        (38, 24), (40, 18), (44, 12), (40, 16), (38, 13), (44, 8), (43, 3),
        (36, -5), (36, -9),
    ],
    # UK
    [(50, -5), (53, -3), (58, -5), (58, -2), (53, 1), (50, 0), (50, -5)],
    # Africa
    [
        (35, -6), (36, 10), (32, 15), (31, 32), (22, 37), (12, 44), (11, 51),
        (2, 45), (-10, 40), (-24, 35), (-34, 24), (-34, 18), (-22, 14),
        (-12, 13), (-3, 9), (5, 9), (5, -4), (10, -15), (20, -17), (30, -10),
        (35, -6),
    ],
    # Madagascar
    [(-12, 49), (-18, 49), (-25, 47), (-25, 44), (-16, 46), (-12, 49)],
    # Asia
    [
        (41, 28), (46, 38), (55, 45), (66, 40), (70, 60), (73, 95), (72, 135),
        (67, 175), (60, 165), (54, 142), (45, 136), (38, 129), (32, 121),
        (22, 114), (18, 108), (11, 109), (9, 102), (16, 97), (22, 91),
        (16, 81), (8, 77), (20, 72), (25, 62), (24, 57), (13, 44), (22, 38),
        (31, 33), (36, 36), (41, 28),
    ],
    # Japan
    [(31, 130), (35, 136), (38, 140), (43, 145), (44, 141), (36, 133), (31, 130)],
    # Australia
    [
        (-12, 131), (-14, 136), (-12, 142), (-20, 149), (-28, 153), (-37, 150),
        (-38, 141), (-33, 135), (-34, 115), (-22, 114), (-16, 123), (-12, 131),
    ],
    # New Zealand
    [(-35, 173), (-41, 175), (-46, 168), (-42, 171), (-35, 173)],
    # Antarctica (partial visible rim)
    [
        (-72, -180), (-70, -120), (-72, -65), (-68, -20), (-70, 30), (-68, 90),
        (-71, 150), (-72, 180),
    ],
]

# Tactical observatory / DSN / telemetry stations plotted on the globe
STATIONS = [
    ("GBT", "Green Bank", 38.43, -79.84, CYAN),
    ("SWPC", "NOAA Boulder", 40.01, -105.27, GOLD),
    ("SDO", "NASA GSFC", 38.99, -76.85, GOLD),
    ("DSN-G", "Goldstone", 35.43, -116.89, MINT),
    ("DSN-M", "Madrid", 40.43, -4.25, MINT),
    ("DSN-C", "Canberra", -35.40, 148.98, MINT),
    ("PKES", "Parkes", -33.00, 148.26, CYAN),
    ("JODRL", "Jodrell Bank", 53.24, -2.31, CYAN),
    ("ALMA", "Atacama", -23.02, -67.75, BLUE),
    ("AREC", "Arecibo Mem.", 18.34, -66.75, RED),
]

TOOL_LINKS = {
    "demo": [("GBT", "SWPC"), ("GBT", "PKES"), ("DSN-G", "DSN-M"), ("DSN-M", "DSN-C"), ("SDO", "ALMA"), ("JODRL", "GBT")],
    "seti-scan": [("GBT", "PKES"), ("GBT", "JODRL"), ("PKES", "AREC")],
    "field-watch": [("SWPC", "ALMA"), ("ALMA", "DSN-G"), ("DSN-G", "SWPC")],
    "voyager": [("DSN-G", "DSN-M"), ("DSN-M", "DSN-C"), ("DSN-C", "DSN-G")],
    "entropy-epoch": [("JODRL", "DSN-M"), ("SWPC", "SDO")],
    "sandbox-test": [("SWPC", "SDO"), ("SDO", "GBT")],
    "null-manifold": [("GBT", "ALMA"), ("PKES", "DSN-C")],
    "entangled-litmus": [("JODRL", "SWPC"), ("DSN-G", "PKES")],
    "unitary-veto": [("ALMA", "PKES"), ("JODRL", "AREC")],
    "quarantine-test": [("AREC", "SDO"), ("SWPC", "DSN-M")],
    "neuro-loop": [("SDO", "JODRL"), ("DSN-M", "ALMA")],
}

QUICK_ACTIONS = [
    ("demo", "▶ FULL DEMO", True),
    ("seti-scan", "◈ SETI SCAN", False),
    ("field-watch", "◇ FIELD WATCH", False),
    ("voyager", "✦ VOYAGER 1", False),
    ("entangled-litmus", "⚡ BELL WITNESS", False),
    ("null-manifold", "◎ NULL MANIFOLD", False),
    ("unitary-veto", "◉ VETO CHECK", False),
    ("sandbox-test", "⬡ SANDBOX", False),
    ("quarantine-test", "⛨ QUARANTINE", False),
    ("neuro-loop", "⌬ NEURO LOOP", False),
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
            if FROZEN and args[1:2] == ["--solar-worker"] and len(args) == 3:
                if os.path.samefile(p.exe(), sys.executable):
                    found.append((p, int(args[2]), p.create_time()))
                continue
            if args[1:2] != ["live"]:
                continue
            for child in p.children():
                if child.name().lower() not in ("python.exe", "python", "python3"):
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
        except (psutil.Error, ValueError, IndexError):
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
                    if r["feed"] != "SDO":
                        f = float(r["data"]["flux"])
                        if not math.isfinite(f) or f <= 0:
                            raise ValueError
                        r["data"]["flux"] = f
                    elif not re.fullmatch("[0-9a-f]{64}", r["data"]["sha256"]):
                        raise ValueError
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
    area.pack(fill="both", expand=True)
    bar.config(command=area.yview)
    return area


def _tag_for_line(line):
    u = line.upper()
    if any(k in u for k in ("HOSTILE", "BLOCKED", "FAILED", "ERROR", "OMEGA BOMB", "VETO")):
        return "alert"
    if any(k in u for k in ("PROMOTED", "SIGNAL OF INTEREST", "COMPLETED", "VIOLATED=TRUE", "PERSISTENT")):
        return "ok"
    if any(k in u for k in ("===", "[SETI", "[FIELD", "[ENTROPY", "[SANDBOX", "[CONJECTURE", "[NEURO", "[QUARANTINE")):
        return "hdr"
    if any(k in u for k in ("WARNING", "STALE", "PENDING", "FLAGGED", "UNILATERAL", "SIMULATED")):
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
    """Interpolate a great-circle arc between two coordinates."""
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


class App:
    def __init__(self, root, exe):
        self.root, self.exe = root, str(exe)
        root.title("XenoLink  //  Geoscape Observatory")
        self.icons = [
            ImageTk.PhotoImage(
                brand("mark.png").resize((n, n), Image.Resampling.LANCZOS)
            )
            for n in (32, 16, 20, 24, 40, 48, 64, 96, 128, 256)
        ]
        root.iconphoto(True, *self.icons)
        self.word = ImageTk.PhotoImage(
            brand("wordmark.png").resize((125, 23), Image.Resampling.LANCZOS)
        )
        root.configure(bg=BG)
        root.geometry(
            f"{min(1320, root.winfo_screenwidth() - 40)}x{min(860, root.winfo_screenheight() - 75)}"
        )
        root.minsize(980, 660)
        HOME.mkdir(exist_ok=True, parents=True)

        self.folder = self.sig = self.worker = self.monitor = self.photo_key = None
        self.rows, self.workers, self.nav, self.results = [], [], {}, {}
        self.events = queue.Queue()
        self.stream_events = queue.Queue()
        self.busy = None
        self.bad = 0
        self.active_op = None
        self.active_op_start = 0.0
        self.last_console_key = None
        self.console_text = "SITUATION ROOM ONLINE // SELECT AN OPERATION OR LAUNCH FULL DEMO.\n"

        # Globe & visualizer state
        self.lon = -42.0
        self.lat = 18.0
        self.auto_rotate = True
        self.drag_origin = None
        self.phase = 0.0
        self.sweep_angle = 0.0
        self.active_links = list(TOOL_LINKS["demo"])
        self.blips = []  # dicts: lat, lon, label, color, born
        self.intel = {
            "SETI": ("STANDBY", DIM),
            "FIELD": ("STANDBY", DIM),
            "BELL": ("STANDBY", DIM),
            "SANDBOX": ("STANDBY", DIM),
            "SOLAR": ("IDLE", DIM),
        }
        self.wave_bars = [0.12] * 36
        self.rng = random.Random(2026)
        self.anomaly_popup = None  # dict: code, detail, time, born
        self.anomaly_box = None  # (x0, y0, x1, y1) hit-test for click-to-dismiss
        self.seen_anomalies = set()
        self.last_sfx_time = 0.0
        try:
            self.anomaly_wav = asset_bytes("anomaly.wav")
        except OSError:
            self.anomaly_wav = None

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
        logo = tk.Canvas(rail, width=190, height=64, bg=PANEL, highlightthickness=0)
        logo.pack()
        logo.create_image(28, 31, image=self.icons[0])
        logo.create_image(116, 31, image=self.word)
        logo.create_line(14, 58, 176, 58, fill=LINE_HI, width=1)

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
            b = button(rail, title, lambda k=key: self.show(k))
            b.config(anchor="w", padx=14, pady=4, highlightthickness=0)
            b.pack(fill="x", padx=4, pady=1)
            self.nav[key] = b

        self.pulse = label(rail, "● STANDBY", 8, MINT, True, mono=True)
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
        self.show("geoscape")

        self.refresh()
        self.receive()
        self.animate()
        root.protocol("WM_DELETE_WINDOW", self.close)

    # ------------------------------------------------------------------
    # GEOSCAPE (Initial XCOM: Enemy Within Situation Room)
    # ------------------------------------------------------------------
    def build_geoscape(self):
        # Top tactical header banner
        hdr = box(self.geoscape, PANEL, border=LINE)
        hdr.pack(fill="x", pady=(0, 8))
        left_h = box(hdr, PANEL)
        left_h.pack(side="left", padx=12, pady=8)
        label(left_h, "SITUATION ROOM  //  GEOSCAPE", 14, INK, True).pack(anchor="w")
        self.geo_sub = label(
            left_h,
            "MULTI-DOMAIN ANOMALY WATCH  •  SYNTHETIC LAB + LIVE SOLAR TELEMETRY",
            8,
            DIM,
            mono=True,
        )
        self.geo_sub.pack(anchor="w", pady=(1, 0))

        right_h = box(hdr, PANEL)
        right_h.pack(side="right", padx=12, pady=8)
        self.defcon_badge = tk.Label(
            right_h,
            text="  DEFCON 4  •  STANDBY  ",
            bg=BAR,
            fg=CYAN,
            font=(MONO, 10, "bold"),
            padx=8,
            pady=4,
            highlightthickness=1,
            highlightbackground=CYAN,
        )
        self.defcon_badge.pack(side="right")
        self.op_timer = label(right_h, "00:00", 10, DIM, True, mono=True)
        self.op_timer.pack(side="right", padx=(0, 12))

        # Body grid: left = 3D Globe + live waveform, right = Intel cards + Tactical Console
        body = box(self.geoscape, BG)
        body.pack(fill="both", expand=True)
        body.columnconfigure(0, weight=11, uniform="geo")
        body.columnconfigure(1, weight=10, uniform="geo")
        body.rowconfigure(0, weight=1)

        # Left column: Globe viewport + running visualizer strip
        left = box(body, BG)
        left.grid(row=0, column=0, sticky="nsew", padx=(0, 8))

        globe_frame = box(left, "#04080c", border=LINE_HI)
        globe_frame.pack(fill="both", expand=True)
        gbar = box(globe_frame, PANEL_ALT)
        gbar.pack(fill="x")
        label(gbar, "ORBITAL GEOSCAPE  •  DRAG TO ROTATE", 8, CYAN, True, mono=True).pack(
            side="left", padx=10, pady=5
        )
        self.rot_btn = button(gbar, "AUTO-ROTATE: ON", self.toggle_rotate)
        self.rot_btn.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        self.rot_btn.pack(side="right", padx=6, pady=3)
        self.test_alert_btn = button(
            gbar,
            "▲ TEST ALERT",
            lambda: self.trigger_anomaly(
                "SIM-ALERT",
                "Simulated Yautja laser alert preview (no live anomaly)",
                38.43,
                -79.84,
                force=True,
            ),
            danger=True,
        )
        self.test_alert_btn.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        self.test_alert_btn.pack(side="right", padx=(2, 4), pady=3)
        self.coords_lbl = label(gbar, "18.0°N  42.0°W", 8, GOLD, mono=True)
        self.coords_lbl.pack(side="right", padx=8)

        self.globe = tk.Canvas(globe_frame, bg="#04080c", highlightthickness=0, width=420, height=340)
        self.globe.pack(fill="both", expand=True)
        self.globe.bind("<ButtonPress-1>", self.on_globe_press)
        self.globe.bind("<B1-Motion>", self.on_globe_drag)
        self.globe.bind("<ButtonRelease-1>", self.on_globe_release)

        # Running signal visualizer strip (oscilloscope + spectrum bars)
        viz_frame = box(left, PANEL, border=LINE)
        viz_frame.pack(fill="x", pady=(8, 0))
        vbar = box(viz_frame, PANEL_ALT)
        vbar.pack(fill="x")
        self.viz_title = label(vbar, "SIGNAL VISUALIZER  •  IDLE CARRIER", 8, MINT, True, mono=True)
        self.viz_title.pack(side="left", padx=10, pady=3)
        self.viz_state = label(vbar, "1420.405 MHz", 8, DIM, mono=True)
        self.viz_state.pack(side="right", padx=10)
        self.viz = tk.Canvas(viz_frame, bg="#050a0f", highlightthickness=0, height=74)
        self.viz.pack(fill="x", padx=2, pady=(0, 2))

        # Right column: Subsystem Intel cards + Live Tactical Console
        right = box(body, BG)
        right.grid(row=0, column=1, sticky="nsew")

        cards = box(right, BG)
        cards.pack(fill="x", pady=(0, 8))
        self.intel_labels = {}
        for i, key in enumerate(("SETI", "FIELD", "BELL", "SANDBOX", "SOLAR")):
            c = box(cards, PANEL, border=LINE)
            c.pack(side="left", fill="x", expand=True, padx=(0 if i == 0 else 4, 0))
            label(c, key, 8, DIM, True, mono=True).pack(anchor="w", padx=8, pady=(5, 0))
            val = label(c, "STANDBY", 9, DIM, True, mono=True)
            val.pack(anchor="w", padx=8, pady=(1, 5))
            self.intel_labels[key] = val

        console_hdr = box(right, PANEL_ALT, border=LINE)
        console_hdr.pack(fill="x")
        label(console_hdr, "TACTICAL CONSOLE  //  LIVE TELEMETRY STREAM", 8, CYAN, True, mono=True).pack(
            side="left", padx=10, pady=5
        )
        clr = button(console_hdr, "CLEAR", self.clear_console)
        clr.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        clr.pack(side="right", padx=6, pady=3)
        cp = button(console_hdr, "COPY", self.copy_console)
        cp.config(padx=8, pady=2, font=(MONO, 8, "bold"))
        cp.pack(side="right", padx=2, pady=3)

        self.geo_area = output(right, height=12)
        write(self.geo_area, self.console_text)

        # Progress bar for running operation
        self.geo_progress = ttk.Progressbar(right, mode="indeterminate")
        self.geo_progress.pack(fill="x", pady=(6, 0))

        # Bottom Command Launch Deck (run everything right from the initial screen!)
        deck = box(self.geoscape, PANEL, border=LINE)
        deck.pack(fill="x", pady=(8, 0))
        dtop = box(deck, PANEL_ALT)
        dtop.pack(fill="x")
        label(dtop, "MISSION LAUNCH DECK  —  RUN DIRECTLY FROM GEOSCAPE", 8, GOLD, True, mono=True).pack(
            side="left", padx=10, pady=4
        )
        self.solar_quick_btn = button(dtop, "◉ START SOLAR (60m)", self.quick_solar)
        self.solar_quick_btn.config(padx=10, pady=2, font=(MONO, 8, "bold"))
        self.solar_quick_btn.pack(side="right", padx=6, pady=2)

        row1 = box(deck, PANEL)
        row1.pack(fill="x", padx=8, pady=(6, 3))
        row2 = box(deck, PANEL)
        row2.pack(fill="x", padx=8, pady=(0, 6))
        self.quick_buttons = {}
        for idx, (tool_key, caption, is_accent) in enumerate(QUICK_ACTIONS):
            parent_row = row1 if idx < 5 else row2
            btn = button(
                parent_row,
                caption,
                lambda k=tool_key: self.run_quick(k),
                accent=is_accent,
            )
            btn.config(font=(MONO, 9, "bold"), pady=6)
            btn.pack(side="left", fill="x", expand=True, padx=3)
            self.quick_buttons[tool_key] = btn

    def toggle_rotate(self):
        self.auto_rotate = not self.auto_rotate
        self.rot_btn.config(
            text=f"AUTO-ROTATE: {'ON' if self.auto_rotate else 'OFF'}",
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
        self.rot_btn.config(text="AUTO-ROTATE: OFF", fg=DIM)

    def play_anomaly_sfx(self):
        if winsound is None or not self.anomaly_wav:
            return
        try:
            if not self.root.winfo_viewable():
                return
        except tk.TclError:
            return
        now = time.time()
        if now - self.last_sfx_time < 0.8:
            return
        self.last_sfx_time = now
        try:
            winsound.PlaySound(self.anomaly_wav, winsound.SND_MEMORY | winsound.SND_ASYNC)
        except Exception:
            pass

    def trigger_anomaly(self, code, detail, lat=None, lon=None, force=False):
        if not force and code in self.seen_anomalies:
            return
        if not force:
            self.seen_anomalies.add(code)
        now = time.time()
        self.anomaly_popup = {
            "code": str(code)[:28],
            "detail": str(detail)[:96],
            "stamp": clock(now) + " UTC",
            "born": now,
        }
        if lat is not None and lon is not None:
            self.add_blip(lat, lon, str(code)[:16], RED)
        self.defcon_badge.config(
            text=f"  DEFCON 1  •  {str(code)[:14]}  ",
            fg="#ff1014",
            highlightbackground="#ff1014",
        )
        self.play_anomaly_sfx()

    def dismiss_anomaly(self):
        self.anomaly_popup = None
        self.anomaly_box = None
        if not self.busy:
            self._set_quick_busy(False)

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

    def quick_solar(self):
        if self.workers or self.monitor:
            self.show("live")
            return
        self.minutes.set("60")
        self.start()
        self.add_blip(40.01, -105.27, "NOAA-GOES", GOLD)
        self.add_blip(38.99, -76.85, "SDO-AIA", GOLD)
        self.active_links = [("SWPC", "SDO"), ("SDO", "GBT"), ("SWPC", "JODRL")]
        self._set_intel("SOLAR", "STARTING", GOLD)
        append_line(self.geo_area, "\n[SOLAR MONITOR] Launching 60-minute GOES/SDO watch…\n")

    def add_blip(self, lat, lon, text, color=CYAN):
        self.blips.append({"lat": lat, "lon": lon, "label": text, "color": color, "born": time.time()})
        if len(self.blips) > 10:
            self.blips = self.blips[-10:]

    def _set_intel(self, key, text, color):
        self.intel[key] = (text, color)
        if key in self.intel_labels:
            self.intel_labels[key].config(text=text, fg=color)

    def _parse_telemetry_line(self, line):
        u = line.upper()
        if "SOI-1420" in u and "PROMOTED" in u:
            self.add_blip(38.43, -79.84, "SOI-1420", MINT)
            self._set_intel("SETI", "CANDIDATE", MINT)
            self.trigger_anomaly("SOI-1420", "Synthetic narrowband candidate promoted (1420.406 MHz)", 38.43, -79.84)
        elif "NO ELIGIBLE CANDIDATE" in u:
            self._set_intel("SETI", "CLEAR", CYAN)
        elif "RFI-1964" in u:
            self.add_blip(-33.00, 148.26, "RFI-1964", GOLD)
        elif "CAPELLA-LOCAL-001" in u:
            self.add_blip(-23.02, -67.75, "CAPELLA", GOLD)
            if "INDETERMINANT" in u:
                self._set_intel("FIELD", "TRACKING", GOLD)
                self.trigger_anomaly("CAPELLA-001", "Multi-sensor coincidence flagged Indeterminant", -23.02, -67.75)
            else:
                self._set_intel("FIELD", "VETOED", CYAN)
        elif "OFF_MANIFOLD_ANOMALY=TRUE" in u or ("ANOMALY=TRUE" in u and "LOSS:" in u):
            self.trigger_anomaly("NULL-MANIFOLD", "Off-manifold anomaly score exceeded threshold", 38.43, -79.84)
        elif "BELL_VIOLATED=TRUE" in u or "VIOLATED=TRUE" in u:
            self.add_blip(53.24, -2.31, "BELL-CHSH", CYAN)
            self._set_intel("BELL", "S > 2.0", MINT)
            self.trigger_anomaly("BELL-CHSH", "Simulated Bell-CHSH witness exceeded S > 2.0", 53.24, -2.31)
        elif "OMEGA BOMB" in u:
            self.add_blip(18.34, -66.75, "OMEGA HALT", RED)
            self._set_intel("SANDBOX", "BLOCKED", MINT)
        elif "VOYAGER" in u and "DRIFT" in u:
            self.add_blip(35.43, -116.89, "VOYAGER-1", CYAN)

    def _set_quick_busy(self, running, label_text="SCANNING"):
        for b in self.quick_buttons.values():
            b.config(state="disabled" if running else "normal")
        if running:
            self.geo_progress.start(14)
            self.defcon_badge.config(
                text=f"  DEFCON 2  •  {label_text}  ",
                fg=GOLD,
                highlightbackground=GOLD,
            )
            self.viz_title.config(text=f"SIGNAL VISUALIZER  •  {label_text}", fg=GOLD)
        else:
            self.geo_progress.stop()
            if self.workers:
                self.defcon_badge.config(
                    text="  DEFCON 3  •  SOLAR WATCH  ",
                    fg=MINT,
                    highlightbackground=MINT,
                )
                self.viz_title.config(text="SIGNAL VISUALIZER  •  SOLAR TELEMETRY", fg=MINT)
            else:
                self.defcon_badge.config(
                    text="  DEFCON 4  •  STANDBY  ",
                    fg=CYAN,
                    highlightbackground=CYAN,
                )
                self.viz_title.config(text="SIGNAL VISUALIZER  •  IDLE CARRIER", fg=CYAN)

    def run_quick(self, key):
        if self.busy:
            return
        self.busy = key
        self.active_op = key
        self.active_op_start = time.time()
        self.last_console_key = key
        self.seen_anomalies = {k for k in self.seen_anomalies if str(k).startswith("SOLAR:")}
        self.active_links = list(TOOL_LINKS.get(key, TOOL_LINKS["demo"]))
        op_name = TOOLS[key][0].upper()
        self._set_quick_busy(True, op_name)

        # Drop immediate contact ping for visual excitement
        st = self.rng.choice(STATIONS)
        self.add_blip(st[2], st[3], op_name, GOLD)
        append_line(self.geo_area, f"\n=== [{clock(time.time())} UTC] LAUNCHING {op_name} ===\n")

        args = [self.exe, key]
        if key == "seti-scan":
            args += ["--target", "PROXCEN", "--snr", "8", "--inject-test"]
        elif key == "entropy-epoch":
            args += ["--trials", "40", "--mode", "sim"]

        def stream_exec():
            lines = []
            try:
                if FROZEN and key == "voyager":
                    from voyager import replay

                    out = replay([])
                    self.stream_events.put(("line", out + "\n"))
                    self.stream_events.put(("done", (key, "Completed\n\n" + out, 0)))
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
                for line in proc.stdout:
                    lines.append(line)
                    self.stream_events.put(("line", line))
                rc = proc.wait()
                prefix = "Completed" if rc == 0 else f"Failed ({rc})"
                self.stream_events.put(("done", (key, prefix + "\n\n" + "".join(lines), rc)))
            except Exception as exc:
                self.stream_events.put(("line", f"ERROR: {exc}\n"))
                self.stream_events.put(("done", (key, f"Failed: {exc}", 1)))

        threading.Thread(target=stream_exec, daemon=True).start()

    # ------------------------------------------------------------------
    # ANIMATION LOOP (Globe + Radar Sweep + Waveform Visualizer)
    # ------------------------------------------------------------------
    def animate(self):
        try:
            self.phase += 0.08 if self.busy else (0.04 if self.workers else 0.022)
            self.sweep_angle = (self.sweep_angle + (6.5 if self.busy else 1.8)) % 360.0
            if self.auto_rotate and not self.drag_origin:
                self.lon = ((self.lon + (0.9 if self.busy else 0.30)) + 180) % 360 - 180
            now = time.time()
            self.utc_lbl.config(text=f"UTC {clock(now)}")
            if self.busy and self.active_op_start:
                self.op_timer.config(text=duration(now - self.active_op_start)[3:], fg=GOLD)
            else:
                self.op_timer.config(text="00:00", fg=DIM)

            if self.key == "geoscape":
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

        # Subtle tactical background crosshair grid
        for gx in range(0, w, 44):
            c.create_line(gx, 0, gx, h, fill="#0a1620")
        for gy in range(0, h, 44):
            c.create_line(0, gy, w, gy, fill="#0a1620")

        # Corner targeting brackets
        br = 18
        for bx, by, sx, sy in ((10, 10, 1, 1), (w - 10, 10, -1, 1), (10, h - 10, 1, -1), (w - 10, h - 10, -1, -1)):
            c.create_line(bx, by, bx + sx * br, by, fill=CYAN, width=2)
            c.create_line(bx, by, bx, by + sy * br, fill=CYAN, width=2)

        # Outer orbital rings & halo
        glow_col = GOLD if self.busy else (MINT if self.workers else CYAN)
        c.create_oval(cx - r - 12, cy - r - 12, cx + r + 12, cy + r + 12, outline="#143245", width=1, dash=(4, 5))
        c.create_oval(cx - r - 5, cy - r - 5, cx + r + 5, cy + r + 5, outline=glow_col, width=1)
        c.create_oval(cx - r, cy - r, cx + r, cy + r, fill="#07131d", outline="#285873", width=2)

        # Latitude / longitude graticule (front hemisphere bright, slight dim)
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

        # Continents (filled silhouette + holographic cyan border)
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

        # Radar sweep line rotating inside sphere
        ang = math.radians(self.sweep_angle)
        sx = cx + math.cos(ang) * r
        sy = cy + math.sin(ang) * r
        c.create_line(cx, cy, sx, sy, fill=glow_col, width=1, dash=(3, 3))

        # Station lookup
        station_map = {s[0]: s for s in STATIONS}

        # Great-circle signal arcs with travelling pulse packet
        arc_color = GOLD if self.busy else CYAN
        for idx, (a_code, b_code) in enumerate(self.active_links):
            sa, sb = station_map.get(a_code), station_map.get(b_code)
            if not sa or not sb:
                continue
            pts = _great_circle(sa[2], sa[3], sb[2], sb[3], steps=18)
            seg = []
            vis_pts = []
            for lat_p, lon_p in pts:
                # Elevate slightly above globe surface for holographic arc
                alt = 1.0 + 0.06 * math.sin(math.pi * (len(vis_pts) / max(1, len(pts) - 1)))
                x, y, z = _project(lat_p, lon_p, self.lat, self.lon, r * alt, cx, cy)
                vis_pts.append((x, y, z))
                if z >= 0:
                    seg.extend((x, y))
                else:
                    if len(seg) >= 4:
                        c.create_line(*seg, fill=arc_color, width=1.2, dash=(4, 3))
                    seg = []
            if len(seg) >= 4:
                c.create_line(*seg, fill=arc_color, width=1.2, dash=(4, 3))
            # Travelling pulse dot along arc
            if vis_pts:
                t_idx = int((self.phase * (5.0 if self.busy else 2.2) + idx * 4) % len(vis_pts))
                px, py, pz = vis_pts[t_idx]
                if pz >= 0:
                    c.create_oval(px - 3, py - 3, px + 3, py + 3, fill=MINT if not self.busy else GOLD, outline="")

        # Ground stations
        for code, _name, slat, slon, scol in STATIONS:
            x, y, z = _project(slat, slon, self.lat, self.lon, r, cx, cy)
            if z < 0.05:
                continue
            pulse = 1.0 + 0.35 * math.sin(self.phase * 2.5 + slat)
            rr = 3.2 * pulse
            c.create_oval(x - rr, y - rr, x + rr, y + rr, outline=scol, width=1)
            c.create_oval(x - 2, y - 2, x + 2, y + 2, fill=scol, outline="")
            c.create_text(x + 7, y - 6, text=code, fill=INK, font=(MONO, 7, "bold"), anchor="w")

        # Dynamic contact / anomaly blips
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

        # Update lat/lon HUD readout
        ns = "N" if self.lat >= 0 else "S"
        ew = "E" if self.lon >= 0 else "W"
        self.coords_lbl.config(text=f"{abs(self.lat):.1f}°{ns}  {abs(self.lon):.1f}°{ew}")

        # Yautja red-laser anomaly warning popup overlay
        self.draw_anomaly_popup(c, w, h)

    def draw_anomaly_popup(self, c, w, h):
        if not self.anomaly_popup:
            self.anomaly_box = None
            return
        pop = self.anomaly_popup
        pulse = 0.5 + 0.5 * math.sin((time.time() - pop["born"]) * 7.5)
        border_col = "#ff1014" if pulse > 0.35 else "#990a10"
        hot_col = "#ff6652" if pulse > 0.45 else "#ff2820"

        pw = min(max(300, int(w * 0.78)), 420)
        ph = 116
        x0 = (w - pw) / 2.0
        y0 = max(14.0, (h - ph) / 2.0 - 8.0)
        x1 = x0 + pw
        y1 = y0 + ph
        self.anomaly_box = (x0, y0, x1, y1)

        # Obsidian backdrop with glowing crimson double border
        c.create_rectangle(x0 - 3, y0 - 3, x1 + 3, y1 + 3, fill="", outline="#5c0408", width=4)
        c.create_rectangle(x0, y0, x1, y1, fill="#05070a", outline=border_col, width=2)

        # Yautja detached corner reticle brackets
        br = 16
        for bx, by, sx, sy in ((x0 - 6, y0 - 6, 1, 1), (x1 + 6, y0 - 6, -1, 1), (x0 - 6, y1 + 6, 1, -1), (x1 + 6, y1 + 6, -1, -1)):
            c.create_line(bx, by, bx + sx * br, by, fill=hot_col, width=2)
            c.create_line(bx, by, bx, by + sy * br, fill=hot_col, width=2)

        # Segmented red laser Yautja warning triangle + beveled '!' blade
        tx, ty = x0 + 54, y0 + ph / 2.0
        top = (tx, ty - 34)
        bl = (tx - 34, ty + 28)
        brp = (tx + 34, ty + 28)
        # Soft outer glow behind triangle
        for (ax, ay), (bx, by) in ((top, bl), (top, brp), (bl, brp)):
            _draw_blade(c, ax, ay, bx, by, 10.5, "#6e060b", tip_ratio=1.35)
            _draw_blade(c, ax, ay, bx, by, 6.2, border_col, tip_ratio=1.35)
            _draw_blade(c, ax, ay, bx, by, 2.0, hot_col, tip_ratio=1.35)
        # Inner exclamation mark: tapered laser blade + diamond dot
        _draw_blade(c, tx, ty - 16, tx, ty + 10, 6.2, border_col, tip_ratio=1.3)
        _draw_blade(c, tx, ty - 15, tx, ty + 9, 2.2, hot_col, tip_ratio=1.3)
        _draw_blade(c, tx, ty + 16, tx, ty + 22, 6.2, border_col, tip_ratio=1.1)
        _draw_blade(c, tx, ty + 17, tx, ty + 21, 2.2, hot_col, tip_ratio=1.1)

        # Crisp alert telemetry text
        text_x = x0 + 104
        c.create_text(text_x, y0 + 24, text="▲  ANOMALY DETECTED", fill=hot_col, font=(MONO, 11, "bold"), anchor="w")
        c.create_text(text_x, y0 + 48, text=pop["code"], fill=INK, font=(MONO, 11, "bold"), anchor="w")
        c.create_text(text_x, y0 + 70, text=pop["detail"], fill=DIM, font=(MONO, 8), anchor="w", width=pw - 118)
        c.create_text(text_x, y0 + 96, text=pop["stamp"], fill="#b84a4e", font=(MONO, 8), anchor="w")
        c.create_text(x1 - 12, y0 + 96, text="[ ACKNOWLEDGE ]", fill=GOLD, font=(MONO, 8, "bold"), anchor="e")

    def draw_visualizer(self):
        c = self.viz
        w, h = c.winfo_width(), c.winfo_height()
        if w < 40 or h < 20:
            return
        c.delete("all")
        active_boost = 1.0 if self.busy else (0.55 if self.workers else 0.18)
        bar_col = GOLD if self.busy else (MINT if self.workers else CYAN)

        # Spectrum bars
        n = len(self.wave_bars)
        bw = max(2.0, (w - 16) / n)
        for i in range(n):
            target = active_boost * (
                0.28
                + 0.45 * abs(math.sin(self.phase * 2.1 + i * 0.42))
                + 0.27 * self.rng.random()
            )
            self.wave_bars[i] = self.wave_bars[i] * 0.65 + target * 0.35
            bh = max(3.0, min(h - 10, self.wave_bars[i] * (h - 10)))
            x0 = 8 + i * bw
            x1 = x0 + max(1.5, bw - 3)
            col = RED if (self.busy and self.wave_bars[i] > 0.80) else bar_col
            c.create_rectangle(x0, h - 4 - bh, x1, h - 4, fill=col, outline="")

        # Overlay oscilloscope sine carrier
        pts = []
        mid = h / 2.0
        amp = (h * 0.36) * active_boost
        for x in range(8, w - 8, 6):
            y = mid + amp * math.sin(x * 0.045 - self.phase * 3.8) * math.cos(x * 0.013 + self.phase)
            pts.extend((x, y))
        if len(pts) >= 4:
            c.create_line(*pts, fill=INK if self.busy else CYAN, width=1.4)

    # ------------------------------------------------------------------
    # SOLAR MONITOR (existing live tab, styled in XCOM palette)
    # ------------------------------------------------------------------
    def build_live(self):
        title = box(self.live, BG)
        title.pack(fill="x")
        label(title, "Solar monitor", 18, INK, True).pack(side="left")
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
            controls, values=[3, 15, 30, 60, 360, 1440], width=6, font=(FONT, 11)
        )
        self.minutes.set("60")
        self.minutes.pack(side="left")
        label(controls, " minutes   ", 10, DIM).pack(side="left")
        self.start_button = button(controls, "Start", self.start, True)
        self.start_button.pack(side="left")
        self.stop_button = button(controls, "Stop run", self.stop)
        self.stop_button.pack(side="left", padx=7)
        button(controls, "Open folder", lambda: os.startfile(self.folder or HOME)).pack(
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
        for feed in FEEDS:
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
                self.draw_image()
        self.worker = match(self.folder, self.workers)
        remaining = ""
        if self.worker:
            p, minutes, start = self.worker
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
        self.pulse.config(
            text="● MONITORING" if self.workers else ("● SCANNING" if self.busy else "● STANDBY"),
            fg=GOLD if self.busy else (MINT if self.workers else CYAN),
        )
        self._set_intel(
            "SOLAR",
            "ACTIVE" if self.workers else ("COMPLETE" if (self.folder and (self.folder / "complete").exists()) else "IDLE"),
            MINT if self.workers else DIM,
        )
        if not self.busy:
            self._set_quick_busy(False)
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
        # Sustained consecutive feed error burst alert (only for active worker)
        if self.worker and len(self.rows) >= 3 and all(r["status"] == "error" for r in self.rows[-3:]):
            self.trigger_anomaly(
                "SOLAR:ERR-BURST",
                "3+ consecutive feed errors during live solar monitoring",
                40.01,
                -105.27,
            )
        for i, name in enumerate(FEEDS):
            row = next((r for r in reversed(self.rows) if r["feed"] == name), None)
            name = ["GOES primary", "GOES secondary", "SDO image"][i]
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
                    if self.worker and time.time() - stamp > (1800 if i == 2 else 600):
                        status = "Stale"
                    if status == "Stale":
                        color = GOLD
                    if i < 2:
                        d = row["data"]
                        name = "GOES-" + str(d.get("satellite", "?"))
                        flag = d.get(
                            "electron_contaminaton", d.get("electron_contamination")
                        )
                        self.readings[i].config(
                            text=f"{name}      {d['flux']:.4e}"
                            + ("   Flagged" if flag else "")
                        )
                        if flag:
                            color = GOLD
                            status += " (contamination)"
                            self.trigger_anomaly(
                                f"SOLAR:{name}:CONTAM",
                                f"{name} electron contamination flagged at {clock(stamp)} UTC",
                                40.01,
                                -105.27,
                            )
                        if d["flux"] >= 1e-6:
                            cls = "X" if d["flux"] >= 1e-4 else ("M" if d["flux"] >= 1e-5 else "C")
                            self.trigger_anomaly(
                                f"SOLAR:{name}:{cls}:{clock(stamp)}",
                                f"{name} X-ray flux {d['flux']:.2e} W/m² ({cls}-class)",
                                40.01,
                                -105.27,
                            )
                    status += f"    /    {'File updated' if i == 2 else 'Observed'} {clock(stamp)} UTC"
                status += f"    /    Checked {clock(row['t'])} UTC"
            self.feedlines[i].config(text=f"{name}     {status}", fg=color)

    def draw_image(self):
        c = self.image
        w, h = c.winfo_width(), c.winfo_height()
        row = next(
            (r for r in reversed(self.rows) if r["feed"] == "SDO" and "sample" in r),
            None,
        )
        self.picture = None
        c.delete("all")
        self.caption.config(text="Waiting for an SDO image")
        if not row or min(w, h) < 10:
            return
        path = self.folder / (row["data"]["sha256"] + ".jpg")
        try:
            if self.photo_key != (path, w, h):
                with Image.open(path) as img:
                    if img.size != (512, 512) or img.format != "JPEG":
                        raise ValueError
                    size = min(w, h, 512)
                    self.photo = ImageTk.PhotoImage(
                        img.resize((size, size), Image.Resampling.LANCZOS)
                    )
                    self.photo_key = (path, w, h)
            c.create_image(w / 2, h / 2, image=self.photo)
            c.configure(cursor="hand2")
            self.picture = path
            self.caption.config(text="Latest saved frame   /   Click to open")
        except (ValueError, OSError, Image.DecompressionBombError):
            self.caption.config(text="Frame missing or unreadable")

    def open_image(self):
        if getattr(self, "picture", None) and self.picture.exists():
            os.startfile(self.picture)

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
            for name in FEEDS[:2]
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
                    append_line(self.geo_area, payload)
                    self._parse_telemetry_line(payload)
                elif kind == "done":
                    key, result, rc = payload
                    self.results[key] = result
                    self.busy = None
                    self._set_quick_busy(False)
                    status = "COMPLETE" if rc == 0 else f"FAILED ({rc})"
                    append_line(self.geo_area, f"=== [{clock(time.time())} UTC] {TOOLS[key][0].upper()} {status} ===\n")
                    if self.key not in ("live", "geoscape") and hasattr(self, "run_button"):
                        self.run_button.config(state="normal")
                        if self.key == key:
                            write(self.area, result)

            while not self.events.empty():
                key, result = self.events.get()
                self.results[key] = result
                self.busy = None
                self._set_quick_busy(False)
                if self.key not in ("live", "geoscape") and hasattr(self, "run_button"):
                    self.run_button.config(state="normal")
                    if self.key == key:
                        write(self.area, result)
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
                stdin=sp.DEVNULL,
                stdout=sp.DEVNULL,
                stderr=sp.DEVNULL,
            )
            self.start_button.config(state="disabled")
            self.follow = True
            self.state.config(text="Starting solar monitor…")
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
            return
        for widget in self.tools.winfo_children():
            widget.destroy()
        self.tools.pack(fill="both", expand=True)
        name, desc = TOOLS[key]
        label(self.tools, name.upper(), 18, CYAN, True).pack(anchor="w")
        label(self.tools, desc, 10, DIM, wraplength=670, justify="left").pack(
            anchor="w", pady=(5, 16)
        )
        form = box(self.tools, BG)
        form.pack(fill="x")
        self.fields = {}

        def field(title, value, choices=None):
            label(form, title, 10, DIM).pack(side="left", padx=(0, 6))
            widget = (
                ttk.Combobox(form, values=choices, state="readonly", width=9)
                if choices
                else tk.Entry(form, width=12, font=(MONO, 10), bg=BAR, fg=INK, insertbackground=CYAN, relief="flat")
            )
            if choices:
                widget.set(value)
            else:
                widget.insert(0, value)
            widget.pack(side="left", padx=(0, 14))
            self.fields[title] = widget

        self.option = tk.BooleanVar()
        self.archive = tk.StringVar()
        if key == "voyager":

            def browse():
                self.archive.set(
                    filedialog.askopenfilename(filetypes=[("Voyager HDF5", "*.h5")])
                )

            button(form, "Choose HDF5", browse).pack(side="left")
            button(form, "Use download", lambda: self.archive.set("")).pack(
                side="left", padx=8
            )
            label(self.tools, textvariable=self.archive, wraplength=640).pack(
                anchor="w"
            )
        if key == "seti-scan":
            field("Target", "PROXCEN")
            field("Min SNR", "8")
        if key == "field-watch":
            field("CO (ppm)", "0")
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
            field("Trials", "40")
            field("Mode", "sim", ["sim", "jitter"])
        runbar = box(self.tools, BG)
        runbar.pack(fill="x", pady=14)
        self.run_button = button(runbar, "Run " + name, self.run, True)
        self.run_button.pack(side="left")
        if self.busy:
            self.run_button.config(state="disabled")
        button(runbar, "Back to Geoscape", lambda: self.show("geoscape")).pack(side="right", padx=(6, 0))
        button(runbar, "Copy output", self.copy).pack(side="right")
        self.area = output(self.tools)
        write(self.area, self.results.get(key, "Ready. Results will appear here."))

    def copy(self):
        self.root.clipboard_clear()
        self.root.clipboard_append(self.area.get("1.0", "end-1c"))

    def arguments(self):
        key = self.key
        args = [self.exe, key]
        values = {k: v.get().strip() for k, v in self.fields.items()}
        if key == "voyager" and self.archive.get():
            args.append(self.archive.get())
        if key == "entropy-epoch":
            n = int(values["Trials"])
            if not 10 <= n <= 10000:
                raise ValueError("Choose 10–10000 trials.")
            args += ["--trials", str(n), "--mode", values["Mode"]]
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
        return args

    def run(self):
        try:
            args = self.arguments()
        except ValueError as e:
            messagebox.showerror("Check inputs", str(e))
            return
        key = self.key
        self.busy = key
        self.active_op = key
        self.active_op_start = time.time()
        self.active_links = list(TOOL_LINKS.get(key, TOOL_LINKS["demo"]))
        self.run_button.config(state="disabled")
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
    App(root := tk.Tk(), Path(sys.argv[1]))
    root.mainloop()
