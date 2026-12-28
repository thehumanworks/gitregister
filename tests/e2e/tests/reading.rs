//! The commands that read history (`log`, `blame`, `resolve` and the named sessions of `show`; `check` is in
//! `reading_check.rs`), written from
//! ARCHITECTURE §5.7, §7.3, §7.5 and FORMATS §3, §7, §8 alone.
//!
//! Every query runs through `Repo::ask`, which compares the code repository and the register before and after, and every
//! document through `reading::shaped`, which knows the members that FORMATS §8 lists. "Reading 3" in a comment is the
//! third place of the report M5-6 where the specification allows two readings.

use e2e::reading::{
    AGENT, AT, MANUAL, ONE, THREE, TRAILER, TWO, agent_link, branch, capture, flag, ids, keys,
    leave_the_queue_unread, lineage, moving_git, naming, nested, newer, on_each_git, plain, quiet,
    quiet_with, rev_list, with_json,
};
use e2e::{Format, Json, Repo, Run, Sandbox, Started, link_record, next_second, text, void_record};

/// Checks that nothing but tabs in the output could steer a terminal.
fn is_safe_but_for_tabs(run: &Run) {
    let without = Run {
        command: run.command.clone(),
        status: run.status,
        stdout: run.out().replace('\t', " ").into_bytes(),
        stderr: run.stderr.clone(),
    };
    without.is_safe_for_a_terminal();
}

// ---------------------------------------------------------------------------------------------- messages as input

/// Each line form with `KEY` for a session key, and whether it names a session (FORMATS §7, "Reading").
const LINES: &[(&[u8], bool)] = &[
    (b"Agent-Session: KEY", true),
    (b"agent-session: KEY", true),
    (b"AGENT-SESSION: KEY", true),
    (b"aGeNt-sEsSiOn: KEY", true),
    (b"Agent-Session:KEY", true),
    (b"Agent-Session: \t  KEY", true),
    (b"  Agent-Session: KEY", true),
    (b"\tAgent-Session: KEY", true),
    (b"Agent-Session: KEY \t ", true),
    (b"Agent-Session: KEY\r", true),
    (b" agent-session:KEY \t\r", true),
    (b"Agent-Session : KEY", false),
    (b"Agent-Session KEY", false),
    (b"Agent-Session= KEY", false),
    (b"Agent-Session:: KEY", false),
    (b"Agent-Sessions: KEY", false),
    (b"Agent_Session: KEY", false),
    (b"My-Agent-Session: KEY", false),
    (b"> Agent-Session: KEY", false),
    (b"* Agent-Session: KEY", false),
    (b"See Agent-Session: KEY", false),
    (b"The work is KEY and nothing else", false),
    (b"KEY", false),
    (b"Agent-Session: KEY, and more", false),
    (b"Agent-Session: KEY more", false),
    (b"Agent-Session: KEY my-agent:x", false),
    (b"Agent-Session: KEY (main)", false),
    (b"Agent-Session: \"KEY\"", false),
    (b"Agent-Session: <KEY>", false),
    (b"Agent-Session: KEY/x", false),
    (b"Agent-Session: KEY\r\r", false),
    (b"some words\rAgent-Session: KEY", false),
    (b"Agent-Session:\x0bKEY", false),
    ("Agent-Session:\u{a0}KEY".as_bytes(), false),
    ("Agent-Se\u{17f}\u{17f}ion: KEY".as_bytes(), false),
    ("Agent-Session: KEY\u{200b}".as_bytes(), false),
    (b"Agent-Session: KEY\xff", false),
    (b"\xffAgent-Session: KEY", false),
    (b"Agent-Session:", false),
    (b"Agent-Session: my-agent", false),
    (b"Agent-Session: my-agent:", false),
    (b"Agent-Session: :run", false),
    (b"Agent-Session: My-Agent:run", false),
    (b"Agent-Session: my-agent-:run", false),
    (b"Agent-Session: my_agent:run", false),
];

/// The line with `key` in the place of `KEY`.
fn line_with(line: &[u8], key: &str) -> Vec<u8> {
    match line.windows(3).position(|part| part == b"KEY") {
        Some(at) => [&line[..at], key.as_bytes(), &line[at + 3..]].concat(),
        None => line.to_vec(),
    }
}

// Scenario 5. REQ-LINEAGE-002, REQ-NFR-008: a squash whose body holds the messages of the originals would lose their
// sessions, or a sentence that mentions a session would be taken for a statement.
#[test]
fn every_line_form_that_names_a_session_is_read_and_no_other() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        // All in one message, each with a key of its own, and then each alone, where it is the subject too.
        let mut message = b"Bytes that are not UTF-8: \xe9\xff\n\n".to_vec();
        let mut expected = Vec::new();
        for (n, (line, is_read)) in LINES.iter().enumerate() {
            let key = format!("my-agent:line_{n}");
            message.extend(line_with(line, &key));
            message.push(b'\n');
            if *is_read {
                expected.push(key);
                // The next line begins a paragraph: a squash leaves the lines of its commits in the middle of the message.
                message.push(b'\n');
            }
        }
        // The last line has no line feed.
        message.extend(b"Agent-Session: my-agent:last");
        expected.push("my-agent:last".to_string());
        let all = repo.commit_raw(&[], &message);
        let document = repo.ask_json(&["show", &all]);
        assert_eq!(keys(document.at("commits.0.named")), expected);
        assert!(!flag(&document, "commits.0.mayBeIncomplete"));
        let mut alone = Vec::new();
        for (line, is_read) in LINES {
            let line = line_with(line, ONE);
            let mut expected = repo.commit_raw(&[], &line);
            if *is_read {
                expected.push_str(&format!(" {ONE}"));
            }
            alone.push(expected);
        }
        alone.reverse();
        assert_eq!(repo.named_by(&["log", &format!("{all}..HEAD")]), alone);
    });
}

// Scenario 5. REQ-LINEAGE-002: the grammar of a key (FORMATS §2) has two limits, and a key at a limit is a key.
#[test]
fn a_key_is_read_up_to_its_limits() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let (provider, native) = ("p".repeat(32), "n".repeat(128));
        let longest = format!("{provider}:{native}");
        let message = format!(
            "Limits\n\nAgent-Session: {longest}\nAgent-Session: p{provider}:x\nAgent-Session: my-agent:n{native}\nAgent-Session: 0:._-\n"
        );
        let commit = repo.commit_raw(&[], message.as_bytes());
        assert_eq!(
            repo.named_by(&["show", &commit]),
            [format!("{commit} {longest} 0:._-")]
        );
    });
}

// Scenario 5. REQ-LINEAGE-002, REQ-NFR-008: a message can name any number of sessions. 64 are read, and only a message that
// names more may be incomplete.
#[test]
fn sixty_four_named_sessions_are_read_and_more_are_said() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let all: Vec<String> = (0..65).map(|n| format!("my-agent:n{n}")).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        // The first key a second time at the end: each counts once.
        let whole = repo.commit_raw(&[], &naming("64", &[&all[..64], &all[..1]].concat()));
        let more = repo.commit_raw(&[], &naming("65", &all));
        let document = repo.ask_json(&["show", &whole, &more]);
        for (n, is_cut) in [(0, false), (1, true)] {
            let commit = document.at(&format!("commits.{n}"));
            assert_eq!(keys(commit.at("named")), all[..64]);
            assert_eq!(flag(commit, "mayBeIncomplete"), is_cut, "commit {n}");
        }
        assert!(flag(&document, "mayBeIncomplete"));
        // `log` marks the one, and a filter is in doubt about neither (ARCHITECTURE §5.7).
        let run = repo.ask(&["log", "HEAD~2..HEAD"]);
        assert!(
            column(&run, &more, "65").ends_with('?'),
            "{}",
            run.describe()
        );
        assert!(
            !column(&run, &whole, "64").ends_with('?'),
            "{}",
            run.describe()
        );
        let kept = repo.ask_json(&["log", "HEAD~2..HEAD", "--no-agent"]);
        assert_eq!(ids(&kept), [""; 0]);
        assert!(!flag(&kept, "mayBeIncomplete"));
    });
}

// Scenarios 1 and 5. REQ-LINEAGE-002: the four commands would disagree on what a commit's message says, or a session would be
// shown both as linked and as named.
#[test]
fn a_named_session_is_listed_apart_from_the_links_by_every_command() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        capture(sandbox, &repo, TWO, "Pick up issue 2.");
        let message = naming("Name three", &[THREE, ONE, TWO]);
        let commit = repo.commit_raw(&[("a.txt", "a\n")], &message);
        let range = format!("{commit}~1..{commit}");
        let commands: [&[&str]; 4] = [
            &["show", &commit],
            &["log", &range],
            &["blame", "a.txt"],
            &["resolve", &commit],
        ];
        let expect = |named: &[&str]| {
            let line = [&[commit.as_str()], named].concat().join(" ");
            for args in commands {
                assert_eq!(repo.named_by(args), std::slice::from_ref(&line), "{args:?}");
            }
        };
        expect(&[THREE, ONE, TWO]);
        // Only of the captured session the ledger has an entry.
        let document = repo.ask_json(&["show", &commit]);
        for (n, has_entry) in [(0, false), (1, false), (2, true)] {
            let named = document.at("commits.0.named").items();
            assert_eq!(flag(&named[n], "hasEntry"), has_entry, "{:?}", named[n]);
        }
        let run = repo.ask(&["show", &commit]);
        run.ok().says("named in the message, not recorded");
        // A link that counts takes a session out of the list, whatever its kind; a withdrawal does too.
        agent_link(&repo, &commit, ONE);
        expect(&[THREE, TWO]);
        repo.register(&["unlink", &commit, THREE]).ok();
        expect(&[TWO]);
        repo.register(&["unlink", &commit, ONE]).ok();
        expect(&[TWO]);
        let document = repo.ask_json(&["show", &commit]);
        assert_eq!(keys(document.at("commits.0.sessions")), [""; 0]);
        // `sessions` is the catalogue of what is recorded: with a range it lists no session that is only named.
        let run = repo.ask(&["sessions", &range, "--json"]);
        assert_eq!(keys(run.ok().json().at("sessions")), [""; 0]);
    });
}

