"""Collect third-party license texts from Windows or Linux build environments."""
from importlib.metadata import PackageNotFoundError, distribution
from pathlib import Path
import platform
import sys

prefix = Path(sys.base_prefix)
plat = "Windows" if sys.platform == "win32" else f"Linux ({platform.machine()})"
out = [f"XenoLink Observatory | {plat} distribution", Path("LICENSE").read_text(encoding="utf8")]

sources = [
    ("Python " + sys.version.split()[0], [prefix / "LICENSE.txt", Path("/usr/share/doc/python3/copyright")]),
    (
        "Tcl/Tk",
        [
            prefix / "tcl/tk9.0/demos/license.terms",
            *sorted(prefix.glob("tcl/tk*/demos/license.terms")),
            Path("/usr/share/doc/tk/copyright"),
        ],
    ),
]
for name, candidates in sources:
    found = next((p for p in candidates if p.is_file()), None)
    if found is not None:
        out.extend([name, found.read_text(encoding="utf8", errors="replace")])

for name in ["pillow", "psutil", "numpy", "h5py", "hdf5plugin", "pyinstaller", "packaging"]:
    try:
        package = distribution(name)
    except PackageNotFoundError:
        continue
    out.append(f"{name} {package.version}")
    for f in sorted(package.files or []):
        if ".dist-info/" in str(f) and ("licen" in f.name.lower() or "copying" in f.name.lower()):
            out.extend([str(f), f.locate().read_text(encoding="utf8", errors="replace")])

out.append(
    "HDF5 filter credits and individual license references\n"
    "https://github.com/silx-kit/hdf5plugin/blob/v7.1.0/doc/information.rst"
)
Path("dist").mkdir(parents=True, exist_ok=True)
Path("dist/ThirdPartyNotices.txt").write_text("\n\n".join(out), encoding="utf8")
