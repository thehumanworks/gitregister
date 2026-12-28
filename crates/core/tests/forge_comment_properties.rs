//! The decisions of `forge comment` against a small forge, with the steps and the faults of the model
//! `verification/models/comment/Comment.tla` (ARCHITECTURE section 5.11, "The protocol"; DECISIONS D69, D91
//! and D95).

mod small_forge;
mod support;

use register_core::forge::comments::{Comment, read_comments};
use register_core::forge::keeping::{Action, Bounds, Next, Page, Write, begin};
use register_core::forge::way::Way;
use register_core::record::Forge;
use small_forge::texts::{
    ENTRIES, Knows, OF_A_LATER_COMMIT, Records, SESSION, Text, VOID, edited, made, own, with,
};
use small_forge::{CLONES, Field, ME, OTHER, World, account, hidden, posted};
use support::{Rng, check};

const SIZE: usize = 60;
const CASES: u64 = 4_000;

/// The steps of a sequence, as numbers. The first says how it begins.
fn choices(rng: &mut Rng, size: usize) -> Vec<u64> {
    let steps = 1 + rng.below(size + 1);
    (0..=steps).map(|_| rng.next()).collect()
}

/// Runs generated sequences from a field that `starts` changes, and gives what is there after the last run has ended. What
/// holds for a single write is checked at every one.
fn after_all_from(world: World, starts: impl Fn(&mut Field), holds: impl Fn(&mut Field) -> bool) {
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(world, choices[0]);
        starts(&mut field);
        field.look_again();
        for choice in &choices[1..] {
            field.one_step(*choice);
        }
        field.finish();
        holds(&mut field)
    });
}

fn after_all(world: World, holds: impl Fn(&mut Field) -> bool) {
    after_all_from(world, |_| {}, holds);
}

const CALM: World = World {
    trouble: false,
    overlap: true,
    holds: false,
    loses: true,
};
const ANYTHING: World = World {
    trouble: true,
    ..CALM
};
const ONE_BY_ONE: World = World {
    overlap: false,
    ..CALM
};
/// The same, with a session that a clone can hold back.
const WITH_HELD: World = World {
    holds: true,
    ..ONE_BY_ONE
};
const ANYTHING_WITH_HELD: World = World {
    holds: true,
    ..ANYTHING
};

/// How many comments an account has, when that is not more than it may have. A run that found the newer text in a second one
/// leaves two.
fn has_one(field: &Field, account: u64) -> bool {
    let count = field.ours(account).len();
    count == 1 || (count == 2 && field.left_two.contains(&account))
}

// REQ-FORGE-001, REQ-FORGE-002: also when runs are at work at once.
// model: Comment.OneCommentInTheEnd
#[test]
fn one_comment_in_the_end() {
    for world in [CALM, ONE_BY_ONE] {
        after_all(world, |field| {
            // The one of the other account can be from before.
            let is_one = |one| field.ours(one).is_empty() || has_one(field, one);
            is_one(ME) && is_one(OTHER)
        });
    }
}

// REQ-FORGE-001, REQ-FORGE-002
// model: Comment.ACommentIsThere
#[test]
fn a_comment_is_there() {
    for world in [CALM, ONE_BY_ONE] {
        after_all(world, |field| {
            for clone in 0..CLONES {
                field.begins(clone);
                field.finish();
            }
            has_one(field, ME) && has_one(field, OTHER)
        });
        after_all(world, |field| {
            // Whatever clone ran, there is a comment of its account.
            let mut ended = field.ended.iter();
            ended.all(|(clone, _)| !field.ours(account(*clone)).is_empty())
        });
    }
}

/// Whether the newest text of an account is not older than that of any run that ended.
///
/// A text that was taken off, because it showed something that only one clone has, can have had more records than what is left.
/// Another clone may have left its own text out for it, and that waits for the next run of a clone with its records. So nothing
/// is said of a run of another clone that had ended by then, when its text has a record that the clone which took the text off
/// lacks, and of the rest not what has to go.
fn has_the_last_word(field: &Field, account_of: u64) -> bool {
    let there = field.texts(account_of);
    let waits = |at: usize, clone: usize, text: Text| {
        let mut taken_off = field.taken_off.iter();
        taken_off.any(|(one, by, had)| {
            let is_before = *one != clone && account(*one) == account_of && at < *by;
            is_before && text.records & !had != 0
        })
    };
    let ended = field.ended.iter().enumerate();
    let mut ended = ended
        .filter(|(at, (clone, text))| account(*clone) == account_of && !waits(*at, *clone, *text));
    ended.all(|(_, (_, text))| {
        let mut text = *text;
        for clone in 0..CLONES {
            if text.shows() & field.knows(clone).alone() != 0 {
                let records = text.records;
                let holds = true;
                text.records = Knows {
                    records,
                    holds,
                    ..field.knows(clone)
                }
                .counted(text.list);
            }
        }
        there.values().any(|one| !one.is_older_than(text))
    })
}

