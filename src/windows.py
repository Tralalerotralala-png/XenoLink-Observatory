"""Windows and Linux one-file entry point."""
import os
import sys
from pathlib import Path

if sys.argv[1:2] == ["--solar-worker"]:
    sys.argv.pop(1)
    with open(os.devnull, "w", encoding="utf8") as sink:
        sys.stdout = sys.stderr = sink
        import live

        live.main(sys.argv[1:])
else:
    import tkinter as tk
    from gui import App

    import argparse
    parser = argparse.ArgumentParser()
    parser.add_argument("--view", choices=("globe", "sun"), default="globe")
    parser.add_argument("--solar-minutes", type=int, default=420)
    parser.add_argument("--start-solar", action="store_true")
    parser.add_argument("--smoke-test", action="store_true")
    opts = parser.parse_args()
    root = tk.Tk()
    app = App(root, Path(sys._MEIPASS) / "engine.exe", initial_view=opts.view,
              solar_minutes=opts.solar_minutes, auto_start_solar=opts.start_solar and not opts.smoke_test)
    if opts.smoke_test:
        import subprocess
        import voyager
        root.update()
        for view in ("sun", "globe"):
            app.set_view_mode(view)
            root.update()
            assert app.view_mode == view and app.solar_quick_btn.winfo_ismapped()
        subprocess.run([app.exe, "demo"], check=True, timeout=60,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        root.destroy()
    else:
        root.mainloop()