// Scenario 5. REQ-LINEAGE-005, REQ-QUERY-006: the command that a person copies from the output would name another commit, or
// not work. `show` offers `resolve` for a commit whose message names a session.
#[test]
fn the_resolve_command_that_show_offers_records_the_session() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let commit = repo.commit_raw(&[], &naming("Name one", &[ONE]));
        // A branch whose name is the start of the ID wins over the ID in Git.
        repo.git(&["branch", &commit[..12], "HEAD~1"]);
        let run = repo.ask(&["show", "HEAD"]);
        let offered = offered_commands(run.ok());
        assert_eq!(offered, [["resolve", &commit, "--write"]]);
        let args: Vec<&str> = offered[0].iter().map(String::as_str).collect();
        repo.register_watched(&args).ok();
        let document = repo.ask_json(&["show", &commit]);
        assert_eq!(keys(document.at("commits.0.sessions")), [ONE]);
    });
}

/// The `resolve` commands with `--write` that an output offers between quotes, as arguments.
fn offered_commands(run: &Run) -> Vec<Vec<String>> {
    let out = run.out();
    let quoted = out.split(['\'', '`']).filter_map(|part| {
        let words: Vec<String> = part.split_whitespace().map(str::to_string).collect();
        let at = words.iter().position(|word| word == "resolve")?;
        let is_whole = at > 0 && words.iter().any(|word| word == "--write");
        is_whole.then(|| words[at..].to_vec())
    });
    quoted.collect()
}

// ----------------------------------------------------------------------------------------------------------- log

/// The sessions column of the line that `log` printed for a commit: what stands between its digits and its subject.
#[track_caller]
fn column(run: &Run, commit: &str, subject: &str) -> String {
    let out = run.out();
    let mut lines = out.lines().filter(|line| {
        let digits = line.split(' ').next().unwrap();
        digits.len() >= 7 && commit.starts_with(digits)
    });
    let line = lines
        .next()
        .unwrap_or_else(|| panic!("no line for {commit}\n{}", run.describe()));
    assert!(lines.next().is_none(), "two lines\n{}", run.describe());
    let rest = line.split_once(' ').unwrap().1;
    let column = rest
        .strip_suffix(subject)
        .unwrap_or_else(|| panic!("{line:?} does not end with {subject:?}"));
    column.trim().to_string()
}

/// A history with a merge whose committer dates run backwards on one side, so that no order but Git's own fits. Returns
/// the repository and the IDs of what was made: `main` first, `topic` second.
fn with_a_merge(sandbox: &Sandbox, format: Format) -> Repo {
    let repo = quiet_with(sandbox, "code", format);
    repo.git(&["tag", "base"]);
    let commit = |file: &str, minutes: u64| {
        repo.write(file, &format!("{file} {minutes}\n"));
        repo.git(&["add", "-A"]);
        let args = ["commit", "-q", "-m", &format!("{file} at {minutes}")];
        let at = 1_766_430_000 + 60 * minutes;
        repo.env.git_at(&repo.dir, at, &args, b"").ok();
    };
    repo.git(&["checkout", "-q", "-b", "topic"]);
    for minutes in [50, 20, 40] {
        commit("topic.txt", minutes);
    }
    repo.git(&["checkout", "-q", "main"]);
    for minutes in [30, 45, 10] {
        commit("main.txt", minutes);
    }
    let merge = ["merge", "-q", "--no-ff", "-m", "Merge the topic", "topic"];
    repo.env
        .git_at(&repo.dir, 1_766_430_000 + 3600, &merge, b"")
        .ok();
    commit("main.txt", 70);
    repo
}

// Scenario 2. REQ-QUERY-002, REQ-QUERY-006, REQ-STORE-003: a commit would be missing, listed twice or in an order that is not
// the user's `git rev-list`.
#[test]
fn log_lists_the_commits_of_a_range_in_the_order_of_rev_list() {
    on_each_git(|sandbox| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = &nested(sandbox, format.name());
            let repo = with_a_merge(sandbox, format);
            let first = rev_list(&repo, &["--max-parents=0", "HEAD"]);
            for range in [
                "HEAD",
                "main",
                "base..main",
                "base..",
                "topic..main",
                "main~2..topic",
                "main~2...topic",
                "main^1..main",
                &first[0],
            ] {
                let expected = rev_list(&repo, &[range]);
                assert!(!expected.is_empty(), "{range}");
                let document = repo.ask_json(&["log", range]);
                assert_eq!(ids(&document), expected, "{range}");
                for name in ["hasMore", "rangeIsCut", "mayBeIncomplete", "queueNotRead"] {
                    assert!(!flag(&document, name), "{range}: {name}");
                }
                // The text has the same commits in the same order, one line each.
                let run = repo.ask(&["log", range]);
                let out = run.ok().out();
                let digits: Vec<&str> = out
                    .lines()
                    .map(|line| line.split(' ').next().unwrap())
                    .collect();
                assert_eq!(digits.len(), expected.len(), "{}", run.describe());
                for (digits, id) in digits.iter().zip(&expected) {
                    assert!(id.starts_with(digits), "{}", run.describe());
                }
            }
            // Without a range it is HEAD, also when no branch is checked out, and with it the first commit.
            repo.git(&["checkout", "-q", "--detach", "main~1"]);
            let expected = rev_list(&repo, &["HEAD"]);
            assert_eq!(ids(&repo.ask_json(&["log"])), expected);
            assert_eq!(expected.last(), Some(&first[0]));
        }
    });
}

/// Four commits on `base`: linked by an agent, only naming a session, with none, and linked by a person with a second
/// session of another provider. The oldest first.
fn four_kinds(repo: &Repo) -> [String; 4] {
    repo.git(&["tag", "base"]);
    let linked = repo.commit_raw(&[("a.txt", "1\n")], b"Linked\n");
    let named = repo.commit_raw(&[("a.txt", "2\n")], &naming("Named", &[TWO]));
    let none = repo.commit_raw(&[("a.txt", "3\n")], b"None\n");
    let both = repo.commit_raw(&[("a.txt", "4\n")], b"Both\n");
    agent_link(repo, &linked, ONE);
    agent_link(repo, &both, ONE);
    repo.record(&[link_record(&both, THREE, AT, MANUAL)]);
    [linked, named, none, both]
}

// Scenario 2. REQ-QUERY-002, REQ-LINEAGE-002: a reader of the list would take a commit without a session for one with, or a
// line that somebody typed for a link.
#[test]
fn log_says_how_many_sessions_of_which_providers_a_commit_has() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let [linked, named, none, both] = four_kinds(&repo);
        let run = repo.ask(&["log", "base..HEAD"]);
        run.ok().is_safe_for_a_terminal();
        assert_eq!(column(&run, &none, "None"), "-");
        let one = column(&run, &linked, "Linked");
        assert!(one.contains('1') && one.contains("my-agent"), "{one}");
        let two = column(&run, &both, "Both");
        assert!(
            two.contains('2') && two.contains("my-agent") && two.contains("other"),
            "{two}"
        );
        let typed = column(&run, &named, "Named");
        assert!(typed != "-" && typed != one, "{typed}");
        assert!(![&one, &two, &typed].iter().any(|text| text.contains('?')));
        let document = repo.ask_json(&["log", "base..HEAD"]);
        let shown: Vec<Vec<&str>> = document
            .at("commits")
            .items()
            .iter()
            .map(|commit| keys(commit.at("sessions")))
            .collect();
        assert_eq!(shown, [vec![ONE, THREE], vec![], vec![], vec![ONE]]);
        // The commits are those of `show`, member by member.
        let shown = repo.ask_json(&["show", &both, &none, &named, &linked]);
        assert_eq!(document.at("commits"), shown.at("commits"));
        // A withdrawn pair is no session of the commit, also when the message names it.
        repo.register(&["unlink", &linked, ONE]).ok();
        repo.register(&["unlink", &named, TWO]).ok();
        let run = repo.ask(&["log", "base..HEAD"]);
        assert_eq!(column(&run, &linked, "Linked"), "-");
        assert_eq!(column(&run, &named, "Named"), "-");
    });
}

// Scenario 2. REQ-QUERY-002, REQ-QUERY-006: the column is 22 characters wide and only names are cut (ARCHITECTURE §5.7). A
// number or a mark that was cut would say something false; a name that is cut without `…` would look like another provider.
#[test]
fn log_cuts_the_names_of_providers_and_never_the_number_or_a_mark() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let long = "an-agent-with-a-name-of-32-chars";
        let linked = |message: &[u8], providers: &[&str]| {
            let commit = repo.commit_raw(&[], message);
            for provider in providers {
                agent_link(&repo, &commit, &format!("{provider}:run"));
            }
            commit
        };
        let two = linked(b"Two\n", &["claude-code", "codex"]);
        let three = linked(b"Three\n", &["claude-code", "codex", "my-agent"]);
        let named = linked(&naming("Named", &[THREE]), &[]);
        let all = linked(&naming("All", &[THREE]), &[long, "my-agent"]);
        repo.record(&[newer("links", &all)]);
        let run = repo.ask(&["log", "base..HEAD"]);
        run.ok();
        // The example of the specification, which fits.
        assert_eq!(column(&run, &two, "Two"), "2 claude-code, codex");
        let cut = column(&run, &three, "Three");
        assert!(
            cut.starts_with("3 claude-code") && cut.ends_with('…'),
            "{cut}"
        );
        // What stands for a session that is only named is the column of a commit that has nothing else.
        let mark = column(&run, &named, "Named");
        assert!(mark.contains('1') && !mark.contains('…'), "{mark}");
        let marked = column(&run, &all, "All");
        let names = marked
            .strip_suffix('?')
            .expect("the mark of an unread record");
        let names = names.trim_end().strip_suffix(&mark);
        let names = names.unwrap_or_else(|| panic!("no {mark:?} at the end of {marked:?}"));
        assert!(
            names.starts_with("2 an-agent") && names.trim_end().ends_with('…'),
            "{marked}"
        );
        for text in [&cut, &marked] {
            assert!(text.chars().count() <= 22, "{text}");
        }
        // The subjects stand under each other.
        let out = run.out();
        let starts = ["Two", "Three", "Named", "All"].map(|subject| {
            let line = out.lines().find(|line| line.ends_with(subject)).unwrap();
            line.chars().count() - subject.len()
        });
        assert!(starts.iter().all(|start| *start == starts[0]), "{out}");
        // The document names every provider in full.
        let document = repo.ask_json(&["log", "base..HEAD"]);
        let shown = document.at("commits").items().iter().map(|commit| {
            let sessions = commit.at("sessions").items().iter();
            let mut kinds: Vec<_> = sessions.map(|one| one.at("provider.kind").text()).collect();
            kinds.sort_unstable();
            kinds
        });
        let expected = [
            vec![long, "my-agent"],
            vec![],
            vec!["claude-code", "codex", "my-agent"],
            vec!["claude-code", "codex"],
        ];
        assert_eq!(shown.collect::<Vec<_>>(), expected);
    });
}

