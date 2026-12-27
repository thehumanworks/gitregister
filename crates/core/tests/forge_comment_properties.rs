//! The decisions of `forge comment` against a small forge, with the steps and the faults of the model
//! `verification/models/comment/Comment.tla`: writes that land at once, late or never, runs that step in between, a person who
//! edits, takes over, deletes or copies, a list that lags, a push, ledgers that grow (ARCHITECTURE section 5.11, "The
//! protocol"; DECISIONS D69).

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use register_core::forge::comments::{Comment, Listed, read_comments};
use register_core::forge::keeping::{Action, Bounds, End, Made, Next, Stop, Write, begin};
use register_core::forge::mark::{FIRST_LINE, Stamp, is_equal, is_marked};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::ledger::Ledger;
use register_core::message::Said;
use register_core::record::{Body, Evidence, Forge, Link, LinkKind, Record, Void};
use support::{Rng, check};

/// The account that the clones write with, and that of somebody else, who runs gitregister too.
const ME: u64 = 41;
const OTHER: u64 = 42;
/// How many records a ledger can have in the end.
const MOST: usize = 4;
const CLONES: usize = 3;
const CASES: u64 = 4_000;
const SIZE: usize = 60;

fn listed(list: usize) -> Vec<Listed> {
    let ids = ["1", "2"].map(|digit| CommitId::new(&digit.repeat(40)).unwrap());
    let ids = ids.into_iter().take(list);
    ids.map(|id| Listed {
        id,
        said: Said::default(),
    })
    .collect()
}

/// The first `count` records of the one history that all ledgers have a part of.
fn ledger(count: usize) -> Ledger {
    let commit = CommitId::new(&"1".repeat(40)).unwrap();
    let key = |name: &str| SessionKey::new(&format!("codex:{name}")).unwrap();
    let at = Time::new(1_766_440_000).unwrap();
    let link = |name| {
        let evidence = vec![Evidence::parse("tool-commit").unwrap()];
        let kind = LinkKind::Agent;
        let link = Link::new(commit.clone(), key(name), kind, evidence, None, vec![], at);
        Body::Link(link.unwrap())
    };
    let bodies = [
        link("a"),
        link("b"),
        Body::Void(Void::new(commit.clone(), key("a"), at)),
        link("c"),
    ];
    let mut ledger = Ledger::new();
    for body in bodies.into_iter().take(count) {
        assert!(ledger.insert(Record::new(body).unwrap()));
    }
    ledger
}

/// The text that a clone with so many records makes for a list of commits.
fn made(list: usize, records: usize) -> Made {
    static ALL: OnceLock<Vec<Made>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let pairs = [1, 2].into_iter();
        let pairs = pairs.flat_map(|list| (0..=MOST).map(move |records| (list, records)));
        let text = |(list, records)| {
            let stamp = Stamp::new(&ledger(records), &listed(list), &BTreeSet::new());
            assert_eq!(stamp.records(), records as u64);
            let line = stamp.line();
            let body = format!("{FIRST_LINE}\n{line}\nlist {list} records {records}");
            Made { body, stamp }
        };
        pairs.map(text).collect()
    });
    all[(list - 1) * (MOST + 1) + records].clone()
}

/// For which list and from how many records a text was made. A text that a person left is older than any.
fn age(body: &str) -> (usize, usize) {
    let numbers = body.rsplit('\n').next().unwrap();
    let numbers = numbers.strip_prefix("list ").and_then(|rest| {
        let (list, records) = rest.split_once(" records ")?;
        Some((list.parse().ok()?, records.parse().ok()?))
    });
    numbers.unwrap_or((0, 0))
}

fn edited() -> String {
    format!("{FIRST_LINE}\nchanged by hand")
}

/// A comment on the forge.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Posted {
    by: u64,
    is_system: bool,
    body: String,
    /// Whether it ever had the first line.
    was_marked: bool,
}

fn posted(by: u64, body: String) -> Posted {
    Posted {
        by,
        is_system: false,
        was_marked: is_marked(&body),
        body,
    }
}

/// A run of the command, and what only the test knows of it.
#[derive(Debug, Clone)]
struct Running {
    next: Next,
    creates: usize,
    /// The texts that it saw or wrote, by the ID of the comment.
    seen: BTreeMap<u64, String>,
    /// Whether there was nothing new for it at any moment since it began.
    has_nothing_new: bool,
}

