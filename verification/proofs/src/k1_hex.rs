//! K1: hex encode and decode.

use register_kernel::hex;

/// For every byte: encoding gives two lowercase hex digits and decoding them gives the
/// byte back. Bound: one byte, which covers every value a digit pair can take. This is
/// the harness that shows the tool chain works; packet V-1 adds longer inputs and the
/// other K1 properties.
#[kani::proof]
#[kani::unwind(4)]
fn hex_round_trip_one_byte() {
    let byte: u8 = kani::any();
    let text = hex::encode(&[byte]);
    assert!(hex::is_lower_hex(&text, 2));
    let back = hex::decode(&text);
    assert!(matches!(back.as_deref(), Some([b]) if *b == byte));
}