// Scenario 2. REQ-QUERY-002: a filter would leave out a commit that it should keep, or count before it leaves out.
#[test]
fn log_filters_and_then_counts() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let [linked, named, none, both] = four_kinds(&repo);
        let base = repo.git(&["rev-parse", "base"]);
        let root = repo.git(&["rev-parse", "base~1"]);
        let agents = [&both, &named, &linked];
        let others = [&none, &base, &root];
        let whole = [&both, &none, &named, &linked, &base, &root];
        let cases: &[(&[&str], &[&String], bool)] = &[
            (&["--agent-only"], &agents, false),
            (&["--no-agent"], &others, false),
            (&["-n", "2"], &whole[..2], true),
            (&["--max-count", "2"], &whole[..2], true),
            (&["-n", "6"], &whole, false),
            (&["-n", "100"], &whole, false),
            (&["-n", "2", "--agent-only"], &agents[..2], true),
            (&["-n", "2", "--no-agent"], &others[..2], true),
            // Nothing follows in the range at all, so that both readings of `hasMore` agree (reading 1).
            (&["-n", "3", "--no-agent"], &others, false),
        ];
        for (options, expected, has_more) in cases {
            // An option may stand before the range as well as after it.
            for args in [
                [&["log"], *options].concat(),
                [&["log", "HEAD"], *options].concat(),
                [&["log"], *options, &["HEAD"]].concat(),
            ] {
                let document = repo.ask_json(&args);
                assert_eq!(&ids(&document), expected, "{args:?}");
                assert_eq!(flag(&document, "hasMore"), *has_more, "{args:?}");
            }
            let run = repo.ask(&[&["log"], *options].concat());
            for commit in whole {
                let is_there = run.ok().out().contains(&commit[..7]);
                assert_eq!(is_there, expected.contains(&commit), "{}", run.describe());
            }
        }
        for args in [
            &["log", "--agent-only", "--no-agent"][..],
            &["log", "-n"],
            &["log", "-n", "two"],
            &["log", "-n", "-1"],
            &["log", "--agent"],
        ] {
            repo.ask(args).refused(2);
        }
    });
}

// Scenario 2. REQ-QUERY-002, REQ-NFR-007: a filter decides by what was read. A commit that it leaves out although an unread
// record may put it into the list would be left out in silence.
#[test]
fn log_says_that_a_filter_left_out_a_commit_with_an_unread_record() {
    on_each_git(|sandbox| {
        for class in ["links", "voids"] {
            let sandbox = &nested(sandbox, class);
            let repo = quiet(sandbox, "code");
            let [linked, _, none, _] = four_kinds(&repo);
            // An unread link on the commit without a session, or an unread withdrawal on the linked one.
            let (about, subject, filter, other) = match class {
                "links" => (&none, "None", "--agent-only", "--no-agent"),
                _ => (&linked, "Linked", "--no-agent", "--agent-only"),
            };
            repo.record(&[newer(class, about)]);
            let run = repo.ask(&["log", "base..HEAD"]);
            let marked = column(run.ok(), about, subject);
            assert!(marked.ends_with('?'), "{marked}");
            let document = repo.ask_json(&["log", "base..HEAD"]);
            for commit in document.at("commits").items() {
                let is_it = commit.at("id").text() == about;
                assert_eq!(flag(commit, "mayBeIncomplete"), is_it);
            }
            assert!(flag(&document, "mayBeIncomplete"));
            // The filter that leaves it out says so in the last line, the other one has it in its list.
            let document = repo.ask_json(&["log", "base..HEAD", filter]);
            assert!(!ids(&document).contains(&about.as_str()));
            assert!(flag(&document, "mayBeIncomplete"));
            let run = repo.ask(&["log", "base..HEAD", filter]);
            let out = run.ok().out();
            let last = out.trim_end().lines().last().unwrap_or_default();
            assert!(last.contains("newer gitregister"), "{}", run.describe());
            let document = repo.ask_json(&["log", "base..HEAD", other]);
            assert!(ids(&document).contains(&about.as_str()));
        }
    });
}

// Scenario 2. REQ-QUERY-002, REQ-QUERY-006: a script on a branch without new commits would fail, or a typing error would look
// like an empty range.
#[test]
fn log_of_nothing_is_an_answer_and_of_no_range_a_refusal() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        for range in ["HEAD..HEAD", "HEAD..HEAD~1"] {
            let document = repo.ask_json(&["log", range]);
            assert_eq!(ids(&document), [""; 0]);
            assert!(!flag(&document, "hasMore") && !flag(&document, "rangeIsCut"));
            repo.ask(&["log", range]).ok();
        }
        let gone = "0123456789".repeat(4);
        for range in [
            "nope",
            "nope..HEAD",
            "HEAD..nope",
            &gone,
            "HEAD:src",
            "HEAD:src..HEAD",
        ] {
            repo.ask(&["log", range]).refused(2);
            let run = repo.ask(&["log", range, "--json"]);
            assert_eq!(run.status(2).json().keys(), ["error"], "{}", run.describe());
        }
        // Without a register the answer is not "no sessions".
        let other = sandbox.repo("other");
        for args in [
            &["log"][..],
            &["show", "HEAD"],
            &["blame", "readme.txt"],
            &["resolve", "HEAD"],
            &["resolve", "HEAD", "--write"],
        ] {
            other.ask(args).refused(2).says("init");
            assert!(!other.register_dir().exists(), "{args:?} made a register");
        }
    });
}

// Scenario 2. REQ-QUERY-002, REQ-NFR-009: the end of what a shallow clone has would look like the first commit.
#[test]
fn log_of_a_shallow_clone_says_that_the_range_is_cut() {
    on_each_git(|sandbox| {
        let source = with_a_merge(sandbox, Format::Sha1);
        let shallow = sandbox.clone_of(&source, "shallow", &["--depth=3"]);
        shallow.init_without_hooks();
        let expected = rev_list(&shallow, &["HEAD"]);
        assert!(expected.len() < rev_list(&source, &["HEAD"]).len());
        let document = shallow.ask_json(&["log"]);
        assert_eq!(ids(&document), expected);
        assert!(flag(&document, "rangeIsCut"));
        let whole = source.ask(&["log"]);
        let cut = shallow.ask(&["log"]);
        // Reading 2: the words are not given. A line more than in the whole repository says it.
        assert_eq!(
            whole.ok().out().lines().count(),
            rev_list(&source, &["HEAD"]).len()
        );
        let said = plain(&cut.ok().all()).to_lowercase();
        assert!(said.contains("shallow"), "{}", cut.describe());
        assert!(!flag(&source.ask_json(&["log"]), "rangeIsCut"));
    });
}

// Scenario 2. REQ-NFR-009, REQ-QUERY-002: with a lost commit the rest of the history would be left out in silence. Only what
// lies behind the lost commit is left out; along the other parent of the merge the walk goes on. An old Git may give up,
// and then the command does too.
#[test]
fn log_goes_round_a_lost_commit_and_says_so() {
    on_each_git(|sandbox| {
        let repo = with_a_merge(sandbox, Format::Sha1);
        let all = rev_list(&repo, &["HEAD"]);
        let lost = repo.git(&["rev-parse", "topic~1"]);
        // What lies behind it on the topic alone.
        let behind = repo.git(&["rev-parse", "topic~2"]);
        let object = repo
            .common_dir()
            .join("objects")
            .join(&lost[..2])
            .join(&lost[2..]);
        std::fs::remove_file(&object).unwrap();
        let run = repo.ask(&["log", "HEAD", "--json"]);
        if run.status == Some(2) {
            assert!(
                sandbox.path("bin/git").exists(),
                "only an old Git may give up\n{}",
                run.describe()
            );
            assert_eq!(run.json().keys(), ["error"]);
            return;
        }
        let document = e2e::reading::shaped("log", run.ok());
        let expected: Vec<&String> = all
            .iter()
            .filter(|id| **id != lost && **id != behind)
            .collect();
        assert_eq!(ids(&document), expected);
        assert!(flag(&document, "rangeIsCut"));
        let run = repo.ask(&["log", "HEAD"]);
        assert!(run.ok().out().lines().count() + run.err().lines().count() > expected.len());
    });
}

/// Adds `count` commits without changes to `main`, quickly. The last ones are returned newest first by `rev_list`.
fn add_many(repo: &Repo, count: u64) {
    let mut stream = String::new();
    for n in 0..count {
        let subject = format!("Commit number {n}");
        stream.push_str(&format!(
            "commit refs/heads/main\ncommitter Ada <ada@example.com> {} +0000\ndata {}\n{subject}\n",
            1_766_500_000 + n,
            subject.len() + 1,
        ));
        if n == 0 {
            stream.push_str(&format!("from {}\n", repo.head()));
        }
        stream.push('\n');
    }
    let args = ["fast-import", "--quiet"];
    repo.env
        .git_at(&repo.dir, 1_766_430_000, &args, stream.as_bytes())
        .ok();
}

// Scenario 2. REQ-QUERY-002, REQ-NFR-005: where one piece of the walk ends and the next begins (after 1,000 commits, then 2,000
// more) a commit would be left out or come twice; and `log | head` would complain or end with a failure.
#[test]
fn log_of_a_long_history_is_whole_and_can_be_closed_early() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        add_many(&repo, 3_400);
        let expected = rev_list(&repo, &["main"]);
        // One commit with a session on either side of each place where a piece ends.
        for n in [999, 1000, 2999, 3000] {
            agent_link(&repo, &expected[n], ONE);
        }
        assert_eq!(ids(&repo.ask_json(&["log"])), expected);
        let document = repo.ask_json(&["log", "--agent-only"]);
        let sessions = [999, 1000, 2999, 3000].map(|n| expected[n].as_str());
        assert_eq!(ids(&document), sessions);
        let document = repo.ask_json(&["log", "-n", "1001"]);
        assert_eq!(ids(&document), expected[..1001]);
        assert!(flag(&document, "hasMore"));
        for args in [&["log"][..], &["log", "--json"]] {
            let command = repo.env.register_command(&repo.dir, args);
            let run = Started::with_closed_stdout(command).wait();
            assert_eq!((run.status, run.err().as_str()), (Some(0), ""), "{args:?}");
        }
    });
}

