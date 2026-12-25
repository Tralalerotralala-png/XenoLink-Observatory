//! Hardware drivers, OS/device entropy readers, live ADS-B client, waterfall FFT DSP, and CSV/IQ parsers.
//!
//! Pure `std` Rust with zero external crate dependencies.

use crate::conjectures::{
    BellChshTrial, FieldObservationInput, HighResSource, ObserverBiometrics, SkyTelemetryFrame,
};
use crate::medium_hal::{ChannelCategory, HalError, TransmissionReceipt, TransportChannel};
use crate::protocol_v2::{
    EnvironmentalSnapshot, NarrowbandHit, SensorModality, SensorTrigger, SightlineRay,
    VoltagePostageStamp,
};
use crate::rosetta_compiler::RosettaCompiler;
use std::f64::consts::PI;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

const DEFAULT_IO_TIMEOUT: Duration = Duration::from_secs(5);

// ============================================================================
// OS & Hardware Device Entropy Readers
// ============================================================================

/// Reads cryptographically strong random bytes from the OS CSPRNG.
/// Uses `BCryptGenRandom` on Windows and `/dev/urandom` on Unix.
pub fn read_os_entropy(buf: &mut [u8]) -> Result<(), String> {
    if buf.is_empty() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut core::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        let len = u32::try_from(buf.len()).map_err(|_| "entropy buffer exceeds u32".to_string())?;
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                len,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status != 0 {
            return Err(format!("BCryptGenRandom failed with NTSTATUS 0x{status:08X}"));
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        let mut f = File::open("/dev/urandom").map_err(|e| format!("open /dev/urandom: {e}"))?;
        f.read_exact(buf)
            .map_err(|e| format!("read /dev/urandom: {e}"))
    }
    #[cfg(not(any(windows, unix)))]
    {
        Err("OS CSPRNG not supported on this platform".to_string())
    }
}

/// Reads raw bytes from a hardware RNG/QRNG device path (e.g. `/dev/ttyUSB0`, `/dev/hwrng`, or capture file).
pub fn read_device_entropy(path: &Path, buf: &mut [u8]) -> Result<(), String> {
    if buf.is_empty() {
        return Ok(());
    }
    let mut file = File::open(path)
        .map_err(|e| format!("cannot open entropy device '{}': {e}", path.display()))?;
    file.read_exact(buf)
        .map_err(|e| format!("cannot read {} bytes from '{}': {e}", buf.len(), path.display()))
}

// ============================================================================
// RTL-TCP SDR Client (real rtl_tcp wire protocol)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RtlTcpHeader {
    pub tuner_type: u32,
    pub gain_count: u32,
}

/// Real `rtl_tcp` client over `std::net::TcpStream`.
/// Supports standard 12-byte `RTL0` handshake, 5-byte big-endian tuning commands,
/// and interleaved unsigned 8-bit (`cu8`) I/Q streaming.
pub struct RtlTcpRadioDriver {
    stream: TcpStream,
    pub header: RtlTcpHeader,
    pub center_freq_hz: u32,
    pub sample_rate_hz: u32,
}

impl RtlTcpRadioDriver {
    pub fn connect(addr: &str, timeout: Duration) -> Result<Self, String> {
        let sock_addr = addr
            .to_socket_addrs()
            .map_err(|e| format!("resolve rtl_tcp '{addr}': {e}"))?
            .next()
            .ok_or_else(|| format!("no socket address found for '{addr}'"))?;
        let stream = TcpStream::connect_timeout(&sock_addr, timeout)
            .map_err(|e| format!("connect rtl_tcp '{addr}': {e}"))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

        let mut hdr = [0u8; 12];
        let mut reader = &stream;
        reader
            .read_exact(&mut hdr)
            .map_err(|e| format!("read rtl_tcp header: {e}"))?;
        if &hdr[0..4] != b"RTL0" {
            return Err("invalid rtl_tcp header magic (expected 'RTL0')".to_string());
        }
        let tuner_type = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]);
        let gain_count = u32::from_be_bytes([hdr[8], hdr[9], hdr[10], hdr[11]]);

        Ok(Self {
            stream,
            header: RtlTcpHeader {
                tuner_type,
                gain_count,
            },
            center_freq_hz: 0,
            sample_rate_hz: 0,
        })
    }

    fn send_cmd(&mut self, opcode: u8, param: u32) -> Result<(), String> {
        let p = param.to_be_bytes();
        let pkt = [opcode, p[0], p[1], p[2], p[3]];
        self.stream
            .write_all(&pkt)
            .map_err(|e| format!("rtl_tcp cmd 0x{opcode:02X} failed: {e}"))
    }

    /// Sets center frequency in Hz (`0x01`).
    pub fn set_frequency_hz(&mut self, freq_hz: u32) -> Result<(), String> {
        self.send_cmd(0x01, freq_hz)?;
        self.center_freq_hz = freq_hz;
        Ok(())
    }

    /// Sets sample rate in Hz (`0x02`).
    pub fn set_sample_rate_hz(&mut self, rate_hz: u32) -> Result<(), String> {
        self.send_cmd(0x02, rate_hz)?;
        self.sample_rate_hz = rate_hz;
        Ok(())
    }

    /// Sets gain mode (`0x03`): `0` = auto, `1` = manual.
    pub fn set_gain_mode(&mut self, manual: bool) -> Result<(), String> {
        self.send_cmd(0x03, u32::from(manual))
    }

    /// Sets manual tuner gain in tenths of a dB (`0x04`).
    pub fn set_gain(&mut self, tenth_db: u32) -> Result<(), String> {
        self.send_cmd(0x04, tenth_db)
    }

    /// Captures `n_samples` interleaved `cu8` I/Q pairs normalized to `[-1.0, 1.0]`.
    pub fn capture_iq_samples(&mut self, n_samples: usize) -> Result<Vec<(f64, f64)>, String> {
        let n_bytes = n_samples
            .checked_mul(2)
            .ok_or_else(|| "sample count overflow".to_string())?;
        let mut raw = vec![0u8; n_bytes];
        self.stream
            .read_exact(&mut raw)
            .map_err(|e| format!("read rtl_tcp IQ stream: {e}"))?;
        Ok(cu8_bytes_to_iq(&raw))
    }
}

impl TransportChannel for RtlTcpRadioDriver {
    fn name(&self) -> &str {
        "RtlTcpSDR"
    }

    fn category(&self) -> ChannelCategory {
        ChannelCategory::Astrophysical
    }

    fn transmit(&mut self, _bits: &[bool]) -> Result<TransmissionReceipt, HalError> {
        Err(HalError::ReceiveOnlyChannel("RtlTcpSDR"))
    }

    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError> {
        let mut buf = vec![0u8; sample_bytes];
        self.stream
            .read_exact(&mut buf)
            .map_err(|e| HalError::Io(format!("rtl_tcp receive: {e}")))?;
        Ok(buf)
    }
}

