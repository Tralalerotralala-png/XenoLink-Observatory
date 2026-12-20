"""XenoLink desktop observatory. Runs with python -P or through xenolink gui."""

import datetime as dt
import io
import json
import math
import os
import queue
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

FROZEN = getattr(sys, "frozen", False)


def brand(name):
    if "embedded" in globals():
        return Image.open(io.BytesIO(globals()["embedded"][name]))
    base = Path(sys._MEIPASS) if FROZEN else Path(__file__).resolve().parents[1]
    return Image.open(base / "assets" / name)


HOME = Path.home() / "Documents" / "XenoLink"
BG, PANEL, BAR, LINE = "#0b111a", "#111c29", "#19293a", "#2a3b4c"
INK, DIM, GOLD, BLUE, MINT = "#f1f5fa", "#a2b4c8", "#ffc36b", "#74beff", "#60dfc1"
FONT = "Segoe UI"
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


def label(parent, text="", size=10, color=INK, bold=False, **kw):
    return tk.Label(
        parent,
        text=text,
        font=(FONT, size, "bold" if bold else "normal"),
        bg=parent["bg"],
        fg=color,
        anchor="w",
        **kw,
    )


def button(parent, text, fn, accent=False):
    return tk.Button(
        parent,
        text=text,
        command=fn,
        bg=GOLD if accent else BAR,
        fg=BG if accent else INK,
        activebackground=MINT,
        activeforeground=BG,
        relief="flat",
        bd=0,
        padx=12,
        pady=6,
        font=(FONT, 10, "bold"),
        cursor="hand2",
        highlightcolor=GOLD,
        disabledforeground="#8494a7",
    )


def box(parent, bg=PANEL, **kwargs):
    return tk.Frame(parent, bg=bg, **kwargs)


def output(parent):
    wrap = box(parent)
    wrap.pack(fill="both", expand=True)
    bar = ttk.Scrollbar(wrap)
    bar.pack(side="right", fill="y")
    area = tk.Text(
        wrap,
        bg=PANEL,
        fg=INK,
        insertbackground=INK,
        bd=0,
        padx=14,
        pady=10,
        height=3,
        width=30,
        font=("Consolas", 10),
        wrap="word",
        state="disabled",
        yscrollcommand=bar.set,
    )
    area.pack(fill="both", expand=True)
    bar.config(command=area.yview)
    return area


def write(area, text):
    area.config(state="normal")
    area.delete("1.0", "end")
    area.insert("end", text)
    area.config(state="disabled")


