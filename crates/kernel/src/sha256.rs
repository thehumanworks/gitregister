//! SHA-256 as FIPS 180-4 defines it.
//!
//! The standard defines its additions modulo 2^32. They are the `wrapping_add` calls in this module;
//! nothing else here wraps.

use std::fmt;

use crate::hex;

/// Bytes in a block.
const BLOCK: usize = 64;

/// Where the message length starts in the last block.
const LENGTH_AT: usize = 56;

/// The initial hash value (FIPS 180-4, section 5.3.3).
const INITIAL: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// The constant of each round (FIPS 180-4, section 4.2.2).
const ROUNDS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// A SHA-256 computation that takes its message in pieces.
#[derive(Clone)]
pub struct Sha256 {
    state: [u32; 8],
    /// The start of a block that is not complete yet; zero from `filled` on.
    block: [u8; BLOCK],
    /// Bytes of the message in `block`, always fewer than `BLOCK` between calls.
    filled: usize,
    /// Length of the message so far, in bits.
    bits: u64,
}

impl Sha256 {
    /// The computation for an empty message.
    pub fn new() -> Self {
        Sha256 {
            state: INITIAL,
            block: [0; BLOCK],
            filled: 0,
            bits: 0,
        }
    }

    /// Appends `data` to the message.
    pub fn update(&mut self, data: &[u8]) {
        // The standard ends at 2^64 - 1 bits. No message gets there: that is two million terabytes.
        let bits = u64::try_from(data.len()).unwrap_or(u64::MAX);
        self.bits = self.bits.saturating_add(bits.saturating_mul(8));

        let room = BLOCK.saturating_sub(self.filled);
        let (head, rest) = data.split_at_checked(room).unwrap_or((data, &[]));
        self.push(head);
        let (blocks, tail) = rest.as_chunks::<BLOCK>();
        for block in blocks {
            self.state = compress(self.state, block);
        }
        self.push(tail);
    }

    /// The digest of the message.
    pub fn finish(mut self) -> [u8; 32] {
        self.push(&[0x80]);
        if self.filled > LENGTH_AT {
            self.flush();
        }
        let length = self.bits.to_be_bytes();
        for (slot, byte) in self.block.iter_mut().skip(LENGTH_AT).zip(length) {
            *slot = byte;
        }
        self.flush();

        let mut digest = [0; 32];
        let (words, _) = digest.as_chunks_mut::<4>();
        for (bytes, word) in words.iter_mut().zip(self.state) {
            *bytes = word.to_be_bytes();
        }
        digest
    }

    /// Adds `part`, which fits in what is left of the block, and processes the block once it is full.
    fn push(&mut self, part: &[u8]) {
        for (slot, &byte) in self.block.iter_mut().skip(self.filled).zip(part) {
            *slot = byte;
        }
        self.filled = self.filled.saturating_add(part.len());
        if self.filled >= BLOCK {
            self.flush();
        }
    }

    /// Processes the block as it is and starts an empty one.
    fn flush(&mut self) {
        self.state = compress(self.state, &self.block);
        self.block = [0; BLOCK];
        self.filled = 0;
    }
}

// Not derived: the block holds a part of the message, which can be a transcript.
impl fmt::Debug for Sha256 {
    /// The number of bytes taken so far and nothing else.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sha256")
            .field("bytes", &(self.bits / 8))
            .finish_non_exhaustive()
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

/// SHA-256 of `data`.
pub fn digest(data: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(data);
    hash.finish()
}

/// SHA-256 of `data` as 64 lowercase hex characters.
pub fn hex_digest(data: &[u8]) -> String {
    hex::encode(&digest(data))
}

/// The hash value after one more block (FIPS 180-4, section 6.2.2).
fn compress(state: [u32; 8], block: &[u8; BLOCK]) -> [u32; 8] {
    // The message schedule from the current round on. Later words are computed as rounds use up earlier ones.
    let mut schedule = [0; 16];
    let (words, _) = block.as_chunks::<4>();
    for (word, bytes) in schedule.iter_mut().zip(words) {
        *word = u32::from_be_bytes(*bytes);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
    for constant in ROUNDS {
        let [
            w0,
            w1,
            w2,
            w3,
            w4,
            w5,
            w6,
            w7,
            w8,
            w9,
            w10,
            w11,
            w12,
            w13,
            w14,
            w15,
        ] = schedule;

        let sum1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let choice = (e & f) ^ (!e & g);
        let t1 = h
            .wrapping_add(sum1)
            .wrapping_add(choice)
            .wrapping_add(constant)
            .wrapping_add(w0);
        let sum0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let majority = (a & b) ^ (a & c) ^ (b & c);
        let t2 = sum0.wrapping_add(majority);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(t1);
        d = c;
        c = b;
        b = a;
        a = t1.wrapping_add(t2);

        let sigma0 = w1.rotate_right(7) ^ w1.rotate_right(18) ^ (w1 >> 3);
        let sigma1 = w14.rotate_right(17) ^ w14.rotate_right(19) ^ (w14 >> 10);
        let w16 = sigma1
            .wrapping_add(w9)
            .wrapping_add(sigma0)
            .wrapping_add(w0);
        schedule = [
            w1, w2, w3, w4, w5, w6, w7, w8, w9, w10, w11, w12, w13, w14, w15, w16,
        ];
    }

    let mut next = state;
    for (word, change) in next.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *word = word.wrapping_add(change);
    }
    next
}
