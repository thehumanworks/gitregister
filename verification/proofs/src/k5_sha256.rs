//! K5: SHA-256, its buffering, padding and length arithmetic.
//!
//! No harness here compares a digest with FIPS 180-4; the reference vectors in the kernel's
//! tests do that. A digest that is wrong in the same way however the message arrives would
//! pass everything below.
//!
//! Nothing is assumed about any input (no `kani::assume`). The content of a message is
//! always arbitrary. Its length and its cuts are fixed numbers, taken one after another: with
//! an arbitrary length the solver does not know how many whole blocks one `update` holds and
//! tries 64 of them, with 64 rounds each (after two minutes it was at the seventh). Where
//! many cases share one `finish`, an arbitrary choice selects the case, so every one of them
//! is covered.
//!
//! The two harnesses that compare digests run with `add_by_gates` in the place of
//! `u32::wrapping_add`, a public function of std, and with the solver Kissat. Both ways of
//! feeding a message make the same additions on the same values, and Kissat recognizes that
//! when an addition consists of AND, OR and XOR. With CBMC's own form of addition, or with
//! the default solver, comparing the digests of 8 bytes took more than three minutes and was
//! stopped. `add_by_gates_is_wrapping_add` proves that the two additions are equal.

use register_kernel::sha256::{Sha256, digest};

/// The bytes in a block (FIPS 180-4, section 5.2.1).
const BLOCK: usize = 64;

/// Two blocks, the longest message whose padding is checked.
const TWO_BLOCKS: usize = 128;

/// The message that is cut at every two places.
const SHORT: usize = 6;

/// The message that is cut around the end of a block: three blocks and two bytes.
const LONG: usize = 194;

/// Stands in for `u32::wrapping_add`: the sum modulo 2^32, made of AND, OR and XOR. `carry`
/// holds the positions that produce a carry, `pass` those that hand one on. Each step doubles
/// the distance over which carries are known.
fn add_by_gates(a: u32, b: u32) -> u32 {
    let sum = a ^ b;
    let mut carry = a & b;
    let mut pass = sum;
    carry |= pass & (carry << 1);
    pass &= pass << 1;
    carry |= pass & (carry << 2);
    pass &= pass << 2;
    carry |= pass & (carry << 4);
    pass &= pass << 4;
    carry |= pass & (carry << 8);
    pass &= pass << 8;
    carry |= pass & (carry << 16);
    sum ^ (carry << 1)
}

/// The stand-in is `u32::wrapping_add`. No bound: every pair of numbers.
#[kani::proof]
#[kani::unwind(1)]
fn add_by_gates_is_wrapping_add() {
    let (a, b): (u32, u32) = (kani::any(), kani::any());
    assert!(add_by_gates(a, b) == a.wrapping_add(b));
}

/// No panic, overflow or access out of bounds while a message is taken in and padded. Bound:
/// every length from 0 to 128 bytes, with any content. The padding depends on how many bytes
/// the last block holds and on the length in bits, and these lengths take every such number
/// of bytes both with and without a block before it.
///
/// The message arrives one byte at a time; above 64 bytes, its first block comes in one
/// piece. The next harness takes messages in one piece.
#[kani::proof]
#[kani::unwind(65)]
fn every_length_to_two_blocks_is_padded() {
    let mut hash = Sha256::new();
    if kani::any() {
        let first: [u8; BLOCK] = kani::any();
        hash.update(&first);
    }
    let rest: [u8; BLOCK] = kani::any();
    let wanted: usize = kani::any();
    let mut chosen = hash.clone();
    let mut len = 0;
    while len < BLOCK {
        hash.update(&rest[len..len + 1]);
        len += 1;
        if len == wanted {
            chosen = hash.clone();
        }
    }
    let _ = chosen.finish();
}

/// The computation after one `update` with all of `message`.
fn fed(message: &[u8]) -> Sha256 {
    let mut hash = Sha256::new();
    hash.update(message);
    hash
}

/// The same for a message in one piece, which is `digest` written out. Bound: any content of
/// 0, 55, 56, 63, 64, 119, 120 and 128 bytes. The padding fits into the last block up to 55
/// and 119 bytes and needs another from 56 and 120 on; with 63, the first byte of the padding
/// completes the block; 64 and 128 are one and two whole blocks.
#[kani::proof]
#[kani::unwind(65)]
fn digest_takes_lengths_at_the_padding_edges() {
    let message: [u8; TWO_BLOCKS] = kani::any();
    let hash = match kani::any::<u8>() {
        0 => fed(&message[..0]),
        1 => fed(&message[..55]),
        2 => fed(&message[..56]),
        3 => fed(&message[..63]),
        4 => fed(&message[..64]),
        5 => fed(&message[..119]),
        6 => fed(&message[..120]),
        _ => fed(&message),
    };
    let _ = hash.finish();
}

/// A message in three pieces has the digest of the whole message, wherever the two cuts are
/// (a piece may be empty). Bound: any content of exactly 6 bytes, in all 28 ways to cut it.
/// None of these pieces completes a block: they check that bytes land one behind the other,
/// and more of them would do the same. The next harness has the cuts around a block.
#[kani::proof]
#[kani::unwind(65)]
#[kani::solver(kissat)]
#[kani::stub(u32::wrapping_add, add_by_gates)]
fn a_short_message_can_be_cut_anywhere() {
    let message: [u8; SHORT] = kani::any();
    let whole = digest(&message);
    let cuts: (usize, usize) = (kani::any(), kani::any());
    // Stays when `cuts` is no pair of the loops below, so nothing has to be assumed about it.
    let mut chosen = fed(&message);
    let mut first = 0;
    while first <= SHORT {
        let start = fed(&message[..first]);
        let mut second = first;
        while second <= SHORT {
            let mut hash = start.clone();
            hash.update(&message[first..second]);
            hash.update(&message[second..]);
            if (first, second) == cuts {
                chosen = hash;
            }
            second += 1;
        }
        first += 1;
    }
    assert!(chosen.finish() == whole);
}

/// The same around the end of a block. Bound: any content of exactly 194 bytes, in pieces of
/// 1 + 129 + 64 and of 65 + 63 + 66 bytes. With the uncut message these take every path
/// through `update`: a piece that stays inside the block (1), completes it exactly (63 after
/// 65), or goes on behind it (65, 66, 64 after 130), and whole blocks inside a piece, one
/// (129 after 1) or two (194).
#[kani::proof]
#[kani::unwind(65)]
#[kani::solver(kissat)]
#[kani::stub(u32::wrapping_add, add_by_gates)]
fn a_long_message_can_be_cut_around_a_block() {
    let message: [u8; LONG] = kani::any();
    let whole = digest(&message);
    let hash = if kani::any() {
        let mut hash = fed(&message[..1]);
        hash.update(&message[1..130]);
        hash.update(&message[130..]);
        hash
    } else {
        let mut hash = fed(&message[..65]);
        hash.update(&message[65..128]);
        hash.update(&message[128..]);
        hash
    };
    assert!(hash.finish() == whole);
}
