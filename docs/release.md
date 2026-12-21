**Dedicated software built to probe for alien, extraterrestrial, and otherworldly contact—without fooling yourself.**

This first release of XenoLink Observatory brings radio signal analysis, sky observations and random-bit experiments together on your computer. Start with six live NOAA and NASA space-weather feeds, then replay the Voyager 1 recording to see how a known spacecraft signal drifts across frequencies.

## Standalone desktop downloads

Both desktop builds include the Rust engine, Python, Tk and HDF5 support. No separate Python installation is required.

- **[Windows x64 · XenoLink.exe](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.2/XenoLink.exe)** — save the unsigned executable in a permanent folder and double-click it.
- **[Linux x86_64 · tar.gz](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.2/xenolink-linux-x86_64.tar.gz)** — extract the archive on a desktop Linux system and run the capitalized `XenoLink` launcher. Built on Ubuntu 22.04 for glibc-based systems.

```sh
tar -xzf xenolink-linux-x86_64.tar.gz
./xenolink-linux-x86_64/XenoLink
```

The Linux archive also includes the lowercase `xenolink` CLI. A [Windows CLI ZIP](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.2/xenolink-cli-windows-x86_64.zip) is available separately. Check your download against [SHA256SUMS.txt](https://github.com/Tralalerotralala-png/XenoLink-Observatory/releases/download/v0.6.2/SHA256SUMS.txt).

## Inside the observatory

Choose a duration in the Operations Deck and click **Run Sun Watch**. Switch between **Sun** and **Globe** without stopping the monitor. The globe is mostly decorative. Its pins mark feed locations and observatory landmarks. The Sun view displays the saved NASA image, its file time and a freshness label.

![Sun Watch](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.2/docs/sun.png)

![Geoscape and the operations deck](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.2/docs/geoscape.png)

Review solar X-ray flux, geomagnetic conditions and imagery side by side. The monitor labels repeated and stale observations and saves sessions locally.

![Saved solar observations](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.2/docs/solar.png)

Solar imagery courtesy of NASA/SDO and the AIA science team. Space-weather measurements from NOAA SWPC.

![Voyager 1 carrier drift analysis](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.2/docs/voyager.png)

Analyze HDF5 waterfalls or connect your own radio receiver and aircraft tracker. The Voyager observation is a calibration reference. The public feeds alone cannot establish extraterrestrial contact.

![Offline simulation results](https://raw.githubusercontent.com/Tralalerotralala-png/XenoLink-Observatory/v0.6.2/docs/demo.png)

Synthetic benchmarks have dedicated controls. Use them to test the filters without hardware.

[User guide](https://github.com/Tralalerotralala-png/XenoLink-Observatory/blob/v0.6.2/README.md) · [Build instructions](https://github.com/Tralalerotralala-png/XenoLink-Observatory/blob/v0.6.2/docs/build.md) · [Verification and limitations](https://github.com/Tralalerotralala-png/XenoLink-Observatory/blob/v0.6.2/docs/review.md)
