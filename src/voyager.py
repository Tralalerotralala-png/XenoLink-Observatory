"""Replay the pinned Berkeley Voyager 1 observation only."""

import hashlib, io, sys, urllib.request
import h5py, hdf5plugin, numpy as np

url = "https://raw.githubusercontent.com/UCBerkeleySETI/turbo_seti/3bf61691ca1e6a4cafe773613a760662404ae5c3/voyager_test/Voyager1.single_coarse.fine_res.h5"


def replay(args):
    if len(args) > 1:
        raise ValueError("Expected at most one Voyager archive")
    with (
        open(args[0], "rb") if args else urllib.request.urlopen(url, timeout=30)
    ) as stream:
        raw = stream.read(50549228)
    if (
        hashlib.sha256(raw).hexdigest()
        != "c9a9a54f4140e3754ffb2455fae4eeb2eb70c8207123116ee953e4fce15c36ac"
    ):
        raise ValueError("Unexpected Voyager archive digest. Analysis stopped.")
    with h5py.File(io.BytesIO(raw), "r") as archive:
        data = archive["data"]
        a = data.attrs
        power = data[:, 0, :]
        center = power.shape[1] // 2
        power[:, center - 2 : center + 3] = np.nan
        peaks = np.nanargmax(power, axis=1)
        hz = (a["fch1"] + peaks * a["foff"]) * 1e6
        seconds = np.arange(len(peaks)) * a["tsamp"]
        slope, intercept = np.polyfit(seconds, hz, 1)
        residual = np.max(np.abs(hz - intercept - slope * seconds))
        return (
            f"Archived {a['source_name']} | MJD {a['tstart']} | {power.shape} | 5 center bins masked\n"
            f"{len(peaks) * a['tsamp']:.2f} s, peak bins {peaks[0]} to {peaks[-1]}, first {hz[0] / 1e6:.9f} MHz, drift {slope:.5f} Hz/s, max residual {residual:.2f} Hz\n"
            "Known spacecraft reference only. No independent confirmation or transmission."
        )


if __name__ == "__main__":
    print(replay(sys.argv[1:]))
