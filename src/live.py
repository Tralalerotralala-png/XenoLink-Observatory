"""Bounded passive solar monitor. All times UTC."""

import datetime as dt
import email.utils
import hashlib
import json
import math
import os
import pathlib
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from urllib.request import urlopen


def now():
    return dt.datetime.now(dt.UTC)


def fetch(name):
    if name == "SDO":
        with urlopen(
            "https://sdo.gsfc.nasa.gov/assets/img/latest/latest_512_0171.jpg",
            timeout=15,
        ) as r:
            data = r.read(2000000)
            stamp = email.utils.parsedate_to_datetime(r.headers["Last-Modified"])
        if not data.startswith(b"\xff\xd8") or not data.endswith(b"\xff\xd9"):
            raise ValueError("invalid JPEG")
        digest = hashlib.sha256(data).hexdigest()
        (folder / (digest + ".jpg")).write_bytes(data)
        return stamp, digest, {"sha256": digest, "bytes": len(data)}
    with urlopen(
        "https://services.swpc.noaa.gov/json/goes/" + name + "/xrays-6-hour.json",
        timeout=15,
    ) as r:
        rows = json.loads(r.read(2000000))
    row = max(
        (x for x in rows if x["energy"] == "0.1-0.8nm"), key=lambda x: x["time_tag"]
    )
    stamp = dt.datetime.fromisoformat(row["time_tag"])
    if not math.isfinite(row["flux"]) or row["flux"] <= 0:
        raise ValueError("invalid flux")
    return stamp, (row["satellite"], stamp), row


minutes = int(sys.argv[1]) if len(sys.argv) == 2 else 3
if len(sys.argv) > 2 or not 1 <= minutes <= 1440:
    sys.exit("Usage: xenolink live [1-1440 minutes]")
folder = (
    pathlib.Path.home() / "Documents" / "XenoLink" / now().strftime("%Y%m%dT%H%M%S%fZ")
)
folder.mkdir(parents=True)
print(f"Monitoring for {minutes} min | PID {os.getpid()} | {folder}", flush=True)
print("Polling every minute. Keep this terminal open. Ctrl+C stops early.", flush=True)
(folder / "session.json").write_text(
    json.dumps({"minutes": minutes, "pid": os.getpid()}), encoding="utf8"
)
seen = set()
start = time.monotonic()
with (
    ThreadPoolExecutor(3) as pool,
    (folder / "monitor.jsonl").open("x", encoding="utf8") as log,
):
    for tick in range(minutes + 1):
        deadline = start + 60 * tick
        while time.monotonic() < deadline and not (folder / "stop.request").exists():
            time.sleep(max(0, min(1, deadline - time.monotonic())))
        if (folder / "stop.request").exists():
            print("Stopped by request.", flush=True)
            break
        jobs = {
            name: pool.submit(fetch, name) for name in ("primary", "secondary", "SDO")
        }
        for name, job in jobs.items():
            record = {"feed": name, "poll": tick}
            try:
                stamp, key, details = job.result()
                age = round((now() - stamp).total_seconds())
                status = (
                    "stale"
                    if not 0 <= age <= (1800 if name == "SDO" else 600)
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
