use std::env;
use xenolink::aegis_sandbox::{AegisVm, DarkForestGate, SandboxPolicy};
use xenolink::conjectures::{
    aggressive_spectral_subtraction, classical_taylor_tree_efficiency, compute_chsh_witness,
    musical_noise_index, orthogonal_resolution_veto, simulate_bell_trials,
    unitary_phase_preserving_denoise, BetaVaeManifold, EntangledWitnessLitmus,
    FieldObservationInput, HighResSource, ObserverBiometrics, QuarantineVault, QuarantinedPayload,
    ReverseArchiveIndex, ShamBlindedSession, SkyTelemetryFrame, WidePsfCandidate,
};
use xenolink::medium_hal::{
    EntropySourceMode, HydrogenLineRadioDriver, QuantumEntropyBus, TransportChannel,
};
use xenolink::protocol_v2::{
    triangulate_3d, Blc1VerificationFilter, EnvironmentalSnapshot, Iaa2026CaseFile,
    MultiSensorFusionEngine, NarrowbandHit, PreRegisteredEpoch, RfiVerdict, SensorModality,
    SensorTrigger, SetvClade, SightlineRay, ValleeDavisEventRecord, VoltagePostageStamp,
};
use xenolink::rosetta_compiler::{
    BitgHeader, RosettaCompiler, SetvHandshakeStage, SetvProbeSession, SkiTerm,
};
use xenolink::xeno_decoder::{BarycentricHit, CrossEpochMatcher, XenoDecoder};
use xenolink::SplitMix64;

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("demo");

    match cmd {
        "gui" => {
            use std::io::Write;
            let mut child = std::process::Command::new("python")
                .args(["-P", "-X", "utf8", "-"])
                .arg(env::current_exe().expect("Cannot locate XenoLink"))
                .stdin(std::process::Stdio::piped())
                .spawn()
                .expect("Python 3.11+ with Tk, Pillow and psutil required");
            let mut pipe = child.stdin.take().unwrap();
            writeln!(pipe, "embedded = {{'mark.png':bytes({:?}), 'wordmark.png':bytes({:?})}}",
                     include_bytes!("../assets/mark.png"), include_bytes!("../assets/wordmark.png")).unwrap();
            pipe.write_all(include_bytes!("gui.py")).expect("GUI startup failed");
            drop(pipe);
            let status = child.wait().expect("Cannot wait for GUI");
            if !status.success() {
                std::process::exit(1);
            }
        }
        "live" => {
            let status = std::process::Command::new("python")
                .args(["-I", "-c", include_str!("live.py")])
                .args(&args[2..])
                .status()
                .expect("Python 3.11+ required for solar monitoring");
            if !status.success() {
                std::process::exit(1);
            }
        }
        "voyager" => {
            let status = std::process::Command::new("uv")
                .args(["run", "--no-project", "--isolated", "--with", "h5py==3.16.0", "--with", "hdf5plugin==7.1.0", "--with", "numpy==2.5.5", "python", "-I", "-c", include_str!("voyager.py")])
                .args(&args[2..]).status().expect("uv required for Voyager HDF5");
            if !status.success() { std::process::exit(1); }
        }
        "help" | "--help" | "-h" => print_usage(),
        "seti-scan" => run_seti_scan(&args[2..]),
        "field-watch" => run_field_watch(&args[2..]),
        "entropy-epoch" => run_entropy_epoch(&args[2..]),
        "sandbox-test" => run_sandbox_test(),
        "null-manifold" => run_null_manifold(),
        "entangled-litmus" => run_entangled_litmus(),
        "unitary-veto" => run_unitary_veto(),
        "quarantine-test" => run_quarantine_test(),
        "neuro-loop" => run_neuro_loop(),
        "demo" => {
            println!("=== XenoLink v0.4 | Simulated demonstrations ===\n");
            run_seti_scan(&["--target".into(), "PROXCEN".into(), "--inject-test".into()]);
            sep();
            run_field_watch(&[]);
            sep();
            run_entropy_epoch(&["--trials".into(), "40".into(), "--mode".into(), "sim".into()]);
            sep();
            run_sandbox_test();
            sep();
            run_null_manifold();
            sep();
            run_entangled_litmus();
            sep();
            run_unitary_veto();
            sep();
            run_quarantine_test();
            sep();
            run_neuro_loop();
        }
        other => {
            eprintln!("Unknown subcommand '{}'.\n", other);
            print_usage();
            std::process::exit(1);
        }
    }
}

