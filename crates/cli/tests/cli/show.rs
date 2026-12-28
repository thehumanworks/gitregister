//! `show`.

use std::cell::Cell;

use register_core::ids::CommitId;
use register_core::json::write;
use register_core::record::{Body, Record, SessionEntry, Void};
use register_kernel::names::{LEDGER_REF, SESSION_FORMAT};

use crate::disturbed::Disturbed;
use crate::import::{EXAMPLE, MORE};
use crate::machines::watched;
use crate::plant::{self, file};
use crate::recorded::{at, key, linked, tombstone, transcript};
use crate::{Fixture, Footprint, copy, everything, git, make, real, run_on};

const KEY: &str = "my-agent:run_42";

impl Fixture {
    /// Imports a session of its own file.
    pub fn record(&self, session: &str, prompt: &str, minutes: u64) {
        self.imported(&transcript(session, prompt, minutes));
    }
}

// REQ-QUERY-001, REQ-LINK-001, REQ-LINK-004, REQ-LINK-006, REQ-CAPTURE-005: every state that a session can be in, and the
// links with their evidence. This is the whole page.
#[test]
fn a_commit_with_sessions_in_every_state() {
    let fixture = Fixture::with_store("sha1");
    let head = fixture.id("HEAD");
    let origin = fixture.id("HEAD~1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    let marks = ["env:my-agent", "tool-commit", "files:2"];
    fixture.add(vec![
        linked(&head, KEY, &marks[..1], None),
        linked(&head, KEY, &marks[1..], None),
        linked(&head, "codex:link-only", &["files:99999", "scan"], None),
        linked(&head, "codex:copied", &["rewrite:rebase"], Some(&origin)),
        linked(&head, "codex:purged", &["files:1"], None),
        tombstone("codex:purged", None),
    ]);
    for (session, minutes) in [
        ("codex:gone", 1),
        ("codex:newer", 2),
        ("codex:rotten", 3),
        ("codex:scrubbed", 4),
    ] {
        fixture.record(session, "A prompt", minutes);
        fixture.ok(&["link", "HEAD", session]);
    }
    fixture.record("codex:two", "The one longer state", 61);
    let two = fixture.snapshots("codex:two");
    fixture.record("codex:two", "Another state", 60);
    fixture.ok(&["link", "HEAD", "codex:two"]);
    let scrubbed = fixture.snapshots("codex:scrubbed");
    fixture.add(vec![tombstone("codex:scrubbed", Some(&scrubbed[0]))]);
    fixture.forget("codex:gone");
    fixture.replace_content("codex:newer", &[file("format", "gitregister-session 2\n")]);
    fixture.replace_content(
        "codex:rotten",
        &[
            file("format", SESSION_FORMAT),
            file(
                format!(
                    "snapshots/{}/manifest",
                    fixture.snapshots("codex:rotten")[0].as_str()
                ),
                "{}",
            ),
        ],
    );
    let both = fixture.snapshots("codex:two");
    let other = both.iter().find(|id| **id != two[0]).unwrap();
    let (shown, other) = (&two[0].as_str()[..12], &other.as_str()[..12]);

    let before = fixture.everything();
    let out = fixture.ok(&["show", "HEAD"]);
    let expected = format!(
        "{head}  two
  codex:copied
    link        rewritten  copied from {origin}, which was rebased (rewrite:rebase)
    transcript  never captured
  codex:gone  codex m-1  2026-09-28 12:54 UTC  2 steps in 1 min
    link        manual     linked by hand
    transcript  not here: this clone does not have it
  codex:link-only
    link        assisted   the session edited 99,999 or more files of the commit (files:99999)
                           found afterwards by a scan (scan)
    transcript  never captured
  codex:newer  codex m-1  2026-09-28 12:55 UTC  2 steps in 2 min
    link        manual     linked by hand
    transcript  newer format: update gitregister to read it
  codex:purged
    link        assisted   the session edited 1 file of the commit (files:1)
    transcript  purged at 2026-11-18 11:06 UTC
  codex:rotten  codex m-1  2026-09-28 12:56 UTC  2 steps in 3 min
    link        manual     linked by hand
    transcript  damaged: run 'gitregister doctor'
  codex:scrubbed
    link        manual     linked by hand
    transcript  scrubbed: no capture of it is left
  codex:two  codex m-1  2026-09-28 13:54 UTC  2 steps in 1 h 1 min
    link        manual     linked by hand
    transcript  here
    diverged    2 current captures
                this is {shown}; 'gitregister transcript codex:two --snapshot <id>' also prints {other}
    prompt      The one longer state
  my-agent:run_42  My-Agent m-1  2026-09-29 17:39 UTC  4 steps in 54 s
    link        agent      the committing process had the agent's marker (env:my-agent)
                           the session edited 2 files of the commit (files:2)
                           heuristic: a shell command of the session ran when the commit was made, and names a committing Git command or printed the ID (tool-commit)
                           1 more link: 'gitregister show --all' shows it
    transcript  here
    prompt      Pick up issue 1.
",
        head = &head[..12],
        origin = &origin[..12],
    );
    pretty(&out, &expected);
    // With `--all` the other link has its own rows, and nothing else is different.
    let all = expected.replace(
        "                           1 more link: 'gitregister show --all' shows it\n",
        "    link        manual     linked by hand\n",
    );
    pretty(&fixture.ok(&["show", "HEAD", "--all"]), &all);
    assert_eq!(fixture.everything(), before);
}

// REQ-QUERY-001, DECISIONS D100: a commit was decided twice for one session, first `assisted` and then `agent`, and copied
// from two others besides. Its one row has the strongest kind with all evidence of that link, and says
// how many links it leaves out. JSON has all of them, with `--all` and without.
#[test]
fn a_session_of_a_commit_has_one_row() {
    let fixture = Fixture::with_store("sha1");
    let [head, before] = ["HEAD", "HEAD~1"].map(|name| fixture.id(name));
    let kinds = |arguments: &[&str]| -> Vec<String> {
        let json = fixture.run(&[arguments, &["--json"]].concat()).json();
        let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
        let session = &commit.get("sessions").unwrap().as_array().unwrap()[0];
        let links = session.get("links").unwrap().as_array().unwrap().iter();
        let kinds = links.map(|link| link.get("kind").unwrap().as_str().unwrap().to_string());
        kinds.collect()
    };
    let rows = |arguments: &[&str]| -> Vec<String> {
        let out = fixture.ok(arguments);
        let lines = out.lines().skip(2).map(|line| line.trim().to_string());
        lines
            .take_while(|line| !line.starts_with("transcript"))
            .collect()
    };
    let one = ["show", "HEAD"];
    let all = ["show", "HEAD", "--all"];

    let assisted = "link        assisted   the session edited 2 files of the commit (files:2)";
    fixture.add(vec![linked(&head, KEY, &["files:2"], None)]);
    assert_eq!(rows(&one), [assisted]);
    assert_eq!(rows(&all), [assisted]);

    let agent = [
        "link        agent      the committing process had the agent's marker (env:my-agent)",
        "the session edited 3 files of the commit (files:3)",
    ];
    fixture.add(vec![linked(&head, KEY, &["env:my-agent", "files:3"], None)]);
    let more = "1 more link: 'gitregister show --all' shows it";
    assert_eq!(rows(&one), [agent[0], agent[1], more]);
    assert_eq!(rows(&all), [agent[0], agent[1], assisted]);
    assert_eq!(kinds(&one), ["agent", "assisted"]);
    assert_eq!(kinds(&all), kinds(&one));

    fixture.add(vec![linked(&head, KEY, &["rewrite:amend"], Some(&before))]);
    let more = "2 more links: 'gitregister show --all' shows them";
    assert_eq!(rows(&one), [agent[0], agent[1], more]);
    assert_eq!(rows(&all).len(), 4);
    assert_eq!(kinds(&one), ["agent", "assisted", "rewritten"]);
    // The others count a session once too.
    assert!(fixture.ok(&["log", "-n", "1"]).contains(" 1 my-agent "));
}

/// Compares two texts, and shows them as they are when they differ.
fn pretty(out: &str, expected: &str) {
    assert!(out == expected, "\n--- is\n{out}\n--- expected\n{expected}");
}

// REQ-QUERY-001, REQ-LINK-009: nothing is linked, and what was withdrawn is shown when it is asked for.
#[test]
fn nothing_linked_and_withdrawn_links() {
    let fixture = Fixture::with_store("sha256");
    let head = fixture.id("HEAD");
    let hint = format!(
        "  'gitregister resolve {}' looks for commits with an equal patch\n",
        head
    );
    let nothing = format!("{}  two\n  no sessions linked\n{hint}", &head[..12]);
    assert_eq!(fixture.ok(&["show", "HEAD"]), nothing);
    fixture.timed(&["link", "HEAD", KEY]);
    fixture.timed(&["unlink", "HEAD", KEY]);
    let withdrawn =
        |says: &str| format!("{}  two\n  no sessions linked: {says}\n{hint}", &head[..12]);
    assert_eq!(
        fixture.ok(&["show", "HEAD"]),
        withdrawn("1 was withdrawn, and 'gitregister show --all' shows it")
    );
    assert_eq!(
        fixture.ok(&["show", "--all", "HEAD"]),
        format!(
            "{}  two\n  {KEY}\n    link        withdrawn at 2027-01-15 08:00 UTC\n    transcript  never captured\n",
            &head[..12]
        )
    );
    fixture.ok(&["unlink", "HEAD", "codex:2"]);
    assert_eq!(
        fixture.ok(&["show", "HEAD"]),
        withdrawn("2 were withdrawn, and 'gitregister show --all' shows them")
    );
    // One that is linked again, or beside a session that is linked, needs no such words.
    fixture.ok(&["link", "HEAD", "codex:2"]);
    assert!(!fixture.ok(&["show", "HEAD"]).contains("withdrawn"));
}

// REQ-QUERY-001, REQ-LINK-009, DECISIONS D28: the history of a pair. A withdrawal that a person answered is shown with
// `--all`, and a program gets it always.
#[test]
fn every_withdrawal_has_its_line() {
    let fixture = Fixture::with_store("sha1");
    let minute = Cell::new(0);
    let run = |arguments: &[&str]| {
        let mut machine = Disturbed::new(&fixture.code);
        machine.now += minute.get() * 60_000_000_000;
        minute.set(minute.get() + 1);
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{arguments:?}");
    };
    let start = format!("{}  two\n  {KEY}\n", &fixture.id("HEAD")[..12]);
    let page = |lines: &[&str]| {
        let lines: String = lines.iter().map(|line| format!("    {line}\n")).collect();
        format!("{start}{lines}")
    };
    let by_hand = "link        manual     linked by hand";
    let none = "transcript  never captured";
    run(&["link", "HEAD", KEY]);
    assert_eq!(
        fixture.ok(&["show", "HEAD", "--all"]),
        page(&[by_hand, none])
    );
    run(&["unlink", "HEAD", KEY]);
    run(&["link", "HEAD", KEY]);
    let first = "withdrawn   at 2027-01-15 08:01 UTC, and linked again by hand afterwards";
    assert_eq!(fixture.ok(&["show", "HEAD"]), page(&[by_hand, none]));
    assert_eq!(
        fixture.ok(&["show", "HEAD", "--all"]),
        page(&[by_hand, first, none])
    );
    run(&["unlink", "HEAD", KEY]);
    let open = "link        withdrawn at 2027-01-15 08:03 UTC";
    assert_eq!(
        fixture.ok(&["show", "HEAD", "--all"]),
        page(&[open, first, none])
    );
    // Another clone withdrew it too: each withdrawal is there.
    let other = Void::new(
        CommitId::new(&fixture.id("HEAD")).unwrap(),
        key(KEY),
        at(1_800_000_600),
    );
    fixture.add(vec![Record::new(Body::Void(other)).unwrap()]);
    let second = "link        withdrawn at 2027-01-15 08:10 UTC";
    assert_eq!(
        fixture.ok(&["show", "HEAD", "--all"]),
        page(&[open, second, first, none])
    );

    let withdrawals = |arguments: &[&str]| {
        let json = fixture.run(&[arguments, &["--json"]].concat()).json();
        let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
        let session = &commit.get("sessions").unwrap().as_array().unwrap()[0];
        write(session.get("withdrawals").unwrap())
    };
    let expected = |open: &str| {
        format!(
            "[{{\"at\":\"2027-01-15T08:01:00Z\",\"answered\":true}},{{\"at\":\"2027-01-15T08:03:00Z\",\"answered\":{open}}},{{\"at\":\"2027-01-15T08:10:00Z\",\"answered\":{open}}}]"
        )
    };
    assert_eq!(withdrawals(&["show", "HEAD", "--all"]), expected("false"));
    run(&["link", "HEAD", KEY]);
    for arguments in [&["show", "HEAD"][..], &["show", "HEAD", "--all"]] {
        assert_eq!(withdrawals(arguments), expected("true"));
    }
}

// REQ-QUERY-001: several names and ranges, in the order given, each commit once.
#[test]
fn several_commits_and_ranges() {
    let fixture = Fixture::with_store("sha1");
    fixture.commits("long", 1_002);
    let first = |out: &str| -> Vec<String> {
        let lines = out
            .lines()
            .filter(|line| !line.starts_with(' ') && !line.is_empty());
        lines.map(|line| line[..12].to_string()).collect()
    };
    let ids: Vec<String> = ["HEAD~1", "HEAD"]
        .map(|name| fixture.id(name)[..12].to_string())
        .into();
    let out = fixture.ok(&["show", "HEAD~1", "HEAD", "HEAD~1"]);
    assert_eq!(first(&out), ids);
    assert_eq!(
        out.matches("\n\n").count(),
        1,
        "one empty line between two commits"
    );
    // A range, and one that is empty.
    assert_eq!(first(&fixture.ok(&["show", "HEAD~1..HEAD"])), ids[1..]);
    assert_eq!(
        first(&fixture.ok(&["show", "HEAD~1..HEAD", "HEAD~1"])),
        [&*ids[1], &ids[0]]
    );
    assert_eq!(fixture.ok(&["show", "HEAD..HEAD"]), "");

    assert_eq!(
        first(&fixture.ok(&["show", "long~1000..long"])).len(),
        1_000
    );
    let err = fixture.refused(&["show", "long~1001..long"]);
    assert_eq!(
        err,
        "gitregister: 'long~1001..long' has 1,001 commits, and at most 1,000 are shown at once. Name a shorter range.\n"
    );
    for name in ["nope..HEAD", "HEAD..nope", ".."] {
        let ran = fixture.run(&["show", name]);
        assert_eq!(
            ran.status,
            if name == ".." { 0 } else { 2 },
            "{name}: {}",
            ran.err
        );
    }
}

// REQ-QUERY-001, ARCHITECTURE section 7.3: a range in a shallow clone says that it can be cut off.
#[test]
fn a_range_in_a_shallow_clone() {
    let fixture = Fixture::with_store("sha1");
    let shallow = fixture.dir.at("shallow");
    let from = format!("file://{}", fixture.code);
    git(
        fixture.dir.path(),
        &["clone", "-q", "--depth=1", &from, &shallow],
    );
    let run = |arguments: &[&str]| run_on(arguments, real(&shallow));
    assert_eq!(run(&["init"]).status, 0);
    let note = "This clone is shallow: a range has only those of its commits that are here.\n";
    for (arguments, is_cut) in [
        (&["show", "HEAD"][..], false),
        (&["show", "HEAD..HEAD"], true),
        (&["sessions"], false),
        (&["sessions", "HEAD"], true),
        (&["sessions", "--path", "file"], true),
    ] {
        let ran = run(arguments);
        assert_eq!(
            (ran.status, ran.out.ends_with(note)),
            (0, is_cut),
            "{arguments:?} {}",
            ran.out
        );
        let json = run(&[arguments, &["--json"]].concat()).json();
        assert_eq!(json.get("rangeIsCut").unwrap().as_bool(), Some(is_cut));
    }
    // Nothing stands before the note, so no empty line does.
    assert_eq!(run(&["show", "HEAD..HEAD"]).out, note);
    let id = fixture.id("HEAD~1");
    let out = run(&["show", &id]).out;
    assert_eq!(
        out,
        format!("{}  (not in this clone)\n  no sessions linked\n", &id[..12])
    );
}

// REQ-QUERY-001: how a session began, and how much of it was left out.
#[test]
fn a_long_prompt_is_cut() {
    let fixture = Fixture::with_store("sha1");
    fixture.record("codex:1", r"\n\nfirst\n\n  third\nfourth\nfifth\n", 1);
    fixture.record("codex:2", &"é".repeat(130), 1);
    fixture.ok(&["link", "HEAD", "codex:1"]);
    fixture.ok(&["link", "HEAD~1", "codex:2"]);
    let out = fixture.ok(&["show", "HEAD"]);
    let ends =
        "    prompt      first\n\n                  third\n                (13 bytes left out)\n";
    assert!(
        out.replace("                \n", "\n").ends_with(ends),
        "{out}"
    );
    let out = fixture.ok(&["show", "HEAD~1"]);
    let start = format!(
        "    prompt      {}\n                (20 bytes left out)\n",
        "é".repeat(120)
    );
    assert!(out.ends_with(&start), "{out}");
    // More than a manifest keeps: 1,999 bytes, of which 239 are shown.
    fixture.record("codex:3", &"word ".repeat(400), 1);
    fixture.ok(&["unlink", "HEAD", "codex:1"]);
    fixture.ok(&["link", "HEAD", "codex:3"]);
    let shown = "word ".repeat(48);
    let shown = shown.trim_end();
    let out = fixture.ok(&["show", "HEAD"]);
    let ends = format!("    prompt      {shown}\n                (1,760 bytes left out)\n");
    assert!(out.ends_with(&ends), "{out}");
    let json = fixture.run(&["show", "HEAD", "--json"]).out;
    let expected = format!("\"firstPrompt\":{{\"text\":\"{shown}\",\"bytesLeftOut\":1760}}");
    assert!(json.contains(&expected), "{json}");
}

// REQ-QUERY-001: the title stands there when it says something else than the first prompt.
#[test]
fn a_title_that_is_the_first_prompt_is_not_repeated() {
    let fixture = Fixture::with_store("sha1");
    let long = format!("Fix  the\\tparser.\\n\\n{}", "word ".repeat(80));
    let silent = transcript("codex:silent", "Pick up", 1).replace("prompt", "response");
    let claude = |title: &str| {
        format!(
            "{{\"parentUuid\":null,\"isSidechain\":false,\"type\":\"user\",\"uuid\":\"u1\",\"cwd\":\"/work\",\"version\":\"2.1.356\",\"sessionId\":\"s1\",\"timestamp\":\"2026-09-29T17:38:18.000Z\",\"message\":{{\"role\":\"user\",\"content\":\"Pick up issue 1.\"}}}}\n{title}"
        )
    };
    let named = r#"{"type":"ai-title","aiTitle":"Parser repair","sessionId":"s1"}"#;
    for (text, session, title) in [
        (transcript("codex:long", &long, 1), "codex:long", None),
        (silent, "codex:silent", None),
        (claude(""), "claude-code:s1", None),
        (claude(named), "claude-code:s1", Some("Parser repair")),
    ] {
        fixture.imported(&text);
        fixture.ok(&["link", "HEAD", session]);
        let out = fixture.ok(&["show", "HEAD"]);
        let shown = out
            .lines()
            .find_map(|line| line.strip_prefix("    title       "));
        assert_eq!(shown, title, "{out}");
        assert_eq!(out.contains("    prompt      "), session != "codex:silent");
        // A program gets the title in any case, and `sessions` shows it.
        let json = fixture.run(&["show", "HEAD", "--json"]).out;
        assert_eq!(json.contains("\"title\":"), session != "codex:silent");
        fixture.ok(&["unlink", "HEAD", session]);
    }
    assert!(fixture.ok(&["sessions"]).contains("Parser repair"));
}

// REQ-NFR-007: a record that a newer version wrote is never read as nothing.
#[test]
fn records_of_a_newer_version_are_mentioned() {
    let says = "also recorded by a newer gitregister: update to see everything";
    let fixture = Fixture::with_store("sha1");
    let [one, two] = ["HEAD", "HEAD~1"].map(|name| fixture.id(name));
    let session = key(KEY).id().as_str().to_string();
    fixture.ok(&["link", "HEAD~1", KEY]);
    fixture.plant(&[(
        &format!("links/{one}"),
        &format!("{{\"commit\":\"{one}\",\"t\":\"link\",\"v\":2}}"),
    )]);
    let out = fixture.ok(&["show", "HEAD"]);
    assert_eq!(
        out,
        format!(
            "{0}  two\n  no sessions linked\n  'gitregister resolve {one}' looks for commits with an equal patch\n  {says}\n",
            &one[..12]
        )
    );
    assert!(!fixture.ok(&["show", "HEAD~1"]).contains(says));

    fixture.plant(&[(
        &format!("sessions/{session}"),
        &format!("{{\"session\":\"{KEY}\",\"t\":\"session\",\"v\":2}}"),
    )]);
    let out = fixture.ok(&["show", "HEAD~1"]);
    let ends = format!("    transcript  newer format: update gitregister to read it\n    {says}\n");
    assert!(out.ends_with(&ends), "{out}");
    let json = fixture.run(&["show", &two, "--json"]).json();
    let commit = &json.get("commits").unwrap().as_array().unwrap()[0];
    let session = &commit.get("sessions").unwrap().as_array().unwrap()[0];
    assert_eq!(
        commit.get("mayBeIncomplete").unwrap().as_bool(),
        Some(false)
    );
    assert_eq!(
        session.get("mayBeIncomplete").unwrap().as_bool(),
        Some(true)
    );

    // A whole class that this version does not know: it cannot tell what the records are about.
    let unknown = "The register has records of a kind that only a newer gitregister knows";
    assert!(!out.contains(unknown));
    fixture.plant(&[(&format!("notes/{two}"), "{\"t\":\"note\",\"v\":1}")]);
    for arguments in [&["show", "HEAD"][..], &["sessions"], &["sessions", "HEAD"]] {
        assert!(fixture.ok(arguments).contains(unknown), "{arguments:?}");
        let json = fixture.run(&[arguments, &["--json"]].concat()).json();
        assert_eq!(json.get("mayBeIncomplete").unwrap().as_bool(), Some(true));
    }
    let out = fixture.ok(&["show", "HEAD"]);
    assert!(out.contains(&format!("\n\n{unknown}")), "{out}");
}

// REQ-NFR-005, REQ-QUERY-001: `show` says how five sessions began, and no command of Git that it runs prints a transcript.
#[test]
fn show_reads_no_transcript() {
    let fixture = Fixture::with_store("sha1");
    let named = "{\"uuid\":\"u1\",\"type\":\"user\",\"sessionId\":\"s1\",\"timestamp\":\"2026-09-29T17:38:18.000Z\",\"message\":{\"role\":\"user\",\"content\":\"Prompt number 4\"}}\n{\"type\":\"ai-title\",\"aiTitle\":\"A name\",\"sessionId\":\"s1\"}\n";
    let mut sessions: Vec<String> = (0..4).map(|number| format!("codex:{number}")).collect();
    for (number, session) in sessions.iter().enumerate() {
        fixture.record(session, &format!("Prompt number {number}"), 1);
    }
    fixture.imported(named);
    sessions.push("claude-code:s1".to_string());
    let blob = |session: &str, file: &str| {
        let name = register_kernel::names::session_ref(key(session).id().as_str()).unwrap();
        let snapshot = &fixture.snapshots(session)[0];
        let path = format!("{name}:snapshots/{}/{file}", snapshot.as_str());
        git(fixture.store(), &["rev-parse", &path])
            .trim()
            .to_string()
    };
    let blobs = |file: &str| -> Vec<String> {
        let sessions = sessions.iter();
        sessions.map(|session| blob(session, file)).collect()
    };
    let (manifests, transcripts) = (blobs("manifest"), blobs("transcript"));
    for session in &sessions {
        fixture.ok(&["link", "HEAD", session]);
    }
    // How many of these blobs the commands print. A command that only measures prints none.
    let read = |arguments: &[&str], blobs: &[String]| {
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, 0, "{}", ran.err);
        let printing = machine
            .given
            .iter()
            .filter(|(command, _)| !command.contains("--batch-check"))
            .map(|(command, input)| format!("{command}\n{input}"));
        let printing: String = printing.collect();
        // Nor does one name a transcript by its path.
        assert!(arguments[0] == "transcript" || !printing.contains("/transcript"));
        let found = blobs.iter().filter(|blob| printing.contains(*blob)).count();
        (found, ran.out)
    };
    for arguments in [&["show", "HEAD"][..], &["show", "HEAD", "--json"]] {
        let (found, out) = read(arguments, &transcripts);
        assert_eq!(found, 0, "{arguments:?}");
        for number in 0..5 {
            assert!(out.contains(&format!("Prompt number {number}")), "{out}");
        }
        // The search finds what is read.
        assert_eq!(read(arguments, &manifests).0, 5, "{arguments:?}");
    }
    let one = &["transcript", "claude-code:s1"];
    assert_eq!(read(one, &transcripts).0, 1);
}

