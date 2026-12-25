use std::env;
use std::io::Read;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};
use xenolink::aegis_sandbox::{
    load_shares_file, save_shares_file, AegisIsolatedRunner, DarkForestGate, SandboxPolicy,
    AEGIS_MAX_BITS_FILE_BYTES, AEGIS_MAX_PAYLOAD_BITS,
};
use xenolink::conjectures::{
    aggressive_spectral_subtraction, classical_taylor_tree_efficiency, compute_chsh_witness,
    estimate_noise_psd, musical_noise_index, orthogonal_resolution_veto, simulate_bell_trials,
    unitary_phase_preserving_denoise, BetaVaeManifold, EntangledWitnessLitmus,
    FieldObservationInput, HighResSource, ObserverBiometrics, QuarantineVault, QuarantinedPayload,
    ReverseArchiveIndex, ShamBlindedSession, SkyTelemetryFrame, WidePsfCandidate,
};
use xenolink::hardware::{self, RtlTcpRadioDriver, TcpOpticalTransceiver};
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

fn python_command() -> std::process::Command {
    #[cfg(unix)]
    {
        if std::process::Command::new("python3")
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
        {
            return std::process::Command::new("python3");
        }
    }
    std::process::Command::new("python")
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("help");

    if cmd == "--aegis-worker" {
        xenolink::aegis_sandbox::run_worker_main();
    }

    match cmd {
        "gui" => {
            use std::io::Write;
            let exe_path = match env::current_exe() {
                Ok(p) => p,
                Err(e) => fail_exit(format!("Cannot locate XenoLink executable: {e}")),
            };
            let mut child = match python_command()
                .args(["-P", "-X", "utf8", "-"])
                .arg(exe_path)
                .args(&args[2..])
                .stdin(std::process::Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(e) => fail_exit(format!(
                    "Python 3.11+ with Tk, Pillow, and psutil is required to launch the GUI ({e})"
                )),
            };
            let mut pipe = match child.stdin.take() {
                Some(p) => p,
                None => fail_exit("GUI startup failed: unable to open stdin pipe to Python".into()),
            };
            if let Err(e) = writeln!(
                pipe,
                "embedded = {{'xenolink.ico':bytes({:?}), 'wordmark.png':bytes({:?}), 'anomaly.wav':bytes({:?})}}",
                include_bytes!("../assets/xenolink.ico"),
                include_bytes!("../assets/wordmark.png"),
                include_bytes!("../assets/anomaly.wav")
            ) {
                fail_exit(format!("GUI startup failed while transferring assets: {e}"));
            }
            if let Err(e) = pipe.write_all(include_bytes!("gui.py")) {
                fail_exit(format!("GUI startup failed while launching interface: {e}"));
            }
            drop(pipe);
            let status = match child.wait() {
                Ok(s) => s,
                Err(e) => fail_exit(format!("Cannot wait for GUI process: {e}")),
            };
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
        "live" => {
            let status = match python_command()
                .args(["-I", "-c", include_str!("live.py")])
                .args(&args[2..])
                .status()
            {
                Ok(s) => s,
                Err(e) => fail_exit(format!(
                    "Python 3.11+ is required for solar monitoring ({e})"
                )),
            };
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
        "voyager" => {
            let uv_attempt = std::process::Command::new("uv")
                .args([
                    "run",
                    "--no-project",
                    "--isolated",
                    "--with",
                    "h5py==3.16.0",
                    "--with",
                    "hdf5plugin==7.1.0",
                    "--with",
                    "numpy==2.5.5",
                    "python",
                    "-I",
                    "-c",
                    include_str!("voyager.py"),
                ])
                .args(&args[2..])
                .status();

            let status = match uv_attempt {
                Ok(s) => s,
                Err(_) => match python_command()
                    .args(["-I", "-c", include_str!("voyager.py")])
                    .args(&args[2..])
                    .status()
                {
                    Ok(s) => s,
                    Err(e) => fail_exit(format!(
                        "Either uv or Python 3.11+ with h5py, hdf5plugin, and numpy is required for Voyager HDF5 replay ({e})"
                    )),
                },
            };
            if !status.success() {
                std::process::exit(status.code().unwrap_or(1));
            }
        }
        "help" | "--help" | "-h" => print_usage(),
        "seti-scan" => run_seti_scan(&args[2..]),
        "field-watch" => run_field_watch(&args[2..]),
        "entropy-epoch" => run_entropy_epoch(&args[2..]),
        "sandbox-test" => run_sandbox_test(&args[2..]),
        "null-manifold" => run_null_manifold(&args[2..]),
        "entangled-litmus" => run_entangled_litmus(&args[2..]),
        "unitary-veto" => run_unitary_veto(&args[2..]),
        "quarantine-test" => run_quarantine_test(&args[2..]),
        "neuro-loop" => run_neuro_loop(&args[2..]),
        "demo" => {
            let sim = ["--simulate".to_string()];
            println!(
                "=== XenoLink v{} | Offline verification suite (synthetic) ===\n",
                env!("CARGO_PKG_VERSION")
            );
            run_seti_scan(&[
                "--target".into(),
                "PROXCEN".into(),
                "--inject-test".into(),
                "--simulate".into(),
            ]);
            sep();
            run_field_watch(&sim);
            sep();
            run_entropy_epoch(&[
                "--trials".into(),
                "40".into(),
                "--mode".into(),
                "sim".into(),
            ]);
            sep();
            run_sandbox_test(&sim);
            sep();
            run_null_manifold(&sim);
            sep();
            run_entangled_litmus(&sim);
            sep();
            run_unitary_veto(&sim);
            sep();
            run_quarantine_test(&sim);
            sep();
            run_neuro_loop(&sim);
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
    println!("XenoLink v{} CLI", env!("CARGO_PKG_VERSION"));
    println!("Usage:");
    println!("  xenolink gui [--view globe|sun] [--solar-minutes N] [--start-solar]");
    println!("  xenolink live [minutes] (6 NOAA/NASA feeds: GOES X-rays, SDO 171A, Kp, protons, RTSW mag; default 3)");
    println!("  xenolink voyager [file.h5] [--verify-voyager] [--verify-sha256 HEX] [--mask-center N]");
    println!("  xenolink demo (run all 9 offline verification benchmarks)");
    println!("  xenolink seti-scan [--target NAME] [--snr F64] [--fft-size POW2] [--slices N] [--inject-test] [--simulate]");
    println!("           [--rtl-tcp HOST:PORT --freq-mhz F64 --sample-rate-hz U32] [--iq-file PATH] [--off-source-iq PATH] [--hits-csv PATH]");
    println!("  xenolink field-watch [--adsb-match] [--co-ppm F64] [--telemetry-csv PATH] [--adsb-addr HOST:PORT]");
    println!("           [--station-lat F64 --station-lon F64 --station-alt-m F64 --adsb-cone-deg F64] [--veto-any-aircraft] [--watch-s N] [--simulate]");
    println!("  xenolink entropy-epoch [--trials N] [--epochs N] [--mode os|device|jitter|sim] [--device PATH]");
    println!("  xenolink sandbox-test [--bits 0101...] [--bits-file PATH] [--optical-tcp HOST:PORT --shares-file PATH | --dev-self-quorum]");
    println!("           [--provision-shares PATH --threshold K --total N] [--simulate]");
    println!("  xenolink null-manifold [--bg-csv PATH] [--candidate-csv PATH] [--simulate]");
    println!("  xenolink entangled-litmus [--trials-csv PATH] [--simulate]");
    println!("  xenolink unitary-veto [--signal-csv PATH] [--catalog-csv PATH --candidate-ra F64 --candidate-dec F64 --psf-arcsec F64] [--simulate]");
    println!("  xenolink quarantine-test [--payload-file PATH] [--simulate]");
    println!("  xenolink neuro-loop [--register --out PATH --trials N] [--unblind --schedule PATH --obs-csv PATH] [--simulate]");
}

fn get_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn fail_exit(msg: String) -> ! {
    eprintln!("Error: {msg}");
    std::process::exit(1);
}

fn run_seti_scan(args: &[String]) {
    let target = get_flag_value(args, "--target").unwrap_or_else(|| "PROXCEN".into());
    let min_snr: f64 = get_flag_value(args, "--snr")
        .and_then(|v| v.parse().ok())
        .unwrap_or(8.0);
    let inject_test = has_flag(args, "--inject-test");
    let freq_mhz: f64 = get_flag_value(args, "--freq-mhz")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1420.405751);
    let sample_rate_hz: u32 = get_flag_value(args, "--sample-rate-hz")
        .and_then(|v| v.parse().ok())
        .unwrap_or(2_048_000);
    let fft_size: usize = get_flag_value(args, "--fft-size")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(65_536)
        .clamp(1024, 262_144);
    let slices: usize = get_flag_value(args, "--slices")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(8)
        .clamp(1, 64);

    if let Some(addr) = get_flag_value(args, "--rtl-tcp") {
        let capture_samples = fft_size.saturating_mul(slices).min(4_194_304);
        println!(
            "[SETI-SCAN LIVE RTL-TCP] Target: {} | Addr: {} | {:.6} MHz | {} S/s | FFT={} x {} slices | Min SNR: {:.1}",
            target, addr, freq_mhz, sample_rate_hz, fft_size, slices, min_snr
        );
        let mut sdr = RtlTcpRadioDriver::connect(&addr, Duration::from_secs(5))
            .unwrap_or_else(|e| fail_exit(e));
        println!(
            "  Connected RTL0 tuner_type={} gain_count={}",
            sdr.header.tuner_type, sdr.header.gain_count
        );
        sdr.set_frequency_hz((freq_mhz * 1e6).round() as u32)
            .unwrap_or_else(|e| fail_exit(e));
        sdr.set_sample_rate_hz(sample_rate_hz)
            .unwrap_or_else(|e| fail_exit(e));
        let iq = sdr
            .capture_iq_samples(capture_samples)
            .unwrap_or_else(|e| fail_exit(e));
        let (hits, stamp) = hardware::extract_waterfall_hits(
            &iq,
            freq_mhz,
            f64::from(sample_rate_hz),
            min_snr,
            fft_size,
        );
        let bw_cap_hz = (stamp.channel_bw_hz * 1.5).clamp(15.0, 100.0);
        println!(
            "  Captured {} IQ samples (bin BW={:.2} Hz, bw_cap={:.2} Hz) -> {} peak(s) >= {:.1}σ MAD",
            stamp.sample_count,
            stamp.channel_bw_hz,
            bw_cap_hz,
            hits.len(),
            min_snr
        );
        for hit in hits.iter().take(10) {
            let v = Blc1VerificationFilter::verify_with_max_bw(hit, &[], min_snr, bw_cap_hz);
            println!(
                "  {} {:.6} MHz | SNR={:.2} | drift={:+.3} Hz/s -> {:?}",
                hit.id, hit.freq_mhz, hit.snr, hit.drift_hz_per_s, v
            );
        }
        return;
    }

    if let Some(iq_path) = get_flag_value(args, "--iq-file") {
        println!(
            "[SETI-SCAN LIVE IQ FILE] Target: {} | File: {} | {:.6} MHz | FFT={} | Min SNR: {:.1}",
            target, iq_path, freq_mhz, fft_size, min_snr
        );
        let (mut hits, stamp) = hardware::parse_iq_cu8_file_with_fft(
            Path::new(&iq_path),
            freq_mhz,
            f64::from(sample_rate_hz),
            min_snr,
            fft_size,
        )
        .unwrap_or_else(|e| fail_exit(e));
        let mut rfi_catalog: Vec<NarrowbandHit> = Vec::new();
        if let Some(off_path) = get_flag_value(args, "--off-source-iq") {
            let (mut off_hits, off_stamp) = hardware::parse_iq_cu8_file_with_fft(
                Path::new(&off_path),
                freq_mhz,
                f64::from(sample_rate_hz),
                min_snr,
                fft_size,
            )
            .unwrap_or_else(|e| fail_exit(e));
            for off in &mut off_hits {
                off.seen_in_on_source = false;
                off.seen_in_off_source = true;
            }
            let tol_mhz = (stamp.channel_bw_hz.max(off_stamp.channel_bw_hz) * 2.0) / 1e6;
            for hit in &mut hits {
                if off_hits
                    .iter()
                    .any(|o| (o.freq_mhz - hit.freq_mhz).abs() <= tol_mhz)
                {
                    hit.seen_in_off_source = true;
                }
            }
            println!(
                "  Off-source RFI veto file: {} ({} peaks, tol={:.6} MHz)",
                off_path,
                off_hits.len(),
                tol_mhz
            );
            rfi_catalog = off_hits;
        }
        let bw_cap_hz = (stamp.channel_bw_hz * 1.5).clamp(15.0, 100.0);
        println!(
            "  Loaded {} IQ samples (bin BW={:.2} Hz, bw_cap={:.2} Hz) -> {} peak(s)",
            stamp.sample_count,
            stamp.channel_bw_hz,
            bw_cap_hz,
            hits.len()
        );
        for hit in hits.iter().take(10) {
            let v = Blc1VerificationFilter::verify_with_max_bw(
                hit,
                &rfi_catalog,
                min_snr,
                bw_cap_hz,
            );
            println!(
                "  {} {:.6} MHz | SNR={:.2} | drift={:+.3} Hz/s | off_src={} -> {:?}",
                hit.id, hit.freq_mhz, hit.snr, hit.drift_hz_per_s, hit.seen_in_off_source, v
            );
        }
        return;
    }

    if let Some(csv_path) = get_flag_value(args, "--hits-csv") {
        println!(
            "[SETI-SCAN LIVE HITS CSV] Target: {} | File: {} | Min SNR: {:.1}",
            target, csv_path, min_snr
        );
        let hits = hardware::parse_narrowband_hits_csv(Path::new(&csv_path))
            .unwrap_or_else(|e| fail_exit(e));
        let rfi_catalog: Vec<NarrowbandHit> = hits
            .iter()
            .filter(|h| h.seen_in_off_source)
            .cloned()
            .collect();
        for hit in &hits {
            let v = Blc1VerificationFilter::verify(hit, &rfi_catalog, min_snr);
            println!(
                "  {} {:.6} MHz | SNR={:.2} | drift={:+.3} Hz/s -> {:?}",
                hit.id, hit.freq_mhz, hit.snr, hit.drift_hz_per_s, v
            );
        }
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No live input supplied. Pass --rtl-tcp, --iq-file, --hits-csv, or --simulate for the offline benchmark.".into());
    }
    println!(
        "[SETI-SCAN SIMULATION] Target: {} | Min SNR: {:.1}",
        target, min_snr
    );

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

    let v1 =
        Blc1VerificationFilter::verify(&blc1_like, std::slice::from_ref(&rfi_lookalike), min_snr);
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
    println!(
        "  CrossEpoch persistent ON-only matches: {}",
        persistent.len()
    );

    if v2 == RfiVerdict::PromotedSignalOfInterest && !persistent.is_empty() {
        println!("Simulated candidate only. Independent verification pending. Reply blocked.");
    } else {
        println!("No eligible candidate. Reply blocked.");
    }
}

fn run_field_watch(args: &[String]) {
    let mut adsb_match = has_flag(args, "--adsb-match");
    let veto_any_aircraft = has_flag(args, "--veto-any-aircraft");
    let co_ppm: f64 = get_flag_value(args, "--co-ppm")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let station_lat: Option<f64> =
        get_flag_value(args, "--station-lat").and_then(|v| v.parse().ok());
    let station_lon: Option<f64> =
        get_flag_value(args, "--station-lon").and_then(|v| v.parse().ok());
    let station_alt_m: f64 = get_flag_value(args, "--station-alt-m")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let cone_deg: f64 = get_flag_value(args, "--adsb-cone-deg")
        .and_then(|v| v.parse().ok())
        .unwrap_or(15.0_f64)
        .clamp(0.5, 90.0);
    let watch_s: Option<u64> = get_flag_value(args, "--watch-s").and_then(|v| v.parse().ok());

    let adsb_addr = get_flag_value(args, "--adsb-addr");
    let mut tracks: Vec<hardware::AircraftTrack> = Vec::new();
    if let Some(ref addr) = adsb_addr {
        if let Some(duration_s) = watch_s {
            if get_flag_value(args, "--telemetry-csv").is_none() {
                println!(
                    "[FIELD-WATCH LIVE ADS-B POLL] {} for {} s (every 2 s)",
                    addr, duration_s
                );
                let start = Instant::now();
                let mut poll = 0usize;
                while start.elapsed() <= Duration::from_secs(duration_s) {
                    poll += 1;
                    let batch =
                        hardware::fetch_dump1090_aircraft(addr).unwrap_or_else(|e| fail_exit(e));
                    let with_pos = batch
                        .iter()
                        .filter(|t| t.lat_deg.is_some() && t.lon_deg.is_some())
                        .count();
                    println!(
                        "  Poll #{}: {} aircraft ({} with 3D/2D position)",
                        poll,
                        batch.len(),
                        with_pos
                    );
                    if start.elapsed() >= Duration::from_secs(duration_s) {
                        break;
                    }
                    thread::sleep(Duration::from_secs(2));
                }
                return;
            }
        }
        tracks = hardware::fetch_dump1090_aircraft(addr).unwrap_or_else(|e| fail_exit(e));
        let with_pos = tracks
            .iter()
            .filter(|t| t.lat_deg.is_some() && t.lon_deg.is_some())
            .count();
        println!(
            "[FIELD-WATCH LIVE ADS-B] dump1090 {} reported {} active aircraft ({} with position)",
            addr,
            tracks.len(),
            with_pos
        );
        if veto_any_aircraft && !tracks.is_empty() {
            adsb_match = true;
            println!("  --veto-any-aircraft active: ADS-B veto engaged.");
        }
    }

    if let Some(csv_path) = get_flag_value(args, "--telemetry-csv") {
        let (rays, triggers, mut env) =
            hardware::parse_field_telemetry_csv(Path::new(&csv_path))
                .unwrap_or_else(|e| fail_exit(e));
        if !tracks.is_empty() {
            if let (Some(lat), Some(lon)) = (station_lat, station_lon) {
                if !rays.is_empty() {
                    if let Some((matched, sep_deg)) = hardware::adsb_matches_sightline(
                        &tracks,
                        lat,
                        lon,
                        station_alt_m,
                        &rays,
                        cone_deg,
                    ) {
                        adsb_match = true;
                        println!(
                            "  3D ADS-B sightline match: {} ({}) within {:.2}° (cone {:.1}°)",
                            matched.flight.as_deref().unwrap_or("UNKNOWN"),
                            matched.hex,
                            sep_deg,
                            cone_deg
                        );
                    } else {
                        println!(
                            "  3D ADS-B cone check: 0 of {} aircraft within {:.1}° of sensor sightline(s).",
                            tracks.len(),
                            cone_deg
                        );
                    }
                }
            } else if !veto_any_aircraft {
                println!("  Note: pass --station-lat and --station-lon for 3D ADS-B sightline cone veto (or --veto-any-aircraft for global veto).");
            }
        }
        if adsb_match {
            env.ads_b_transponder_match = true;
        }
        println!(
            "[FIELD-WATCH LIVE TELEMETRY] {} | rays={} | triggers={} | ADS-B match={} | CO={:.1} ppm",
            csv_path,
            rays.len(),
            triggers.len(),
            env.ads_b_transponder_match,
            env.carbon_monoxide_ppm
        );
        if let Some(pos) = triangulate_3d(&rays) {
            println!(
                "  3D ENU fix: E={:.1} m, N={:.1} m, Alt={:.1} m",
                pos[0], pos[1], pos[2]
            );
        }
        let (tier, sigma, flags) =
            MultiSensorFusionEngine::evaluate_coincidence(&triggers, 1_000, &env);
        println!(
            "  MultiSensorFusion: {:?} ({:.2}σ) | Flags: {:?}",
            tier, sigma, flags
        );
        return;
    }

    if adsb_addr.is_some() && !has_flag(args, "--simulate") {
        println!(
            "  ADS-B check complete (aircraft={}, veto={}). Pass --telemetry-csv to fuse sensor records or --watch-s N for continuous polling.",
            tracks.len(),
            adsb_match
        );
        return;
    }
    if !has_flag(args, "--simulate") {
        fail_exit("No live input supplied. Pass --telemetry-csv, --adsb-addr, or --simulate for the offline benchmark.".into());
    }

    println!(
        "[FIELD-WATCH SIMULATION] ADS-B match: {} | CO: {:.1} ppm",
        adsb_match, co_ppm
    );

    let station_a = SightlineRay::from_az_el([0.0, 0.0, 0.0], 45.0, 35.264);
    let station_b = SightlineRay::from_az_el([2000.0, 0.0, 0.0], 315.0, 35.264);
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
    let epochs: usize = get_flag_value(args, "--epochs")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
        .clamp(1, 1000);
    let mode_str = get_flag_value(args, "--mode").unwrap_or_else(|| "os".into());
    let device_arg = get_flag_value(args, "--device");

    let (mut active_bus, mut control_bus, label) = match mode_str.as_str() {
        "os" => (
            QuantumEntropyBus::new(EntropySourceMode::OsCsprng),
            QuantumEntropyBus::new(EntropySourceMode::OsCsprng),
            "LIVE OS CSPRNG",
        ),
        "device" => {
            let dev = device_arg
                .unwrap_or_else(|| fail_exit("--mode device requires --device <PATH>".into()));
            (
                QuantumEntropyBus::from_device_file(&dev),
                QuantumEntropyBus::new(EntropySourceMode::OsCsprng),
                "LIVE DEVICE ENTROPY",
            )
        }
        "jitter" => (
            QuantumEntropyBus::new(EntropySourceMode::HardwareTimingJitter),
            QuantumEntropyBus::new(EntropySourceMode::HardwareTimingJitter),
            "HARDWARE TIMING JITTER",
        ),
        "sim" => (
            QuantumEntropyBus::new(EntropySourceMode::Simulated { seed: 777 }),
            QuantumEntropyBus::new(EntropySourceMode::Simulated { seed: 999 }),
            "SIMULATION",
        ),
        other => fail_exit(format!(
            "Unknown --mode '{other}'. Expected one of: os, device, jitter, sim"
        )),
    };

    for ep in 1..=epochs {
        let ep_id = if epochs == 1 {
            format!("EPOCH-{}", mode_str.to_uppercase())
        } else {
            format!("EPOCH-{}-{ep:03}", mode_str.to_uppercase())
        };
        let mut epoch = PreRegisteredEpoch::register(ep_id, trials)
            .expect("valid pre-registered epoch");

        for _ in 0..trials {
            let active_bits = active_bus
                .try_sample_raw_bits(200)
                .unwrap_or_else(|e| fail_exit(format!("Active entropy source error: {e}")));
            let control_bits = control_bus
                .try_sample_raw_bits(200)
                .unwrap_or_else(|e| fail_exit(format!("Control entropy source error: {e}")));
            epoch.push_trial_pair(&active_bits, &control_bits).unwrap();
        }

        let report = epoch.finalize().unwrap();
        println!(
            "[ENTROPY-EPOCH {}] {} (mode={}, T={}x200b XOR-balanced)",
            label, report.epoch_id, mode_str, report.completed_trials
        );
        println!(
            "  Active Z: {:+.3} | rho: {:+.4} | Corr Z: {:+.3} | Control Z: {:+.3} | trial_SD: {:.2}/{:.2} | cal_ok: {} | >=5σ: {}",
            report.raw_stouffer_z,
            report.lag1_autocorrelation,
            report.autocorr_corrected_z,
            report.control_corrected_z,
            report.empirical_trial_sd,
            report.control_empirical_sd,
            report.calibration_ok,
            report.significant_after_controls
        );
    }
}

fn run_sandbox_test(args: &[String]) {
    if let Some(out_path) = get_flag_value(args, "--provision-shares") {
        let threshold: usize = get_flag_value(args, "--threshold")
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        let total: usize = get_flag_value(args, "--total")
            .and_then(|v| v.parse().ok())
            .unwrap_or(5);
        let (gate, shares) = DarkForestGate::provision_os_csprng(threshold, total)
            .unwrap_or_else(|e| fail_exit(e.to_string()));
        save_shares_file(Path::new(&out_path), threshold, &gate.commitment_hex(), &shares)
            .unwrap_or_else(|e| fail_exit(e));
        println!(
            "[DARK-FOREST GATE PROVISIONED] {}/{} Shamir shares written to {}",
            threshold, total, out_path
        );
        println!("  SHA-256 secret commitment: {}", gate.commitment_hex());
        println!("  Distribute shares to independent custodians and remove the master file.");
        return;
    }

    let custom_bits: Option<Vec<bool>> = if let Some(bstr) = get_flag_value(args, "--bits") {
        let mut bits = Vec::new();
        for c in bstr.chars() {
            match c {
                '0' => bits.push(false),
                '1' => bits.push(true),
                _ => {}
            }
            if bits.len() > AEGIS_MAX_PAYLOAD_BITS {
                fail_exit(format!(
                    "--bits payload exceeds Aegis limit of {AEGIS_MAX_PAYLOAD_BITS} bits"
                ));
            }
        }
        Some(bits)
    } else if let Some(bfile) = get_flag_value(args, "--bits-file") {
        let meta = std::fs::metadata(&bfile)
            .unwrap_or_else(|e| fail_exit(format!("read '{bfile}': {e}")));
        if meta.len() > AEGIS_MAX_BITS_FILE_BYTES as u64 {
            fail_exit(format!(
                "bits-file '{bfile}' is {} bytes; Aegis accepts at most {AEGIS_MAX_BITS_FILE_BYTES} bytes before expansion",
                meta.len()
            ));
        }
        let file = std::fs::File::open(&bfile)
            .unwrap_or_else(|e| fail_exit(format!("read '{bfile}': {e}")));
        let mut raw = Vec::new();
        file.take((AEGIS_MAX_BITS_FILE_BYTES as u64).saturating_add(1))
            .read_to_end(&mut raw)
            .unwrap_or_else(|e| fail_exit(format!("read '{bfile}': {e}")));
        if raw.len() > AEGIS_MAX_BITS_FILE_BYTES {
            fail_exit(format!(
                "bits-file '{bfile}' exceeds Aegis limit of {AEGIS_MAX_BITS_FILE_BYTES} bytes before expansion"
            ));
        }
        let bits = RosettaCompiler::bytes_to_bits(&raw);
        if bits.len() > AEGIS_MAX_PAYLOAD_BITS {
            fail_exit(format!(
                "bits-file '{bfile}' expands to {} bits; Aegis limit is {AEGIS_MAX_PAYLOAD_BITS}",
                bits.len()
            ));
        }
        Some(bits)
    } else {
        None
    };

    if let Some(addr) = get_flag_value(args, "--optical-tcp") {
        println!("[SANDBOX-TEST LIVE OPTICAL TCP] {}", addr);
        let bits = custom_bits.unwrap_or_else(|| {
            let glyph = ["..#..", ".###.", "#.#.#", "#####", "..#..", ".#.#.", "#...#"];
            let ski_prog = SkiTerm::app(
                SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
                SkiTerm::I,
            );
            RosettaCompiler::pack(&glyph, Some(ski_prog), Some(BitgHeader::default()))
                .unwrap()
                .serialize_bits()
        });

        let (gate, shares) = if let Some(sfile) = get_flag_value(args, "--shares-file") {
            let (threshold, commitment, loaded) =
                load_shares_file(Path::new(&sfile)).unwrap_or_else(|e| fail_exit(e));
            let gate = DarkForestGate::from_commitment(threshold, commitment)
                .unwrap_or_else(|e| fail_exit(e.to_string()));
            (gate, loaded)
        } else if has_flag(args, "--dev-self-quorum") {
            println!("  WARNING: --dev-self-quorum enabled (ephemeral self-provisioned quorum for loopback testing only).");
            DarkForestGate::provision_os_csprng(3, 5).unwrap_or_else(|e| fail_exit(e.to_string()))
        } else {
            fail_exit("Transmission requires external custodian shares (--shares-file PATH). Generate shares with --provision-shares PATH, or pass --dev-self-quorum for local loopback testing.".into());
        };

        let mut optical = TcpOpticalTransceiver::connect(&addr, Duration::from_secs(5))
            .unwrap_or_else(|e| fail_exit(e));
        let receipt = gate
            .authorize_and_transmit(&shares, None, &mut optical, &bits)
            .unwrap_or_else(|e| fail_exit(e.to_string()));
        println!(
            "  Transmitted {} bits ({} bytes) over {}",
            receipt.bits_sent, receipt.bytes_emitted, receipt.carrier_description
        );
        let reply = optical.receive_available(256);
        if !reply.is_empty() {
            println!("  Peer reply received: {} bytes", reply.len());
        }
        return;
    }

    if let Some(bits) = custom_bits {
        println!(
            "[SANDBOX-TEST LIVE ISOLATED PAYLOAD] {} bits",
            bits.len()
        );
        let runner = AegisIsolatedRunner::new(SandboxPolicy {
            max_steps: 500,
            max_ast_nodes: 512,
            max_decode_depth: 32,
            max_wall_ms: 1_500,
        });
        match runner.run_isolated(&bits) {
            Ok(rep) => println!(
                "  SKI result -> {} ({} steps, peak {} nodes, packet={}, isolation={})",
                rep.result,
                rep.steps_taken,
                rep.peak_nodes,
                rep.decoded_from_packet,
                rep.isolation_mode
            ),
            Err(e) => println!("  Payload rejected/halted -> {e}"),
        }
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No payload supplied. Pass --bits, --bits-file, --optical-tcp, --provision-shares, or --simulate for the offline benchmark.".into());
    }
    println!("[SANDBOX-TEST SIMULATION] RosettaCompiler + DarkForestGate + OS-Isolated AegisVm");

    let glyph = ["..#..", ".###.", "#.#.#", "#####", "..#..", ".#.#.", "#...#"];
    let ski_prog = SkiTerm::app(
        SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
        SkiTerm::I,
    );
    let packet =
        RosettaCompiler::pack(&glyph, Some(ski_prog), Some(BitgHeader::default())).unwrap();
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
    let _decoded = RosettaCompiler::decode(&rx_bits[offset..], 32).unwrap();

    let policy = SandboxPolicy {
        max_steps: 100,
        max_ast_nodes: 256,
        max_decode_depth: 32,
        max_wall_ms: 1_500,
    };
    let runner = AegisIsolatedRunner::new(policy);
    match runner.run_isolated(&rx_bits) {
        Ok(rep) => println!(
            "  Isolated packet SKI -> {} ({} steps, peak {} nodes, packet={}, isolation={})",
            rep.result, rep.steps_taken, rep.peak_nodes, rep.decoded_from_packet, rep.isolation_mode
        ),
        Err(e) => fail_exit(format!("Benign isolated packet execution failed: {e}")),
    }

    let sii = SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::I), SkiTerm::I);
    let omega = SkiTerm::app(sii.clone(), sii);
    let mut omega_bits = Vec::new();
    omega.encode_bits(&mut omega_bits);
    match runner.run_isolated(&omega_bits) {
        Ok(rep) => fail_exit(format!("Hostile Omega bomb unexpectedly completed: {}", rep.result)),
        Err(e) => println!("  Hostile Omega bomb -> {e}"),
    }

    let mut probe = SetvProbeSession::new("SOLAR-PROBE-ALPHA");
    probe.advance(SetvHandshakeStage::Presence).unwrap();
    probe.advance(SetvHandshakeStage::Recognition).unwrap();
    println!("  SETV probe {} stage: {:?}", probe.probe_id, probe.stage);
}

fn run_null_manifold(args: &[String]) {
    if let (Some(bg_path), Some(cand_path)) = (
        get_flag_value(args, "--bg-csv"),
        get_flag_value(args, "--candidate-csv"),
    ) {
        println!(
            "[CONJECTURE 1 LIVE: UNIVERSAL NULL MANIFOLD] bg={} | cand={}",
            bg_path, cand_path
        );
        let bg_patches =
            hardware::parse_matrix_csv(Path::new(&bg_path)).unwrap_or_else(|e| fail_exit(e));
        let cands =
            hardware::parse_matrix_csv(Path::new(&cand_path)).unwrap_or_else(|e| fail_exit(e));
        if bg_patches.is_empty() || cands.is_empty() {
            fail_exit("background and candidate CSVs must be non-empty".into());
        }
        let dim = bg_patches[0].len();
        let latent = (dim / 4).max(2).min(dim);
        let mut vae = BetaVaeManifold::new(dim, latent, 1.5, 42);
        vae.train_on_background(&bg_patches, 30, 0.08, 101);
        println!("  Calibrated null threshold: {:.4}", vae.calibrated_threshold);
        for (i, row) in cands.iter().enumerate() {
            let s = vae.score_patch(row);
            println!(
                "  Candidate #{}: loss={:.4} | off_manifold_anomaly={}",
                i + 1,
                s.beta_loss,
                s.is_off_manifold_anomaly
            );
        }
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No CSV supplied. Pass --bg-csv and --candidate-csv, or --simulate for the offline benchmark.".into());
    }
    println!("[CONJECTURE 1 SIMULATION: UNIVERSAL NULL MANIFOLD (Cross-Domain β-VAE)]");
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

fn run_entangled_litmus(args: &[String]) {
    if let Some(csv_path) = get_flag_value(args, "--trials-csv") {
        let trials =
            hardware::parse_bell_trials_csv(Path::new(&csv_path)).unwrap_or_else(|e| fail_exit(e));
        let report = compute_chsh_witness(&trials);
        println!(
            "[CONJECTURE 2 LIVE: BELL-CHSH WITNESS] {} (n={}, min_pair={})",
            csv_path,
            trials.len(),
            report.min_pair_count
        );
        println!(
            "  S={:.4} ± {:.4} ({:.2}σ above classical) | bell_violated={} | DI min-entropy >= {:.4} bits/bit",
            report.s_witness,
            report.s_std_err,
            report.sigma_above_classical,
            report.bell_violated,
            report.min_entropy_bound_per_bit
        );
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No trials CSV supplied. Pass --trials-csv, or --simulate for the offline benchmark.".into());
    }
    println!("[CONJECTURE 2 SIMULATION: ENTANGLED-WITNESS qRNG LITMUS TEST (PAP vs. DAT)]");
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
        "  Bell-CHSH witness S={:.3} ± {:.3} ({:.1}σ, violated={}) | DI min-entropy >= {:.3} bits/bit",
        active_chsh.s_witness,
        active_chsh.s_std_err,
        active_chsh.sigma_above_classical,
        active_chsh.bell_violated,
        active_chsh.min_entropy_bound_per_bit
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

fn run_unitary_veto(args: &[String]) {
    if get_flag_value(args, "--signal-csv").is_some()
        || get_flag_value(args, "--catalog-csv").is_some()
    {
        println!("[CONJECTURE 3 LIVE: UNITARY DENOISE + ORTHOGONAL VETO]");
        if let Some(sig_path) = get_flag_value(args, "--signal-csv") {
            let frames =
                hardware::parse_matrix_csv(Path::new(&sig_path)).unwrap_or_else(|e| fail_exit(e));
            if !frames.is_empty() {
                let noise_psd = estimate_noise_psd(&frames);
                let agg = aggressive_spectral_subtraction(&frames, &noise_psd, 3.5, 0.01);
                let uni = unitary_phase_preserving_denoise(&frames, &noise_psd, 1.2);
                println!(
                    "  {} ({} frames, empirical median PSD) -> Aggressive MNI={:.3} | Unitary MNI={:.3}",
                    sig_path,
                    frames.len(),
                    musical_noise_index(&agg),
                    musical_noise_index(&uni)
                );
            }
        }
        if let Some(cat_path) = get_flag_value(args, "--catalog-csv") {
            let ra: f64 = get_flag_value(args, "--candidate-ra")
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| {
                    fail_exit("--catalog-csv requires --candidate-ra <ARCSEC> and --candidate-dec <ARCSEC>".into())
                });
            let dec: f64 = get_flag_value(args, "--candidate-dec")
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| {
                    fail_exit("--catalog-csv requires --candidate-ra <ARCSEC> and --candidate-dec <ARCSEC>".into())
                });
            let psf: f64 = get_flag_value(args, "--psf-arcsec")
                .and_then(|v| v.parse().ok())
                .unwrap_or(6.5);
            let ir_sigma: f64 = get_flag_value(args, "--ir-sigma")
                .and_then(|v| v.parse().ok())
                .unwrap_or(6.1);
            let catalog = hardware::parse_highres_catalog_csv(Path::new(&cat_path))
                .unwrap_or_else(|e| fail_exit(e));
            let wise = WidePsfCandidate {
                id: "CANDIDATE-01".into(),
                ra_arcsec: ra,
                dec_arcsec: dec,
                psf_radius_arcsec: psf,
                ir_excess_sigma: ir_sigma,
            };
            println!(
                "  Catalog {} ({} sources, candidate RA={:.2}\" Dec={:.2}\" PSF={:.2}\") -> {:?}",
                cat_path,
                catalog.len(),
                ra,
                dec,
                psf,
                orthogonal_resolution_veto(&wise, &catalog)
            );
        }
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No CSV supplied. Pass --signal-csv / --catalog-csv, or --simulate for the offline benchmark.".into());
    }
    println!("[CONJECTURE 3 SIMULATION: RESOLUTION-INDUCED TARGET MIMICRY (Unitary + Orthogonal Veto)]");
    let mut rng = SplitMix64::new(314);
    let frames: Vec<Vec<f64>> = (0..12)
        .map(|_| (0..32).map(|_| rng.next_normal() * 0.5).collect())
        .collect();
    let noise_psd = estimate_noise_psd(&frames);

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

fn run_quarantine_test(args: &[String]) {
    if let Some(path) = get_flag_value(args, "--payload-file") {
        const MAX_INSPECT_BYTES: u64 = 262_144;
        let file = std::fs::File::open(&path)
            .unwrap_or_else(|e| fail_exit(format!("open '{path}': {e}")));
        let mut bytes = Vec::new();
        file.take(MAX_INSPECT_BYTES)
            .read_to_end(&mut bytes)
            .unwrap_or_else(|e| fail_exit(format!("read '{path}': {e}")));
        let rep = QuarantineVault::inspect_bytes(&path, &bytes, None);
        println!(
            "[CONJECTURE 4 LIVE: ZERO-SEMANTICS QUARANTINE] {} ({} bytes inspected)",
            path,
            bytes.len()
        );
        println!(
            "  H={:.3}, LZ77={:.3}, Zipf={:.2}, PeriodicCadence={} => pass={}",
            rep.shannon_entropy,
            rep.lz77_ratio,
            rep.zipf_slope,
            rep.ababab_localized,
            rep.passes_structural_screen
        );
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No payload file supplied. Pass --payload-file, or --simulate for the offline benchmark.".into());
    }
    println!("[CONJECTURE 4 SIMULATION: ZERO-SEMANTICS STRUCTURAL QUARANTINE]");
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

fn run_neuro_loop(args: &[String]) {
    if has_flag(args, "--register") {
        let out_path = get_flag_value(args, "--out")
            .unwrap_or_else(|| fail_exit("--register requires --out <SCHEDULE_FILE>".into()));
        let trials: usize = get_flag_value(args, "--trials")
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);
        let session_id =
            get_flag_value(args, "--session-id").unwrap_or_else(|| "HICE-BLINDED".into());
        let session = ShamBlindedSession::register_with_os_entropy(session_id, trials)
            .unwrap_or_else(|e| fail_exit(format!("{e:?}")));
        std::fs::write(&out_path, session.seal_to_string())
            .unwrap_or_else(|e| fail_exit(format!("write '{out_path}': {e}")));
        println!(
            "[CONJECTURE 5 PHASE 1: PRE-REGISTERED SCHEDULE] {} ({} trials)",
            out_path,
            session.trial_count()
        );
        println!("  SHA-256 commitment: {}", session.commitment_sha256());
        println!("  Keep schedule sealed until observations are logged, then run --unblind --schedule {} --obs-csv <CSV>.", out_path);
        return;
    }

    if let Some(csv_path) = get_flag_value(args, "--obs-csv") {
        let sched_path = get_flag_value(args, "--schedule").unwrap_or_else(|| {
            fail_exit("Live unblinding requires a pre-registered --schedule <FILE>. Generate one before data collection with: xenolink neuro-loop --register --trials N --out <FILE>".into())
        });
        let raw_sched = std::fs::read_to_string(&sched_path)
            .unwrap_or_else(|e| fail_exit(format!("read '{sched_path}': {e}")));
        let mut session = ShamBlindedSession::unseal_from_string(&raw_sched)
            .unwrap_or_else(|e| fail_exit(format!("schedule verification failed: {e:?}")));
        let obs = hardware::parse_neuro_observations_csv(Path::new(&csv_path))
            .unwrap_or_else(|e| fail_exit(e));
        if obs.len() < session.trial_count() {
            fail_exit(format!(
                "Observation CSV has {} rows, but pre-registered schedule requires {}",
                obs.len(),
                session.trial_count()
            ));
        }
        for row in obs.into_iter().take(session.trial_count()) {
            session
                .record_observation(row)
                .unwrap_or_else(|e| fail_exit(format!("{e:?}")));
        }
        let report = session
            .unblind_and_evaluate()
            .unwrap_or_else(|e| fail_exit(format!("{e:?}")));
        println!(
            "[CONJECTURE 5 LIVE: SHAM-BLINDED NEURO-TELEMETRY] {} (n={}, SHA-256={})",
            csv_path,
            report.total_trials,
            &report.schedule_commitment_sha256[..16]
        );
        println!(
            "  Active phys hits: {} | Sham phys hits: {} | Subj w/ sham or flare: {} => {:?}",
            report.active_physical_hits,
            report.sham_physical_hits,
            report.subjective_reports_during_sham_or_flare,
            report.verdict
        );
        return;
    }

    if !has_flag(args, "--simulate") {
        fail_exit("No live schedule/CSV supplied. Pass --register --out <FILE>, --unblind --schedule <FILE> --obs-csv <CSV>, or --simulate for the offline benchmark.".into());
    }
    println!("[CONJECTURE 5 SIMULATION: CLOSED-LOOP SHAM-BLINDED NEURO-TELEMETRY]");
    let mut session = ShamBlindedSession::register("HICE-SHAM-2026", 8, 909).unwrap();
    println!(
        "  Pre-registered dummy-load schedule SHA-256: {}",
        session.commitment_sha256()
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
