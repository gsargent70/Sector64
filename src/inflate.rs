//! DEFLATE decompression (RFC 1951), for ZIP files.
//!
//! Written from the published format: a stream of blocks, each stored,
//! compressed with the fixed Huffman codes, or compressed with codes the
//! block describes first. Compressed data is literal bytes and
//! (length, distance) copies of what came before, in a 32 KB window.
//!
//! Hardened like the rest of the crate: every read is bounds-checked, a
//! malformed stream is an error rather than a panic, and the output is
//! capped (a few bytes can claim to expand to gigabytes).

use crate::error::{Error, Result};

/// Lengths for codes 257..=285, and how many extra bits each takes.
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
/// Distances for codes 0..=29, and their extra bits.
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
/// The order code-length code lengths are sent in (dynamic blocks).
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Reads bits least-significant first, as DEFLATE packs them.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl Bits<'_> {
    fn need(&mut self, n: u32) -> Result<()> {
        while self.nbits < n {
            let b = *self.data.get(self.pos).ok_or(Error::InvalidContainer)?;
            self.pos += 1;
            self.bit |= u32::from(b) << self.nbits;
            self.nbits += 8;
        }
        Ok(())
    }

    fn take(&mut self, n: u32) -> Result<u32> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }

    /// Load whole bytes until `n` bits are waiting or the data ends, without
    /// using any: the bits for a table lookup.
    fn fill(&mut self, n: u32) {
        while self.nbits < n {
            let Some(&b) = self.data.get(self.pos) else {
                return;
            };
            self.pos += 1;
            self.bit |= u32::from(b) << self.nbits;
            self.nbits += 8;
        }
    }

    /// Drop the bits left in the current byte (before a stored block), and
    /// give back the whole bytes [`Bits::fill`] read ahead.
    fn align(&mut self) {
        self.pos -= (self.nbits / 8) as usize;
        self.bit = 0;
        self.nbits = 0;
    }
}

/// How many bits the lookup table decodes at once.
const FAST_BITS: u32 = 9;

/// A canonical Huffman code: how many codes there are of each length, and
/// the symbols in code order. `fast` decodes the codes up to `FAST_BITS`
/// long in one step: indexed by the next bits as they arrive, each entry is
/// the symbol and (from bit 9) its code's length, or 0 for a longer code.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
    fast: Vec<u16>,
}

impl Huffman {
    /// Build the code from each symbol's code length (0 = unused). Refuses
    /// an over-subscribed set of lengths.
    fn new(lengths: &[u8]) -> Result<Huffman> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let mut left: i32 = 1;
        for &c in &counts[1..] {
            left = left * 2 - i32::from(c);
            if left < 0 {
                return Err(Error::InvalidContainer);
            }
        }
        // Where each length's symbols start in `symbols`.
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + counts[len];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[usize::from(offs[usize::from(l)])] = sym as u16;
                offs[usize::from(l)] += 1;
            }
        }
        // Each length's first code: the last length's codes, plus one,
        // shifted left (RFC 1951 section 3.2.2).
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + u32::from(counts[len - 1])) << 1;
            next[len] = code;
        }
        let mut fast = vec![0u16; 1 << FAST_BITS];
        for (sym, &l) in lengths.iter().enumerate() {
            let l = u32::from(l);
            if l == 0 || l > FAST_BITS {
                continue;
            }
            let c = next[l as usize];
            next[l as usize] += 1;
            // Codes arrive most-significant bit first, but the reader takes
            // bits from the bottom: index by the code reversed.
            let rev = c.reverse_bits() >> (32 - l);
            let entry = sym as u16 | (l as u16) << 9;
            for fill in 0..1u32 << (FAST_BITS - l) {
                fast[(rev | fill << l) as usize] = entry;
            }
        }
        Ok(Huffman {
            counts,
            symbols,
            fast,
        })
    }

    /// Read one symbol: the code's bits arrive most-significant first, one
    /// at a time, and each length's codes follow the last length's.
    fn decode(&self, bits: &mut Bits) -> Result<u16> {
        bits.fill(FAST_BITS);
        let entry = self.fast[(bits.bit & ((1 << FAST_BITS) - 1)) as usize];
        let len = u32::from(entry >> 9);
        // Near the end of the data fewer bits may be waiting: the entry
        // counts only if its code is made of bits that are really there.
        if len != 0 && len <= bits.nbits {
            bits.bit >>= len;
            bits.nbits -= len;
            return Ok(entry & 0x1FF);
        }
        self.decode_slow(bits)
    }

    /// The same, a bit at a time: for codes longer than the table, and for
    /// the end of the data.
    fn decode_slow(&self, bits: &mut Bits) -> Result<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - first < count {
                return self
                    .symbols
                    .get((index + code - first) as usize)
                    .copied()
                    .ok_or(Error::InvalidContainer);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err(Error::InvalidContainer)
    }
}

/// Decompress a raw DEFLATE stream, giving up past `limit` bytes of output.
pub fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut bits = Bits {
        data,
        pos: 0,
        bit: 0,
        nbits: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => stored(&mut bits, &mut out, limit)?,
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let lit = Huffman::new(&lengths)?;
                let dist = Huffman::new(&[5u8; 30])?;
                codes(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut bits)?;
                codes(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            _ => return Err(Error::InvalidContainer),
        }
        if last {
            return Ok(out);
        }
    }
}

