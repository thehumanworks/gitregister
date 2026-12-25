//! Which commits the messages of a reflog give to a rebase of Git (ARCHITECTURE section 5.4).

use register_core::drain::Reflog;
use register_core::ids::CommitId;

use crate::events::commit_id;

fn id(number: usize) -> CommitId {
    commit_id('d', number)
}

// REQ-LINEAGE-001: the messages that Git 2.34 and 2.56 write, and some that nobody writes. Each is alone, or before or after one of a
// step of a rebase for the same commit. Whatever is no step says that `HEAD` stood on the commit otherwise too.
#[test]
fn the_text_before_the_first_colon_says_whether_it_was_a_step() {
    let cases: [(&[u8], bool); 44] = [
        (b"rebase (pick): one", true),
        (b"rebase (fixup): one", true),
        (b"rebase (squash): one", true),
        (b"rebase (reword): one", true),
        (b"rebase (edit): one", true),
        (b"rebase (merge): one", true),
        (b"rebase (continue) (fixup): one", true),
        (b"rebase (skip) (fixup): one", true),
        (b"pull --rebase origin main (fixup): one", true),
        (b"my tool (fixup): one", true),
        (b"m\xff tool (pick): \xff\xfe", true),
        (b"rebase (fixup): commit: one", true),
        (b"commit: one", false),
        (b"commit (amend): one", false),
        (b"commit (merge): one", false),
        (b"commit (cherry-pick): one", false),
        (b"commit (initial): one", false),
        (b"commit (amend): (fixup): one", false),
        (b"commit: rebase (fixup): one", false),
        (b"commit (fixup): one", false),
        (b"rebase (continue): one", false),
        (b"rebase (continue): one (fixup): two", false),
        (b"rebase: one", false),
        (b"rebase: fast-forward", false),
        (b"rebase (start): checkout main", false),
        (b"rebase (finish): returning to refs/heads/main", false),
        (b"rebase (abort): returning to refs/heads/main", false),
        (b"rebase (reset): one", false),
        (b"rebase (exec): one", false),
        (b"my tool: one", false),
        (b"cherry-pick: one", false),
        (b"revert: one", false),
        (b"am: one", false),
        (b"checkout: moving from main to side", false),
        (b"reset: moving to HEAD~1", false),
        (b"branch: Reset to main", false),
        (b"committed: one", false),
        (b"rebase(fixup): one", false),
        (b"rebase (fixup) : one", false),
        (b"rebase (Fixup): one", false),
        // Without the colon and the space there is no such text.
        (b"rebase (fixup):", false),
        (b"rebase (fixup)", false),
        (b"commit", false),
        (b"", false),
    ];
    for (message, expected) in cases {
        let line = |message: &[u8]| [id(1).as_str().as_bytes(), b" ", message, b"\n"].concat();
        let is_of_rebase = |printed: &[u8]| Reflog::parse(printed).is_of_rebase(&id(1));
        let what = String::from_utf8_lossy(message);
        assert_eq!(is_of_rebase(&line(message)), expected, "{what}");
        let step = line(b"rebase (pick): one");
        for both in [[line(message), step.clone()], [step, line(message)]] {
            assert_eq!(is_of_rebase(&both.concat()), expected, "{what}");
        }
    }
}

// REQ-LINEAGE-001: each line is for its own commit, in both object formats, and one that is no entry changes nothing.
#[test]
fn a_line_that_is_no_entry_says_nothing() {
    let long = CommitId::new(&"e".repeat(64)).unwrap();
    let (one, two) = (id(1), id(2));
    let printed = [
        "no entry\n\n \n",
        &format!("{} rebase (fixup): one\n", &one.as_str()[..39]),
        &format!("{}\n", one.as_str()),
        &format!("{}  rebase (pick)\n", one.as_str()),
        &format!("{} rebase (pick): two\n", two.as_str()),
        // The last line can lack its end.
        &format!("{} rebase (fixup): long", long.as_str()),
    ];
    let reflog = Reflog::parse(printed.concat().as_bytes());
    let found = [&one, &two, &long].map(|commit| reflog.is_of_rebase(commit));
    assert_eq!(found, [false, true, true]);
    assert_eq!(Reflog::parse(b""), Reflog::default());
    // An entry without a message is one, and no step.
    let bare = format!("{0} rebase (pick): two\n{0}\n", two.as_str());
    assert!(!Reflog::parse(bare.as_bytes()).is_of_rebase(&two));
    // What it keeps can be printed: nothing of a message is in it.
    assert!(!format!("{reflog:?}").contains("long"));
}