fn sep() {
    println!("\n-----------------------------------------------------------------\n");
}

fn print_usage() {
    println!("XenoLink v0.4 CLI");
    println!("Usage:");
    println!("  xenolink gui (desktop observatory)");
    println!("  xenolink live [minutes] (GOES X-rays and SDO solar images, default 3)");
    println!("  xenolink voyager [archive.h5] (public Voyager 1 recording, requires uv)");
    println!("  xenolink demo");
    println!("  xenolink seti-scan [--target NAME] [--snr F64] [--inject-test]");
    println!("  xenolink field-watch [--adsb-match] [--co-ppm F64]");
    println!("  xenolink entropy-epoch [--trials N] [--mode sim|jitter]");
    println!("  xenolink sandbox-test");
    println!("  xenolink null-manifold      # Conjecture 1: Cross-domain β-VAE Null Manifold");
    println!("  xenolink entangled-litmus   # Conjecture 2: XOR Zener vs. Bell-CHSH DI-QRNG fork");
    println!("  xenolink unitary-veto       # Conjecture 3: Unitary denoising + WISE/VLASS PSF veto");
    println!("  xenolink quarantine-test    # Conjecture 4: Zero-Semantics Structural Quarantine");
    println!("  xenolink neuro-loop         # Conjecture 5: Sham-Blinded Neuro-Telemetry loop");
}

fn get_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn run_seti_scan(args: &[String]) {
    let target = get_flag_value(args, "--target").unwrap_or_else(|| "PROXCEN".into());
    let min_snr: f64 = get_flag_value(args, "--snr")
        .and_then(|v| v.parse().ok())
        .unwrap_or(8.0);
    let inject_test = has_flag(args, "--inject-test");

    println!("[SETI-SCAN SIMULATION] Target: {} | Min SNR: {:.1}", target, min_snr);

    if inject_test {
        let recall = Blc1VerificationFilter::run_synthetic_injection_recall(min_snr);
        println!(
            "[SETI-SCAN] Synthetic injection recall (setigen-style): {:.1}%",
            recall * 100.0
        );
    }

    let blc1_like = NarrowbandHit {
        id: "SOI-982".into(),
        freq_mhz: 982.002,
        bandwidth_hz: 3.1,
        drift_hz_per_s: 0.14,
        snr: 18.4,
        seen_in_on_source: true,
        seen_in_off_source: false,
    };
    let rfi_lookalike = NarrowbandHit {
        id: "RFI-1964".into(),
        freq_mhz: 1964.004,
        bandwidth_hz: 3.0,
        drift_hz_per_s: 0.28,
        snr: 45.0,
        seen_in_on_source: true,
        seen_in_off_source: true,
    };
    let clean_hi_soi = NarrowbandHit {
        id: "SOI-1420".into(),
        freq_mhz: 1420.406,
        bandwidth_hz: 2.2,
        drift_hz_per_s: -0.37,
        snr: 16.5,
        seen_in_on_source: true,
        seen_in_off_source: false,
    };

    let v1 = Blc1VerificationFilter::verify(&blc1_like, std::slice::from_ref(&rfi_lookalike), min_snr);
    let v2 = Blc1VerificationFilter::verify(&clean_hi_soi, &[rfi_lookalike], min_snr);
    println!("  blc1-Filter {} -> {:?}", blc1_like.id, v1);
    println!("  blc1-Filter {} -> {:?}", clean_hi_soi.id, v2);

    if v2 == RfiVerdict::PromotedSignalOfInterest {
        let stamp = VoltagePostageStamp {
            hit_id: clean_hi_soi.id.clone(),
            center_freq_mhz: clean_hi_soi.freq_mhz,
            channel_bw_hz: 7.63,
            sample_count: 4,
            iq_samples: vec![(0.81, -0.14), (0.79, 0.22), (-0.45, 0.77), (0.12, -0.84)],
        };
        println!(
            "  PostageStamp: {} IQ samples @ {:.3} MHz",
            stamp.sample_count, stamp.center_freq_mhz
        );
    }

    let epoch_hits = vec![
        BarycentricHit {
            epoch_mjd: 58020,
            bary_freq_hz: 1_420_406_000.0,
            snr: 16.5,
            is_on_source: true,
            in_rfi_zone: false,
        },
        BarycentricHit {
            epoch_mjd: 58058,
            bary_freq_hz: 1_420_406_003.0,
            snr: 19.1,
            is_on_source: true,
            in_rfi_zone: false,
        },
    ];
    let persistent = CrossEpochMatcher::find_persistent(&epoch_hits, 10.0, 2, min_snr);
    println!("  CrossEpoch persistent ON-only matches: {}", persistent.len());

    if v2 == RfiVerdict::PromotedSignalOfInterest && !persistent.is_empty() {
        println!("Simulated candidate only. Independent verification pending. Reply blocked.");
    } else {
        println!("No eligible candidate. Reply blocked.");
    }
}

