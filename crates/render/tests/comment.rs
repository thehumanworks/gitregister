//! The comment on a pull or merge request (ARCHITECTURE section 5.11, "`forge comment`", and section 7.6).

mod support;

use std::collections::BTreeSet;

use register_core::forge::comments::Listed;
use register_core::forge::held::{Holding, RemoteCopy};
use register_core::forge::keeping::Made;
use register_core::forge::mark::{FIRST_LINE, Mark};
use register_core::forge::shown::{Shown, ShownCapture, ShownLink, shown_in};
use register_core::forge::way::InAll;
use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId, Time};
use register_core::ledger::Ledger;
use register_core::message;
use register_core::record::{
    Body, Evidence, Forge, Link, LinkKind, Provider, Record, Scope, SessionBody, SessionEntry,
    SessionParts, Stats, StatsParts, Tombstone, TranscriptInfo, Void,
};
use register_kernel::sha256::hex_digest;
use register_render::comment::{Facts, MAX_BYTES, comment};
use support::markdown_events;

/// Stands in every text that no comment may have.
const MARKER: &str = "MARKER";
const AT: u64 = 1_766_440_000;

fn id(digit: char) -> CommitId {
    CommitId::new(&digit.to_string().repeat(40)).unwrap()
}

fn key(name: &str) -> SessionKey {
    SessionKey::new(name).unwrap()
}

fn digits(name: &str) -> String {
    key(name).id().as_str()[..12].to_string()
}

/// The digits of the snapshot that `entry` makes for a session.
fn capture(name: &str) -> String {
    snapshot(name)[..12].to_string()
}

fn snapshot(name: &str) -> String {
    hex_digest(format!("a capture of {name}").as_bytes())
}

fn at(seconds: u64) -> Time {
    Time::new(AT + seconds).unwrap()
}

fn listed(digit: char, message: &str) -> Listed {
    Listed {
        id: id(digit),
        said: message::read(message.as_bytes()),
    }
}

fn record(body: Body) -> Record {
    Record::new(body).unwrap()
}

fn link(commit: &CommitId, session: &str, kind: LinkKind, seconds: u64) -> Record {
    let evidence = match kind {
        LinkKind::Agent => vec![Evidence::ToolCommit],
        LinkKind::Assisted => vec![Evidence::Files(3)],
        _ => vec![],
    };
    let (commit, session, at) = (commit.clone(), key(session), at(seconds));
    let link = Link::new(commit, session, kind, evidence, None, vec![], at);
    record(Body::Link(link.unwrap()))
}

fn agent(commit: char, session: &str) -> Record {
    link(&id(commit), session, LinkKind::Agent, 0)
}

