//! Five Cross-Domain Experimental Protocols (XenoLink v0.6)

use crate::aegis_sandbox::{CustodianShare, DarkForestGate, GateError};
use crate::hardware;
use crate::protocol_v2::{Iaa2026CaseFile, PostDetectionState};
use crate::rosetta_compiler::RosettaCompiler;
use crate::xeno_decoder::XenoDecoder;
use crate::{sha256_hex, SplitMix64};
use std::f64::consts::PI;
use std::fmt;

// ============================================================================
// CONJECTURE 1: Universal "Null Manifold" (Cross-Domain β-VAE & Reverse Search)
// ============================================================================

#[derive(Debug, Clone)]
pub struct ManifoldScore {
    pub recon_mse: f64,
    pub kl_divergence: f64,
    pub beta_loss: f64,
    pub latent_mu: Vec<f64>,
    pub is_off_manifold_anomaly: bool,
}

#[derive(Debug, Clone)]
pub struct BetaVaeManifold {
    pub input_dim: usize,
    pub latent_dim: usize,
    pub beta: f64,
    w_mu: Vec<Vec<f64>>,
    b_mu: Vec<f64>,
    w_logvar: Vec<Vec<f64>>,
    b_logvar: Vec<f64>,
    w_dec: Vec<Vec<f64>>,
    b_dec: Vec<f64>,
    feature_min: Vec<f64>,
    feature_max: Vec<f64>,
    pub calibrated_threshold: f64,
}

impl BetaVaeManifold {
    pub fn new(input_dim: usize, latent_dim: usize, beta: f64, seed: u64) -> Self {
        let mut rng = SplitMix64::new(seed);
        let scale_enc = (1.0 / input_dim.max(1) as f64).sqrt() * 0.5;
        let scale_dec = (1.0 / latent_dim.max(1) as f64).sqrt() * 0.5;

        let mut init_mat = |rows: usize, cols: usize, scale: f64| -> Vec<Vec<f64>> {
            (0..rows)
                .map(|_| (0..cols).map(|_| rng.next_normal() * scale).collect())
                .collect()
        };

        Self {
            input_dim,
            latent_dim,
            beta,
            w_mu: init_mat(latent_dim, input_dim, scale_enc),
            b_mu: vec![0.0; latent_dim],
            w_logvar: init_mat(latent_dim, input_dim, scale_enc * 0.2),
            b_logvar: vec![-1.0; latent_dim],
            w_dec: init_mat(input_dim, latent_dim, scale_dec),
            b_dec: vec![0.0; input_dim],
            feature_min: vec![0.0; input_dim],
            feature_max: vec![1.0; input_dim],
            calibrated_threshold: 0.05,
        }
    }

    fn sigmoid(x: f64) -> f64 {
        1.0 / (1.0 + (-x.clamp(-30.0, 30.0)).exp())
    }

    fn fit_feature_bounds(&mut self, patches: &[Vec<f64>]) {
        let mut mins = vec![f64::INFINITY; self.input_dim];
        let mut maxs = vec![f64::NEG_INFINITY; self.input_dim];
        let mut count = 0usize;

        for x in patches {
            if x.len() != self.input_dim {
                continue;
            }
            count += 1;
            for i in 0..self.input_dim {
                if x[i].is_finite() {
                    if x[i] < mins[i] {
                        mins[i] = x[i];
                    }
                    if x[i] > maxs[i] {
                        maxs[i] = x[i];
                    }
                }
            }
        }
        if count == 0 {
            return;
        }
        for i in 0..self.input_dim {
            if !mins[i].is_finite() || !maxs[i].is_finite() {
                self.feature_min[i] = 0.0;
                self.feature_max[i] = 1.0;
            } else if (maxs[i] - mins[i]).abs() < 1e-9 {
                self.feature_min[i] = mins[i] - 0.5;
                self.feature_max[i] = mins[i] + 0.5;
            } else {
                self.feature_min[i] = mins[i];
                self.feature_max[i] = maxs[i];
            }
        }
    }

    fn normalize_into(&self, raw: &[f64]) -> Vec<f64> {
        let mut out = vec![0.5; self.input_dim];
        let n = self.input_dim.min(raw.len());
        for i in 0..n {
            let span = (self.feature_max[i] - self.feature_min[i]).max(1e-9);
            let v = if raw[i].is_finite() {
                (raw[i] - self.feature_min[i]) / span
            } else {
                0.5
            };
            // Keep values finite while preserving large out-of-range excursions for anomaly scoring.
            out[i] = v.clamp(-4.0, 5.0);
        }
        out
    }