/// A write that its run gave up on.
#[derive(Debug, Clone)]
struct Late {
    by: u64,
    write: Write,
    body: String,
}

/// Which steps a sequence may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct World {
    /// Whether things go wrong: what `trouble` counts in the model.
    trouble: bool,
    /// Whether runs of one account can be at work at once.
    overlap: bool,
}

struct Field {
    world: World,
    /// How many comments a page has.
    page: usize,
    /// The ID of a comment is its place, from 1.
    comments: Vec<Option<Posted>>,
    /// How many commits the request has.
    list: usize,
    records: [usize; CLONES],
    runs: [Option<Running>; CLONES],
    late: Vec<Late>,
    /// The ages of the texts of the runs that ended well.
    ended: Vec<(usize, usize)>,
}

/// The last clone has an account of its own.
fn account(clone: usize) -> u64 {
    if clone + 1 < CLONES { ME } else { OTHER }
}

impl Field {
    fn new(world: World, choice: u64) -> Field {
        let mut comments = vec![Some(posted(ME, "a comment of a person".to_string()))];
        if choice & 1 == 1 {
            comments.push(Some(posted(OTHER, made(1, 0).body)));
            comments.push(Some(Posted {
                is_system: true,
                ..posted(ME, made(1, 0).body)
            }));
        }
        Field {
            world,
            page: 1 + (choice >> 1) as usize % 3,
            comments,
            list: 1,
            records: [
                (choice >> 4) as usize % (MOST + 1),
                (choice >> 8) as usize % (MOST + 1),
                1,
            ],
            runs: [None, None, None],
            late: Vec::new(),
            ended: Vec::new(),
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds {
            page: self.page,
            pages: 1_000,
            ..Bounds::OF_A_RUN
        }
    }

    /// The comments of an account that begin with the first line, by ID.
    fn ours(&self, account: u64) -> BTreeMap<u64, &str> {
        let comments = self.comments.iter().enumerate();
        let ours = comments.filter_map(|(at, one)| {
            let one = one.as_ref()?;
            let is_ours = one.by == account && !one.is_system && is_marked(&one.body);
            is_ours.then_some((at as u64 + 1, one.body.as_str()))
        });
        ours.collect()
    }

    /// A page of the list, as the forge gives it at this moment.
    fn page(&self, page: usize) -> Vec<Comment> {
        let there = self.comments.iter().enumerate();
        let there = there.filter_map(|(at, one)| {
            let one = one.as_ref()?;
            Some(Comment {
                id: at as u64 + 1,
                author: Some(one.by),
                is_system: one.is_system,
                body: one.body.clone(),
            })
        });
        let there = there.skip((page - 1) * self.page).take(self.page);
        there.collect()
    }

    /// What the forge does with a write, and what it answers.
    fn perform(&mut self, by: u64, write: Write, body: &str) -> (u16, String) {
        match write {
            Write::Create => {
                self.comments.push(Some(posted(by, body.to_string())));
                (201, format!(r#"{{"id":{}}}"#, self.comments.len()))
            }
            Write::Replace(id) => match &mut self.comments[id as usize - 1] {
                Some(one) => {
                    one.body = body.to_string();
                    (200, format!(r#"{{"id":{id}}}"#))
                }
                None => (404, r#"{"message":"Not Found"}"#.to_string()),
            },
            Write::Remove(id) => match self.comments[id as usize - 1].take() {
                Some(_) => (204, String::new()),
                None => (404, r#"{"message":"Not Found"}"#.to_string()),
            },
        }
    }

    fn begins(&mut self, clone: usize) {
        let mine = account(clone);
        let is_busy = (0..CLONES).any(|one| account(one) == mine && self.runs[one].is_some());
        if self.runs[clone].is_some() || (is_busy && !self.world.overlap) {
            return;
        }
        self.runs[clone] = Some(Running {
            next: begin(mine, self.bounds()),
            creates: 0,
            seen: BTreeMap::new(),
            has_nothing_new: true,
        });
    }

    /// The next step of a run. `hides` leaves one comment of its own out of a page. The promises about a single write are
    /// checked here.
    fn steps(&mut self, clone: usize, hides: bool) {
        let mine = account(clone);
        let Some(mut run) = self.runs[clone].take() else {
            return;
        };
        run.next = match run.next.clone() {
            Next::Read(reading) => {
                let page = reading.page();
                let mut comments = self.page(page);
                let is_ours = |one: &Comment| {
                    one.author == Some(mine) && !one.is_system && is_marked(&one.body)
                };
                if let Some(at) = comments.iter().position(is_ours).filter(|_| hides) {
                    // The page has as many as before, so that the reading goes on.
                    comments[at].body = "it is not shown yet".to_string();
                    run.has_nothing_new = false;
                }
                for one in comments.iter().filter(|one| is_ours(one)) {
                    run.seen.insert(one.id, one.body.clone());
                }
                reading.read(comments)
            }
            Next::Make(making) => making.made(made(self.list, self.records[clone])),
            Next::Send(sending) => {
                let (write, body) = (sending.write(), sending.body().to_string());
                self.judge(&mut run, mine, write, &body);
                let (status, answer) = self.perform(mine, write, &body);
                if write == Write::Create {
                    run.seen.insert(self.comments.len() as u64, body);
                }
                sending.answered(status, answer.as_bytes()).unwrap()
            }
            Next::End(_) | Next::Stop(_) => panic!("it has ended"),
        };
        match run.next {
            // A run that ends has nothing on its way.
            Next::End(end) => self.ended.push(age(&end.made.body)),
            Next::Stop(stop) => {
                assert_eq!(stop, Stop::TooOften);
                assert!(self.world.trouble || self.world.overlap);
            }
            _ => self.runs[clone] = Some(run),
        }
    }

    /// The promises that hold for each write.
    fn judge(&self, run: &mut Running, mine: u64, write: Write, body: &str) {
        assert!(!run.has_nothing_new, "UnchangedSendsNothing");
        match write {
            Write::Create => {
                run.creates += 1;
                assert_eq!(run.creates, 1, "ARunCreatesOnce");
            }
            Write::Replace(id) | Write::Remove(id) => {
                // It was ours when the run saw it. A person can have made it theirs since.
                assert!(run.seen.contains_key(&id), "OnlyOursIsReplaced");
                if let Some(there) = &self.comments[id as usize - 1] {
                    let is_ours = there.by == mine && !there.is_system && there.was_marked;
                    assert!(is_ours, "OnlyOursIsReplaced");
                }
            }
        }
        if let Write::Replace(id) = write {
            let (there, own) = (age(&run.seen[&id]), age(body));
            assert!(
                there.0 != own.0 || there.1 <= own.1,
                "ANewerTextIsLeft: {there:?} {own:?}"
            );
        }
    }

    /// Ends a run without an answer to its request.
    fn is_cut_short(&mut self, clone: usize) {
        if let Some(run) = self.runs[clone].take()
            && let Next::Send(sending) = run.next
        {
            self.late.push(Late {
                by: account(clone),
                write: sending.write(),
                body: sending.body().to_string(),
            });
            assert!(sending.answered(502, b"").is_err());
        }
    }

    fn one_step(&mut self, choice: u64) {
        let what = choice % if self.world.trouble { 24 } else { 14 };
        let pick = (choice >> 16) as usize;
        let clone = pick % CLONES;
        match what {
            0..=1 => self.begins(clone),
            2..=11 => self.steps(clone, false),
            12 => self.list = 2,
            13 => self.records[clone] = (self.records[clone] + 1).min(MOST),
            14..=15 => self.is_cut_short(clone),
            16 => self.steps(clone, true),
            17..=18 if !self.late.is_empty() => {
                let late = self.late.remove(pick % self.late.len());
                if what == 17 {
                    self.perform(late.by, late.write, &late.body);
                }
            }
            19..=22 => {
                let ours: Vec<u64> = self.ours(account(clone)).into_keys().collect();
                let ours = ours.get(pick / CLONES % ours.len().max(1));
                let any = 1 + pick as u64 / 7 % self.comments.len() as u64;
                match (what, ours) {
                    (19, Some(id)) => self.changes(*id, Some(edited())),
                    (20, Some(id)) => self.changes(*id, Some("mine now".to_string())),
                    (21, Some(id)) => self.changes(*id, None),
                    (22, _) => self.changes(any, None),
                    _ => {}
                }
            }
            23 => self.comments.push(Some(posted(account(clone), edited()))),
            _ => {}
        }
        self.look_again();
    }

    /// A person changes a comment, or deletes it.
    fn changes(&mut self, id: u64, body: Option<String>) {
        let place = &mut self.comments[id as usize - 1];
        match (place.as_mut(), body) {
            (Some(one), Some(body)) => one.body = body,
            _ => *place = None,
        }
    }

    /// Notes for each run whether there is still nothing new for it.
    fn look_again(&mut self) {
        for clone in 0..CLONES {
            let ours = self.ours(account(clone));
            let own = made(self.list, self.records[clone]).body;
            let is_so = ours.len() == 1 && ours.values().all(|body| is_equal(body, &own));
            if let Some(run) = &mut self.runs[clone] {
                run.has_nothing_new &= is_so;
            }
        }
    }

    /// Lets every run that is at work come to its end.
    fn finish(&mut self) {
        for turn in 0..10_000 {
            if self.runs.iter().all(Option::is_none) {
                return;
            }
            self.steps(turn % CLONES, false);
            self.look_again();
        }
        panic!("EveryRunEnds");
    }
}

/// The steps of a sequence, as numbers. The first says how it begins.
fn choices(rng: &mut Rng, size: usize) -> Vec<u64> {
    let steps = 1 + rng.below(size + 1);
    (0..=steps).map(|_| rng.next()).collect()
}

/// Runs generated sequences and gives what is there after the last run has ended. What holds for a single write is checked at
/// every one.
fn after_all(world: World, holds: impl Fn(&mut Field) -> bool) {
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(world, choices[0]);
        field.look_again();
        for choice in &choices[1..] {
            field.one_step(*choice);
        }
        field.finish();
        holds(&mut field)
    });
}

const CALM: World = World {
    trouble: false,
    overlap: true,
};
const ANYTHING: World = World {
    trouble: true,
    overlap: true,
};
const ONE_BY_ONE: World = World {
    trouble: false,
    overlap: false,
};

// REQ-FORGE-001, REQ-FORGE-002: also when runs are at work at once.
// model: Comment.OneCommentInTheEnd
#[test]
fn one_comment_in_the_end() {
    for world in [CALM, ONE_BY_ONE] {
        after_all(world, |field| {
            [ME, OTHER].iter().all(|one| {
                // The one of the other account can be from before.
                field.ours(*one).len() <= 1
            })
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
            [ME, OTHER].iter().all(|one| field.ours(*one).len() == 1)
        });
        after_all(world, |field| {
            // Whatever clone ran, there is a comment of its account.
            field.ended.is_empty() || !(field.ours(ME).is_empty() && field.ours(OTHER).is_empty())
        });
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a session that was withdrawn does not come back.
// model: Comment.TheLastRunWins
#[test]
fn the_last_run_wins() {
    after_all(ONE_BY_ONE, |field| {
        // The clones of one account alone.
        field.ended.clear();
        for clone in [1, 0, 1] {
            field.begins(clone);
            field.finish();
            let ours = field.ours(ME);
            let there = ours.values().next().map(|body| age(body)).unwrap();
            assert!(field.ended.iter().all(|ended| there >= *ended));
        }
        true
    });
    // After every run of a sequence, too.
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(ONE_BY_ONE, choices[0]);
        for choice in &choices[1..] {
            // The clone with the other account does not take part.
            let clone = (choice >> 16) as usize % CLONES;
            if clone + 1 < CLONES {
                field.one_step(*choice);
            }
            if field.runs.iter().all(Option::is_none) {
                let ours = field.ours(ME);
                let there = ours.values().next().map_or((0, 0), |body| age(body));
                assert!(field.ended.iter().all(|ended| there >= *ended));
            }
        }
        true
    });
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong.
// model: Comment.ANewerTextIsLeft
#[test]
fn a_newer_text_is_left() {
    after_all(ANYTHING, |_| true);
    // A run says so, and says what it found.
    let mut field = Field::new(ONE_BY_ONE, 0);
    field.comments.push(Some(posted(ME, made(1, 3).body)));
    let end = run_alone(&mut field, 1);
    assert_eq!((end.action, end.deleted), (Action::Left, 0));
    let found = end.found.unwrap();
    assert_eq!((found.id, found.mark.stamp.unwrap().records()), (2, 3));
    assert_eq!(end.made.stamp.records(), 1);
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong.
// model: Comment.UnchangedSendsNothing
#[test]
fn unchanged_sends_nothing() {
    after_all(ANYTHING, |field| {
        field.late.clear();
        field.begins(0);
        field.finish();
        let before = field.comments.clone();
        let end = run_alone(field, field.records[0]);
        assert!(matches!(end.action, Action::Unchanged | Action::Left));
        before == field.comments
    });
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong.
// model: Comment.ARunCreatesOnce
#[test]
fn a_run_creates_once() {
    after_all(ANYTHING, |_| true);
    // The comment that it created is deleted at once: the run ends, and says what it did.
    let mut next = begin(ME, Bounds::OF_A_RUN);
    let mut creates = 0;
    let end = loop {
        next = match next {
            Next::Read(reading) => reading.read(Vec::new()),
            Next::Make(making) => making.made(made(1, 1)),
            Next::Send(sending) => {
                assert_eq!(sending.write(), Write::Create);
                creates += 1;
                sending.answered(201, br#"{"id":7}"#).unwrap()
            }
            Next::End(end) => break end,
            Next::Stop(stop) => panic!("{stop:?}"),
        };
    };
    assert_eq!((creates, end.action), (1, Action::Created));
    assert!(!end.is_listed);
}

// REQ-FORGE-001, REQ-FORGE-002: judged at every write, whatever goes wrong. A comment of another account with the first line,
// one of the account without it, and one that the forge wrote in its name stay as they are.
// model: Comment.OnlyOursIsReplaced
#[test]
fn only_ours_is_replaced() {
    after_all(ANYTHING, |_| true);
    check(CASES, SIZE, choices, |choices: &Vec<u64>| {
        let mut field = Field::new(CALM, choices[0] | 1);
        let before = field.comments.clone();
        // Only the clones of the one account run.
        for choice in &choices[1..] {
            if (choice >> 16) as usize % CLONES + 1 < CLONES {
                field.one_step(*choice);
            }
        }
        field.finish();
        field.comments[..before.len()] == before[..]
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
                        let texts = [made(1, 0).body, made(1, 2).body, edited(), "x".into()];
                        Comment {
                            id: 1 + one % 9,
                            author: [None, Some(ME), Some(ME), Some(OTHER)][one as usize / 9 % 4],
                            is_system: one / 36 % 5 == 0,
                            body: texts[one as usize / 180 % 4].clone(),
                        }
                    });
                    reading.read(comments.collect())
                }
                Next::Make(making) => making.made(made(1 + answer() as usize % 2, 1)),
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

/// One run of the first clone, with nobody beside it, whose ledger has so many records.
fn run_alone(field: &mut Field, records: usize) -> End {
    let mut next = begin(ME, field.bounds());
    loop {
        next = match next {
            Next::Read(reading) => {
                let comments = field.page(reading.page());
                reading.read(comments)
            }
            Next::Make(making) => making.made(made(field.list, records)),
            Next::Send(sending) => {
                let (write, body) = (sending.write(), sending.body().to_string());
                let (status, answer) = field.perform(ME, write, &body);
                sending.answered(status, answer.as_bytes()).unwrap()
            }
            Next::End(end) => return end,
            Next::Stop(stop) => panic!("{stop:?}"),
        };
    }
}

// REQ-FORGE-001, REQ-FORGE-002: after any sequence at all, one more run that nobody disturbs leaves one comment of its account,
// with a text that is not older than its own.
// model: Comment.OneCommentInTheEnd
// model: Comment.ACommentIsThere
// model: Comment.TheLastRunWins
#[test]
fn the_next_run_puts_everything_right() {
    after_all(ANYTHING, |field| {
        field.late.clear();
        let others = field.ours(OTHER).len();
        let records = field.records[0];
        let end = run_alone(field, records);
        let ours = field.ours(ME);
        let there = ours.values().next().map(|body| age(body)).unwrap();
        let is_said = end.action != Action::Created || end.found.is_none();
        ours.len() == 1
            && there >= (field.list, records)
            && field.ours(OTHER).len() == others
            && is_said
    });
}

// The answers of the small forge are read by the same rules as those of a real one.
// REQ-NFR-008
#[test]
fn a_page_is_read_as_the_small_forge_has_it() {
    let field = Field::new(CALM, 1);
    let page = field.page(1);
    let one = &page[0];
    let text = format!(
        r#"[{{"id":{},"author":{{"id":{ME}}},"system":false,"body":"{}"}}]"#,
        one.id, one.body
    );
    assert_eq!(
        read_comments(Forge::GitLab, text.as_bytes()).unwrap()[0],
        *one
    );
}