fn run_field_watch(args: &[String]) {
    let adsb_match = has_flag(args, "--adsb-match");
    let co_ppm: f64 = get_flag_value(args, "--co-ppm")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);

    println!(
        "[FIELD-WATCH] ADS-B match: {} | CO: {:.1} ppm",
        adsb_match, co_ppm
    );

    let station_a = SightlineRay::from_az_el([0.0, 0.0, 0.0], 45.0, 35.264);
    let station_b = SightlineRay::from_az_el([2000.0, 0.0, 0.0], 135.0, 35.264);
    if let Some(pos) = triangulate_3d(&[station_a, station_b]) {
        println!(
            "  3D ENU fix: E={:.1} m, N={:.1} m, Alt={:.1} m",
            pos[0], pos[1], pos[2]
        );
    }

    let env = EnvironmentalSnapshot {
        infrasound_db_spl_1_20hz: 42.0,
        carbon_monoxide_ppm: co_ppm,
        magnetic_variance_nt: 1.8,
        ambient_lux: 15.0,
        ads_b_transponder_match: adsb_match,
        spectral_subtraction_alpha: 1.0,
    };

    let triggers = vec![
        SensorTrigger {
            modality: SensorModality::ThermalLwir,
            timestamp_ns: 5_000_000,
            sigma_above_baseline: 4.2,
        },
        SensorTrigger {
            modality: SensorModality::RadioBroadband1600Mhz,
            timestamp_ns: 5_000_320,
            sigma_above_baseline: 4.8,
        },
        SensorTrigger {
            modality: SensorModality::Magnetometer3Axis,
            timestamp_ns: 5_000_610,
            sigma_above_baseline: 3.4,
        },
    ];

    let (tier, sigma, flags) = MultiSensorFusionEngine::evaluate_coincidence(&triggers, 1_000, &env);
    println!(
        "  MultiSensorFusion: {:?} ({:.2}σ) | Flags: {:?}",
        tier, sigma, flags
    );

    let record = ValleeDavisEventRecord {
        event_id: "CAPELLA-LOCAL-001".into(),
        svp_rating: (4, 4, if adsb_match || co_ppm >= 9.0 { 0 } else { 3 }),
        layer1_physical: "Coincident LWIR + 1.6 GHz RF transient + 3-axis magnetic step".into(),
        layer2_anti_physical: Some("Non-ballistic acceleration without sonic boom".into()),
        layer3_psychological: None,
        layer4_physiological: None,
        layer5_psychic_secondary: None,
        layer6_cultural_impact: None,
        setv_clade: if adsb_match || co_ppm >= 9.0 {
            SetvClade::HumanTechnology
        } else {
            SetvClade::Indeterminant
        },
    };
    println!(
        "  Vallée-Davis {} | SVP={:?} | Clade={:?}",
        record.event_id, record.svp_rating, record.setv_clade
    );
}