// Scenario 4b. REQ-QUERY-002: a branch that moves while `log` runs would make it repeat or skip commits. The branch is moved
// from outside: a stand-in for Git moves it before each call that the command makes, also between two pieces.
#[test]
fn log_is_of_one_state_of_a_branch_that_moves() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        add_many(&repo, 3_400);
        // Later values are shorter, so a second look at the name would skip commits, and then longer again.
        let values: Vec<String> = ["main", "main~7", "main~300", "main~41", "main~120"]
            .iter()
            .map(|name| repo.git(&["rev-parse", name]))
            .collect();
        for range in ["main", "HEAD", "base..main"] {
            let states: Vec<Vec<String>> = values
                .iter()
                .map(|id| rev_list(&repo, &[&range.replace("main", id).replace("HEAD", id)]))
                .collect();
            let path = moving_git(sandbox, &repo, &values);
            let run =
                repo.env
                    .register_with(&repo.dir, &["log", range, "--json"], &[("PATH", &path)]);
            let document = run.ok().json();
            let found = ids(&document);
            assert!(
                states.iter().any(|state| *state == found),
                "{range}: {} commits, which is none of the states of the branch ({:?})",
                found.len(),
                states.iter().map(Vec::len).collect::<Vec<_>>()
            );
            let calls = std::fs::read_to_string(sandbox.path("moving/calls")).unwrap();
            assert!(
                calls.lines().count() >= 4,
                "the branch moved too seldom to show anything"
            );
        }
    });
}

// --------------------------------------------------------------------------------------------------------- blame

/// The runs of lines that Git blames on one commit, a line for each: `<first line> <lines> <commit or -> <first line
/// there>`, and the path there when it is not `path`.
fn git_hunks(repo: &Repo, args: &[&str], path: &str) -> Vec<String> {
    let mut hunks = Vec::new();
    let mut starts_one = false;
    let out = repo.git(&[&["blame", "--line-porcelain"], args].concat());
    for line in out.lines() {
        let words: Vec<&str> = line.split(' ').collect();
        if let [id, there, here, count] = words[..]
            && id.len() >= 40
            && id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            let id = if id.bytes().all(|b| b == b'0') {
                "-"
            } else {
                id
            };
            hunks.push(format!("{here} {count} {id} {there}"));
            starts_one = true;
        } else if let Some(name) = line.strip_prefix("filename ")
            && std::mem::take(&mut starts_one)
            && name != path
        {
            let hunk = hunks.last_mut().unwrap();
            // A line that is not committed has no path in a commit.
            if !hunk.contains(" - ") {
                hunk.push_str(&format!(" {name}"));
            }
        }
    }
    hunks
}

/// The hunks of a document in the form of [`git_hunks`].
fn hunks_of(document: &Json) -> Vec<String> {
    let hunks = document.at("hunks").items().iter();
    hunks
        .map(|hunk| {
            let commit = hunk.get("commit").map_or("-", Json::text);
            let mut line = format!(
                "{} {} {commit} {}",
                hunk.at("start").number(),
                hunk.at("lines").number(),
                hunk.at("originalStart").number()
            );
            if let Some(path) = hunk.get("originalPath") {
                line.push_str(&format!(" {}", path.text()));
            }
            line
        })
        .collect()
}

/// Checks a document of `blame` against Git's own answer. `git` are the arguments of `git blame`.
#[track_caller]
fn assert_blame(repo: &Repo, args: &[&str], git: &[&str], path: &str) -> Json {
    let document = repo.ask_json(&[&["blame"], args].concat());
    assert_eq!(document.at("path").text(), path);
    // The path of the document counts from the top, the one of Git too.
    assert_eq!(hunks_of(&document), git_hunks(repo, git, path), "{args:?}");
    document
}

/// The one line of the text form that shows the line `number` with this content: Git's layout, in which the number stands
/// before a parenthesis and the content after it.
#[track_caller]
fn blamed_line(run: &Run, number: usize, content: &str) -> String {
    let out = run.out();
    let end = format!(" {number}) {content}");
    let mut lines = out.split('\n').filter(|line| line.ends_with(&end));
    let line = lines
        .next()
        .unwrap_or_else(|| panic!("no line ends with {end:?}\n{}", run.describe()));
    assert!(lines.next().is_none(), "two lines\n{}", run.describe());
    line[..line.len() - end.len()].to_string()
}

/// `src/notes.txt`, which was `src/main.txt` before: a line of a linked commit, one of a commit that names a session, one
/// of a commit without any, and one that is not committed. Returns the commits, the oldest first.
fn renamed_and_changed(repo: &Repo) -> Vec<String> {
    let first = rev_list(repo, &["--max-parents=0", "HEAD"]).remove(0);
    let linked = repo.commit_raw(&[("src/main.txt", "fn main\ntwo\n")], b"Linked\n");
    agent_link(repo, &linked, ONE);
    repo.git(&["mv", "src/main.txt", "src/notes.txt"]);
    let renamed = "fn main\ntwo\nthree\n";
    let named = repo.commit_raw(&[("src/notes.txt", renamed)], &naming("Named", &[TWO]));
    let none = format!("zero\n{renamed}");
    let none = repo.commit_raw(&[("src/notes.txt", &none)], b"None\n");
    repo.write("src/notes.txt", "zero\nfn main\ntwo\nthree\nnew\n");
    vec![first, linked, named, none]
}

// Scenario 3. REQ-QUERY-003, REQ-QUERY-006, REQ-LINEAGE-002: a line would be shown with the sessions of another commit, or one
// that is not committed as if it were.
#[test]
fn blame_has_the_commit_and_the_sessions_of_each_line() {
    on_each_git(|sandbox| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = &nested(sandbox, format.name());
            let repo = quiet_with(sandbox, "code", format);
            let commits = renamed_and_changed(&repo);
            let [first, linked, named, none] = &commits[..] else {
                unreachable!()
            };
            let path = "src/notes.txt";
            let document = assert_blame(&repo, &[path], &[path], path);
            assert_eq!(document.get("rev"), None);
            assert!(!flag(&document, "historyIsCut") && !flag(&document, "mayBeIncomplete"));
            // The scene has what it is for: a rename and a line that is not committed.
            let hunks = hunks_of(&document);
            assert!(
                hunks.iter().any(|hunk| hunk.ends_with(" src/main.txt")),
                "{hunks:?}"
            );
            assert!(hunks.last().unwrap().contains(" - "), "{hunks:?}");
            let shown = repo.ask_json(&["show", none, first, linked, named]);
            assert_eq!(document.at("commits"), shown.at("commits"));
            let run = repo.ask(&["blame", path]);
            for (number, content, commit, provider) in [
                (1, "zero", Some(none), None),
                (2, "fn main", Some(first), None),
                (3, "two", Some(linked), Some("my-agent")),
                (4, "three", Some(named), None),
                (5, "new", None, None),
            ] {
                let line = blamed_line(run.ok(), number, content);
                let digits = line.split(' ').next().unwrap();
                match commit {
                    Some(id) => assert!(digits.len() >= 7 && id.starts_with(digits), "{line}"),
                    None => assert!(commits.iter().all(|id| !id.starts_with(digits)), "{line}"),
                }
                assert_eq!(line.contains("my-agent"), provider.is_some(), "{line}");
            }
            // With a revision the working tree does not count, and the document has the whole ID.
            for rev in ["HEAD", "HEAD~1", "main", &none[..10]] {
                let document = assert_blame(&repo, &[rev, path], &[rev, "--", path], path);
                let id = repo.git(&["rev-parse", rev]);
                assert_eq!(document.at("rev").text(), id);
            }
            let old = "src/main.txt";
            assert_blame(&repo, &["HEAD~2", "--", old], &["HEAD~2", "--", old], old);
        }
    });
}

// Scenario 3. REQ-QUERY-003: `-L` would show other lines than asked for.
#[test]
fn blame_of_some_lines() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        renamed_and_changed(&repo);
        let path = "src/notes.txt";
        for ranges in [
            &["-L", "2,3"][..],
            &["-L", "5,5"],
            &["-L", "1,1", "-L", "4,5"],
            &["-L", "1,3", "-L", "2,4"],
        ] {
            let args = [ranges, &["--", path]].concat();
            assert_blame(&repo, &args, &args, path);
        }
        let run = repo.ask(&["blame", "-L", "2,3", path]);
        assert_eq!(
            blamed_line(run.ok(), 2, "fn main")
                .split(' ')
                .next()
                .unwrap()
                .len(),
            12
        );
        run.hides("zero").hides("three");
        for range in ["9,12", "0,2", "2", "a,b", "2,"] {
            // Reading 4: only `<start>,<end>` is named, so the other forms of Git may be refused or mean what Git means.
            let run = repo.ask(&["blame", "-L", range, path]);
            if run.status == Some(0) {
                let git = ["-L", range, "--", path];
                assert_blame(&repo, &git, &git, path);
            } else {
                run.refused(2);
            }
        }
        for range in ["9,12", "a,b"] {
            repo.ask(&["blame", "-L", range, path]).refused(2);
        }
    });
}

// Scenario 3. REQ-QUERY-003, REQ-INST-005: a typing error in a name would be an empty answer.
#[test]
fn blame_refuses_what_git_cannot_blame() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.write("untracked.txt", "x\n");
        for args in [
            &["blame", "nope.txt"][..],
            &["blame", "HEAD", "nope.txt"],
            &["blame", "nope", "readme.txt"],
            &["blame", "untracked.txt"],
            &["blame", "src"],
            &["blame", "HEAD", "src"],
            &["blame", "HEAD:src", "readme.txt"],
            &["blame", "../readme.txt"],
            &["blame"],
            &["blame", "HEAD", "readme.txt", "src/main.txt"],
        ] {
            repo.ask(args).refused(2);
            let run = repo.ask(&with_json(args));
            assert_eq!(run.status(2).json().keys(), ["error"], "{}", run.describe());
        }
        repo.ask(&["blame", "nope.txt"]).refused(2).says("nope.txt");
    });
}

// Scenario 3. REQ-QUERY-003, REQ-STORE-003: a bare repository has no working tree to blame, and a commit is enough.
#[test]
fn blame_in_a_bare_repository_needs_a_revision() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let commits = renamed_and_changed(&repo);
        let bare = sandbox.clone_of(&repo, "bare.git", &["--bare"]);
        bare.init_without_hooks();
        agent_link(&bare, &commits[1], ONE);
        let path = "src/notes.txt";
        let document = assert_blame(&bare, &["main", path], &["main", "--", path], path);
        assert_eq!(document.at("rev").text(), commits[3]);
        let linked = document.at("commits").items().iter();
        let linked: Vec<&str> = linked
            .flat_map(|commit| keys(commit.at("sessions")))
            .collect();
        assert_eq!(linked, [ONE]);
        bare.ask(&["blame", path]).refused(2);
    });
}

