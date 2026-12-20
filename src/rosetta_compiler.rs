use std::error::Error;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompilerError {
    EmptyGrid,
    UnevenRows,
    NonPrimeDimensions(usize, usize),
    GridTooLarge(usize),
    InvalidBitChar(char),
    InvalidPreamble,
    UnexpectedEof,
    MaxDepthExceeded,
    NonSemiprimePayload(usize),
    InvalidHandshakeTransition,
}

impl fmt::Display for CompilerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyGrid => write!(f, "grid cannot be empty"),
            Self::UnevenRows => write!(f, "all grid rows must have identical width"),
            Self::NonPrimeDimensions(h, w) => {
                write!(f, "grid dimensions ({}x{}) must both be prime", h, w)
            }
            Self::GridTooLarge(len) => write!(f, "grid bit length {} exceeds u16::MAX", len),
            Self::InvalidBitChar(c) => write!(f, "invalid bit character '{}'", c),
            Self::InvalidPreamble => write!(f, "missing or invalid prime preamble / sync marker"),
            Self::UnexpectedEof => write!(f, "unexpected end of bitstream"),
            Self::MaxDepthExceeded => write!(f, "SKI AST nesting depth exceeded safety cap"),
            Self::NonSemiprimePayload(n) => {
                write!(f, "payload length {} cannot be factored into two primes", n)
            }
            Self::InvalidHandshakeTransition => {
                write!(f, "SETV probe handshake stages must advance in order")
            }
        }
    }
}

impl Error for CompilerError {}

#[derive(Debug, Clone, PartialEq)]
pub struct BitgHeader {
    pub hydrogen_spin_flip_cycles: u64,
    pub galactic_lon_deg: f64,
    pub galactic_lat_deg: f64,
}

