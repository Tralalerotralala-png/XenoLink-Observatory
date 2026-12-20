"""Collect license texts from the Windows build environment."""
from importlib.metadata import distribution
from pathlib import Path
import sys

prefix = Path(sys.base_prefix)
tk_candidates = [prefix / "tcl/tk9.0/demos/license.terms", *sorted(prefix.glob("tcl/tk*/demos/license.terms"))]
tk_license = next((p for p in tk_candidates if p.is_file()), None)
out = ["XenoLink Observatory | Windows distribution", Path("LICENSE").read_text(encoding="utf8")]
sources = [("Python " + sys.version.split()[0], prefix / "LICENSE.txt")]
if tk_license is not None:
    sources.append(("Tcl/Tk", tk_license))
for name, path in sources:
    out.extend([name, path.read_text(encoding="utf8")])
for name in ["pillow", "psutil", "numpy", "h5py", "hdf5plugin", "pyinstaller", "packaging"]:
    package = distribution(name)
    out.append(f"{name} {package.version}")
    for f in sorted(package.files or []):
        if ".dist-info/" in str(f) and ("licen" in f.name.lower() or "copying" in f.name.lower()):
            out.extend([str(f), f.locate().read_text(encoding="utf8", errors="replace")])
out.append("HDF5 filter credits and individual license references\n"
           "https://github.com/silx-kit/hdf5plugin/blob/v7.1.0/doc/information.rst")
Path("dist/ThirdPartyNotices.txt").write_text("\n\n".join(out), encoding="utf8")