// Scenario 3. REQ-QUERY-003, REQ-NFR-008: a file that is no text, or has other line ends, would break the lines of the output
// or be refused.
#[test]
fn blame_of_files_that_are_not_plain_lines() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let bytes = b"\x00\x01\x02 one\n\xff\xfe two\x1b[2J\n\x07three".to_vec();
        std::fs::write(repo.dir.join("data.bin"), bytes).unwrap();
        repo.write("dos.txt", "one\r\n\ttwo\r\nthree\r\n");
        repo.write("empty.txt", "");
        repo.write("open.txt", "one\ntwo");
        repo.commit("Files");
        repo.write("dos.txt", "one\r\n\ttwo\r\nthree and more\r\n");
        for (path, lines) in [
            ("data.bin", 3),
            ("dos.txt", 3),
            ("empty.txt", 0),
            ("open.txt", 2),
        ] {
            for rev in [&[][..], &["HEAD"]] {
                let args = [rev, &["--", path]].concat();
                let document = assert_blame(&repo, &args, &args, path);
                let count: u64 = document
                    .at("hunks")
                    .items()
                    .iter()
                    .map(|hunk| hunk.at("lines").number())
                    .sum();
                assert_eq!(count, lines, "{path}");
                let run = repo.ask(&[&["blame"], &args[..]].concat());
                is_safe_but_for_tabs(run.ok());
                assert_eq!(
                    run.out().lines().count() as u64,
                    lines,
                    "{}",
                    run.describe()
                );
            }
        }
        // A tab stays a tab, a CR is shown as every other control character (§7.5).
        let run = repo.ask(&["blame", "dos.txt"]);
        blamed_line(run.ok(), 1, "one\\u{d}");
        blamed_line(&run, 2, "\ttwo\\u{d}");
    });
}

// Scenario 3. REQ-QUERY-003, REQ-QUERY-006: a file would be found only from the top of the repository, or only when its name
// cannot be taken for something else.
#[test]
fn blame_finds_a_file_whatever_its_name_and_from_below() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let names = [
            "größe 東京/a b.txt",
            "-L",
            "--json",
            "main",
            "HEAD~1",
            ":(top)x",
            "*.txt",
        ];
        for name in names {
            repo.write(name, "one\n");
        }
        repo.commit("Names");
        let head = repo.head();
        for name in names {
            for rev in [&[][..], &["HEAD"]] {
                let args = [&["blame", "--json"], rev, &["--", name]].concat();
                let document = e2e::reading::shaped("blame", repo.ask(&args).ok());
                assert_eq!(document.at("path").text(), name);
                assert_eq!(hunks_of(&document), [format!("1 1 {head} 1")]);
            }
        }
        // The path counts from the top, whatever the directory is that the command was called in.
        let below = repo.from_dir("größe 東京");
        for rev in [&[][..], &["HEAD"]] {
            let document = below.ask_json(&[&["blame"], rev, &["a b.txt"]].concat());
            assert_eq!(document.at("path").text(), names[0]);
        }
    });
}

// Scenario 3. REQ-QUERY-003, REQ-NFR-009: in a shallow clone Git blames every older line on the oldest commit that is there,
// and its sessions would be given for lines that it did not write.
#[test]
fn blame_in_a_shallow_clone_says_that_lines_may_be_older() {
    on_each_git(|sandbox| {
        let source = quiet(sandbox, "code");
        source.commit_raw(&[("old.txt", "1\n")], b"Old\n");
        source.commit_raw(&[("a.txt", "1\n")], b"Middle\n");
        source.commit_raw(&[("new.txt", "1\n")], b"New\n");
        let shallow = sandbox.clone_of(&source, "shallow", &["--depth=2"]);
        shallow.init_without_hooks();
        // The setting takes Git's own mark of such a commit out of its answer.
        for show_root in ["false", "true"] {
            shallow.git(&["config", "blame.showRoot", show_root]);
            for (path, is_cut) in [("old.txt", true), ("new.txt", false)] {
                let document = shallow.ask_json(&["blame", path]);
                assert_eq!(flag(&document, "historyIsCut"), is_cut, "{path}");
                let run = shallow.ask(&["blame", path]);
                assert_eq!(
                    run.ok().out().trim_end().lines().count() > 1,
                    is_cut,
                    "{}",
                    run.describe()
                );
            }
        }
        assert!(!flag(
            &source.ask_json(&["blame", "old.txt"]),
            "historyIsCut"
        ));
    });
}

// Scenarios 3 and 6. REQ-QUERY-003, REQ-STORE-004: a query would start programs of the user's and leave their results in the
// repository. A text conversion with a cache makes plain `git blame` write objects and a ref.
#[test]
fn blame_uses_the_settings_of_the_user_and_starts_no_program() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let mark = sandbox.path("a program ran");
        let program = sandbox.path("bin/note-and-print");
        let body = format!("echo x >>'{}'\ncat \"$1\"\n", text(&mark));
        e2e::transport::script(&program, &body);
        repo.write(".gitattributes", "*.txt diff=noted\n");
        repo.write("a.txt", "one\ntwo\n");
        repo.commit("Lines");
        let formatted = repo.commit_raw(&[("a.txt", "one\nTWO\n")], b"Format\n");
        repo.git(&["config", "diff.noted.textconv", text(&program)]);
        repo.git(&["config", "diff.noted.cachetextconv", "true"]);
        repo.git(&["config", "core.fsmonitor", text(&program)]);
        let path = "a.txt";
        let blame = |rev: &[&str]| {
            let args = [&["blame"], rev, &["--", path]].concat();
            repo.ask(&args).ok();
            hunks_of(&repo.ask_json(&args))
        };
        assert!(
            blame(&["HEAD"])
                .iter()
                .any(|hunk| hunk.contains(&formatted))
        );
        assert!(!mark.exists(), "a program of the user's ran");
        assert!(blame(&[]).iter().any(|hunk| hunk.contains(&formatted)));
        assert!(!mark.exists(), "a program of the user's ran");
        assert!(!repo.refs().contains("refs/notes"));
        // The user's own setting for `git blame` attributes the line to the commit before.
        let ignored = sandbox.file("ignored", format!("{formatted}\n"));
        repo.git(&["config", "blame.ignoreRevsFile", &ignored]);
        assert!(
            blame(&["HEAD"])
                .iter()
                .all(|hunk| !hunk.contains(&formatted))
        );
        assert!(!mark.exists(), "a program of the user's ran");
        // The scene is what it is taken for: the same call of plain Git starts the conversion.
        repo.git(&["blame", "HEAD", "--", path]);
        assert!(mark.exists());
    });
}

// ------------------------------------------------------------------------------------------------------- resolve

/// Checks what the ledger has of a commit: `<session> <kind> <evidence> [<origin>]` for each link record, sorted.
#[track_caller]
fn assert_recorded(repo: &Repo, commit: &str, expected: &[String]) {
    let mut found: Vec<String> = repo
        .store()
        .records("links")
        .iter()
        .filter(|(_, link)| link.at("commit").text() == commit)
        .map(|(_, link)| {
            let evidence = link.at("evidence").items().iter();
            let evidence: Vec<&str> = evidence.map(Json::text).collect();
            let mut line = format!(
                "{} {} {}",
                link.at("session").text(),
                link.at("kind").text(),
                evidence.join(",")
            );
            if let Some(origin) = link.get("origin") {
                line.push_str(&format!(" {}", origin.text()));
            }
            line
        })
        .collect();
    found.sort();
    let mut expected = expected.to_vec();
    expected.sort();
    assert_eq!(found, expected, "the records of {commit}");
}

/// Sorted lines, for a comparison with what `Repo::resolve` gives for one commit.
fn lines(all: &[String]) -> Vec<Vec<String>> {
    let mut all = all.to_vec();
    all.sort();
    vec![all]
}

// Scenario 4a. REQ-LINEAGE-002, REQ-LINEAGE-005, REQ-LINK-003, REQ-LINK-004: what a message says would be recorded without
// being asked for, as something else than a trailer, or again at every run.
#[test]
fn resolve_records_the_named_sessions_once() {
    on_each_git(|sandbox| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = &nested(sandbox, format.name());
            let repo = quiet_with(sandbox, "code", format);
            repo.git(&["tag", "base"]);
            let first = repo.commit_raw(&[], &naming("First", &[ONE, THREE]));
            let none = repo.commit_raw(&[], b"None\n");
            let last = repo.commit_raw(&[], &naming("Last", &[ONE]));
            let trailer = |key: &str| [format!("named {key}"), format!("write trailer {key}")];
            let expected = [
                lines(&trailer(ONE)).remove(0),
                vec![],
                lines(&[trailer(ONE), trailer(THREE)].concat()).remove(0),
            ];
            // The preview says what `--write` does, and does nothing (`Repo::resolve` compares the register).
            assert_eq!(repo.resolve(&["base..HEAD"]), expected);
            assert_eq!(repo.ledger_commits(), 0);
            assert_eq!(repo.resolve(&["base..HEAD", "--write"]), expected);
            assert_eq!(repo.ledger_commits(), 1, "one ledger commit for the run");
            let (one, three) = (
                format!("{ONE} derived trailer"),
                format!("{THREE} derived trailer"),
            );
            assert_recorded(&repo, &first, &[one.clone(), three]);
            assert_recorded(&repo, &none, &[]);
            assert_recorded(&repo, &last, std::slice::from_ref(&one));
            // A second run leaves both out, says why, and makes no commit in the ledger.
            let left = |key: &str| format!("leave trailer {key} (already recorded)");
            let again = [
                vec![left(ONE)],
                vec![],
                lines(&[left(ONE), left(THREE)]).remove(0),
            ];
            assert_eq!(repo.resolve(&["base..HEAD", "--write"]), again);
            assert_eq!(repo.resolve(&["base..HEAD"]), again);
            assert_eq!(repo.ledger_commits(), 1);
            // It is a link now, and no longer only named.
            assert_eq!(repo.links(&last), [one]);
            assert_eq!(repo.named_by(&["show", &last]), [last]);
            repo.store().assert_sound();
        }
    });
}

