use std::collections::{BTreeMap, HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalClassification {
    ThermalNoise,
    SimplePeriodic,
    StructuredIntelligenceCandidate,
}

#[derive(Debug, Clone)]
pub struct ScaleReport {
    pub time_scale: usize,
    pub sample_len: usize,
    pub shannon_entropy_bits: f64,
    pub compression_ratio: f64,
    pub classification: SignalClassification,
}

pub struct XenoDecoder;

impl XenoDecoder {
    pub fn shannon_entropy(data: &[u8]) -> f64 {
        if data.is_empty() {
            return 0.0;
        }
        let mut counts = [0usize; 256];
        for &b in data {
            counts[b as usize] += 1;
        }
        let total = data.len() as f64;
        counts
            .iter()
            .filter(|&&c| c > 0)
            .map(|&c| {
                let p = c as f64 / total;
                -p * p.log2()
            })
            .sum()
    }

    pub fn lz77_compression_ratio(data: &[u8]) -> f64 {
        if data.is_empty() {
            return 0.0;
        }
        const WINDOW_SIZE: usize = 256;
        const MAX_MATCH: usize = 32;

        let mut compressed_bits: usize = 0;
        let mut i = 0;

        while i < data.len() {
            let window_start = i.saturating_sub(WINDOW_SIZE);
            let mut best_len = 0;

            for j in window_start..i {
                let mut mlen = 0;
                while mlen < MAX_MATCH
                    && i + mlen < data.len()
                    && data[j + mlen] == data[i + mlen]
                {
                    mlen += 1;
                }
                if mlen > best_len {
                    best_len = mlen;
                    if best_len == MAX_MATCH {
                        break;
                    }
                }
            }

            if best_len >= 3 {
                compressed_bits += 17;
                i += best_len;
            } else {
                compressed_bits += 9;
                i += 1;
            }
        }

        compressed_bits as f64 / (data.len() * 8) as f64
    }

    pub fn zipf_slope(data: &[u8]) -> f64 {
        if data.len() < 16 {
            return 0.0;
        }
        let mut counts = [0usize; 256];
        for &b in data {
            counts[b as usize] += 1;
        }
        let mut freqs: Vec<usize> = counts.into_iter().filter(|&c| c > 0).collect();
        if freqs.len() < 3 {
            return 0.0;
        }
        freqs.sort_unstable_by(|a, b| b.cmp(a));

        let n = freqs.len() as f64;
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut sum_xx = 0.0;
        let mut sum_xy = 0.0;

        for (idx, &f) in freqs.iter().enumerate() {
            let x = ((idx + 1) as f64).ln();
            let y = (f as f64).ln();
            sum_x += x;
            sum_y += y;
            sum_xx += x * x;
            sum_xy += x * y;
        }

        let den = n * sum_xx - sum_x * sum_x;
        if den.abs() < 1e-12 {
            0.0
        } else {
            (n * sum_xy - sum_x * sum_y) / den
        }
    }

    pub fn classify(entropy: f64, ratio: f64) -> SignalClassification {
        if entropy < 1.2 || ratio < 0.15 {
            SignalClassification::SimplePeriodic
        } else if entropy <= 7.6 && ratio <= 0.88 {
            SignalClassification::StructuredIntelligenceCandidate
        } else {
            SignalClassification::ThermalNoise
        }
    }

    pub fn evaluate_chunk(data: &[u8], time_scale: usize) -> ScaleReport {
        let entropy = Self::shannon_entropy(data);
        let ratio = Self::lz77_compression_ratio(data);
        let classification = Self::classify(entropy, ratio);
        ScaleReport {
            time_scale,
            sample_len: data.len(),
            shannon_entropy_bits: entropy,
            compression_ratio: ratio,
            classification,
        }
    }

    pub fn hunt_prime_preamble(bits: &[bool], expected_primes: &[usize]) -> Option<usize> {
        let mut pattern = Vec::new();
        for (idx, &p) in expected_primes.iter().enumerate() {
            if idx > 0 {
                pattern.push(false);
            }
            pattern.extend(std::iter::repeat_n(true, p));
        }
        pattern.extend_from_slice(&[false, false, false, false, false, false, true]);

        if pattern.is_empty() || bits.len() < pattern.len() {
            return None;
        }
        bits.windows(pattern.len())
            .position(|w| w == pattern.as_slice())
    }
}

pub struct TimeDilationBuffer {
    capacity: usize,
    ring: VecDeque<u8>,
}

impl TimeDilationBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            ring: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn push_chunk(&mut self, data: &[u8]) {
        for &b in data {
            if self.ring.len() == self.capacity {
                self.ring.pop_front();
            }
            self.ring.push_back(b);
        }
    }

    pub fn resample(&self, scale: usize) -> Vec<u8> {
        let step = scale.max(1);
        let raw: Vec<u8> = self.ring.iter().copied().collect();
        raw.chunks_exact(step)
            .map(|chunk| {
                let sum: usize = chunk.iter().map(|&b| b as usize).sum();
                (sum / step) as u8
            })
            .collect()
    }

    pub fn analyze_multiscale(&self, scales: &[usize]) -> Vec<ScaleReport> {
        scales
            .iter()
            .filter_map(|&scale| {
                let resampled = self.resample(scale);
                if resampled.len() < 32 {
                    return None;
                }
                Some(XenoDecoder::evaluate_chunk(&resampled, scale))
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct BarycentricHit {
    pub epoch_mjd: u32,
    pub bary_freq_hz: f64,
    pub snr: f64,
    pub is_on_source: bool,
    pub in_rfi_zone: bool,
}

#[derive(Debug, Clone)]
pub struct CrossEpochCandidate {
    pub bucket_center_hz: f64,
    pub matched_epochs: Vec<u32>,
    pub mean_snr: f64,
}

pub struct CrossEpochMatcher;

impl CrossEpochMatcher {
    pub fn find_persistent(
        hits: &[BarycentricHit],
        tolerance_hz: f64,
        min_epochs: usize,
        min_snr: f64,
    ) -> Vec<CrossEpochCandidate> {
        let bin_width = tolerance_hz.max(1.0);
        let mut off_buckets: HashSet<i64> = HashSet::new();
        let mut on_buckets: BTreeMap<i64, Vec<&BarycentricHit>> = BTreeMap::new();

        for h in hits {
            if h.in_rfi_zone {
                continue;
            }
            let bucket = (h.bary_freq_hz / bin_width).round() as i64;
            if !h.is_on_source {
                off_buckets.insert(bucket);
            } else if h.snr >= min_snr {
                on_buckets.entry(bucket).or_default().push(h);
            }
        }

        let mut results = Vec::new();
        for (bucket, group) in on_buckets {
            if off_buckets.contains(&bucket) {
                continue;
            }
            let mut epochs: Vec<u32> = group.iter().map(|h| h.epoch_mjd).collect();
            epochs.sort_unstable();
            epochs.dedup();

            if epochs.len() >= min_epochs {
                let mean_snr = group.iter().map(|h| h.snr).sum::<f64>() / group.len() as f64;
                results.push(CrossEpochCandidate {
                    bucket_center_hz: bucket as f64 * bin_width,
                    matched_epochs: epochs,
                    mean_snr,
                });
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SplitMix64;

    #[test]
    fn distinguishes_noise_periodic_and_structured_signals() {
        let mut rng = SplitMix64::new(1337);
        let mut noise = vec![0u8; 512];
        rng.fill_bytes(&mut noise);

        let periodic = vec![0xAAu8; 512];

        let structured_phrase = b"PRIME-2-3-5-7-11::HYDROGEN-1420MHZ::SKI-VM-READY::";
        let structured: Vec<u8> = structured_phrase.iter().copied().cycle().take(512).collect();

        assert_eq!(
            XenoDecoder::evaluate_chunk(&noise, 1).classification,
            SignalClassification::ThermalNoise
        );
        assert_eq!(
            XenoDecoder::evaluate_chunk(&periodic, 1).classification,
            SignalClassification::SimplePeriodic
        );
        assert_eq!(
            XenoDecoder::evaluate_chunk(&structured, 1).classification,
            SignalClassification::StructuredIntelligenceCandidate
        );
    }

    #[test]
    fn cross_epoch_matcher_isolates_persistent_barycentric_candidate() {
        let hits = vec![
            BarycentricHit {
                epoch_mjd: 58020,
                bary_freq_hz: 1_420_405_751.0,
                snr: 14.2,
                is_on_source: true,
                in_rfi_zone: false,
            },
            BarycentricHit {
                epoch_mjd: 58058,
                bary_freq_hz: 1_420_405_754.0,
                snr: 16.8,
                is_on_source: true,
                in_rfi_zone: false,
            },
            BarycentricHit {
                epoch_mjd: 58020,
                bary_freq_hz: 982_002_100.0,
                snr: 25.0,
                is_on_source: true,
                in_rfi_zone: false,
            },
            BarycentricHit {
                epoch_mjd: 58020,
                bary_freq_hz: 982_002_102.0,
                snr: 22.0,
                is_on_source: false,
                in_rfi_zone: false,
            },
        ];

        let found = CrossEpochMatcher::find_persistent(&hits, 10.0, 2, 10.0);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].matched_epochs, vec![58020, 58058]);
    }
}