/// Each of two clones has links and an entry of its own of the session that it can hold back.
fn has_grown_apart(field: &mut Field) {
    for clone in [0, 1] {
        let session = own(clone) & SESSION;
        if field.page != clone + 1 {
            field.records[clone] |= session;
        }
    }
    // An entry can be at the remote for the sake of a commit that is not of this request.
    if field.page == 3 {
        field.shared = field.records[0] & ENTRIES;
    }
}

/// What a field has when a sequence begins.
type Start = fn(&mut Field);

/// A clone has posted a comment with a link that only it has, and holds the session back now.
fn has_shown_its_own(field: &mut Field) {
    shows_and_holds(field, 1 << 4);
}

/// The same with an entry: the remote has the link of the line.
fn has_shown_its_entry(field: &mut Field) {
    field.shared = 1 << 4;
    shows_and_holds(field, 1 << 4 | 1 << 6);
}

/// What the first clone has of the session is `records` alone, and its comment for the first list shows it.
fn shows_and_holds(field: &mut Field, records: Records) -> u64 {
    field.records[0] &= !(SESSION | VOID);
    field.records[0] |= records;
    let id = field.post(posted(ME, made(1, field.knows(0)).body));
    field.holds[0] = true;
    id
}

/// Then a push took the first commit away, and another clone has posted a second comment, which is newer than what the first
/// clone will have to say.
fn has_shown_what_left(field: &mut Field) {
    has_shown_its_own(field);
    is_pushed(field);
}

fn has_shown_its_entry_before_a_push(field: &mut Field) {
    has_shown_its_entry(field);
    is_pushed(field);
}

fn is_pushed(field: &mut Field) {
    field.list = 3;
    field.records[0] &= !OF_A_LATER_COMMIT;
    field.post(posted(ME, made(3, with(OF_A_LATER_COMMIT)).body));
}

/// A person changed the comment of the first clone before that, and what the clone showed is still there.
fn has_shown_it_in_a_changed_text(field: &mut Field) {
    let id = shows_and_holds(field, 1 << 4);
    let body = field.ours(ME)[&id].to_string();
    field.changes(id, Some(edited(&body, 2 + field.page % 2)));
    is_pushed(field);
}

