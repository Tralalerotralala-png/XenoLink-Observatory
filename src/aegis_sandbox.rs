use crate::hardware;
use crate::medium_hal::{HalError, TransmissionReceipt, TransportChannel};
use crate::protocol_v2::{GovernanceError, Iaa2026CaseFile};
use crate::rosetta_compiler::{CompilerError, RosettaCompiler, SkiTerm};
use crate::xeno_decoder::XenoDecoder;
use crate::{sha256, sha256_hex, SplitMix64};
use std::collections::HashSet;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct SandboxPolicy {
    pub max_steps: usize,
    pub max_ast_nodes: usize,
    pub max_decode_depth: usize,
    pub max_wall_ms: u64,
}

impl Default for SandboxPolicy {
    fn default() -> Self {
        Self {
            max_steps: 1_000,
            max_ast_nodes: 2_048,
            max_decode_depth: 64,
            max_wall_ms: 500,
        }
    }
}

/// Parent write and worker read share this stdin frame bound.
pub const AEGIS_WORKER_STDIN_LIMIT: usize = 1024 * 1024;

/// Bytes reserved for the policy header, declared bit count, and framing newlines.
const AEGIS_WORKER_HEADER_BUDGET: usize = 256;

/// Largest ASCII `0`/`1` payload that still fits in [`AEGIS_WORKER_STDIN_LIMIT`].
pub const AEGIS_MAX_PAYLOAD_BITS: usize = AEGIS_WORKER_STDIN_LIMIT - AEGIS_WORKER_HEADER_BUDGET;

/// Largest `--bits-file` whose 8-bit expansion still fits in [`AEGIS_MAX_PAYLOAD_BITS`].
pub const AEGIS_MAX_BITS_FILE_BYTES: usize = AEGIS_MAX_PAYLOAD_BITS / 8;

fn encode_worker_request(policy: &SandboxPolicy, bits: &[bool]) -> Result<String, SandboxError> {
    if bits.len() > AEGIS_MAX_PAYLOAD_BITS {
        return Err(SandboxError::WorkerFailed(format!(
            "payload has {} bits; Aegis worker frame allows at most {AEGIS_MAX_PAYLOAD_BITS}",
            bits.len()
        )));
    }
    let bit_str: String = bits.iter().map(|&b| if b { '1' } else { '0' }).collect();
    let req = format!(
        "{} {} {} {} {}\n{}\n",
        policy.max_steps,
        policy.max_ast_nodes,
        policy.max_decode_depth,
        policy.max_wall_ms,
        bits.len(),
        bit_str
    );
    if req.len() > AEGIS_WORKER_STDIN_LIMIT {
        return Err(SandboxError::WorkerFailed(format!(
            "encoded worker request is {} bytes; limit is {AEGIS_WORKER_STDIN_LIMIT}",
            req.len()
        )));
    }
    Ok(req)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    FuelExhausted { steps: usize },
    MemoryLimitExceeded { nodes: usize, limit: usize },
    DepthLimitExceeded { depth: usize, limit: usize },
    TimeoutExceeded { elapsed_ms: u64, limit_ms: u64 },
    DecodeFailed(CompilerError),
    WorkerFailed(String),
    IsolatedHalt {
        reason: Box<SandboxError>,
        isolation_mode: String,
    },
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FuelExhausted { steps } => {
                write!(f, "execution terminated: fuel exhausted after {steps} steps")
            }
            Self::MemoryLimitExceeded { nodes, limit } => write!(
                f,
                "execution terminated: arena reached {nodes} nodes (limit: {limit})"
            ),
            Self::DepthLimitExceeded { depth, limit } => write!(
                f,
                "execution terminated: AST depth reached {depth} (limit: {limit})"
            ),
            Self::TimeoutExceeded {
                elapsed_ms,
                limit_ms,
            } => write!(
                f,
                "execution terminated: wall-clock timeout ({elapsed_ms} ms > {limit_ms} ms)"
            ),
            Self::DecodeFailed(e) => write!(f, "payload decode rejected: {e}"),
            Self::WorkerFailed(msg) => write!(f, "isolated worker failed: {msg}"),
            Self::IsolatedHalt {
                reason,
                isolation_mode,
            } => write!(f, "{reason} [isolated in {isolation_mode}]"),
        }
    }
}

impl Error for SandboxError {}

#[derive(Debug, Clone)]
pub struct ExecutionReport {
    pub result: SkiTerm,
    pub steps_taken: usize,
    pub peak_nodes: usize,
    pub isolation_mode: String,
    pub decoded_from_packet: bool,
}

#[derive(Debug, Clone, Copy)]
enum ArenaNode {
    S,
    K,
    I,
    App(usize, usize),
}

/// Iterative, arena-allocated SKI combinator VM.
///
/// Prevents stack-overflow DoS and pre-check memory blowups by storing all AST
/// nodes in a flat fixed-capacity `Vec<ArenaNode>` and enforcing node, depth,
/// step, and wall-clock limits *before* allocating new nodes.
pub struct AegisVm {
    policy: SandboxPolicy,
}

impl AegisVm {
    pub fn new(policy: SandboxPolicy) -> Self {
        Self { policy }
    }

    /// Decodes either a prime-preamble `ContactPacket` (extracting its `ski_payload`)
    /// or a raw SKI bitstream, then executes it inside the bounded arena VM.
    pub fn execute_payload_bits(&self, bits: &[bool]) -> Result<ExecutionReport, SandboxError> {
        if let Some(offset) = XenoDecoder::hunt_prime_preamble(bits, &[2, 3, 5, 7, 11]) {
            if let Ok(packet) = RosettaCompiler::decode(&bits[offset..], self.policy.max_decode_depth)
            {
                if let Some(term) = packet.ski_payload {
                    let mut rep = self.execute(term)?;
                    rep.decoded_from_packet = true;
                    return Ok(rep);
                }
            }
        }
        self.execute_bits(bits)
    }

    pub fn execute_bits(&self, bits: &[bool]) -> Result<ExecutionReport, SandboxError> {
        let (term, _) = SkiTerm::decode_bits(bits, self.policy.max_decode_depth)
            .map_err(SandboxError::DecodeFailed)?;
        self.execute(term)
    }