/// Converts raw interleaved unsigned 8-bit I/Q bytes (`cu8`) into normalized floats.
pub fn cu8_bytes_to_iq(raw: &[u8]) -> Vec<(f64, f64)> {
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|c| {
            (
                (f64::from(c[0]) - 127.5) / 127.5,
                (f64::from(c[1]) - 127.5) / 127.5,
            )
        })
        .collect()
}

/// Runs a Hann-windowed radix-2 complex FFT over captured IQ samples (using multi-slice
/// waterfall integration when `iq.len() >= 2 * fft_size`), removes DC offset, masks bin 0,
/// and estimates **per-peak linear Doppler drift** across time slices.
pub fn extract_waterfall_hits(
    iq: &[(f64, f64)],
    center_freq_mhz: f64,
    sample_rate_hz: f64,
    min_snr: f64,
    requested_fft_size: usize,
) -> (Vec<NarrowbandHit>, VoltagePostageStamp) {
    if iq.len() < 8 || sample_rate_hz <= 0.0 {
        return (
            Vec::new(),
            VoltagePostageStamp {
                hit_id: "IQ-EMPTY".into(),
                center_freq_mhz,
                channel_bw_hz: 0.0,
                sample_count: 0,
                iq_samples: Vec::new(),
            },
        );
    }

    let capped_req = requested_fft_size.clamp(8, 262_144);
    let max_fit = iq.len().min(capped_req);
    let fft_n = 1usize << (usize::BITS - 1 - max_fit.leading_zeros());
    let num_slices = (iq.len() / fft_n).clamp(1, 64);
    let total_used = fft_n * num_slices;
    let bin_bw_hz = sample_rate_hz / (fft_n as f64);
    let slice_dt_s = (fft_n as f64) / sample_rate_hz;

    // Precompute Hann window once for all slices.
    let denom = (fft_n - 1).max(1) as f64;
    let window: Vec<f64> = (0..fft_n)
        .map(|t| 0.5 * (1.0 - (2.0 * PI * (t as f64) / denom).cos()))
        .collect();

    // Compute power spectra for each time slice (with DC mean subtraction).
    let mut slice_powers: Vec<Vec<f64>> = Vec::with_capacity(num_slices);
    let mut mean_power = vec![0.0f64; fft_n];

    for s in 0..num_slices {
        let seg = &iq[s * fft_n..(s + 1) * fft_n];
        let mut sum_re = 0.0;
        let mut sum_im = 0.0;
        for &(re, im) in seg {
            sum_re += re;
            sum_im += im;
        }
        let inv = 1.0 / (fft_n as f64);
        let mean_re = sum_re * inv;
        let mean_im = sum_im * inv;

        let mut buf: Vec<(f64, f64)> = seg
            .iter()
            .zip(window.iter())
            .map(|(&(re, im), &w)| ((re - mean_re) * w, (im - mean_im) * w))
            .collect();
        fft_radix2(&mut buf);

        let mut pwr = Vec::with_capacity(fft_n);
        for (k, &(re, im)) in buf.iter().enumerate() {
            let p = re * re + im * im;
            pwr.push(p);
            mean_power[k] += p;
        }
        slice_powers.push(pwr);
    }

    for p in &mut mean_power {
        *p /= num_slices as f64;
    }

    // Mask DC spike bin (k == 0) using neighbor average so LO leakage never dominates.
    if fft_n >= 4 {
        mean_power[0] = 0.5 * (mean_power[1] + mean_power[fft_n - 1]);
    }

    let mut sorted = mean_power.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2].max(1e-18);

    // Robust MAD noise scale (consistent with Gaussian standard deviation via 1.4826 * MAD).
    let mut abs_devs: Vec<f64> = mean_power.iter().map(|&v| (v - median).abs()).collect();
    abs_devs.sort_by(|a, b| a.total_cmp(b));
    let mad = abs_devs[abs_devs.len() / 2];
    let noise_sigma = (1.4826 * mad).max(median * 0.25).max(1e-18);

    let mut hits = Vec::new();
    for k in 1..fft_n {
        let p = mean_power[k];
        let prev = mean_power[(k + fft_n - 1) % fft_n];
        let next = mean_power[(k + 1) % fft_n];
        let snr = ((p - median) / noise_sigma).max(0.0);
        if snr >= min_snr && p >= prev && p >= next {
            // Parabolic sub-bin interpolation on the mean spectrum for accurate center frequency.
            let delta = parabolic_peak_offset(prev, p, next);
            let signed_k = if k <= fft_n / 2 {
                k as f64
            } else {
                (k as f64) - (fft_n as f64)
            };
            let freq_hz = center_freq_mhz * 1e6 + (signed_k + delta) * bin_bw_hz;

            let drift_hz_per_s = if num_slices >= 2 {
                estimate_bin_drift_across_slices(&slice_powers, k, bin_bw_hz, slice_dt_s)
            } else {
                estimate_single_slice_drift_fft(&iq[..fft_n], k, sample_rate_hz)
            };

            hits.push(NarrowbandHit {
                id: format!("SDR-BIN-{k}"),
                freq_mhz: freq_hz / 1e6,
                bandwidth_hz: bin_bw_hz,
                drift_hz_per_s,
                snr,
                seen_in_on_source: true,
                seen_in_off_source: false,
            });
        }
    }
    hits.sort_by(|a, b| b.snr.total_cmp(&a.snr));

    let stamp_id = hits
        .first()
        .map(|h| h.id.clone())
        .unwrap_or_else(|| "IQ-STAMP".into());
    let stamp = VoltagePostageStamp {
        hit_id: stamp_id,
        center_freq_mhz,
        channel_bw_hz: bin_bw_hz,
        sample_count: total_used,
        iq_samples: iq[..total_used.min(64)]
            .iter()
            .map(|&(re, im)| (re as f32, im as f32))
            .collect(),
    };
    (hits, stamp)
}

/// Backward-compatible single-call narrowband extractor (auto-selects up to 65,536-pt FFT).
pub fn extract_narrowband_hits(
    iq: &[(f64, f64)],
    center_freq_mhz: f64,
    sample_rate_hz: f64,
    min_snr: f64,
) -> (Vec<NarrowbandHit>, VoltagePostageStamp) {
    extract_waterfall_hits(iq, center_freq_mhz, sample_rate_hz, min_snr, 65_536)
}

