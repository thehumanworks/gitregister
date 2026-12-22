//! The behaviour of `register_kernel::limits` (kernel property K7 of ARCHITECTURE section 8.3), by test.

use register_kernel::limits::{
    MAX_CANONICAL_BYTES, MAX_CANONICAL_DEPTH, MAX_CLASS_BYTES, MAX_DEPTH_CEILING, MAX_INT,
    MAX_KIND_BYTES, MAX_NATIVE_ID_BYTES, MAX_PROVIDER_BYTES, MAX_REMOTE_NAME_BYTES, MAX_TIME,
    bounded_add,
};

// REQ-NFR-008
#[test]
fn the_constants_are_those_of_the_format() {
    assert_eq!(MAX_CANONICAL_BYTES, 65_536);
    assert_eq!(MAX_CANONICAL_DEPTH, 8);
    assert_eq!(MAX_INT, (1 << 53) - 1);
    assert_eq!(MAX_TIME, 99_999_999_999);
}

// REQ-NFR-008
#[test]
fn bounded_add_accepts_sums_up_to_the_limit() {
    let max = usize::MAX;
    let cases = [
        (0, 0, 0, Some(0)),
        (2, 3, 10, Some(5)),
        (4, 6, 10, Some(10)),
        (5, 6, 10, None),
        (10, 0, 10, Some(10)),
        (0, 11, 10, None),
        (11, 0, 10, None),
        (max, 0, max, Some(max)),
        (max - 1, 1, max, Some(max)),
        (max, 1, max, None),
        (1, max, max, None),
        (max, max, max, None),
        (max, 0, max - 1, None),
        // Sums that wrap around to a number below the limit.
        (max, 1, 10, None),
        (max, 5, 10, None),
    ];
    for (a, b, limit, expected) in cases {
        assert_eq!(bounded_add(a, b, limit), expected, "{a} + {b} <= {limit}");
    }
}

// REQ-NFR-008
#[test]
fn the_name_limits_are_those_of_the_format() {
    assert_eq!(MAX_PROVIDER_BYTES, 32);
    assert_eq!(MAX_NATIVE_ID_BYTES, 128);
    assert_eq!(MAX_REMOTE_NAME_BYTES, 64);
    assert_eq!(MAX_CLASS_BYTES, 16);
    assert_eq!(MAX_KIND_BYTES, 24);
    assert_eq!(MAX_DEPTH_CEILING, 64);
}