    pub fn train_on_background(
        &mut self,
        background_patches: &[Vec<f64>],
        epochs: usize,
        lr: f64,
        seed: u64,
    ) {
        if background_patches.is_empty() {
            return;
        }
        self.fit_feature_bounds(background_patches);
        let normed: Vec<Vec<f64>> = background_patches
            .iter()
            .filter(|x| x.len() == self.input_dim)
            .map(|x| self.normalize_into(x))
            .collect();
        if normed.is_empty() {
            return;
        }

        let mut rng = SplitMix64::new(seed);

        for _ in 0..epochs {
            for x in &normed {
                let mut mu = vec![0.0; self.latent_dim];
                let mut logvar = vec![0.0; self.latent_dim];
                let mut eps = vec![0.0; self.latent_dim];
                let mut std_z = vec![0.0; self.latent_dim];
                let mut z = vec![0.0; self.latent_dim];

                for j in 0..self.latent_dim {
                    let mut m = self.b_mu[j];
                    let mut lv = self.b_logvar[j];
                    for (i, &xi) in x.iter().enumerate().take(self.input_dim) {
                        m += self.w_mu[j][i] * xi;
                        lv += self.w_logvar[j][i] * xi;
                    }
                    lv = lv.clamp(-6.0, 2.0);
                    let e = rng.next_normal();
                    let s = (0.5 * lv).exp();
                    mu[j] = m;
                    logvar[j] = lv;
                    eps[j] = e;
                    std_z[j] = s;
                    z[j] = m + s * e;
                }

                let mut d_pre_dec = vec![0.0; self.input_dim];
                let inv_d = 2.0 / self.input_dim as f64;
                for i in 0..self.input_dim {
                    let mut pre = self.b_dec[i];
                    for (j, &zj) in z.iter().enumerate().take(self.latent_dim) {
                        pre += self.w_dec[i][j] * zj;
                    }
                    let sig = Self::sigmoid(pre);
                    d_pre_dec[i] = inv_d * (sig - x[i]) * sig * (1.0 - sig);
                }

                let mut d_z = vec![0.0; self.latent_dim];
                for (j, dz) in d_z.iter_mut().enumerate().take(self.latent_dim) {
                    let mut acc = 0.0;
                    for (i, &dp) in d_pre_dec.iter().enumerate().take(self.input_dim) {
                        acc += dp * self.w_dec[i][j];
                    }
                    *dz = acc;
                }

                for (i, &dp) in d_pre_dec.iter().enumerate().take(self.input_dim) {
                    self.b_dec[i] -= lr * dp;
                    for (j, &zj) in z.iter().enumerate().take(self.latent_dim) {
                        self.w_dec[i][j] -= lr * dp * zj;
                    }
                }

                let kl_scale = self.beta / self.latent_dim as f64;
                for j in 0..self.latent_dim {
                    let d_mu = d_z[j] + kl_scale * mu[j];
                    let d_lv =
                        d_z[j] * 0.5 * std_z[j] * eps[j] + kl_scale * 0.5 * (logvar[j].exp() - 1.0);
                    self.b_mu[j] -= lr * d_mu;
                    self.b_logvar[j] -= lr * d_lv;
                    for (i, &xi) in x.iter().enumerate().take(self.input_dim) {
                        self.w_mu[j][i] -= lr * d_mu * xi;
                        self.w_logvar[j][i] -= lr * d_lv * xi;
                    }
                }
            }
        }

        let losses: Vec<f64> = background_patches
            .iter()
            .filter(|x| x.len() == self.input_dim)
            .map(|x| self.score_patch(x).beta_loss)
            .collect();
        if !losses.is_empty() {
            let mean = losses.iter().sum::<f64>() / losses.len() as f64;
            let var = losses.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / losses.len() as f64;
            self.calibrated_threshold = mean + 3.0 * var.sqrt().max(1e-4);
        }
    }

