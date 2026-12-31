//! That a session which belongs to others is not shown as if it stood alone (REQ-CAPTURE-010).

use register_core::http::List;
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::query::{Standing, commit_sessions};
use register_core::record::{Link, LinkKind};
use register_render::html::viewer::{Commit, Commits, Known, Linked, commit_page, commits_page};

use super::support::{PARENT, Said, families};
use super::*;

fn link_to_parent() -> String {
    let id = SessionKey::new(PARENT).unwrap();
    let id = id.id().as_str();
    format!(
        "<div><dt>Started by</dt><dd><a href=\"../../view/session/{id}\"><code dir=\"auto\">{PARENT}</code></a></dd></div>\n"
    )
}

// REQ-CAPTURE-010, REQ-SERVE-001: the overview says both as the pages of `transcript` do, below the linked commits, and leads to
// the session that started it, whether the transcript is here, elsewhere or purged.
#[test]
fn the_page_of_a_session_says_who_started_it() {
    for (case, started, expected) in families() {
        let known = facts(&case.manifest);
        let purged = SessionFacts {
            standing: Standing::Purged {
                at: Time::new(1_766_430_000).unwrap(),
            },
            ..known.clone()
        };
        let mut lines = String::new();
        for (name, value) in expected {
            match value {
                Said::Text(_) => lines += &link_to_parent(),
                Said::Ours(words) => {
                    lines += &format!("<div><dt>{name}</dt><dd>{words}</dd></div>\n");
                }
                Said::Commits(_) => unreachable!(),
            }
        }
        for (facts, content) in [
            (&known, Content::Here(&case.manifest)),
            (&known, Content::NotHere),
            (&purged, Content::NotHere),
        ] {
            let page = SessionPage {
                facts,
                content,
                links: Links::Whole(&case.links),
                started,
                view: &View::default(),
                register: Register::default(),
            };
            let entries = case.entries.clone().map(Vec::into_iter);
            let mut out = String::new();
            session_page(&page, entries, &mut out).unwrap();
            let (_, tail) = out.split_once("<dt>Linked commits</dt>").unwrap();
            let (_, tail) = tail.split_once("</div>\n").unwrap();
            let (said, _) = tail.split_once("</dl>\n").unwrap();
            let said = said.split("<div><dt>Transcript</dt>").next().unwrap();
            assert_eq!(said, lines);
        }
    }
}

// REQ-CAPTURE-010, REQ-SERVE-001: so do the pages of commits, where nobody counts how many a session started.
#[test]
fn the_pages_of_commits_say_who_started_a_session() {
    for (case, _, _) in families() {
        let has_parent = case.manifest.body().parent().is_some();
        let mut ledger = Ledger::new();
        let entry = Body::Session(case.manifest.entry().clone());
        let commit = CommitId::new(&"1".repeat(40)).unwrap();
        let session = case.manifest.body().session().clone();
        let link = Link::new(
            commit.clone(),
            session,
            LinkKind::Manual,
            Vec::new(),
            None,
            Vec::new(),
            Time::new(1).unwrap(),
        );
        for body in [entry, Body::Link(link.unwrap())] {
            assert!(ledger.insert(Record::new(body).unwrap()));
        }
        let answer = commit_sessions(&ledger, &commit, false);
        for content in [Content::Here(&case.manifest), Content::NotHere] {
            let commit = Commit {
                id: &commit,
                known: Known::NotAsked,
                author: None,
                sessions: vec![Linked {
                    session: &answer.sessions[0],
                    content,
                }],
                withdrawn: 0,
                named: &[],
                names_more: false,
                newer_format: false,
            };
            let (mut one, mut list) = (String::new(), String::new());
            commit_page(&commit, Register::default(), &mut one).unwrap();
            let commits = Commits {
                list: &List::default(),
                commits: std::slice::from_ref(&commit),
                has_more: false,
                is_cut: false,
            };
            commits_page(&commits, Register::default(), &mut list).unwrap();
            for (page, root) in [(one, "../../"), (list, "./")] {
                let parent = link_to_parent().replace("../../", root);
                let details = between(&page, "<details>", "</details>");
                let first = format!("{parent}<div><dt>Link</dt>");
                assert_eq!(details.contains(&first), has_parent, "{page}");
                assert_eq!(page.contains("Started by"), has_parent);
                assert!(!page.contains("Sub-sessions"));
            }
        }
    }
}
