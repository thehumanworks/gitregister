//! The texts of the clones: which records a ledger has, which of them count, and what the comment then says.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use register_core::forge::comments::Listed;
use register_core::forge::held::{Holding, RemoteCopy};
use register_core::forge::keeping::Made;
use register_core::forge::mark::{FIRST_LINE, Stamp};
use register_core::forge::shown::{Shown, ShownCapture, ShownLink};
use register_core::forge::way::InAll;
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::ledger::Ledger;
use register_core::message;
use register_core::query::{Standing, session_facts};
use register_core::record::{
    Body, Evidence, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, TranscriptInfo, Void,
};
use register_kernel::sha256::hex_digest;

/// Records, one a bit. Of the session that a clone can hold back each of two clones has a link, a withdrawal and an entry of its
/// own, and a link of the commit that comes to the request later.
pub type Records = u16;
/// Two links, the withdrawal of the first, and another link, of sessions that nobody holds back, and a link of the commit that
/// comes to the request later. All else is about the first commit.
pub const ORDINARY: Records = 0b1111 | OF_A_LATER_COMMIT;
pub const OF_A_LATER_COMMIT: Records = 1 << 9;
/// The links of that session with the first commit.
pub const LINKS: Records = 0b11 << 4;
pub const ENTRIES: Records = 0b11 << 6;
/// The withdrawals of the first two. Either takes away both. No other clone has the one of a clone unless a remote gave it.
pub const VOID: Records = 1 << 8 | 1 << 12;
pub const LATER_LINKS: Records = 0b11 << 10;
/// All that a text can show of that session.
pub const SESSION: Records = LINKS | ENTRIES | LATER_LINKS;
const POOL: usize = 13;

/// The records that a clone can come to by itself. The third has none of the session.
pub fn own(clone: usize) -> Records {
    match clone {
        0 => ORDINARY | 1 << 4 | 1 << 6 | 1 << 8 | 1 << 10,
        1 => ORDINARY | 1 << 5 | 1 << 7 | 1 << 11 | 1 << 12,
        _ => ORDINARY,
    }
}

/// What a clone knows when it makes a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Knows {
    pub records: Records,
    /// Whether it holds the session back.
    pub holds: bool,
    /// The records that the remote has, as far as the clone knows.
    pub shared: Records,
    /// Whether the message of the first commit names the session.
    pub is_named: bool,
}

/// A clone that holds nothing back.
pub fn with(records: Records) -> Knows {
    Knows {
        records,
        holds: false,
        shared: 0,
        is_named: false,
    }
}

impl Knows {
    /// Those that another clone can have and would count, by the words of the specification and not by the code.
    pub fn counted(self, list: usize) -> Records {
        let has = |commit| commits_of(list).contains(&commit);
        let (mut ordinary, mut links) = (0, 0);
        if has(1) {
            ordinary |= ORDINARY & !OF_A_LATER_COMMIT;
            links |= LINKS | VOID;
        }
        if has(3) {
            ordinary |= OF_A_LATER_COMMIT;
            links |= LATER_LINKS;
        }
        let mut about = self.records & links;
        if self.holds {
            let goes = if self.shared & LINKS != 0 { VOID } else { 0 };
            about &= self.shared | goes;
        }
        let mut counted = self.records & ordinary | about;
        if about != 0 || (self.is_named && has(1)) {
            let entries = self.records & ENTRIES;
            counted |= if self.holds {
                entries & self.shared
            } else {
                entries
            };
        }
        counted
    }

    /// What it has about the request in all.
    fn in_all(self, list: usize) -> Records {
        let holds = false;
        Knows { holds, ..self }.counted(list)
    }

    /// The links and entries that it holds back and no remote has, of every commit.
    pub fn alone(self) -> Records {
        match self.holds {
            true => self.records & SESSION & !self.shared,
            false => 0,
        }
    }

    /// The records that it sends.
    pub fn sends(self) -> Records {
        match self.holds {
            true => self.counted(1) | self.records & OF_A_LATER_COMMIT,
            false => self.records,
        }
    }
}

/// What a text was made for and from. A text that a person changed is older than any.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Text {
    pub list: usize,
    pub records: Records,
    /// What a reader sees of the session, by the words of the text. A text that a person changed can say anything of a session
    /// whose digits it has.
    shows: Records,
    pub is_changed: bool,
}

/// What stands in a text that a person changed.
const CHANGED: &str = "changed by hand";
const CHANGED_LINE: &str = ", Session `";

