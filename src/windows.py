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

    root = tk.Tk()
    app = App(root, Path(sys._MEIPASS) / "engine.exe")
    if sys.argv[1:] == ["--smoke-test"]:
        import subprocess
        import voyager
        root.update()
        subprocess.run([app.exe, "demo"], check=True, timeout=60,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                       creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        root.destroy()
    else:
        root.mainloop()
