//! What cannot be tested from outside: the detectors by themselves.

use super::unit::Unit;
use super::{DETECTORS, Finding, KINDS};

/// A text in which findings of many kinds stand next to and inside each other.
fn text() -> String {
    let access = format!("AK{}{}", "IA", "A1B2".repeat(4));
    let google = format!("AI{}{}ab-", "za", "aB1-".repeat(8));
    let github = format!("gh{}_{}", "p", "a1B2".repeat(9));
    format!(
        "TOKEN={google}{access} {secret} https://u:{github}@h\nAuthorization: Bearer {github}\n[REDACTED:jwt]{access}",
        secret = "aB3/".repeat(10),
    )
}

// REQ-REDACT-002: DETECTORS section 1. No detector is given what another one found, and no kind comes from two of
// them, so sorting by kind gives the same list for every order.
#[test]
fn the_order_of_the_detectors_makes_no_difference() {
    let text = text();
    let unit = Unit::new(&text);
    let sorted = |order: &[usize]| -> Vec<Finding> {
        let mut found: Vec<Finding> = order.iter().flat_map(|at| DETECTORS[*at](&unit)).collect();
        found.sort_by_key(|finding| KINDS.iter().position(|kind| *kind == finding.kind));
        found
    };
    let mut order: Vec<usize> = (0..DETECTORS.len()).collect();
    let expected = sorted(&order);
    assert!(expected.len() >= 6);
    for _ in 0..DETECTORS.len() {
        order.rotate_left(1);
        assert!(sorted(&order) == expected);
        let reversed: Vec<usize> = order.iter().rev().copied().collect();
        assert!(sorted(&reversed) == expected);
    }
    let mut owners = Vec::new();
    for kind in KINDS {
        let finds = |find: &&fn(&Unit) -> Vec<Finding>| find(&unit).iter().any(|f| f.kind == *kind);
        owners.push(DETECTORS.iter().filter(finds).count());
    }
    assert!(owners.iter().all(|owners| *owners <= 1));
}