    pub fn execute(&self, root_term: SkiTerm) -> Result<ExecutionReport, SandboxError> {
        let start = Instant::now();
        let mut arena: Vec<ArenaNode> = Vec::with_capacity(self.policy.max_ast_nodes.min(256));
        let mut root = self.import_term(&root_term, &mut arena)?;

        let mut steps = 0usize;
        let mut peak_nodes = Self::live_node_count(&arena, root, self.policy.max_decode_depth)?;
        if peak_nodes > self.policy.max_ast_nodes {
            return Err(SandboxError::MemoryLimitExceeded {
                nodes: peak_nodes,
                limit: self.policy.max_ast_nodes,
            });
        }

        loop {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            if elapsed_ms > self.policy.max_wall_ms {
                return Err(SandboxError::TimeoutExceeded {
                    elapsed_ms,
                    limit_ms: self.policy.max_wall_ms,
                });
            }

            let changed = self.reduce_one_iterative(&mut arena, &mut root)?;
            if !changed {
                let result = self.export_term(&arena, root)?;
                return Ok(ExecutionReport {
                    result,
                    steps_taken: steps,
                    peak_nodes,
                    isolation_mode: "in-process-arena".to_string(),
                    decoded_from_packet: false,
                });
            }

            steps += 1;
            let live = Self::live_node_count(&arena, root, self.policy.max_decode_depth)?;
            if live > peak_nodes {
                peak_nodes = live;
            }
            if live > self.policy.max_ast_nodes {
                return Err(SandboxError::MemoryLimitExceeded {
                    nodes: live,
                    limit: self.policy.max_ast_nodes,
                });
            }
            if steps >= self.policy.max_steps {
                return Err(SandboxError::FuelExhausted { steps });
            }

            // Compact unreachable nodes if arena backing vector grows beyond 2x policy cap.
            if arena.len() > self.policy.max_ast_nodes.saturating_mul(2) {
                let mut compacted = Vec::with_capacity(live);
                root = Self::compact_arena(&arena, root, &mut compacted, self.policy.max_ast_nodes)?;
                arena = compacted;
            }
        }
    }

    fn alloc_node(&self, arena: &mut Vec<ArenaNode>, node: ArenaNode) -> Result<usize, SandboxError> {
        let cap = self.policy.max_ast_nodes.saturating_mul(4).max(64);
        if arena.len() >= cap {
            return Err(SandboxError::MemoryLimitExceeded {
                nodes: arena.len() + 1,
                limit: self.policy.max_ast_nodes,
            });
        }
        let id = arena.len();
        arena.push(node);
        Ok(id)
    }

    fn import_term(
        &self,
        term: &SkiTerm,
        arena: &mut Vec<ArenaNode>,
    ) -> Result<usize, SandboxError> {
        enum Work<'a> {
            Visit(&'a SkiTerm, usize),
            BuildApp,
        }
        let mut work = vec![Work::Visit(term, 0)];
        let mut results: Vec<usize> = Vec::new();
        let mut count = 0usize;

        while let Some(item) = work.pop() {
            match item {
                Work::Visit(t, depth) => {
                    if depth > self.policy.max_decode_depth {
                        return Err(SandboxError::DepthLimitExceeded {
                            depth,
                            limit: self.policy.max_decode_depth,
                        });
                    }
                    count += 1;
                    if count > self.policy.max_ast_nodes {
                        return Err(SandboxError::MemoryLimitExceeded {
                            nodes: count,
                            limit: self.policy.max_ast_nodes,
                        });
                    }
                    match t {
                        SkiTerm::S => results.push(self.alloc_node(arena, ArenaNode::S)?),
                        SkiTerm::K => results.push(self.alloc_node(arena, ArenaNode::K)?),
                        SkiTerm::I => results.push(self.alloc_node(arena, ArenaNode::I)?),
                        SkiTerm::App(l, r) => {
                            work.push(Work::BuildApp);
                            work.push(Work::Visit(r, depth + 1));
                            work.push(Work::Visit(l, depth + 1));
                        }
                    }
                }
                Work::BuildApp => {
                    let r_id = results.pop().expect("rhs node");
                    let l_id = results.pop().expect("lhs node");
                    results.push(self.alloc_node(arena, ArenaNode::App(l_id, r_id))?);
                }
            }
        }
        Ok(results.pop().expect("root node"))
    }

    fn live_node_count(
        arena: &[ArenaNode],
        root: usize,
        max_depth: usize,
    ) -> Result<usize, SandboxError> {
        let mut stack = vec![(root, 0usize)];
        let mut count = 0usize;
        while let Some((idx, depth)) = stack.pop() {
            if depth > max_depth {
                return Err(SandboxError::DepthLimitExceeded {
                    depth,
                    limit: max_depth,
                });
            }
            count += 1;
            if let ArenaNode::App(l, r) = arena[idx] {
                stack.push((r, depth + 1));
                stack.push((l, depth + 1));
            }
        }
        Ok(count)
    }

    fn compact_arena(
        old: &[ArenaNode],
        root: usize,
        new_arena: &mut Vec<ArenaNode>,
        limit: usize,
    ) -> Result<usize, SandboxError> {
        enum Task {
            Visit(usize),
            BuildApp,
        }
        let mut work = vec![Task::Visit(root)];
        let mut out = Vec::new();
        while let Some(task) = work.pop() {
            match task {
                Task::Visit(id) => {
                    if new_arena.len() >= limit {
                        return Err(SandboxError::MemoryLimitExceeded {
                            nodes: new_arena.len() + 1,
                            limit,
                        });
                    }
                    match old[id] {
                        ArenaNode::S => {
                            let nid = new_arena.len();
                            new_arena.push(ArenaNode::S);
                            out.push(nid);
                        }
                        ArenaNode::K => {
                            let nid = new_arena.len();
                            new_arena.push(ArenaNode::K);
                            out.push(nid);
                        }
                        ArenaNode::I => {
                            let nid = new_arena.len();
                            new_arena.push(ArenaNode::I);
                            out.push(nid);
                        }
                        ArenaNode::App(l, r) => {
                            work.push(Task::BuildApp);
                            work.push(Task::Visit(r));
                            work.push(Task::Visit(l));
                        }
                    }
                }
                Task::BuildApp => {
                    let r = out.pop().expect("rhs");
                    let l = out.pop().expect("lhs");
                    let nid = new_arena.len();
                    new_arena.push(ArenaNode::App(l, r));
                    out.push(nid);
                }
            }
        }
        Ok(out.pop().expect("compacted root"))
    }

