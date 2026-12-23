//! The behaviour of `register_kernel::sha256` (kernel property K5 of ARCHITECTURE section 8.3), by test.

use register_kernel::hex;
use register_kernel::sha256::{Sha256, digest, hex_digest};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/sha256.txt"
));

// REQ-STORE-006
#[test]
fn the_reference_vectors_pass() {
    let mut count = 0;
    for line in VECTORS.lines().filter(|line| !line.starts_with('#')) {
        let (input, expected) = line.split_once(' ').unwrap();
        let input = hex::decode(if input == "-" { "" } else { input }).unwrap();
        assert_eq!(hex_digest(&input), expected, "{} bytes", input.len());
        assert_eq!(hex::encode(&digest(&input)), expected);
        count += 1;
    }
    assert_eq!(count, 214, "vectors read");
}

// REQ-STORE-006
#[test]
fn a_million_bytes_in_uneven_chunks() {
    let data = vec![b'a'; 1_000_000];
    let sizes = [
        1usize, 63, 64, 65, 0, 127, 128, 129, 1_000, 4_096, 7, 55, 56,
    ];
    let mut hash = Sha256::new();
    let mut rest = data.as_slice();
    for size in sizes.into_iter().cycle() {
        let (chunk, tail) = rest.split_at(size.min(rest.len()));
        hash.update(chunk);
        rest = tail;
        if rest.is_empty() {
            break;
        }
    }
    let expected = "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0";
    assert_eq!(hex::encode(&hash.finish()), expected);
    assert_eq!(hex_digest(&data), expected);
}

// REQ-STORE-006
#[test]
fn a_new_hash_is_that_of_no_bytes() {
    assert_eq!(Sha256::new().finish(), digest(b""));
    assert_eq!(Sha256::default().finish(), digest(b""));
}

// REQ-STORE-006
#[test]
fn every_cut_of_two_blocks_gives_the_same_digest() {
    let data: Vec<u8> = (0..=130).collect();
    for len in 0..=data.len() {
        let whole = digest(&data[..len]);
        for cut in 0..=len {
            let mut hash = Sha256::new();
            hash.update(&data[..cut]);
            hash.update(&data[cut..len]);
            assert_eq!(hash.finish(), whole, "{len} bytes cut at {cut}");
        }
    }
}
