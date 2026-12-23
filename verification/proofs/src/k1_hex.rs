//! K1: hex encode and decode.
//!
//! Nothing is assumed about any input (no `kani::assume`). A harness that covers several
//! lengths takes them one after another, each with any content. These are the same inputs as
//! with an arbitrary length, for a fraction of the memory.
//!
//! `encode` appends characters to a `String`, and `String::push` asks `char::len_utf8` how
//! many bytes each one takes. The solver does not see that the answer is always 1, so every
//! later length is open to it, and three bytes of input already need more than 12 GB. The
//! harnesses with a `kani::stub` line therefore run with `one_byte_long` in the place of
//! `char::len_utf8`, a public function of std. The two are equal for ASCII characters
//! (`ascii_characters_take_one_byte` proves it), and any other character fails the harness.

use register_kernel::hex;

/// The round trip is checked for every length up to this.
const MAX_BYTES: usize = 8;

/// The length of a SHA-256 digest, the longest input that the product encodes.
const DIGEST_BYTES: usize = 32;

/// `decode` and `is_lower_hex` are checked with any text, ASCII or not, up to this length.
const MAX_TEXT: usize = 6;

/// For every byte: encoding gives two lowercase hex digits and decoding them gives the
/// byte back. Bound: one byte, which covers every value a digit pair can take. This is
/// the harness that shows the tool chain works, and the one round trip that runs without a
/// stand-in; the harnesses below take longer inputs.
#[kani::proof]
#[kani::unwind(4)]
fn hex_round_trip_one_byte() {
    let byte: u8 = kani::any();
    let text = hex::encode(&[byte]);
    assert!(hex::is_lower_hex(&text, 2));
    let back = hex::decode(&text);
    assert!(matches!(back.as_deref(), Some([b]) if *b == byte));
}

/// Stands in for `char::len_utf8`: right for ASCII characters, and a failure for all others.
fn one_byte_long(ch: char) -> usize {
    assert!(ch.is_ascii());
    1
}

/// The stand-in gives the answer of `char::len_utf8` wherever it gives one. No bound: every
/// character.
#[kani::proof]
#[kani::unwind(1)]
fn ascii_characters_take_one_byte() {
    let ch: char = kani::any();
    if ch.is_ascii() {
        assert!(one_byte_long(ch) == ch.len_utf8());
    }
}

/// `encode` gives two characters for each byte, and `decode` gives the bytes back.
fn round_trip(bytes: &[u8]) {
    let text = hex::encode(bytes);
    assert!(text.len() == 2 * bytes.len());
    let back = hex::decode(&text);
    assert!(matches!(back, Some(back) if back == bytes));
}

/// Neither function panics, and `decode(encode(b)) == b`. Bound: every byte string of 0 to 8
/// bytes. `encode` treats each byte alone and `decode` each pair of digits alone, so what a
/// longer input adds is a longer output; 8 bytes make the text outgrow its first allocation.
#[kani::proof]
#[kani::unwind(17)]
#[kani::stub(char::len_utf8, one_byte_long)]
fn decode_gives_back_what_encode_wrote() {
    let bytes: [u8; MAX_BYTES] = kani::any();
    let mut len = 0;
    while len <= MAX_BYTES {
        round_trip(&bytes[..len]);
        len += 1;
    }
}

/// The same for every string of exactly 32 bytes, the length of the digests that become
/// record IDs.
#[kani::proof]
#[kani::unwind(65)]
#[kani::stub(char::len_utf8, one_byte_long)]
fn a_digest_survives_encoding() {
    let digest: [u8; DIGEST_BYTES] = kani::any();
    round_trip(&digest);
}

/// Whether every byte is one of `0-9a-f`, written without the code under test.
fn all_digits(text: &[u8]) -> bool {
    let mut all = true;
    let mut at = 0;
    while at < text.len() {
        all &= matches!(text[at], b'0'..=b'9' | b'a'..=b'f');
        at += 1;
    }
    all
}

