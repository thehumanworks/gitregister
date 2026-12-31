//! The pages.

use std::fs;

use register_kernel::names::SESSION_FORMAT;

use super::*;
use crate::family::started_by;
use crate::git;
use crate::import::EXAMPLE;
use crate::machines::watched;
use crate::plant::{file, git_with};
use crate::recorded::{key, linked, tombstone};

const KEY: &str = "my-agent:run_42";

fn id_of(session: &str) -> String {
    key(session).id().as_str().to_string()
}

/// Makes a commit on the branch that is checked out, with this message.
fn commit(fixture: &Fixture, message: &str) -> String {
    git(
        &fixture.code,
        &["commit", "-q", "--allow-empty", "-m", message],
    );
    fixture.id("HEAD")
}

// REQ-SERVE-001: the commits with sessions, the newest first, each with what `show` says of it; and the others when they are
// asked for.
#[test]
fn the_commits_with_their_sessions() {
    for format in ["sha1", "sha256"] {
        let fixture = Fixture::with_store(format);
        fixture.imported(EXAMPLE);
        let first = commit(&fixture, "Pick <it> up");
        fixture.ok(&["link", "HEAD", KEY]);
        let without = commit(&fixture, "Nobody's");
        let last = commit(&fixture, "The last one");
        fixture.add(vec![linked(&last, "codex:other", &["files:3"], None)]);

        let page = get(&fixture, "/").page();
        let text = read_aloud(&page);
        assert_in_order(
            &text,
            &[
                "The last one",
                &last[..12],
                "codex:other",
                "assisted: the session edited 3 files of the commit (files:3)",
                "Transcript never captured",
                "Pick <it> up",
                &first[..12],
                "Pick up issue 1.",
                "1 prompt 2 tool calls 1 response",
                KEY,
                "linked by hand",
                "Transcript here",
            ],
        );
        assert!(
            !text.contains("Nobody's") && !page.contains("<it>"),
            "{page}"
        );
        assert!(page.contains(&format!("href=\"./view/commit/{first}\"")));
        assert!(page.contains(&format!("href=\"./view/session/{}\"", id_of(KEY))));

        let all = read_aloud(&get(&fixture, "/?all=1").page());
        assert_in_order(
            &all,
            &[
                "The last one",
                "Nobody's",
                &without[..12],
                "no sessions linked",
                &first[..12],
            ],
        );
        // From another revision, by a name and by an ID.
        for rev in ["HEAD~1", &without] {
            let page = read_aloud(&get(&fixture, &format!("/?rev={rev}")).page());
            assert!(
                page.contains(&first[..12]) && !page.contains(&last[..12]),
                "{page}"
            );
        }
        // A link that somebody withdrew counts no more.
        fixture.ok(&["unlink", "HEAD", "codex:other"]);
        let text = read_aloud(&get(&fixture, "/").page());
        assert!(
            !text.contains("The last one") && text.contains(&first[..12]),
            "{text}"
        );
        let text = read_aloud(&get(&fixture, &format!("/view/commit/{last}")).page());
        assert!(
            text.contains(
                "no sessions linked: 1 was withdrawn, and 'git register show --all' shows it"
            ),
            "{text}"
        );
    }
}

