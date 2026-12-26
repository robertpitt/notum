//! Standard padded Base64 for Notum assets.
#![forbid(unsafe_code)]

use std::{fmt, str};

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// Each 12-bit group produces two ASCII characters in one lookup.
static PAIRS: [[u8; 2]; 4096] = {
    let mut pairs = [[0; 2]; 4096];
    let mut i = 0;
    while i < pairs.len() {
        pairs[i] = [ALPHABET[i >> 6], ALPHABET[i & 63]];
        i += 1;
    }
    pairs
};

fn write(bytes: &[u8], out: &mut [u8]) {
    let (triples, extra) = bytes.as_chunks::<3>();
    for (&[a, b, c], dst) in triples.iter().zip(out.as_chunks_mut::<4>().0) {
        let hi = ((a as usize) << 4) | (b >> 4) as usize;
        let lo = (((b & 15) as usize) << 8) | c as usize;
        let [w, x] = PAIRS[hi];
        let [y, z] = PAIRS[lo];
        *dst = [w, x, y, z];
    }
    if let [a, rest @ ..] = extra {
        let b = rest.first().copied().unwrap_or(0);
        let dst = &mut out[triples.len() * 4..];
        dst[..2].copy_from_slice(&PAIRS[((*a as usize) << 4) | (b >> 4) as usize]);
        dst[2] = if rest.is_empty() {
            b'='
        } else {
            ALPHABET[((b & 15) << 2) as usize]
        };
        dst[3] = b'=';
    }
}

/// Encode bytes using the standard alphabet and canonical padding.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = vec![0; bytes.len().div_ceil(3) * 4];
    write(bytes, &mut out);
    String::from_utf8(out).expect("Base64 is ASCII")
}

/// Append to an existing string without allocating a temporary encoded string.
pub fn encode_into(bytes: &[u8], out: &mut String) {
    out.reserve(bytes.len().div_ceil(3) * 4);
    let mut scratch = [0; 4096];
    for chunk in bytes.chunks(3072) {
        let part = &mut scratch[..chunk.len().div_ceil(3) * 4];
        write(chunk, part);
        out.push_str(str::from_utf8(part).expect("Base64 is ASCII"));
    }
}

/// Offsets and lengths count bytes of the encoded input.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum DecodeError {
    InvalidByte(usize, u8),
    InvalidLength(usize),
    InvalidPadding,
    InvalidLastSymbol {
        offset: usize,
        symbol: u8,
        symbol_value: u8,
    },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidByte(i, b) => write!(f, "Invalid symbol {b}, offset {i}."),
            Self::InvalidLength(n) => write!(f, "Invalid input length: {n}"),
            Self::InvalidPadding => f.write_str("Invalid padding"),
            Self::InvalidLastSymbol {
                offset,
                symbol,
                symbol_value,
            } => write!(
                f,
                "Invalid last symbol {symbol:#4x} ('{}') at offset {offset}, decoded as {symbol_value:#010b}.",
                symbol as char
            ),
        }
    }
}

impl fmt::Debug for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl std::error::Error for DecodeError {}

// Four six-bit values make a 24-bit group. Pre-position valid values
// and reserve the top bit as an invalid byte flag.
const BAD: u32 = 1 << 31;
const fn table(shift: usize) -> [u32; 256] {
    let mut t = [BAD; 256];
    let mut i = 0;
    while i < 64 {
        t[ALPHABET[i] as usize] = (i as u32) << shift;
        i += 1;
    }
    t
}
static DECODE: [[u32; 256]; 4] = [table(18), table(12), table(6), table(0)];

#[inline]
fn quad([a, b, c, d]: [u8; 4]) -> u32 {
    DECODE[0][a as usize] | DECODE[1][b as usize] | DECODE[2][c as usize] | DECODE[3][d as usize]
}

#[cold]
fn invalid(bytes: &[u8]) -> DecodeError {
    let i = bytes
        .iter()
        .position(|&b| DECODE[3][b as usize] == BAD)
        .unwrap();
    DecodeError::InvalidByte(i, bytes[i])
}

// Keep the count static for full blocks so the compiler can unroll
// independent lookups. The remainder uses exactly the same validation.
#[inline]
fn decode_quads(src: &[u8], dst: &mut [u8]) -> u32 {
    let mut flags = 0;
    for (&symbols, bytes) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<3>().0)
    {
        let packed = quad(symbols);
        flags |= packed;
        bytes.copy_from_slice(&packed.to_be_bytes()[1..]);
    }
    flags
}

/// Decode a padded Base64 string. Reject whitespace, alternate alphabets,
/// misplaced or missing padding and nonzero unused bits.
pub fn decode(text: &str) -> Result<Vec<u8>, DecodeError> {
    let bytes = text.as_bytes();
    let Some(&last) = bytes.last() else {
        return Ok(Vec::new());
    };
    // Preserve the diagnostic for a stray trailing byte (often a newline).
    if bytes.len() % 4 == 1 && last != b'=' && DECODE[3][last as usize] == BAD {
        return Err(DecodeError::InvalidByte(bytes.len() - 1, last));
    }
    let start = (bytes.len() - 1) / 4 * 4;
    let (body, tail) = bytes.split_at(start);
    let mut out = vec![0; (start / 4 + 1) * 3];
    let (blocks, rest) = body.as_chunks::<32>();
    let mut flags = 0;
    for (src, dst) in blocks.iter().zip(out.as_chunks_mut::<24>().0) {
        flags |= decode_quads(src, dst);
    }
    flags |= decode_quads(rest, &mut out[24 * blocks.len()..]);
    if flags & BAD != 0 {
        return Err(invalid(body));
    }
    let mut n = tail.len();
    while n > 2 && tail[n - 1] == b'=' {
        n -= 1;
    }
    let mut symbols = [b'A'; 4];
    symbols[..n].copy_from_slice(&tail[..n]);
    let packed = quad(symbols);
    if packed & BAD != 0 {
        return Err(invalid(bytes));
    }
    if n == 1 {
        return Err(DecodeError::InvalidLength(bytes.len()));
    }
    if tail.len() != 4 {
        return Err(DecodeError::InvalidPadding);
    }
    let used = n - 1;
    if packed & (0xffffff >> (8 * used)) != 0 {
        let symbol = tail[n - 1];
        return Err(DecodeError::InvalidLastSymbol {
            offset: start + n - 1,
            symbol,
            symbol_value: DECODE[3][symbol as usize] as u8,
        });
    }
    let end = start / 4 * 3;
    out[end..].copy_from_slice(&packed.to_be_bytes()[1..]);
    out.truncate(end + used);
    Ok(out)
}