// REQ-NFR-005, ARCHITECTURE section 5.7: a few commands of Git however many sessions there are, no lock, and no file of
// anybody changed.
#[test]
fn queries_only_read_and_ask_git_little() {
    let fixture = Fixture::with_store("sha1");
    for number in 0..5 {
        let session = format!("codex:{number}");
        fixture.record(&session, "A prompt", number);
        fixture.ok(&["link", "HEAD", &session]);
    }
    let (before, footprint) = (fixture.everything(), Footprint::of(&fixture.code));
    let whole = everything(fixture.dir.path().to_str().unwrap());
    for (arguments, most) in [
        (&["show", "HEAD"][..], 12),
        (&["show", "HEAD", "--json"], 12),
        (&["sessions"], 7),
        (&["sessions", "HEAD~1..HEAD", "--path", "file"], 19),
        (&["transcript", "codex:1"], 9),
        (&["transcript", "codex:1", "--format", "html"], 9),
    ] {
        let mut machine = watched(real(&fixture.code));
        assert_eq!(run_on(arguments, &mut machine).status, 0);
        let commands = machine
            .calls
            .iter()
            .filter(|call| call.contains(": git "))
            .count();
        assert!(
            commands <= most,
            "{arguments:?}: {commands}\n{:#?}",
            machine.calls
        );
        assert!(!machine.calls.iter().any(|call| call.contains("_lock ")));
    }
    assert_eq!(fixture.everything(), before);
    assert_eq!(Footprint::of(&fixture.code), footprint);
    assert_eq!(everything(fixture.dir.path().to_str().unwrap()), whole);
}