// REQ-SERVE-001: 50 commits a page, and each page goes on where the one before ended, whatever was committed meanwhile.
#[test]
fn a_long_list_has_pages() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 120);
    let ids = git(&fixture.code, &["rev-list", "long"]);
    let ids: Vec<&str> = ids.lines().collect();
    let on = |page: &str| -> Vec<String> {
        let links = page.split("<h2><a href=\"./view/commit/").skip(1);
        links
            .map(|rest| rest.split('"').next().unwrap().to_string())
            .collect()
    };
    let older = |page: &str| page.contains("Older commits</a>");
    let next = |query: String| get(&fixture, &format!("/?rev=long{query}")).page();

    let first = next("&all=1".to_string());
    assert!(on(&first) == ids[..50] && older(&first));
    let second = next(format!("&all=1&after={}", ids[49]));
    assert!(on(&second) == ids[50..100] && older(&second));
    let third = next(format!("&all=1&after={}", ids[99]));
    assert!(on(&third) == ids[100..] && !older(&third));
    // Exactly the last ones, and none after the last.
    let last = next(format!("&all=1&after={}", ids[69]));
    assert!(on(&last) == ids[70..] && !older(&last));
    let none = next(format!("&all=1&after={}", ids[119]));
    assert!(on(&none).is_empty() && none.contains("No more commits."));

    // Those with sessions, which lie far apart.
    let with: Vec<&str> = ids.iter().copied().step_by(2).collect();
    let links = with
        .iter()
        .map(|id| linked(id, "codex:one", &["files:1"], None));
    fixture.add(links.collect());
    let first = next(String::new());
    assert!(on(&first) == with[..50] && older(&first));
    let second = next(format!("&after={}", with[49]));
    assert!(on(&second) == with[50..] && !older(&second));

    let gone = get(&fixture, &format!("/?rev=long&after={}", "a".repeat(40)));
    assert!(
        gone.of(404, TEXT)
            .starts_with("The commit that 'after' names")
    );
}

// REQ-SERVE-001, REQ-NFR-006: a name that is no commit is not found, and the answer does not repeat it.
#[test]
fn a_revision_that_there_is_not() {
    let fixture = Fixture::with_store("sha1");
    let tree = git(&fixture.code, &["rev-parse", "HEAD^{tree}"]);
    for rev in [
        "no-such-name",
        "HEAD~1..HEAD",
        "%5EHEAD",
        "--all",
        "-",
        "--",
        "-n1",
        "--output=x",
        "--exec=x",
        "--output=a..HEAD",
        "HEAD..--output=x",
        "HEAD%5E%7Btree%7D",
        "%ff",
        "a%0Ab",
        "a%00b",
        "%01",
        tree.trim(),
        &"a".repeat(40),
    ] {
        let sentence = get(&fixture, &format!("/?rev={rev}")).of(404, TEXT);
        assert_eq!(
            sentence,
            "What 'rev' says in the address names no commit of this repository. Look for it with 'git log --all --oneline'. Open the address that 'gitregister serve' printed.\n",
            "{rev}"
        );
    }
    // Another kind of object, and an ID of the other length.
    for id in [tree.trim(), &"a".repeat(64)] {
        let sentence = get(&fixture, &format!("/view/commit/{id}")).of(404, TEXT);
        assert!(
            sentence.starts_with("The ID in the address names no commit"),
            "{sentence}"
        );
    }
}

// REQ-SERVE-001: a repository without a commit has nothing to list, and that is no failure.
#[test]
fn a_repository_without_a_commit() {
    let fixture = Fixture::with_store("sha1");
    git(&fixture.code, &["checkout", "-q", "--orphan", "empty"]);
    let page = get(&fixture, "/").page();
    assert!(page.contains("No commit has a session."), "{page}");
}

// REQ-SERVE-001, REQ-QUERY-001: subject, author, date, and the sessions that only the message names.
#[test]
fn the_page_of_a_commit() {
    let fixture = Fixture::with_store("sha1");
    fixture.record("codex:known", "A prompt", 1);
    let id = commit(
        &fixture,
        "Fix & go\n\nAgent-Session: codex:known\nAgent-Session: codex:unknown",
    );
    let page = get(&fixture, &format!("/view/commit/{id}")).page();
    let author = git(&fixture.code, &["log", "-1", "--format=%an <%ae>"]);
    let year = git(&fixture.code, &["log", "-1", "--format=%as"]);
    assert_in_order(
        &read_aloud(&page),
        &[
            "Fix & go",
            &format!("Commit {id}"),
            &format!("Author {}", author.trim()),
            &format!("Date {}", &year[..4]),
            "no sessions linked",
            "codex:known : named in the message, not recorded",
            "codex:unknown: named in the message, not recorded",
            &format!("'git register resolve {id} --write' records them"),
        ],
    );
    // Only what is recorded has a page of its own.
    assert!(page.contains(&format!("/view/session/{}", id_of("codex:known"))));
    assert!(!page.contains(&id_of("codex:unknown")));
    // Such a commit is among those with sessions.
    assert!(get(&fixture, "/").page().contains(&id));

    // One that this clone does not have can have sessions all the same.
    let elsewhere = "b".repeat(40);
    fixture.add(vec![linked(&elsewhere, "codex:known", &["trailer"], None)]);
    let text = read_aloud(&get(&fixture, &format!("/view/commit/{elsewhere}")).page());
    assert_in_order(
        &text,
        &[
            "(not in this clone)",
            "codex:known",
            "the commit message names the session",
        ],
    );
    assert!(!text.contains("Author"), "{text}");
}

