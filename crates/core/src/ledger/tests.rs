//! What only a damaged ledger can show, which no public function builds.

use super::{Ledger, MergeError, Stored};

fn damaged(files: &[(&str, &str)]) -> Ledger {
    let stored = |text: &str| Stored::Unknown {
        t: "note".to_string(),
        v: 1,
        key: None,
        bytes: text.as_bytes().to_vec(),
    };
    let records = files
        .iter()
        .map(|(path, text)| (path.to_string(), stored(text)));
    Ledger {
        records: records.collect(),
    }
}

// REQ-LEDGER-002
#[test]
fn a_merge_reports_the_first_path_with_two_contents() {
    let ours = damaged(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let theirs = damaged(&[("a", "1"), ("b", "x"), ("c", "y")]);
    let conflict = MergeError::Conflict("b".to_string());
    assert_eq!(ours.merge(&theirs), Err(conflict.clone()));
    assert_eq!(theirs.merge(&ours), Err(conflict));
}

// REQ-LEDGER-001
#[test]
fn a_ledger_with_other_bytes_at_a_path_does_not_extend() {
    let parent = damaged(&[("a", "1"), ("b", "2"), ("c", "3")]);
    let changed = damaged(&[("a", "1"), ("b", "x"), ("c", "y"), ("d", "4")]);
    assert_eq!(changed.extends(&parent), Err("b".to_string()));
}

// REQ-NFR-008
#[test]
fn a_merge_error_shows_the_path_without_control_characters() {
    let shown = MergeError::Conflict("a\u{1b}[2J".to_string()).to_string();
    assert!(shown.contains(r"a\u{1b}[2J") && !shown.contains('\u{1b}'));
    assert!(shown.contains("git register verify"), "{shown}");
    assert!(MergeError::Unsorted.to_string().contains("report"));
}