/// `decode` on every text of exactly `LEN` bytes. Bytes that are not UTF-8 are no `&str`.
fn decode_is_exact<const LEN: usize>() {
    let bytes: [u8; LEN] = kani::any();
    let Ok(text) = core::str::from_utf8(&bytes) else {
        return;
    };
    let is_hex = LEN % 2 == 0 && all_digits(&bytes);
    match hex::decode(text) {
        None => assert!(!is_hex),
        Some(decoded) => {
            assert!(is_hex);
            assert!(decoded.len() == LEN / 2);
            // A plain array costs the solver less than the vector.
            let mut value = [0; MAX_TEXT];
            let mut at = 0;
            while at < LEN / 2 {
                value[at] = decoded[at];
                at += 1;
            }
            assert!(hex::encode(&value[..LEN / 2]) == text);
        }
    }
}

/// `decode` never panics, returns a value exactly for lowercase hex of even length, and
/// `encode` turns that value into the same text again. Bound: every text of 0 to 6 bytes,
/// which has room for a character of any size (1 to 4 bytes) next to a pair of digits, and
/// for a third pair after `decode` has been through each of its states.
#[kani::proof]
#[kani::unwind(7)]
#[kani::stub(char::len_utf8, one_byte_long)]
fn decode_accepts_exactly_lowercase_hex() {
    assert!(matches!(hex::decode(""), Some(bytes) if bytes.is_empty()));
    decode_is_exact::<1>();
    decode_is_exact::<2>();
    decode_is_exact::<3>();
    decode_is_exact::<4>();
    decode_is_exact::<5>();
    decode_is_exact::<MAX_TEXT>();
}

/// `is_lower_hex` on every text of exactly `LEN` bytes.
fn lower_hex_is_exact<const LEN: usize>(wanted: usize) {
    let bytes: [u8; LEN] = kani::any();
    if let Ok(text) = core::str::from_utf8(&bytes) {
        let expected = LEN == wanted && all_digits(&bytes);
        assert!(hex::is_lower_hex(text, wanted) == expected);
    }
}

/// `is_lower_hex(text, len)` never panics and is true exactly when `text` is not empty, has
/// `len` bytes, and all of them are lowercase hex digits. Bound: every text of 0 to 6 bytes,
/// with every `len` a `usize` can hold.
#[kani::proof]
#[kani::unwind(7)]
fn is_lower_hex_means_what_it_says() {
    let wanted: usize = kani::any();
    assert!(!hex::is_lower_hex("", wanted));
    lower_hex_is_exact::<1>(wanted);
    lower_hex_is_exact::<2>(wanted);
    lower_hex_is_exact::<3>(wanted);
    lower_hex_is_exact::<4>(wanted);
    lower_hex_is_exact::<5>(wanted);
    lower_hex_is_exact::<MAX_TEXT>(wanted);
}

/// `is_lower_hex` on every ASCII text of exactly `LEN` bytes. Clearing the top bit of any
/// byte gives every ASCII byte, so this assumes nothing.
fn identifier_is_exact<const LEN: usize>(wanted: usize) {
    let mut bytes: [u8; LEN] = kani::any();
    let mut text = String::new();
    let mut at = 0;
    while at < LEN {
        bytes[at] &= 0x7f;
        text.push(bytes[at] as char);
        at += 1;
    }
    let expected = LEN == wanted && all_digits(&bytes);
    assert!(hex::is_lower_hex(&text, wanted) == expected);
}

/// The same at the two lengths the product asks about: 40 for a SHA-1 commit ID, 64 for a
/// SHA-256 one and for the IDs of the ledger. Bound: ASCII texts of exactly these lengths,
/// with every `len`. Texts with other characters are left out: the UTF-8 check of std alone
/// takes the solver more than two minutes from 16 bytes on.
#[kani::proof]
#[kani::unwind(65)]
#[kani::stub(char::len_utf8, one_byte_long)]
fn identifiers_are_told_from_other_text() {
    let wanted: usize = kani::any();
    identifier_is_exact::<40>(wanted);
    identifier_is_exact::<64>(wanted);
}
