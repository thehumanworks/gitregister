//! K3: the union of two maps.

use std::collections::BTreeMap;

use register_kernel::union::{UnionError, union};

use crate::CASES;
use crate::support::{Rng, check};

type Entries = Vec<(u8, u8)>;

/// A sorted map with few keys. Most values follow from the key, so that maps are often compatible.
fn random_map(rng: &mut Rng) -> Entries {
    let mut map = BTreeMap::new();
    for _ in 0..rng.below(7) {
        let key = rng.pick(&[0, 1, 2, 3, 4, 5, 6, 7]);
        let value = if rng.below(12) == 0 { 9 } else { key % 3 };
        map.insert(key, value);
    }
    map.into_iter().collect()
}

/// Entries in any order, with repeated keys.
fn random_entries(rng: &mut Rng) -> Entries {
    let entry = |rng: &mut Rng| (rng.byte() % 5, rng.byte() % 2);
    (0..rng.below(5)).map(|_| entry(rng)).collect()
}

/// The inputs without one of their entries.
fn smaller<const N: usize>(inputs: &[Entries; N]) -> Vec<[Entries; N]> {
    let mut variants = Vec::new();
    for input in 0..N {
        for skip in 0..inputs[input].len() {
            let mut variant = inputs.clone();
            variant[input].remove(skip);
            variants.push(variant);
        }
    }
    variants
}

/// The union as its definition says it, without a merge.
fn model(a: &Entries, b: &Entries) -> Result<Entries, UnionError<u8>> {
    let unsorted =
        |entries: &Entries| (1..entries.len()).any(|at| entries[at].0 <= entries[at - 1].0);
    if unsorted(a) {
        return Err(UnionError::Unsorted { second: false });
    }
    if unsorted(b) {
        return Err(UnionError::Unsorted { second: true });
    }
    let differs = |entry: &&(u8, u8)| {
        b.iter()
            .any(|other| other.0 == entry.0 && other.1 != entry.1)
    };
    if let Some(entry) = a.iter().filter(differs).min() {
        return Err(UnionError::Conflict(entry.0));
    }
    let mut all = [a.as_slice(), b.as_slice()].concat();
    all.sort();
    all.dedup();
    Ok(all)
}

// REQ-LEDGER-002, REQ-VER-002
#[test]
fn k3_union_is_commutative_associative_and_idempotent() {
    let (mut merged, mut conflicts) = (0, 0);
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let maps = [random_map(rng), random_map(rng), random_map(rng)];
        check(seed, maps.clone(), smaller, |[a, b, c]| {
            let left = union(a, b).and_then(|ab| union(&ab, c));
            let right = union(b, c).and_then(|bc| union(a, &bc));
            union(a, b) == union(b, a)
                && union(a, a).as_ref() == Ok(a)
                // Which conflict is found first depends on the order; that there is one does not.
                && left.ok() == right.ok()
                // Merging again what is already there changes nothing.
                && union(a, b).ok().is_none_or(|ab| union(&ab, b) == Ok(ab))
        });
        let [a, b, c] = maps;
        match union(&a, &b).and_then(|ab| union(&ab, &c)) {
            Ok(_) => merged += 1,
            Err(_) => conflicts += 1,
        }
    }
    assert!(merged > 1_000 && conflicts > 1_000, "{merged}, {conflicts}");
}

// REQ-LEDGER-002, REQ-VER-002
#[test]
fn k3_union_has_every_entry_and_no_other() {
    let mut conflicts = 0;
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let maps = [random_map(rng), random_map(rng)];
        check(seed, maps.clone(), smaller, |[a, b]| match union(a, b) {
            Ok(all) => {
                all.windows(2).all(|pair| pair[0].0 < pair[1].0)
                    && a.iter().chain(b).all(|entry| all.contains(entry))
                    && all
                        .iter()
                        .all(|entry| a.contains(entry) || b.contains(entry))
                    && model(a, b) == Ok(all)
            }
            conflict => conflict == model(a, b),
        });
        conflicts += u32::from(union(&maps[0], &maps[1]).is_err());
    }
    assert!(conflicts > 1_000, "only {conflicts} conflicts");
}

// REQ-LEDGER-002, REQ-NFR-008, REQ-VER-002
#[test]
fn k3_entries_in_any_order_are_judged_like_the_model() {
    let mut unsorted = [0, 0];
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let maps = [random_entries(rng), random_entries(rng)];
        check(seed, maps.clone(), smaller, |[a, b]| {
            union(a, b) == model(a, b)
        });
        if let Err(UnionError::Unsorted { second }) = union(&maps[0], &maps[1]) {
            unsorted[usize::from(second)] += 1;
        }
    }
    assert!(unsorted.iter().all(|&count| count > 1_000), "{unsorted:?}");
}