// REQ-CAPTURE-005: a capture that takes the place of another at any point of a query does not make it look as if the
// transcript was never here.
#[test]
fn a_capture_during_a_query_is_waited_out() {
    let fixture = std::rc::Rc::new(Fixture::with_store("sha1"));
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    for arguments in [&["show", "HEAD"][..], &["sessions"], &["transcript", KEY]] {
        let mut machine = watched(real(&fixture.code));
        assert_eq!(run_on(arguments, &mut machine).status, 0);
        let is_git = |call: &&String| call.contains(": git ");
        let commands = machine.calls.iter().filter(is_git).count();
        let mut restarts = 0;
        for at in 1..=commands {
            copy(&start, &register);
            let mut machine = watched(real(&fixture.code));
            let (other, mut count) = (fixture.clone(), 0);
            machine.meanwhile = Some(Box::new(move |_| {
                count += 1;
                if count == at {
                    other.imported(&[EXAMPLE, MORE].concat());
                }
            }));
            let ran = run_on(arguments, &mut machine);
            assert_eq!(
                (ran.status, ran.err.as_str()),
                (0, ""),
                "{arguments:?} {at}"
            );
            assert!(!ran.out.contains("not here"), "{at} {}", ran.out);
            restarts += usize::from(machine.calls.iter().filter(is_git).count() > commands);
        }
        assert!(restarts > 0, "{arguments:?}");
    }
}