// Scenario 4a, the first two rows of the table. REQ-LINEAGE-003, REQ-LINEAGE-005: a guess would be written down as a fact.
#[test]
fn a_candidate_is_shown_and_recorded_only_when_the_user_says_so() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        branch(&repo, "topic");
        let change = [("a.txt", "one\ntwo\n")];
        let origin = repo.commit_raw(&change, b"The original\n");
        agent_link(&repo, &origin, ONE);
        repo.record(&[link_record(&origin, TWO, AT, MANUAL)]);
        branch(&repo, "copy");
        let copy = repo.commit_raw(&change, &naming("A copy", &[THREE]));
        let shown = [
            format!("named {THREE}"),
            format!("candidate {origin} {ONE} {TWO}"),
            format!("write trailer {THREE}"),
        ];
        let left =
            [ONE, TWO].map(|key| format!("leave patch-id {key} {origin} (candidate not accepted)"));
        let without = lines(&[&shown[..], &left].concat());
        assert_eq!(repo.resolve(&[&copy]), without);
        // The words claim no more than an equal patch.
        let run = repo.ask(&["resolve", &copy]);
        let said = plain(&run.ok().out());
        assert!(said.contains("equal patch"), "{}", run.describe());
        assert!(!said.contains("same change"), "{}", run.describe());
        assert_eq!(repo.resolve(&[&copy, "--write"]), without);
        assert_recorded(&repo, &copy, &[format!("{THREE} derived trailer")]);
        // Now with the word of the user: every candidate that is shown, each with its origin.
        let accepted = [
            format!("candidate {origin} {ONE} {TWO}"),
            format!("leave trailer {THREE} (already recorded)"),
            format!("write patch-id {ONE} {origin}"),
            format!("write patch-id {TWO} {origin}"),
        ];
        let commits = repo.ledger_commits();
        let args = [&copy, "--write", "--accept-candidates"];
        assert_eq!(repo.resolve(&args), lines(&accepted));
        assert_eq!(repo.ledger_commits(), commits + 1);
        assert_recorded(
            &repo,
            &copy,
            &[
                format!("{ONE} derived patch-id {origin}"),
                format!("{TWO} derived patch-id {origin}"),
                format!("{THREE} derived trailer"),
            ],
        );
        repo.resolve(&args);
        assert_eq!(repo.ledger_commits(), commits + 1, "a second run wrote");
        repo.store().assert_sound();
    });
}

// Scenario 4a. REQ-LINEAGE-005, REQ-QUERY-006: `written` of a preview is what `--write` alone would record (FORMATS §8). A
// preview that counts a candidate as written promises what the command it offers does not do.
#[test]
fn a_preview_counts_no_candidate_as_written_and_takes_no_acceptance() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let change = [("a.txt", "one\n")];
        branch(&repo, "topic");
        let origin = repo.commit_raw(&change, b"The original\n");
        agent_link(&repo, &origin, ONE);
        branch(&repo, "copy");
        let copy = repo.commit_raw(&change, b"The copy\n");
        let ledger = repo.ledger_commits();
        let document = repo.ask_json(&["resolve", &copy]);
        assert!(!flag(&document, "isWritten"));
        assert_eq!(document.at("commits.0.written").items(), []);
        let candidates = document.at("commits.0.candidates").items();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].at("origin").text(), origin);
        assert_eq!(keys(candidates[0].at("sessions")), [ONE]);
        // The option belongs to `--write`: alone it is refused, wherever it stands, and nothing is recorded.
        for args in [
            ["resolve", &copy, "--accept-candidates"],
            ["resolve", "--accept-candidates", &copy],
        ] {
            repo.ask(&args).refused(2).says("--write");
            let run = repo.ask(&with_json(&args));
            assert_eq!(run.status(2).json().keys(), ["error"], "{}", run.describe());
        }
        assert_eq!(repo.ledger_commits(), ledger);
        assert_recorded(&repo, &copy, &[]);
    });
}

// Scenario 4a. REQ-LINEAGE-003: a commit would be offered as the origin of a change that it does not have, or a pair that a
// person withdrew would come back through a copy.
#[test]
fn what_is_a_candidate_and_what_is_not() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        branch(&repo, "topic");
        let change = [("a.txt", "one\ntwo\n")];
        let origin = repo.commit_raw(&change, b"The original\n");
        let withdrawn = repo.commit_raw(&[("b.txt", "b\n")], b"Withdrawn\n");
        let nothing = repo.commit_raw(&[], b"Changes nothing\n");
        for commit in [&origin, &withdrawn, &nothing] {
            agent_link(&repo, commit, ONE);
        }
        repo.record(&[void_record(&withdrawn, ONE, AT)]);
        branch(&repo, "copy");
        // The patch ID ignores blanks, so this counts as equal (ARCHITECTURE §5.7).
        let blanks = repo.commit_raw(&[("a.txt", "o ne\ntwo\n")], b"Other blanks\n");
        let candidate = |origin: &str| {
            lines(&[
                format!("candidate {origin} {ONE}"),
                format!("leave patch-id {ONE} {origin} (candidate not accepted)"),
            ])
        };
        assert_eq!(repo.resolve(&[&blanks]), candidate(&origin));
        for (files, message) in [
            (&[("b.txt", "b\n")][..], "The copy of a withdrawn one\n"),
            (&[], "Changes nothing either\n"),
            (&[("c.txt", "one\ntwo\n")], "Another file\n"),
            (&[("b.txt", "b\nand more\n")], "Another change\n"),
        ] {
            let commit = repo.commit_raw(files, message.as_bytes());
            assert_eq!(repo.resolve(&[&commit]), [[""; 0]], "{message}");
        }
        // A merge has no patch, whatever it brings.
        repo.git(&["checkout", "-q", "-b", "merge", "base"]);
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "topic~2"]);
        assert_eq!(repo.resolve(&["HEAD"]), [[""; 0]]);
        // Of two originals it is the one with the smaller ID, so that two clones choose the same.
        repo.git(&["checkout", "-q", "-b", "second", "base"]);
        let second = repo.commit_raw(&change, b"A second original\n");
        agent_link(&repo, &second, ONE);
        assert_eq!(repo.resolve(&[&blanks]), candidate((&origin).min(&second)));
        // A person's word that it is not this session's work holds for a candidate too.
        repo.record(&[void_record(&blanks, ONE, AT)]);
        let args = [&blanks[..], "--accept-candidates", "--write"];
        let left = repo.resolve(&args).remove(0);
        let reasons: Vec<&String> = left
            .iter()
            .filter(|line| !line.starts_with("candidate"))
            .collect();
        assert_eq!(reasons.len(), 1, "{left:?}");
        assert!(
            reasons[0].starts_with("leave patch-id") && reasons[0].ends_with("(withdrawn)"),
            "{left:?}"
        );
        assert_recorded(&repo, &blanks, &[]);
    });
}

// Scenario 4a. REQ-LINEAGE-003, REQ-LINEAGE-005: the copies of one commit would become each other's origins, and every run
// would write more records.
#[test]
fn resolving_a_history_with_copies_comes_to_an_end() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let change = [("a.txt", "one\n")];
        // Two commits whose message has the line, and three copies without it. No record yet.
        let mut named = Vec::new();
        let mut copies = Vec::new();
        for n in 0..5 {
            branch(&repo, &format!("b{n}"));
            if n < 2 {
                named.push(repo.commit_raw(&change, &naming("With the line", &[ONE])));
            } else {
                copies.push(repo.commit_raw(&change, b"Without it\n"));
            }
        }
        let mut args = vec!["resolve", "--write", "--accept-candidates"];
        args.extend(["b0", "b1", "b2", "b3", "b4"]);
        let count = || repo.store().records("links").len();
        for expected in [2, 5, 5] {
            repo.register_watched(&args).ok();
            assert_eq!(count(), expected);
        }
        assert_eq!(
            repo.ledger_commits(),
            2,
            "a run that records nothing makes no commit"
        );
        // Each copy has the origin with the smallest ID of those that did not come by a patch.
        let origin = named.iter().min().unwrap();
        for copy in &copies {
            assert_recorded(&repo, copy, &[format!("{ONE} derived patch-id {origin}")]);
        }
        // One copy whose link goes away is resolved from the originals again, not from another copy.
        assert_eq!(repo.resolve(&["b2"]).len(), 1);
    });
}

// Scenario 4a, the third row of the table. REQ-LINEAGE-005: the squash of a branch on a forge would stay without its sessions,
// or with one that the user did not state.
#[test]
fn resolve_from_records_the_sessions_of_the_commits_of_a_range() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        let first = repo.commit_raw(&[("a.txt", "1\n")], b"First\n");
        let empty = repo.commit_raw(&[("a.txt", "2\n")], b"No session\n");
        let last = repo.commit_raw(&[("a.txt", "3\n")], b"Last\n");
        agent_link(&repo, &first, ONE);
        repo.record(&[
            link_record(&last, ONE, AT, MANUAL),
            link_record(
                &last,
                TWO,
                AT,
                r#""kind":"assisted","evidence":["files:1"]"#,
            ),
        ]);
        repo.git(&["checkout", "-q", "main"]);
        let squash = repo.commit_raw(&[("a.txt", "3\n")], &naming("Squash", &[THREE]));
        let expected = lines(&[
            format!("named {THREE}"),
            format!("from {first} {ONE}"),
            format!("from {last} {ONE} {TWO}"),
            format!("write range {ONE} {first}"),
            format!("write range {ONE} {last}"),
            format!("write range {TWO} {last}"),
            format!("leave trailer {THREE} (not stated)"),
        ]);
        let args = [&squash[..], "--from", "base..topic"];
        assert_eq!(repo.resolve(&args), expected);
        let commits = repo.ledger_commits();
        assert_eq!(repo.resolve(&[&args[..], &["--write"]].concat()), expected);
        assert_eq!(repo.ledger_commits(), commits + 1);
        assert_recorded(
            &repo,
            &squash,
            &[
                format!("{ONE} derived range {first}"),
                format!("{ONE} derived range {last}"),
                format!("{TWO} derived range {last}"),
            ],
        );
        assert_recorded(&repo, &empty, &[]);
        // Again: nothing is new.
        let again = repo.resolve(&[&args[..], &["--write"]].concat()).remove(0);
        let left: Vec<&String> = again
            .iter()
            .filter(|line| line.starts_with("leave range"))
            .collect();
        assert_eq!(left.len(), 3, "{again:?}");
        assert!(
            left.iter().all(|line| line.ends_with("(already recorded)")),
            "{again:?}"
        );
        assert!(
            !again.iter().any(|line| line.starts_with("write")),
            "{again:?}"
        );
        assert_eq!(repo.ledger_commits(), commits + 1);
        repo.store().assert_sound();
    });
}

// Scenario 4a. REQ-LINEAGE-005: "the sessions of the commits of that range" are those with a link that counts. A session that a
// message of the range only names is never called a link (ARCHITECTURE §5.7). Reading 6.
#[test]
fn resolve_from_takes_no_session_that_is_only_named_in_the_range() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.commit_raw(&[("a.txt", "1\n")], &naming("Named", &[ONE]));
        let withdrawn = repo.commit_raw(&[("a.txt", "2\n")], b"Withdrawn\n");
        agent_link(&repo, &withdrawn, TWO);
        repo.record(&[void_record(&withdrawn, TWO, AT)]);
        repo.git(&["checkout", "-q", "main"]);
        let squash = repo.commit_raw(&[("a.txt", "2\n")], b"Squash\n");
        let args = [&squash[..], "--from", "base..topic", "--write"];
        assert_eq!(repo.resolve(&args), [[""; 0]]);
        assert_recorded(&repo, &squash, &[]);
    });
}

