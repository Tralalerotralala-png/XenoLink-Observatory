"""Bounded passive solar & space-weather monitor. All times UTC."""

import datetime as dt
import email.utils
import hashlib
import io
import json
import math
import os
import pathlib
import signal
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from urllib.request import urlopen

ALL_FEEDS = ("primary", "secondary", "SDO", "kp", "proton", "mag")
CLOCK_SKEW_SECONDS = 300
STALE_SECONDS = {
    "primary": 600,
    "secondary": 600,
    "SDO": 2700,
    "kp": 25200,
    "proton": 1800,
    "mag": 1800,
}
SDO_URL = "https://sdo.gsfc.nasa.gov/assets/img/latest/latest_512_0171.jpg"
SUVI_URL = "https://services.swpc.noaa.gov/images/animations/suvi/primary/171/latest.png"


def resolve_data_root():
    override = os.environ.get("XENOLINK_DATA_DIR", "").strip()
    if override:
        return pathlib.Path(override).expanduser()
    if sys.platform == "win32":
        return pathlib.Path.home() / "Documents" / "XenoLink"
    legacy = pathlib.Path.home() / "Documents" / "XenoLink"
    if legacy.exists():
        return legacy
    xdg = os.environ.get("XDG_DATA_HOME", "").strip()
    base = pathlib.Path(xdg).expanduser() if xdg else pathlib.Path.home() / ".local" / "share"
    return base / "xenolink"


def now():
    return dt.datetime.now(dt.UTC)


def parse_utc(text):
    stamp = dt.datetime.fromisoformat(str(text).replace("Z", "+00:00"))
    if stamp.tzinfo is None:
        stamp = stamp.replace(tzinfo=dt.UTC)
    return stamp


def _fetch_sdo_frame():
    with urlopen(SDO_URL, timeout=15) as r:
        data = r.read(2_000_000)
        stamp = email.utils.parsedate_to_datetime(r.headers["Last-Modified"])
    if not data.startswith(b"\xff\xd8") or not data.endswith(b"\xff\xd9"):
        raise ValueError("invalid JPEG")
    return stamp, data, ".jpg", "NASA SDO AIA 171 Å"


def _fetch_suvi_frame():
    with urlopen(SUVI_URL, timeout=15) as r:
        raw = r.read(2_000_000)
        stamp = email.utils.parsedate_to_datetime(r.headers["Last-Modified"])
    if not raw.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError("invalid PNG")
    try:
        from PIL import Image

        with Image.open(io.BytesIO(raw)) as img:
            out = io.BytesIO()
            img.convert("RGB").resize((512, 512), Image.Resampling.LANCZOS).save(
                out, format="JPEG", quality=92
            )
            return stamp, out.getvalue(), ".jpg", "NOAA GOES SUVI 171 Å"
    except ImportError:
        return stamp, raw, ".png", "NOAA GOES SUVI 171 Å"


def fetch(name, folder):
    if name == "SDO":
        sdo_res = None
        sdo_err = None
        try:
            sdo_res = _fetch_sdo_frame()
        except Exception as err:  # noqa: BLE001
            sdo_err = err

        checked = now()

        def frame_priority(frame):
            age = (checked - frame[0]).total_seconds()
            plausible = age >= -CLOCK_SKEW_SECONDS
            return plausible and age <= STALE_SECONDS["SDO"], plausible, -abs(age)

        chosen = sdo_res
        if sdo_res is None or not frame_priority(sdo_res)[0]:
            try:
                suvi_res = _fetch_suvi_frame()
                if chosen is None or frame_priority(suvi_res) > frame_priority(chosen):
                    chosen = suvi_res
            except Exception:  # noqa: BLE001 - retain a usable stale frame
                if chosen is None:
                    raise sdo_err from None

        stamp, data, ext, source = chosen
        digest = hashlib.sha256(data).hexdigest()
        (folder / (digest + ext)).write_bytes(data)
        details = {"sha256": digest, "bytes": len(data), "source": source}
        if ext != ".jpg":
            details["ext"] = ext
        return stamp, digest, details

    if name == "kp":
        with urlopen(
            "https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json",
            timeout=15,
        ) as r:
            rows = json.loads(r.read(2_000_000))
        valid = []
        for x in rows:
            if not isinstance(x, dict) or "time_tag" not in x or "Kp" not in x:
                continue
            try:
                kp = float(x["Kp"])
            except (TypeError, ValueError):
                continue
            if math.isfinite(kp) and 0.0 <= kp <= 9.0:
                valid.append((x["time_tag"], kp, x))
        if not valid:
            raise ValueError("no valid Kp rows")
        ts, kp, row = max(valid, key=lambda t: t[0])
        stamp = parse_utc(ts)
        return stamp, ("kp", stamp), {
            "kp": kp,
            "a_running": row.get("a_running"),
            "station_count": row.get("station_count"),
        }

    if name == "proton":
        with urlopen(
            "https://services.swpc.noaa.gov/json/goes/primary/integral-protons-1-day.json",
            timeout=15,
        ) as r:
            rows = json.loads(r.read(2_000_000))
        valid = []
        for x in rows:
            if x.get("energy") != ">=10 MeV":
                continue
            try:
                flux = float(x["flux"])
            except (KeyError, TypeError, ValueError):
                continue
            if math.isfinite(flux) and flux >= 0.0:
                valid.append((x["time_tag"], flux, x))
        if not valid:
            raise ValueError("no valid >=10 MeV proton rows")
        ts, flux, row = max(valid, key=lambda t: t[0])
        stamp = parse_utc(ts)
        return stamp, ("proton", stamp), {
            "flux": flux,
            "satellite": row.get("satellite"),
            "energy": ">=10 MeV",
        }

    if name == "mag":
        with urlopen(
            "https://services.swpc.noaa.gov/json/rtsw/rtsw_mag_1m.json",
            timeout=15,
        ) as r:
            rows = json.loads(r.read(2_000_000))
        valid = []
        for x in rows:
            try:
                bt = float(x["bt"])
                bz = float(x["bz_gsm"])
            except (KeyError, TypeError, ValueError):
                continue
            if math.isfinite(bt) and math.isfinite(bz):
                valid.append((bool(x.get("active")), x["time_tag"], bt, bz, x))
        if not valid:
            raise ValueError("no valid RTSW mag rows")
        active_rows = [t for t in valid if t[0]]
        pool_rows = active_rows if active_rows else valid
        _, ts, bt, bz, row = max(pool_rows, key=lambda t: t[1])
        stamp = parse_utc(ts)
        return stamp, ("mag", stamp), {
            "bt": bt,
            "bz_gsm": bz,
            "source": row.get("source", "DSCOVR"),
        }

    with urlopen(
        "https://services.swpc.noaa.gov/json/goes/" + name + "/xrays-6-hour.json",
        timeout=15,
    ) as r:
        rows = json.loads(r.read(2_000_000))
    valid_xrays = [
        x
        for x in rows
        if x.get("energy") == "0.1-0.8nm"
        and isinstance(x.get("flux"), (int, float))
        and math.isfinite(x["flux"])
        and x["flux"] > 0
    ]
    if not valid_xrays:
        raise ValueError("no valid flux rows")
    row = max(valid_xrays, key=lambda x: x["time_tag"])
    stamp = parse_utc(row["time_tag"])
    return stamp, (row["satellite"], stamp), row


