use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct PreRegisteredEpoch {
    pub epoch_id: String,
    pub fixed_trials: usize,
    pub bits_per_trial: usize,
    pub active_sums: Vec<u32>,
    pub control_sums: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct EntropyEpochReport {
    pub epoch_id: String,
    pub completed_trials: usize,
    pub raw_stouffer_z: f64,
    pub lag1_autocorrelation: f64,
    pub autocorr_corrected_z: f64,
    pub control_corrected_z: f64,
    pub empirical_trial_sd: f64,
    pub control_empirical_sd: f64,
    pub calibration_ok: bool,
    pub chi_square: f64,
    pub significant_after_controls: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntropyError {
    InvalidRegistration,
    EpochAlreadySealed,
    EpochIncomplete { recorded: usize, required: usize },
    InsufficientBits,
}

impl PreRegisteredEpoch {
    pub fn register(epoch_id: impl Into<String>, fixed_trials: usize) -> Result<Self, EntropyError> {
        if fixed_trials < 10 {
            return Err(EntropyError::InvalidRegistration);
        }
        Ok(Self {
            epoch_id: epoch_id.into(),
            fixed_trials,
            bits_per_trial: 200,
            active_sums: Vec::with_capacity(fixed_trials),
            control_sums: Vec::with_capacity(fixed_trials),
        })
    }

    pub fn xor_balance_trial(raw_bits: &[bool]) -> Result<u32, EntropyError> {
        if raw_bits.len() < 200 {
            return Err(EntropyError::InsufficientBits);
        }
        let sum = raw_bits[..200]
            .iter()
            .enumerate()
            .map(|(k, &b)| {
                let mask = (k & 1) == 1;
                u32::from(b ^ mask)
            })
            .sum();
        Ok(sum)
    }

    pub fn push_trial_pair(
        &mut self,
        active_raw: &[bool],
        control_raw: &[bool],
    ) -> Result<(), EntropyError> {
        if self.active_sums.len() >= self.fixed_trials {
            return Err(EntropyError::EpochAlreadySealed);
        }
        let active_sum = Self::xor_balance_trial(active_raw)?;
        let control_sum = Self::xor_balance_trial(control_raw)?;
        self.active_sums.push(active_sum);
        self.control_sums.push(control_sum);
        Ok(())
    }

    pub fn finalize(&self) -> Result<EntropyEpochReport, EntropyError> {
        if self.active_sums.len() < self.fixed_trials {
            return Err(EntropyError::EpochIncomplete {
                recorded: self.active_sums.len(),
                required: self.fixed_trials,
            });
        }

        let (raw_z, rho, corr_z, chi_sq, emp_sd) = Self::analyze_series(&self.active_sums);
        let (_, _, ctrl_corr_z, _, ctrl_sd) = Self::analyze_series(&self.control_sums);

        // Online calibration gate: reject runs whose within-trial bit clumping inflates
        // trial-Z standard deviation far above 1.0 (e.g. coarse timer aliasing) or where
        // the parallel control stream itself breaks >= 3σ.
        let calibration_ok = emp_sd <= 1.45 && ctrl_sd <= 1.45 && ctrl_corr_z.abs() < 3.0;
        let significant = calibration_ok && corr_z.abs() >= 5.0 && ctrl_corr_z.abs() < 2.0;

        Ok(EntropyEpochReport {
            epoch_id: self.epoch_id.clone(),
            completed_trials: self.fixed_trials,
            raw_stouffer_z: raw_z,
            lag1_autocorrelation: rho,
            autocorr_corrected_z: corr_z,
            control_corrected_z: ctrl_corr_z,
            empirical_trial_sd: emp_sd,
            control_empirical_sd: ctrl_sd,
            calibration_ok,
            chi_square: chi_sq,
            significant_after_controls: significant,
        })
    }

    fn analyze_series(sums: &[u32]) -> (f64, f64, f64, f64, f64) {
        let mu0 = 100.0;
        let sigma0 = 50.0_f64.sqrt();
        let zs: Vec<f64> = sums.iter().map(|&x| (x as f64 - mu0) / sigma0).collect();
        let n = zs.len() as f64;

        let raw_stouffer_z = zs.iter().sum::<f64>() / n.sqrt();
        let chi_sq = zs.iter().map(|z| z * z).sum::<f64>();

        let mean_z = zs.iter().sum::<f64>() / n;
        let mut num = 0.0;
        let mut den = 0.0;
        for i in 0..zs.len() {
            let d = zs[i] - mean_z;
            den += d * d;
            if i + 1 < zs.len() {
                num += d * (zs[i + 1] - mean_z);
            }
        }
        let emp_sd = if zs.len() > 1 {
            (den / ((zs.len() - 1) as f64)).sqrt()
        } else {
            1.0
        };
        let rho = if den > 1e-12 {
            (num / den).clamp(-0.95, 0.95)
        } else {
            0.0
        };

        let inflation = if rho > 0.0 {
            ((1.0 + rho) / (1.0 - rho)).sqrt()
        } else {
            1.0
        };
        let corrected_z = raw_stouffer_z / inflation;
        (raw_stouffer_z, rho, corrected_z, chi_sq, emp_sd)
    }
}

#[derive(Debug, Clone)]
pub struct NarrowbandHit {
    pub id: String,
    pub freq_mhz: f64,
    pub bandwidth_hz: f64,
    pub drift_hz_per_s: f64,
    pub snr: f64,
    pub seen_in_on_source: bool,
    pub seen_in_off_source: bool,
}

impl NarrowbandHit {
    pub fn normalized_drift(&self) -> f64 {
        self.drift_hz_per_s / (self.freq_mhz * 1e6)
    }
}

#[derive(Debug, Clone)]
pub struct VoltagePostageStamp {
    pub hit_id: String,
    pub center_freq_mhz: f64,
    pub channel_bw_hz: f64,
    pub sample_count: usize,
    pub iq_samples: Vec<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RfiVerdict {
    RejectedBroadbandAstrophysical,
    RejectedLowSnr,
    RejectedDriftOutOfBounds,
    RejectedZeroDriftTerrestrial,
    RejectedOffSourceRfi,
    RejectedBlc1IntermodulationLookalike,
    PromotedSignalOfInterest,
}

pub struct Blc1VerificationFilter;

impl Blc1VerificationFilter {
    pub fn verify(
        hit: &NarrowbandHit,
        catalog_rfi_hits: &[NarrowbandHit],
        min_snr: f64,
    ) -> RfiVerdict {
        Self::verify_with_max_bw(hit, catalog_rfi_hits, min_snr, 15.0)
    }

    /// Verifies a narrowband hit using a channel-aware maximum bandwidth cap
    /// (clamped to <= 100 Hz, below natural astrophysical thermal line widths).
    pub fn verify_with_max_bw(
        hit: &NarrowbandHit,
        catalog_rfi_hits: &[NarrowbandHit],
        min_snr: f64,
        max_bandwidth_hz: f64,
    ) -> RfiVerdict {
        let bw_cap = max_bandwidth_hz.clamp(1.0, 100.0);
        if hit.bandwidth_hz > bw_cap {
            return RfiVerdict::RejectedBroadbandAstrophysical;
        }
        if hit.snr < min_snr {
            return RfiVerdict::RejectedLowSnr;
        }
        if hit.drift_hz_per_s.abs() > 50.0 {
            return RfiVerdict::RejectedDriftOutOfBounds;
        }
        if hit.drift_hz_per_s.abs() < 1e-4 {
            return RfiVerdict::RejectedZeroDriftTerrestrial;
        }
        if !hit.seen_in_on_source || hit.seen_in_off_source {
            return RfiVerdict::RejectedOffSourceRfi;
        }

        let target_norm = hit.normalized_drift().abs();
        let lookalike_found = catalog_rfi_hits.iter().any(|other| {
            other.id != hit.id
                && other.seen_in_off_source
                && (other.normalized_drift().abs() - target_norm).abs() <= target_norm * 0.05
        });

        if lookalike_found {
            return RfiVerdict::RejectedBlc1IntermodulationLookalike;
        }

        RfiVerdict::PromotedSignalOfInterest
    }

    pub fn run_synthetic_injection_recall(min_snr: f64) -> f64 {
        let synthetic_truth = [
            NarrowbandHit {
                id: "SYN-1".into(),
                freq_mhz: 1420.410,
                bandwidth_hz: 2.5,
                drift_hz_per_s: -0.42,
                snr: min_snr + 4.0,
                seen_in_on_source: true,
                seen_in_off_source: false,
            },
            NarrowbandHit {
                id: "SYN-2".into(),
                freq_mhz: 2295.100,
                bandwidth_hz: 4.0,
                drift_hz_per_s: 1.33,
                snr: min_snr + 9.0,
                seen_in_on_source: true,
                seen_in_off_source: false,
            },
            NarrowbandHit {
                id: "SYN-3".into(),
                freq_mhz: 4820.000,
                bandwidth_hz: 1.8,
                drift_hz_per_s: 0.71,
                snr: min_snr + 2.5,
                seen_in_on_source: true,
                seen_in_off_source: false,
            },
        ];

        let recovered = synthetic_truth
            .iter()
            .filter(|h| Self::verify(h, &[], min_snr) == RfiVerdict::PromotedSignalOfInterest)
            .count();

        recovered as f64 / synthetic_truth.len() as f64
    }
}

#[derive(Debug, Clone)]
pub struct EnvironmentalSnapshot {
    pub infrasound_db_spl_1_20hz: f64,
    pub carbon_monoxide_ppm: f64,
    pub magnetic_variance_nt: f64,
    pub ambient_lux: f64,
    pub ads_b_transponder_match: bool,
    pub spectral_subtraction_alpha: f64,
}

impl EnvironmentalSnapshot {
    pub fn confounder_flags(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        if self.infrasound_db_spl_1_20hz >= 65.0 {
            flags.push("CONFOUNDER: Elevated infrasound (>=65 dB SPL, ocular resonance risk)");
        }
        if self.carbon_monoxide_ppm >= 9.0 {
            flags.push("SAFETY/CONFOUNDER: Carbon monoxide >=9 ppm (hypoxia hallucination risk)");
        }
        if self.magnetic_variance_nt >= 5.0 {
            flags.push("CONFOUNDER: Localized micro-EMF spatial variance (>=5 nT)");
        }
        if self.ambient_lux < 0.1 {
            flags.push("CONFOUNDER: Extreme visual deprivation (<0.1 lux)");
        }
        if self.ads_b_transponder_match {
            flags.push("GROUND_TRUTH: Correlated with ADS-B aircraft transponder");
        }
        if self.spectral_subtraction_alpha > 2.0 {
            flags.push("DSP_ARTIFACT: Aggressive spectral subtraction (pseudo-formant musical noise)");
        }
        flags
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SensorModality {
    OpticalVisible,
    ThermalLwir,
    RadioBroadband1600Mhz,
    Magnetometer3Axis,
    AcousticInfrasonicUltrasonic,
    RadiationGeigerGamma,
    PassiveRadar,
}

#[derive(Debug, Clone)]
pub struct SensorTrigger {
    pub modality: SensorModality,
    pub timestamp_ns: u128,
    pub sigma_above_baseline: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HepSignificanceTier {
    BackgroundOrVetoed,
    SingleSensorOutlier,
    Ambiguity3Sigma,
    ScientificAnomaly5Sigma,
}

pub struct MultiSensorFusionEngine;

impl MultiSensorFusionEngine {
    /// Evaluates multi-sensor coincidence using a sliding time window of width `window_ns`
    /// over sorted trigger timestamps, selecting the strongest multi-modality cluster.
    pub fn evaluate_coincidence(
        triggers: &[SensorTrigger],
        window_ns: u128,
        env: &EnvironmentalSnapshot,
    ) -> (HepSignificanceTier, f64, Vec<&'static str>) {
        let flags = env.confounder_flags();
        if env.ads_b_transponder_match || env.carbon_monoxide_ppm >= 9.0 {
            return (HepSignificanceTier::BackgroundOrVetoed, 0.0, flags);
        }
        if triggers.is_empty() {
            return (HepSignificanceTier::BackgroundOrVetoed, 0.0, flags);
        }

        let mut sorted: Vec<&SensorTrigger> = triggers.iter().collect();
        sorted.sort_by_key(|t| t.timestamp_ns);

        let mut best_count = 0usize;
        let mut best_sigma = f64::NEG_INFINITY;
        let mut max_single = f64::NEG_INFINITY;

        for (i, anchor) in sorted.iter().enumerate() {
            if anchor.sigma_above_baseline > max_single {
                max_single = anchor.sigma_above_baseline;
            }
            let t_start = anchor.timestamp_ns;
            let mut per_modality: Vec<(SensorModality, f64)> = Vec::new();
            for trig in &sorted[i..] {
                if trig.timestamp_ns.saturating_sub(t_start) > window_ns {
                    break;
                }
                if let Some((_, existing_sigma)) =
                    per_modality.iter_mut().find(|(m, _)| *m == trig.modality)
                {
                    if trig.sigma_above_baseline > *existing_sigma {
                        *existing_sigma = trig.sigma_above_baseline;
                    }
                } else {
                    per_modality.push((trig.modality, trig.sigma_above_baseline));
                }
            }

            let count = per_modality.len();
            if count >= 2 {
                let z_sum: f64 = per_modality.iter().map(|(_, s)| *s).sum();
                let combined_sigma = z_sum / (count as f64).sqrt();
                if combined_sigma > best_sigma {
                    best_sigma = combined_sigma;
                    best_count = count;
                }
            }
        }

        if best_count < 2 {
            return (HepSignificanceTier::SingleSensorOutlier, max_single, flags);
        }

        let tier = if best_sigma >= 5.0 {
            HepSignificanceTier::ScientificAnomaly5Sigma
        } else if best_sigma >= 3.0 {
            HepSignificanceTier::Ambiguity3Sigma
        } else {
            HepSignificanceTier::BackgroundOrVetoed
        };

        (tier, best_sigma, flags)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SightlineRay {
    pub origin_enu_m: [f64; 3],
    pub unit_dir: [f64; 3],
}

impl SightlineRay {
    /// Constructs a 3D ENU `[East, North, Up]` unit sightline ray from standard
    /// geographic compass azimuth (`0° = North`, `90° = East`, clockwise) and elevation.
    pub fn from_az_el(origin_enu_m: [f64; 3], azimuth_deg: f64, elevation_deg: f64) -> Self {
        let az = azimuth_deg.to_radians();
        let el = elevation_deg.to_radians();
        Self {
            origin_enu_m,
            unit_dir: [el.cos() * az.sin(), el.cos() * az.cos(), el.sin()],
        }
    }
}

pub fn triangulate_3d(rays: &[SightlineRay]) -> Option<[f64; 3]> {
    if rays.len() < 2 {
        return None;
    }
    let mut a = [[0.0f64; 3]; 3];
    let mut b = [0.0f64; 3];

    for ray in rays {
        let u = ray.unit_dir;
        let norm = (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt();
        if norm < 1e-12 {
            return None;
        }
        let u = [u[0] / norm, u[1] / norm, u[2] / norm];
        let p = ray.origin_enu_m;

        let mut m = [[0.0f64; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] = if r == c { 1.0 } else { 0.0 } - u[r] * u[c];
                a[r][c] += m[r][c];
            }
            b[r] += m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2];
        }
    }

    let det = det3(a);
    if det.abs() < 1e-10 {
        return None;
    }

    let mut a0 = a;
    let mut a1 = a;
    let mut a2 = a;
    for r in 0..3 {
        a0[r][0] = b[r];
        a1[r][1] = b[r];
        a2[r][2] = b[r];
    }

    Some([det3(a0) / det, det3(a1) / det, det3(a2) / det])
}

fn det3(m: [[f64; 3]; 3]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetvClade {
    HumanTechnology,
    NaturalPhenomena,
    PossibleEtiProbe,
    Indeterminant,
}

#[derive(Debug, Clone)]
pub struct ValleeDavisEventRecord {
    pub event_id: String,
    pub svp_rating: (u8, u8, u8),
    pub layer1_physical: String,
    pub layer2_anti_physical: Option<String>,
    pub layer3_psychological: Option<String>,
    pub layer4_physiological: Option<String>,
    pub layer5_psychic_secondary: Option<String>,
    pub layer6_cultural_impact: Option<String>,
    pub setv_clade: SetvClade,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PostDetectionState {
    CandidateLogged,
    IndependentVerificationInProgress,
    RuledOutPromptlyDisclosed { reason: String },
    ConfirmedOpenlyDisseminated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GovernanceError {
    InsufficientIndependentFacilities { current: usize, required: usize },
    InsufficientGeographicArchives { current: usize, required: usize },
    InvalidStateTransition,
    ReplyBlockedPendingInternationalConsultation,
}

#[derive(Debug, Clone)]
pub struct Iaa2026CaseFile {
    pub case_id: String,
    pub state: PostDetectionState,
    pub verifying_facilities: HashSet<String>,
    pub archive_repositories: HashSet<String>,
    pub itu_protected_band_mhz: Option<f64>,
    pub researcher_media_opt_out: bool,
    pub international_reply_mandate: bool,
}

impl Iaa2026CaseFile {
    pub fn open_candidate(case_id: impl Into<String>, researcher_media_opt_out: bool) -> Self {
        Self {
            case_id: case_id.into(),
            state: PostDetectionState::CandidateLogged,
            verifying_facilities: HashSet::new(),
            archive_repositories: HashSet::new(),
            itu_protected_band_mhz: None,
            researcher_media_opt_out,
            international_reply_mandate: false,
        }
    }

    pub fn start_verification(&mut self) -> Result<(), GovernanceError> {
        if self.state != PostDetectionState::CandidateLogged {
            return Err(GovernanceError::InvalidStateTransition);
        }
        self.state = PostDetectionState::IndependentVerificationInProgress;
        Ok(())
    }

    pub fn add_facility_confirmation(&mut self, facility_name: impl Into<String>) {
        self.verifying_facilities.insert(facility_name.into());
    }

    pub fn commit_archive_mirror(&mut self, region_uri: impl Into<String>) {
        self.archive_repositories.insert(region_uri.into());
    }

    pub fn request_itu_frequency_protection(&mut self, freq_mhz: f64) {
        self.itu_protected_band_mhz = Some(freq_mhz);
    }

    pub fn rule_out_and_disclose(&mut self, reason: impl Into<String>) {
        self.state = PostDetectionState::RuledOutPromptlyDisclosed {
            reason: reason.into(),
        };
    }

    pub fn confirm_detection(&mut self) -> Result<(), GovernanceError> {
        if self.state != PostDetectionState::IndependentVerificationInProgress {
            return Err(GovernanceError::InvalidStateTransition);
        }
        if self.verifying_facilities.len() < 2 {
            return Err(GovernanceError::InsufficientIndependentFacilities {
                current: self.verifying_facilities.len(),
                required: 2,
            });
        }
        if self.archive_repositories.len() < 2 {
            return Err(GovernanceError::InsufficientGeographicArchives {
                current: self.archive_repositories.len(),
                required: 2,
            });
        }
        self.state = PostDetectionState::ConfirmedOpenlyDisseminated;
        Ok(())
    }

    pub fn authorize_reply_check(&self) -> Result<(), GovernanceError> {
        if self.state == PostDetectionState::ConfirmedOpenlyDisseminated
            && self.international_reply_mandate
        {
            Ok(())
        } else {
            Err(GovernanceError::ReplyBlockedPendingInternationalConsultation)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xor_balancing_neutralizes_static_hardware_bias() {
        let stuck_high = vec![true; 200];
        let sum = PreRegisteredEpoch::xor_balance_trial(&stuck_high).unwrap();
        assert_eq!(sum, 100);
    }

    #[test]
    fn blc1_filter_catches_intermodulation_lookalike_and_passes_injection() {
        let candidate = NarrowbandHit {
            id: "blc1".into(),
            freq_mhz: 982.002,
            bandwidth_hz: 3.0,
            drift_hz_per_s: 0.14,
            snr: 18.0,
            seen_in_on_source: true,
            seen_in_off_source: false,
        };
        let rfi_twin = NarrowbandHit {
            id: "lookalike_1".into(),
            freq_mhz: 1964.004,
            bandwidth_hz: 3.0,
            drift_hz_per_s: 0.28,
            snr: 42.0,
            seen_in_on_source: true,
            seen_in_off_source: true,
        };
        assert_eq!(
            Blc1VerificationFilter::verify(&candidate, &[rfi_twin], 5.0),
            RfiVerdict::RejectedBlc1IntermodulationLookalike
        );
        assert_eq!(
            Blc1VerificationFilter::run_synthetic_injection_recall(8.0),
            1.0
        );
    }

    #[test]
    fn compass_azimuth_maps_north_and_east_to_enu() {
        let north = SightlineRay::from_az_el([0.0, 0.0, 0.0], 0.0, 0.0);
        assert!(north.unit_dir[0].abs() < 1e-9);
        assert!((north.unit_dir[1] - 1.0).abs() < 1e-9);
        let east = SightlineRay::from_az_el([0.0, 0.0, 0.0], 90.0, 0.0);
        assert!((east.unit_dir[0] - 1.0).abs() < 1e-9);
        assert!(east.unit_dir[1].abs() < 1e-9);
    }

    #[test]
    fn sdr_bandwidth_cap_accepts_unresolved_65k_fft_narrowband_peak() {
        let hit = NarrowbandHit {
            id: "SDR-BIN-1024".into(),
            freq_mhz: 1420.406,
            bandwidth_hz: 31.25,
            drift_hz_per_s: -0.37,
            snr: 14.0,
            seen_in_on_source: true,
            seen_in_off_source: false,
        };
        assert_eq!(
            Blc1VerificationFilter::verify_with_max_bw(&hit, &[], 8.0, 46.875),
            RfiVerdict::PromotedSignalOfInterest
        );
    }

    #[test]
    fn triangulates_3d_target_from_two_observatories() {
        let r1 = SightlineRay {
            origin_enu_m: [0.0, 0.0, 0.0],
            unit_dir: [1.0, 1.0, 1.0],
        };
        let r2 = SightlineRay {
            origin_enu_m: [2000.0, 0.0, 0.0],
            unit_dir: [-1.0, 1.0, 1.0],
        };
        let est = triangulate_3d(&[r1, r2]).unwrap();
        assert!((est[0] - 1000.0).abs() < 1e-6);
        assert!((est[1] - 1000.0).abs() < 1e-6);
        assert!((est[2] - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn fusion_sliding_window_finds_later_cluster_and_vetoes_adsb() {
        let triggers = vec![
            SensorTrigger {
                modality: SensorModality::OpticalVisible,
                timestamp_ns: 100,
                sigma_above_baseline: 2.1,
            },
            SensorTrigger {
                modality: SensorModality::ThermalLwir,
                timestamp_ns: 1_000_000,
                sigma_above_baseline: 4.0,
            },
            SensorTrigger {
                modality: SensorModality::RadioBroadband1600Mhz,
                timestamp_ns: 1_000_250,
                sigma_above_baseline: 4.5,
            },
            SensorTrigger {
                modality: SensorModality::Magnetometer3Axis,
                timestamp_ns: 1_000_400,
                sigma_above_baseline: 3.5,
            },
        ];

        let clean_env = EnvironmentalSnapshot {
            infrasound_db_spl_1_20hz: 40.0,
            carbon_monoxide_ppm: 0.0,
            magnetic_variance_nt: 1.2,
            ambient_lux: 12.0,
            ads_b_transponder_match: false,
            spectral_subtraction_alpha: 1.0,
        };
        let (tier, sigma, _) =
            MultiSensorFusionEngine::evaluate_coincidence(&triggers, 1_000, &clean_env);
        assert_eq!(tier, HepSignificanceTier::ScientificAnomaly5Sigma);
        assert!(sigma >= 5.0);

        let mut aircraft_env = clean_env;
        aircraft_env.ads_b_transponder_match = true;
        let (veto_tier, _, _) =
            MultiSensorFusionEngine::evaluate_coincidence(&triggers, 1_000, &aircraft_env);
        assert_eq!(veto_tier, HepSignificanceTier::BackgroundOrVetoed);
    }

    #[test]
    fn iaa_2026_blocks_confirmation_without_dual_geo_archives() {
        let mut case = Iaa2026CaseFile::open_candidate("SOI-2026-01", true);
        case.start_verification().unwrap();
        case.add_facility_confirmation("Green Bank Telescope (US)");
        case.add_facility_confirmation("Parkes Murriyang (AU)");
        case.commit_archive_mirror("repo://north-america/seti-archive");

        assert_eq!(
            case.confirm_detection(),
            Err(GovernanceError::InsufficientGeographicArchives {
                current: 1,
                required: 2
            })
        );

        case.commit_archive_mirror("repo://europe/esa-open-mirror");
        assert!(case.confirm_detection().is_ok());
        assert_eq!(
            case.authorize_reply_check(),
            Err(GovernanceError::ReplyBlockedPendingInternationalConsultation)
        );
    }
}