// REQ-SERVE-001: the page of a session by its ID and by its key, with the filter and the search.
#[test]
fn the_page_of_a_session() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let head = fixture.id("HEAD");
    fixture.ok(&["link", "HEAD", KEY]);
    let page = get(&fixture, &format!("/view/session/{}", id_of(KEY))).page();
    assert_eq!(get(&fixture, &format!("/view/session/{KEY}")).page(), page);
    let text = read_aloud(&page);
    assert_in_order(
        &text,
        &[
            "Linked commits",
            &head[..12],
            "Session details",
            KEY,
            "Pick up issue 1.",
        ],
    );
    assert!(page.contains(&format!("href=\"../../view/commit/{head}\"")));
    assert!(page.contains("maxlength=\"200\""), "{page}");
    assert!(!page.contains("Unread links"), "{page}");

    let prompts = read_aloud(&get(&fixture, &format!("/view/session/{KEY}?kind=prompt")).page());
    assert!(prompts.len() < text.len() && prompts.contains("Pick up issue 1."));
    let found = get(&fixture, &format!("/view/session/{KEY}?find=PICK+UP")).page();
    assert!(
        found.contains("<mark") && read_aloud(&found).contains("1 of "),
        "{found}"
    );
    let answer = get(
        &fixture,
        &format!("/view/session/{KEY}?find={}", "x".repeat(201)),
    );
    assert!(answer.of(400, TEXT).contains("'find'"));
}

// REQ-SERVE-001: a session without a transcript to show has its facts, and why there is none.
#[test]
fn a_session_without_a_transcript() {
    let fixture = Fixture::with_store("sha1");
    let head = fixture.id("HEAD");
    for (minutes, session) in [
        "codex:gone",
        "codex:newer",
        "codex:rotten",
        "codex:wrong",
        "codex:scrubbed",
        "codex:purged",
    ]
    .iter()
    .enumerate()
    {
        fixture.record(session, "A secret prompt", minutes as u64 + 1);
    }
    let scrubbed = fixture.snapshots("codex:scrubbed");
    fixture.add(vec![
        linked(&head, "codex:never", &["files:1"], None),
        tombstone("codex:scrubbed", Some(&scrubbed[0])),
        tombstone("codex:purged", None),
    ]);
    fixture.forget("codex:gone");
    fixture.replace_content("codex:newer", &[file("format", "gitregister-session 2\n")]);
    fixture.replace_content("codex:rotten", &[file("format", SESSION_FORMAT)]);
    let manifest = format!(
        "snapshots/{}/manifest",
        fixture.snapshots("codex:wrong")[0].as_str()
    );
    let wrong = [file("format", SESSION_FORMAT), file(manifest, "{}")];
    fixture.replace_content("codex:wrong", &wrong);
    for (session, words) in [
        ("codex:gone", "not here: this clone does not have it"),
        ("codex:newer", "newer format: update gitregister to read it"),
        ("codex:rotten", "damaged: run 'git register doctor'"),
        ("codex:wrong", "damaged: run 'git register doctor'"),
        ("codex:scrubbed", "scrubbed: no capture of it is left"),
        ("codex:purged", "purged at"),
        ("codex:never", "never captured"),
    ] {
        let page = get(&fixture, &format!("/view/session/{session}")).page();
        let text = read_aloud(&page);
        let title = format!("Session {}", &id_of(session)[..12]);
        assert_in_order(&text, &[&title, words, "Session details", session]);
        assert!(!text.contains("A secret prompt"), "{text}");
        let is_elsewhere = text.contains(&format!("run git register transcript --fetch {session}"));
        assert_eq!(is_elsewhere, session == "codex:gone", "{text}");
        assert_eq!(
            text.contains(&head[..12]),
            session == "codex:never",
            "{text}"
        );
        assert_eq!(
            page.contains(&format!("href=\"../../view/commit/{head}\"")),
            session == "codex:never"
        );
    }
    for name in ["codex:nobody", &"a".repeat(64)] {
        let sentence = get(&fixture, &format!("/view/session/{name}")).of(404, TEXT);
        assert_eq!(
            sentence,
            "The register has no session with this ID or key. Open the address that 'gitregister serve' printed.\n"
        );
    }
}