fn parabolic_peak_offset(prev: f64, center: f64, next: f64) -> f64 {
    let a = prev.max(1e-30).ln();
    let b = center.max(1e-30).ln();
    let c = next.max(1e-30).ln();
    let denom = a - 2.0 * b + c;
    if denom.abs() < 1e-12 {
        0.0
    } else {
        (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
    }
}

/// Tracks a specific peak bin `center_k` across waterfall time slices using a local
/// search window and fits a linear slope (Hz/s) via ordinary least squares.
fn estimate_bin_drift_across_slices(
    slices: &[Vec<f64>],
    center_k: usize,
    bin_bw_hz: f64,
    slice_dt_s: f64,
) -> f64 {
    let m = slices.len();
    if m < 2 || slice_dt_s <= 0.0 {
        return 0.0;
    }
    let n = slices[0].len();
    let search_radius: isize = 4;

    let mut sum_t = 0.0;
    let mut sum_f = 0.0;
    let mut sum_tt = 0.0;
    let mut sum_tf = 0.0;

    for (s_idx, pwr) in slices.iter().enumerate() {
        let mut best_off = 0isize;
        let mut best_p = -1.0f64;
        for off in -search_radius..=search_radius {
            let idx = ((center_k as isize + off).rem_euclid(n as isize)) as usize;
            if pwr[idx] > best_p {
                best_p = pwr[idx];
                best_off = off;
            }
        }
        let k_best = ((center_k as isize + best_off).rem_euclid(n as isize)) as usize;
        let sub = parabolic_peak_offset(
            pwr[(k_best + n - 1) % n],
            pwr[k_best],
            pwr[(k_best + 1) % n],
        );
        let t = (s_idx as f64) * slice_dt_s;
        let f_rel = (best_off as f64 + sub) * bin_bw_hz;
        sum_t += t;
        sum_f += f_rel;
        sum_tt += t * t;
        sum_tf += t * f_rel;
    }

    let mf = m as f64;
    let den = mf * sum_tt - sum_t * sum_t;
    if den.abs() < 1e-18 {
        0.0
    } else {
        (mf * sum_tf - sum_t * sum_f) / den
    }
}

/// Fast O(N log N) two-half drift estimator used when only a single FFT slice is available.
fn estimate_single_slice_drift_fft(
    iq: &[(f64, f64)],
    center_k: usize,
    sample_rate_hz: f64,
) -> f64 {
    let half = iq.len() / 2;
    if half < 8 || !half.is_power_of_two() || sample_rate_hz <= 0.0 {
        return 0.0;
    }
    let dt = (half as f64) / sample_rate_hz;
    let bin_bw = sample_rate_hz / (half as f64);
    let approx_k = (center_k / 2).min(half - 1);

    let peak_near = |slice: &[(f64, f64)]| -> f64 {
        let mut buf: Vec<(f64, f64)> = slice.to_vec();
        fft_radix2(&mut buf);
        let pwr: Vec<f64> = buf.iter().map(|&(r, i)| r * r + i * i).collect();
        let mut best_k = approx_k;
        let mut best_p = -1.0f64;
        for off in -2isize..=2isize {
            let idx = ((approx_k as isize + off).rem_euclid(half as isize)) as usize;
            if pwr[idx] > best_p {
                best_p = pwr[idx];
                best_k = idx;
            }
        }
        let sub = parabolic_peak_offset(
            pwr[(best_k + half - 1) % half],
            pwr[best_k],
            pwr[(best_k + 1) % half],
        );
        let signed = if best_k <= half / 2 {
            best_k as f64
        } else {
            (best_k as f64) - (half as f64)
        };
        signed + sub
    };

    let f1 = peak_near(&iq[..half]);
    let f2 = peak_near(&iq[half..half * 2]);
    ((f2 - f1) * bin_bw) / dt
}

/// In-place iterative radix-2 Cooley-Tukey FFT (`buf.len()` must be a power of two).
pub fn fft_radix2(buf: &mut [(f64, f64)]) {
    let n = buf.len();
    if n <= 1 {
        return;
    }
    // Bit-reversal permutation.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    // Butterfly stages.
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * PI / (len as f64);
        let (wlen_im, wlen_re) = ang.sin_cos();
        let half = len / 2;
        for chunk in buf.chunks_exact_mut(len) {
            let (mut w_re, mut w_im) = (1.0, 0.0);
            for k in 0..half {
                let (u_re, u_im) = chunk[k];
                let (v_re_raw, v_im_raw) = chunk[k + half];
                let v_re = v_re_raw * w_re - v_im_raw * w_im;
                let v_im = v_re_raw * w_im + v_im_raw * w_re;
                chunk[k] = (u_re + v_re, u_im + v_im);
                chunk[k + half] = (u_re - v_re, u_im - v_im);
                let next_w_re = w_re * wlen_re - w_im * wlen_im;
                let next_w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_w_re;
                w_im = next_w_im;
            }
        }
        len <<= 1;
    }
}

// ============================================================================
// Bidirectional TCP Optical / Serial Bridge Transceiver
// ============================================================================

/// Real bidirectional TCP driver for an optical/photodiode transceiver or `ser2net` serial bridge.
pub struct TcpOpticalTransceiver {
    stream: TcpStream,
    pub label: String,
}

impl TcpOpticalTransceiver {
    pub fn connect(addr: &str, timeout: Duration) -> Result<Self, String> {
        let sock_addr = addr
            .to_socket_addrs()
            .map_err(|e| format!("resolve optical transceiver '{addr}': {e}"))?
            .next()
            .ok_or_else(|| format!("no socket address found for '{addr}'"))?;
        let stream = TcpStream::connect_timeout(&sock_addr, timeout)
            .map_err(|e| format!("connect optical transceiver '{addr}': {e}"))?;
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));
        Ok(Self {
            stream,
            label: addr.to_string(),
        })
    }

    /// Reads up to `max_bytes` available from the peer within the socket read timeout
    /// (returns empty `Vec` on timeout/EOF without failing).
    pub fn receive_available(&mut self, max_bytes: usize) -> Vec<u8> {
        let mut buf = vec![0u8; max_bytes];
        match self.stream.read(&mut buf) {
            Ok(n) => {
                buf.truncate(n);
                buf
            }
            Err(_) => Vec::new(),
        }
    }
}

impl TransportChannel for TcpOpticalTransceiver {
    fn name(&self) -> &str {
        "TcpOpticalTransceiver"
    }

    fn category(&self) -> ChannelCategory {
        ChannelCategory::Astrophysical
    }

