//! A session whose transcript is not here, for whatever reason.

use register_core::ids::{SnapshotId, Time};
use register_core::query::Standing;
use register_core::record::Tombstone;

use super::support::adapters::HEADER;
use super::*;

const SECRET: &str = "made-up text of the transcript";

fn full() -> Case {
    let mut case = prompts(&[SECRET]);
    let body = case.manifest.body().clone();
    case.manifest = Manifest::new(body, Some("made-up title".to_string())).unwrap();
    case
}

/// A page with the entries passed all the same, as a server with a mistake would.
fn page_of(case: &Case, facts: &SessionFacts, content: Content<'_>, links: Links<'_>) -> String {
    let mut out = String::new();
    let page = SessionPage {
        facts,
        content,
        links,
        started: Some(0),
        view: &View::parse("find=made-up").unwrap(),
        register: Register::default(),
    };
    let entries = case.entries.clone().map(Vec::into_iter);
    session_page(&page, entries, &mut out).unwrap();
    out
}

fn names(page: &str) -> Vec<&str> {
    let names = page.split("<dt>").skip(1);
    names
        .map(|rest| rest.split_once("</dt>").unwrap().0)
        .collect()
}

fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

// REQ-SERVE-001: the metadata block from the ledger alone, the state in the words of `show`, and how to get the transcript.
#[test]
fn a_session_that_is_not_here_has_a_summary() {
    let case = full();
    let known = facts(&case.manifest);
    let key = known.key.as_str();
    for (content, state) in [
        (Content::NotHere, "not here: this clone does not have it"),
        (
            Content::Older(&case.manifest),
            "older: this clone has an older state of it and not the current one",
        ),
        (
            Content::Newer,
            "newer format: update gitregister to read it",
        ),
        (Content::Damaged, "damaged: run 'git register doctor'"),
    ] {
        let page = page_of(&case, &known, content, Links::Whole(&case.links));
        let summary = between(&page, "<div class=\"reader summary\">", "<details>");
        assert!(
            summary.contains(&format!("<dt>Transcript</dt><dd>{state}</dd>")),
            "{page}"
        );
        assert!(page.contains(&format!("<title>{key}</title>")));
        assert!(page.contains(&format!(
            "<h1><bdi>Session {}</bdi></h1>",
            &known.key.id().as_str()[..12]
        )));
        for name in [
            "Agent",
            "Ended",
            "Steps",
            "Linked commits",
            "Session ID",
            "Snapshot",
        ] {
            assert!(names(&page).contains(&name), "{name}");
        }
        assert!(
            !page.contains("made-up") && !page.contains("<main>"),
            "{page}"
        );
        let is_elsewhere = matches!(content, Content::NotHere | Content::Older(_));
        let command = format!("<code>git register transcript --fetch {key}</code>");
        assert_eq!(page.contains(&command), is_elsewhere);
    }
}

// REQ-SERVE-001: what the ledger took away is not shown, whatever the caller still has of it.
#[test]
fn a_session_that_was_removed_shows_nothing_of_it() {
    let case = full();
    let known = facts(&case.manifest);
    let at = time(1_766_430_000);
    let ids: Vec<SnapshotId> = ["1", "2"]
        .map(|digit| SnapshotId::new(&digit.repeat(64)).unwrap())
        .to_vec();
    let purged = "purged at <time datetime=\"2025-12-22T19:00:00Z\">2025-12-22 19:00:00 UTC</time>";
    let cases = [
        (Standing::Purged { at }, false, purged),
        (
            Standing::NoSnapshot {
                scrubbed: ids.clone(),
            },
            false,
            "scrubbed: no capture of it is left",
        ),
        (Standing::NeverCaptured, false, "never captured"),
        (
            Standing::NeverCaptured,
            true,
            "newer format: update gitregister to read it",
        ),
    ];
    for (standing, newer_format, state) in cases {
        let facts = SessionFacts {
            standing: standing.clone(),
            newer_format,
            ..known.clone()
        };
        let page = page_of(
            &case,
            &facts,
            Content::Here(&case.manifest),
            Links::Whole(&case.links),
        );
        assert!(
            page.contains(&format!("<dt>Transcript</dt><dd>{state}</dd>")),
            "{page}"
        );
        assert!(
            !page.contains("made-up") && !page.contains("<main>"),
            "{page}"
        );
        assert!(!page.contains("--fetch"));
        let mut expected = vec!["Linked commits", "Transcript", "Session key", "Session ID"];
        if let Standing::NoSnapshot { .. } = standing {
            expected.push("Scrubbed snapshots");
            let list = ids
                .iter()
                .map(|id| format!("<li><code dir=\"auto\">{}</code></li>", id.as_str()));
            assert!(page.contains(&format!("<ul>{}</ul>", list.collect::<String>())));
        }
        assert_eq!(names(&page), expected);
        assert!(page.contains(&format!("<code dir=\"auto\">{}</code>", facts.key.as_str())));
        assert!(page.contains(&format!(
            "<code dir=\"auto\">{}</code>",
            facts.key.id().as_str()
        )));
        let newer = "<p>also recorded by a newer gitregister: update to see everything</p>";
        assert_eq!(page.contains(newer), newer_format);
        assert_eq!(page.matches("<li><a href=\"../../view/commit/").count(), 2);
    }
}