    fn export_term(&self, arena: &[ArenaNode], root: usize) -> Result<SkiTerm, SandboxError> {
        enum Task {
            Visit(usize),
            BuildApp,
        }
        let mut work = vec![Task::Visit(root)];
        let mut out: Vec<SkiTerm> = Vec::new();
        while let Some(task) = work.pop() {
            match task {
                Task::Visit(id) => match arena[id] {
                    ArenaNode::S => out.push(SkiTerm::S),
                    ArenaNode::K => out.push(SkiTerm::K),
                    ArenaNode::I => out.push(SkiTerm::I),
                    ArenaNode::App(l, r) => {
                        work.push(Task::BuildApp);
                        work.push(Task::Visit(r));
                        work.push(Task::Visit(l));
                    }
                },
                Task::BuildApp => {
                    let r = out.pop().expect("rhs");
                    let l = out.pop().expect("lhs");
                    out.push(SkiTerm::app(l, r));
                }
            }
        }
        Ok(out.pop().expect("exported term"))
    }

    /// Performs a single leftmost-outermost normal-order reduction step iteratively.
    fn reduce_one_iterative(
        &self,
        arena: &mut Vec<ArenaNode>,
        root: &mut usize,
    ) -> Result<bool, SandboxError> {
        // Explicit path from root to current candidate node: (parent_id, is_left_child).
        let mut search_stack: Vec<(usize, Vec<(usize, bool)>)> = vec![(*root, Vec::new())];

        while let Some((node_id, path)) = search_stack.pop() {
            if path.len() > self.policy.max_decode_depth {
                return Err(SandboxError::DepthLimitExceeded {
                    depth: path.len(),
                    limit: self.policy.max_decode_depth,
                });
            }
            if let ArenaNode::App(lhs, rhs) = arena[node_id] {
                // Rule I: (I x) -> x
                if matches!(arena[lhs], ArenaNode::I) {
                    Self::replace_at_path(arena, root, &path, rhs);
                    return Ok(true);
                }
                if let ArenaNode::App(ll, lr) = arena[lhs] {
                    // Rule K: ((K x) y) -> x
                    if matches!(arena[ll], ArenaNode::K) {
                        Self::replace_at_path(arena, root, &path, lr);
                        return Ok(true);
                    }
                    if let ArenaNode::App(lll, llr) = arena[ll] {
                        // Rule S: (((S x) y) z) -> ((x z) (y z))
                        if matches!(arena[lll], ArenaNode::S) {
                            let x = llr;
                            let y = lr;
                            let z = rhs;
                            // Pre-check node budget before duplicating `z`!
                            let z_size =
                                Self::live_node_count(arena, z, self.policy.max_decode_depth)?;
                            let current_live =
                                Self::live_node_count(arena, *root, self.policy.max_decode_depth)?;
                            let projected = current_live.saturating_add(z_size);
                            if projected > self.policy.max_ast_nodes {
                                return Err(SandboxError::MemoryLimitExceeded {
                                    nodes: projected,
                                    limit: self.policy.max_ast_nodes,
                                });
                            }
                            let xz = self.alloc_node(arena, ArenaNode::App(x, z))?;
                            let yz = self.alloc_node(arena, ArenaNode::App(y, z))?;
                            let reduced = self.alloc_node(arena, ArenaNode::App(xz, yz))?;
                            Self::replace_at_path(arena, root, &path, reduced);
                            return Ok(true);
                        }
                    }
                }
                // Normal-order leftmost-outermost: push rhs first so lhs is popped first.
                let mut right_path = path.clone();
                right_path.push((node_id, false));
                search_stack.push((rhs, right_path));

                let mut left_path = path;
                left_path.push((node_id, true));
                search_stack.push((lhs, left_path));
            }
        }
        Ok(false)
    }

    fn replace_at_path(
        arena: &mut [ArenaNode],
        root: &mut usize,
        path: &[(usize, bool)],
        replacement: usize,
    ) {
        if let Some(&(parent_id, is_left)) = path.last() {
            if let ArenaNode::App(l, r) = arena[parent_id] {
                arena[parent_id] = if is_left {
                    ArenaNode::App(replacement, r)
                } else {
                    ArenaNode::App(l, replacement)
                };
            }
        } else {
            *root = replacement;
        }
    }
}

// ============================================================================
// OS-Level Isolated Worker Sandbox (Child Process + OS Quotas)
// ============================================================================

/// Executes untrusted payloads inside a dedicated isolated child process
/// (`xenolink --aegis-worker`) with OS memory/CPU/process limits and a
/// parent-enforced wall-clock kill timer.
pub struct AegisIsolatedRunner {
    policy: SandboxPolicy,
}

impl AegisIsolatedRunner {
    pub fn new(policy: SandboxPolicy) -> Self {
        Self { policy }
    }

    pub fn run_isolated(&self, bits: &[bool]) -> Result<ExecutionReport, SandboxError> {
        let req = encode_worker_request(&self.policy, bits)?;
        let exe = std::env::current_exe()
            .map_err(|e| SandboxError::WorkerFailed(format!("locate current_exe: {e}")))?;

        let mut cmd = Command::new(exe);
        cmd.arg("--aegis-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        #[cfg(windows)]
        let parent_job_guard = {
            // Best-effort flag; updated below once child handle is assigned.
            cmd.env_remove("XENOLINK_AEGIS_PARENT_JOB");
            None::<ParentJobGuard>
        };

        let mut child = cmd
            .spawn()
            .map_err(|e| SandboxError::WorkerFailed(format!("spawn worker: {e}")))?;

        #[cfg(windows)]
        let (_parent_job_guard, parent_job_tag) = {
            drop(parent_job_guard);
            match assign_child_to_windows_job(&child) {
                Some((guard, tag)) => (Some(guard), Some(tag)),
                None => (None, None),
            }
        };
        #[cfg(not(windows))]
        let parent_job_tag: Option<String> = None;

        match child.stdin.take() {
            Some(mut stdin) => {
                if let Err(e) = stdin.write_all(req.as_bytes()) {
                    drop(stdin);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(SandboxError::WorkerFailed(format!(
                        "write worker stdin: {e}"
                    )));
                }
            }
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SandboxError::WorkerFailed(
                    "worker stdin pipe unavailable".into(),
                ));
            }
        }