// REQ-QUERY-001, FORMATS section 4: the store has a snapshot that the ledger does not describe, or a manifest without its
// transcript.
#[test]
fn content_that_the_ledger_does_not_describe_is_not_shown() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    let snapshot = fixture.snapshots(KEY)[0].as_str().to_string();
    let name = register_kernel::names::session_ref(key(KEY).id().as_str()).unwrap();
    let manifest = git(
        fixture.store(),
        &[
            "cat-file",
            "blob",
            &format!("{name}:snapshots/{snapshot}/manifest"),
        ],
    );
    let of = |path: &str, content: &str| file(format!("snapshots/{snapshot}/{path}"), content);
    for files in [
        vec![plant::session_format(), of("manifest", &manifest)],
        vec![plant::session_format(), of("transcript", EXAMPLE)],
        vec![
            plant::session_format(),
            of("manifest", &manifest),
            of("transcript", "short"),
        ],
        vec![of("manifest", &manifest), of("transcript", EXAMPLE)],
    ] {
        fixture.replace_content(KEY, &files);
        let out = fixture.ok(&["show", "HEAD"]);
        assert!(
            out.contains("transcript  damaged: run 'gitregister doctor'"),
            "{out}"
        );
        assert!(!out.contains("title"));
        let ran = fixture.run(&["transcript", KEY]);
        assert_eq!((ran.status, ran.out.as_str()), (2, ""), "{}", ran.err);
    }
    // The right size and other bytes: `show` does not open them. What it says is the manifest's.
    let forged = EXAMPLE.replace("Pick up issue 1", "Drop it all now");
    assert_eq!(forged.len(), EXAMPLE.len());
    fixture.replace_content(
        KEY,
        &[
            plant::session_format(),
            of("manifest", &manifest),
            of("transcript", &forged),
        ],
    );
    let out = fixture.ok(&["show", "HEAD"]);
    assert!(out.ends_with("    prompt      Pick up issue 1.\n"), "{out}");
    assert_eq!(fixture.run(&["transcript", KEY]).status, 2);
}