impl Text {
    pub fn read(body: &str) -> Text {
        let session = digits(key("s").id().as_str());
        if [CHANGED, CHANGED_LINE].iter().any(|one| body.contains(one)) {
            let shows = if body.contains(&session) { SESSION } else { 0 };
            return Text {
                shows,
                is_changed: true,
                ..Text::default()
            };
        }
        let last = body.rsplit('\n').next().unwrap();
        let numbers = last.strip_prefix("made ").and_then(|rest| {
            let numbers: Option<Vec<usize>> = rest.split(' ').map(|one| one.parse().ok()).collect();
            numbers.filter(|numbers| numbers.len() == 2)
        });
        let Some(numbers) = numbers else {
            return Text::default();
        };
        let lines = body.lines().filter(|line| line.contains(&session));
        let lines: String = lines.collect();
        let is_there =
            |record: &usize| SESSION >> record & 1 == 1 && lines.contains(&words_of(*record));
        let shown = (0..POOL).filter(is_there);
        Text {
            list: numbers[0],
            records: numbers[1] as Records,
            shows: shown.fold(0, |all, record| all | 1 << record),
            is_changed: false,
        }
    }

    pub fn number(self) -> u32 {
        self.records.count_ones()
    }

    pub fn shows(self) -> Records {
        self.shows
    }

    /// Whether another text says all of this and more.
    pub fn is_older_than(self, other: Text) -> bool {
        self.list < other.list
            || (self.list == other.list
                && self.records != other.records
                && self.records & !other.records == 0)
    }
}

/// The commits that the request has had, one list after the other: another commit comes, and then the first leaves and a third
/// comes, as after a rebase.
fn commits_of(list: usize) -> &'static [usize] {
    match list {
        1 => &[1],
        2 => &[1, 2],
        _ => &[2, 3],
    }
}

/// The last of the lists.
pub const LISTS: usize = 3;

fn commit(digit: usize) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

fn key(name: &str) -> SessionKey {
    SessionKey::new(&format!("codex:{name}")).unwrap()
}

fn at(record: usize) -> Time {
    Time::new(1_766_440_000 + record as u64).unwrap()
}

