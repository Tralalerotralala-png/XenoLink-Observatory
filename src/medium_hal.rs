//! Layer 1 Hardware Abstraction Layer (`MediumHAL`).

use crate::hardware;
use crate::rosetta_compiler::RosettaCompiler;
use crate::SplitMix64;
use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelCategory {
    Astrophysical,
    SpeculativeAnomalous,
}

#[derive(Debug, Clone)]
pub struct TransmissionReceipt {
    pub channel_name: String,
    pub carrier_description: String,
    pub bits_sent: usize,
    pub bytes_emitted: usize,
}

#[derive(Debug, Clone)]
pub enum HalError {
    EmptyTransmission,
    ReceiveOnlyChannel(&'static str),
    Io(String),
}

impl fmt::Display for HalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTransmission => write!(f, "cannot transmit an empty bitstream"),
            Self::ReceiveOnlyChannel(name) => {
                write!(f, "channel '{}' is passive/receive-only", name)
            }
            Self::Io(msg) => write!(f, "hardware I/O error: {msg}"),
        }
    }
}

impl Error for HalError {}

pub trait TransportChannel {
    fn name(&self) -> &str;
    fn category(&self) -> ChannelCategory;
    fn transmit(&mut self, bits: &[bool]) -> Result<TransmissionReceipt, HalError>;
    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError>;
}

pub struct HydrogenLineRadioDriver {
    pub frequency_mhz: f64,
    pub bit_error_rate: f64,
    ether_loopback: VecDeque<u8>,
    rng: SplitMix64,
}

impl HydrogenLineRadioDriver {
    pub fn new(bit_error_rate: f64, seed: u64) -> Self {
        Self {
            frequency_mhz: 1420.405751,
            bit_error_rate: bit_error_rate.clamp(0.0, 1.0),
            ether_loopback: VecDeque::new(),
            rng: SplitMix64::new(seed),
        }
    }

    fn apply_channel_noise(&mut self, byte: u8) -> u8 {
        if self.bit_error_rate <= 0.0 {
            return byte;
        }
        let mut out = byte;
        for bit in 0..8 {
            if self.rng.next_f64() < self.bit_error_rate {
                out ^= 1 << bit;
            }
        }
        out
    }
}

impl TransportChannel for HydrogenLineRadioDriver {
    fn name(&self) -> &str {
        "HydrogenLineRadio"
    }

    fn category(&self) -> ChannelCategory {
        ChannelCategory::Astrophysical
    }

    fn transmit(&mut self, bits: &[bool]) -> Result<TransmissionReceipt, HalError> {
        if bits.is_empty() {
            return Err(HalError::EmptyTransmission);
        }
        let packed = RosettaCompiler::bits_to_bytes(bits);
        for &b in &packed {
            let noisy = self.apply_channel_noise(b);
            self.ether_loopback.push_back(noisy);
        }
        Ok(TransmissionReceipt {
            channel_name: self.name().to_string(),
            carrier_description: format!("{:.6} MHz (HI Water Hole)", self.frequency_mhz),
            bits_sent: bits.len(),
            bytes_emitted: packed.len(),
        })
    }

    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError> {
        let mut out = Vec::with_capacity(sample_bytes);
        for _ in 0..sample_bytes {
            if let Some(b) = self.ether_loopback.pop_front() {
                out.push(b);
            } else {
                out.push((self.rng.next_u64() & 0xFF) as u8);
            }
        }
        Ok(out)
    }
}

pub struct OpticalLaserDriver {
    pub wavelength_nm: f64,
    pub pulse_width_ns: f64,
    buffer: VecDeque<u8>,
    rng: SplitMix64,
}

impl OpticalLaserDriver {
    pub fn new(wavelength_nm: f64, pulse_width_ns: f64, seed: u64) -> Self {
        Self {
            wavelength_nm,
            pulse_width_ns,
            buffer: VecDeque::new(),
            rng: SplitMix64::new(seed),
        }
    }
}

impl TransportChannel for OpticalLaserDriver {
    fn name(&self) -> &str {
        "OpticalPulsedLaser"
    }

    fn category(&self) -> ChannelCategory {
        ChannelCategory::Astrophysical
    }