// REQ-NFR-008, FORMATS section 3.3: the only entry of the ledger says something else than the manifest that is stored under
// the same ID. Neither the title nor the transcript is shown for it.
#[test]
fn a_manifest_that_the_ledger_contradicts_is_not_shown() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let snapshot = fixture.snapshots(KEY)[0].clone();
    git(fixture.store(), &["update-ref", "-d", LEDGER_REF]);
    let other = make::manifest(&key(KEY), 5, b"other");
    let lie = SessionEntry::new(snapshot, other.body().clone()).unwrap();
    fixture.add(vec![Record::new(Body::Session(lie)).unwrap()]);
    fixture.ok(&["link", "HEAD", KEY]);
    for arguments in [&["show", "HEAD"][..], &["sessions"]] {
        let out = fixture.ok(arguments);
        assert!(out.contains("damaged") && !out.contains("Pick up"), "{out}");
    }
    let err = fixture.refused(&["transcript", KEY]);
    assert!(
        err.contains("is damaged") && err.contains("The ledger does not describe the manifest"),
        "{err}"
    );
}

// REQ-NFR-006: Git fails, or gives something else than what was asked for: no query answers as if nothing was there.
#[test]
fn a_git_that_fails_is_a_failure_of_the_query() {
    use crate::disturbed::Fault;
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    for arguments in [
        &["show", "HEAD~1..HEAD"][..],
        &["sessions"],
        &["sessions", "HEAD", "--path", "file"],
        &["transcript", &key(KEY).id().as_str()[..8]],
    ] {
        let mut machine = Disturbed::new(&fixture.code);
        let expected = run_on(arguments, &mut machine);
        assert_eq!(expected.status, 0);
        let mut queue = 0;
        for at in 1..=machine.calls {
            let mut machine = Disturbed::new(&fixture.code);
            // The failure of the look at the queue goes to the log.
            machine.drains = true;
            machine.fault = Some((at, Fault::Fails));
            let ran = run_on(arguments, &mut machine);
            assert_eq!(ran.err.lines().count(), 1);
            // When it is the look at the queue that fails, the answer is right as far as it goes, and says so.
            if ran.err.contains("the events that wait") {
                assert_eq!((ran.status, ran.out), (0, expected.out.clone()));
                queue += 1;
                continue;
            }
            assert_eq!(
                (ran.status, ran.out.as_str()),
                (2, ""),
                "{arguments:?} at {at}"
            );
        }
        assert!((1..machine.calls / 2).contains(&queue), "{queue}");
    }
}