// REQ-SERVE-001: what a newer version recorded is not left out silently.
#[test]
fn records_of_a_newer_version_are_mentioned() {
    let fixture = Fixture::with_store("sha1");
    let head = fixture.id("HEAD");
    fixture.record("codex:one", "A prompt", 1);
    let newer = format!("{{\"commit\":\"{head}\",\"t\":\"link\",\"v\":2}}");
    fixture.plant(&[(&format!("links/{head}"), &newer)]);
    let words = "also recorded by a newer gitregister: update to see everything";
    let text = read_aloud(&get(&fixture, "/").page());
    assert_in_order(&text, &[&head[..12], words]);
    let text = read_aloud(&get(&fixture, "/view/session/codex:one").page());
    assert_in_order(
        &text,
        &[
            "Linked commits none that this version can read",
            "Unread links some records of links are of a newer format",
        ],
    );
}

// REQ-SERVE-001, REQ-NFR-009: what lies behind a commit that is not here is not listed, however long the list of Git is, and
// what lies beside it is.
#[test]
fn a_commit_that_is_missing() {
    let fixture = Fixture::with_store("sha1");
    let mut stream = String::new();
    let mut time = 1_700_000_000;
    let mut line = |branch: &str, count: usize, merge: &str| {
        for _ in 0..count {
            time += 1;
            stream += &format!(
                "commit refs/heads/{branch}\ncommitter A <a@example.com> {time} +0000\ndata 1\nx\n{merge}"
            );
        }
    };
    line("beside", 3, "");
    line("long", 3_000, "");
    line("long", 1, "merge refs/heads/beside\n");
    let unpacked = [
        "-c",
        "fastimport.unpackLimit=9999",
        "fast-import",
        "--quiet",
    ];
    git_with(&fixture.code, &unpacked, stream.as_bytes());
    git(&fixture.code, &["commit-graph", "write", "--reachable"]);
    let ids = git(&fixture.code, &["rev-list", "--first-parent", "long"]);
    let ids: Vec<&str> = ids.lines().collect();
    // A page is full with these, and Git's list is read in parts, of which the third begins at 2,000.
    let (full, behind) = (&ids[1_010..1_060], ids[2_500]);
    let beside = fixture.id("beside~1");
    let of_page = full.iter().copied().chain([behind, &beside]);
    let links = of_page.map(|id| linked(id, "codex:one", &["files:1"], None));
    fixture.add(links.collect());
    let after = format!("/?rev=long&after={}", full[49]);
    let first = get(&fixture, "/?rev=long").page();
    assert!(full.iter().all(|id| first.contains(id)) && first.contains("Older commits</a>"));
    // From here only the one in the third part is left for another page.
    let first = get(&fixture, "/?rev=long~1").page();
    assert!(first.contains(full[49]) && first.contains("Older commits</a>"));
    let next = get(&fixture, &after).page();
    assert!(next.contains(behind) && next.contains(&beside), "{next}");

    let (directory, file) = ids[1_100].split_at(2);
    fs::remove_file(format!("{}/.git/objects/{directory}/{file}", fixture.code)).unwrap();
    let next = get(&fixture, &after).page();
    assert!(!next.contains(behind) && next.contains(&beside), "{next}");
    assert!(next.contains("only those of the commits that are here are listed"));
    let all = format!("/?rev=long&all=1&after={}", ids[1_090]);
    let page = get(&fixture, &all).page();
    let listed = page.matches("<h2><a href=\"./view/commit/").count();
    assert_eq!(listed, 9 + 3);
}