impl Default for BitgHeader {
    fn default() -> Self {
        Self {
            hydrogen_spin_flip_cycles: 1_420_405_751,
            galactic_lon_deg: 0.0,
            galactic_lat_deg: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetvHandshakeStage {
    Idle,
    Presence,
    Recognition,
    Position,
    Mimicry,
    Orientation,
    Intention,
}

#[derive(Debug, Clone)]
pub struct SetvProbeSession {
    pub probe_id: String,
    pub stage: SetvHandshakeStage,
    pub observed_echo_ratio: f64,
}

impl SetvProbeSession {
    pub fn new(probe_id: impl Into<String>) -> Self {
        Self {
            probe_id: probe_id.into(),
            stage: SetvHandshakeStage::Idle,
            observed_echo_ratio: 0.0,
        }
    }

    pub fn advance(&mut self, next: SetvHandshakeStage) -> Result<(), CompilerError> {
        let valid = matches!(
            (self.stage, next),
            (SetvHandshakeStage::Idle, SetvHandshakeStage::Presence)
                | (SetvHandshakeStage::Presence, SetvHandshakeStage::Recognition)
                | (SetvHandshakeStage::Recognition, SetvHandshakeStage::Position)
                | (SetvHandshakeStage::Position, SetvHandshakeStage::Mimicry)
                | (SetvHandshakeStage::Mimicry, SetvHandshakeStage::Orientation)
                | (SetvHandshakeStage::Orientation, SetvHandshakeStage::Intention)
        );
        if !valid {
            return Err(CompilerError::InvalidHandshakeTransition);
        }
        self.stage = next;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkiTerm {
    S,
    K,
    I,
    App(Box<SkiTerm>, Box<SkiTerm>),
}

impl SkiTerm {
    pub fn app(lhs: SkiTerm, rhs: SkiTerm) -> Self {
        Self::App(Box::new(lhs), Box::new(rhs))
    }

    pub fn node_count(&self) -> usize {
        match self {
            Self::S | Self::K | Self::I => 1,
            Self::App(l, r) => 1 + l.node_count() + r.node_count(),
        }
    }

    pub fn encode_bits(&self, out: &mut Vec<bool>) {
        match self {
            Self::I => out.extend_from_slice(&[false, false]),
            Self::K => out.extend_from_slice(&[false, true]),
            Self::S => out.extend_from_slice(&[true, false]),
            Self::App(l, r) => {
                out.extend_from_slice(&[true, true]);
                l.encode_bits(out);
                r.encode_bits(out);
            }
        }
    }

    pub fn decode_bits(bits: &[bool], max_depth: usize) -> Result<(Self, usize), CompilerError> {
        Self::decode_rec(bits, 0, 0, max_depth)
    }

    fn decode_rec(
        bits: &[bool],
        pos: usize,
        depth: usize,
        max_depth: usize,
    ) -> Result<(Self, usize), CompilerError> {
        if depth > max_depth {
            return Err(CompilerError::MaxDepthExceeded);
        }
        if pos + 2 > bits.len() {
            return Err(CompilerError::UnexpectedEof);
        }
        match (bits[pos], bits[pos + 1]) {
            (false, false) => Ok((Self::I, pos + 2)),
            (false, true) => Ok((Self::K, pos + 2)),
            (true, false) => Ok((Self::S, pos + 2)),
            (true, true) => {
                let (lhs, next_pos) = Self::decode_rec(bits, pos + 2, depth + 1, max_depth)?;
                let (rhs, end_pos) = Self::decode_rec(bits, next_pos, depth + 1, max_depth)?;
                Ok((Self::app(lhs, rhs), end_pos))
            }
        }
    }
}

impl fmt::Display for SkiTerm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::S => write!(f, "S"),
            Self::K => write!(f, "K"),
            Self::I => write!(f, "I"),
            Self::App(l, r) => write!(f, "({} {})", l, r),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContactPacket {
    pub preamble_primes: Vec<usize>,
    pub bitg_header: Option<BitgHeader>,
    pub dimensions: (usize, usize),
    pub grid_bits: Vec<bool>,
    pub ski_payload: Option<SkiTerm>,
}

impl ContactPacket {
    pub fn serialize_bits(&self) -> Vec<bool> {
        let mut out = Vec::new();

        for (idx, &p) in self.preamble_primes.iter().enumerate() {
            if idx > 0 {
                out.push(false);
            }
            out.extend(std::iter::repeat_n(true, p));
        }

        out.extend_from_slice(&[false, false, false, false, false, false, true]);

        match &self.bitg_header {
            Some(hdr) => {
                out.push(true);
                for shift in (0..64).rev() {
                    out.push(((hdr.hydrogen_spin_flip_cycles >> shift) & 1) == 1);
                }
            }
            None => out.push(false),
        }

        let len_u16 = self.grid_bits.len() as u16;
        for shift in (0..16).rev() {
            out.push(((len_u16 >> shift) & 1) == 1);
        }

        out.extend_from_slice(&self.grid_bits);

        match &self.ski_payload {
            Some(term) => {
                out.push(true);
                term.encode_bits(&mut out);
            }
            None => out.push(false),
        }

        out
    }

    pub fn render_grid(&self) -> String {
        let (rows, cols) = self.dimensions;
        let mut out = String::new();
        for r in 0..rows {
            for c in 0..cols {
                let bit = self.grid_bits[r * cols + c];
                out.push(if bit { '#' } else { '.' });
            }
            if r + 1 < rows {
                out.push('\n');
            }
        }
        out
    }
}

pub struct RosettaCompiler;

impl RosettaCompiler {
    pub fn is_prime(n: usize) -> bool {
        if n < 2 {
            return false;
        }
        if n == 2 || n == 3 {
            return true;
        }
        if n.is_multiple_of(2) || n.is_multiple_of(3) {
            return false;
        }
        let mut i = 5;
        while i * i <= n {
            if n.is_multiple_of(i) || n.is_multiple_of(i + 2) {
                return false;
            }
            i += 6;
        }
        true
    }

    pub fn factor_semiprime(n: usize) -> Option<(usize, usize)> {
        let mut d = 2;
        while d * d <= n {
            if n.is_multiple_of(d) {
                let other = n / d;
                if Self::is_prime(d) && Self::is_prime(other) {
                    return Some((d, other));
                }
                return None;
            }
            d += 1;
        }
        None
    }

    pub fn pack(
        rows: &[&str],
        ski_payload: Option<SkiTerm>,
        bitg_header: Option<BitgHeader>,
    ) -> Result<ContactPacket, CompilerError> {
        if rows.is_empty() || rows[0].is_empty() {
            return Err(CompilerError::EmptyGrid);
        }
        let height = rows.len();
        let width = rows[0].len();
        if rows.iter().any(|r| r.len() != width) {
            return Err(CompilerError::UnevenRows);
        }
        if !Self::is_prime(height) || !Self::is_prime(width) {
            return Err(CompilerError::NonPrimeDimensions(height, width));
        }

        let mut grid_bits = Vec::with_capacity(height * width);
        for row in rows {
            for ch in row.chars() {
                match ch {
                    '0' | '.' => grid_bits.push(false),
                    '1' | '#' => grid_bits.push(true),
                    other => return Err(CompilerError::InvalidBitChar(other)),
                }
            }
        }

        if grid_bits.len() > u16::MAX as usize {
            return Err(CompilerError::GridTooLarge(grid_bits.len()));
        }

        Ok(ContactPacket {
            preamble_primes: vec![2, 3, 5, 7, 11],
            bitg_header,
            dimensions: (height, width),
            grid_bits,
            ski_payload,
        })
    }

    pub fn decode(bits: &[bool], max_ski_depth: usize) -> Result<ContactPacket, CompilerError> {
        let mut pos = 0;
        let mut primes = Vec::new();

        loop {
            let start = pos;
            while pos < bits.len() && bits[pos] {
                pos += 1;
            }
            let run_len = pos - start;
            if run_len == 0 || !Self::is_prime(run_len) {
                return Err(CompilerError::InvalidPreamble);
            }
            primes.push(run_len);

            if pos + 7 <= bits.len()
                && bits[pos..pos + 6].iter().all(|&b| !b)
                && bits[pos + 6]
            {
                pos += 7;
                break;
            }

            if pos < bits.len() && !bits[pos] {
                pos += 1;
            } else {
                return Err(CompilerError::InvalidPreamble);
            }
        }

        if pos >= bits.len() {
            return Err(CompilerError::UnexpectedEof);
        }
        let has_bitg = bits[pos];
        pos += 1;

        let bitg_header = if has_bitg {
            if pos + 64 > bits.len() {
                return Err(CompilerError::UnexpectedEof);
            }
            let mut cycles = 0u64;
            for _ in 0..64 {
                cycles = (cycles << 1) | u64::from(bits[pos]);
                pos += 1;
            }
            Some(BitgHeader {
                hydrogen_spin_flip_cycles: cycles,
                galactic_lon_deg: 0.0,
                galactic_lat_deg: 0.0,
            })
        } else {
            None
        };

        if pos + 16 > bits.len() {
            return Err(CompilerError::UnexpectedEof);
        }

        let mut grid_len: usize = 0;
        for _ in 0..16 {
            grid_len = (grid_len << 1) | usize::from(bits[pos]);
            pos += 1;
        }

        if pos + grid_len + 1 > bits.len() {
            return Err(CompilerError::UnexpectedEof);
        }

        let dimensions = Self::factor_semiprime(grid_len)
            .ok_or(CompilerError::NonSemiprimePayload(grid_len))?;
        let grid_bits = bits[pos..pos + grid_len].to_vec();
        pos += grid_len;

        let has_ski = bits[pos];
        pos += 1;

        let ski_payload = if has_ski {
            let (term, _consumed) = SkiTerm::decode_bits(&bits[pos..], max_ski_depth)?;
            Some(term)
        } else {
            None
        };

        Ok(ContactPacket {
            preamble_primes: primes,
            bitg_header,
            dimensions,
            grid_bits,
            ski_payload,
        })
    }

    pub fn bits_to_bytes(bits: &[bool]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(bits.len().div_ceil(8));
        for chunk in bits.chunks(8) {
            let mut b = 0u8;
            for (i, &bit) in chunk.iter().enumerate() {
                if bit {
                    b |= 1 << (7 - i);
                }
            }
            bytes.push(b);
        }
        bytes
    }

    pub fn bytes_to_bits(bytes: &[u8]) -> Vec<bool> {
        let mut bits = Vec::with_capacity(bytes.len() * 8);
        for &b in bytes {
            for shift in (0..8).rev() {
                bits.push(((b >> shift) & 1) == 1);
            }
        }
        bits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_packet_with_bitg_and_ski() {
        let glyph = ["010", "111", "101", "111", "010"];
        let prog = SkiTerm::app(
            SkiTerm::app(SkiTerm::app(SkiTerm::S, SkiTerm::K), SkiTerm::K),
            SkiTerm::I,
        );
        let hdr = BitgHeader {
            hydrogen_spin_flip_cycles: 9_876_543_210,
            galactic_lon_deg: 14.5,
            galactic_lat_deg: -2.1,
        };
        let pkt = RosettaCompiler::pack(&glyph, Some(prog.clone()), Some(hdr)).unwrap();
        let raw = pkt.serialize_bits();
        let decoded = RosettaCompiler::decode(&raw, 16).unwrap();

        assert_eq!(decoded.preamble_primes, vec![2, 3, 5, 7, 11]);
        assert_eq!(decoded.dimensions, (3, 5));
        assert_eq!(
            decoded.bitg_header.unwrap().hydrogen_spin_flip_cycles,
            9_876_543_210
        );
        assert_eq!(decoded.ski_payload, Some(prog));
    }

    #[test]
    fn enforces_ordered_setv_probe_handshake() {
        let mut session = SetvProbeSession::new("SETV-PROBE-01");
        assert!(session.advance(SetvHandshakeStage::Intention).is_err());
        assert!(session.advance(SetvHandshakeStage::Presence).is_ok());
        assert!(session.advance(SetvHandshakeStage::Recognition).is_ok());
    }

    #[test]
    fn defends_against_deep_ski_nesting() {
        let malicious = vec![true; 200];
        assert_eq!(
            SkiTerm::decode_bits(&malicious, 16),
            Err(CompilerError::MaxDepthExceeded)
        );
    }
}