fn run_entropy_epoch(args: &[String]) {
    let trials: usize = get_flag_value(args, "--trials")
        .and_then(|v| v.parse().ok())
        .unwrap_or(40)
        .max(10);
    let mode_str = get_flag_value(args, "--mode").unwrap_or_else(|| "sim".into());

    let (mut active_bus, mut control_bus) = match mode_str.as_str() {
        "jitter" => (
            QuantumEntropyBus::new(EntropySourceMode::HardwareTimingJitter),
            QuantumEntropyBus::new(EntropySourceMode::HardwareTimingJitter),
        ),
        _ => (
            QuantumEntropyBus::new(EntropySourceMode::Simulated { seed: 777 }),
            QuantumEntropyBus::new(EntropySourceMode::Simulated { seed: 999 }),
        ),
    };

    let mut epoch = PreRegisteredEpoch::register(format!("EPOCH-{}", mode_str.to_uppercase()), trials)
        .expect("valid pre-registered epoch");

    for _ in 0..trials {
        let active_bits = active_bus.sample_raw_bits(200);
        let control_bits = control_bus.sample_raw_bits(200);
        epoch.push_trial_pair(&active_bits, &control_bits).unwrap();
    }

    let report = epoch.finalize().unwrap();
    println!(
        "[ENTROPY-EPOCH] {} (mode={}, T={}x200b XOR-balanced)",
        report.epoch_id, mode_str, report.completed_trials
    );
    println!(
        "  Active Z: {:+.3} | rho: {:+.4} | Corr Z: {:+.3} | Control Z: {:+.3} | >=5σ: {}",
        report.raw_stouffer_z,
        report.lag1_autocorrelation,
        report.autocorr_corrected_z,
        report.control_corrected_z,
        report.significant_after_controls
    );
}

fn run_sandbox_test() {
    println!("[SANDBOX-TEST] RosettaCompiler + DarkForestGate + AegisVm");

    let glyph = ["..#..", ".###.", "#.#.#", "#####", "..#..", ".#.#.", "#...#"];
    let ski_prog = SkiTerm::app(
        SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
        SkiTerm::I,
    );
    let packet = RosettaCompiler::pack(&glyph, Some(ski_prog), Some(BitgHeader::default())).unwrap();
    let bits = packet.serialize_bits();

    let secret = 0x0A11_E4C0_47AC_7001 & ((1u64 << 60) - 1);
    let (gate, shares) = DarkForestGate::provision(secret, 3, 5, 2026).unwrap();
    let mut radio = HydrogenLineRadioDriver::new(0.0, 9001);

    let blocked = gate.authorize_and_transmit(&shares[0..2], None, &mut radio, &bits);
    println!("  Unilateral TX (2/5): {}", blocked.err().unwrap());

    let receipt = gate
        .authorize_and_transmit(&[shares[0], shares[2], shares[4]], None, &mut radio, &bits)
        .unwrap();
    let rx_bytes = radio.receive(receipt.bytes_emitted).unwrap();
    let rx_bits = RosettaCompiler::bytes_to_bits(&rx_bytes);
    let offset = XenoDecoder::hunt_prime_preamble(&rx_bits, &[2, 3, 5, 7, 11]).unwrap();
    let decoded = RosettaCompiler::decode(&rx_bits[offset..], 32).unwrap();

    let vm = AegisVm::new(SandboxPolicy {
        max_steps: 100,
        max_ast_nodes: 256,
        max_decode_depth: 32,
    });
    if let Some(prog) = decoded.ski_payload {
        let rep = vm.execute(prog.clone()).unwrap();
        println!(
            "  Benign SKI {} -> {} ({} steps, peak {} nodes)",
            prog, rep.result, rep.steps_taken, rep.peak_nodes
        );
    }

    let sii = SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::I), SkiTerm::I);
    let omega = SkiTerm::app(sii.clone(), sii);
    println!(
        "  Hostile Omega bomb -> {}",
        vm.execute(omega).err().unwrap()
    );

    let mut probe = SetvProbeSession::new("SOLAR-PROBE-ALPHA");
    probe.advance(SetvHandshakeStage::Presence).unwrap();
    probe.advance(SetvHandshakeStage::Recognition).unwrap();
    println!("  SETV probe {} stage: {:?}", probe.probe_id, probe.stage);
}

