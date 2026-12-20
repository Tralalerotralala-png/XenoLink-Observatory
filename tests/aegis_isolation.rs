use std::io::Write;
use std::process::{Command, Stdio};
use xenolink::rosetta_compiler::{BitgHeader, RosettaCompiler, SkiTerm};

fn run_worker(max_steps: usize, max_nodes: usize, max_depth: usize, max_ms: u64, bits: &[bool]) -> String {
    let exe = env!("CARGO_BIN_EXE_xenolink");
    let mut child = Command::new(exe)
        .arg("--aegis-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn xenolink --aegis-worker");
    let bit_str: String = bits.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let req = format!("{max_steps} {max_nodes} {max_depth} {max_ms}\n{bit_str}\n");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(req.as_bytes())
        .expect("write worker request");
    let out = child.wait_with_output().expect("wait worker");
    assert!(out.status.success(), "worker crashed: {:?}", out.status);
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn isolated_worker_executes_benign_ski_and_reports_os_controls() {
    let expr = SkiTerm::app(
        SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
        SkiTerm::I,
    );
    let mut bits = Vec::new();
    expr.encode_bits(&mut bits);
    let line = run_worker(100, 256, 32, 1500, &bits);
    assert!(line.starts_with("OK 2 "), "expected OK 2 ..., got: {line}");
    assert!(
        line.contains("worker("),
        "expected OS isolation descriptor, got: {line}"
    );
    assert!(line.ends_with(" 00"), "expected encoded SkiTerm::I (00), got: {line}");
}

#[test]
fn isolated_worker_halts_omega_bomb_with_structured_reason() {
    let sii = SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::I), SkiTerm::I);
    let omega = SkiTerm::app(sii.clone(), sii);
    let mut bits = Vec::new();
    omega.encode_bits(&mut bits);
    let line = run_worker(50, 256, 32, 1500, &bits);
    assert!(
        line.starts_with("HALT fuel ") || line.starts_with("HALT memory "),
        "expected structured HALT, got: {line}"
    );
    assert!(
        line.contains("worker("),
        "expected OS isolation descriptor in HALT, got: {line}"
    );
}

#[test]
fn isolated_worker_rejects_deep_nesting_payload() {
    let deep = vec![true; 400];
    let line = run_worker(100, 256, 16, 1500, &deep);
    assert!(
        line.starts_with("HALT decode "),
        "expected HALT decode, got: {line}"
    );
}

#[test]
fn isolated_worker_decodes_rosetta_contact_packet() {
    let glyph = ["010", "111", "101", "111", "010"];
    let prog = SkiTerm::app(
        SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
        SkiTerm::I,
    );
    let pkt = RosettaCompiler::pack(&glyph, Some(prog), Some(BitgHeader::default())).unwrap();
    let line = run_worker(100, 256, 32, 1500, &pkt.serialize_bits());
    assert!(
        line.starts_with("OK 2 ") && line.contains(" 1 "),
        "expected OK with packet flag=1, got: {line}"
    );
}
