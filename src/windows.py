"""Windows one-file entry point."""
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
    root.mainloop()
