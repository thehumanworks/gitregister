//! K3: the union of two sorted maps.
//!
//! Keys and values are bytes, of any value. The maps are slices of up to four entries, sorted or
//! not, and each length is an arbitrary number up to the bound, so nothing is assumed about an
//! input. `union` is generic and can only compare keys with `Ord` and values with `Eq`. Two maps
//! of four entries have at most eight different keys, so bytes show it every order that keys of
//! any type could stand in.
//!
//! The vector that `union` builds has room from the start (`stand_ins`): with the original
//! functions of `Vec` the solver gets through maps of three entries, and not through four.

use register_kernel::union::{UnionError, union};

use crate::stand_ins::{push_within, reserve_within, with_room};

/// A key and its value.
type Entry = (u8, u8);

/// The most entries in each of two maps.
const MAX_ENTRIES: usize = 4;

/// The most entries in each of three maps.
const MAX_ENTRIES_OF_THREE: usize = 2;

/// The first entries of `entries`, any number of them.
fn any_map<const MAX: usize>(entries: &[Entry; MAX]) -> &[Entry] {
    let len: usize = kani::any();
    if len < MAX { &entries[..len] } else { entries }
}

/// Whether each key is greater than the one before it.
fn is_sorted(entries: &[Entry]) -> bool {
    let mut sorted = true;
    let mut at = 1;
    while at < entries.len() {
        sorted &= entries[at - 1].0 < entries[at].0;
        at += 1;
    }
    sorted
}

/// Whether `entry` is one of `entries`.
fn holds(entries: &[Entry], entry: Entry) -> bool {
    let mut found = false;
    let mut at = 0;
    while at < entries.len() {
        found |= entries[at] == entry;
        at += 1;
    }
    found
}

/// Whether both have the same entries in the same order.
fn same(x: &[Entry], y: &[Entry]) -> bool {
    let mut same = x.len() == y.len();
    let mut at = 0;
    while at < x.len() && at < y.len() {
        same &= x[at] == y[at];
        at += 1;
    }
    same
}

/// The smallest key that has one value in `a` and another in `b`, found by comparing every
/// entry with every other.
fn conflict(a: &[Entry], b: &[Entry]) -> Option<u8> {
    let mut smallest: Option<u8> = None;
    let mut i = 0;
    while i < a.len() {
        let mut j = 0;
        while j < b.len() {
            let differ = a[i].0 == b[j].0 && a[i].1 != b[j].1;
            if differ && smallest.is_none_or(|key| a[i].0 < key) {
                smallest = Some(a[i].0);
            }
            j += 1;
        }
        i += 1;
    }
    smallest
}

/// `union` never panics. A map that is not strictly sorted by key is an error, which names the
/// first such input. Of two sorted maps, the result is a conflict exactly when a key has
/// different values in the two, and it names the smallest such key. Otherwise the output is
/// strictly sorted, holds every entry of both and no other.
///
/// Bound: every pair of maps of 0 to 4 entries each. The loop of `union` takes one step from a
/// state that is the rest of the two maps. Four entries hold each of its steps (first map,
/// second map, both, conflict), each order of two different steps, and each way in which the
/// loop can end with entries left in either map.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn a_union_holds_both_maps_or_names_the_conflict() {
    let a: [Entry; MAX_ENTRIES] = kani::any();
    let b: [Entry; MAX_ENTRIES] = kani::any();
    let (a, b) = (any_map(&a), any_map(&b));
    let result = union(a, b);
    if !is_sorted(a) {
        assert!(result == Err(UnionError::Unsorted { second: false }));
    } else if !is_sorted(b) {
        assert!(result == Err(UnionError::Unsorted { second: true }));
    } else if let Some(key) = conflict(a, b) {
        assert!(result == Err(UnionError::Conflict(key)));
    } else {
        let Ok(all) = result else {
            panic!("compatible maps have a union")
        };
        assert!(is_sorted(&all));
        let mut at = 0;
        while at < all.len() {
            assert!(holds(a, all[at]) || holds(b, all[at]));
            at += 1;
        }
        let mut at = 0;
        while at < a.len() {
            assert!(holds(&all, a[at]));
            at += 1;
        }
        let mut at = 0;
        while at < b.len() {
            assert!(holds(&all, b[at]));
            at += 1;
        }
    }
}

/// Commutative: `union(a, b)` and `union(b, a)` are the same map, or the same conflict, or are
/// both refused because a map is not sorted. Bound: every pair of maps of 0 to 4 entries each,
/// as above.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn the_order_of_two_maps_does_not_matter() {
    let a: [Entry; MAX_ENTRIES] = kani::any();
    let b: [Entry; MAX_ENTRIES] = kani::any();
    let (a, b) = (any_map(&a), any_map(&b));
    match (union(a, b), union(b, a)) {
        (Ok(ab), Ok(ba)) => assert!(same(&ab, &ba)),
        (Err(UnionError::Conflict(ab)), Err(UnionError::Conflict(ba))) => assert!(ab == ba),
        (Err(UnionError::Unsorted { .. }), Err(UnionError::Unsorted { .. })) => {}
        _ => panic!("the order of the maps decides whether they have a union"),
    }
}

/// Idempotent: the union of a sorted map with itself is that map. Bound: every map of 0 to 4
/// entries.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn a_map_is_its_own_union() {
    let a: [Entry; MAX_ENTRIES] = kani::any();
    let a = any_map(&a);
    if is_sorted(a) {
        assert!(matches!(union(a, a), Ok(all) if same(&all, a)));
    }
}

/// Associative: `union(union(a, b), c)` and `union(a, union(b, c))` are the same map, or both are
/// refused. Which key a conflict names can depend on the grouping, and is not compared.
/// Bound: every three maps of 0 to 2 entries each, sorted or not. That is room for a key that
/// is in one, two or all three of them, before and after one that is not.
#[kani::proof]
#[kani::unwind(8)]
#[kani::stub(std::vec::Vec::new, with_room)]
#[kani::stub(std::vec::Vec::push, push_within)]
#[kani::stub(std::vec::Vec::reserve, reserve_within)]
fn the_grouping_of_three_maps_does_not_matter() {
    let a: [Entry; MAX_ENTRIES_OF_THREE] = kani::any();
    let b: [Entry; MAX_ENTRIES_OF_THREE] = kani::any();
    let c: [Entry; MAX_ENTRIES_OF_THREE] = kani::any();
    let (a, b, c) = (any_map(&a), any_map(&b), any_map(&c));
    let left = union(a, b).and_then(|ab| union(&ab, c));
    let right = union(b, c).and_then(|bc| union(a, &bc));
    match (left, right) {
        (Ok(left), Ok(right)) => assert!(same(&left, &right)),
        (Err(_), Err(_)) => {}
        _ => panic!("the grouping of the maps decides whether they have a union"),
    }
}