    fn transmit(&mut self, bits: &[bool]) -> Result<TransmissionReceipt, HalError> {
        if bits.is_empty() {
            return Err(HalError::EmptyTransmission);
        }
        let packed = RosettaCompiler::bits_to_bytes(bits);
        self.stream
            .write_all(&packed)
            .map_err(|e| HalError::Io(format!("optical transmit: {e}")))?;
        self.stream
            .flush()
            .map_err(|e| HalError::Io(format!("optical flush: {e}")))?;
        Ok(TransmissionReceipt {
            channel_name: self.name().to_string(),
            carrier_description: format!("TCP optical link ({})", self.label),
            bits_sent: bits.len(),
            bytes_emitted: packed.len(),
        })
    }

    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError> {
        let mut buf = vec![0u8; sample_bytes];
        self.stream
            .read_exact(&mut buf)
            .map_err(|e| HalError::Io(format!("optical receive: {e}")))?;
        Ok(buf)
    }
}

// ============================================================================
// File / OS Device Stream Channel
// ============================================================================

/// Real file or OS device path (`COMx`, `/dev/ttyUSB0`, named pipe, or capture file) channel.
pub struct FileStreamChannel {
    file: File,
    pub path_label: String,
    writable: bool,
}

impl FileStreamChannel {
    pub fn open_read(path: &Path) -> Result<Self, String> {
        let file = File::open(path)
            .map_err(|e| format!("open '{}' for read: {e}", path.display()))?;
        Ok(Self {
            file,
            path_label: path.display().to_string(),
            writable: false,
        })
    }

    pub fn open_read_write(path: &Path) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("open '{}' for read/write: {e}", path.display()))?;
        Ok(Self {
            file,
            path_label: path.display().to_string(),
            writable: true,
        })
    }
}

impl TransportChannel for FileStreamChannel {
    fn name(&self) -> &str {
        "FileStreamChannel"
    }

    fn category(&self) -> ChannelCategory {
        ChannelCategory::Astrophysical
    }

    fn transmit(&mut self, bits: &[bool]) -> Result<TransmissionReceipt, HalError> {
        if !self.writable {
            return Err(HalError::ReceiveOnlyChannel("FileStreamChannel"));
        }
        if bits.is_empty() {
            return Err(HalError::EmptyTransmission);
        }
        let packed = RosettaCompiler::bits_to_bytes(bits);
        self.file
            .write_all(&packed)
            .map_err(|e| HalError::Io(format!("file transmit: {e}")))?;
        self.file
            .flush()
            .map_err(|e| HalError::Io(format!("file flush: {e}")))?;
        Ok(TransmissionReceipt {
            channel_name: self.name().to_string(),
            carrier_description: format!("File/device stream ({})", self.path_label),
            bits_sent: bits.len(),
            bytes_emitted: packed.len(),
        })
    }

    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError> {
        let mut buf = vec![0u8; sample_bytes];
        self.file
            .read_exact(&mut buf)
            .map_err(|e| HalError::Io(format!("file receive: {e}")))?;
        Ok(buf)
    }
}

// ============================================================================
// Live dump1090 / readsb ADS-B Receiver Client + 3D Sightline Cone Veto
// ============================================================================

#[derive(Debug, Clone)]
pub struct AircraftTrack {
    pub hex: String,
    pub flight: Option<String>,
    pub lat_deg: Option<f64>,
    pub lon_deg: Option<f64>,
    pub alt_baro_m: Option<f64>,
    pub on_ground: bool,
}

/// Fetches parsed aircraft tracks from a local `dump1090` or `readsb` HTTP receiver
/// (e.g. `127.0.0.1:8080`, requesting `GET /data/aircraft.json`).
pub fn fetch_dump1090_aircraft(addr: &str) -> Result<Vec<AircraftTrack>, String> {
    let sock_addr = addr
        .to_socket_addrs()
        .map_err(|e| format!("resolve dump1090 '{addr}': {e}"))?
        .next()
        .ok_or_else(|| format!("no socket address found for '{addr}'"))?;
    let mut stream = TcpStream::connect_timeout(&sock_addr, DEFAULT_IO_TIMEOUT)
        .map_err(|e| format!("connect dump1090 '{addr}': {e}"))?;
    let _ = stream.set_read_timeout(Some(DEFAULT_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(DEFAULT_IO_TIMEOUT));

    let req = format!(
        "GET /data/aircraft.json HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|e| format!("send dump1090 request: {e}"))?;

    let mut response = String::new();
    stream
        .take(2 * 1024 * 1024)
        .read_to_string(&mut response)
        .map_err(|e| format!("read dump1090 response: {e}"))?;

    let (headers, body) = response
        .split_once("\r\n\r\n")
        .or_else(|| response.split_once("\n\n"))
        .ok_or_else(|| "invalid HTTP response from dump1090".to_string())?;
    let status_line = headers.lines().next().unwrap_or("");
    if !dump1090_http_status_is_ok(status_line) {
        return Err(format!("dump1090 returned non-200 HTTP status: '{status_line}'"));
    }

    parse_dump1090_json_tracks(body)
}

/// Accepts only an HTTP status line whose second token is exactly `200`.
/// Substring matches such as `HTTP/1.1 404 Not Found 200` are rejected.
fn dump1090_http_status_is_ok(status_line: &str) -> bool {
    let mut tokens = status_line.split_whitespace();
    match (tokens.next(), tokens.next()) {
        (Some(version), Some(code)) => version.starts_with("HTTP/") && code == "200",
        _ => false,
    }
}

/// Convenience wrapper returning total aircraft count from `dump1090`.
pub fn fetch_dump1090_adsb(addr: &str) -> Result<usize, String> {
    Ok(fetch_dump1090_aircraft(addr)?.len())
}

fn parse_dump1090_json_tracks(body: &str) -> Result<Vec<AircraftTrack>, String> {
    let key_idx = body
        .find("\"aircraft\"")
        .ok_or_else(|| "missing 'aircraft' array in dump1090 JSON".to_string())?;
    let after_key = &body[key_idx + "\"aircraft\"".len()..];
    let arr_start = after_key
        .find('[')
        .ok_or_else(|| "missing '[' for aircraft array".to_string())?;
    let bytes = &after_key.as_bytes()[arr_start..];

    let mut tracks = Vec::new();
    let mut depth = 0i32;
    let mut obj_start: Option<usize> = None;
    let mut in_str = false;
    let mut escape = false;

    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    obj_start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    if let Some(s) = obj_start.take() {
                        let obj = &after_key[arr_start + s..=arr_start + i];
                        if let Some(hex) = json_extract_str(obj, "hex") {
                            let flight = json_extract_str(obj, "flight").map(|f| f.trim().to_string());
                            let lat_deg = json_extract_f64(obj, "lat");
                            let lon_deg = json_extract_f64(obj, "lon");
                            let on_ground = json_extract_str(obj, "alt_baro")
                                .is_some_and(|s| s.eq_ignore_ascii_case("ground"));
                            let alt_ft = json_extract_f64(obj, "alt_baro")
                                .or_else(|| json_extract_f64(obj, "alt_geom"))
                                .or_else(|| json_extract_f64(obj, "altitude"));
                            let alt_baro_m = if on_ground {
                                Some(0.0)
                            } else {
                                alt_ft.map(|ft| ft * 0.3048)
                            };
                            tracks.push(AircraftTrack {
                                hex,
                                flight,
                                lat_deg,
                                lon_deg,
                                alt_baro_m,
                                on_ground,
                            });
                        }
                    }
                }
            }
            b']' if depth == 0 => break,
            _ => {}
        }
    }
    Ok(tracks)
}