        // Drain stdout and stderr concurrently on bounded reader threads before waiting
        // so large worker output cannot deadlock on full OS pipe buffers.
        let stdout_handle = child.stdout.take().map(|out_pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = out_pipe.take(1024 * 1024).read_to_end(&mut buf);
                buf
            })
        });
        let stderr_handle = child.stderr.take().map(|err_pipe| {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = err_pipe.take(256 * 1024).read_to_end(&mut buf);
                buf
            })
        });

        let deadline =
            Instant::now() + Duration::from_millis(self.policy.max_wall_ms.saturating_add(1_500));
        let exit_status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        if let Some(h) = stdout_handle {
                            let _ = h.join();
                        }
                        if let Some(h) = stderr_handle {
                            let _ = h.join();
                        }
                        let mode = match &parent_job_tag {
                            Some(tag) => tag.clone(),
                            None => "os-child-process".to_string(),
                        };
                        return Err(SandboxError::IsolatedHalt {
                            reason: Box::new(SandboxError::TimeoutExceeded {
                                elapsed_ms: self.policy.max_wall_ms.saturating_add(1_500),
                                limit_ms: self.policy.max_wall_ms,
                            }),
                            isolation_mode: mode,
                        });
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(SandboxError::WorkerFailed(format!("wait worker: {e}")));
                }
            }
        };

        let stdout_bytes = stdout_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stderr_bytes = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();
        let stdout = String::from_utf8_lossy(&stdout_bytes);
        let first_line = stdout.lines().next().unwrap_or("").trim();

        let combine_mode = |worker_mode: &str| -> String {
            match &parent_job_tag {
                Some(ptag) => format!("{ptag}+{worker_mode}"),
                None => worker_mode.to_string(),
            }
        };

        if let Some(rest) = first_line.strip_prefix("OK ") {
            let parts: Vec<&str> = rest.splitn(5, ' ').collect();
            if parts.len() == 5 {
                let steps_taken: usize = parts[0].parse().unwrap_or(0);
                let peak_nodes: usize = parts[1].parse().unwrap_or(0);
                let from_pkt = parts[2] == "1";
                let iso_mode = combine_mode(parts[3]);
                let res_bits: Vec<bool> = parts[4]
                    .chars()
                    .filter_map(|c| match c {
                        '0' => Some(false),
                        '1' => Some(true),
                        _ => None,
                    })
                    .collect();
                let (result, _) = SkiTerm::decode_bits(&res_bits, self.policy.max_decode_depth)
                    .map_err(SandboxError::DecodeFailed)?;
                return Ok(ExecutionReport {
                    result,
                    steps_taken,
                    peak_nodes,
                    isolation_mode: iso_mode,
                    decoded_from_packet: from_pkt,
                });
            }
        }

        if let Some(rest) = first_line.strip_prefix("HALT ") {
            let parts: Vec<&str> = rest.splitn(3, ' ').collect();
            if parts.len() == 3 {
                let kind = parts[0];
                let iso_mode = combine_mode(parts[1]);
                let detail = parts[2];
                let inner = match kind {
                    "fuel" => SandboxError::FuelExhausted {
                        steps: detail.parse().unwrap_or(self.policy.max_steps),
                    },
                    "memory" => {
                        let (n, l) = detail
                            .split_once('/')
                            .map(|(a, b)| {
                                (
                                    a.parse().unwrap_or(self.policy.max_ast_nodes),
                                    b.parse().unwrap_or(self.policy.max_ast_nodes),
                                )
                            })
                            .unwrap_or((self.policy.max_ast_nodes, self.policy.max_ast_nodes));
                        SandboxError::MemoryLimitExceeded { nodes: n, limit: l }
                    }
                    "depth" => {
                        let (d, l) = detail
                            .split_once('/')
                            .map(|(a, b)| {
                                (
                                    a.parse().unwrap_or(self.policy.max_decode_depth),
                                    b.parse().unwrap_or(self.policy.max_decode_depth),
                                )
                            })
                            .unwrap_or((self.policy.max_decode_depth, self.policy.max_decode_depth));
                        SandboxError::DepthLimitExceeded { depth: d, limit: l }
                    }
                    "timeout" => {
                        let (e, l) = detail
                            .split_once('/')
                            .map(|(a, b)| {
                                (
                                    a.parse().unwrap_or(self.policy.max_wall_ms),
                                    b.parse().unwrap_or(self.policy.max_wall_ms),
                                )
                            })
                            .unwrap_or((self.policy.max_wall_ms, self.policy.max_wall_ms));
                        SandboxError::TimeoutExceeded {
                            elapsed_ms: e,
                            limit_ms: l,
                        }
                    }
                    "decode" => SandboxError::WorkerFailed(format!("payload decode rejected: {detail}")),
                    _ => SandboxError::WorkerFailed(detail.to_string()),
                };
                return Err(SandboxError::IsolatedHalt {
                    reason: Box::new(inner),
                    isolation_mode: iso_mode,
                });
            }
        }

        if let Some(err_msg) = first_line.strip_prefix("ERR ") {
            return Err(SandboxError::WorkerFailed(err_msg.to_string()));
        }

        let stderr = String::from_utf8_lossy(&stderr_bytes);
        Err(SandboxError::WorkerFailed(format!(
            "worker exited with {}: {}",
            exit_status,
            stderr.trim()
        )))
    }
}

#[cfg(windows)]
struct ParentJobGuard(*mut core::ffi::c_void);

