use std::io::Write;
use std::process::{Command, Stdio};
use xenolink::aegis_sandbox::AEGIS_WORKER_STDIN_LIMIT;
use xenolink::rosetta_compiler::{BitgHeader, RosettaCompiler, SkiTerm};

fn encode_worker_request(
    max_steps: usize,
    max_nodes: usize,
    max_depth: usize,
    max_ms: u64,
    bits: &[bool],
) -> String {
    let bit_str: String = bits.iter().map(|&b| if b { '1' } else { '0' }).collect();
    format!(
        "{max_steps} {max_nodes} {max_depth} {max_ms} {}\n{bit_str}\n",
        bits.len()
    )
}

fn run_worker(
    max_steps: usize,
    max_nodes: usize,
    max_depth: usize,
    max_ms: u64,
    bits: &[bool],
) -> String {
    let req = encode_worker_request(max_steps, max_nodes, max_depth, max_ms, bits);
    run_worker_raw(req.as_bytes(), true)
}

fn run_worker_raw(req: &[u8], expect_complete_write: bool) -> String {
    let exe = env!("CARGO_BIN_EXE_xenolink");
    let mut child = Command::new(exe)
        .arg("--aegis-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn xenolink --aegis-worker");
    {
        let mut stdin = child.stdin.take().unwrap();
        let write_result = stdin.write_all(req);
        if expect_complete_write {
            write_result.expect("write worker request");
        }
    }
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
    assert!(
        line.ends_with(" 00"),
        "expected encoded SkiTerm::I (00), got: {line}"
    );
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

#[test]
fn isolated_worker_rejects_request_larger_than_one_mib_without_ok() {
    let header = b"100 256 32 1500 1200000\n";
    let mut req = Vec::with_capacity(AEGIS_WORKER_STDIN_LIMIT + 64);
    req.extend_from_slice(header);
    req.resize(AEGIS_WORKER_STDIN_LIMIT + 1, b'0');
    req.push(b'\n');
    assert!(req.len() > AEGIS_WORKER_STDIN_LIMIT);
    let line = run_worker_raw(&req, false);
    assert!(
        !line.starts_with("OK "),
        "oversized worker request must not return OK, got: {line}"
    );
    assert!(
        line.contains("stdin_oversized") || line.starts_with("HALT "),
        "expected fail-closed HALT for oversized stdin, got: {line}"
    );
}

#[test]
fn isolated_worker_rejects_truncated_bitstream_without_ok() {
    let req = b"100 256 32 1500 8\n0101";
    let line = run_worker_raw(req, true);
    assert!(
        !line.starts_with("OK "),
        "truncated worker request must not return OK, got: {line}"
    );
    assert!(
        line.contains("stdin_truncated"),
        "expected stdin_truncated HALT, got: {line}"
    );
}

#[test]
fn cli_bits_file_expanding_past_one_mib_cannot_return_ok() {
    let exe = env!("CARGO_BIN_EXE_xenolink");
    let path = std::env::temp_dir().join(format!("xenolink-c1-bits-{}.bin", std::process::id()));
    std::fs::write(&path, vec![0u8; 200_000]).expect("write oversized bits-file");
    let out = Command::new(exe)
        .args(["sandbox-test", "--bits-file", path.to_str().unwrap()])
        .output()
        .expect("run sandbox-test --bits-file");
    let _ = std::fs::remove_file(&path);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "oversized --bits-file must fail closed, stdout={stdout} stderr={stderr}"
    );
    assert!(
        !stdout.contains("SKI result"),
        "oversized --bits-file must not report a SKI result, got: {stdout}"
    );
    assert!(
        !stdout.contains("OK "),
        "oversized --bits-file must not return OK, got: {stdout}"
    );
}