    pub fn score_patch(&self, raw_x: &[f64]) -> ManifoldScore {
        let x = self.normalize_into(raw_x);
        let mut mu = vec![0.0; self.latent_dim];
        let mut kl = 0.0;

        for (j, mu_j) in mu.iter_mut().enumerate().take(self.latent_dim) {
            let mut m = self.b_mu[j];
            let mut lv = self.b_logvar[j];
            for (i, &xi) in x.iter().enumerate().take(self.input_dim) {
                m += self.w_mu[j][i] * xi;
                lv += self.w_logvar[j][i] * xi;
            }
            lv = lv.clamp(-6.0, 2.0);
            *mu_j = m;
            kl += -0.5 * (1.0 + lv - m * m - lv.exp());
        }
        kl /= self.latent_dim.max(1) as f64;

        let mut mse = 0.0;
        for (i, &xi) in x.iter().enumerate().take(self.input_dim) {
            let mut pre = self.b_dec[i];
            for (j, &mu_j) in mu.iter().enumerate().take(self.latent_dim) {
                pre += self.w_dec[i][j] * mu_j;
            }
            let x_hat = Self::sigmoid(pre);
            mse += (x_hat - xi).powi(2);
        }
        mse /= self.input_dim.max(1) as f64;

        let beta_loss = mse + self.beta * kl;
        ManifoldScore {
            recon_mse: mse,
            kl_divergence: kl,
            beta_loss,
            latent_mu: mu,
            is_off_manifold_anomaly: beta_loss > self.calibrated_threshold,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReverseArchiveIndex {
    entries: Vec<(String, Vec<f64>)>,
}

impl ReverseArchiveIndex {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn insert_known_rfi(&mut self, label: impl Into<String>, latent: Vec<f64>) {
        self.entries.push((label.into(), latent));
    }

    pub fn nearest_rfi_match(&self, query: &[f64]) -> Option<(String, f64)> {
        self.entries
            .iter()
            .map(|(label, vec)| (label.clone(), cosine_similarity(query, vec)))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
    }
}

impl Default for ReverseArchiveIndex {
    fn default() -> Self {
        Self::new()
    }
}

fn cosine_similarity(a: &[f64], b: &[f64]) -> f64 {
    let dot: f64 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let na: f64 = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    let nb: f64 = b.iter().map(|y| y * y).sum::<f64>().sqrt();
    if na < 1e-12 || nb < 1e-12 {
        0.0
    } else {
        dot / (na * nb)
    }
}

pub fn classical_taylor_tree_efficiency(drift_hz_per_s: f64, unit_drift_hz_per_s: f64) -> f64 {
    let d = drift_hz_per_s.abs();
    if d <= unit_drift_hz_per_s {
        1.0
    } else {
        let smeared_channels = (d / unit_drift_hz_per_s).ceil();
        1.0 / smeared_channels
    }
}

// ============================================================================
// CONJECTURE 2: Entangled-Witness qRNG Litmus Test (Breaking PAP vs. DAT)
// ============================================================================

#[derive(Debug, Clone, Copy)]
pub struct BellChshTrial {
    pub a_basis: u8,
    pub b_basis: u8,
    pub outcome_a: i8,
    pub outcome_b: i8,
}

#[derive(Debug, Clone)]
pub struct ChshReport {
    pub s_witness: f64,
    pub s_std_err: f64,
    pub sigma_above_classical: f64,
    pub min_pair_count: usize,
    pub bell_violated: bool,
    pub min_entropy_bound_per_bit: f64,
}

/// Computes the Bell-CHSH witness S = |E(0,0) - E(0,1) + E(1,0) + E(1,1)|,
/// its standard error from binomial correlator variance, sigma above the
/// classical bound S <= 2, and device-independent conditional min-entropy lower bound.
pub fn compute_chsh_witness(trials: &[BellChshTrial]) -> ChshReport {
    let mut sums = [[0.0f64; 2]; 2];
    let mut counts = [[0usize; 2]; 2];

    for t in trials {
        let a = (t.a_basis & 1) as usize;
        let b = (t.b_basis & 1) as usize;
        sums[a][b] += (t.outcome_a * t.outcome_b) as f64;
        counts[a][b] += 1;
    }

    let corr = |a: usize, b: usize| -> f64 {
        if counts[a][b] == 0 {
            0.0
        } else {
            sums[a][b] / counts[a][b] as f64
        }
    };

    let min_pair_count = counts[0][0]
        .min(counts[0][1])
        .min(counts[1][0])
        .min(counts[1][1]);

    let e00 = corr(0, 0);
    let e01 = corr(0, 1);
    let e10 = corr(1, 0);
    let e11 = corr(1, 1);
    let s = (e00 - e01 + e10 + e11).abs();

    let pair_var = |e: f64, n: usize| -> f64 {
        if n == 0 {
            f64::INFINITY
        } else {
            let nf = n as f64;
            ((1.0 - e * e).max(0.0) / nf).max(1.0 / (nf * nf))
        }
    };
    let total_var = pair_var(e00, counts[0][0])
        + pair_var(e01, counts[0][1])
        + pair_var(e10, counts[1][0])
        + pair_var(e11, counts[1][1]);
    let s_std_err = if total_var.is_finite() {
        total_var.sqrt()
    } else {
        f64::INFINITY
    };

    let sigma_above_classical = if min_pair_count > 0 && s > 2.0 && s_std_err.is_finite() && s_std_err > 0.0 {
        (s - 2.0) / s_std_err
    } else {
        0.0
    };

    // Require >= 10 trials in every basis pair and >= 3σ above the classical S=2 bound.
    let bell_violated = min_pair_count >= 10 && s > 2.0 && sigma_above_classical >= 3.0;

    let s_clamped = s.clamp(2.0, 2.0 * 2.0_f64.sqrt());
    let inner = (2.0 - (s_clamped * s_clamped) / 4.0).max(0.0).sqrt();
    let min_entropy = if bell_violated {
        (1.0 - (1.0 + inner).log2()).max(0.0)
    } else {
        0.0
    };

    ChshReport {
        s_witness: s,
        s_std_err,
        sigma_above_classical,
        min_pair_count,
        bell_violated,
        min_entropy_bound_per_bit: min_entropy,
    }
}

pub fn simulate_bell_trials(count: usize, visibility: f64, seed: u64) -> Vec<BellChshTrial> {
    let mut rng = SplitMix64::new(seed);
    let vis = visibility.clamp(0.0, 1.0);
    let ideal = std::f64::consts::FRAC_1_SQRT_2;

    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        let a_basis = ((idx >> 1) & 1) as u8;
        let b_basis = (idx & 1) as u8;
        let target_e = if a_basis == 0 && b_basis == 1 {
            -ideal * vis
        } else {
            ideal * vis
        };
        let outcome_a = if rng.next_f64() < 0.5 { 1i8 } else { -1i8 };
        let p_same = 0.5 * (1.0 + target_e);
        let outcome_b = if rng.next_f64() < p_same {
            outcome_a
        } else {
            -outcome_a
        };
        out.push(BellChshTrial {
            a_basis,
            b_basis,
            outcome_a,
            outcome_b,
        });
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LitmusVerdict {
    NullConsistentWithChance,
    DatSelectionSupported,
    PapPhysicalPerturbationCandidate,
    DeviceIndependenceCompromised,
}

#[derive(Debug, Clone)]
pub struct LitmusForkReport {
    pub zener_pap_slope: f64,
    pub di_qrng_pap_slope: f64,
    pub mean_zener_excess_z2: f64,
    pub mean_di_excess_z2: f64,
    pub chsh_delta: f64,
    pub verdict: LitmusVerdict,
}

pub struct EntangledWitnessLitmus;

impl EntangledWitnessLitmus {
    pub fn evaluate_fork(
        zener_z2_by_n: &[(usize, f64)],
        di_qrng_z2_by_n: &[(usize, f64)],
        chsh_baseline: &ChshReport,
        chsh_active: &ChshReport,
    ) -> LitmusForkReport {
        let zener_slope = ols_slope_z2_vs_n(zener_z2_by_n);
        let di_slope = ols_slope_z2_vs_n(di_qrng_z2_by_n);
        let mean_zener = mean_excess_z2(zener_z2_by_n);
        let mean_di = mean_excess_z2(di_qrng_z2_by_n);
        let chsh_delta = chsh_active.s_witness - chsh_baseline.s_witness;

        let verdict = if !chsh_active.bell_violated {
            LitmusVerdict::DeviceIndependenceCompromised
        } else if mean_zener.abs() < 0.25 && mean_di.abs() < 0.25 {
            LitmusVerdict::NullConsistentWithChance
        } else if zener_slope > 1e-4 || di_slope > 1e-4 || chsh_delta.abs() > 0.15 {
            LitmusVerdict::PapPhysicalPerturbationCandidate
        } else {
            LitmusVerdict::DatSelectionSupported
        };

        LitmusForkReport {
            zener_pap_slope: zener_slope,
            di_qrng_pap_slope: di_slope,
            mean_zener_excess_z2: mean_zener,
            mean_di_excess_z2: mean_di,
            chsh_delta,
            verdict,
        }
    }
}

fn mean_excess_z2(series: &[(usize, f64)]) -> f64 {
    if series.is_empty() {
        return 0.0;
    }
    series.iter().map(|(_, z2)| z2 - 1.0).sum::<f64>() / series.len() as f64
}

fn ols_slope_z2_vs_n(series: &[(usize, f64)]) -> f64 {
    if series.len() < 2 {
        return 0.0;
    }
    let m = series.len() as f64;
    let sx: f64 = series.iter().map(|(n, _)| *n as f64).sum();
    let sy: f64 = series.iter().map(|(_, z2)| z2 - 1.0).sum();
    let sxx: f64 = series.iter().map(|(n, _)| (*n as f64).powi(2)).sum();
    let sxy: f64 = series.iter().map(|(n, z2)| (*n as f64) * (z2 - 1.0)).sum();
    let den = m * sxx - sx * sx;
    if den.abs() < 1e-12 {
        0.0
    } else {
        (m * sxy - sx * sy) / den
    }
}

// ============================================================================
// CONJECTURE 3: Resolution-Induced Target Mimicry (Unitary + Orthogonal Veto)
// ============================================================================

#[derive(Debug, Clone, Copy)]
pub struct Complex64 {
    pub re: f64,
    pub im: f64,
}

impl Complex64 {
    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }
    pub fn norm_sq(self) -> f64 {
        self.re * self.re + self.im * self.im
    }
    pub fn abs(self) -> f64 {
        self.norm_sq().sqrt()
    }
}

pub fn unitary_dft(frame: &[f64]) -> Vec<Complex64> {
    let n = frame.len();
    if n == 0 {
        return Vec::new();
    }
    let scale = 1.0 / (n as f64).sqrt();
    if n.is_power_of_two() {
        let mut buf: Vec<(f64, f64)> = frame.iter().map(|&x| (x, 0.0)).collect();
        hardware::fft_radix2(&mut buf);
        return buf
            .into_iter()
            .map(|(re, im)| Complex64::new(re * scale, im * scale))
            .collect();
    }
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let mut re = 0.0;
        let mut im = 0.0;
        for (t, &x) in frame.iter().enumerate() {
            let angle = -2.0 * PI * (k as f64) * (t as f64) / (n as f64);
            re += x * angle.cos();
            im += x * angle.sin();
        }
        out.push(Complex64::new(re * scale, im * scale));
    }
    out
}

pub fn unitary_idft(spec: &[Complex64]) -> Vec<f64> {
    let n = spec.len();
    if n == 0 {
        return Vec::new();
    }
    let scale = 1.0 / (n as f64).sqrt();
    if n.is_power_of_two() {
        let mut buf: Vec<(f64, f64)> = spec.iter().map(|c| (c.re, -c.im)).collect();
        hardware::fft_radix2(&mut buf);
        return buf.into_iter().map(|(re, _)| re * scale).collect();
    }
    let mut out = Vec::with_capacity(n);
    for t in 0..n {
        let mut re = 0.0;
        for (k, c) in spec.iter().enumerate() {
            let angle = 2.0 * PI * (k as f64) * (t as f64) / (n as f64);
            re += c.re * angle.cos() - c.im * angle.sin();
        }
        out.push(re * scale);
    }
    out
}

/// Estimates per-bin noise PSD empirically as the median power across all frames.
pub fn estimate_noise_psd(frames: &[Vec<f64>]) -> Vec<f64> {
    let Some(first) = frames.first() else {
        return Vec::new();
    };
    let n_bins = first.len();
    if n_bins == 0 {
        return Vec::new();
    }
    let specs: Vec<Vec<Complex64>> = frames
        .iter()
        .filter(|f| f.len() == n_bins)
        .map(|f| unitary_dft(f))
        .collect();
    if specs.is_empty() {
        return vec![1e-6; n_bins];
    }
    let mut psd = Vec::with_capacity(n_bins);
    for k in 0..n_bins {
        let mut vals: Vec<f64> = specs.iter().map(|s| s[k].norm_sq()).collect();
        vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = vals[vals.len() / 2];
        psd.push(med.max(1e-9));
    }
    psd
}

pub fn aggressive_spectral_subtraction(
    frames: &[Vec<f64>],
    noise_psd: &[f64],
    alpha: f64,
    floor_beta: f64,
) -> Vec<Vec<f64>> {
    frames
        .iter()
        .map(|frame| {
            let spec = unitary_dft(frame);
            let filtered: Vec<Complex64> = spec
                .iter()
                .enumerate()
                .map(|(k, &c)| {
                    let mag_sq = c.norm_sq();
                    let n_pow = noise_psd.get(k).copied().unwrap_or(0.0);
                    let cleaned_sq = (mag_sq - alpha * n_pow).max(floor_beta * mag_sq);
                    let gain = if mag_sq > 1e-12 {
                        (cleaned_sq / mag_sq).sqrt()
                    } else {
                        0.0
                    };
                    Complex64::new(c.re * gain, c.im * gain)
                })
                .collect();
            unitary_idft(&filtered)
        })
        .collect()
}

pub fn unitary_phase_preserving_denoise(
    frames: &[Vec<f64>],
    noise_psd: &[f64],
    smoothing_lambda: f64,
) -> Vec<Vec<f64>> {
    let specs: Vec<Vec<Complex64>> = frames.iter().map(|f| unitary_dft(f)).collect();
    let n_frames = specs.len();
    if n_frames == 0 {
        return Vec::new();
    }
    let n_bins = specs[0].len();
    let lam = smoothing_lambda.clamp(0.1, 10.0);

    (0..n_frames)
        .map(|t| {
            let filtered: Vec<Complex64> = (0..n_bins)
                .map(|k| {
                    let t_lo = t.saturating_sub(1);
                    let t_hi = (t + 1).min(n_frames - 1);
                    let k_lo = k.saturating_sub(1);
                    let k_hi = (k + 1).min(n_bins - 1);
                    let mut local_sum = 0.0;
                    let mut cnt = 0usize;
                    for frame in &specs[t_lo..=t_hi] {
                        for bin in &frame[k_lo..=k_hi] {
                            local_sum += bin.norm_sq();
                            cnt += 1;
                        }
                    }
                    let local_pow = local_sum / cnt.max(1) as f64;
                    let n_pow = noise_psd.get(k).copied().unwrap_or(1e-6).max(1e-6);
                    let snr_prior = ((local_pow - n_pow) / n_pow).max(0.0);
                    let gain = snr_prior / (snr_prior + lam);
                    let c = specs[t][k];
                    Complex64::new(c.re * gain, c.im * gain)
                })
                .collect();
            unitary_idft(&filtered)
        })
        .collect()
}

pub fn musical_noise_index(frames: &[Vec<f64>]) -> f64 {
    let mut mags = Vec::new();
    for frame in frames {
        for c in unitary_dft(frame) {
            mags.push(c.abs());
        }
    }
    if mags.len() < 4 {
        return 0.0;
    }
    let n = mags.len() as f64;
    let mean = mags.iter().sum::<f64>() / n;
    let var = mags.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    if var < 1e-18 {
        return 0.0;
    }
    let m4 = mags.iter().map(|x| (x - mean).powi(4)).sum::<f64>() / n;
    (m4 / (var * var)) - 3.0
}

#[derive(Debug, Clone)]
pub struct WidePsfCandidate {
    pub id: String,
    pub ra_arcsec: f64,
    pub dec_arcsec: f64,
    pub psf_radius_arcsec: f64,
    pub ir_excess_sigma: f64,
}

#[derive(Debug, Clone)]
pub struct HighResSource {
    pub id: String,
    pub ra_arcsec: f64,
    pub dec_arcsec: f64,
    pub catalog: String,
    pub radio_flux_mjy: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum OrthogonalVetoVerdict {
    VetoedPsfBlendBackgroundSource {
        interloper_id: String,
        catalog: String,
        offset_arcsec: f64,
    },
    SurvivedOrthogonalVeto,
}

pub fn orthogonal_resolution_veto(
    candidate: &WidePsfCandidate,
    high_res_catalog: &[HighResSource],
) -> OrthogonalVetoVerdict {
    for src in high_res_catalog {
        let dra = src.ra_arcsec - candidate.ra_arcsec;
        let ddec = src.dec_arcsec - candidate.dec_arcsec;
        let offset = (dra * dra + ddec * ddec).sqrt();
        if offset >= 0.3 && offset <= candidate.psf_radius_arcsec {
            return OrthogonalVetoVerdict::VetoedPsfBlendBackgroundSource {
                interloper_id: src.id.clone(),
                catalog: src.catalog.clone(),
                offset_arcsec: offset,
            };
        }
    }
    OrthogonalVetoVerdict::SurvivedOrthogonalVeto
}

// ============================================================================
// CONJECTURE 4: Epistemic-Containment Symmetry (Zero-Semantics Quarantine)
// ============================================================================

#[derive(Clone)]
pub struct QuarantinedPayload {
    source_id: String,
    raw_bits: Vec<bool>,
    ababab_localized: bool,
}

impl fmt::Debug for QuarantinedPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "QuarantinedPayload(source={}, bits={}, <REDACTED: ZERO-SEMANTICS QUARANTINE>)",
            self.source_id,
            self.raw_bits.len()
        )
    }
}