#[cfg(windows)]
impl Drop for ParentJobGuard {
    fn drop(&mut self) {
        #[link(name = "kernel32")]
        extern "system" {
            fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
        }
        if !self.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn assign_child_to_windows_job(child: &std::process::Child) -> Option<(ParentJobGuard, String)> {
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    struct JobObjectBasicLimitInformation {
        per_process_user_time_limit: i64,
        per_job_user_time_limit: i64,
        limit_flags: u32,
        minimum_working_set_size: usize,
        maximum_working_set_size: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }
    #[repr(C)]
    struct IoCounters {
        read_operation_count: u64,
        write_operation_count: u64,
        other_operation_count: u64,
        read_transfer_count: u64,
        write_transfer_count: u64,
        other_transfer_count: u64,
    }
    #[repr(C)]
    struct JobObjectExtendedLimitInformation {
        basic_limit_information: JobObjectBasicLimitInformation,
        io_info: IoCounters,
        process_memory_limit: usize,
        job_memory_limit: usize,
        peak_process_memory_used: usize,
        peak_job_memory_used: usize,
    }
    #[repr(C)]
    struct JobObjectBasicUiRestrictions {
        ui_restrictions_class: u32,
    }

    const JOB_OBJECT_BASIC_UI_RESTRICTIONS: u32 = 4;
    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: u32 = 9;
    const JOB_OBJECT_LIMIT_PROCESS_TIME: u32 = 0x0000_0002;
    const JOB_OBJECT_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
    const JOB_OBJECT_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
    const JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x0000_0400;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
    const JOB_OBJECT_UILIMIT_ALL: u32 = 0x0000_00FF;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateJobObjectW(
            lp_job_attributes: *mut core::ffi::c_void,
            lp_name: *const u16,
        ) -> *mut core::ffi::c_void;
        fn SetInformationJobObject(
            h_job: *mut core::ffi::c_void,
            job_object_information_class: u32,
            lp_job_object_information: *const core::ffi::c_void,
            cb_job_object_information_length: u32,
        ) -> i32;
        fn AssignProcessToJobObject(
            h_job: *mut core::ffi::c_void,
            h_process: *mut core::ffi::c_void,
        ) -> i32;
    }

    unsafe {
        let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
        if job.is_null() {
            return None;
        }
        let guard = ParentJobGuard(job);

        let mut info: JobObjectExtendedLimitInformation = std::mem::zeroed();
        info.basic_limit_information.limit_flags = JOB_OBJECT_LIMIT_PROCESS_TIME
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // 2 seconds user CPU time in 100-ns units.
        info.basic_limit_information.per_process_user_time_limit = 20_000_000;
        info.basic_limit_information.active_process_limit = 1;
        info.process_memory_limit = 128 * 1024 * 1024;

        let ok_lim = SetInformationJobObject(
            job,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
            (&info as *const JobObjectExtendedLimitInformation).cast(),
            std::mem::size_of::<JobObjectExtendedLimitInformation>() as u32,
        );
        if ok_lim == 0 {
            return None;
        }

        let ui = JobObjectBasicUiRestrictions {
            ui_restrictions_class: JOB_OBJECT_UILIMIT_ALL,
        };
        let ok_ui = SetInformationJobObject(
            job,
            JOB_OBJECT_BASIC_UI_RESTRICTIONS,
            (&ui as *const JobObjectBasicUiRestrictions).cast(),
            std::mem::size_of::<JobObjectBasicUiRestrictions>() as u32,
        );

        let ok_assign = AssignProcessToJobObject(job, child.as_raw_handle().cast());
        if ok_assign == 0 {
            return None;
        }

        let mut controls = vec!["job_mem=128M", "job_cpu=2s", "max_proc=1", "kill_on_close"];
        if ok_ui != 0 {
            controls.push("ui_restricted");
        }
        Some((guard, format!("parent-job({})", controls.join("+"))))
    }
}

/// Applies OS-level process confinement inside the `--aegis-worker` child process.
/// Reports ONLY the isolation mechanisms that actually succeeded on this host.
fn apply_os_sandbox() -> String {
    #[cfg(target_os = "linux")]
    {
        #[repr(C)]
        struct RLimit {
            rlim_cur: u64,
            rlim_max: u64,
        }
        const RLIMIT_CPU: i32 = 0;
        const RLIMIT_FSIZE: i32 = 1;
        const RLIMIT_CORE: i32 = 4;
        const RLIMIT_AS: i32 = 9;
        const PR_SET_NO_NEW_PRIVS: i32 = 38;
        const CLONE_NEWUSER: i32 = 0x1000_0000;
        const CLONE_NEWNET: i32 = 0x4000_0000;

        extern "C" {
            fn setrlimit(resource: i32, rlim: *const RLimit) -> i32;
            fn prctl(option: i32, arg2: usize, arg3: usize, arg4: usize, arg5: usize) -> i32;
            fn unshare(flags: i32) -> i32;
        }

        let mut active = Vec::new();
        unsafe {
            let mem = RLimit {
                rlim_cur: 256 * 1024 * 1024,
                rlim_max: 256 * 1024 * 1024,
            };
            if setrlimit(RLIMIT_AS, &mem) == 0 {
                active.push("rlimit_as=256M");
            }
            let cpu = RLimit {
                rlim_cur: 2,
                rlim_max: 2,
            };
            if setrlimit(RLIMIT_CPU, &cpu) == 0 {
                active.push("rlimit_cpu=2s");
            }
            let zero = RLimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if setrlimit(RLIMIT_FSIZE, &zero) == 0 {
                active.push("fsize=0");
            }
            if setrlimit(RLIMIT_CORE, &zero) == 0 {
                active.push("core=0");
            }
            if prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0 {
                active.push("no_new_privs");
            }
            if unshare(CLONE_NEWUSER | CLONE_NEWNET) == 0 {
                active.push("userns+netns_isolated");
            } else if unshare(CLONE_NEWNET) == 0 {
                active.push("netns_isolated");
            }
        }
        if active.is_empty() {
            "linux-worker(child-process)".to_string()
        } else {
            format!("linux-worker({})", active.join("+"))
        }
    }

    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetProcessMitigationPolicy(
                mitigation_policy: u32,
                lp_buffer: *const core::ffi::c_void,
                dw_length: usize,
            ) -> i32;
        }
        // PROCESS_MITIGATION_POLICY values (winnt.h)
        const PROCESS_DYNAMIC_CODE_POLICY: u32 = 2;
        const PROCESS_STRICT_HANDLE_CHECK_POLICY: u32 = 3;
        const PROCESS_CHILD_PROCESS_POLICY: u32 = 13;