// REQ-SERVE-001: a clone that lacks the older commits says so.
#[test]
fn a_shallow_clone_says_so() {
    let fixture = Fixture::new("sha1");
    let clone = fixture.dir.at("clone");
    let from = format!("file://{}", fixture.code);
    git(
        &fixture.code,
        &["clone", "-q", "--depth", "1", &from, &clone],
    );
    assert_eq!(real(&clone).ensure_store(), Ok(true));
    let page = Site::new(&mut real(&clone)).get("/?all=1").page();
    assert!(page.contains("This clone is shallow"), "{page}");
}

// REQ-CAPTURE-010, REQ-SERVE-001: every page that shows a session says who started it and leads there, and the page of a
// session says how many it started, if all of them could be looked at.
#[test]
fn the_pages_say_who_started_a_session() {
    let (main, one) = ("codex:main", "codex:one");
    let fixture = Fixture::with_store("sha1");
    fixture.record(main, "Do it", 2);
    fixture.imported(&started_by(main, one, "The first half", 1));
    fixture.ok(&["link", "HEAD", one]);
    let page = |path: &str| get(&fixture, path).page();
    let link = format!(
        "<dt>Started by</dt><dd><a href=\"ROOTview/session/{}\"><code dir=\"auto\">{main}</code></a></dd>",
        id_of(main)
    );
    let commit = format!("/view/commit/{}", fixture.id("HEAD"));
    let of = |session: &str| format!("/view/session/{session}");
    for path in ["/", &commit, &of(one)] {
        let root = if path == "/" { "./" } else { "../../" };
        assert!(page(path).contains(&link.replace("ROOT", root)), "{path}");
    }
    assert!(
        page(&format!("/view/session/{}", id_of(main)))
            .contains(&format!("<code dir=\"auto\">{main}"))
    );
    let words = |count: &str| format!("<dt>Sub-sessions</dt><dd>{count}</dd>");
    let of_main = page(&of(main));
    assert!(of_main.contains(&words("started 1 session")) && !of_main.contains("Started by"));
    assert!(!page(&of(one)).contains("Sub-sessions"));

    // One that only a newer version can read could be another one.
    let newer = "codex:newer";
    let entry = format!("{{\"session\":\"{newer}\",\"t\":\"session\",\"v\":2}}");
    let unread = "so this may be incomplete";
    assert!(!of_main.contains(unread));
    fixture.plant(&[(&format!("sessions/{}", id_of(newer)), &entry)]);
    assert!(page(&of(main)).contains(unread));

    fixture.overfill();
    let of_main = page(&of(main));
    assert!(
        of_main.contains(&words("not counted, because the register is too large")),
        "{of_main}"
    );
    // The links of the pages have the ID, which is enough there too.
    assert_eq!(page(&of(&id_of(main))), of_main);
    assert!(page(&of(one)).contains(&link.replace("ROOT", "../../")));
}

// REQ-SERVE-001, REQ-NFR-008: a long subject ends with a mark where it was cut, and a commit whose message cannot be read is
// among those that can have a session.
#[test]
fn messages_that_are_too_large() {
    let fixture = Fixture::with_store("sha1");
    let long = commit(&fixture, &"x".repeat(5_000));
    let shown = format!("{}\u{2026}", "x".repeat(4_096));
    let page = read_aloud(&get(&fixture, "/?all=1").page());
    assert_in_order(&page, &[&shown, &long[..12]]);
    let page = read_aloud(&get(&fixture, &format!("/view/commit/{long}")).page());
    assert!(page.contains(&shown) && !page.contains(&"x".repeat(4_097)));

    let mut machine = watched(real(&fixture.code));
    machine.most_messages = 0;
    let mut machine = &mut machine;
    let mut site = Site::new(&mut machine);
    let page = read_aloud(&site.get("/").page());
    let unread = "(its message is too large to be read)";
    assert_in_order(&page, &[unread, &long[..12]]);
}