impl QuarantinedPayload {
    pub fn seal(source_id: impl Into<String>, raw_bits: Vec<bool>, ababab_localized: bool) -> Self {
        Self {
            source_id: source_id.into(),
            raw_bits,
            ababab_localized,
        }
    }

    pub fn source_id(&self) -> &str {
        &self.source_id
    }

    pub fn bit_len(&self) -> usize {
        self.raw_bits.len()
    }
}

#[derive(Debug, Clone)]
pub struct StructuralQuarantineReport {
    pub source_id: String,
    pub shannon_entropy: f64,
    pub lz77_ratio: f64,
    pub zipf_slope: f64,
    pub ababab_localized: bool,
    pub passes_structural_screen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuarantineError {
    FailedStructuralScreen,
    CaseNotConfirmedWithDualArchives,
    SemanticUnsealQuorumFailed(String),
}

pub struct QuarantineVault;

impl QuarantineVault {
    /// Detects repeating periodic structure in a byte buffer via lag coincidence
    /// and normalized autocorrelation without parsing semantics.
    pub fn detect_periodic_cadence(bytes: &[u8]) -> bool {
        let n = bytes.len().min(32_768);
        if n < 16 {
            return false;
        }
        let slice = &bytes[..n];
        let max_lag = (n / 2).min(64);

        let mean = slice.iter().map(|&b| f64::from(b)).sum::<f64>() / n as f64;
        let var = slice
            .iter()
            .map(|&b| (f64::from(b) - mean).powi(2))
            .sum::<f64>();

        for lag in 1..=max_lag {
            let pairs = n - lag;
            let mut exact = 0usize;
            let mut cov = 0.0;
            for i in 0..pairs {
                if slice[i] == slice[i + lag] {
                    exact += 1;
                }
                if var > 1e-9 {
                    cov += (f64::from(slice[i]) - mean) * (f64::from(slice[i + lag]) - mean);
                }
            }
            let exact_ratio = exact as f64 / pairs as f64;
            let autocorr = if var > 1e-9 { cov / var } else { 0.0 };
            if exact_ratio >= 0.35 || autocorr >= 0.45 {
                return true;
            }
        }
        false
    }