        let mut active = Vec::new();
        unsafe {
            // Prohibit dynamic code generation (ACG).
            let acg: u32 = 0x1; // ProhibitDynamicCode = 1
            if SetProcessMitigationPolicy(
                PROCESS_DYNAMIC_CODE_POLICY,
                (&acg as *const u32).cast(),
                std::mem::size_of::<u32>(),
            ) != 0
            {
                active.push("no_dyn_code");
            }
            // Raise exception on invalid handle references.
            let strict_handles: u32 = 0x3; // RaiseExceptionOnInvalidHandleReference | HandleExceptionsPermanentlyEnabled
            if SetProcessMitigationPolicy(
                PROCESS_STRICT_HANDLE_CHECK_POLICY,
                (&strict_handles as *const u32).cast(),
                std::mem::size_of::<u32>(),
            ) != 0
            {
                active.push("strict_handles");
            }
            // Block spawning child processes from inside the worker.
            let no_child: u32 = 0x1; // NoChildProcessCreation = 1
            if SetProcessMitigationPolicy(
                PROCESS_CHILD_PROCESS_POLICY,
                (&no_child as *const u32).cast(),
                std::mem::size_of::<u32>(),
            ) != 0
            {
                active.push("no_child_proc");
            }
        }
        if active.is_empty() {
            "windows-worker(child-process)".to_string()
        } else {
            format!("windows-worker({})", active.join("+"))
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    {
        "unix-worker(child-process)".to_string()
    }
}

/// Entrypoint for `xenolink --aegis-worker`. Confines the process via OS limits,
/// reads a bounded request from stdin, executes inside `AegisVm`, and prints a single
/// structured response line to stdout.
pub fn run_worker_main() -> ! {
    let iso_mode = apply_os_sandbox();

    let mut raw_bytes = Vec::new();
    let read_limit = (AEGIS_WORKER_STDIN_LIMIT as u64).saturating_add(1);
    if let Err(e) = io::stdin().take(read_limit).read_to_end(&mut raw_bytes) {
        println!("HALT worker {iso_mode} read_stdin_failed: {e}");
        std::process::exit(0);
    }
    if raw_bytes.len() > AEGIS_WORKER_STDIN_LIMIT {
        println!("HALT worker {iso_mode} stdin_oversized");
        std::process::exit(0);
    }
    let raw = match String::from_utf8(raw_bytes) {
        Ok(s) => s,
        Err(_) => {
            println!("HALT worker {iso_mode} stdin_not_utf8");
            std::process::exit(0);
        }
    };
    if raw.is_empty() || !raw.ends_with('\n') {
        println!("HALT worker {iso_mode} stdin_truncated");
        std::process::exit(0);
    }

    let mut lines = raw.lines();
    let header = lines.next().unwrap_or("");
    let nums: Vec<u64> = header
        .split_whitespace()
        .filter_map(|t| t.parse::<u64>().ok())
        .collect();
    if nums.len() != 5 {
        println!("HALT worker {iso_mode} invalid_worker_header");
        std::process::exit(0);
    }

    let policy = SandboxPolicy {
        max_steps: (nums[0] as usize).clamp(1, 50_000),
        max_ast_nodes: (nums[1] as usize).clamp(16, 65_536),
        max_decode_depth: (nums[2] as usize).clamp(4, 256),
        max_wall_ms: nums[3].clamp(10, 10_000),
    };
    let declared_bits = nums[4];

    let Some(bit_line) = lines.next() else {
        println!("HALT worker {iso_mode} stdin_truncated");
        std::process::exit(0);
    };
    if lines.next().is_some() {
        println!("HALT worker {iso_mode} stdin_truncated");
        std::process::exit(0);
    }
    if declared_bits > AEGIS_MAX_PAYLOAD_BITS as u64 || bit_line.len() as u64 != declared_bits {
        println!("HALT worker {iso_mode} stdin_truncated");
        std::process::exit(0);
    }
    if !bit_line.bytes().all(|b| b == b'0' || b == b'1') {
        println!("HALT worker {iso_mode} invalid_worker_bits");
        std::process::exit(0);
    }
    let bits: Vec<bool> = bit_line.bytes().map(|b| b == b'1').collect();

    let vm = AegisVm::new(policy);
    match vm.execute_payload_bits(&bits) {
        Ok(rep) => {
            let mut out_bits = Vec::new();
            rep.result.encode_bits(&mut out_bits);
            let encoded: String = out_bits
                .into_iter()
                .map(|b| if b { '1' } else { '0' })
                .collect();
            println!(
                "OK {} {} {} {} {}",
                rep.steps_taken,
                rep.peak_nodes,
                u8::from(rep.decoded_from_packet),
                iso_mode,
                encoded
            );
        }
        Err(e) => match e {
            SandboxError::FuelExhausted { steps } => {
                println!("HALT fuel {iso_mode} {steps}");
            }
            SandboxError::MemoryLimitExceeded { nodes, limit } => {
                println!("HALT memory {iso_mode} {nodes}/{limit}");
            }
            SandboxError::DepthLimitExceeded { depth, limit } => {
                println!("HALT depth {iso_mode} {depth}/{limit}");
            }
            SandboxError::TimeoutExceeded {
                elapsed_ms,
                limit_ms,
            } => {
                println!("HALT timeout {iso_mode} {elapsed_ms}/{limit_ms}");
            }
            SandboxError::DecodeFailed(de) => {
                println!("HALT decode {iso_mode} {de}");
            }
            other => {
                println!("HALT worker {iso_mode} {other}");
            }
        },
    }
    std::process::exit(0);
}

// ============================================================================
// DarkForestGate: Shamir Secret Sharing + SHA-256 Commitment
// ============================================================================

const FIELD_PRIME: u128 = (1u128 << 61) - 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustodianShare {
    pub custodian_id: u64,
    pub value: u64,
}

impl CustodianShare {
    pub fn format_line(&self) -> String {
        format!("{}:{}", self.custodian_id, self.value)
    }

    pub fn parse_line(line: &str) -> Result<Self, String> {
        let (id_s, val_s) = line
            .trim()
            .split_once(':')
            .or_else(|| line.trim().split_once(','))
            .ok_or_else(|| format!("expected 'custodian_id:value' in '{line}'"))?;
        let custodian_id: u64 = id_s
            .trim()
            .parse()
            .map_err(|e| format!("invalid custodian_id '{id_s}': {e}"))?;
        let value: u64 = val_s
            .trim()
            .parse()
            .map_err(|e| format!("invalid share value '{val_s}': {e}"))?;
        Ok(Self {
            custodian_id,
            value,
        })
    }
}

pub fn load_shares_file(path: &Path) -> Result<(usize, [u8; 32], Vec<CustodianShare>), String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("read shares file '{}': {e}", path.display()))?;
    let mut threshold: Option<usize> = None;
    let mut commitment: Option<[u8; 32]> = None;
    let mut shares = Vec::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("threshold=") {
            threshold = Some(
                rest.trim()
                    .parse::<usize>()
                    .map_err(|e| format!("line {}: bad threshold: {e}", idx + 1))?,
            );
        } else if let Some(rest) = line.strip_prefix("commitment=") {
            commitment = Some(parse_hex_32(rest.trim())?);
        } else {
            shares.push(CustodianShare::parse_line(line)?);
        }
    }

    let t = threshold.ok_or_else(|| "shares file missing 'threshold=' header".to_string())?;
    let c = commitment.ok_or_else(|| "shares file missing 'commitment=' header".to_string())?;
    Ok((t, c, shares))
}