// Scenario 4a: each reason of FORMATS §8, and which one is said when several hold. REQ-LINEAGE-005, REQ-LINK-009: what a person
// withdrew would come back by a search, or a reader would be told the wrong reason.
#[test]
fn resolve_says_why_it_leaves_something_out() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let message = naming("Named", &[ONE]);
        let trailer = |reason: &str| lines(&[format!("leave trailer {ONE} ({reason})")]);
        let nothing_new = |commit: &str, expected: &[Vec<String>]| {
            let commits = repo.ledger_commits();
            assert_eq!(repo.resolve(&[commit]), expected);
            assert_eq!(repo.resolve(&[commit, "--write"]), expected);
            assert_eq!(repo.ledger_commits(), commits, "something was written");
        };
        // An open withdrawal; then one that a person's link answers: only that link counts, and it is both `withdrawn` and
        // `already linked`, of which the first is said.
        let commit = repo.commit_raw(&[], &message);
        let (path, void) = void_record(&commit, ONE, AT);
        let id = path.rsplit('/').next().unwrap().to_string();
        repo.record(&[(path, void)]);
        nothing_new(&commit, &trailer("withdrawn"));
        let answer = format!(r#""kind":"manual","evidence":[],"after":["{id}"]"#);
        repo.record(&[link_record(&commit, ONE, AT + 1, &answer)]);
        assert_eq!(repo.links(&commit), [format!("{ONE} manual")]);
        nothing_new(&commit, &trailer("withdrawn"));
        // A link of a hook or of a person, whatever its kind.
        let origin = repo.git(&["rev-parse", "base"]);
        let rewritten =
            format!(r#""kind":"rewritten","evidence":["rewrite:amend"],"origin":"{origin}""#);
        for members in [
            AGENT,
            MANUAL,
            r#""kind":"assisted","evidence":["files:2"]"#,
            &rewritten,
        ] {
            let commit = repo.commit_raw(&[], &message);
            repo.record(&[link_record(&commit, ONE, AT, members)]);
            nothing_new(&commit, &trailer("already linked"));
        }
        // Recorded already, and linked by a hook too: the link is said.
        let commit = repo.commit_raw(&[], &message);
        repo.record(&[link_record(&commit, ONE, AT, TRAILER)]);
        nothing_new(&commit, &trailer("already recorded"));
        agent_link(&repo, &commit, ONE);
        nothing_new(&commit, &trailer("already linked"));
    });
}

// Scenario 4a. REQ-LINEAGE-005: a commit would become its own origin, which is no valid record (FORMATS §3.1).
#[test]
fn a_range_that_holds_the_commit_itself() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let before = repo.commit_raw(&[("a.txt", "1\n")], b"Before\n");
        agent_link(&repo, &before, TWO);
        let commit = repo.commit_raw(&[("a.txt", "2\n")], b"The commit\n");
        let itself = |key: &str| format!("leave range {key} {commit} (is the commit itself)");
        let from = [
            format!("from {before} {TWO}"),
            format!("write range {TWO} {before}"),
        ];
        // Without a session of its own it is one entry without a session.
        let args = [&commit[..], "--from", "base..HEAD"];
        assert_eq!(
            repo.resolve(&args),
            lines(&[&from[..], &[itself("-")]].concat())
        );
        // With one: that reason comes before `already linked`, which holds as well.
        agent_link(&repo, &commit, ONE);
        let found = repo.resolve(&args).remove(0);
        assert!(found.contains(&itself(ONE)), "{found:?}");
        assert!(from.iter().all(|line| found.contains(line)), "{found:?}");
        repo.resolve(&[&args[..], &["--write"]].concat());
        assert_recorded(
            &repo,
            &commit,
            &[
                format!("{ONE} agent env:my-agent"),
                format!("{TWO} derived range {before}"),
            ],
        );
        repo.store().assert_sound();
    });
}

// Scenario 4a, overlapping evidence. REQ-LINK-004, REQ-LINEAGE-005: two ways that led to one origin would be two links, or the
// second would be lost.
#[test]
fn two_ways_to_one_origin_are_one_link_with_both() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        branch(&repo, "topic");
        let change = [("a.txt", "one\n")];
        let origin = repo.commit_raw(&change, b"The original\n");
        agent_link(&repo, &origin, ONE);
        branch(&repo, "copy");
        let copy = repo.commit_raw(&change, &naming("The copy", &[ONE]));
        // The message gives the session, so there is no candidate for it: it would say nothing new.
        let expected = lines(&[format!("named {ONE}"), format!("write trailer {ONE}")]);
        assert_eq!(repo.resolve(&[&copy]), expected);
        repo.record(&[link_record(
            &copy,
            ONE,
            AT,
            &format!(r#""kind":"derived","evidence":["patch-id"],"origin":"{origin}""#),
        )]);
        let args = [&copy[..], "--from", "topic~1..topic", "--write"];
        let found = repo.resolve(&args).remove(0);
        assert!(
            found.contains(&format!("write range {ONE} {origin}")),
            "{found:?}"
        );
        // One link by its origin, seen twice, and beside it the one of the message.
        repo.resolve(&[&copy, "--write"]);
        let document = repo.ask_json(&["show", &copy]);
        let links = document.at("commits.0.sessions.0.links").items().iter();
        let mut links: Vec<String> = links
            .map(|link| {
                let evidence: Vec<&str> =
                    link.at("evidence").items().iter().map(Json::text).collect();
                let origin = link.get("origin").map_or("-", Json::text);
                format!(
                    "{} {origin} {}",
                    evidence.join(","),
                    link.at("observations").number()
                )
            })
            .collect();
        links.sort();
        assert_eq!(
            links,
            [
                format!("patch-id,range {origin} 2"),
                "trailer - 1".to_string()
            ]
        );
    });
}

// Scenario 4a. REQ-LINEAGE-005, REQ-INST-005: a command that says two things at once would do one of them.
#[test]
fn resolve_refuses_what_it_cannot_do_and_writes_nothing() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        repo.commit_raw(&[], &naming("Named", &[ONE]));
        repo.commit_raw(&[], &naming("Named", &[ONE]));
        for args in [
            &[
                "resolve",
                "HEAD",
                "--from",
                "base..HEAD~1",
                "--accept-candidates",
            ][..],
            &[
                "resolve",
                "HEAD",
                "--from",
                "base..HEAD~1",
                "--accept-candidates",
                "--write",
            ],
            &[
                "resolve",
                "HEAD",
                "HEAD~1",
                "--from",
                "base..HEAD~1",
                "--write",
            ],
            &[
                "resolve",
                "HEAD~2..HEAD",
                "--from",
                "base..HEAD~1",
                "--write",
            ],
            &["resolve", "HEAD", "--from", "nope", "--write"],
            &["resolve", "HEAD", "--from"],
            &["resolve", "HEAD", "nope", "--write"],
            &["resolve", "HEAD:src", "--write"],
            &["resolve", "--write"],
            &["resolve", "--all", "--write"],
        ] {
            repo.ask(args).refused(2);
            let run = repo.ask(&with_json(args));
            assert_eq!(run.status(2).json().keys(), ["error"], "{}", run.describe());
        }
        assert_eq!(repo.ledger_commits(), 0);
    });
}

// Scenario 4a. REQ-LINEAGE-003, REQ-NFR-009: a commit that could not be compared would look like one without a candidate.
#[test]
fn resolve_says_when_something_could_not_be_compared() {
    on_each_git(|sandbox| {
        let source = quiet(sandbox, "code");
        source.git(&["tag", "base"]);
        branch(&source, "topic");
        // A part that Git does not show as text.
        source.write(".gitattributes", "*.lock binary\n");
        source.commit("Attributes");
        let origin = source.commit_raw(&[("a.lock", "one\n")], b"A lock file\n");
        agent_link(&source, &origin, ONE);
        let copy = source.commit_raw(&[("a.lock", "two\n")], &naming("Another change", &[TWO]));
        let expected = lines(&[
            format!("named {TWO}"),
            format!("write trailer {TWO}"),
            "incomplete".to_string(),
        ]);
        assert_eq!(source.resolve(&[&copy]), expected);
        // The commit at which a shallow clone ends shows its whole tree as added. Its message is read all the same.
        let last = source.commit_raw(&[("b.txt", "b\n")], &naming("Last", &[ONE]));
        let shallow = sandbox.clone_of(&source, "shallow", &["--depth=1", "--branch=topic"]);
        shallow.init_without_hooks();
        let other = shallow.commit_raw(&[("c.txt", "c\n")], b"Of the clone\n");
        agent_link(&shallow, &other, THREE);
        let expected = lines(&[
            format!("named {ONE}"),
            format!("write trailer {ONE}"),
            "incomplete".to_string(),
        ]);
        assert_eq!(shallow.resolve(&[&last, "--write"]), expected);
        assert_recorded(&shallow, &last, &[format!("{ONE} derived trailer")]);
        // `--from` compares nothing and works there too.
        let found = shallow
            .resolve(&[&other, "--from", &format!("{last}~0"), "--write"])
            .remove(0);
        assert!(
            found.contains(&format!("write range {ONE} {last}")),
            "{found:?}"
        );
    });
}

// Scenario 4a. REQ-NFR-008, REQ-LINEAGE-005: a name that a colleague gave to a branch would become a command when a person
// copies the line, or the copied command would name another commit.
#[test]
fn the_commands_that_resolve_offers_are_safe_and_whole() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        let first = repo.commit_raw(&[("a.txt", "1\n")], b"First\n");
        agent_link(&repo, &first, ONE);
        repo.git(&["checkout", "-q", "main"]);
        let squash = repo.commit_raw(&[("a.txt", "1\n"), ("b.txt", "2\n")], b"Squash\n");
        for (name, is_shown) in [
            ("topic", true),
            ("fix/a_b-1.2", true),
            ("m{1,2}", false),
            ("$(touch${IFS}x)", false),
            ("a;b", false),
            ("a'b", false),
        ] {
            repo.git(&["branch", "-f", name, "topic"]);
            let range = format!("base..{name}");
            let run = repo.ask(&["resolve", "main", "--from", &range]);
            let offered = offered_commands(run.ok());
            if is_shown {
                assert_eq!(
                    offered,
                    [["resolve", &squash, "--from", &range, "--write"]],
                    "{}",
                    run.describe()
                );
            } else {
                assert_eq!(offered, [[""; 0]; 0], "{}", run.describe());
                run.says("the same command with --write");
            }
        }
    });
}