    /// Inspects raw bytes directly without expanding them into a 1-byte-per-bit `Vec<bool>`.
    /// When `ababab_localized` is `None`, runs `detect_periodic_cadence(bytes)`.
    pub fn inspect_bytes(
        source_id: impl Into<String>,
        bytes: &[u8],
        ababab_localized: Option<bool>,
    ) -> StructuralQuarantineReport {
        let entropy = XenoDecoder::shannon_entropy(bytes);
        let lz77 = XenoDecoder::lz77_compression_ratio(bytes);
        let zipf = XenoDecoder::zipf_slope(bytes);
        let periodic = ababab_localized.unwrap_or_else(|| Self::detect_periodic_cadence(bytes));

        let in_intelligence_band = (1.5..=7.6).contains(&entropy) && (0.15..=0.90).contains(&lz77);
        let passes = periodic && in_intelligence_band;

        StructuralQuarantineReport {
            source_id: source_id.into(),
            shannon_entropy: entropy,
            lz77_ratio: lz77,
            zipf_slope: zipf,
            ababab_localized: periodic,
            passes_structural_screen: passes,
        }
    }

    pub fn inspect_structure(payload: &QuarantinedPayload) -> StructuralQuarantineReport {
        let bytes = RosettaCompiler::bits_to_bytes(&payload.raw_bits);
        Self::inspect_bytes(&payload.source_id, &bytes, Some(payload.ababab_localized))
    }