fn json_extract_str(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let rest = obj[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn json_extract_f64(obj: &str, key: &str) -> Option<f64> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let rest = obj[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+' && c != 'e' && c != 'E')
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Checks whether any ADS-B aircraft track with 3D coordinates falls inside an angular cone
/// (`cone_deg`) around any observed `SightlineRay` from the station's geodetic position.
pub fn adsb_matches_sightline<'a>(
    tracks: &'a [AircraftTrack],
    station_lat_deg: f64,
    station_lon_deg: f64,
    station_alt_m: f64,
    rays: &[SightlineRay],
    cone_deg: f64,
) -> Option<(&'a AircraftTrack, f64)> {
    if rays.is_empty() {
        return None;
    }
    let cos_thresh = cone_deg.clamp(0.1, 90.0).to_radians().cos();
    let lat_rad = station_lat_deg.to_radians();
    let meters_per_deg_lat = 111_132.92;
    let meters_per_deg_lon = 111_412.84 * lat_rad.cos();

    let mut best_match: Option<(&'a AircraftTrack, f64)> = None;

    for tr in tracks {
        if tr.on_ground {
            continue;
        }
        let (Some(lat), Some(lon), Some(alt)) = (tr.lat_deg, tr.lon_deg, tr.alt_baro_m) else {
            continue;
        };
        let ac_enu = [
            (lon - station_lon_deg) * meters_per_deg_lon,
            (lat - station_lat_deg) * meters_per_deg_lat,
            alt - station_alt_m,
        ];

        for ray in rays {
            let v = [
                ac_enu[0] - ray.origin_enu_m[0],
                ac_enu[1] - ray.origin_enu_m[1],
                ac_enu[2] - ray.origin_enu_m[2],
            ];
            let v_norm = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let u = ray.unit_dir;
            let u_norm = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
            if v_norm < 1.0 || u_norm < 1e-12 {
                continue;
            }
            let dot = (v[0] * u[0] + v[1] * u[1] + v[2] * u[2]) / (v_norm * u_norm);
            if dot >= cos_thresh {
                let ang_deg = dot.clamp(-1.0, 1.0).acos().to_degrees();
                if best_match.is_none_or(|(_, best_ang)| ang_deg < best_ang) {
                    best_match = Some((tr, ang_deg));
                }
            }
        }
    }
    best_match
}

// ============================================================================
// Zero-Dependency CSV & IQ File Parsers
// ============================================================================

fn read_data_lines(path: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("read '{}': {e}", path.display()))?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect())
}

fn parse_bool(s: &str) -> Result<bool, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "y" => Ok(true),
        "false" | "0" | "no" | "n" => Ok(false),
        other => Err(format!("invalid boolean '{other}'")),
    }
}

fn parse_f64(s: &str, field: &str) -> Result<f64, String> {
    let v: f64 = s
        .trim()
        .parse()
        .map_err(|e| format!("invalid float for {field} ('{s}'): {e}"))?;
    if !v.is_finite() {
        return Err(format!("non-finite float for {field}"));
    }
    Ok(v)
}

fn is_header_row(line: &str) -> bool {
    line.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && line.contains(',')
}

/// Parses `id,freq_mhz,bandwidth_hz,drift_hz_per_s,snr,seen_in_on_source,seen_in_off_source`.
pub fn parse_narrowband_hits_csv(path: &Path) -> Result<Vec<NarrowbandHit>, String> {
    let lines = read_data_lines(path)?;
    let mut hits = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if idx == 0 && cols.get(1).is_some_and(|c| c.parse::<f64>().is_err()) {
            continue;
        }
        if cols.len() < 7 {
            return Err(format!(
                "hits CSV line {}: expected 7 columns, got {}",
                idx + 1,
                cols.len()
            ));
        }
        hits.push(NarrowbandHit {
            id: cols[0].to_string(),
            freq_mhz: parse_f64(cols[1], "freq_mhz")?,
            bandwidth_hz: parse_f64(cols[2], "bandwidth_hz")?,
            drift_hz_per_s: parse_f64(cols[3], "drift_hz_per_s")?,
            snr: parse_f64(cols[4], "snr")?,
            seen_in_on_source: parse_bool(cols[5])?,
            seen_in_off_source: parse_bool(cols[6])?,
        });
    }
    Ok(hits)
}

/// Loads a raw interleaved `cu8` IQ capture file and extracts narrowband hits using
/// multi-slice waterfall FFT with configurable `fft_size`.
pub fn parse_iq_cu8_file_with_fft(
    path: &Path,
    center_freq_mhz: f64,
    sample_rate_hz: f64,
    min_snr: f64,
    fft_size: usize,
) -> Result<(Vec<NarrowbandHit>, VoltagePostageStamp), String> {
    let raw = fs::read(path).map_err(|e| format!("read IQ file '{}': {e}", path.display()))?;
    let iq = cu8_bytes_to_iq(&raw);
    Ok(extract_waterfall_hits(
        &iq,
        center_freq_mhz,
        sample_rate_hz,
        min_snr,
        fft_size,
    ))
}

/// Loads a raw interleaved `cu8` IQ capture file with default 65,536-pt FFT.
pub fn parse_iq_cu8_file(
    path: &Path,
    center_freq_mhz: f64,
    sample_rate_hz: f64,
    min_snr: f64,
) -> Result<(Vec<NarrowbandHit>, VoltagePostageStamp), String> {
    parse_iq_cu8_file_with_fft(path, center_freq_mhz, sample_rate_hz, min_snr, 65_536)
}

fn parse_modality(s: &str) -> Result<SensorModality, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "optical" | "opticalvisible" => Ok(SensorModality::OpticalVisible),
        "thermal" | "thermallwir" | "lwir" => Ok(SensorModality::ThermalLwir),
        "radio" | "rf" | "radiobroadband1600mhz" => Ok(SensorModality::RadioBroadband1600Mhz),
        "mag" | "magnetometer" | "magnetometer3axis" => Ok(SensorModality::Magnetometer3Axis),
        "acoustic" | "infrasound" | "acousticinfrasonicultrasonic" => {
            Ok(SensorModality::AcousticInfrasonicUltrasonic)
        }
        "radiation" | "geiger" | "radiationgeigergamma" => Ok(SensorModality::RadiationGeigerGamma),
        "radar" | "passiveradar" => Ok(SensorModality::PassiveRadar),
        other => Err(format!("unknown sensor modality '{other}'")),
    }
}