pub fn save_shares_file(
    path: &Path,
    threshold: usize,
    commitment_hex: &str,
    shares: &[CustodianShare],
) -> Result<(), String> {
    let mut buf = format!(
        "# XenoLink DarkForestGate custodian shares (keep shares separated across custodians)\nthreshold={threshold}\ncommitment={commitment_hex}\n"
    );
    for s in shares {
        buf.push_str(&s.format_line());
        buf.push('\n');
    }
    fs::write(path, buf).map_err(|e| format!("write shares file '{}': {e}", path.display()))
}

fn parse_hex_32(hex: &str) -> Result<[u8; 32], String> {
    if hex.len() != 64 {
        return Err(format!("expected 64-char SHA-256 hex, got {} chars", hex.len()));
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|e| format!("invalid hex byte at {}: {e}", i * 2))?;
        *slot = byte;
    }
    Ok(out)
}

#[derive(Debug, Clone)]
pub enum GateError {
    InvalidThreshold,
    SecretOutOfField,
    InsufficientShares { provided: usize, required: usize },
    DuplicateOrZeroCustodian,
    InconsistentExtraShare { custodian_id: u64 },
    ConsensusVerificationFailed,
    EntropyError(String),
    GovernanceBlocked(GovernanceError),
    TransportError(HalError),
}

impl fmt::Display for GateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidThreshold => write!(f, "threshold must be >= 2 and <= total custodians"),
            Self::SecretOutOfField => write!(f, "secret must be strictly less than 2^61 - 1"),
            Self::InsufficientShares { provided, required } => write!(
                f,
                "transmit blocked: {provided} custodian shares provided, {required} required"
            ),
            Self::DuplicateOrZeroCustodian => {
                write!(f, "custodian IDs must be unique and non-zero")
            }
            Self::InconsistentExtraShare { custodian_id } => write!(
                f,
                "transmit blocked: share for custodian {custodian_id} is inconsistent with quorum polynomial"
            ),
            Self::ConsensusVerificationFailed => {
                write!(f, "transmit blocked: reconstructed key failed SHA-256 commitment check")
            }
            Self::EntropyError(e) => write!(f, "OS CSPRNG error: {e}"),
            Self::GovernanceBlocked(g) => write!(f, "IAA 2026 governance blocked TX: {g:?}"),
            Self::TransportError(e) => write!(f, "transport error: {e}"),
        }
    }
}

impl Error for GateError {}

pub struct DarkForestGate {
    threshold: usize,
    secret_commitment: [u8; 32],
}

fn commit_secret(secret: u128) -> [u8; 32] {
    let mut preimage = Vec::with_capacity(32);
    preimage.extend_from_slice(b"XENOLINK-DFG-V2:");
    preimage.extend_from_slice(&(secret as u64).to_be_bytes());
    sha256(&preimage)
}

impl DarkForestGate {
    pub fn from_commitment(threshold: usize, secret_commitment: [u8; 32]) -> Result<Self, GateError> {
        if threshold < 2 {
            return Err(GateError::InvalidThreshold);
        }
        Ok(Self {
            threshold,
            secret_commitment,
        })
    }

    pub fn commitment_hex(&self) -> String {
        let mut s = String::with_capacity(64);
        for b in self.secret_commitment {
            use std::fmt::Write;
            let _ = write!(&mut s, "{b:02x}");
        }
        s
    }

    /// Provisions a live threshold gate using OS CSPRNG (`BCryptGenRandom` / `/dev/urandom`).
    pub fn provision_os_csprng(
        threshold: usize,
        total_custodians: usize,
    ) -> Result<(Self, Vec<CustodianShare>), GateError> {
        if threshold < 2 || total_custodians < threshold {
            return Err(GateError::InvalidThreshold);
        }
        let mut raw = vec![0u8; threshold * 8];
        hardware::read_os_entropy(&mut raw).map_err(GateError::EntropyError)?;

        let mut coeffs = Vec::with_capacity(threshold);
        let secret_u64 = u64::from_le_bytes(raw[0..8].try_into().expect("8 bytes"));
        let secret = (secret_u64 as u128) % FIELD_PRIME;
        coeffs.push(secret);
        for i in 1..threshold {
            let chunk: [u8; 8] = raw[i * 8..(i + 1) * 8].try_into().expect("8 bytes");
            let c = (u64::from_le_bytes(chunk) as u128 % (FIELD_PRIME - 1)) + 1;
            coeffs.push(c);
        }

        let mut shares = Vec::with_capacity(total_custodians);
        for x in 1..=(total_custodians as u64) {
            let y = eval_poly(&coeffs, x as u128);
            shares.push(CustodianShare {
                custodian_id: x,
                value: y as u64,
            });
        }

        Ok((
            Self {
                threshold,
                secret_commitment: commit_secret(secret),
            },
            shares,
        ))
    }

    /// Deterministic provisioning strictly for reproducible unit tests and offline benchmarks.
    pub fn provision(
        secret: u64,
        threshold: usize,
        total_custodians: usize,
        seed: u64,
    ) -> Result<(Self, Vec<CustodianShare>), GateError> {
        if threshold < 2 || total_custodians < threshold {
            return Err(GateError::InvalidThreshold);
        }
        if (secret as u128) >= FIELD_PRIME {
            return Err(GateError::SecretOutOfField);
        }

        let mut rng = SplitMix64::new(seed);
        let mut coeffs = Vec::with_capacity(threshold);
        coeffs.push(secret as u128);
        for _ in 1..threshold {
            let c = (rng.next_u64() as u128 % (FIELD_PRIME - 1)) + 1;
            coeffs.push(c);
        }

        let mut shares = Vec::with_capacity(total_custodians);
        for x in 1..=(total_custodians as u64) {
            let y = eval_poly(&coeffs, x as u128);
            shares.push(CustodianShare {
                custodian_id: x,
                value: y as u64,
            });
        }

        Ok((
            Self {
                threshold,
                secret_commitment: commit_secret(secret as u128),
            },
            shares,
        ))
    }

