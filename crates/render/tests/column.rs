//! The sessions column of `log`.

use register_render::terminal::{Sessions, sessions_column};

/// How wide the column is, stated here again.
const WIDTH: usize = 22;

// REQ-QUERY-002: the number of linked sessions and their agents, a mark for those that are only named, and a dash for none.
#[test]
fn the_column_in_every_case() {
    let one = ["codex"];
    let two = ["claude-code", "codex"];
    let long = ["a-kind-with-a-long-name", "codex"];
    let cases: [(usize, &[&str], usize, bool, &str); 15] = [
        (0, &[], 0, false, "-"),
        (0, &[], 1, false, "~1"),
        (0, &[], 64, false, "~64"),
        (0, &[], 0, true, "?"),
        (0, &[], 64, true, "~64 ?"),
        (1, &one, 0, false, "1 codex"),
        (3, &one, 2, true, "3 codex ~2 ?"),
        (2, &two, 0, false, "2 claude-code, codex"),
        // The kinds are cut, and nothing else is.
        (2, &two, 1, false, "2 claude-code, cod… ~1"),
        (2, &two, 0, true, "2 claude-code, codex ?"),
        (1000, &two, 64, true, "1000 claude-cod… ~64 ?"),
        (2, &long, 0, false, "2 a-kind-with-a-long-…"),
        (
            123_456_789,
            &two,
            12_345_678,
            false,
            "123456789 c… ~12345678",
        ),
        // No room for a kind and the mark that it is cut.
        (
            123_456_789,
            &two,
            123_456_789,
            false,
            "123456789 ~123456789",
        ),
        (
            1_234_567_890_123,
            &two,
            1_234_567_890_123,
            false,
            "1234567890123 ~1234567890123",
        ),
    ];
    for (linked, kinds, named, may_be_incomplete, expected) in cases {
        let column = sessions_column(&Sessions {
            linked,
            kinds,
            named,
            may_be_incomplete,
        });
        assert_eq!(column.as_str().trim_end(), expected);
        let width = column.as_str().chars().count();
        assert_eq!(width, WIDTH.max(expected.chars().count()), "{expected}");
    }
}

// REQ-QUERY-002: the column has one width whatever the kinds and small numbers are, and a kind is there whole or marked.
#[test]
fn the_width_is_fixed() {
    for length in 0..40 {
        let kind = "k".repeat(length);
        for (linked, named) in [(1, 0), (12, 0), (1, 1), (12, 34), (123, 64)] {
            for may_be_incomplete in [false, true] {
                let column = sessions_column(&Sessions {
                    linked,
                    kinds: &[&kind],
                    named,
                    may_be_incomplete,
                });
                let column = column.as_str();
                assert_eq!(column.chars().count(), WIDTH, "{column}");
                let shown = column.matches('k').count();
                assert_eq!(shown == length, !column.contains('…'), "{column}");
            }
        }
    }
}

// REQ-NFR-008: the name of a kind comes from a record.
#[test]
fn a_kind_is_escaped() {
    let column = sessions_column(&Sessions {
        linked: 1,
        kinds: &["a\u{1b}[2J"],
        named: 0,
        may_be_incomplete: false,
    });
    assert_eq!(column.as_str().trim_end(), "1 a\\u{1b}[2J");
}