// REQ-FORGE-001, REQ-FORGE-002: a session that was withdrawn does not come back, also when a clone holds a session back.
// model: Comment.TheLastRunWins
#[test]
fn the_last_run_wins() {
    let starts: [(World, Start); 7] = [
        (ONE_BY_ONE, |_| {}),
        (WITH_HELD, has_grown_apart),
        (WITH_HELD, has_shown_its_own),
        (WITH_HELD, has_shown_its_entry),
        (WITH_HELD, has_shown_what_left),
        (WITH_HELD, has_shown_its_entry_before_a_push),
        (WITH_HELD, has_shown_it_in_a_changed_text),
    ];
    for (world, starts) in starts {
        after_all_from(world, starts, |field| {
            for clone in [1, 0, 1, 2] {
                field.begins(clone);
                field.finish();
                assert!(has_the_last_word(field, ME) && has_the_last_word(field, OTHER));
            }
            true
        });
        // After every run of a sequence, too.
        check(CASES, SIZE, choices, |choices: &Vec<u64>| {
            let mut field = Field::new(world, choices[0]);
            starts(&mut field);
            for choice in &choices[1..] {
                field.one_step(*choice);
                if field.runs.iter().all(Option::is_none) {
                    assert!(has_the_last_word(&field, ME) && has_the_last_word(&field, OTHER));
                }
            }
            true
        });
    }
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong.
// model: Comment.ANewerTextIsLeft
#[test]
fn a_newer_text_is_left() {
    after_all(ANYTHING, |_| true);
    after_all(ANYTHING_WITH_HELD, |_| true);
    // A run says so, and says what it found. Two ledgers can have as many records and other ones.
    for (there, own, action) in [
        (0b1011, 0b0001, Action::Left),
        (0b1001, 0b0011, Action::Left),
        (0b0011, 0b0011, Action::Unchanged),
        (0b0001, 0b1010, Action::Replaced),
    ] {
        let mut field = Field::new(ONE_BY_ONE, 0);
        let id = field.post(posted(ME, made(1, with(there)).body));
        let end = field.runs_with(ME, with(own));
        assert_eq!((end.action, end.deleted), (action, 0));
        let found = end.found.unwrap();
        let records = found.mark.stamp.unwrap().records();
        assert_eq!((found.id, records), (id, u64::from(there.count_ones())));
        assert_eq!(end.made.stamp.records(), u64::from(own.count_ones()));
    }
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong.
// model: Comment.UnchangedSendsNothing
#[test]
fn unchanged_sends_nothing() {
    after_all(ANYTHING, |field| {
        field.late.clear();
        field.runs_alone(0);
        let before = field.comments.clone();
        let end = field.runs_alone(0);
        assert!(matches!(end.action, Action::Unchanged | Action::Left));
        before == field.comments
    });
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong.
// model: Comment.ARunCreatesOnce
#[test]
fn a_run_creates_once() {
    after_all(ANYTHING, |_| true);
    // The comment that it created is deleted at once: the run ends, and says what it did. Or a person makes it theirs.
    for shown in [None, Some("mine now")] {
        let comments = |creates: usize| match shown {
            Some(body) if creates > 0 => vec![Comment {
                id: 7,
                author: Some(ME),
                is_system: false,
                body: body.to_string(),
            }],
            _ => Vec::new(),
        };
        let mut next = begin(ME, Bounds::OF_A_RUN);
        let mut creates = 0;
        let end = loop {
            next = match next {
                Next::Read(reading) => reading.read(Page {
                    comments: comments(creates),
                    has_next: None,
                }),
                // The one that is not shown yet still counts as the run wrote it.
                Next::Make(making) => making.made(made(1, with(creates as Records))),
                Next::Send(sending) if creates == 0 => {
                    assert_eq!(sending.write(), Write::Create);
                    creates += 1;
                    sending.answered(201, br#"{"id":7}"#).unwrap()
                }
                Next::Send(sending) => {
                    assert_eq!((shown, sending.write()), (None, Write::Replace(7)));
                    sending.answered(404, b"").unwrap()
                }
                Next::End(end) => break end,
                Next::Stop(stop) => panic!("{stop:?}"),
            };
        };
        assert_eq!((creates, end.action), (1, Action::Created));
        assert_eq!(end.is_listed, shown.is_some());
    }
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong. A comment of another account with the first line,
// one of the account without it, and one that the forge wrote in its name stay as they are.
// model: Comment.OnlyOursIsReplaced
#[test]
fn only_ours_is_replaced() {
    after_all(ANYTHING, |_| true);
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(CALM, choices[0] | 1);
        let before = field.comments[..3].to_vec();
        // Only the clones of the one account run.
        for choice in &choices[1..] {
            if (choice >> 16) as usize % CLONES + 1 < CLONES {
                field.one_step(*choice);
            }
        }
        field.finish();
        field.comments[..3] == before[..]
    });
}

// REQ-FORGE-001, REQ-FORGE-002: judged at the end of every run, whatever goes wrong.
// model: Comment.ReportedIsThere
#[test]
fn reported_is_there() {
    after_all(ANYTHING, |field| {
        field.late.clear();
        for clone in 0..CLONES {
            let end = field.runs_alone(clone);
            let ours = field.ours(account(clone));
            assert!(end.found.is_none_or(|found| ours.contains_key(&found.id)));
            assert!(!ours.is_empty());
        }
        true
    });
}

// REQ-FORGE-001, REQ-NFR-008: whatever the forge answers, a run lists five times at most and ends.
// model: Comment.EveryRunEnds
#[test]
fn every_run_ends() {
    after_all(ANYTHING, |_| true);
    let answers = |rng: &mut Rng, size| (*rng.pick(&[1, 2, 3]), choices(rng, size));
    check(CASES, 40, answers, |(page, choices)| {
        let bounds = Bounds {
            page: *page,
            pages: 4,
            listings: 5,
        };
        let mut answers = choices.iter().cycle().copied();
        let mut next = begin(ME, bounds);
        let (mut listings, mut creates, mut was_reading) = (0, 0, false);
        // Five listings of four pages there and four back, a text after each, and a write for each comment that a page had.
        for _ in 0..5 * (8 + 1 + 4 * page + 1) {
            let is_reading = matches!(next, Next::Read(_));
            listings += usize::from(is_reading && !was_reading);
            was_reading = is_reading;
            assert!(listings <= 5, "it lists too often");
            let mut answer = || answers.next().unwrap() >> 16;
            next = match next {
                Next::Read(reading) => {
                    let count = answer() % (*page as u64 + 1);
                    let comments = (0..count).map(|_| {
                        let one = answer();
                        let texts = [0b0, 0b11].map(|records| made(1, with(records)).body);
                        let other = [edited(&texts[1], one as usize & 1), "x".into()];
                        let texts = [texts, other].concat();
                        Comment {
                            id: 1 + one % 9,
                            author: [None, Some(ME), Some(ME), Some(OTHER)][one as usize / 9 % 4],
                            is_system: one / 36 % 5 == 0,
                            body: texts[one as usize / 180 % 4].clone(),
                        }
                    });
                    let comments = comments.collect();
                    let has_next = [None, Some(true), Some(false)][answer() as usize % 3];
                    reading.read(Page { comments, has_next })
                }
                Next::Make(making) => making.made(made(1 + answer() as usize % 2, with(1))),
                Next::Send(sending) => {
                    let write = sending.write();
                    creates += usize::from(write == Write::Create);
                    let done = match write {
                        Write::Create => (201, r#"{"id":5}"#.to_string()),
                        Write::Replace(id) => (200, format!(r#"{{"id":{id}}}"#)),
                        Write::Remove(_) => (204, String::new()),
                    };
                    let (status, body) = match answer() % 3 {
                        0 if write != Write::Create => (404, String::new()),
                        _ => done,
                    };
                    sending.answered(status, body.as_bytes()).unwrap()
                }
                Next::End(_) | Next::Stop(_) => return creates <= 1,
            };
        }
        false
    });
}

// REQ-FORGE-001, REQ-FORGE-002: after any sequence at all, one more run that nobody disturbs leaves one comment of its account,
// with a text that is not older than its own. A second one stays only for a newer text than the first has.
// model: Comment.OneCommentInTheEnd
// model: Comment.ACommentIsThere
// model: Comment.TheLastRunWins
#[test]
fn the_next_run_puts_everything_right() {
    after_all(ANYTHING, |field| {
        field.late.clear();
        let others = field.ours(OTHER).len();
        let mine = Text::read(&made(field.list, field.knows(0)).body);
        let end = field.runs_alone(0);
        let there = field.texts(ME);
        let first = there.values().next().unwrap();
        let mut later = there.values().skip(1);
        let is_said = match end.action {
            Action::Created => end.found.is_none(),
            _ => end.found.is_some_and(|found| there.contains_key(&found.id)),
        };
        end.stay.len() + 1 == there.len()
            && later.all(|one| one.list == field.list && one.number() > first.number())
            && there.values().any(|one| !one.is_older_than(mine))
            && field.ours(OTHER).len() == others
            && is_said
    });
}

// REQ-FORGE-001, REQ-FORGE-002: the list does not show the comment that a run has just created. The run counts it all the same,
// so it goes when another run was faster.
// model: Comment.OneCommentInTheEnd
#[test]
fn a_created_comment_that_is_not_shown_yet_counts() {
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(CALM, choices[0]);
        // Both have read the list when neither has created one.
        field.look_again();
        for clone in [0, 1] {
            field.begins(clone);
            while !matches!(&field.runs[clone], Some(run) if matches!(run.next, Next::Send(_))) {
                field.steps(clone, None);
            }
        }
        for choice in &choices[1..] {
            let clone = (choice >> 16) as usize % 2;
            match choice % 3 {
                0 => field.one_step(*choice),
                _ => field.steps(clone, field.just_created(clone)),
            }
            field.look_again();
        }
        field.finish();
        has_one(&field, ME)
    });
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 4: a person changes the text by hand and leaves both hidden lines. However
// many records they name, the next run puts its own text there, and deletes such a comment when it is a second one.
// model: Comment.NoEditStays
// model: Comment.TheLastRunWins
#[test]
fn an_edit_by_hand_does_not_stay() {
    let start = |rng: &mut Rng, _| [(); 3].map(|()| rng.next());
    check(CASES, SIZE, start, |[choice, there, more]| {
        let mut field = Field::new(ONE_BY_ONE, *choice);
        let texts = [there, more].map(|one| {
            let body = made(1, with(*one as Records & 0b1111)).body;
            match one >> 16 & 1 {
                0 => edited(&body, 1 + (one >> 17) as usize % 3),
                _ => body.replace("git register show", "git register purge"),
            }
        });
        for text in texts {
            field.post(posted(ME, text));
        }
        let end = field.runs_alone(0);
        let ours = field.ours(ME);
        (end.action, end.deleted, ours.len()) == (Action::Replaced, 1, 1)
            && ours.values().all(|body| **body == end.made.body)
    });
    // Beside a newer second comment it stays, but not with the digits of a session that the clone holds back and is alone with
    // a link or an entry of (DECISIONS D95 point 3).
    check(CASES, SIZE, start, |[choice, there, how]| {
        let mut field = Field::new(WITH_HELD, *choice);
        field.records[1] = 0b1111;
        let theirs = made(1, field.knows(1)).body;
        let shown = with(*there as Records & (SESSION | 0b11));
        let first = field.post(posted(ME, edited(&made(1, shown).body, *how as usize)));
        let second = field.post(posted(ME, theirs.clone()));
        field.records[0] &= !0b1111;
        field.holds[0] = true;
        let is_alone = field.knows(0).alone() & Text::read(field.ours(ME)[&first]).shows() != 0;
        let is_newer = Text::read(&theirs).number() > field.knows(0).counted(1).count_ones();
        if !is_newer {
            return true;
        }
        let end = field.runs_alone(0);
        let there = field.texts(ME);
        assert_eq!(there.keys().copied().collect::<Vec<_>>(), [first, second]);
        assert_eq!(there[&second], Text::read(&theirs));
        let action = if is_alone {
            Action::Replaced
        } else {
            Action::Left
        };
        (end.action, there[&first].is_changed) == (action, !is_alone)
    });
}

/// Fills the first page with comments that are not ours. One of them may not be read, so that the page is short.
fn fill_a_page(field: &mut Field) {
    field.says_next = true;
    field.comments.truncate(1);
    field.page = field.page.max(2);
    while field.comments.len() + 1 < field.page {
        field.post(posted(7, "x".to_string()));
    }
    field.post(hidden());
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 4: a forge leaves out of a page what the account may not read, and the
// comment on the page after it is found all the same.
// model: Comment.OneCommentInTheEnd
#[test]
fn a_short_page_is_not_the_end() {
    let starts = |field: &mut Field| {
        fill_a_page(field);
        field.post(posted(ME, made(1, with(0)).body));
    };
    after_all_from(ONE_BY_ONE, starts, |field| {
        field.runs_alone(0);
        has_one(field, ME) && field.ours(ME).contains_key(&(field.page as u64 + 1))
    });
}

// REQ-FORGE-001, REQ-FORGE-002: our comment is the first of a later page, and one before it is deleted while a run reads.
// model: Comment.OneCommentInTheEnd
#[test]
fn ours_on_a_later_page() {
    let starts = |field: &mut Field| {
        field.comments.truncate(1);
        while field.comments.len() < field.page {
            field.post(posted(7, "x".to_string()));
        }
        field.post(posted(ME, made(1, with(0)).body));
    };
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(ONE_BY_ONE, choices[0]);
        starts(&mut field);
        field.look_again();
        let (first, posted) = (field.page as u64 + 1, field.comments.len());
        field.begins(0);
        field.steps(0, None);
        for choice in &choices[1..] {
            match choice % 4 {
                0 => {
                    // The oldest that is not ours.
                    let at = field.comments.iter().position(Option::is_some).unwrap() as u64 + 1;
                    if at != first {
                        field.changes(at, None);
                    }
                }
                _ => field.steps(0, None),
            }
            field.look_again();
        }
        field.finish();
        let ours = field.ours(ME);
        // It was there all the time, so nothing was created.
        ours.len() == 1 && ours.contains_key(&first) && field.comments.len() == posted
    });
}

/// A field in which a run of the first clone has just created a comment and lists again.
fn has_created(field: &mut Field) -> u64 {
    field.begins(0);
    while field.ours(ME).is_empty() {
        field.look_again();
        field.steps(0, None);
    }
    field.look_again();
    *field.ours(ME).keys().next().unwrap()
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 1: another clone gives the comment that a run created a newer text, or a
// person edits it or makes it theirs, before the run has listed again. What the last page said of it counts, in both passes.
// model: Comment.OnlyOursIsReplaced
// model: Comment.ANewerTextIsLeft
#[test]
fn the_created_comment_changes() {
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(ANYTHING, choices[0]);
        let id = has_created(&mut field);
        for choice in &choices[1..] {
            let more = (choice >> 16) as usize;
            let body = field.ours(ME).get(&id).map(|body| body.to_string());
            match (choice % 9, body) {
                (0, Some(body)) => field.changes(id, Some(edited(&body, more / 9))),
                (1, Some(_)) => field.changes(id, Some("mine now".to_string())),
                (2, Some(_)) => {
                    let records = more as Records & own(1);
                    let body = made(field.list, with(records & 0b1111)).body;
                    field.perform(ME, Write::Replace(id), &body);
                }
                (3, _) => {
                    field.post(posted(7, "x".to_string()));
                }
                (4, _) => field.grows(0, more),
                // The list lags, and does not show what the last pass saw.
                (5, _) => field.steps(0, Some(id)),
                _ => field.steps(0, None),
            }
            field.look_again();
        }
        field.finish();
        true
    });
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 1. The seed is that of the audit of part A, where the run replaced the
// comment of a person: it had created the comment, another clone gave it a newer text, the run began to list, and then the
// person took it over.
// model: Comment.OnlyOursIsReplaced
#[test]
fn seed_128999_the_created_comment_is_taken_over() {
    // The person comes before the first pass, or between the two.
    for passes in 0..=1 {
        let mut field = Field::new(ANYTHING, 0);
        (field.page, field.records) = (1, [0b0001, 0b1011, 0]);
        let id = has_created(&mut field);
        field.runs_alone(1);
        assert_eq!(field.texts(ME)[&id].number(), 3);
        for _ in 0..2 * passes {
            field.steps(0, None);
        }
        field.changes(id, Some("mine now".to_string()));
        let (before, writes) = (field.comments.clone(), field.writes);
        // The run has more to say by now, so it would replace its own text.
        field.records[0] = 0b1111;
        field.finish();
        assert_eq!((&field.comments, field.writes), (&before, writes));
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 2: two runs at once left two comments, and the newer text is in the second.
// No later run loses it.
// model: Comment.TheLastRunWins
// model: Comment.ANewerTextIsLeft
#[test]
fn two_of_ours() {
    let start = |rng: &mut Rng, size| (rng.next() as Records, rng.next(), choices(rng, size));
    check(CASES, SIZE, start, |(texts, more, choices)| {
        let first = texts & 0b1111;
        let second = first | 1 << (more % 4);
        let mut field = Field::new(ONE_BY_ONE, choices[0]);
        field.post(posted(ME, made(1, with(first)).body));
        field.post(posted(ME, made(1, with(second)).body));
        let second = Text::read(&made(1, with(second)).body);
        field.look_again();
        for choice in &choices[1..] {
            field.one_step(*choice);
        }
        field.finish();
        for clone in [0, 1] {
            field.runs_alone(clone);
        }
        let there = field.texts(ME);
        let is_kept = there.values().any(|one| !one.is_older_than(second));
        is_kept && there.len() <= 2 && has_the_last_word(&field, ME)
    });
}

// REQ-FORGE-001, REQ-FORGE-002: somebody deletes the comment while the run makes its text, and the forge knows no such
// comment. The run looks again.
// model: Comment.ACommentIsThere
// model: Comment.ReportedIsThere
#[test]
fn a_comment_goes_away_before_the_replace() {
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(CALM, choices[0]);
        let id = field.post(posted(ME, made(1, with(0)).body));
        field.records[0] |= 1;
        field.look_again();
        field.begins(0);
        while !matches!(&field.runs[0], Some(run) if matches!(run.next, Next::Send(_))) {
            field.steps(0, None);
        }
        field.changes(id, None);
        field.look_again();
        for choice in &choices[1..] {
            field.one_step(*choice);
        }
        field.finish();
        !field.ours(ME).is_empty()
    });
}

/// What a clone holds back, no remote has, and a comment of its account shows.
fn shown_alone(field: &Field, clone: usize) -> Records {
    let texts = field.texts(account(clone));
    let shown = texts.values().fold(0, |all, text| all | text.shows());
    shown & field.knows(clone).alone()
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, DECISIONS D91 point 5 and D95: a session is held back after the comment showed it.
// The next run of that clone takes off what no remote has, whatever the numbers, whatever commits the request has by now, and
// also when a person changed the text.
// model: Comment.HeldIsTakenOff
// model: Comment.NoEditStays
#[test]
fn what_only_this_clone_knows_goes() {
    let starts: [Start; 5] = [
        has_shown_its_own,
        has_shown_its_entry,
        has_shown_what_left,
        has_shown_its_entry_before_a_push,
        has_shown_it_in_a_changed_text,
    ];
    for starts in starts {
        after_all_from(WITH_HELD, starts, |field| {
            field.runs_alone(0);
            shown_alone(field, 0) == 0
        });
    }
    for world in [WITH_HELD, ANYTHING_WITH_HELD] {
        after_all_from(world, has_grown_apart, |field| {
            field.late.clear();
            for clone in 0..CLONES {
                let end = field.runs_alone(clone);
                assert_eq!(shown_alone(field, clone), 0);
                let is_changed = |text: &Text| text.is_changed;
                let mut texts = field.texts(account(clone)).into_values();
                assert!(!texts.any(|text| is_changed(&text)) || !end.stay.is_empty());
            }
            true
        });
    }
}

/// A field for the named cases: one comment of a page, no other comment, and nothing recorded.
fn empty(world: World) -> Field {
    let mut field = Field::new(world, 0);
    field.records = [0; CLONES];
    field
}

/// The texts of the first account, in the order of their comments.
fn texts_of(field: &Field) -> Vec<Text> {
    field.texts(ME).into_values().collect()
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, DECISIONS D95 point 1: the audit's case A. The comment shows a link of a commit
// that a push took away, another clone has posted a newer one, and then the session is held back.
// model: Comment.HeldIsTakenOff
#[test]
fn a_link_of_a_commit_that_left_goes() {
    let mut field = empty(WITH_HELD);
    has_shown_what_left(&mut field);
    let before = texts_of(&field);
    assert_eq!((before.len(), before[0].shows()), (2, 1 << 4));
    let end = field.runs_alone(0);
    let after = texts_of(&field);
    assert_eq!((end.action, end.stay.len()), (Action::Replaced, 1));
    assert_eq!((after[0].list, after[0].shows()), (3, 0));
    assert_eq!(after[1], before[1]);
    // As the second comment it is deleted.
    let mut field = empty(WITH_HELD);
    is_pushed(&mut field);
    has_shown_its_own(&mut field);
    let end = field.runs_alone(0);
    assert_eq!((end.action, end.deleted), (Action::Left, 1));
    assert_eq!(texts_of(&field), before[1..]);
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, DECISIONS D95 point 2: the audit's case B. The message names the session, and only
// this clone has an entry of it. Afterwards the text is from no record, and a clone with one of its own is not refused.
// model: Comment.HeldIsTakenOff
#[test]
fn an_entry_that_only_this_clone_has_goes() {
    // The third number is the choice under which a message names the session.
    let mut field = Field::new(WITH_HELD, 1 << 14);
    field.records = [1 << 6, 0b10, 0];
    field.runs_alone(0);
    assert_eq!(texts_of(&field)[0].shows(), 1 << 6);
    field.holds[0] = true;
    let end = field.runs_alone(0);
    assert_eq!(
        (end.action, end.made.stamp.records()),
        (Action::Replaced, 0)
    );
    assert_eq!(texts_of(&field)[0].shows(), 0);
    let end = field.runs_alone(1);
    assert_eq!(
        (end.action, end.made.stamp.records()),
        (Action::Replaced, 1)
    );
    // When a remote has the entry, it stays.
    let mut field = Field::new(WITH_HELD, 1 << 14);
    field.records = [1 << 6, 0, 0];
    field.runs_alone(0);
    (field.holds[0], field.shared) = (true, 1 << 6);
    let end = field.runs_alone(0);
    assert_eq!((end.action, end.showing_held.len()), (Action::Left, 1));
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D95 point 2: the session went on in another clone, which has an entry of its own with
// the same provider and model and has not shared it either. Neither takes the other's text for its own.
// model: Comment.ANewerTextIsLeft
// model: Comment.ComesToRest
#[test]
fn another_clones_entry_is_left() {
    for (holds, first) in [([true, false], 1), ([true, true], 1), ([true, false], 0)] {
        let mut field = Field::new(WITH_HELD, 1 << 14);
        field.records = [1 << 6, 1 << 7, 0];
        field.runs_alone(first);
        field.holds = [holds[0], holds[1], false];
        // The one that wrote it takes its own away, when it holds the session back.
        for clone in [0, 1, 0, 1] {
            field.runs_alone(clone);
        }
        let writes = field.writes;
        let shows = texts_of(&field)[0].shows();
        assert_eq!(shows, if holds[1] { 0 } else { 1 << 7 });
        let end = field.runs_alone(0);
        let is_shown = !holds[1];
        assert_eq!(end.showing_held.len(), usize::from(is_shown));
        field.runs_alone(1);
        assert_eq!(field.writes, writes);
    }
}

// REQ-FORGE-001, DECISIONS D95 point 4: when the end of a run says that this clone lacks a record, the text that stays has one.
// model: Comment.ANewerTextIsLeft
#[test]
fn fetch_is_advised_only_when_a_record_is_missing() {
    let mut ways = [0; 3];
    for (world, starts) in [
        (ONE_BY_ONE, (|_| {}) as Start),
        (WITH_HELD, has_grown_apart),
        (WITH_HELD, has_shown_its_entry),
        (ANYTHING_WITH_HELD, has_grown_apart),
    ] {
        let ways = std::cell::RefCell::new(&mut ways);
        after_all_from(world, starts, |field| {
            field.late.clear();
            for clone in 0..CLONES {
                let end = field.runs_alone(clone);
                let Some((found, records)) = end.newest_left() else {
                    continue;
                };
                let text = field.texts(account(clone))[&found.id];
                assert_eq!(u64::from(text.number()), records);
                let lacks = text.records & !field.records[clone] != 0;
                let way = end.way_past(records);
                ways.borrow_mut()[way as usize] += 1;
                assert!(lacks || way != Way::Fetch, "{text:?}");
            }
            true
        });
    }
    assert!(ways.iter().all(|count| *count > 100), "{ways:?}");
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D95 point 4: a person does to the letter what the end of a run says. Who deletes
// the comments that are named and runs again comes to the text of this clone, or to a text with a record that it lacks, and no
// comment shows anything more of a session that it holds back.
// model: Comment.ACommentIsThere
#[test]
fn the_advice_to_delete_works() {
    let mut followed = [0; 2];
    for (world, starts) in [
        (WITH_HELD, has_grown_apart as Start),
        (WITH_HELD, has_shown_its_entry),
        (ANYTHING_WITH_HELD, has_grown_apart),
    ] {
        let followed = std::cell::RefCell::new(&mut followed);
        after_all_from(world, starts, |field| {
            field.late.clear();
            for clone in 0..CLONES {
                let mut end = field.runs_alone(clone);
                if !end.showing_held.is_empty() {
                    for id in &end.showing_held {
                        field.changes(*id, None);
                    }
                    end = field.runs_alone(clone);
                    followed.borrow_mut()[0] += 1;
                }
                // By the words of the texts, and not by what the run says of them.
                let texts = field.texts(account(clone)).into_values();
                let mut unchanged = texts.filter(|text| !text.is_changed);
                assert!(!field.holds[clone] || unchanged.all(|text| text.shows() == 0));
                // Each time one comment less is there.
                while let Some((newest, records)) = end.newest_left()
                    && end.way_past(records) == Way::Delete
                {
                    let id = newest.id;
                    field.changes(id, None);
                    end = field.runs_alone(clone);
                    followed.borrow_mut()[1] += 1;
                }
                let own = made(field.list, field.knows(clone)).body;
                let is_there = field.ours(account(clone)).values().any(|one| *one == own);
                assert!(is_there || end.newest_left().is_some(), "{end:?}");
            }
            true
        });
    }
    assert!(followed.iter().all(|count| *count > 100), "{followed:?}");
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 points 4 and 5: clones whose ledgers have grown apart, of which some hold a
// session back, run on and on while nothing else changes. At last none of them sends anything.
// model: Comment.ComesToRest
#[test]
fn clones_do_not_take_turns() {
    let starts: [(World, Start); 6] = [
        (ONE_BY_ONE, |_| {}),
        (WITH_HELD, has_grown_apart),
        (ANYTHING_WITH_HELD, has_grown_apart),
        (WITH_HELD, has_shown_its_entry),
        (WITH_HELD, has_shown_its_entry_before_a_push),
        (WITH_HELD, has_shown_it_in_a_changed_text),
    ];
    for (world, starts) in starts {
        after_all_from(world, starts, |field| {
            field.late.clear();
            for _ in 0..5 {
                for clone in 0..CLONES {
                    field.runs_alone(clone);
                }
            }
            let writes = field.writes;
            for clone in 0..CLONES {
                field.runs_alone(clone);
            }
            field.writes == writes
        });
    }
}

// The answers of the small forge are read by the same rules as those of a real one.
// REQ-NFR-008
#[test]
fn a_page_is_read_as_the_small_forge_has_it() {
    let field = Field::new(CALM, 1);
    let page = field.page(1, None);
    let one = &page.comments[0];
    let text = format!(
        r#"[{{"id":{},"author":{{"id":{ME}}},"system":false,"body":"{}"}}]"#,
        one.id, one.body
    );
    assert_eq!(
        read_comments(Forge::GitLab, text.as_bytes()).unwrap()[0],
        *one
    );
    // A page is cut before a comment is left out of it.
    let mut field = Field::new(CALM, 1 << 12);
    fill_a_page(&mut field);
    let page = field.page(1, None);
    assert_eq!(
        (page.comments.len(), page.has_next),
        (field.page - 1, Some(false))
    );
}