    pub fn unseal_for_semantics(
        payload: &QuarantinedPayload,
        case_file: &Iaa2026CaseFile,
        unseal_gate: &DarkForestGate,
        shares: &[CustodianShare],
    ) -> Result<Vec<bool>, QuarantineError> {
        let report = Self::inspect_structure(payload);
        if !report.passes_structural_screen {
            return Err(QuarantineError::FailedStructuralScreen);
        }
        if case_file.state != PostDetectionState::ConfirmedOpenlyDisseminated {
            return Err(QuarantineError::CaseNotConfirmedWithDualArchives);
        }
        unseal_gate
            .verify_quorum(shares)
            .map_err(|e: GateError| QuarantineError::SemanticUnsealQuorumFailed(e.to_string()))?;

        Ok(payload.raw_bits.clone())
    }
}

// ============================================================================
// CONJECTURE 5: Closed-Loop Sham-Blinded Neuro-Telemetry for Field Contact
// ============================================================================

#[derive(Debug, Clone)]
pub struct ObserverBiometrics {
    pub timestamp_ns: u128,
    pub qeeg_gamma_25_60hz_uv2: f64,
    pub schumann_7_81hz_phase_lock: f64,
    pub hrv_coherence_ratio: f64,
    pub trait_absorption_score: f64,
    pub temporal_lobe_signs_score: f64,
}

impl ObserverBiometrics {
    pub fn is_high_coherence(&self) -> bool {
        self.hrv_coherence_ratio >= 0.80 && self.schumann_7_81hz_phase_lock >= 0.80
    }
}

#[derive(Debug, Clone)]
pub struct SkyTelemetryFrame {
    pub timestamp_ns: u128,
    pub ads_b_match: bool,
    pub norad_tle_flare_match: bool,
    pub multi_sensor_sigma: f64,
}

impl SkyTelemetryFrame {
    pub fn is_vetoed_physical_anomaly(&self) -> bool {
        !self.ads_b_match && !self.norad_tle_flare_match && self.multi_sensor_sigma >= 5.0
    }
}

#[derive(Debug, Clone)]
pub struct FieldObservationInput {
    pub observer_believed_active: bool,
    pub biometrics: ObserverBiometrics,
    pub sky_frame: SkyTelemetryFrame,
    pub subjective_contact_report: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeuroLoopVerdict {
    NullNoPhysicalCorrelation,
    ExpectationBiasOrSatelliteFlareDominated,
    ActiveCoherencePhysicalCorrelationCandidate,
}

#[derive(Debug, Clone)]
pub struct ShamBlindedReport {
    pub session_id: String,
    pub schedule_commitment_sha256: String,
    pub total_trials: usize,
    pub active_physical_hits: usize,
    pub sham_physical_hits: usize,
    pub high_coherence_physical_hits: usize,
    pub subjective_reports_during_sham_or_flare: usize,
    pub verdict: NeuroLoopVerdict,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeuroLoopError {
    InvalidTrialCount,
    SessionAlreadyFull,
    SessionIncomplete { recorded: usize, required: usize },
    InvalidScheduleFile(String),
    EntropyUnavailable(String),
}

pub struct ShamBlindedSession {
    session_id: String,
    schedule_active: Vec<bool>,
    salt_hex: String,
    schedule_commitment_sha256: String,
    observations: Vec<FieldObservationInput>,
}

impl ShamBlindedSession {
    /// Deterministic registration for reproducible offline benchmarks and unit tests.
    pub fn register(
        session_id: impl Into<String>,
        fixed_trials: usize,
        seed: u64,
    ) -> Result<Self, NeuroLoopError> {
        if fixed_trials < 4 || !fixed_trials.is_multiple_of(2) {
            return Err(NeuroLoopError::InvalidTrialCount);
        }
        let session_id = session_id.into();
        let mut schedule = Vec::with_capacity(fixed_trials);
        for i in 0..fixed_trials {
            schedule.push(i < fixed_trials / 2);
        }
        let mut rng = SplitMix64::new(seed);
        for i in (1..fixed_trials).rev() {
            let j = (rng.next_u64() as usize) % (i + 1);
            schedule.swap(i, j);
        }
        let salt_hex = format!("{seed:016x}");
        let commitment = sha256_schedule_commitment(&session_id, &schedule, &salt_hex);

        Ok(Self {
            session_id,
            schedule_active: schedule,
            salt_hex,
            schedule_commitment_sha256: commitment,
            observations: Vec::with_capacity(fixed_trials),
        })
    }

    /// Pre-registers a genuinely blinded active/sham schedule using OS CSPRNG entropy.
    pub fn register_with_os_entropy(
        session_id: impl Into<String>,
        fixed_trials: usize,
    ) -> Result<Self, NeuroLoopError> {
        if fixed_trials < 4 || !fixed_trials.is_multiple_of(2) {
            return Err(NeuroLoopError::InvalidTrialCount);
        }
        let session_id = session_id.into();
        let mut schedule = Vec::with_capacity(fixed_trials);
        for i in 0..fixed_trials {
            schedule.push(i < fixed_trials / 2);
        }

        let mut salt = [0u8; 32];
        hardware::read_os_entropy(&mut salt).map_err(NeuroLoopError::EntropyUnavailable)?;
        let mut salt_hex = String::with_capacity(64);
        for b in salt {
            salt_hex.push_str(&format!("{b:02x}"));
        }

        let mut rand_bytes = vec![0u8; fixed_trials * 8];
        hardware::read_os_entropy(&mut rand_bytes).map_err(NeuroLoopError::EntropyUnavailable)?;
        for i in (1..fixed_trials).rev() {
            let off = i * 8;
            let raw = u64::from_le_bytes([
                rand_bytes[off],
                rand_bytes[off + 1],
                rand_bytes[off + 2],
                rand_bytes[off + 3],
                rand_bytes[off + 4],
                rand_bytes[off + 5],
                rand_bytes[off + 6],
                rand_bytes[off + 7],
            ]);
            let j = (raw as usize) % (i + 1);
            schedule.swap(i, j);
        }

        let commitment = sha256_schedule_commitment(&session_id, &schedule, &salt_hex);
        Ok(Self {
            session_id,
            schedule_active: schedule,
            salt_hex,
            schedule_commitment_sha256: commitment,
            observations: Vec::with_capacity(fixed_trials),
        })
    }

    pub fn commitment_sha256(&self) -> &str {
        &self.schedule_commitment_sha256
    }

    pub fn trial_count(&self) -> usize {
        self.schedule_active.len()
    }

    /// Serializes the pre-registered schedule and SHA-256 commitment for later unblinding.
    pub fn seal_to_string(&self) -> String {
        let bits: String = self
            .schedule_active
            .iter()
            .map(|&b| if b { '1' } else { '0' })
            .collect();
        format!(
            "session_id={}\ntrials={}\nsalt_hex={}\ncommitment_sha256={}\nschedule={}\n",
            self.session_id,
            self.schedule_active.len(),
            self.salt_hex,
            self.schedule_commitment_sha256,
            bits
        )
    }

