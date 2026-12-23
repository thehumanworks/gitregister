//! The behaviour of `register_kernel::union` (kernel property K3 of ARCHITECTURE section 8.3), by example.

use register_kernel::union::{UnionError, union};

const VECTORS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/spec/vectors/union.txt"
));

type Map = Vec<(String, String)>;

/// The map that `k=v,k=v` or `-` stands for.
fn map(field: &str) -> Map {
    if field == "-" {
        return vec![];
    }
    let entry = |entry: &str| {
        let (key, value) = entry.split_once('=').unwrap();
        (key.to_string(), value.to_string())
    };
    field.split(',').map(entry).collect()
}

// REQ-LEDGER-002
#[test]
fn union_vectors_give_their_result() {
    let mut count = 0;
    for line in VECTORS.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split(' ').collect();
        let [a, b, outcome, result] = fields[..] else {
            panic!("not a vector: {line}");
        };
        let expected = match outcome {
            "ok" => Ok(map(result)),
            "conflict" => Err(UnionError::Conflict(result.to_string())),
            _ => panic!("not a vector: {line}"),
        };
        assert_eq!(union(&map(a), &map(b)), expected, "{line}");
        assert_eq!(union(&map(b), &map(a)), expected, "{line}, swapped");
        count += 1;
    }
    assert_eq!(count, 5, "vectors read");
}

// REQ-LEDGER-002
#[test]
fn unsorted_input_is_refused_before_anything_else() {
    let sorted: &[(u8, u8)] = &[(1, 0), (2, 0)];
    let falling: &[(u8, u8)] = &[(2, 0), (1, 0)];
    let repeated: &[(u8, u8)] = &[(1, 0), (1, 0)];
    // Conflicts with `sorted` at its first key and is out of order after that.
    let late: &[(u8, u8)] = &[(1, 9), (3, 0), (3, 0)];
    let first = Err(UnionError::Unsorted { second: false });
    let second = Err(UnionError::Unsorted { second: true });
    let cases = [
        (falling, sorted, &first),
        (repeated, sorted, &first),
        (late, sorted, &first),
        (falling, repeated, &first),
        (falling, &[], &first),
        (sorted, falling, &second),
        (sorted, repeated, &second),
        (sorted, late, &second),
        (&[], repeated, &second),
    ];
    for (a, b, expected) in cases {
        assert_eq!(&union(a, b), expected, "{a:?} and {b:?}");
    }
}

// REQ-LEDGER-002
#[test]
fn the_smallest_conflicting_key_is_named() {
    let a = [(1, 'a'), (2, 'a'), (3, 'a'), (4, 'a')];
    let b = [(0, 'b'), (2, 'a'), (3, 'b'), (4, 'b')];
    assert_eq!(union(&a, &b), Err(UnionError::Conflict(3)));
}

// REQ-LEDGER-002
#[test]
fn an_error_says_what_is_wrong_with_which_map() {
    let unsorted = |second| UnionError::<&str>::Unsorted { second }.to_string();
    let first = unsorted(false);
    assert!(first.contains("the first map is not sorted"), "{first}");
    let second = unsorted(true);
    assert!(second.contains("the second map is not sorted"), "{second}");
    let conflict = UnionError::Conflict("a/b").to_string();
    assert!(conflict.contains("different values"), "{conflict}");
    assert!(conflict.contains("the key \"a/b\","), "{conflict}");
    // A key can come from a tree that anybody wrote, and the message goes to a terminal.
    let hostile = UnionError::Conflict("a\u{1b}[2J\nb\u{202e}").to_string();
    let is_plain = hostile.chars().all(|c| c == ' ' || c.is_ascii_graphic());
    assert!(is_plain, "{hostile:?}");
}

// REQ-LEDGER-002
#[test]
fn a_union_error_is_an_error_of_std() {
    let error: Box<dyn std::error::Error> = Box::new(UnionError::Conflict("a/b"));
    assert_eq!(error.to_string(), UnionError::Conflict("a/b").to_string());
}