fn stored(bits: &mut Bits, out: &mut Vec<u8>, limit: usize) -> Result<()> {
    bits.align();
    let header = bits
        .data
        .get(bits.pos..bits.pos + 4)
        .ok_or(Error::InvalidContainer)?;
    let len = u16::from_le_bytes([header[0], header[1]]);
    let nlen = u16::from_le_bytes([header[2], header[3]]);
    if len != !nlen {
        return Err(Error::InvalidContainer);
    }
    bits.pos += 4;
    let end = bits.pos + usize::from(len);
    let block = bits
        .data
        .get(bits.pos..end)
        .ok_or(Error::InvalidContainer)?;
    if out.len() + block.len() > limit {
        return Err(Error::InvalidContainer);
    }
    out.extend_from_slice(block);
    bits.pos = end;
    Ok(())
}

/// A dynamic block's literal/length and distance codes, which it sends as
/// code lengths, themselves Huffman-coded.
fn dynamic_tables(bits: &mut Bits) -> Result<(Huffman, Huffman)> {
    let nlen = bits.take(5)? as usize + 257;
    let ndist = bits.take(5)? as usize + 1;
    let ncode = bits.take(4)? as usize + 4;
    if nlen > 286 || ndist > 30 {
        return Err(Error::InvalidContainer);
    }
    let mut cl = [0u8; 19];
    for &i in &CL_ORDER[..ncode] {
        cl[i] = bits.take(3)? as u8;
    }
    let cl_code = Huffman::new(&cl)?;
    let mut lengths = vec![0u8; nlen + ndist];
    let mut i = 0;
    while i < lengths.len() {
        let sym = cl_code.decode(bits)?;
        let (value, repeat) = match sym {
            0..=15 => (sym as u8, 1),
            16 => {
                let prev = *i
                    .checked_sub(1)
                    .and_then(|p| lengths.get(p))
                    .ok_or(Error::InvalidContainer)?;
                (prev, 3 + bits.take(2)? as usize)
            }
            17 => (0, 3 + bits.take(3)? as usize),
            18 => (0, 11 + bits.take(7)? as usize),
            _ => return Err(Error::InvalidContainer),
        };
        if i + repeat > lengths.len() {
            return Err(Error::InvalidContainer);
        }
        lengths[i..i + repeat].fill(value);
        i += repeat;
    }
    if lengths[256] == 0 {
        return Err(Error::InvalidContainer); // no end-of-block code
    }
    Ok((
        Huffman::new(&lengths[..nlen])?,
        Huffman::new(&lengths[nlen..])?,
    ))
}

/// Decode literals and copies until the end-of-block code.
fn codes(
    bits: &mut Bits,
    out: &mut Vec<u8>,
    lit: &Huffman,
    dist: &Huffman,
    limit: usize,
) -> Result<()> {
    loop {
        let sym = lit.decode(bits)?;
        match sym {
            0..=255 => {
                if out.len() >= limit {
                    return Err(Error::InvalidContainer);
                }
                out.push(sym as u8);
            }
            256 => return Ok(()),
            257..=285 => {
                let i = usize::from(sym - 257);
                let len = usize::from(LEN_BASE[i]) + bits.take(u32::from(LEN_EXTRA[i]))? as usize;
                let d = usize::from(dist.decode(bits)?);
                if d >= 30 {
                    return Err(Error::InvalidContainer);
                }
                let back =
                    usize::from(DIST_BASE[d]) + bits.take(u32::from(DIST_EXTRA[d]))? as usize;
                if back > out.len() || out.len() + len > limit {
                    return Err(Error::InvalidContainer);
                }
                let from = out.len() - back;
                if back >= len {
                    out.extend_from_within(from..from + len);
                } else {
                    // Byte by byte: the copy overlaps what it's making.
                    for k in 0..len {
                        let b = out[from + k];
                        out.push(b);
                    }
                }
            }
            _ => return Err(Error::InvalidContainer),
        }
    }
}

/// The CRC-32 of each byte value, worked out once at compile time: the
/// bit-at-a-time division below, done for all 256 bytes.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut crc = n as u32;
        let mut k = 0;
        while k < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            k += 1;
        }
        table[n] = crc;
        n += 1;
    }
    table
};

/// The CRC-32 ZIP files carry (polynomial 0xEDB88320, reflected), a byte
/// at a time through the table.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc = CRC_TABLE[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_blocks_copy_their_bytes() {
        // One final stored block holding "hi".
        let s = [0x01, 0x02, 0x00, 0xFD, 0xFF, b'h', b'i'];
        assert_eq!(inflate(&s, 100).unwrap(), b"hi");
        // LEN and NLEN disagree.
        assert!(inflate(&[0x01, 0x02, 0x00, 0x00, 0x00, b'h', b'i'], 100).is_err());
        // Over the output limit.
        assert!(inflate(&s, 1).is_err());
    }

    #[test]
    fn a_fixed_huffman_block_with_a_copy() {
        // "abcabcabc": three literals, then a length-6 copy from 3 back, in
        // one fixed-code block (zlib's Z_FIXED strategy writes these bytes).
        let s = [0x4B, 0x4C, 0x4A, 0x4E, 0x04, 0x23, 0x00];
        assert_eq!(inflate(&s, 100).unwrap(), b"abcabcabc");
    }

    #[test]
    fn malformed_streams_are_errors_not_panics() {
        assert!(inflate(&[], 10).is_err());
        assert!(inflate(&[0x07], 10).is_err(), "block type 3 is reserved");
        let mut x = 0x1234_5678u32;
        for n in 0..2000 {
            let len = n % 64;
            let junk: Vec<u8> = (0..len)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x as u8
                })
                .collect();
            let _ = inflate(&junk, 4096);
        }
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