    fn transmit(&mut self, bits: &[bool]) -> Result<TransmissionReceipt, HalError> {
        if bits.is_empty() {
            return Err(HalError::EmptyTransmission);
        }
        let packed = RosettaCompiler::bits_to_bytes(bits);
        self.buffer.extend(packed.iter().copied());
        Ok(TransmissionReceipt {
            channel_name: self.name().to_string(),
            carrier_description: format!(
                "{:.1} nm laser ({:.2} ns pulses)",
                self.wavelength_nm, self.pulse_width_ns
            ),
            bits_sent: bits.len(),
            bytes_emitted: packed.len(),
        })
    }

    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError> {
        let mut out = Vec::with_capacity(sample_bytes);
        for _ in 0..sample_bytes {
            if let Some(b) = self.buffer.pop_front() {
                out.push(b);
            } else {
                out.push((self.rng.next_u64() & 0xFF) as u8);
            }
        }
        Ok(out)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum EntropySourceMode {
    OsCsprng,
    HardwareTimingJitter,
    Simulated { seed: u64 },
}

pub struct QuantumEntropyBus {
    mode: EntropySourceMode,
    device_path: Option<PathBuf>,
    device_file: Option<File>,
    rng: SplitMix64,
    injected_anomaly: VecDeque<u8>,
}

impl QuantumEntropyBus {
    pub fn new(mode: EntropySourceMode) -> Self {
        let seed = match mode {
            EntropySourceMode::Simulated { seed } => seed,
            EntropySourceMode::HardwareTimingJitter | EntropySourceMode::OsCsprng => {
                0x517C_C1B7_2722_0A95
            }
        };
        Self {
            mode,
            device_path: None,
            device_file: None,
            rng: SplitMix64::new(seed),
            injected_anomaly: VecDeque::new(),
        }
    }

    pub fn from_device_file(path: impl Into<PathBuf>) -> Self {
        Self {
            mode: EntropySourceMode::OsCsprng,
            device_path: Some(path.into()),
            device_file: None,
            rng: SplitMix64::new(0x517C_C1B7_2722_0A95),
            injected_anomaly: VecDeque::new(),
        }
    }

    pub fn inject_anomaly(&mut self, payload: &[u8]) {
        self.injected_anomaly.extend(payload.iter().copied());
    }

    /// Samples `n_bits` from the configured entropy source, propagating I/O errors cleanly.
    pub fn try_sample_raw_bits(&mut self, n_bits: usize) -> Result<Vec<bool>, HalError> {
        let byte_count = n_bits.div_ceil(8);
        let bytes = self.receive(byte_count)?;
        let mut bits = RosettaCompiler::bytes_to_bits(&bytes);
        bits.truncate(n_bits);
        Ok(bits)
    }

    pub fn sample_raw_bits(&mut self, n_bits: usize) -> Vec<bool> {
        self.try_sample_raw_bits(n_bits).unwrap_or_default()
    }

    /// Samples a single raw timing-jitter bit by counting CPU loop iterations needed
    /// to cross an actual OS monotonic clock tick (works on both 100 ns Windows QPC
    /// and 1 ns Linux TSC without PRNG mixing).
    fn sample_raw_jitter_bit() -> u8 {
        let t0 = Instant::now();
        let mut iters: u64 = 0;
        let mut acc: u64 = 0x5A5A_A5A5;
        let mut ns: u64 = 0;
        while iters < 4_096 {
            acc = std::hint::black_box(acc.rotate_left(5).wrapping_add(iters ^ 0x9E37));
            iters += 1;
            let elapsed = t0.elapsed().as_nanos() as u64;
            if elapsed > 0 {
                ns = elapsed;
                break;
            }
        }
        let _ = std::hint::black_box(acc);
        let mixed = iters ^ (iters >> 1) ^ (iters >> 2) ^ ns ^ (ns >> 3);
        (mixed & 1) as u8
    }

    /// Collects one byte of hardware timing jitter using Von Neumann debiasing
    /// (up to 64 pairs per bit so coarse-timer VMs cannot livelock).
    fn sample_jitter_byte() -> u8 {
        let mut out: u8 = 0;
        for bit_idx in 0..8 {
            let mut chosen: Option<u8> = None;
            for _ in 0..64 {
                let a = Self::sample_raw_jitter_bit();
                let b = Self::sample_raw_jitter_bit();
                if a != b {
                    chosen = Some(a);
                    break;
                }
            }
            let bit = chosen.unwrap_or_else(Self::sample_raw_jitter_bit);
            out |= bit << bit_idx;
        }
        out
    }
}

impl TransportChannel for QuantumEntropyBus {
    fn name(&self) -> &str {
        "QuantumEntropyBus"
    }

    fn category(&self) -> ChannelCategory {
        ChannelCategory::SpeculativeAnomalous
    }

    fn transmit(&mut self, _bits: &[bool]) -> Result<TransmissionReceipt, HalError> {
        Err(HalError::ReceiveOnlyChannel("QuantumEntropyBus"))
    }

    fn receive(&mut self, sample_bytes: usize) -> Result<Vec<u8>, HalError> {
        let mut out = Vec::with_capacity(sample_bytes);
        let mut remaining = sample_bytes;
        while remaining > 0 {
            if let Some(b) = self.injected_anomaly.pop_front() {
                out.push(b);
                remaining -= 1;
            } else {
                break;
            }
        }
        if remaining > 0 {
            if let Some(path) = &self.device_path {
                if self.device_file.is_none() {
                    let f = File::open(path).map_err(|e| {
                        HalError::Io(format!("cannot open entropy device '{}': {e}", path.display()))
                    })?;
                    self.device_file = Some(f);
                }
                let mut buf = vec![0u8; remaining];
                let file = self.device_file.as_mut().expect("opened device file");
                file.read_exact(&mut buf).map_err(|e| {
                    HalError::Io(format!(
                        "cannot read {} bytes from '{}': {e}",
                        remaining,
                        path.display()
                    ))
                })?;
                out.extend_from_slice(&buf);
            } else {
                match self.mode {
                    EntropySourceMode::OsCsprng => {
                        let mut buf = vec![0u8; remaining];
                        hardware::read_os_entropy(&mut buf).map_err(HalError::Io)?;
                        out.extend_from_slice(&buf);
                    }
                    EntropySourceMode::HardwareTimingJitter => {
                        for _ in 0..remaining {
                            out.push(Self::sample_jitter_byte());
                        }
                    }
                    EntropySourceMode::Simulated { .. } => {
                        for _ in 0..remaining {
                            out.push((self.rng.next_u64() & 0xFF) as u8);
                        }
                    }
                }
            }
        }
        Ok(out)
    }
}