/// Parses field telemetry CSV with tagged rows:
/// - `ray,east_m,north_m,up_m,az_deg,el_deg`
/// - `trigger,modality,timestamp_ns,sigma`
/// - `env,infrasound_db,co_ppm,mag_var_nt,lux,adsb_match,alpha`
pub fn parse_field_telemetry_csv(
    path: &Path,
) -> Result<(Vec<SightlineRay>, Vec<SensorTrigger>, EnvironmentalSnapshot), String> {
    let lines = read_data_lines(path)?;
    let mut rays = Vec::new();
    let mut triggers = Vec::new();
    let mut env = EnvironmentalSnapshot {
        infrasound_db_spl_1_20hz: 0.0,
        carbon_monoxide_ppm: 0.0,
        magnetic_variance_nt: 0.0,
        ambient_lux: 10.0,
        ads_b_transponder_match: false,
        spectral_subtraction_alpha: 1.0,
    };

    for (idx, line) in lines.iter().enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        match cols.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("kind") | Some("type") => continue,
            Some("ray") => {
                if cols.len() < 6 {
                    return Err(format!("telemetry line {}: ray needs 6 cols", idx + 1));
                }
                rays.push(SightlineRay::from_az_el(
                    [
                        parse_f64(cols[1], "east_m")?,
                        parse_f64(cols[2], "north_m")?,
                        parse_f64(cols[3], "up_m")?,
                    ],
                    parse_f64(cols[4], "az_deg")?,
                    parse_f64(cols[5], "el_deg")?,
                ));
            }
            Some("trigger") => {
                if cols.len() < 4 {
                    return Err(format!("telemetry line {}: trigger needs 4 cols", idx + 1));
                }
                let timestamp_ns: u128 = cols[2]
                    .parse()
                    .map_err(|e| format!("telemetry line {}: bad timestamp_ns: {e}", idx + 1))?;
                triggers.push(SensorTrigger {
                    modality: parse_modality(cols[1])?,
                    timestamp_ns,
                    sigma_above_baseline: parse_f64(cols[3], "sigma")?,
                });
            }
            Some("env") => {
                if cols.len() < 7 {
                    return Err(format!("telemetry line {}: env needs 7 cols", idx + 1));
                }
                env = EnvironmentalSnapshot {
                    infrasound_db_spl_1_20hz: parse_f64(cols[1], "infrasound_db")?,
                    carbon_monoxide_ppm: parse_f64(cols[2], "co_ppm")?,
                    magnetic_variance_nt: parse_f64(cols[3], "mag_var_nt")?,
                    ambient_lux: parse_f64(cols[4], "lux")?,
                    ads_b_transponder_match: parse_bool(cols[5])?,
                    spectral_subtraction_alpha: parse_f64(cols[6], "alpha")?,
                };
            }
            Some(other) => {
                return Err(format!("telemetry line {}: unknown row tag '{other}'", idx + 1));
            }
            None => {}
        }
    }
    Ok((rays, triggers, env))
}

/// Parses `a_basis,b_basis,outcome_a,outcome_b` (`basis` in `{0,1}`, `outcome` in `{-1,1}`).
pub fn parse_bell_trials_csv(path: &Path) -> Result<Vec<BellChshTrial>, String> {
    let lines = read_data_lines(path)?;
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx == 0 && is_header_row(line) {
            continue;
        }
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() < 4 {
            return Err(format!("bell CSV line {}: expected 4 columns", idx + 1));
        }
        let a_basis: u8 = cols[0].parse().map_err(|e| format!("bad a_basis: {e}"))?;
        let b_basis: u8 = cols[1].parse().map_err(|e| format!("bad b_basis: {e}"))?;
        let outcome_a: i8 = cols[2].parse().map_err(|e| format!("bad outcome_a: {e}"))?;
        let outcome_b: i8 = cols[3].parse().map_err(|e| format!("bad outcome_b: {e}"))?;
        if a_basis > 1 || b_basis > 1 || !matches!(outcome_a, -1 | 1) || !matches!(outcome_b, -1 | 1)
        {
            return Err(format!(
                "bell CSV line {}: bases must be 0/1 and outcomes -1/1",
                idx + 1
            ));
        }
        out.push(BellChshTrial {
            a_basis,
            b_basis,
            outcome_a,
            outcome_b,
        });
    }
    Ok(out)
}

/// Parses a numeric matrix CSV (one vector per row, optional header row skipped).
pub fn parse_matrix_csv(path: &Path) -> Result<Vec<Vec<f64>>, String> {
    let lines = read_data_lines(path)?;
    let mut rows = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx == 0 && is_header_row(line) {
            continue;
        }
        let row: Result<Vec<f64>, String> = line
            .split(',')
            .map(|c| parse_f64(c, "matrix_value"))
            .collect();
        rows.push(row?);
    }
    Ok(rows)
}

/// Parses `id,ra_arcsec,dec_arcsec,catalog,radio_flux_mjy`.
pub fn parse_highres_catalog_csv(path: &Path) -> Result<Vec<HighResSource>, String> {
    let lines = read_data_lines(path)?;
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if idx == 0 && cols.get(1).is_some_and(|c| c.parse::<f64>().is_err()) {
            continue;
        }
        if cols.len() < 5 {
            return Err(format!("catalog CSV line {}: expected 5 columns", idx + 1));
        }
        out.push(HighResSource {
            id: cols[0].to_string(),
            ra_arcsec: parse_f64(cols[1], "ra_arcsec")?,
            dec_arcsec: parse_f64(cols[2], "dec_arcsec")?,
            catalog: cols[3].to_string(),
            radio_flux_mjy: parse_f64(cols[4], "radio_flux_mjy")?,
        });
    }
    Ok(out)
}

