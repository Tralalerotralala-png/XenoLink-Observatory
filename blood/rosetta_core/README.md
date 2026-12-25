# rosetta_core — Blood rewrite evaluation (XenoLink-Observatory)

Blood v0.0.23 pass over v0.6.3 (public release line; latest release asset v0.6.4). The engine stays
Rust (std-only, `cargo test` 32 unit + 4 isolation tests pass, clippy clean, release build OK);
only pure Rosetta/SKI helpers were rewritten.

## Rewritten in Blood

`src/rosetta_compiler.rs` (identical to the v0.6.0 source apart from line endings):

| Rust | Blood (`blood/rosetta_core`, namespace `rosetta_compiler`) |
|---|---|
| `RosettaCompiler::is_prime` | `is_prime(n)` |
| `RosettaCompiler::factor_semiprime` | `factor_semiprime(n) -> Option<(u64, u64)>` |
| `SkiTerm::encode_bits` / `decode_bits` | `encode_ops` / `decode_ops` (prefix ops: App=11 then left, right; same depth cap) |
| `RosettaCompiler::bits_to_bytes` / `bytes_to_bits` | `bits_to_bytes` / `bytes_to_bits` |
| `SetvHandshakeStage` + `SetvProbeSession::advance` order | `Stage` + `next_stage` / `can_advance` |
| — | `main` CLI: `prime`, `factor`, `stage`, `ski`, `pack` |

8 Blood tests cover primality, semiprime factoring, the `((S K) K) I` round-trip (14 bits), the
deep-nesting cap (200 `1` bits at max depth 16 rejected), truncated streams, byte/bit packing,
and the ordered SETV handshake.

```sh
blood check
blood lint
blood test --engine vm
blood build --release --emit ir -o ir-out
```

## Not worth rewriting in Blood

- **Aegis sandbox, TCP/optical protocol, SHA-256 Shamir quorum, hardware drivers** — OS APIs
  (Job Objects / setrlimit / unshare), networking, and 19 tests depend on Rust + the platform.
- **DSP, HDF5 (Python), CSV parsers, CLI** — I/O, float log/trig, and ~2,500 lines of tested Rust.
- **Python desktop GUI (`src/gui.py`, `src/live.py`, `src/windows.py`, `src/voyager.py`)** —
  Tk/Pillow code; `tests/desktop.py` needs Pillow, psutil and a built release binary.
- **v0.6.0 → v0.6.3 delta** (SUVI 171 Å fallback, Kp/SDO stale handling, Geoscape/Sun Watch
  unification) — those changed `src/main.rs`/`src/gui.py`, not `rosetta_compiler.rs`.

## Verification (2026-12-25, node G, Blood v0.0.23)

- `blood check` → `ok: check`
- `blood lint` → `ok: 0 lint findings`
- `blood test --engine vm` → `8 passed, 0 failed`
- `blood build --release --emit ir -o ir-out` → `emit-ir: 34 shards`
- `blood build --release` → native link fails on this machine (missing `msvcrt.lib`, `vcruntime.lib`, `legacy_stdio_definitions.lib`; VS 18 has LLVM but no MSVC C++ toolset libraries).
