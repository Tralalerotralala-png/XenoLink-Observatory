"""Analyze Blimpy/TurboSETI HDF5 filterbank waterfalls (or replay the pinned Berkeley Voyager 1 calibration fixture)."""

import hashlib
import io
import sys
import urllib.request
import h5py
import hdf5plugin  # noqa: F401 - registers compressed HDF5 filters
import numpy as np

VOYAGER_URL = (
    "https://raw.githubusercontent.com/UCBerkeleySETI/turbo_seti/"
    "3bf61691ca1e6a4cafe773613a760662404ae5c3/voyager_test/"
    "Voyager1.single_coarse.fine_res.h5"
)
VOYAGER_SHA256 = "c9a9a54f4140e3754ffb2455fae4eeb2eb70c8207123116ee953e4fce15c36ac"
MAX_ARCHIVE_BYTES = 512 * 1024 * 1024


def replay(args):
    file_path = None
    expected_sha = None
    mask_center = 5

    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--verify-voyager":
            expected_sha = VOYAGER_SHA256
        elif arg == "--verify-sha256" and i + 1 < len(args):
            i += 1
            expected_sha = args[i].strip().lower()
        elif arg == "--mask-center" and i + 1 < len(args):
            i += 1
            mask_center = max(0, int(args[i]))
        elif arg.startswith("--"):
            raise ValueError(f"Unknown option: {arg}")
        elif file_path is None:
            file_path = arg
        else:
            raise ValueError("Expected at most one HDF5 filterbank file")
        i += 1

    using_default_download = file_path is None
    if using_default_download:
        with urllib.request.urlopen(VOYAGER_URL, timeout=30) as stream:
            raw = stream.read(50549228)
        expected_sha = expected_sha or VOYAGER_SHA256
    else:
        with open(file_path, "rb") as stream:
            raw = stream.read(MAX_ARCHIVE_BYTES)

    actual_sha = hashlib.sha256(raw).hexdigest()
    if expected_sha and actual_sha != expected_sha:
        raise ValueError(
            f"HDF5 SHA-256 mismatch (got {actual_sha[:12]}..., expected {expected_sha[:12]}...). Analysis stopped."
        )

    with h5py.File(io.BytesIO(raw), "r") as archive:
        if "data" not in archive:
            raise ValueError("HDF5 archive is missing required 'data' dataset.")
        data = archive["data"]
        a = data.attrs
        if data.ndim == 3:
            power = np.array(data[:, 0, :], dtype=np.float64)
        elif data.ndim == 2:
            power = np.array(data[:, :], dtype=np.float64)
        else:
            raise ValueError(f"Unsupported HDF5 'data' shape: {data.shape}")
        if power.ndim != 2 or power.shape[0] < 1 or power.shape[1] < 1:
            raise ValueError(f"Invalid filterbank waterfall shape: {power.shape}")
        if mask_center > 0 and power.shape[1] > mask_center:
            center = power.shape[1] // 2
            half = mask_center // 2
            power[:, center - half : center - half + mask_center] = np.nan
        peaks = np.nanargmax(power, axis=1)
        fch1 = float(a.get("fch1", 0.0))
        foff = float(a.get("foff", 0.0))
        tsamp = float(a.get("tsamp", 1.0))
        src = a.get("source_name", "UNKNOWN")
        if isinstance(src, bytes):
            src = src.decode("utf-8", errors="replace")
        tstart = a.get("tstart", "N/A")
        hz = (fch1 + peaks * foff) * 1e6
        seconds = np.arange(len(peaks), dtype=np.float64) * tsamp
        if len(peaks) >= 2:
            slope, intercept = np.polyfit(seconds, hz, 1)
            residual = float(np.max(np.abs(hz - intercept - slope * seconds)))
        else:
            slope, residual = 0.0, 0.0

        note = (
            "Known Voyager 1 calibration fixture (SHA-256 verified). No independent confirmation."
            if actual_sha == VOYAGER_SHA256
            else f"Local HDF5 filterbank analysis | SHA-256 {actual_sha[:16]}..."
        )
        return (
            f"Filterbank {src} | MJD {tstart} | {power.shape} | {mask_center} center bins masked\n"
            f"{len(peaks) * tsamp:.2f} s, peak bins {peaks[0]} to {peaks[-1]}, "
            f"first {hz[0] / 1e6:.9f} MHz, drift {slope:.5f} Hz/s, max residual {residual:.2f} Hz\n"
            f"{note}"
        )


if __name__ == "__main__":
    print(replay(sys.argv[1:]))