/// Parses neuro-telemetry observations CSV:
/// `observer_believed_active,timestamp_ns,qeeg_gamma_uv2,schumann_plv,hrv_coherence,absorption,temporal_lobe,ads_b_match,norad_tle_match,multi_sensor_sigma,subjective_contact_report`
pub fn parse_neuro_observations_csv(path: &Path) -> Result<Vec<FieldObservationInput>, String> {
    let lines = read_data_lines(path)?;
    let mut out = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx == 0 && line.to_ascii_lowercase().contains("timestamp") {
            continue;
        }
        let cols: Vec<&str> = line.split(',').map(str::trim).collect();
        if cols.len() < 11 {
            return Err(format!("neuro CSV line {}: expected 11 columns", idx + 1));
        }
        let timestamp_ns: u128 = cols[1]
            .parse()
            .map_err(|e| format!("neuro CSV line {}: bad timestamp_ns: {e}", idx + 1))?;
        out.push(FieldObservationInput {
            observer_believed_active: parse_bool(cols[0])?,
            biometrics: ObserverBiometrics {
                timestamp_ns,
                qeeg_gamma_25_60hz_uv2: parse_f64(cols[2], "qeeg_gamma_uv2")?,
                schumann_7_81hz_phase_lock: parse_f64(cols[3], "schumann_plv")?,
                hrv_coherence_ratio: parse_f64(cols[4], "hrv_coherence")?,
                trait_absorption_score: parse_f64(cols[5], "absorption")?,
                temporal_lobe_signs_score: parse_f64(cols[6], "temporal_lobe")?,
            },
            sky_frame: SkyTelemetryFrame {
                timestamp_ns,
                ads_b_match: parse_bool(cols[7])?,
                norad_tle_flare_match: parse_bool(cols[8])?,
                multi_sensor_sigma: parse_f64(cols[9], "multi_sensor_sigma")?,
            },
            subjective_contact_report: parse_bool(cols[10])?,
        });
    }
    Ok(out)
}