fn run_null_manifold() {
    println!("[CONJECTURE 1: UNIVERSAL NULL MANIFOLD (Cross-Domain β-VAE)]");
    let mut rng = SplitMix64::new(2026);
    let bg_patches: Vec<Vec<f64>> = (0..80)
        .map(|_| (0..16).map(|_| 0.45 + 0.08 * rng.next_f64()).collect())
        .collect();

    let mut vae = BetaVaeManifold::new(16, 4, 1.5, 42);
    vae.train_on_background(&bg_patches, 30, 0.08, 101);

    let natural: Vec<f64> = (0..16).map(|_| 0.46 + 0.07 * rng.next_f64()).collect();
    let hopping_high_drift: Vec<f64> = (0..16)
        .map(|i| if i % 4 == 0 { 0.98 } else { 0.04 })
        .collect();

    let s_nat = vae.score_patch(&natural);
    let s_hop = vae.score_patch(&hopping_high_drift);

    let mut archive = ReverseArchiveIndex::new();
    let rfi_comb: Vec<f64> = (0..16)
        .map(|i| if i % 2 == 0 { 0.90 } else { 0.10 })
        .collect();
    archive.insert_known_rfi("GBT-80HZ-COMB-RFI", vae.score_patch(&rfi_comb).latent_mu);

    let nearest = archive.nearest_rfi_match(&s_hop.latent_mu);
    let taylor_eff = classical_taylor_tree_efficiency(1.53, 0.153);

    println!(
        "  Calibrated null threshold: {:.4} | Natural loss: {:.4} (anomaly={})",
        vae.calibrated_threshold, s_nat.beta_loss, s_nat.is_off_manifold_anomaly
    );
    println!(
        "  Hopping 1.53 Hz/s loss: {:.4} (anomaly={}) vs. turboSETI 1/N efficiency: {:.1}%",
        s_hop.beta_loss,
        s_hop.is_off_manifold_anomaly,
        taylor_eff * 100.0
    );
    if let Some((label, sim)) = nearest {
        println!(
            "  Reverse latent archive nearest RFI: {} (cosine={:.3})",
            label, sim
        );
    }
}

fn run_entangled_litmus() {
    println!("[CONJECTURE 2: ENTANGLED-WITNESS qRNG LITMUS TEST (PAP vs. DAT)]");
    let base_chsh = compute_chsh_witness(&simulate_bell_trials(4000, 0.98, 10));
    let active_chsh = compute_chsh_witness(&simulate_bell_trials(4000, 0.98, 11));

    let dat_zener = vec![(200, 1.60), (2000, 1.58), (10000, 1.62)];
    let dat_di = vec![(200, 1.59), (2000, 1.61), (10000, 1.60)];
    let dat_report =
        EntangledWitnessLitmus::evaluate_fork(&dat_zener, &dat_di, &base_chsh, &active_chsh);

    let pap_zener = vec![(200, 1.25), (2000, 3.10), (10000, 11.40)];
    let pap_di = vec![(200, 1.22), (2000, 2.95), (10000, 10.90)];
    let pap_report =
        EntangledWitnessLitmus::evaluate_fork(&pap_zener, &pap_di, &base_chsh, &active_chsh);

    println!(
        "  Bell-CHSH witness S={:.3} (violated={}) | DI min-entropy >= {:.3} bits/bit",
        active_chsh.s_witness, active_chsh.bell_violated, active_chsh.min_entropy_bound_per_bit
    );
    println!(
        "  Case A (sample-size invariant): slope={:.6} -> {:?}",
        dat_report.di_qrng_pap_slope, dat_report.verdict
    );
    println!(
        "  Case B (linear n-scaling):      slope={:.6} -> {:?}",
        pap_report.di_qrng_pap_slope, pap_report.verdict
    );
}

fn run_unitary_veto() {
    println!("[CONJECTURE 3: RESOLUTION-INDUCED TARGET MIMICRY (Unitary + Orthogonal Veto)]");
    let mut rng = SplitMix64::new(314);
    let frames: Vec<Vec<f64>> = (0..12)
        .map(|_| (0..32).map(|_| rng.next_normal() * 0.5).collect())
        .collect();
    let noise_psd = vec![0.25; 32];

    let agg = aggressive_spectral_subtraction(&frames, &noise_psd, 3.5, 0.01);
    let uni = unitary_phase_preserving_denoise(&frames, &noise_psd, 1.2);
    println!(
        "  Audio Musical-Noise Index -> Aggressive Sub (α=3.5): {:.3} | Unitary QFT-inspired: {:.3}",
        musical_noise_index(&agg),
        musical_noise_index(&uni)
    );

    let wise = WidePsfCandidate {
        id: "HEPHAISTOS-G".into(),
        ra_arcsec: 100.0,
        dec_arcsec: 200.0,
        psf_radius_arcsec: 6.5,
        ir_excess_sigma: 6.1,
    };
    let vlass = HighResSource {
        id: "VLASS-DOG-01".into(),
        ra_arcsec: 102.4,
        dec_arcsec: 201.0,
        catalog: "VLASS".into(),
        radio_flux_mjy: 4.8,
    };
    println!(
        "  WISE W3 (6.5\" PSF) vs. VLASS cross-match -> {:?}",
        orthogonal_resolution_veto(&wise, &[vlass])
    );
}