    /// Loads a previously saved schedule file and verifies its SHA-256 commitment.
    pub fn unseal_from_string(text: &str) -> Result<Self, NeuroLoopError> {
        let mut session_id: Option<String> = None;
        let mut salt_hex: Option<String> = None;
        let mut expected_commit: Option<String> = None;
        let mut schedule: Option<Vec<bool>> = None;

        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(v) = line.strip_prefix("session_id=") {
                session_id = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("salt_hex=") {
                salt_hex = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("commitment_sha256=") {
                expected_commit = Some(v.trim().to_lowercase());
            } else if let Some(v) = line.strip_prefix("schedule=") {
                let mut bits = Vec::new();
                for ch in v.trim().chars() {
                    match ch {
                        '1' => bits.push(true),
                        '0' => bits.push(false),
                        _ => {
                            return Err(NeuroLoopError::InvalidScheduleFile(
                                "schedule must contain only 0 and 1".into(),
                            ))
                        }
                    }
                }
                schedule = Some(bits);
            }
        }

        let session_id = session_id
            .ok_or_else(|| NeuroLoopError::InvalidScheduleFile("missing session_id".into()))?;
        let salt_hex = salt_hex
            .ok_or_else(|| NeuroLoopError::InvalidScheduleFile("missing salt_hex".into()))?;
        let expected_commit = expected_commit.ok_or_else(|| {
            NeuroLoopError::InvalidScheduleFile("missing commitment_sha256".into())
        })?;
        let schedule = schedule
            .ok_or_else(|| NeuroLoopError::InvalidScheduleFile("missing schedule".into()))?;

        if schedule.len() < 4 || !schedule.len().is_multiple_of(2) {
            return Err(NeuroLoopError::InvalidTrialCount);
        }
        let actual = sha256_schedule_commitment(&session_id, &schedule, &salt_hex);
        if actual != expected_commit {
            return Err(NeuroLoopError::InvalidScheduleFile(format!(
                "SHA-256 commitment mismatch (expected {expected_commit}, got {actual})"
            )));
        }

        let cap = schedule.len();
        Ok(Self {
            session_id,
            schedule_active: schedule,
            salt_hex,
            schedule_commitment_sha256: actual,
            observations: Vec::with_capacity(cap),
        })
    }

    pub fn record_observation(
        &mut self,
        obs: FieldObservationInput,
    ) -> Result<usize, NeuroLoopError> {
        if self.observations.len() >= self.schedule_active.len() {
            return Err(NeuroLoopError::SessionAlreadyFull);
        }
        self.observations.push(obs);
        Ok(self.observations.len())
    }

    pub fn unblind_and_evaluate(&self) -> Result<ShamBlindedReport, NeuroLoopError> {
        if self.observations.len() < self.schedule_active.len() {
            return Err(NeuroLoopError::SessionIncomplete {
                recorded: self.observations.len(),
                required: self.schedule_active.len(),
            });
        }

        let mut active_phys = 0usize;
        let mut sham_phys = 0usize;
        let mut high_coh_phys = 0usize;
        let mut subj_sham_or_flare = 0usize;

        for (obs, &is_active) in self.observations.iter().zip(self.schedule_active.iter()) {
            let phys = obs.sky_frame.is_vetoed_physical_anomaly();
            if phys {
                if is_active {
                    active_phys += 1;
                } else {
                    sham_phys += 1;
                }
                if obs.biometrics.is_high_coherence() {
                    high_coh_phys += 1;
                }
            }
            if obs.subjective_contact_report
                && (!is_active
                    || obs.sky_frame.norad_tle_flare_match
                    || obs.sky_frame.ads_b_match)
            {
                subj_sham_or_flare += 1;
            }
        }

        let verdict = if active_phys > sham_phys + 1 && high_coh_phys >= active_phys / 2 {
            NeuroLoopVerdict::ActiveCoherencePhysicalCorrelationCandidate
        } else if subj_sham_or_flare > 0 && active_phys <= sham_phys {
            NeuroLoopVerdict::ExpectationBiasOrSatelliteFlareDominated
        } else {
            NeuroLoopVerdict::NullNoPhysicalCorrelation
        };

        Ok(ShamBlindedReport {
            session_id: self.session_id.clone(),
            schedule_commitment_sha256: self.schedule_commitment_sha256.clone(),
            total_trials: self.schedule_active.len(),
            active_physical_hits: active_phys,
            sham_physical_hits: sham_phys,
            high_coherence_physical_hits: high_coh_phys,
            subjective_reports_during_sham_or_flare: subj_sham_or_flare,
            verdict,
        })
    }
}

fn sha256_schedule_commitment(session_id: &str, schedule: &[bool], salt_hex: &str) -> String {
    let mut msg = Vec::with_capacity(session_id.len() + salt_hex.len() + schedule.len() + 24);
    msg.extend_from_slice(b"XENOLINK-SHAM-V2:");
    msg.extend_from_slice(session_id.as_bytes());
    msg.push(b':');
    msg.extend_from_slice(salt_hex.as_bytes());
    msg.push(b':');
    for &b in schedule {
        msg.push(if b { b'1' } else { b'0' });
    }
    sha256_hex(&msg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_manifold_separates_structured_anomaly_from_natural_background() {
        let mut rng = SplitMix64::new(42);
        let bg: Vec<Vec<f64>> = (0..60)
            .map(|_| (0..16).map(|_| 0.45 + 0.08 * rng.next_f64()).collect())
            .collect();

        let mut vae = BetaVaeManifold::new(16, 4, 1.5, 99);
        vae.train_on_background(&bg, 25, 0.08, 123);

        let normal_test: Vec<f64> = (0..16).map(|_| 0.46 + 0.06 * rng.next_f64()).collect();
        let hopping_signal: Vec<f64> = (0..16)
            .map(|i| if i % 4 == 0 { 0.99 } else { 0.02 })
            .collect();

        let s_bg = vae.score_patch(&normal_test);
        let s_sig = vae.score_patch(&hopping_signal);
        assert!(s_sig.beta_loss > s_bg.beta_loss * 2.0);
        assert!(s_sig.is_off_manifold_anomaly);
        assert!(classical_taylor_tree_efficiency(1.53, 0.153) <= 0.11);
    }

    #[test]
    fn null_manifold_normalizes_unscaled_real_world_csv_ranges() {
        let mut rng = SplitMix64::new(77);
        let bg: Vec<Vec<f64>> = (0..60)
            .map(|_| (0..8).map(|_| -120.0 + 10.0 * rng.next_f64()).collect())
            .collect();
        let mut vae = BetaVaeManifold::new(8, 2, 1.5, 11);
        vae.train_on_background(&bg, 25, 0.08, 19);

        let in_dist: Vec<f64> = (0..8).map(|_| -118.0 + 6.0 * rng.next_f64()).collect();
        let out_dist: Vec<f64> = vec![-50.0, -200.0, 20.0, -190.0, 10.0, -180.0, 5.0, -170.0];
        let s_in = vae.score_patch(&in_dist);
        let s_out = vae.score_patch(&out_dist);
        assert!(s_out.beta_loss > s_in.beta_loss * 2.0);
        assert!(s_out.is_off_manifold_anomaly);
    }

    #[test]
    fn entangled_witness_distinguishes_dat_from_pap_and_rejects_tiny_samples() {
        let tiny = simulate_bell_trials(8, 1.0, 5);
        let tiny_chsh = compute_chsh_witness(&tiny);
        assert!(!tiny_chsh.bell_violated);

        let base_trials = simulate_bell_trials(4000, 0.98, 10);
        let active_trials = simulate_bell_trials(4000, 0.98, 11);
        let base_chsh = compute_chsh_witness(&base_trials);
        let active_chsh = compute_chsh_witness(&active_trials);
        assert!(base_chsh.bell_violated);
        assert!(base_chsh.sigma_above_classical >= 3.0);
        assert!(base_chsh.min_entropy_bound_per_bit > 0.2);

        let dat_zener = vec![(200, 1.6), (2000, 1.58), (10000, 1.62)];
        let dat_di = vec![(200, 1.59), (2000, 1.61), (10000, 1.60)];
        let dat_rep =
            EntangledWitnessLitmus::evaluate_fork(&dat_zener, &dat_di, &base_chsh, &active_chsh);
        assert_eq!(dat_rep.verdict, LitmusVerdict::DatSelectionSupported);

        let pap_zener = vec![(200, 1.2), (2000, 3.0), (10000, 11.0)];
        let pap_di = vec![(200, 1.2), (2000, 2.9), (10000, 10.8)];
        let pap_rep =
            EntangledWitnessLitmus::evaluate_fork(&pap_zener, &pap_di, &base_chsh, &active_chsh);
        assert_eq!(
            pap_rep.verdict,
            LitmusVerdict::PapPhysicalPerturbationCandidate
        );
    }

    #[test]
    fn unitary_veto_suppresses_musical_noise_and_catches_wise_psf_blend() {
        let mut rng = SplitMix64::new(7);
        let frames: Vec<Vec<f64>> = (0..12)
            .map(|_| (0..32).map(|_| rng.next_normal() * 0.5).collect())
            .collect();
        let noise_psd = estimate_noise_psd(&frames);
        assert_eq!(noise_psd.len(), 32);

        let roundtrip = unitary_idft(&unitary_dft(&frames[0]));
        for (a, b) in frames[0].iter().zip(roundtrip.iter()) {
            assert!((a - b).abs() < 1e-9);
        }

        let agg = aggressive_spectral_subtraction(&frames, &noise_psd, 3.5, 0.01);
        let uni = unitary_phase_preserving_denoise(&frames, &noise_psd, 1.2);
        assert!(musical_noise_index(&uni) < musical_noise_index(&agg));

        let wise_cand = WidePsfCandidate {
            id: "HEPHAISTOS-G".into(),
            ra_arcsec: 100.0,
            dec_arcsec: 200.0,
            psf_radius_arcsec: 6.5,
            ir_excess_sigma: 6.1,
        };
        let vlass_dog = HighResSource {
            id: "VLASS-DOG-01".into(),
            ra_arcsec: 102.4,
            dec_arcsec: 201.0,
            catalog: "VLASS".into(),
            radio_flux_mjy: 4.8,
        };
        assert!(matches!(
            orthogonal_resolution_veto(&wise_cand, &[vlass_dog]),
            OrthogonalVetoVerdict::VetoedPsfBlendBackgroundSource { .. }
        ));
    }

    #[test]
    fn zero_semantics_quarantine_blocks_unsealing_and_detects_periodicity() {
        let phrase = b"PRIME-2-3-5-7-11::ROSETTA-SEMANTIC-PAYLOAD::";
        let bytes: Vec<u8> = phrase.iter().copied().cycle().take(256).collect();
        assert!(QuarantineVault::detect_periodic_cadence(&bytes));

        let mut rng = SplitMix64::new(404);
        let mut noise = vec![0u8; 256];
        rng.fill_bytes(&mut noise);
        assert!(!QuarantineVault::detect_periodic_cadence(&noise));

        let payload =
            QuarantinedPayload::seal("SOI-Q-1", RosettaCompiler::bytes_to_bits(&bytes), true);

        let debug_str = format!("{:?}", payload);
        assert!(debug_str.contains("REDACTED"));

        let mut case = Iaa2026CaseFile::open_candidate("SOI-Q-1", true);
        let (gate, shares) = DarkForestGate::provision(0x1234_5678, 3, 5, 88).unwrap();

        assert_eq!(
            QuarantineVault::unseal_for_semantics(&payload, &case, &gate, &shares[0..3]),
            Err(QuarantineError::CaseNotConfirmedWithDualArchives)
        );

        case.start_verification().unwrap();
        case.add_facility_confirmation("GBT");
        case.add_facility_confirmation("Parkes");
        case.commit_archive_mirror("repo://na");
        case.commit_archive_mirror("repo://eu");
        case.confirm_detection().unwrap();

        assert!(matches!(
            QuarantineVault::unseal_for_semantics(&payload, &case, &gate, &shares[0..2]),
            Err(QuarantineError::SemanticUnsealQuorumFailed(_))
        ));

        let unsealed =
            QuarantineVault::unseal_for_semantics(&payload, &case, &gate, &shares[0..3]).unwrap();
        assert_eq!(unsealed.len(), payload.bit_len());
    }

    #[test]
    fn sham_blinded_neuro_loop_seals_verifies_and_detects_expectation_bias() {
        let orig = ShamBlindedSession::register("FIELD-SHAM-01", 6, 55).unwrap();
        let sealed = orig.seal_to_string();
        let mut session = ShamBlindedSession::unseal_from_string(&sealed).unwrap();
        assert_eq!(session.commitment_sha256(), orig.commitment_sha256());

        let tampered = sealed.replace("schedule=", "schedule=0");
        assert!(ShamBlindedSession::unseal_from_string(&tampered).is_err());

        for i in 0..6 {
            session
                .record_observation(FieldObservationInput {
                    observer_believed_active: true,
                    biometrics: ObserverBiometrics {
                        timestamp_ns: 1_000_000 + i * 1_000,
                        qeeg_gamma_25_60hz_uv2: 18.0,
                        schumann_7_81hz_phase_lock: 0.45,
                        hrv_coherence_ratio: 0.50,
                        trait_absorption_score: 0.88,
                        temporal_lobe_signs_score: 0.72,
                    },
                    sky_frame: SkyTelemetryFrame {
                        timestamp_ns: 1_000_000 + i * 1_000,
                        ads_b_match: false,
                        norad_tle_flare_match: true,
                        multi_sensor_sigma: 6.2,
                    },
                    subjective_contact_report: true,
                })
                .unwrap();
        }
        let report = session.unblind_and_evaluate().unwrap();
        assert_eq!(report.active_physical_hits, 0);
        assert_eq!(
            report.verdict,
            NeuroLoopVerdict::ExpectationBiasOrSatelliteFlareDominated
        );
    }
}