def main(argv=None):
    args = sys.argv[1:] if argv is None else list(argv)
    if len(args) > 1:
        sys.exit("Usage: xenolink live [1-1440 minutes]")
    try:
        minutes = int(args[0]) if len(args) == 1 else 3
    except ValueError:
        sys.exit("Usage: xenolink live [1-1440 minutes]")
    if not 1 <= minutes <= 1440:
        sys.exit("Usage: xenolink live [1-1440 minutes]")

    base_dir = resolve_data_root()
    folder = base_dir / now().strftime("%Y%m%dT%H%M%S%fZ")
    folder.mkdir(parents=True)
    print(f"Monitoring for {minutes} min | PID {os.getpid()} | {folder}", flush=True)
    print(
        "Feeds: GOES primary/secondary, SDO AIA 171, NOAA Kp, GOES Protons (>=10 MeV), RTSW IMF.",
        flush=True,
    )
    print(
        "Polling every minute. Keep this terminal open. Ctrl+C stops early.",
        flush=True,
    )
    (folder / "session.json").write_text(
        json.dumps({"minutes": minutes, "pid": os.getpid()}), encoding="utf8"
    )
    stop_flag = {"requested": False}

    def _on_signal(_signum, _frame):
        stop_flag["requested"] = True

    signal.signal(signal.SIGINT, _on_signal)
    if hasattr(signal, "SIGTERM"):
        signal.signal(signal.SIGTERM, _on_signal)

    seen = set()
    start = time.monotonic()
    with (
        ThreadPoolExecutor(6) as pool,
        (folder / "monitor.jsonl").open("x", encoding="utf8") as log,
    ):
        for tick in range(minutes + 1):
            deadline = start + 60 * tick
            while (
                time.monotonic() < deadline
                and not stop_flag["requested"]
                and not (folder / "stop.request").exists()
            ):
                time.sleep(max(0, min(1, deadline - time.monotonic())))
            if stop_flag["requested"] or (folder / "stop.request").exists():
                print("Stopped by request.", flush=True)
                break
            jobs = {name: pool.submit(fetch, name, folder) for name in ALL_FEEDS}
            for name, job in jobs.items():
                record = {"feed": name, "poll": tick}
                try:
                    stamp, key, details = job.result()
                    age = round((now() - stamp).total_seconds())
                    limit = STALE_SECONDS[name]
                    status = (
                        "stale"
                        if not -CLOCK_SKEW_SECONDS <= age <= limit
                        else "repeat"
                        if (name, key) in seen
                        else "new"
                    )
                    seen.add((name, key))
                    record.update(
                        status=status, stamp=stamp.isoformat(), age_s=age, data=details
                    )
                except Exception as err:  # noqa: BLE001 - isolate failures to one feed
                    record.update(status="error", error=str(err))
                print(
                    json.dumps(dict(record, checked=now().isoformat())),
                    file=log,
                    flush=True,
                )
                print(
                    f"{now():%H:%M:%S} UTC | {tick + 1}/{minutes + 1} | {name}: {record['status']} {record.get('error', '')}",
                    flush=True,
                )
        else:
            (folder / "complete").touch()
    print("Monitoring complete", flush=True)


if __name__ == "__main__":
    main()