fn entry(record: usize) -> Body {
    let digest = hex_digest(&[record as u8]);
    let counts = StatsParts {
        prompts: 0,
        responses: 0,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let body = SessionBody::new(SessionParts {
        parent: None,
        provider: Provider::new("codex", None, None, None, None).unwrap(),
        session: key("s"),
        started: None,
        ended: at(record),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(1, "generic-jsonl", &digest).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let snapshot = SnapshotId::new(&digest).unwrap();
    Body::Session(SessionEntry::new(snapshot, body.unwrap()).unwrap())
}

fn body(record: usize) -> Body {
    let link_of = |digit, name| {
        let evidence = vec![Evidence::ToolCommit];
        let (kind, at) = (LinkKind::Agent, at(record));
        let link = Link::new(commit(digit), key(name), kind, evidence, None, vec![], at);
        Body::Link(link.unwrap())
    };
    let link = |name| link_of(1, name);
    let void = |name| Body::Void(Void::new(commit(1), key(name), at(record)));
    match record {
        0 => link("a"),
        1 => link("b"),
        2 => void("a"),
        3 => link("c"),
        4 | 5 => link("s"),
        6 | 7 => entry(record),
        8 | 12 => void("s"),
        9 => link_of(3, "d"),
        _ => link_of(3, "s"),
    }
}

fn ledger(records: Records) -> Ledger {
    let mut ledger = Ledger::new();
    for record in (0..POOL).filter(|record| records >> record & 1 == 1) {
        assert!(ledger.insert(Record::new(body(record)).unwrap()));
    }
    ledger
}

fn listed(list: usize, is_named: bool) -> Vec<Listed> {
    let message = |digit| match digit == 1 && is_named {
        true => "x\n\nAgent-Session: codex:s",
        false => "x",
    };
    let commits = commits_of(list).iter().map(|&digit| Listed {
        id: commit(digit),
        said: message::read(message(digit).as_bytes()),
    });
    commits.collect()
}

/// The words of a link and of a capture, which the comment has from the renderer.
fn words(at: Time) -> String {
    format!("agent link of {}", at.seconds())
}

fn words_of_capture(snapshot: &SnapshotId) -> String {
    format!("capture `{}`", digits(snapshot.as_str()))
}

/// How a text shows a record of the session. No other record has the same words.
fn words_of(record: usize) -> String {
    match body(record) {
        Body::Session(entry) => words_of_capture(entry.snapshot()),
        _ => words(at(record)),
    }
}

fn digits(id: &str) -> String {
    id[..12].to_string()
}

/// The text that a clone makes for a list of commits, with the lines of the real one that a rule reads.
pub fn made(list: usize, knows: Knows) -> Made {
    type All = HashMap<(usize, Knows), Made>;
    thread_local!(static ALL: RefCell<All> = RefCell::default());
    ALL.with_borrow_mut(|all| {
        // A long run meets most of what there can be, and it need not all stay in memory.
        if all.len() > 20_000 {
            all.clear();
        }
        let made = all.entry((list, knows));
        made.or_insert_with(|| make(list, knows)).clone()
    })
}

fn make(list: usize, knows: Knows) -> Made {
    let ledger = ledger(knows.records);
    let remotes = [RemoteCopy {
        ledger: self::ledger(knows.shared),
        is_shared_with: true,
    }];
    let commits = listed(list, knows.is_named);
    let session = key("s").id().clone();
    let sessions: BTreeSet<SessionId> = knows.holds.then(|| session.clone()).into_iter().collect();
    let holding = Holding {
        sessions: &sessions,
        remotes: &remotes,
    };
    let stamp = Stamp::new(&ledger, &commits, &holding);
    let counted = knows.counted(list);
    assert_eq!(
        stamp.records(),
        u64::from(counted.count_ones()),
        "{knows:?}"
    );
    let in_all = InAll::new(&ledger, &commits, &holding);
    let all = knows.in_all(list);
    let expected = InAll {
        records: u64::from(all.count_ones()),
        is_holding: knows.holds
            && (all & (SESSION | VOID) != 0 || knows.is_named && commits[0].id == commit(1)),
    };
    assert_eq!(in_all, expected, "{knows:?}");

    let standing = session_facts(&ledger, &key("s")).standing;
    let capture = match &standing {
        Standing::Current(current) => format!(", {}", words_of_capture(&current.shown)),
        _ => String::new(),
    };
    let mut lines = vec![String::new()];
    for one in &commits {
        let id = digits(one.id.as_str());
        lines.push(format!("- `{id}`: `git register show {id}`"));
        let mut has_session = false;
        for pair in ledger.pairs_of_commit(&one.id) {
            let own = digits(pair.session().id().as_str());
            if pair.links().is_empty() {
                continue;
            }
            let is_session = *pair.session().id() == session;
            has_session |= is_session;
            lines.push(match sessions.contains(pair.session().id()) {
                true => format!("  - session `{own}`"),
                false => {
                    let links = pair.links().iter();
                    let links = links.map(|link| format!(", {}", words(link.at())));
                    let links: String = links.collect();
                    let capture = if is_session { capture.as_str() } else { "" };
                    format!("  - `codex`, session `{own}`{capture}{links}: `git register transcript {own}`")
                }
            });
        }
        let own = digits(session.as_str());
        let names_it = knows.is_named && one.id == commit(1);
        if names_it && !has_session && knows.records & VOID == 0 {
            lines.push(match knows.holds {
                true => format!("  - session `{own}`"),
                false => {
                    format!(
                        "  - `codex`, session `{own}`{capture}, named in the message, not recorded"
                    )
                }
            });
        }
    }
    lines.push(format!("\nmade {list} {counted}"));
    let text = lines.join("\n");

    let found = holding.alone(&ledger);
    let links = found.links.iter().map(|link| ShownLink {
        commit: digits(link.commit().as_str()),
        session: digits(link.session().id().as_str()),
        words: words(link.at()),
    });
    let captures = found.entries.iter().map(|entry| ShownCapture {
        session: digits(entry.body().session().id().as_str()),
        capture: digits(entry.snapshot().as_str()),
    });
    let alone = Shown {
        links: links.collect(),
        captures: captures.collect(),
    };
    let count = alone.links.len() + alone.captures.len();
    assert_eq!(count as u32, knows.alone().count_ones(), "{knows:?}");
    Made {
        body: format!("{FIRST_LINE}\n{}\n{text}", stamp.line(&text)),
        stamp,
        alone,
        held: sessions.iter().map(|one| digits(one.as_str())).collect(),
        in_all,
    }
}

/// What a person makes of a comment: the first line alone stays, or both hidden lines as the editor of a forge does it, or all
/// but one letter in the line of the session, or everything with a line more at the end.
pub fn edited(body: &str, how: usize) -> String {
    let kept = match how % 4 {
        0 => 1,
        1 => 2,
        2 => {
            let session = digits(key("s").id().as_str());
            let line = format!("session `{session}`");
            let changed = body.replacen(&line, &format!("Session `{session}`"), 1);
            // The line of a clone that holds it back begins with it.
            if changed.contains(CHANGED_LINE) {
                return changed;
            }
            usize::MAX
        }
        _ => usize::MAX,
    };
    let lines: Vec<&str> = body.split('\n').take(kept).collect();
    format!("{}\n{CHANGED}", lines.join("\n"))
}

/// What the comments of an account say, by ID.
pub type Ours<'a> = BTreeMap<u64, &'a str>;
