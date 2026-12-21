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


def _track_drifting_signal(power, fch1, foff, tsamp):
    """Find the strongest linearly drifting narrowband track across a 2D waterfall.

    Uses the fast per-row argmax path when a single dominant carrier tracks cleanly,
    and falls back to a multi-peak de-drifting trajectory search when strong RFI or
    multiple signals cause single-bin argmax to jump between unrelated frequencies.
    """
    n_rows, n_chans = power.shape
    seconds = np.arange(n_rows, dtype=np.float64) * tsamp
    foff_hz = foff * 1e6

    peaks = np.nanargmax(power, axis=1)
    hz = (fch1 + peaks * foff) * 1e6
    if n_rows < 2:
        return peaks, hz, 0.0, 0.0, "single-row"

    slope, intercept = np.polyfit(seconds, hz, 1)
    residual = float(np.max(np.abs(hz - intercept - slope * seconds)))
    clean_tol_hz = max(3.0 * abs(foff_hz), 15.0)
    if residual <= clean_tol_hz:
        return peaks, hz, float(slope), residual, "direct-argmax"

    # Multi-signal / RFI fallback: normalize each row to SNR and score linear tracks
    # seeded by the top-K local peaks in the first and last rows.
    row_med = np.nanmedian(power, axis=1, keepdims=True)
    row_mad = np.nanmedian(np.abs(power - row_med), axis=1, keepdims=True)
    row_scale = np.where(row_mad > 0.0, row_mad * 1.4826, 1.0)
    snr = np.nan_to_num((power - row_med) / row_scale, nan=-1e9)

    def _top_peaks_nms(row_snr, max_peaks=32, min_sep=8):
        pool_k = min(max_peaks * 12, row_snr.shape[0])
        cand = np.argpartition(row_snr, -pool_k)[-pool_k:]
        order = cand[np.argsort(row_snr[cand])[::-1]]
        chosen = []
        for idx in order:
            idx_i = int(idx)
            if all(abs(idx_i - prev) >= min_sep for prev in chosen):
                chosen.append(idx_i)
                if len(chosen) >= max_peaks:
                    break
        return chosen if chosen else [int(np.argmax(row_snr))]

    top_first = _top_peaks_nms(snr[0], max_peaks=min(32, n_chans), min_sep=8)
    top_last = _top_peaks_nms(snr[-1], max_peaks=min(32, n_chans), min_sep=8)
    t_frac = np.linspace(0.0, 1.0, n_rows)
    total_span_s = max(float(seconds[-1] - seconds[0]), 1e-6)
    max_drift_bins = (
        int(np.ceil((50.0 * total_span_s) / abs(foff_hz))) + 2
        if abs(foff_hz) > 1e-9
        else n_chans
    )

    best_score = -np.inf
    best_bins = peaks
    for b0 in top_first:
        for b1 in top_last:
            if abs(b1 - b0) > max_drift_bins:
                continue
            interp = np.rint(b0 + (b1 - b0) * t_frac).astype(np.int64)
            interp = np.clip(interp, 0, n_chans - 1)
            # Allow ±1 bin local refinement per row along the candidate track.
            refined = np.empty(n_rows, dtype=np.int64)
            score = 0.0
            for r in range(n_rows):
                lo = max(0, int(interp[r]) - 1)
                hi = min(n_chans, int(interp[r]) + 2)
                local_off = int(np.argmax(snr[r, lo:hi]))
                b = lo + local_off
                refined[r] = b
                score += float(snr[r, b])
            if score > best_score:
                best_score = score
                best_bins = refined

    hz = (fch1 + best_bins * foff) * 1e6
    slope, intercept = np.polyfit(seconds, hz, 1)
    residual = float(np.max(np.abs(hz - intercept - slope * seconds)))
    return best_bins, hz, float(slope), residual, "dedrift-track"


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
            raw = stream.read(50549228 + 1)
        if len(raw) > 50549228:
            raise ValueError("Remote Voyager archive exceeded expected size.")
        expected_sha = expected_sha or VOYAGER_SHA256
    else:
        with open(file_path, "rb") as stream:
            raw = stream.read(MAX_ARCHIVE_BYTES + 1)
        if len(raw) > MAX_ARCHIVE_BYTES:
            raise ValueError(
                f"HDF5 file '{file_path}' exceeds the {MAX_ARCHIVE_BYTES // (1024 * 1024)} MiB safety limit."
            )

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

        fch1 = float(a.get("fch1", 0.0))
        foff = float(a.get("foff", 0.0))
        tsamp = float(a.get("tsamp", 1.0))
        src = a.get("source_name", "UNKNOWN")
        if isinstance(src, bytes):
            src = src.decode("utf-8", errors="replace")
        tstart = a.get("tstart", "N/A")

        peaks, hz, slope, residual, mode = _track_drifting_signal(power, fch1, foff, tsamp)

        note = (
            "Known Voyager 1 calibration fixture (SHA-256 verified). No independent confirmation."
            if actual_sha == VOYAGER_SHA256
            else f"Local HDF5 filterbank analysis ({mode}) | SHA-256 {actual_sha[:16]}..."
        )
        return (
            f"Filterbank {src} | MJD {tstart} | {power.shape} | {mask_center} center bins masked\n"
            f"{len(peaks) * tsamp:.2f} s, peak bins {peaks[0]} to {peaks[-1]}, "
            f"first {hz[0] / 1e6:.9f} MHz, drift {slope:.5f} Hz/s, max residual {residual:.2f} Hz\n"
            f"{note}"
        )


if __name__ == "__main__":
    print(replay(sys.argv[1:]))
