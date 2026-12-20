use crate::medium_hal::{HalError, TransmissionReceipt, TransportChannel};
use crate::protocol_v2::{GovernanceError, Iaa2026CaseFile};
use crate::rosetta_compiler::{CompilerError, SkiTerm};
use crate::SplitMix64;
use std::collections::HashSet;
use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, Copy)]
pub struct SandboxPolicy {
    pub max_steps: usize,
    pub max_ast_nodes: usize,
    pub max_decode_depth: usize,
}

impl Default for SandboxPolicy {
    fn default() -> Self {
        Self {
            max_steps: 1_000,
            max_ast_nodes: 2_048,
            max_decode_depth: 64,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    FuelExhausted { steps: usize },
    MemoryLimitExceeded { nodes: usize, limit: usize },
    DecodeFailed(CompilerError),
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FuelExhausted { steps } => {
                write!(f, "execution terminated: fuel exhausted after {} steps", steps)
            }
            Self::MemoryLimitExceeded { nodes, limit } => write!(
                f,
                "execution terminated: AST expanded to {} nodes (limit: {})",
                nodes, limit
            ),
            Self::DecodeFailed(e) => write!(f, "payload decode rejected: {}", e),
        }
    }
}

impl Error for SandboxError {}

#[derive(Debug, Clone)]
pub struct ExecutionReport {
    pub result: SkiTerm,
    pub steps_taken: usize,
    pub peak_nodes: usize,
}

pub struct AegisVm {
    policy: SandboxPolicy,
}

impl AegisVm {
    pub fn new(policy: SandboxPolicy) -> Self {
        Self { policy }
    }

    pub fn execute_bits(&self, bits: &[bool]) -> Result<ExecutionReport, SandboxError> {
        let (term, _) = SkiTerm::decode_bits(bits, self.policy.max_decode_depth)
            .map_err(SandboxError::DecodeFailed)?;
        self.execute(term)
    }

    pub fn execute(&self, mut current: SkiTerm) -> Result<ExecutionReport, SandboxError> {
        let mut steps = 0usize;
        let mut peak_nodes = current.node_count();

        if peak_nodes > self.policy.max_ast_nodes {
            return Err(SandboxError::MemoryLimitExceeded {
                nodes: peak_nodes,
                limit: self.policy.max_ast_nodes,
            });
        }

        loop {
            let (next, changed) = Self::reduce_one(current);
            if !changed {
                return Ok(ExecutionReport {
                    result: next,
                    steps_taken: steps,
                    peak_nodes,
                });
            }

            steps += 1;
            let nodes = next.node_count();
            if nodes > peak_nodes {
                peak_nodes = nodes;
            }
            if nodes > self.policy.max_ast_nodes {
                return Err(SandboxError::MemoryLimitExceeded {
                    nodes,
                    limit: self.policy.max_ast_nodes,
                });
            }
            if steps >= self.policy.max_steps {
                return Err(SandboxError::FuelExhausted { steps });
            }

            current = next;
        }
    }

    fn reduce_one(term: SkiTerm) -> (SkiTerm, bool) {
        match term {
            SkiTerm::App(lhs, rhs) => {
                if matches!(*lhs, SkiTerm::I) {
                    return (*rhs, true);
                }
                if let SkiTerm::App(ll, lr) = *lhs {
                    if matches!(*ll, SkiTerm::K) {
                        return (*lr, true);
                    }
                    if let SkiTerm::App(lll, llr) = *ll {
                        if matches!(*lll, SkiTerm::S) {
                            let x = *llr;
                            let y = *lr;
                            let z = *rhs;
                            let reduced = SkiTerm::app(
                                SkiTerm::app(x, z.clone()),
                                SkiTerm::app(y, z),
                            );
                            return (reduced, true);
                        }
                        let rebuilt_ll = SkiTerm::App(lll, llr);
                        let rebuilt_lhs = SkiTerm::App(Box::new(rebuilt_ll), lr);
                        return Self::reduce_children(rebuilt_lhs, *rhs);
                    }
                    let rebuilt_lhs = SkiTerm::App(ll, lr);
                    return Self::reduce_children(rebuilt_lhs, *rhs);
                }
                Self::reduce_children(*lhs, *rhs)
            }
            leaf => (leaf, false),
        }
    }

    fn reduce_children(lhs: SkiTerm, rhs: SkiTerm) -> (SkiTerm, bool) {
        let (new_lhs, changed_l) = Self::reduce_one(lhs);
        if changed_l {
            return (SkiTerm::app(new_lhs, rhs), true);
        }
        let (new_rhs, changed_r) = Self::reduce_one(rhs);
        (SkiTerm::app(new_lhs, new_rhs), changed_r)
    }
}

const FIELD_PRIME: u128 = (1u128 << 61) - 1;
const COMMITMENT_BASE: u128 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustodianShare {
    pub custodian_id: u64,
    pub value: u64,
}

#[derive(Debug, Clone)]
pub enum GateError {
    InvalidThreshold,
    SecretOutOfField,
    InsufficientShares { provided: usize, required: usize },
    DuplicateOrZeroCustodian,
    ConsensusVerificationFailed,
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
                "transmit blocked: {} custodian shares provided, {} required",
                provided, required
            ),
            Self::DuplicateOrZeroCustodian => {
                write!(f, "custodian IDs must be unique and non-zero")
            }
            Self::ConsensusVerificationFailed => {
                write!(f, "transmit blocked: reconstructed key failed commitment check")
            }
            Self::GovernanceBlocked(g) => write!(f, "IAA 2026 governance blocked TX: {:?}", g),
            Self::TransportError(e) => write!(f, "transport error: {}", e),
        }
    }
}

impl Error for GateError {}

pub struct DarkForestGate {
    threshold: usize,
    secret_commitment: u128,
}

impl DarkForestGate {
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

        let commitment = mod_pow(COMMITMENT_BASE, secret as u128);
        Ok((
            Self {
                threshold,
                secret_commitment: commitment,
            },
            shares,
        ))
    }

    pub fn verify_quorum(&self, shares: &[CustodianShare]) -> Result<(), GateError> {
        if shares.len() < self.threshold {
            return Err(GateError::InsufficientShares {
                provided: shares.len(),
                required: self.threshold,
            });
        }

        let quorum = &shares[..self.threshold];
        let mut seen = HashSet::with_capacity(quorum.len());
        for s in quorum {
            if s.custodian_id == 0
                || (s.custodian_id as u128) >= FIELD_PRIME
                || !seen.insert(s.custodian_id)
            {
                return Err(GateError::DuplicateOrZeroCustodian);
            }
        }

        let recovered = lagrange_interpolate_zero(quorum);
        if mod_pow(COMMITMENT_BASE, recovered) == self.secret_commitment {
            Ok(())
        } else {
            Err(GateError::ConsensusVerificationFailed)
        }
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

fn lagrange_interpolate_zero(shares: &[CustodianShare]) -> u128 {
    let mut secret = 0u128;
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
            num = mod_mul(num, mod_sub(0, xm));
            den = mod_mul(den, mod_sub(xj, xm));
        }
        let basis = mod_mul(num, mod_inv(den));
        secret = mod_add(secret, mod_mul(yj, basis));
    }
    secret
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
        });
        assert!(vm.execute(omega).is_err());
    }

    #[test]
    fn shamir_gate_requires_valid_quorum() {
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
    }
}
