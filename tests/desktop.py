"""Desktop smoke test. Uses a private observation directory, never stops an existing worker."""

import json
import os
import sys
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "src"))
import gui  # noqa: E402
import live  # noqa: E402

exe = ROOT / "target/release" / ("xenolink.exe" if sys.platform == "win32" else "xenolink")
root = gui.tk.Tk()
root.withdraw()


def wait_for(predicate, seconds=45):
    end = time.monotonic() + seconds
    while not predicate():
        if time.monotonic() > end:
            raise TimeoutError("Desktop test timed out")
        root.update()
        time.sleep(0.05)


with tempfile.TemporaryDirectory() as tmp:
    gui.HOME = Path(tmp) / "Documents/XenoLink"
    app = gui.App(root, exe)
    assert not app.rows
    assert len(app.icons) == 10, len(app.icons)
    assert set(gui.TOOL_HELP.keys()).issubset(app.help_badges.keys())
    assert "globe-info" in app.help_badges
    for key, badge in app.help_badges.items():
        badge._show()
        root.update()
        assert badge.tip is not None, key
        badge._hide()
    # Verify Globe <-> Sun toggle and dynamic (i) badge on Geoscape screen
    assert app.view_mode == "globe"
    assert app.globe_info_badge.symbol == "i"
    assert "mostly decorative" in app.globe_info_badge.text
    app.view_sun_btn.invoke()
    root.update()
    assert app.view_mode == "sun"
    assert "NASA SDO" in app.globe_info_badge.text
    app.globe_info_badge._show()
    root.update()
    assert app.globe_info_badge.tip is not None
    app.globe_info_badge._hide()
    app.view_globe_btn.invoke()
    root.update()
    assert app.view_mode == "globe"
    assert app.solar_duration_var.get() == "420"
    app.geo_minutes.set("120")
    assert app.minutes.get() == "120"
    app.minutes.set("420")
    assert app.geo_minutes.get() == "420"
    assert set(gui.QUICK_ACTION_HELP.keys()) == set(app.quick_buttons.keys())
    assert set(gui.QUICK_ACTION_HELP.keys()) == set(app.quick_tips.keys())
    for key, tip in app.quick_tips.items():
        tip._show()
        root.update()
        assert tip.tip is not None, f"quick tip missing for {key}"
        tip._hide()
    app.nav["geoscape"].invoke()
    root.update()
    for key in gui.TOOLS:
        app.nav[key].invoke()
        if key == "voyager":
            archive = ROOT / "target/voyager.h5"
            if not archive.exists():
                print("Skipped Voyager replay (no cached HDF5)")
                continue
            app.archive.set(str(archive))
        if key == "seti-scan":
            field = app.fields["Min SNR"]
            field.delete(0, "end")
            field.insert(0, "999")
        if key == "field-watch":
            app.option.set(True)
        if getattr(app, "benchmark_button", None) is not None:
            app.benchmark_button.invoke()
        else:
            app.run_button.invoke()
        wait_for(lambda: not app.events.empty() or app.busy is None)
        if app.busy:
            wait_for(lambda: app.busy is None)
        result = app.results[key]
        assert result.startswith("Completed"), result
        assert "PLAIN-ENGLISH SUMMARY" in result, f"missing summary for {key}"
        if key == "seti-scan":
            assert "No eligible candidate" in result
        if key == "field-watch":
            assert "BackgroundOrVetoed" in result
        print(key, "OK", flush=True)
    # A once-fresh saved frame must age out, and a newer failed poll must
    # remain visible alongside the retained frame.
    current = live.now()
    saved = gui.HOME / (current - live.dt.timedelta(hours=2)).strftime("%Y%m%dT%H%M%S%fZ")
    saved.mkdir()
    stamp = (current - live.dt.timedelta(hours=2)).isoformat()
    frame = {
        "feed": "SDO", "status": "new", "poll": 0, "stamp": stamp, "checked": stamp,
        "data": {"sha256": "a" * 64},
    }
    failed = {"feed": "SDO", "status": "error", "poll": 1, "checked": stamp}
    (saved / "monitor.jsonl").write_text(
        "".join(json.dumps(row) + "\n" for row in (frame, failed)), encoding="utf-8"
    )
    gui.Image.new("RGB", (16, 16)).save(saved / ("a" * 64 + ".jpg"))
    app.nav["live"].invoke()
    app.select(saved)
    caption, warning = app.solar_image_caption(app.rows[0])
    assert warning and "STALE" in caption and "FEED ERROR" in caption and "UTC" in caption

    # A future-dated NASA response cannot supersede a fresh NOAA fallback.
    nasa = (current + live.dt.timedelta(hours=1), b"nasa", ".jpg", "NASA")
    noaa = (current - live.dt.timedelta(minutes=2), b"noaa", ".jpg", "NOAA")
    with (
        patch.object(live, "now", return_value=current),
        patch.object(live, "_fetch_sdo_frame", return_value=nasa),
        patch.object(live, "_fetch_suvi_frame", return_value=noaa),
    ):
        stamp, _, data = live.fetch("SDO", saved)
        assert stamp == noaa[0] and data["source"] == "NOAA"

    if "--network" in sys.argv:
        discover = gui.active

        def owned():
            return [
                w for w in discover() if app.monitor and w[0].ppid() == app.monitor.pid
            ]

        with (
            patch.dict(
                os.environ,
                {"USERPROFILE": tmp, "HOME": tmp, "XENOLINK_DATA_DIR": str(gui.HOME)},
            ),
            patch.object(gui, "active", owned),
        ):
            app.nav["geoscape"].invoke()
            app.workers = owned()
            app.geo_minutes.set("2")
            app.solar_quick_btn.invoke()
            assert app.view_mode == "sun"
            monitor = app.monitor
            wait_for(lambda: app.worker and {r["feed"] for r in app.rows} == set(live.ALL_FEEDS))
            assert app.folder != saved
            assert app.worker[0].ppid() == monitor.pid and app.folder.parent == gui.HOME
            print(
                "test worker",
                app.worker[0].pid,
                [r["status"] for r in app.rows],
                flush=True,
            )
            with patch.object(gui.messagebox, "askyesno", return_value=True):
                app.geo_stop_btn.invoke()
            wait_for(lambda: monitor.poll() is not None)
            assert monitor.returncode == 0 and (app.folder / "stop.request").exists()
            print("Controlled stop OK")
    root.destroy()