// ----------------------------------------------------------------------------------------------- hostile text

/// Text that would clear the screen, turn the reading direction, or hide in it. `\u{9b}` alone begins an escape sequence.
const HOSTILE: &str = "x\u{1b}[2J\u{1b}]0;title\u{7}\u{202e}abc\u{200b}\u{9b}31m\u{e0041}\u{8}y";

// Scenario 7. REQ-NFR-008, REQ-QUERY-006: a commit of somebody else could rewrite what a person sees in the terminal. In a
// document the value is the text itself, so that a program reads the same.
#[test]
fn no_subject_path_or_line_steers_the_terminal() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let name = format!("{HOSTILE}\n fatal: b.txt");
        let subject = format!("{HOSTILE} subject");
        let content = format!("first {HOSTILE}\n\tsecond\n");
        let message = naming(&subject, &[ONE]);
        let origin = repo.commit_raw(&[(&name, &content)], &message);
        agent_link(&repo, &origin, TWO);
        branch(&repo, "copy");
        let copy = repo.commit_raw(&[(&name, &content)], &message);
        for args in [
            &["show", &origin, &copy][..],
            &["log", "base..copy"],
            &["log", &format!("base..{origin}")],
            &["resolve", &copy],
            &["resolve", &copy, "--from", &origin],
        ] {
            let run = repo.ask(args);
            run.ok().is_safe_for_a_terminal();
            // It is shown, not left out: the letters are there and the escape is written out.
            run.says("abc").says("\\u{1b}[2J");
            let document = repo.ask_json(args);
            let last = document.at("commits").items().first().unwrap();
            assert_eq!(last.at("subject").text(), subject);
        }
        let run = repo.ask(&["blame", "--", &name]);
        is_safe_but_for_tabs(run.ok());
        assert_eq!(
            run.out().lines().filter(|line| line.contains(") ")).count(),
            2,
            "{}",
            run.describe()
        );
        blamed_line(&run, 2, "\tsecond");
        run.says("\\u{1b}[2J")
            .says("\\u{202e}abc\\u{200b}\\u{9b}31m");
        let document = repo.ask_json(&["blame", "--", &name]);
        assert_eq!(document.at("path").text(), name);
        // The document has no text of the file.
        assert!(!document.strings().iter().any(|text| text.contains("first")));
        // What Git says about a name is foreign text too, and so is a word that the message repeats.
        let gone = format!("{name}-gone");
        for args in [
            &["blame", "--", &gone][..],
            &["blame", HOSTILE, "readme.txt"],
            &["blame", "-L", HOSTILE, "readme.txt"],
            &["log", HOSTILE],
            &["log", "-n", HOSTILE],
            &["resolve", HOSTILE],
            &["resolve", "HEAD", "--from", HOSTILE],
            &["show", HOSTILE],
        ] {
            let run = repo.ask(args);
            run.refused(2).is_safe_for_a_terminal();
            repo.ask(&with_json(args))
                .status(2)
                .is_safe_for_a_terminal();
        }
    });
}

// Scenario 7. REQ-NFR-008: a key is made of letters that are safe, but a name of a branch and a range are not.
#[test]
fn a_range_with_strange_names_is_shown_safely() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        // Git allows these in a name: a direction control, a character without width, a C1 control.
        let name = "a\u{202e}b\u{200b}c\u{9b}d";
        repo.git(&["checkout", "-q", "-b", name]);
        let commit = repo.commit_raw(&[], b"One\n");
        agent_link(&repo, &commit, ONE);
        repo.git(&["checkout", "-q", "main"]);
        repo.commit_raw(&[], b"Two\n");
        let range = format!("base..{name}");
        for args in [
            &["log", &range][..],
            &["show", &range],
            &["resolve", "HEAD", "--from", &range],
        ] {
            repo.ask(args).ok().is_safe_for_a_terminal();
        }
        repo.ask(&["log", &format!("{range}-gone")])
            .refused(2)
            .is_safe_for_a_terminal();
    });
}

// ----------------------------------------------------------------------------------------- nothing is written

// Scenario 6. REQ-STORE-004, REQ-LINEAGE-005, REQ-STORE-003: a query would refresh the index, add an object, or record what it
// found. `Repo::ask` compares every file of the code repository and of the register.
#[test]
fn no_query_writes_anything_in_any_kind_of_repository() {
    on_each_git(|sandbox| {
        let main = quiet(sandbox, "code");
        main.git(&["tag", "base"]);
        let origin = main.commit_raw(&[("a.txt", "one\n")], b"One\n");
        agent_link(&main, &origin, ONE);
        capture(sandbox, &main, ONE, "Pick up issue 1.");
        branch(&main, "copy");
        main.commit_raw(&[("a.txt", "one\n")], &naming("Copy", &[TWO]));
        let linked = sandbox.worktree(&main, "linked");
        let bare = sandbox.clone_of(&main, "bare.git", &["--bare"]);
        let partial = sandbox.clone_of(&main, "partial", &["--filter=blob:none", "--no-checkout"]);
        for clone in [&bare, &partial] {
            clone.init_without_hooks();
            clone.record(&[link_record(&origin, ONE, AT, AGENT)]);
        }
        main.make_messy();
        // A file whose time is not the one in the index: `git status` would write the index for it.
        linked.write("a.txt", "one\n");
        for repo in [&main, &linked, &bare, &partial, &main.from_dir("src")] {
            let ledger = repo.store().ledger_head();
            for args in [
                &["show", "HEAD"][..],
                &["show", "HEAD~2..HEAD", "--all"],
                &["log"],
                &["log", "--agent-only", "-n", "1"],
                &["blame", "HEAD", "--", "a.txt"],
                &["blame", "--", "a.txt"],
                &["resolve", "HEAD"],
                &["resolve", "HEAD", "--from", "HEAD~2..HEAD"],
            ] {
                // Which of them fail, in a bare or a partial clone, is not the matter here.
                let run = repo.ask(args);
                assert!(matches!(run.status, Some(0 | 2)), "{}", run.describe());
                repo.ask(&with_json(args)).assert_no_panic();
            }
            assert_eq!(repo.store().ledger_head(), ledger);
        }
        // And with `--write` the code repository stays as it is, in each of them.
        for repo in [&linked, &bare] {
            repo.register_watched(&["resolve", "HEAD", "--write"]).ok();
        }
        main.store().assert_sound();
        bare.store().assert_sound();
    });
}

// Scenario 4 and 1. REQ-QUERY-006, REQ-CAPTURE-009: an answer without what the hooks have queued would look whole.
#[test]
fn every_query_says_that_the_queue_was_not_read() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let commands: [&[&str]; 4] = [
            &["show", "HEAD"],
            &["log"],
            &["blame", "readme.txt"],
            &["resolve", "HEAD"],
        ];
        for args in commands {
            assert!(!flag(&repo.ask_json(args), "queueNotRead"), "{args:?}");
        }
        leave_the_queue_unread(&repo);
        for args in commands {
            let run = repo.register_watched(&with_json(args));
            assert!(flag(&run.ok().json(), "queueNotRead"), "{args:?}");
            assert!(!run.err().trim().is_empty(), "nothing is said: {args:?}");
        }
    });
}

// ------------------------------------------------------------------------------------------ the life of a lineage

// Scenario 1. REQ-LINEAGE-002, REQ-LINEAGE-003, REQ-LINEAGE-005, REQ-LINK-005: after a cherry-pick, a rebase or a squash on a
// forge the work of an agent would have no session any more, and no way to give it back.
#[test]
fn a_lineage_is_shown_and_repaired_at_every_step() {
    on_each_git(|sandbox| {
        let made = lineage(sandbox);
        let (repo, key) = (&made.repo, &made.key);
        for commit in &made.work {
            let links = repo.links(commit);
            assert!(
                links.len() == 1 && links[0].starts_with(&format!("{key} agent ")),
                "{links:?}"
            );
            made.assert_shown(commit, &links, false);
        }
        // A person who picks the commit into another worktree of this clone: the hooks saw it, and nothing says who made it.
        repo.git(&["checkout", "-q", "main"]);
        let elsewhere = sandbox.worktree(repo, "elsewhere");
        // In the second of the agent's commit the picked one would be the same commit, with its link.
        next_second();
        elsewhere.git_as(&[], &["cherry-pick", &made.work[0]]).ok();
        let local = elsewhere.head();
        repo.settle();
        made.assert_shown(&local, &[], true);
        // The first way: what the messages name.
        let trailer = [format!("{key} derived trailer")];
        for commits in [
            &[&local][..],
            &[&made.picked],
            &[&made.rebased[0], &made.rebased[1]],
            &[&made.squashed],
        ] {
            let mut args = vec![];
            for commit in commits {
                made.assert_shown(commit, &[], true);
                args.push(commit.as_str());
            }
            let ledger = repo.ledger_commits();
            for found in repo.resolve(&args) {
                assert_eq!(
                    found,
                    [format!("named {key}"), format!("write trailer {key}")]
                );
            }
            args.push("--write");
            repo.resolve(&args);
            assert_eq!(repo.ledger_commits(), ledger + 1);
            for commit in commits {
                made.assert_shown(commit, &trailer, false);
            }
        }
        // The second: an equal patch. The origin is the one with the smallest ID of those with the same patch and a link.
        made.assert_shown(&made.retold, &[], false);
        let origin = (&made.work[1]).min(&made.rebased[1]);
        let candidate = format!("candidate {origin} {key}");
        let left = format!("leave patch-id {key} {origin} (candidate not accepted)");
        assert_eq!(
            repo.resolve(&[&made.retold, "--write"]),
            [[candidate, left]]
        );
        made.assert_shown(&made.retold, &[], false);
        repo.resolve(&[&made.retold, "--write", "--accept-candidates"]);
        made.assert_shown(&made.retold, &[format!("{key} derived patch-id")], false);
        // The third: the user says what the squash was made from. Nothing else can find it.
        made.assert_shown(&made.bare_squash, &[], false);
        assert_eq!(repo.resolve(&[&made.bare_squash]), [[""; 0]]);
        repo.resolve(&[&made.bare_squash, "--from", "main..topic", "--write"]);
        let from = |origin: &str| format!("{key} derived range {origin}");
        assert_recorded(
            repo,
            &made.bare_squash,
            &made.work.each_ref().map(|id| from(id)),
        );
        made.assert_shown(
            &made.bare_squash,
            &[
                format!("{key} derived range"),
                format!("{key} derived range"),
            ],
            false,
        );
        repo.store().assert_sound();
    });
}