// REQ-SERVE-001, REQ-NFR-007: links that were not read are said to be that, in the same words with and without a manifest.
#[test]
fn links_that_were_not_read_are_said_to_be_that() {
    let case = full();
    let known = facts(&case.manifest);
    let nothing = SessionFacts {
        standing: Standing::NeverCaptured,
        ..known.clone()
    };
    let link = |page: &str| page.matches("<li><a href=\"../../view/commit/").count();
    let part = "<dt>Unread links</dt><dd>some records of links are of a newer format and may be about this session: update gitregister to read them</dd>";
    for facts in [&known, &nothing] {
        let page = |links| page_of(&case, facts, Content::NotHere, links);
        let none = page(Links::Whole(&[]));
        assert!(none.contains("<dt>Linked commits</dt><dd>none</dd>") && !none.contains(part));
        let some = page(Links::Part(&case.links));
        assert!(link(&some) == 2 && some.contains(part));
        let unknown = page(Links::Part(&[]));
        assert!(
            unknown.contains("<dt>Linked commits</dt><dd>none that this version can read</dd>")
        );
        assert!(unknown.contains(part));
        let unread = page(Links::NotRead);
        assert!(unread.contains(
            "<dt>Linked commits</dt><dd>not read, because the register is too large</dd>"
        ));
        assert!(!unread.contains(part));
    }
}

// REQ-SERVE-001: a session that diverged names every snapshot, and those that were scrubbed.
#[test]
fn a_session_that_diverged_names_its_snapshots() {
    let case = full();
    let mut ledger = Ledger::new();
    let body = case.manifest.body();
    let key = body.session();
    let titles =
        ["a", "b", "c"].map(|title| Manifest::new(body.clone(), Some(title.to_string())).unwrap());
    for manifest in &titles {
        let record = Record::new(Body::Session(manifest.entry().clone())).unwrap();
        assert!(ledger.insert(record));
    }
    let scrubbed = titles[0].snapshot_id();
    let tombstone = Tombstone::new(key.clone(), Some(scrubbed.clone()), time(1));
    assert!(ledger.insert(Record::new(Body::Tombstone(tombstone)).unwrap()));
    let facts = session_facts(&ledger, key);
    let Standing::Current(current) = &facts.standing else {
        panic!("no current snapshot");
    };
    let page = page_of(&case, &facts, Content::NotHere, Links::Whole(&[]));
    let summary = between(&page, "<div class=\"reader summary\">", "<details>");
    assert!(summary.contains("<dt>Diverged</dt><dd>2 current captures"));
    assert!(summary.contains(&current.shown.as_str()[..12]));
    let details = between(&page, "<summary>Session details</summary>", "</details>");
    assert!(details.contains(&format!(
        "<dt>Snapshot</dt><dd><code dir=\"auto\">{}</code><span>Identifies this capture</span></dd>",
        current.shown.as_str()
    )));
    for (name, id) in [
        ("Other current snapshots (diverged)", &current.others[0]),
        ("Scrubbed snapshots", scrubbed),
    ] {
        let fact = format!(
            "<dt>{name}</dt><dd><ul><li><code dir=\"auto\">{}</code></li></ul></dd>",
            id.as_str()
        );
        assert!(details.contains(&fact), "{name}: {page}");
    }
    assert!(HEADER.contains(key.native()));
}
