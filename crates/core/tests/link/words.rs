//! The words of an output that can be the start of a commit ID.

use std::time::{Duration, Instant};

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

// REQ-LINK-007 (FORMATS section 6): the words of a state file are those of an output, or nothing.
#[test]
fn words_are_read_back_only_as_an_output_gives_them() {
    let of_output = HexWords::of("3F78685 1234567 abcdef0123");
    let read = HexWords::from_words(["1234567", "3f78685", "abcdef0123"]);
    assert_eq!(read, Some(of_output));
    assert_eq!(HexWords::from_words([]), Some(HexWords::default()));
    let digits = |count| "a".repeat(count);
    for (count, is_word) in [(0, false), (6, false), (7, true), (64, true), (65, false)] {
        let word = digits(count);
        let read = HexWords::from_words([word.as_str()]);
        assert_eq!(read.map(|words| words.count()), is_word.then_some(1));
    }
    let refused: [&[&str]; 5] = [
        &["1234567", "1234567"],
        &["abcdef0", "1234567"],
        &["ABCDEF0"],
        &["123456g"],
        &["1234567 abcdef0"],
    ];
    for words in refused {
        assert_eq!(HexWords::from_words(words.iter().copied()), None);
    }
    let many: Vec<String> = (0..=HexWords::MAX)
        .map(|word| format!("{word:07x}"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let most = HexWords::from_words(many[1..].iter().copied()).unwrap();
    assert_eq!((most.count(), most.is_cut()), (HexWords::MAX, false));
    assert_eq!(HexWords::from_words(many), None);
}

// REQ-LINK-007 (ARCHITECTURE section 5.2, row `tool-commit`): the line that Git prints for a new commit.
#[test]
fn a_line_that_git_prints_for_a_new_commit_is_known() {
    let whole = format!("[main {}] x", "a".repeat(64));
    let lines = [
        "[main 3f78685] x",
        "[main (root-commit) 3f78685] x",
        "[detached HEAD 3f78685] x",
        "[detached HEAD (root-commit) 3f78685] x",
        "[feature/a-b 3f78685abc] x",
        "[main 3f78685] fix [x]",
        "[main 3F78685] x",
        "[main 3f78685] ",
        "[main 3f78685]",
        // Git translates the words in the brackets, and the name of a branch can have these signs.
        "[main (commit racine) 3f78685] x",
        "[a]b 3f78685] x",
        "[detached 3f78685] x",
        "[é(x) 3f78685] x",
        &whole,
    ];
    for line in lines {
        for output in [
            line.to_string(),
            format!("{line}\n 1 file changed\n"),
            format!("a hook ran\r\n{line}\r\nok"),
        ] {
            assert!(HexWords::of(&output).names_commits(), "{output:?}");
        }
    }
    let longer = format!("[main {}] x", "a".repeat(65));
    let others = [
        "",
        "\n",
        "[",
        "[]",
        "[main]",
        "[main] x",
        "[main ] x",
        "[main 3f7868] x",
        "[main 3f7868g] x",
        "[main 3f78685g] x",
        "[main 3f78685 x",
        "[main 3f78685",
        "[main 3f78685 ] x",
        "[main  3f78685] x",
        "[main -> 3f78685] x",
        "[main é3f78685] x",
        "[3f78685] x",
        "[ 3f78685] x",
        "[detached HEAD] 3f78685",
        "[main (root-commit)3f78685] x",
        "[main (root-commit 3f78685] x",
        "[main () (x) 3f78685] x",
        "main 3f78685] x",
        // Only later in the line.
        " [main 3f78685] x",
        "ok [main 3f78685] x",
        "* 1234567 [main 3f78685] x",
        // Over two lines.
        "[main\n3f78685] x",
        "[main 3f78685\n] x",
        "Updating 1234567..3f78685",
        &longer,
    ];
    for output in others {
        assert!(!HexWords::of(output).names_commits(), "{output:?}");
    }
}

// REQ-LINK-007 (ARCHITECTURE section 5.2, row `tool-commit`): an ID has 7 to 64 digits. A line with fewer or more is none of
// Git's, and does not take away what Git's own line beside it says. (Alone it says nothing in any case, because its digits
// are not among the words, so only an output with both lines shows the limits.)
#[test]
fn a_line_with_too_few_or_too_many_digits_is_not_one_of_git() {
    let digits = |count| "a".repeat(count);
    for (count, is_line) in [(1, false), (6, false), (7, true), (64, true), (65, false)] {
        let line = format!("[main {}] x", digits(count));
        assert_eq!(HexWords::of(&line).names_commits(), is_line, "{count}");
        for output in [
            format!("{line}\n[main 3f78685] x"),
            format!("[main 3f78685] x\n{line}"),
        ] {
            let words = HexWords::of(&output);
            assert!(words.names_commits(), "{count}");
            assert_eq!(words.count(), 1 + usize::from(is_line), "{count}");
        }
    }
}

// REQ-LINK-007 (ARCHITECTURE section 5.2, row `tool-commit`): what a hook of the project prints beside Git's own line does not
// hide it.
#[test]
fn a_numbered_step_of_a_hook_is_no_commit() {
    let output = "[step 3] building\n[main 3f78685] x\n 1 file changed\n";
    assert!(HexWords::of(output).names_commits());
    assert_eq!(of(output), ["3f78685"]);
}

// REQ-LINK-007: what a call says of the commits that it made holds only while every one of them is among the words.
#[test]
fn an_id_that_was_left_out_leaves_the_commits_open() {
    let filled = |count: usize| -> String {
        let words = (0..count).map(|number| format!("{number:07x} "));
        words.collect::<String>() + "\n"
    };
    let (one, two) = ("[main 3f78685] x\n", "[main ABCDEF0] x\n");
    let cases = [
        (one.to_string() + two, true),
        (filled(4095) + one, true),
        (filled(4096) + one, false),
        (filled(4095) + one + two, false),
        (filled(4095) + one + one, true),
        // Its ID came before the list was full.
        (one.to_string() + &filled(4096), true),
        (one.to_string() + &filled(4096) + two, false),
        // It is one of the words that are there already.
        (filled(4097) + "[main 0000fff] x", true),
    ];
    for (number, (output, expected)) in cases.iter().enumerate() {
        let words = HexWords::of(output);
        assert_eq!(words.names_commits(), *expected, "{number}");
    }
}

// REQ-LINK-007 (FORMATS section 6): words that are read back name commits only when the file says so, and without a word
// there is no commit to name.
#[test]
fn words_that_name_commits_are_read_back() {
    let read = HexWords::from_words(["3f78685"]).unwrap();
    assert!(!read.names_commits());
    let named = read.naming_commits();
    assert_eq!(named, Some(HexWords::of("[main 3f78685] x")));
    assert_ne!(named, Some(HexWords::of("3f78685")));
    assert_eq!(HexWords::default().naming_commits(), None);
}

// REQ-NFR-004: the time grows with the length of the output, not with its square.
#[test]
fn the_lines_of_mebibytes_are_read_in_one_pass() {
    let start = Instant::now();
    for part in ["[", "[main ", "[main (", "[main\n", "[main (x) 3f78685\n"] {
        let output = part.repeat((4 << 20) / part.len());
        assert!(!HexWords::of(&output).names_commits());
    }
    let lines = "[main 3f78685] x\n".repeat(1 << 18);
    assert!(HexWords::of(&lines).names_commits());
    assert!(start.elapsed() < Duration::from_secs(20));
}

// REQ-NFR-006
#[test]
fn debug_text_shows_the_number_of_words() {
    assert_eq!(format!("{:?}", HexWords::of("5ec2e75ec2e7")), "HexWords(1)");
}
