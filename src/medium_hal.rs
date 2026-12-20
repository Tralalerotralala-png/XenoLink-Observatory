//! Layer 1 Hardware Abstraction Layer (`MediumHAL`).

use crate::hardware;
use crate::rosetta_compiler::RosettaCompiler;
use crate::SplitMix64;
use std::collections::VecDeque;
use std::error::Error;
use std::fmt;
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
            rng: SplitMix64::new(seed),
            injected_anomaly: VecDeque::new(),
        }
    }

    pub fn from_device_file(path: impl Into<PathBuf>) -> Self {
        Self {
            mode: EntropySourceMode::OsCsprng,
            device_path: Some(path.into()),
            rng: SplitMix64::new(0x517C_C1B7_2722_0A95),
            injected_anomaly: VecDeque::new(),
        }
    }

    pub fn inject_anomaly(&mut self, payload: &[u8]) {
        self.injected_anomaly.extend(payload.iter().copied());
    }

    pub fn sample_raw_bits(&mut self, n_bits: usize) -> Vec<bool> {
        let byte_count = n_bits.div_ceil(8);
        let bytes = self.receive(byte_count).unwrap_or_default();
        let mut bits = RosettaCompiler::bytes_to_bits(&bytes);
        bits.truncate(n_bits);
        bits
    }

    fn sample_jitter_byte(&mut self) -> u8 {
        let mut acc: u8 = 0;
        for bit_idx in 0..8 {
            let t0 = Instant::now();
            let mut mix = self.rng.next_u64();
            for _ in 0..16 {
                mix = mix.rotate_left(7) ^ 0xA5A5_5A5A;
            }
            let elapsed = t0.elapsed().as_nanos() as u64 ^ mix;
            let bit = ((elapsed ^ (elapsed >> 3) ^ (elapsed >> 7)) & 1) as u8;
            acc |= bit << bit_idx;
        }
        acc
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
                let mut buf = vec![0u8; remaining];
                hardware::read_device_entropy(path, &mut buf).map_err(HalError::Io)?;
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
                            out.push(self.sample_jitter_byte());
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
