//! K7: limits.

use register_kernel::limits::bounded_add;

/// `bounded_add` never panics. It gives the sum exactly when the sum does not overflow and is
/// at most the limit, and nothing otherwise. No bound and no assumption: every value of the
/// three numbers. A sum in 128 bits cannot overflow, so it says what the answer has to be.
#[kani::proof]
#[kani::unwind(1)]
fn bounded_add_is_the_sum_within_the_limit() {
    let (a, b, limit): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
    let sum = a as u128 + b as u128;
    match bounded_add(a, b, limit) {
        Some(accepted) => {
            assert!(accepted as u128 == sum);
            assert!(accepted <= limit);
        }
        None => assert!(sum > limit as u128),
    }
}