class App:
    def __init__(self, root, exe):
        self.root, self.exe = root, str(exe)
        root.title("XenoLink  /  Observatory")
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
            f"{min(1240, root.winfo_screenwidth() - 50)}x{min(830, root.winfo_screenheight() - 85)}"
        )
        root.minsize(935, 640)
        HOME.mkdir(exist_ok=True, parents=True)
        self.folder = self.sig = self.worker = self.monitor = self.photo_key = None
        self.rows, self.workers, self.nav, self.results = [], [], {}, {}
        self.events = queue.Queue()
        self.busy = None
        self.bad = 0
        rail = box(root, PANEL)
        rail.pack(side="left", fill="y")
        logo = tk.Canvas(rail, width=183, height=62, bg=PANEL, highlightthickness=0)
        logo.pack()
        logo.create_image(26, 31, image=self.icons[0])
        logo.create_image(112, 31, image=self.word)
        for key in ["live", *TOOLS]:
            section = {
                "live": "OBSERVATIONS",
                "seti-scan": "EXPERIMENTS",
                "sandbox-test": "TEST LAB",
            }.get(key)
            if section:
                label(rail, section, 9, DIM, True).pack(
                    anchor="w", padx=17, pady=(10, 4)
                )
            b = button(
                rail,
                "Solar monitor" if key == "live" else TOOLS[key][0],
                lambda k=key: self.show(k),
            )
            b.config(anchor="w", padx=17, pady=5)
            b.pack(fill="x", padx=5)
            self.nav[key] = b
        self.pulse = label(rail, "", 9, MINT, True)
        self.pulse.pack(side="bottom", pady=10)
        self.main = box(root, BG)
        self.main.pack(fill="both", expand=True, padx=22, pady=16)
        self.live = box(self.main, BG)
        self.tools = box(self.main, BG)
        self.build_live()
        self.show("live")
        self.refresh()
        self.receive()
        root.protocol("WM_DELETE_WINDOW", self.close)

    def build_live(self):
        title = box(self.live, BG)
        title.pack(fill="x")
        label(title, "Solar monitor", 19, INK, True).pack(side="left")
        self.session = ttk.Combobox(
            title, state="readonly", width=25, font=("Consolas", 10)
        )
        self.session.pack(side="right", pady=6)
        self.session.bind(
            "<<ComboboxSelected>>", lambda e: self.select(HOME / self.session.get())
        )
        label(title, "Session (UTC)  ", 10, DIM).pack(side="right")
        self.state = label(self.live, "", 11, MINT, True)
        self.state.pack(fill="x", pady=(5, 4))
        style = ttk.Style(self.root)
        style.theme_use("clam")
        style.configure(
            "Horizontal.TProgressbar",
            background=MINT,
            troughcolor=BAR,
            bordercolor=BAR,
            lightcolor=MINT,
            darkcolor=MINT,
            thickness=4,
        )
        style.configure(
            "TCombobox",
            fieldbackground=BAR,
            background=BAR,
            foreground=INK,
            bordercolor=LINE,
            arrowcolor=INK,
            padding=4,
        )
        style.map(
            "TCombobox",
            fieldbackground=[("readonly", BAR)],
            foreground=[("readonly", INK)],
            selectbackground=[("readonly", BAR)],
            selectforeground=[("readonly", INK)],
        )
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
        sun = box(area, "#000000")
        sun.grid(row=0, column=0, sticky="nsew", padx=(0, 10))
        sun.grid_propagate(False)
        sun.pack_propagate(False)
        label(sun, "NASA SDO   /   AIA 171 Å", 11, GOLD, True).pack(
            anchor="w", padx=14, pady=9
        )
        self.caption = label(sun, "", 9, DIM)
        self.caption.pack(side="bottom", pady=7)
        self.image = tk.Canvas(sun, bg="black", highlightthickness=0, width=1, height=1)
        self.image.pack(fill="both", expand=True)
        self.image.bind("<Configure>", lambda e: self.draw_image())
        self.image.bind("<Button-1>", lambda e: self.open_image())
        data = box(area)
        data.grid(row=0, column=1, sticky="nsew")
        label(data, "Solar X-ray flux", 14, INK, True).pack(
            anchor="w", padx=14, pady=(11, 0)
        )
        label(data, "NOAA GOES   /   0.1–0.8 nm   /   W/m²", 10, DIM).pack(
            anchor="w", padx=14
        )
        self.readings = []
        for color in (MINT, BLUE):
            line = label(data, "", 11, color, True)
            line.pack(fill="x", padx=14, pady=(8, 0))
            self.readings.append(line)
        self.graph = tk.Canvas(data, bg=PANEL, highlightthickness=0, width=1, height=1)
        self.graph.pack(fill="both", expand=True, padx=10, pady=10)
        self.graph.bind("<Configure>", lambda e: self.chart())
        self.info = label(self.live, "", 10, DIM)
        self.info.pack(fill="x", pady=(0, 6))
        self.feedlines = []
        for feed in FEEDS:
            l = label(self.live, "", 10)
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
            text="Monitoring" if self.workers else "Monitor idle",
            fg=MINT if self.workers else DIM,
        )
        self.start_button.config(
            state="disabled" if self.workers or self.monitor else "normal"
        )
        self.start_button.config(bg=BAR if self.workers or self.monitor else GOLD)
        self.stop_button.config(state="normal" if self.worker else "disabled")
        last = self.rows[-1]["t"] if self.rows else None
        count = len({r.get("poll") for r in self.rows})
        msg = f"{count} polls   /   {len(self.rows)} records   /   {sum(r['status'] == 'error' for r in self.rows)} errors"
        if self.bad:
            msg += f"   /   {self.bad} unreadable"
        if last:
            msg += f"   /   Last write {clock(last)} UTC"
        late = self.worker and time.time() - (last or self.worker[2]) > 95
        self.info.config(
            text=msg + ("   •   Update overdue" if late else ""),
            fg=GOLD if late or self.bad else DIM,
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
                font=("Consolas", 9),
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
            while not self.events.empty():
                key, result = self.events.get()
                self.results[key] = result
                self.busy = None
                if self.key != "live":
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
        self.live.pack_forget()
        self.tools.pack_forget()
        if key == "live":
            self.live.pack(fill="both", expand=True)
            return
        for widget in self.tools.winfo_children():
            widget.destroy()
        self.tools.pack(fill="both", expand=True)
        name, desc = TOOLS[key]
        label(self.tools, name, 20, INK, True).pack(anchor="w")
        label(self.tools, desc, 11, DIM, wraplength=670, justify="left").pack(
            anchor="w", pady=(5, 18)
        )
        form = box(self.tools, BG)
        form.pack(fill="x")
        self.fields = {}

        def field(title, value, choices=None):
            label(form, title, 10, DIM).pack(side="left", padx=(0, 6))
            widget = (
                ttk.Combobox(form, values=choices, state="readonly", width=9)
                if choices
                else tk.Entry(form, width=12, font=(FONT, 11))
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
        runbar.pack(fill="x", pady=15)
        self.run_button = button(runbar, "Run " + name, self.run, True)
        self.run_button.pack(side="left")
        if self.busy:
            self.run_button.config(state="disabled")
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
        self.run_button.config(state="disabled")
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