    /// Verifies ALL provided shares: checks uniqueness, reconstructs the secret from
    /// the first `threshold` shares against the SHA-256 commitment, and confirms any
    /// additional shares lie on the exact same polynomial.
    pub fn verify_quorum(&self, shares: &[CustodianShare]) -> Result<(), GateError> {
        if shares.len() < self.threshold {
            return Err(GateError::InsufficientShares {
                provided: shares.len(),
                required: self.threshold,
            });
        }

        let mut seen = HashSet::with_capacity(shares.len());
        for s in shares {
            if s.custodian_id == 0
                || (s.custodian_id as u128) >= FIELD_PRIME
                || (s.value as u128) >= FIELD_PRIME
                || !seen.insert(s.custodian_id)
            {
                return Err(GateError::DuplicateOrZeroCustodian);
            }
        }

        let quorum = &shares[..self.threshold];
        let recovered = lagrange_interpolate_at(quorum, 0);
        if commit_secret(recovered) != self.secret_commitment {
            return Err(GateError::ConsensusVerificationFailed);
        }

        // Verify any extra shares also lie on the exact same degree-(threshold-1) polynomial.
        for extra in &shares[self.threshold..] {
            let expected = lagrange_interpolate_at(quorum, extra.custodian_id as u128);
            if expected != extra.value as u128 {
                return Err(GateError::InconsistentExtraShare {
                    custodian_id: extra.custodian_id,
                });
            }
        }

        Ok(())
    }

    pub fn authorize_and_transmit(
        &self,
        shares: &[CustodianShare],
        case_file: Option<&Iaa2026CaseFile>,
        channel: &mut dyn TransportChannel,
        bits: &[bool],
    ) -> Result<TransmissionReceipt, GateError> {
        if let Some(case) = case_file {
            case.authorize_reply_check()
                .map_err(GateError::GovernanceBlocked)?;
        }
        self.verify_quorum(shares)?;
        channel.transmit(bits).map_err(GateError::TransportError)
    }
}

pub fn sha256_commitment_for_display(secret: u64) -> String {
    let mut preimage = Vec::with_capacity(32);
    preimage.extend_from_slice(b"XENOLINK-DFG-V2:");
    preimage.extend_from_slice(&secret.to_be_bytes());
    sha256_hex(&preimage)
}

fn mod_add(a: u128, b: u128) -> u128 {
    ((a % FIELD_PRIME) + (b % FIELD_PRIME)) % FIELD_PRIME
}

fn mod_sub(a: u128, b: u128) -> u128 {
    ((a % FIELD_PRIME) + FIELD_PRIME - (b % FIELD_PRIME)) % FIELD_PRIME
}

fn mod_mul(a: u128, b: u128) -> u128 {
    ((a % FIELD_PRIME) * (b % FIELD_PRIME)) % FIELD_PRIME
}

fn mod_pow(mut base: u128, mut exp: u128) -> u128 {
    let mut result = 1u128;
    base %= FIELD_PRIME;
    while exp > 0 {
        if exp & 1 == 1 {
            result = mod_mul(result, base);
        }
        base = mod_mul(base, base);
        exp >>= 1;
    }
    result
}

fn mod_inv(a: u128) -> u128 {
    mod_pow(a, FIELD_PRIME - 2)
}

fn eval_poly(coeffs: &[u128], x: u128) -> u128 {
    let mut acc = 0u128;
    for &c in coeffs.iter().rev() {
        acc = mod_add(mod_mul(acc, x), c);
    }
    acc
}

fn lagrange_interpolate_at(shares: &[CustodianShare], target_x: u128) -> u128 {
    let mut val = 0u128;
    for (j, sj) in shares.iter().enumerate() {
        let xj = sj.custodian_id as u128;
        let yj = sj.value as u128;
        let mut num = 1u128;
        let mut den = 1u128;
        for (m, sm) in shares.iter().enumerate() {
            if m == j {
                continue;
            }
            let xm = sm.custodian_id as u128;
            num = mod_mul(num, mod_sub(target_x, xm));
            den = mod_mul(den, mod_sub(xj, xm));
        }
        let basis = mod_mul(num, mod_inv(den));
        val = mod_add(val, mod_mul(yj, basis));
    }
    val
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_valid_ski_identity_expression() {
        let expr = SkiTerm::app(
            SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
            SkiTerm::I,
        );
        let vm = AegisVm::new(SandboxPolicy::default());
        let report = vm.execute(expr).unwrap();
        assert_eq!(report.result, SkiTerm::I);
        assert_eq!(report.steps_taken, 2);
    }

    #[test]
    fn contains_non_terminating_omega_bomb() {
        let sii = SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::I), SkiTerm::I);
        let omega = SkiTerm::app(sii.clone(), sii);
        let vm = AegisVm::new(SandboxPolicy {
            max_steps: 50,
            max_ast_nodes: 256,
            max_decode_depth: 32,
            max_wall_ms: 500,
        });
        assert!(vm.execute(omega).is_err());
    }

    #[test]
    fn decodes_and_executes_contact_packet_payload() {
        let glyph = ["010", "111", "101", "111", "010"];
        let prog = SkiTerm::app(
            SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
            SkiTerm::I,
        );
        let pkt = RosettaCompiler::pack(&glyph, Some(prog), None).unwrap();
        let vm = AegisVm::new(SandboxPolicy::default());
        let rep = vm.execute_payload_bits(&pkt.serialize_bits()).unwrap();
        assert!(rep.decoded_from_packet);
        assert_eq!(rep.result, SkiTerm::I);
    }

    #[test]
    fn shamir_gate_requires_valid_quorum_and_rejects_forged_extra_share() {
        let secret = 0x0DEC_AF00_C0FF_EE42 & ((1u64 << 60) - 1);
        let (gate, shares) = DarkForestGate::provision(secret, 3, 5, 42).unwrap();

        assert!(matches!(
            gate.verify_quorum(&shares[0..2]),
            Err(GateError::InsufficientShares {
                provided: 2,
                required: 3
            })
        ));
        assert!(gate.verify_quorum(&[shares[0], shares[2], shares[4]]).is_ok());

        let mut forged = shares[4];
        forged.value ^= 1;
        assert!(matches!(
            gate.verify_quorum(&[shares[0], shares[2], forged]),
            Err(GateError::ConsensusVerificationFailed)
        ));
        assert!(matches!(
            gate.verify_quorum(&[shares[0], shares[1], shares[2], forged]),
            Err(GateError::InconsistentExtraShare { custodian_id: 5 })
        ));
    }

    #[test]
    fn shamir_os_csprng_provision_roundtrips() {
        let (gate, shares) = DarkForestGate::provision_os_csprng(3, 5).unwrap();
        assert!(gate.verify_quorum(&[shares[1], shares[3], shares[4]]).is_ok());
    }
}