/// What the ledger has of a session that was captured. Whatever can hold a text holds the marker.
fn entry(session: &str, model: Option<&str>) -> Record {
    let session = key(session);
    let digest = snapshot(session.as_str());
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 1,
        redactions: 0,
        tokens: None,
    };
    let more = Some(MARKER);
    let provider = Provider::new(session.provider(), more, more, model, more);
    let body = SessionBody::new(SessionParts {
        parent: Some(key(&format!("{}:{MARKER}-parent", session.provider()))),
        provider: provider.unwrap(),
        session,
        started: None,
        ended: at(1),
        stats: Stats::new(counts).unwrap(),
        transcript: TranscriptInfo::new(1, "generic-jsonl", &digest).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let snapshot = SnapshotId::new(&digest).unwrap();
    let entry = SessionEntry::new(snapshot, body.unwrap());
    record(Body::Session(entry.unwrap()))
}

fn ledger(records: Vec<Record>) -> Ledger {
    let mut ledger = Ledger::new();
    for record in records {
        assert!(ledger.insert(record));
    }
    ledger
}

fn made(forge: Forge, ledger: &Ledger, commits: &[Listed], held: &[&str]) -> Made {
    made_beside(forge, ledger, commits, held, &[])
}

/// The same for a clone that knows what these remotes have, and shares with none of them.
fn made_beside(
    forge: Forge,
    ledger: &Ledger,
    commits: &[Listed],
    held: &[&str],
    remotes: &[Ledger],
) -> Made {
    let held: BTreeSet<SessionId> = held.iter().map(|one| key(one).id().clone()).collect();
    let remotes = remotes.iter().map(|ledger| RemoteCopy {
        ledger: ledger.clone(),
        is_shared_with: false,
    });
    let remotes: Vec<RemoteCopy> = remotes.collect();
    comment(&Facts {
        forge,
        ledger,
        commits,
        is_cut: false,
        holding: Holding {
            sessions: &held,
            remotes: &remotes,
        },
    })
}

/// What a forge keeps of a text is all of it.
fn is_plain(body: &str) -> bool {
    let no_blank_at_the_end = body.split('\n').all(|line| line == line.trim_end());
    no_blank_at_the_end && !body.contains('\r') && !body.ends_with('\n')
}

// REQ-FORGE-001, REQ-FORGE-002: the whole text, for each kind of commit and session.
#[test]
fn the_comment_as_it_is() {
    let (one, two) = ("claude-code:one", "codex:two");
    let ledger = ledger(vec![
        agent('a', one),
        link(&id('a'), one, LinkKind::Manual, 60),
        link(&id('a'), two, LinkKind::Assisted, 5),
        entry(one, Some("claude-opus-5")),
        agent('b', "codex:purged"),
        record(Body::Tombstone(Tombstone::new(
            key("codex:purged"),
            None,
            at(9),
        ))),
        agent('b', "codex:withdrawn"),
        record(Body::Void(Void::new(
            id('b'),
            key("codex:withdrawn"),
            at(9),
        ))),
    ]);
    let commits = [
        listed('a', ""),
        listed('b', "x\n\nAgent-Session: codex:named"),
        listed('c', ""),
    ];
    let made = made(Forge::GitHub, &ledger, &commits, &[]);
    let expected = format!(
        "
**AI agent sessions of the commits in this pull request**

- `aaaaaaaaaaaa`: `git register show aaaaaaaaaaaa`
  - `claude-code`, `claude-opus-5`, session `{one}`, capture `{capture}`, agent link of 2025-12-22 21:46:40 UTC, manual link of 2025-12-22 21:47:40 UTC: `git register transcript {one}`
  - `codex`, session `{two}`, assisted link of 2025-12-22 21:46:45 UTC, never captured
- `bbbbbbbbbbbb`: `git register show bbbbbbbbbbbb`
  - `codex`, session `{purged}`, agent link of 2025-12-22 21:46:40 UTC, purged
  - `codex`, session `{named}`, named in the message, not recorded
- `cccccccccccc`: no session recorded

gitregister replaces this comment when it runs again. Changes made to it by hand are lost.",
        one = digits(one),
        capture = capture(one),
        two = digits(two),
        purged = digits("codex:purged"),
        named = digits("codex:named"),
    );
    let line = made.stamp.line(&expected);
    assert_eq!(made.body, format!("{FIRST_LINE}\n{line}\n{expected}"));
    assert_eq!(made.stamp.records(), 8);
    assert_eq!(Mark::read(&made.body).stamp, Some(made.stamp));
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-NFR-006: nothing of a session that is held back but its digits, and
// of the others no key, no address, and no text of a record or a message but the provider and the model.
#[test]
fn what_no_comment_has() {
    let own = format!("claude-code:{MARKER}-own");
    let private = format!("codex:{MARKER}-private");
    let named = format!("gemini-cli:{MARKER}-named");
    let ledger = ledger(vec![
        agent('a', &own),
        entry(&own, Some("claude-opus-5")),
        agent('a', &private),
        entry(&private, Some(MARKER)),
    ]);
    let message = format!(
        "{MARKER} https://example.com/{MARKER}\n\nAgent-Session: {named}\nCo-authored-by: x <{MARKER}@example.com>"
    );
    let commits = [listed('a', &message)];
    for forge in [Forge::GitHub, Forge::GitLab] {
        let body = made(forge, &ledger, &commits, &[&private, &named]).body;
        assert!(
            !body.to_lowercase().contains(&MARKER.to_lowercase()),
            "{body}"
        );
        for part in ["://", "@", "codex", "gemini"] {
            assert!(!body.contains(part), "{part}: {body}");
        }
        assert!(body.contains("claude-opus-5"));
        for one in [&private, &named] {
            let line = format!("\n  - session `{}`\n", digits(one));
            assert!(body.contains(&line), "{body}");
        }
        // Of the captures too the one alone that is not held back.
        assert!(body.contains(&format!("capture `{}`", capture(&own))));
        assert!(!body.contains(&capture(&private)), "{body}");
        // The link and the entry of the one that is not held back.
        assert!(body.contains(" records=2 text="), "{body}");
    }
}

// REQ-FORGE-001, REQ-FORGE-002: what a reader of Markdown makes of it is a list with every ID and command as code.
#[test]
fn a_reader_finds_the_list() {
    let ledger = ledger(vec![
        agent('a', "codex:one"),
        entry("codex:one", Some("a_b_c")),
    ]);
    let commits = [listed('a', ""), listed('b', "")];
    let body = made(Forge::GitLab, &ledger, &commits, &[]).body;
    let events = markdown_events(&body);
    let is = |kind: &str| {
        let events = events.iter().filter(|event| event.starts_with(kind));
        events.count()
    };
    assert_eq!((is("start list"), is("start item")), (2, 3), "{events:?}");
    let one = digits("codex:one");
    let codes = events
        .iter()
        .filter_map(|event| event.strip_prefix("code "));
    let codes: Vec<&str> = codes.map(str::trim_start).collect();
    let (show, transcript) = (
        "git register show aaaaaaaaaaaa",
        format!("git register transcript {one}"),
    );
    let expected = [
        "aaaaaaaaaaaa",
        show,
        "codex",
        "a_b_c",
        &one,
        &capture("codex:one"),
        &transcript,
        "bbbbbbbbbbbb",
    ];
    assert_eq!(codes, expected);
    assert!(is_plain(&body));
}

fn many(count: u32) -> Vec<Listed> {
    let ids = (0..count).map(|number| hex_digest(&number.to_be_bytes()));
    let ids = ids.map(|digest| CommitId::new(&digest[..40]).unwrap());
    let said = message::read(b"");
    ids.map(|id| Listed {
        id,
        said: said.clone(),
    })
    .collect()
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-NFR-008: a text over the limit ends at a commit and says how many are not in it.
#[test]
fn a_long_comment_is_cut_at_a_commit() {
    let ledger = Ledger::new();
    let line = "- `0123456789ab`: no session recorded\n".len();
    let empty = made(Forge::GitHub, &ledger, &many(1), &[]).body.len() - line;
    // As many as there is room for, to the byte.
    let most = (MAX_BYTES - empty) / line;
    for (count, is_whole) in [(most, true), (most + 1, false), (most + 5_000, false)] {
        let commits = many(count as u32);
        let body = made(Forge::GitHub, &ledger, &commits, &[]).body;
        let shown = body.matches("no session recorded\n").count();
        assert!(body.len() <= MAX_BYTES && is_plain(&body));
        assert_eq!(shown == count, is_whole);
        let left_out = " more commits are not listed, because a comment has a limit of size.\n";
        assert_eq!(body.contains(left_out), !is_whole);
        if !is_whole {
            let number = body.split(left_out).next().unwrap().rsplit('\n').next();
            let number: usize = number.unwrap().replace(',', "").parse().unwrap();
            assert_eq!(number, count - shown);
            // There is no room for one more.
            assert!(body.len() + line > MAX_BYTES - 10, "{}", body.len());
        }
        assert!(body.ends_with("Changes made to it by hand are lost."));
    }
}

// REQ-FORGE-001, REQ-NFR-008: also when one commit alone is over the limit.
#[test]
fn a_commit_that_is_too_long_is_left_out() {
    let commits = [many(2), vec![listed('a', "")]].concat();
    let sessions = (0..1_500).map(|number| format!("codex:{number}"));
    let mut records = Vec::from_iter(sessions.map(|name| agent('a', &name)));
    let of_first = link(&commits[0].id, "codex:one", LinkKind::Agent, 0);
    records.push(of_first);
    let ledger = ledger(records);
    let body = made(Forge::GitLab, &ledger, &commits, &[]).body;
    assert_eq!(body.matches("\n- `").count(), 2);
    assert!(body.contains("\n\n1 more commit is not listed,"), "{body}");
    let turned = [commits[2].clone(), commits[0].clone()];
    let body = made(Forge::GitLab, &ledger, &turned, &[]).body;
    assert_eq!(body.matches("\n- `").count(), 0);
    assert!(body.contains("\n2 more commits are not listed,"));
    assert!(is_plain(&body));
}

// REQ-FORGE-001, REQ-FORGE-002: a list that the forge cut, and one that is empty.
#[test]
fn a_list_that_is_not_whole_is_said() {
    let ledger = Ledger::new();
    let sessions = BTreeSet::new();
    let holding = Holding {
        sessions: &sessions,
        remotes: &[],
    };
    for (forge, name, request) in [
        (Forge::GitHub, "GitHub", "pull request"),
        (Forge::GitLab, "GitLab", "merge request"),
    ] {
        let mut facts = Facts {
            forge,
            ledger: &ledger,
            commits: &[listed('a', "")],
            is_cut: true,
            holding,
        };
        let line = format!("{name} lists only a part of the commits of this {request}, ");
        assert!(comment(&facts).body.contains(&line));
        facts.is_cut = false;
        assert!(!comment(&facts).body.contains(&line));
        facts.commits = &[];
        let body = comment(&facts).body;
        assert!(body.contains("\nThe forge lists no commit.\n"), "{body}");
        assert!(is_plain(&body));
    }
}

// REQ-FORGE-001: a message that names more sessions than are read.
#[test]
fn a_message_that_names_too_many() {
    let names = (0..65).map(|number| format!("Agent-Session: codex:{number}\n"));
    let message = format!("x\n\n{}", names.collect::<String>());
    let body = made(Forge::GitHub, &Ledger::new(), &[listed('a', &message)], &[]).body;
    assert_eq!(
        body.matches("named in the message, not recorded").count(),
        64
    );
    let line = "\n  - the message names more sessions than are read\n";
    assert!(body.contains(line), "{body}");
}

fn shown(session: &str, words: &str) -> ShownLink {
    ShownLink {
        commit: "aaaaaaaaaaaa".to_string(),
        session: digits(session),
        words: words.to_string(),
    }
}

// REQ-FORGE-001, REQ-PRIV-001, DECISIONS D91 point 5 and D95: the links and captures that a text shows are found in it again,
// and so what only this clone has is known by its words.
#[test]
fn the_links_in_a_comment_are_known_again() {
    let (one, two, other) = ("claude-code:one", "codex:two", "codex:other");
    let ledger = ledger(vec![
        agent('a', one),
        link(&id('a'), one, LinkKind::Manual, 60),
        entry(one, Some("session-agent-link")),
        link(&id('a'), two, LinkKind::Assisted, 5),
        agent('a', other),
        record(Body::Void(Void::new(id('a'), key(other), at(9)))),
        agent('b', "codex:three"),
        entry("codex:named", Some("a-model")),
        // The request does not list this commit any more.
        agent('d', one),
    ]);
    let message = "x\n\nAgent-Session: codex:named";
    let commits = [listed('a', message), listed('c', "")];
    let words = [
        shown(one, "agent link of 2025-12-22 21:46:40 UTC"),
        shown(one, "manual link of 2025-12-22 21:47:40 UTC"),
        shown(two, "assisted link of 2025-12-22 21:46:45 UTC"),
    ];
    let captures = |sessions: &[&str]| {
        let captures = sessions.iter().map(|name| ShownCapture {
            session: digits(name),
            capture: capture(name),
        });
        BTreeSet::from_iter(captures)
    };
    let before = made(Forge::GitHub, &ledger, &commits, &[]);
    let expected = Shown {
        links: BTreeSet::from(words.clone()),
        captures: captures(&[one, "codex:named"]),
    };
    assert_eq!(shown_in(&before.body), expected);
    assert_eq!(before.alone, Shown::default());
    assert!(before.held.is_empty());
    let in_all = |is_holding| InAll {
        records: 7,
        is_holding,
    };
    assert_eq!(before.in_all, in_all(false));

    // Now the first is held back, and a remote has one of its links and the entry of the other.
    let mut there = Ledger::new();
    there.insert(agent('a', one));
    there.insert(entry("codex:named", Some("a-model")));
    let held = [one, "codex:named"];
    let after = made_beside(Forge::GitHub, &ledger, &commits, &held, &[there]);
    let of_the_commit_that_left = ShownLink {
        commit: "d".repeat(12),
        ..words[0].clone()
    };
    let expected = Shown {
        links: BTreeSet::from([words[1].clone(), of_the_commit_that_left]),
        captures: captures(&[one]),
    };
    assert_eq!(after.alone, expected);
    assert_eq!(after.held, BTreeSet::from(held.map(digits)));
    assert_eq!(after.in_all, in_all(true));
    let left = Shown {
        links: BTreeSet::from([words[2].clone()]),
        ..Shown::default()
    };
    assert_eq!(shown_in(&after.body), left);
    // The link and the entry that are shared, both links of the other sessions, and the withdrawal.
    assert_eq!((before.stamp.records(), after.stamp.records()), (7, 5));
}