/// Ensures `unitary_dft` stays referenced for signal-integrity checks in tests.
#[cfg(test)]
pub(crate) fn _verify_dft_energy(frame: &[f64]) -> (f64, f64) {
    let time_e: f64 = frame.iter().map(|x| x * x).sum();
    let freq_e: f64 = crate::conjectures::unitary_dft(frame)
        .iter()
        .map(|c| c.norm_sq())
        .sum();
    (time_e, freq_e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn os_entropy_produces_non_trivial_bytes() {
        let mut a = [0u8; 64];
        let mut b = [0u8; 64];
        read_os_entropy(&mut a).unwrap();
        read_os_entropy(&mut b).unwrap();
        assert_ne!(a, [0u8; 64]);
        assert_ne!(a, b);
    }

    #[test]
    fn device_entropy_and_file_stream_channel_work() {
        let dir = std::env::temp_dir().join(format!("xenolink_hw_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("stream.bin");

        let mut writer = FileStreamChannel::open_read_write(&path).unwrap();
        let bits = vec![
            true, false, true, true, false, false, true, false, true, true, false, true, false,
            false, false, true,
        ];
        let receipt = writer.transmit(&bits).unwrap();
        assert_eq!(receipt.bytes_emitted, 2);

        let mut reader = FileStreamChannel::open_read(&path).unwrap();
        let got = reader.receive(2).unwrap();
        assert_eq!(got, RosettaCompiler::bits_to_bytes(&bits));

        let mut dev_buf = [0u8; 2];
        read_device_entropy(&path, &mut dev_buf).unwrap();
        assert_eq!(dev_buf, got.as_slice());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rtl_tcp_handshake_tuning_and_iq_dft_peak() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();

        let n_samples = 128usize;
        let sample_rate = 128_000.0;
        let tone_bin = 16.0; // +16 kHz offset
        let mut iq_bytes = Vec::with_capacity(n_samples * 2);
        for t in 0..n_samples {
            let angle = 2.0 * PI * tone_bin * (t as f64) / (n_samples as f64);
            let i_val = (127.5 + 110.0 * angle.cos()).round().clamp(0.0, 255.0) as u8;
            let q_val = (127.5 + 110.0 * angle.sin()).round().clamp(0.0, 255.0) as u8;
            iq_bytes.push(i_val);
            iq_bytes.push(q_val);
        }

        let server_iq = iq_bytes.clone();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut hdr = [0u8; 12];
            hdr[0..4].copy_from_slice(b"RTL0");
            hdr[4..8].copy_from_slice(&5u32.to_be_bytes());
            hdr[8..12].copy_from_slice(&29u32.to_be_bytes());
            sock.write_all(&hdr).unwrap();

            let mut cmd1 = [0u8; 5];
            let mut cmd2 = [0u8; 5];
            sock.read_exact(&mut cmd1).unwrap();
            sock.read_exact(&mut cmd2).unwrap();
            assert_eq!(cmd1[0], 0x01);
            assert_eq!(
                u32::from_be_bytes([cmd1[1], cmd1[2], cmd1[3], cmd1[4]]),
                1_420_405_751
            );
            assert_eq!(cmd2[0], 0x02);
            assert_eq!(
                u32::from_be_bytes([cmd2[1], cmd2[2], cmd2[3], cmd2[4]]),
                128_000
            );

            sock.write_all(&server_iq).unwrap();
        });

        let mut sdr = RtlTcpRadioDriver::connect(&addr, Duration::from_secs(3)).unwrap();
        assert_eq!(sdr.header.tuner_type, 5);
        assert_eq!(sdr.header.gain_count, 29);
        sdr.set_frequency_hz(1_420_405_751).unwrap();
        sdr.set_sample_rate_hz(128_000).unwrap();
        let iq = sdr.capture_iq_samples(n_samples).unwrap();
        server.join().unwrap();

        let (hits, stamp) = extract_narrowband_hits(&iq, 1420.405751, sample_rate, 10.0);
        assert!(!hits.is_empty(), "expected strong tone peak");
        let top = &hits[0];
        let expected_mhz = 1420.405751 + 0.016;
        assert!((top.freq_mhz - expected_mhz).abs() < 0.002);
        assert_eq!(stamp.sample_count, n_samples);
    }

    #[test]
    fn tcp_optical_transceiver_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();

        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2];
            sock.read_exact(&mut buf).unwrap();
            sock.write_all(&buf).unwrap();
        });

        let mut tx = TcpOpticalTransceiver::connect(&addr, Duration::from_secs(3)).unwrap();
        let bits = vec![
            true, false, true, false, true, true, false, false, false, true, true, true, false,
            false, true, false,
        ];
        let receipt = tx.transmit(&bits).unwrap();
        assert_eq!(receipt.bytes_emitted, 2);
        let echoed = tx.receive(2).unwrap();
        server.join().unwrap();
        assert_eq!(echoed, RosettaCompiler::bits_to_bytes(&bits));
    }

    #[test]
    fn dump1090_adsb_client_parses_tracks_and_cone_veto() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 256];
            let _ = sock.read(&mut req);
            let body = r#"{"now":1,"aircraft":[{"hex":"a1b2c3","flight":"UAL123 ","lat":20.68,"lon":-101.35,"alt_baro":10000},{"hex":"gnd001","lat":20.67,"lon":-101.34,"alt_baro":"ground"},{"hex":"d4e5f6","lat":22.0,"lon":-103.0,"alt_baro":35000}]}"#;
            let resp = format!("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{body}");
            sock.write_all(resp.as_bytes()).unwrap();
        });
        let tracks = fetch_dump1090_aircraft(&addr).unwrap();
        server.join().unwrap();
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[0].hex, "a1b2c3");
        assert_eq!(tracks[0].flight.as_deref(), Some("UAL123"));
        assert!(tracks[1].on_ground);

        // Geographic compass azimuth: 0 deg = true North, 90 deg = East, 180 deg = South.
        let ray_north = SightlineRay::from_az_el([0.0, 0.0, 0.0], 0.0, 45.0);
        let matched = adsb_matches_sightline(&tracks, 20.67, -101.35, 1700.0, &[ray_north], 25.0);
        assert!(matched.is_some());
        assert_eq!(matched.unwrap().0.hex, "a1b2c3");

        // Grounded aircraft directly east must NOT trigger a high-elevation sky veto.
        let ray_east_high = SightlineRay::from_az_el([0.0, 0.0, 0.0], 90.0, 60.0);
        assert!(adsb_matches_sightline(&tracks, 20.67, -101.35, 1700.0, &[ray_east_high], 20.0).is_none());

        let ray_south = SightlineRay::from_az_el([0.0, 0.0, 0.0], 180.0, 45.0);
        assert!(adsb_matches_sightline(&tracks, 20.67, -101.35, 1700.0, &[ray_south], 15.0).is_none());
    }

    #[test]
    fn csv_parsers_load_valid_records() {
        let dir = std::env::temp_dir().join(format!("xenolink_csv_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();

        let hits_p = dir.join("hits.csv");
        fs::write(
            &hits_p,
            "id,freq_mhz,bandwidth_hz,drift_hz_per_s,snr,seen_on,seen_off\nH1,1420.406,2.1,-0.3,15.5,true,false\n",
        )
        .unwrap();
        let hits = parse_narrowband_hits_csv(&hits_p).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "H1");

        let bell_p = dir.join("bell.csv");
        fs::write(&bell_p, "a,b,oa,ob\n0,0,1,1\n0,1,1,-1\n").unwrap();
        let bell = parse_bell_trials_csv(&bell_p).unwrap();
        assert_eq!(bell.len(), 2);

        let tel_p = dir.join("tel.csv");
        fs::write(
            &tel_p,
            "ray,0,0,0,45,35.264\nray,2000,0,0,135,35.264\ntrigger,thermal,5000,4.2\nenv,40,0,1.2,10,false,1.0\n",
        )
        .unwrap();
        let (rays, trigs, env) = parse_field_telemetry_csv(&tel_p).unwrap();
        assert_eq!(rays.len(), 2);
        assert_eq!(trigs.len(), 1);
        assert_eq!(env.carbon_monoxide_ppm, 0.0);

        let mat_p = dir.join("mat.csv");
        fs::write(&mat_p, "0.1,0.2,0.3\n0.4,0.5,0.6\n").unwrap();
        let mat = parse_matrix_csv(&mat_p).unwrap();
        assert_eq!(mat.len(), 2);
        assert_eq!(mat[0].len(), 3);

        let cat_p = dir.join("cat.csv");
        fs::write(&cat_p, "id,ra,dec,catalog,flux\nV1,100.0,200.0,VLASS,4.2\n").unwrap();
        let cat = parse_highres_catalog_csv(&cat_p).unwrap();
        assert_eq!(cat.len(), 1);

        let neuro_p = dir.join("neuro.csv");
        fs::write(
            &neuro_p,
            "believed,timestamp_ns,qeeg,schumann,hrv,abs,tl,adsb,tle,sigma,subj\ntrue,1000,20,0.5,0.6,0.8,0.6,false,false,5.2,true\n",
        )
        .unwrap();
        let obs = parse_neuro_observations_csv(&neuro_p).unwrap();
        assert_eq!(obs.len(), 1);
        assert!(obs[0].subjective_contact_report);

        let (te, fe) = _verify_dft_energy(&[1.0, -0.5, 0.25, 0.75]);
        assert!((te - fe).abs() < 1e-9);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fft_radix2_matches_naive_dft() {
        let n = 64usize;
        let signal: Vec<(f64, f64)> = (0..n)
            .map(|t| {
                let x = t as f64 / n as f64;
                let a1 = 2.0 * PI * 7.0 * x;
                let a2 = 2.0 * PI * 19.0 * x;
                (
                    1.2 * a1.cos() + 0.5 * a2.sin() - 0.1 * x,
                    1.2 * a1.sin() - 0.4 * a2.cos() + 0.2 * x,
                )
            })
            .collect();

        let mut fft_out = signal.clone();
        fft_radix2(&mut fft_out);

        let inv_n = 1.0 / n as f64;
        for (k, &(f_re, f_im)) in fft_out.iter().enumerate() {
            let mut d_re = 0.0;
            let mut d_im = 0.0;
            for (t, &(re, im)) in signal.iter().enumerate() {
                let angle = -2.0 * PI * (k as f64) * (t as f64) * inv_n;
                let (sin_a, cos_a) = angle.sin_cos();
                d_re += re * cos_a - im * sin_a;
                d_im += re * sin_a + im * cos_a;
            }
            assert!(
                (f_re - d_re).abs() < 1e-9 && (f_im - d_im).abs() < 1e-9,
                "bin {k} mismatch: fft=({f_re}, {f_im}) dft=({d_re}, {d_im})"
            );
        }
    }

    #[test]
    fn dump1090_rejects_non_200_status() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 256];
            let _ = sock.read(&mut req);
            let resp = "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\n\r\n{\"aircraft\":[]}";
            sock.write_all(resp.as_bytes()).unwrap();
        });
        let err = fetch_dump1090_adsb(&addr).unwrap_err();
        server.join().unwrap();
        assert!(err.contains("non-200"), "unexpected error: {err}");
    }

    #[test]
    fn dump1090_rejects_404_status_line_containing_200() {
        assert!(!dump1090_http_status_is_ok("HTTP/1.1 404 Not Found 200"));
        assert!(dump1090_http_status_is_ok("HTTP/1.0 200 OK"));
        assert!(dump1090_http_status_is_ok("HTTP/1.1 200"));

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let server = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut req = [0u8; 256];
            let _ = sock.read(&mut req);
            let resp = "HTTP/1.1 404 Not Found 200\r\nContent-Type: application/json\r\n\r\n{\"aircraft\":[]}";
            sock.write_all(resp.as_bytes()).unwrap();
        });
        let err = fetch_dump1090_adsb(&addr).unwrap_err();
        server.join().unwrap();
        assert!(err.contains("non-200"), "unexpected error: {err}");
        assert!(
            err.contains("404 Not Found 200"),
            "expected the spoofed status line in the error: {err}"
        );
    }
}
