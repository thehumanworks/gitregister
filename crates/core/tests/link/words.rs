//! The words of an output that can be the start of a commit ID.

use register_core::link::HexWords;

fn of(output: &str) -> Vec<String> {
    HexWords::of(output).iter().map(str::to_string).collect()
}

// REQ-LINK-007 (ARCHITECTURE section 5.2, "Output"): 7 to 64 digits, and nothing else of the text.
#[test]
fn only_words_that_can_be_a_commit_id_are_kept() {
    let digits = |count| "a".repeat(count);
    let none: [&str; 0] = [];
    assert_eq!(of(""), none);
    assert_eq!(of("ok, nothing: 123456 abcdef"), none);
    assert_eq!(of("[main 3f78685] x"), ["3f78685"]);
    // FORMATS section 6: in small letters, sorted, and each once.
    assert_eq!(of("ABCdef0123\n3F78685"), ["3f78685", "abcdef0123"]);
    assert_eq!(
        of("3f78685 1234567 3F78685 1234567"),
        ["1234567", "3f78685"]
    );
    assert_eq!(
        HexWords::of("1234567 abcdef0"),
        HexWords::of("ABCDEF0 1234567, abcdef0")
    );
    assert_eq!(of("1234567..89abcde"), ["1234567", "89abcde"]);
    // A run counts, also inside what a person would call a word.
    assert_eq!(of("g1234567g feedback"), ["1234567", "feedbac"]);
    assert_eq!(of("é1234567é"), ["1234567"]);
    for (count, kept) in [(6, false), (7, true), (40, true), (64, true), (65, false)] {
        assert_eq!(of(&digits(count)).len(), usize::from(kept), "{count}");
    }
}

// REQ-NFR-008: an output of megabytes can be nothing but such words.
#[test]
fn an_output_has_a_bounded_number_of_words() {
    let output = |count: usize| -> String {
        let words = (0..count).map(|number| format!("{number:07x} "));
        words.collect()
    };
    let whole = HexWords::of(&output(HexWords::MAX));
    assert_eq!((whole.iter().count(), whole.is_cut()), (4096, false));
    let more = HexWords::of(&output(HexWords::MAX + 1));
    assert_eq!((more.iter().count(), more.is_cut()), (4096, true));
    assert!(whole.iter().eq(more.iter()));
    assert!(whole.iter().next() == Some("0000000") && whole.iter().last() == Some("0000fff"));
    assert_ne!(whole, more);
    // Only different words count, also when the list is full.
    let repeated = HexWords::of(&output(HexWords::MAX).repeat(2));
    assert_eq!(repeated, whole);
    // The words that come first in the output are the ones that stay.
    let later = HexWords::of(&(output(HexWords::MAX + 1) + "0000000"));
    assert_eq!(later, more);
    let backwards = HexWords::of(&("fffffff ".to_string() + &output(HexWords::MAX)));
    assert!(backwards.is_cut() && backwards.iter().last() == Some("fffffff"));
    assert!(backwards.iter().all(|word| word != "0000fff"));
}

// REQ-NFR-006
#[test]
fn debug_text_shows_the_number_of_words() {
    assert_eq!(format!("{:?}", HexWords::of("5ec2e75ec2e7")), "HexWords(1)");
}