fn run_quarantine_test() {
    println!("[CONJECTURE 4: ZERO-SEMANTICS STRUCTURAL QUARANTINE]");
    let phrase = b"PRIME-2-3-5-7-11::ROSETTA-SEMANTIC-PAYLOAD::";
    let bytes: Vec<u8> = phrase.iter().copied().cycle().take(256).collect();
    let payload = QuarantinedPayload::seal(
        "SOI-QUARANTINE-01",
        RosettaCompiler::bytes_to_bits(&bytes),
        true,
    );
    println!("  Opaque handle: {:?}", payload);

    let struct_rep = QuarantineVault::inspect_structure(&payload);
    println!(
        "  Zero-semantics screen -> H={:.3}, LZ77={:.3}, Zipf={:.2}, ABABAB={} => pass={}",
        struct_rep.shannon_entropy,
        struct_rep.lz77_ratio,
        struct_rep.zipf_slope,
        struct_rep.ababab_localized,
        struct_rep.passes_structural_screen
    );

    let mut case = Iaa2026CaseFile::open_candidate("SOI-QUARANTINE-01", true);
    let (unseal_gate, shares) = DarkForestGate::provision(0x5EED_CAFE, 3, 5, 707).unwrap();

    println!(
        "  Premature unseal attempt -> {:?}",
        QuarantineVault::unseal_for_semantics(&payload, &case, &unseal_gate, &shares[0..3]).err()
    );

    case.start_verification().unwrap();
    case.add_facility_confirmation("GBT");
    case.add_facility_confirmation("MeerKAT");
    case.commit_archive_mirror("repo://na/archive");
    case.commit_archive_mirror("repo://eu/archive");
    case.confirm_detection().unwrap();

    let released =
        QuarantineVault::unseal_for_semantics(&payload, &case, &unseal_gate, &shares[0..3])
            .unwrap();
    println!(
        "  Quarantine simulation only: mock quorum released {} synthetic bits to AegisVm.",
        released.len()
    );
}

fn run_neuro_loop() {
    println!("[CONJECTURE 5: CLOSED-LOOP SHAM-BLINDED NEURO-TELEMETRY]");
    let mut session = ShamBlindedSession::register("HICE-SHAM-2026", 8, 909).unwrap();
    println!(
        "  Pre-registered dummy-load schedule commitment: 0x{:016X}",
        session.commitment_hash()
    );

    for i in 0..8 {
        session
            .record_observation(FieldObservationInput {
                observer_believed_active: true,
                biometrics: ObserverBiometrics {
                    timestamp_ns: 10_000_000 + i * 1_000,
                    qeeg_gamma_25_60hz_uv2: 22.0,
                    schumann_7_81hz_phase_lock: 0.52,
                    hrv_coherence_ratio: 0.58,
                    trait_absorption_score: 0.85,
                    temporal_lobe_signs_score: 0.66,
                },
                sky_frame: SkyTelemetryFrame {
                    timestamp_ns: 10_000_000 + i * 1_000,
                    ads_b_match: false,
                    norad_tle_flare_match: i % 2 == 0,
                    multi_sensor_sigma: if i % 2 == 0 { 5.8 } else { 1.4 },
                },
                subjective_contact_report: i % 2 == 0,
            })
            .unwrap();
    }

    let report = session.unblind_and_evaluate().unwrap();
    println!(
        "  Unblinded (n={}) -> Active phys hits: {} | Sham phys hits: {} | Subj w/ sham or flare: {} => {:?}",
        report.total_trials,
        report.active_physical_hits,
        report.sham_physical_hits,
        report.subjective_reports_during_sham_or_flare,
        report.verdict
    );
}
