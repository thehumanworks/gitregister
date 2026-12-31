//! `check` with its policies (REQ-FORGE-003), written from ARCHITECTURE §5.7, §7.5 and FORMATS §7, §8 before the command.
//!
//! `check` below runs every case for the document and for the text. "Reading 8" in a comment is the eighth place of the
//! report M5-6 where the specification allowed two readings.

use e2e::reading::{
    AGENT, AT, MANUAL, ONE, THREE, TRAILER, TWO, agent_link, branch, capture, flag, has_item,
    leave_the_queue_unread, lineage, naming, nested, newer, on_each_git, only, plain, published,
    quiet, quiet_with, rev_list, signing_key, tombstone, with_json,
};
use e2e::transport::LEDGER_FORMAT;
use e2e::{
    Format, Json, LEDGER, Repo, Sandbox, Started, link_record, session_id, text, void_record,
};

const LINKED: [&str; 2] = [
    "`linked` does not see an agent's commit that carries no mark.",
    "A link says that a session was recorded with a commit, not that the session wrote its changes.",
];

/// The line by which a commit is marked with the address of an agent.
const CO_AUTHOR: &str = "Co-authored-by: Claude <noreply@anthropic.com>\n";

const TRANSCRIPTS: [&str; 1] =
    ["`transcripts` does not compare a transcript with what the agent did."];

const SIGNED: [&str; 2] = [
    "`signed` is about the signatures on the commits of the published ledger, which Git judges with the keys this user trusts; it does not say that a record is true.",
    "`signed` does not cover a link that is not published yet.",
];

/// Runs `check` twice, for the document and for the text, and checks what holds for every answer: the status is the one of
/// the results (ARCHITECTURE §5.7), both forms say the same, and what a policy does not establish is said whatever its
/// result is. Neither run may write anything.
#[track_caller]
fn check(repo: &Repo, policies: &[&str], range: &str, status: i32) -> Json {
    check_with(repo, policies, &[], range, status)
}

#[track_caller]
fn check_with(repo: &Repo, policies: &[&str], options: &[&str], range: &str, status: i32) -> Json {
    let mut args = vec!["check"];
    for policy in policies {
        args.extend(["--policy", policy]);
    }
    args.extend(options);
    args.push(range);
    // With `--fetch` a transcript comes into the store, and an event that cannot be handled leaves a line in the log.
    let is_quiet = options.is_empty()
        && !repo
            .register_dir()
            .join("events")
            .read_dir()
            .is_ok_and(|mut all| all.next().is_some());
    let run = |args: &[&str]| {
        if is_quiet {
            repo.ask(args)
        } else {
            repo.register_watched(args)
        }
    };
    let answer = run(&with_json(&args));
    assert!(
        !answer.err().contains("no command 'check'"),
        "the command is missing: check"
    );
    let document = e2e::reading::shaped("check", answer.status(status));
    assert_eq!(
        document.get("error").is_some(),
        status == 2,
        "{}",
        answer.describe()
    );
    let shown = document.at("policies").items();
    let names: Vec<&str> = shown.iter().map(|one| one.at("policy").text()).collect();
    // In one order whatever the order of the arguments, and each once (packet M5-5).
    let order = ["linked", "transcripts", "signed"];
    let expected: Vec<&str> = order
        .into_iter()
        .filter(|name| policies.contains(name))
        .collect();
    assert_eq!(names, expected, "{}", answer.describe());
    let text = run(&args);
    text.status(status).is_safe_for_a_terminal();
    // Every status 2 says why; with another one a warning may stand there, as of a queue that was not read.
    assert!(
        status != 2 || !text.err().trim().is_empty(),
        "{}",
        text.describe()
    );
    let said = plain(&text.out());
    let mut results = Vec::new();
    for policy in shown {
        let result = policy.at("result").text();
        results.push(result);
        // The result of a policy follows from its lists, and a violation wins.
        let expected = match (
            policy.at("failures").items(),
            policy.at("notChecked").items(),
        ) {
            ([_, ..], _) => "violated",
            ([], [_, ..]) => "not checked",
            ([], []) => "holds",
        };
        assert_eq!(result, expected, "{}", answer.describe());
        let sentences: &[&str] = match policy.at("policy").text() {
            "linked" => &LINKED,
            "transcripts" => &TRANSCRIPTS,
            _ => &SIGNED,
        };
        let shown = policy.at("doesNotEstablish").items().iter();
        assert_eq!(shown.map(Json::text).collect::<Vec<_>>(), sentences);
        let reasons = [policy.at("failures"), policy.at("notChecked")];
        let reasons = reasons.iter().flat_map(|items| items.items());
        let reasons = reasons.map(|item| item.at("reason").text());
        for word in [result]
            .into_iter()
            .chain(sentences.iter().copied())
            .chain(reasons)
        {
            assert!(
                said.contains(&plain(word)),
                "the text does not say {word:?}\n{}",
                text.describe()
            );
        }
    }
    let result = ["violated", "not checked", "holds"];
    let result = result.iter().find(|one| results.contains(one)).unwrap();
    assert_eq!(document.at("result").text(), *result);
    let expected = match *result {
        "violated" => 1,
        "not checked" => 2,
        _ => 0,
    };
    assert_eq!(status, expected, "{}", answer.describe());
    document
}

/// Checks that the one policy of a document has exactly these failures and nothing that was not checked. Each is a reason
/// and the members that it must have.
#[track_caller]
fn assert_failures(document: &Json, expected: &[(&str, &[(&str, &str)])]) {
    let policy = document.at("policies.0");
    let failures = policy.at("failures");
    assert_eq!(failures.items().len(), expected.len(), "{policy:?}");
    for (reason, members) in expected {
        assert!(
            has_item(failures, reason, members),
            "no {reason:?} with {members:?} in {policy:?}"
        );
    }
    assert_eq!(policy.at("notChecked").items(), []);
}

/// Checks that the one policy of a document has no failure, and that something was not checked for this reason.
#[track_caller]
fn assert_open(document: &Json, reason: &str, members: &[(&str, &str)]) {
    let policy = document.at("policies.0");
    assert_eq!(policy.at("failures").items(), []);
    assert!(
        has_item(policy.at("notChecked"), reason, members),
        "no {reason:?} with {members:?} in {policy:?}"
    );
}

// Scenario 4, `linked`: every mark. REQ-FORGE-003: an agent's commit without a record would pass because its mark was not
// seen, or a person's commit would be held up.
#[test]
fn check_linked_sees_every_mark_and_nothing_else() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["config", "--add", "register.check.agent", "Bot@Example.com"]);
        repo.git(&[
            "config",
            "--add",
            "register.check.agent",
            "second@example.com",
        ]);
        let person = "ada@example.com";
        let claude = "noreply@anthropic.com";
        let marked: &[(&str, &str, &[u8])] = &[
            (claude, person, b"x\n"),
            (person, claude, b"x\n"),
            ("noreply@openai.com", person, b"x\n"),
            ("CursorAgent@Cursor.com", person, b"x\n"),
            ("bot@example.com", person, b"x\n"),
            (person, "SECOND@example.com", b"x\n"),
            (
                person,
                person,
                b"x\n\nCo-authored-by: Claude <noreply@anthropic.com>\n",
            ),
            (
                person,
                person,
                b"x\n\nCO-AUTHORED-BY:Claude <NoReply@Anthropic.com>\r\n\nmore words\n",
            ),
            (
                person,
                person,
                b"x\n\n  Co-Authored-By: <noreply@openai.com> \t\n",
            ),
            (
                person,
                person,
                b"x\n\nCo-authored-by: a <b> c <bot@example.com>\n",
            ),
            (
                person,
                person,
                b"x\n\nCo-authored-by: \xff\xfe <cursoragent@cursor.com>\n",
            ),
        ];
        for (author, committer, message) in marked {
            let commit = repo.commit_of((author, committer), &[], message);
            let document = check_or_make_ledger(&repo, &commit, 1);
            let member = [("commit", commit.as_str()), ("mark", "address")];
            assert_failures(&document, &[("no link", &member)]);
            assert_eq!(document.at("policies.0.checked").number(), 1);
            // A link to any session is enough for an address.
            agent_link(&repo, &commit, THREE);
            let document = check(&repo, &["linked"], &only(&commit), 0);
            assert_eq!(document.at("policies.0.checked").number(), 1);
        }
        let unmarked: &[(&str, &str, &[u8])] = &[
            (person, person, b"x\n"),
            ("noreply@anthropic.com.example.org", person, b"x\n"),
            ("xnoreply@anthropic.com", person, b"x\n"),
            (
                person,
                person,
                b"x\n\nThanks to Claude <noreply@anthropic.com>\n",
            ),
            (
                person,
                person,
                b"x\n\n> Co-authored-by: Claude <noreply@anthropic.com>\n",
            ),
            (
                person,
                person,
                b"x\n\nCo-authored-by: Claude noreply@anthropic.com\n",
            ),
            (
                person,
                person,
                b"x\n\nCo-authored-by: <noreply@anthropic.com> Ada <ada@example.com>\n",
            ),
            (person, person, b"x\n\nSee Agent-Session: my-agent:run_1\n"),
        ];
        for (author, committer, message) in unmarked {
            let commit = repo.commit_of((author, committer), &[], message);
            let document = check(&repo, &["linked"], &only(&commit), 0);
            assert_eq!(
                document.at("policies.0.checked").number(),
                0,
                "{}",
                String::from_utf8_lossy(message)
            );
            assert_eq!(document.at("range.commits").number(), 1);
        }
    });
}

/// `check --policy linked` for one commit, after a first record: without a ledger no verdict is given.
#[track_caller]
fn check_or_make_ledger(repo: &Repo, commit: &str, status: i32) -> Json {
    if repo.ledger_commits() == 0 {
        let root = rev_list(repo, &["--max-parents=0", "HEAD"]).remove(0);
        repo.record(&[link_record(&root, THREE, AT, MANUAL)]);
    }
    check(repo, &["linked"], &only(commit), status)
}

// Scenario 4, `linked`: holds and violated. REQ-FORGE-003, REQ-LINEAGE-003: a commit that names one session and is linked to
// another, or to none, would pass.
#[test]
fn check_linked_wants_the_session_that_the_message_names() {
    on_each_git(|sandbox| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = &nested(sandbox, format.name());
            let repo = quiet_with(sandbox, "code", format);
            let origin = repo.head();
            let named = "no link to the named session";
            // Every kind of link counts; `manual` too, as FORMATS §3.1 says (reading 8).
            for members in [
                AGENT.to_string(),
                MANUAL.to_string(),
                TRAILER.to_string(),
                r#""kind":"assisted","evidence":["files:1"]"#.to_string(),
                format!(r#""kind":"rewritten","evidence":["rewrite:rebase"],"origin":"{origin}""#),
                format!(r#""kind":"derived","evidence":["range"],"origin":"{origin}""#),
            ] {
                let commit = repo.commit_raw(&[], &naming("Named", &[ONE]));
                let document = check_or_make_ledger(&repo, &commit, 1);
                let member = [
                    ("commit", commit.as_str()),
                    ("session.key", ONE),
                    ("mark", "named"),
                ];
                assert_failures(&document, &[(named, &member)]);
                // To another session does not help.
                agent_link(&repo, &commit, TWO);
                assert_failures(
                    &check(&repo, &["linked"], &only(&commit), 1),
                    &[(named, &member)],
                );
                repo.record(&[link_record(&commit, ONE, AT, &members)]);
                check(&repo, &["linked"], &only(&commit), 0);
            }
            // Marked by a name and by an address: one item, for the name (reading 13).
            let message = format!("Both\n\nAgent-Session: {ONE}\n{CO_AUTHOR}");
            let both = repo.commit_raw(&[], message.as_bytes());
            let member = [
                ("commit", both.as_str()),
                ("session.key", ONE),
                ("mark", "named"),
            ];
            assert_failures(
                &check(&repo, &["linked"], &only(&both), 1),
                &[(named, &member)],
            );
            agent_link(&repo, &both, ONE);
            check(&repo, &["linked"], &only(&both), 0);
            // One line of two without its link, and a pair that a person withdrew.
            let two = repo.commit_raw(&[], &naming("Two", &[ONE, TWO]));
            agent_link(&repo, &two, ONE);
            let member = [("commit", two.as_str()), ("session.key", TWO)];
            assert_failures(
                &check(&repo, &["linked"], &only(&two), 1),
                &[(named, &member)],
            );
            agent_link(&repo, &two, TWO);
            check(&repo, &["linked"], &only(&two), 0);
            repo.record(&[void_record(&two, TWO, AT)]);
            assert_failures(
                &check(&repo, &["linked"], &only(&two), 1),
                &[(named, &member)],
            );
            // Over a range each commit is judged, and the line names the way to repair it.
            let last = repo.commit_raw(&[], &naming("Last", &[THREE]));
            let document = check(&repo, &["linked"], &format!("{origin}..HEAD"), 1);
            assert_eq!(document.at("range.commits").number(), 9);
            assert_eq!(document.at("policies.0.checked").number(), 9);
            assert_failures(
                &document,
                &[
                    (named, &member),
                    (named, &[("commit", &last), ("session.key", THREE)]),
                ],
            );
            let run = repo.ask(&["check", "--policy", "linked", &only(&last)]);
            run.status(1)
                .says(&last[..7])
                .says(THREE)
                .says("resolve")
                .says("--write");
        }
    });
}

// Scenario 4, `linked`: a commit with a candidate. REQ-LINEAGE-003, REQ-FORGE-003: a guess would satisfy a policy.
#[test]
fn check_linked_takes_no_candidate_for_a_link() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let change = [("a.txt", "one\n")];
        branch(&repo, "topic");
        let origin = repo.commit_raw(&change, b"The original\n");
        agent_link(&repo, &origin, ONE);
        branch(&repo, "copy");
        let message = b"The copy\n\nCo-authored-by: Claude <noreply@anthropic.com>\n";
        let copy = repo.commit_raw(&change, message);
        let found = repo.resolve(&[&copy]).remove(0);
        assert!(
            found.contains(&format!("candidate {origin} {ONE}")),
            "{found:?}"
        );
        let failure: (&str, &[(&str, &str)]) =
            ("no link", &[("commit", &copy), ("mark", "address")]);
        assert_failures(&check(&repo, &["linked"], &only(&copy), 1), &[failure]);
        repo.resolve(&[&copy, "--write"]);
        assert_failures(&check(&repo, &["linked"], &only(&copy), 1), &[failure]);
        repo.resolve(&[&copy, "--write", "--accept-candidates"]);
        check(&repo, &["linked"], &only(&copy), 0);
    });
}

// Scenario 4, `linked`: not checked. REQ-FORGE-003, REQ-NFR-007, REQ-NFR-009: a policy would pass over something that nobody
// read, or a commit would be called a violation although the missing link may be in what was not read.
#[test]
fn check_linked_over_what_was_not_read_is_no_verdict() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        // A record of a newer format on the commit, with its link found and without.
        for class in ["links", "voids"] {
            for is_linked in [false, true] {
                let commit = repo.commit_raw(&[], &naming("Named", &[ONE]));
                repo.record(&[newer(class, &commit)]);
                if is_linked {
                    agent_link(&repo, &commit, ONE);
                }
                let document = check(&repo, &["linked"], &only(&commit), 2);
                assert_open(&document, "newer format", &[("commit", &commit)]);
            }
        }
        // On a commit that carries no mark it changes nothing: the policy is not about that commit.
        let plain = repo.commit_raw(&[], b"No mark\n");
        repo.record(&[newer("links", &plain)]);
        check(&repo, &["linked"], &only(&plain), 0);
        // More named sessions than are read, all that are read linked.
        let all: Vec<String> = (0..65).map(|n| format!("my-agent:n{n}")).collect();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        let many = repo.commit_raw(&[], &naming("Many", &all));
        let links: Vec<_> = all[..64]
            .iter()
            .map(|key| link_record(&many, key, AT, AGENT))
            .collect();
        repo.record(&links);
        let document = check(&repo, &["linked"], &only(&many), 2);
        assert_open(&document, "too many named sessions", &[("commit", &many)]);
        // A certain violation is said whatever else could not be read, and both are in the answer.
        let certain = repo.commit_raw(&[], &naming("Certain", &[TWO]));
        let document = check(&repo, &["linked"], "base..HEAD", 1);
        let policy = document.at("policies.0");
        assert_eq!(policy.at("failures").items().len(), 1, "{policy:?}");
        assert!(has_item(
            policy.at("failures"),
            "no link to the named session",
            &[("commit", &certain)]
        ));
        for reason in ["newer format", "too many named sessions"] {
            assert!(has_item(policy.at("notChecked"), reason, &[]), "{policy:?}");
        }
    });
}

// Scenario 4, the row of the queue in both policies. REQ-FORGE-003, DECISIONS D58: a link or a transcript that waits would be
// called missing, or a policy would hold that a waiting event can break.
#[test]
fn check_over_an_unread_queue() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let linked = repo.commit_raw(&[], &naming("Linked", &[ONE]));
        agent_link(&repo, &linked, ONE);
        capture(sandbox, &repo, ONE, "Pick up issue 1.");
        let missing = repo.commit_raw(&[], &naming("Missing", &[TWO]));
        check(&repo, &["linked"], &only(&linked), 0);
        check(&repo, &["linked"], &only(&missing), 1);
        check(&repo, &["transcripts"], &only(&linked), 0);
        leave_the_queue_unread(&repo);
        // `linked` holds where the link is there; where it lacks, it may be waiting.
        let document = check(&repo, &["linked"], &only(&linked), 0);
        assert!(flag(&document, "queueNotRead"));
        let document = check(&repo, &["linked"], &only(&missing), 2);
        assert_open(&document, "queue not read", &[("commit", &missing)]);
        // `transcripts` never holds: an event can link another session to a commit of the range.
        let document = check(&repo, &["transcripts"], &only(&linked), 2);
        assert_open(&document, "queue not read", &[]);
        // A session that counts as never captured has an item of its own beside the one of the range.
        agent_link(&repo, &linked, THREE);
        let document = check(&repo, &["transcripts"], &only(&linked), 2);
        assert_open(&document, "queue not read", &[("session.key", THREE)]);
        assert_eq!(document.at("policies.0.notChecked").items().len(), 2);
        // What the ledger states is certain all the same.
        repo.record(&[tombstone(THREE, None)]);
        let document = check(&repo, &["transcripts"], &only(&linked), 1);
        assert!(has_item(
            document.at("policies.0.failures"),
            "purged",
            &[("session.key", THREE)]
        ));
        // Damage is said of the store as it is, although a waiting capture may replace the snapshot.
        let id = session_id(ONE);
        let name = format!("refs/register/sessions/{}/{id}", &id[..2]);
        let mut files = repo.store().files(&repo.store().refs()[&name]);
        let snapshot = repo.store().snapshot(ONE);
        let path = format!("snapshots/{}/transcript", snapshot.id);
        files.insert(path, b"{}\n".to_vec());
        let ended = snapshot.manifest.at("ended").number();
        repo.store().write_session(ONE, &files, ended);
        let document = check(&repo, &["transcripts"], &only(&linked), 1);
        let damaged = [("session.key", ONE), ("snapshot", snapshot.id.as_str())];
        assert!(has_item(
            document.at("policies.0.failures"),
            "damaged",
            &damaged
        ));
        // An empty range has no commit that an event could bring a session to (reading 9).
        let document = check(&repo, &["linked", "transcripts"], "HEAD..HEAD", 0);
        assert!(flag(&document, "queueNotRead"));
    });
}

/// Puts so many bytes of links under a commit that a reader refuses them before it asks for their content: 512 MiB is the
/// limit (ARCHITECTURE §7.2). One object of 65,000 bytes stands there under 9,000 names.
fn put_too_many_links(repo: &Repo, commit: &str) {
    let store = repo.store();
    let make = |args: &[&str], input: &[u8]| {
        let run = store.git_run(args, input);
        run.ok();
        run.out().trim_end().to_string()
    };
    let hash = ["hash-object", "-w", "--stdin"];
    let blob = make(&hash, &vec![b'x'; 65_000]);
    let format = make(&hash, LEDGER_FORMAT.as_bytes());
    let names: String = (0..9_000)
        .map(|n| format!("100644 blob {blob}\t{n:064x}\n"))
        .collect();
    let mut tree = make(&["mktree"], names.as_bytes());
    for name in [commit, &commit[..2]] {
        tree = make(
            &["mktree"],
            format!("040000 tree {tree}\t{name}\n").as_bytes(),
        );
    }
    let top = format!("100644 blob {format}\tformat\n040000 tree {tree}\tlinks\n");
    let tree = make(&["mktree"], top.as_bytes());
    let head = make(&["commit-tree", "-m", "records", &tree], b"");
    store.git(&["update-ref", LEDGER, &head]);
}

// Scenario 4, "links not read" in both policies. REQ-FORGE-003, REQ-NFR-008: links over the limits would count as none, or as
// enough. Reading 10: `check` answers with the reason, although `show` refuses the commit.
#[test]
fn check_over_links_that_were_not_read() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let commit = repo.commit_raw(&[], &naming("Named", &[ONE]));
        put_too_many_links(&repo, &commit);
        for policy in ["linked", "transcripts"] {
            let document = check(&repo, &[policy], &only(&commit), 2);
            assert_open(&document, "links not read", &[]);
        }
    });
}

/// A clone of depth 1 that has the tips of `main` and `topic` alone, whose histories met before that.
fn shallow_with_two_tips(sandbox: &Sandbox, source: &Repo) -> Repo {
    let shallow = sandbox.clone_of(source, "shallow", &["--depth=1", "--no-single-branch"]);
    shallow.init_without_hooks();
    shallow
}

// Scenario 4, "the range is cut" in both policies. REQ-FORGE-003, REQ-NFR-009: a pipeline with a shallow clone would pass
// commits that it never saw. `signed` does not depend on it.
#[test]
fn check_of_a_range_that_a_shallow_clone_cuts() {
    on_each_git(|sandbox| {
        let source = quiet(sandbox, "code");
        source.git(&["checkout", "-q", "-b", "topic"]);
        source.commit_raw(&[], &naming("Nobody sees this", &[TWO]));
        let tip = source.commit_raw(&[], &naming("The tip", &[ONE]));
        source.git(&["checkout", "-q", "main"]);
        source.commit_raw(&[], b"Main goes on\n");
        let shallow = shallow_with_two_tips(sandbox, &source);
        agent_link(&shallow, &tip, ONE);
        capture(sandbox, &shallow, ONE, "Pick up issue 1.");
        let range = "origin/main..origin/topic";
        for policy in ["linked", "transcripts"] {
            let document = check(&shallow, &[policy], range, 2);
            assert_open(&document, "range is cut", &[]);
            assert!(flag(&document, "range.isCut"));
            assert_eq!(document.at("range.commits").number(), 1);
            let run = shallow.ask(&["check", "--policy", policy, range]);
            let said = run.status(2).all().to_lowercase();
            assert!(said.contains("shallow"), "{}", run.describe());
        }
        // The violation of a commit that is there is certain.
        shallow.record(&[void_record(&tip, ONE, AT)]);
        let document = check(&shallow, &["linked"], range, 1);
        assert!(has_item(
            document.at("policies.0.notChecked"),
            "range is cut",
            &[]
        ));
        let key = sign_the_ledger(sandbox, &shallow);
        assert!(key.exists());
        check(&shallow, &["signed"], range, 0);
    });
}

// Scenario 4, `transcripts`. REQ-FORGE-003, REQ-LINK-003: a reviewer would be told that every session can be read when one was
// never captured, purged, scrubbed or damaged.
#[test]
fn check_transcripts_judges_each_session_of_the_range() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let commit = repo.commit_raw(&[], b"One\n");
        let other = repo.commit_raw(&[], b"Other\n");
        capture(sandbox, &repo, ONE, "Pick up issue 1.");
        agent_link(&repo, &commit, ONE);
        agent_link(&repo, &other, ONE);
        // Linked twice, one session; it is judged for a commit without a mark too (DECISIONS D52, 11).
        let document = check(&repo, &["transcripts"], "base..HEAD", 0);
        assert_eq!(document.at("policies.0.checked").number(), 1);
        // A withdrawn link brings no session, and a name in a message does not either.
        repo.record(&[
            link_record(&commit, TWO, AT, AGENT),
            void_record(&commit, TWO, AT),
        ]);
        let named = repo.commit_raw(&[], &naming("Named", &[THREE]));
        check(&repo, &["transcripts"], "base..HEAD", 0);
        // Never captured.
        agent_link(&repo, &named, THREE);
        let session = ("session.key", THREE);
        let document = check(&repo, &["transcripts"], "base..HEAD", 1);
        assert_failures(&document, &[("never captured", &[session])]);
        check(&repo, &["transcripts"], &only(&commit), 0);
        // Scrubbed and not replaced; then purged, which is for good, also with a record of a newer format about it.
        capture(sandbox, &repo, THREE, "Pick up issue 3.");
        check(&repo, &["transcripts"], "base..HEAD", 0);
        let snapshot = repo.store().snapshot(THREE).id;
        repo.record(&[tombstone(THREE, Some(&snapshot))]);
        let document = check(&repo, &["transcripts"], "base..HEAD", 1);
        assert_failures(&document, &[("scrubbed", &[session])]);
        repo.record(&[tombstone(THREE, None)]);
        let document = check(&repo, &["transcripts"], "base..HEAD", 1);
        assert_failures(&document, &[("purged", &[session])]);
        repo.record(&[newer("sessions", THREE)]);
        let document = check(&repo, &["transcripts"], "base..HEAD", 1);
        assert_failures(&document, &[("purged", &[session])]);
        // A record of a newer format about a session that is here and good: what is current may be another one.
        repo.record(&[newer("sessions", ONE)]);
        let document = check(&repo, &["transcripts"], &only(&commit), 2);
        assert_open(&document, "newer format", &[("session.key", ONE)]);
    });
}

// Scenario 4, `transcripts` with several snapshots. REQ-FORGE-003: of a session in two states only one would be looked at, or
// a snapshot that was scrubbed would count as missing for ever.
#[test]
fn check_transcripts_judges_each_current_snapshot() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let commit = repo.commit_raw(&[], b"One\n");
        agent_link(&repo, &commit, ONE);
        capture(sandbox, &repo, ONE, "One beginning");
        capture(sandbox, &repo, ONE, "Another beginning, which is longer");
        let snapshots = repo.store().snapshots(ONE);
        assert_eq!(snapshots.len(), 2, "the session did not diverge");
        let document = check(&repo, &["transcripts"], &only(&commit), 0);
        assert_eq!(document.at("policies.0.checked").number(), 1);
        // The one that no command shows is changed in the store.
        let shorter = snapshots
            .iter()
            .min_by_key(|one| one.transcript.len())
            .unwrap();
        let name = format!(
            "refs/register/sessions/{0}/{1}",
            &session_id(ONE)[..2],
            session_id(ONE)
        );
        let whole = repo.store().files(&repo.store().refs()[&name]);
        let mut files = whole.clone();
        files.insert(
            format!("snapshots/{}/transcript", shorter.id),
            b"{}\n".to_vec(),
        );
        let ended = |one: &e2e::Snapshot| one.manifest.at("ended").number();
        let ended = snapshots.iter().map(ended).max().unwrap();
        repo.store().write_session(ONE, &files, ended);
        let document = check(&repo, &["transcripts"], &only(&commit), 1);
        assert!(
            has_item(
                document.at("policies.0.failures"),
                "damaged",
                &[("session.key", ONE)]
            ),
            "{document:?}"
        );
        repo.store().write_session(ONE, &whole, ended);
        // Scrubbed and not replaced: the other one is here and good, and nothing is said of the first.
        repo.record(&[tombstone(ONE, Some(&shorter.id))]);
        check(&repo, &["transcripts"], &only(&commit), 0);
        // Damage of the only snapshot that is left.
        repo.store().write_session(ONE, &files, ended);
        let longer = snapshots.iter().find(|one| one.id != shorter.id).unwrap();
        files = whole;
        files.insert(
            format!("snapshots/{}/transcript", longer.id),
            b"{}\n".to_vec(),
        );
        files.retain(|path, _| !path.contains(&shorter.id));
        repo.store().write_session(ONE, &files, ended);
        let document = check(&repo, &["transcripts"], &only(&commit), 1);
        assert_failures(
            &document,
            &[("damaged", &[("session.key", ONE), ("snapshot", &longer.id)])],
        );
    });
}

// Scenario 4, `transcripts`. REQ-FORGE-003, REQ-NFR-007: "a session that is linked only through commits that a record of a newer
// format touches is not judged, also when the ledger calls it purged. Linked through one commit of the range that was read
// whole, it is judged" (ARCHITECTURE §5.7).
#[test]
fn check_transcripts_judges_a_session_only_by_a_commit_that_was_read_whole() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.git(&["tag", "base"]);
        let unread = repo.commit_raw(&[], b"With an unread record\n");
        let read = repo.commit_raw(&[], b"Read whole\n");
        agent_link(&repo, &unread, ONE);
        repo.record(&[newer("voids", &unread), tombstone(ONE, None)]);
        let document = check(&repo, &["transcripts"], "base..HEAD", 2);
        assert_open(&document, "newer format", &[("commit", &unread)]);
        agent_link(&repo, &read, ONE);
        let document = check(&repo, &["transcripts"], "base..HEAD", 1);
        let policy = document.at("policies.0");
        assert!(
            has_item(policy.at("failures"), "purged", &[("session.key", ONE)]),
            "{policy:?}"
        );
        assert!(
            has_item(
                policy.at("notChecked"),
                "newer format",
                &[("commit", &unread)]
            ),
            "{policy:?}"
        );
        // A session with entries, none of them current and no tombstone, counts as scrubbed away: two entries that replace
        // each other, which only false entries do.
        let looped = repo.commit_raw(&[], b"Looped\n");
        agent_link(&repo, &looped, TWO);
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        for (snapshot, replaces) in [(&a, &b), (&b, &a)] {
            let entry = format!(
                r#"{{"t":"session","v":1,"session":"{TWO}","snapshot":"{snapshot}","provider":{{"kind":"my-agent"}},"ended":{AT},"stats":{{"prompts":1,"responses":1,"tools":0,"redactions":0}},"transcript":{{"bytes":10,"format":"generic-jsonl","sha256":"{a}"}},"replaces":["{replaces}"],"scope":"repo"}}"#
            );
            repo.record(&[e2e::reading::session_record(TWO, &entry)]);
        }
        let document = check(&repo, &["transcripts"], &only(&looped), 1);
        assert_failures(&document, &[("scrubbed", &[("session.key", TWO)])]);
    });
}

/// A clone with a register that has the ledger of `origin` and no transcript. `level` is what the first clone shares.
fn shared(sandbox: &Sandbox, level: &str) -> (Repo, Repo, Repo, String) {
    let repo = quiet(sandbox, "code");
    let commit = repo.commit_raw(&[], b"One\n");
    agent_link(&repo, &commit, ONE);
    capture(sandbox, &repo, ONE, "Pick up issue 1.");
    let remote = sandbox.bare("remote.git", Format::Sha1);
    repo.git(&["remote", "add", "origin", text(&remote.dir)]);
    repo.git(&["push", "-q", "origin", "main"]);
    repo.register(&["share", "origin", level]).ok();
    repo.register(&["sync", "origin"]).ok();
    let clone = sandbox.clone_of(&remote, "clone", &[]);
    clone.register(&["fetch", "origin"]).ok();
    (repo, remote, clone, commit)
}

// Scenario 4, `transcripts` where the transcript is elsewhere. REQ-FORGE-003, REQ-SYNC-007, REQ-PRIV-001: a pipeline that has
// only the ledger would call every session a violation, or use the network without being asked.
#[test]
fn check_transcripts_asks_the_remotes_only_when_told() {
    on_each_git(|sandbox| {
        let (_, remote, clone, commit) = shared(sandbox, "all");
        let range = only(&commit);
        let document = check(&clone, &["transcripts"], &range, 2);
        assert_open(&document, "not here", &[("session.key", ONE)]);
        let run = clone.ask(&["check", "--policy", "transcripts", &range]);
        run.status(2).says("--fetch");
        // The remote is away: it could have it, so this is no verdict.
        let away = sandbox.path("away.git");
        std::fs::rename(&remote.dir, &away).unwrap();
        let document = check_with(&clone, &["transcripts"], &["--fetch"], &range, 2);
        assert_open(&document, "remote not reached", &[("session.key", ONE)]);
        std::fs::rename(&away, &remote.dir).unwrap();
        check_with(&clone, &["transcripts"], &["--fetch"], &range, 0);
        // It is kept as the remote's and not as this clone's own (DECISIONS D49), and is here from now on.
        let id = session_id(ONE);
        let refs = clone.store().refs();
        assert!(
            refs.contains_key(&format!(
                "refs/register/remotes/origin/sessions/{}/{id}",
                &id[..2]
            )),
            "{refs:?}"
        );
        assert!(
            !refs.contains_key(&format!("refs/register/sessions/{}/{id}", &id[..2])),
            "{refs:?}"
        );
        std::fs::rename(&remote.dir, &away).unwrap();
        check(&clone, &["transcripts"], &range, 0);
        // `linked` never needed any of it.
        check(&clone, &["linked"], &range, 0);
    });
}

// Scenario 4, `transcripts` with `--fetch`, the certain failures. REQ-FORGE-003, REQ-NFR-008: a transcript that nobody has, or
// that was changed on the remote, would be "not checked" for ever, or taken for good.
#[test]
fn check_transcripts_says_that_no_remote_has_it_or_that_it_is_damaged() {
    on_each_git(|sandbox| {
        let (repo, remote, clone, commit) = shared(sandbox, "ledger");
        let range = only(&commit);
        let session = [("session.key", ONE)];
        let document = check_with(&clone, &["transcripts"], &["--fetch"], &range, 1);
        assert_failures(&document, &[("no remote has it", &session)]);
        // A second remote that has the ledger too and is away: it could have it.
        let second = sandbox.clone_of(&remote, "second.git", &["--bare"]);
        remote.git(&[
            "push",
            "-q",
            text(&second.dir),
            "+refs/register/ledger:refs/register/ledger",
        ]);
        clone.git(&["remote", "add", "second", text(&second.dir)]);
        clone.register(&["fetch", "second"]).ok();
        let away = sandbox.path("away.git");
        std::fs::rename(&second.dir, &away).unwrap();
        let document = check_with(&clone, &["transcripts"], &["--fetch"], &range, 2);
        assert_open(&document, "remote not reached", &session);
        // The first remote gets a transcript that is not the one of its manifest.
        let id = session_id(ONE);
        let name = format!("refs/register/sessions/{}/{id}", &id[..2]);
        let mut files = repo.store().files(&repo.store().refs()[&name]);
        let snapshot = repo.store().snapshot(ONE);
        files.insert(
            format!("snapshots/{}/transcript", snapshot.id),
            b"{}\n".to_vec(),
        );
        repo.store()
            .write_session(ONE, &files, snapshot.manifest.at("ended").number());
        repo.store()
            .git(&["push", "-q", text(&remote.dir), &format!("+{name}:{name}")]);
        std::fs::rename(&away, &second.dir).unwrap();
        let document = check_with(&clone, &["transcripts"], &["--fetch"], &range, 1);
        assert_failures(&document, &[("damaged", &session)]);
    });
}

/// Gives the store the ledger of a remote `origin`: two commits, signed with a key that the user trusts. Returns the key.
fn sign_the_ledger(sandbox: &Sandbox, repo: &Repo) -> std::path::PathBuf {
    let (key, line) = signing_key(sandbox, "trusted");
    let signers = sandbox.file("signers", line);
    repo.git(&["config", "gpg.ssh.allowedSignersFile", &signers]);
    let first = published(repo, Some(&key), None);
    let second = published(repo, Some(&key), Some(&first));
    set_remote_ledger(repo, "origin", &second);
    key
}

fn set_remote_ledger(repo: &Repo, remote: &str, commit: &str) {
    let name = format!("refs/register/remotes/{remote}/ledger");
    repo.store().git(&["update-ref", &name, commit]);
}

// Scenario 4, `signed`. REQ-FORGE-003, REQ-LEDGER-004: a ledger with one commit of somebody else in its history would count as
// signed because its newest commit is.
#[test]
fn check_signed_judges_every_commit_that_was_published() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.record(&[link_record(&repo.head(), ONE, AT, MANUAL)]);
        let range = "HEAD~1..HEAD";
        let check = |status| check(&repo, &["signed"], range, status);
        assert_open(&check(2), "no remote ledger", &[]);
        let key = sign_the_ledger(sandbox, &repo);
        let document = check(0);
        assert_eq!(document.at("policies.0.checked").number(), 2);
        // The range does not matter, nor that the local ledger has commits that nobody signed.
        repo.register(&["check", "--policy", "signed", "HEAD..HEAD"])
            .ok();
        // The first commit of a history, and one in its middle, without a signature.
        let first = published(&repo, None, None);
        let second = published(&repo, Some(&key), Some(&first));
        set_remote_ledger(&repo, "origin", &second);
        let ledger = |id| [("remote", "origin"), ("ledgerCommit", id)];
        assert_failures(&check(1), &[("not signed", &ledger(&first))]);
        // A signature of a key that the user does not trust, and one that belongs to another text.
        let (stranger, _) = signing_key(sandbox, "stranger");
        let foreign = published(&repo, Some(&stranger), None);
        let good = published(&repo, Some(&key), Some(&foreign));
        let store = repo.store();
        let changed = store
            .git(&["cat-file", "commit", &good])
            .replace("\n\npublish", "\n\nPublish");
        let run = store.git_run(
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            format!("{changed}\n").as_bytes(),
        );
        let changed = run.ok().out().trim().to_string();
        set_remote_ledger(&repo, "origin", &changed);
        let expected = [
            ("not accepted", &ledger(&foreign)[..]),
            ("not accepted", &ledger(&changed)[..]),
        ];
        assert_failures(&check(1), &expected);
        // Each remote is judged by itself.
        sign_the_other(&repo, &key);
        let document = check(1);
        assert_failures(&document, &expected);
        assert_eq!(document.at("policies.0.checked").number(), 3);
        set_remote_ledger(&repo, "origin", &published(&repo, Some(&key), None));
        check(0);
    });
}

/// A second remote whose ledger has one good commit.
fn sign_the_other(repo: &Repo, key: &std::path::Path) {
    let first = published(repo, Some(key), None);
    set_remote_ledger(repo, "second", &first);
}

// Scenario 4, `signed`: not checked. REQ-FORGE-003: without the signature program, or with a part of the history missing, the
// ledger would pass or be called false.
#[test]
fn check_signed_without_the_program_or_the_history_is_no_verdict() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        repo.record(&[link_record(&repo.head(), ONE, AT, MANUAL)]);
        let key = sign_the_ledger(sandbox, &repo);
        let range = "HEAD~1..HEAD";
        repo.git(&[
            "config",
            "gpg.ssh.program",
            text(&sandbox.path("no such program")),
        ]);
        let document = check(&repo, &["signed"], range, 2);
        assert_open(&document, "cannot verify", &[("remote", "origin")]);
        // A commit without any signature needs no program: that failure is certain.
        let bare = published(&repo, None, None);
        set_remote_ledger(&repo, "second", &bare);
        let document = check(&repo, &["signed"], range, 1);
        assert!(has_item(
            document.at("policies.0.failures"),
            "not signed",
            &[("ledgerCommit", &bare)]
        ));
        assert!(has_item(
            document.at("policies.0.notChecked"),
            "cannot verify",
            &[]
        ));
        repo.git(&["config", "--unset", "gpg.ssh.program"]);
        // The first of three commits is lost.
        let store = repo.store();
        store.git(&["update-ref", "-d", "refs/register/remotes/second/ledger"]);
        let first = published(&repo, Some(&key), None);
        let second = published(&repo, Some(&key), Some(&first));
        let third = published(&repo, Some(&key), Some(&second));
        assert_ne!(first, second);
        set_remote_ledger(&repo, "origin", &third);
        check(&repo, &["signed"], range, 0);
        std::fs::remove_file(
            store
                .path
                .join("objects")
                .join(&first[..2])
                .join(&first[2..]),
        )
        .unwrap();
        let document = check(&repo, &["signed"], range, 2);
        assert_open(&document, "history not read", &[("remote", "origin")]);
    });
}

// Scenario 4, the precedence of the statuses. REQ-FORGE-003: one policy that holds, or that could not be checked, would hide
// the violation of another.
#[test]
fn check_of_several_policies_has_the_worst_result() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let good = repo.commit_raw(&[], &naming("Good", &[ONE]));
        agent_link(&repo, &good, ONE);
        capture(sandbox, &repo, ONE, "Pick up issue 1.");
        let bad = repo.commit_raw(&[], &naming("Bad", &[TWO]));
        let results = |document: &Json| {
            let policies = document.at("policies").items().iter();
            policies
                .map(|one| one.at("result").text().to_string())
                .collect::<Vec<_>>()
        };
        // Without a remote's ledger `signed` is not checked.
        let both = check(&repo, &["linked", "transcripts"], &only(&good), 0);
        assert_eq!(results(&both), ["holds", "holds"]);
        let open = check(&repo, &["linked", "signed"], &only(&good), 2);
        assert_eq!(results(&open), ["holds", "not checked"]);
        for (policies, expected) in [
            (["linked", "signed"], ["violated", "not checked"]),
            (["signed", "linked"], ["violated", "not checked"]),
            (["transcripts", "linked"], ["violated", "holds"]),
        ] {
            assert_eq!(results(&check(&repo, &policies, &only(&bad), 1)), expected);
        }
        let all = check(&repo, &["linked", "transcripts", "signed"], &only(&bad), 1);
        assert_eq!(results(&all), ["violated", "holds", "not checked"]);
        let twice = check(&repo, &["linked", "linked"], &only(&bad), 1);
        assert_eq!(results(&twice), ["violated"]);
    });
}

// Scenario 4, what ends the command before a verdict. REQ-FORGE-003, REQ-INST-005: a pipeline that forgot `fetch`, or that has a
// typing error in its range, would read "violated" for every commit, or "holds".
#[test]
fn check_gives_no_verdict_without_a_ledger_or_a_range() {
    on_each_git(|sandbox| {
        let refused = |repo: &Repo, args: &[&str]| {
            let run = repo.ask(args);
            assert!(
                !run.err().contains("no command 'check'"),
                "the command is missing: check"
            );
            run.refused(2);
            let run = repo.ask(&with_json(args));
            assert_eq!(run.status(2).json().keys(), ["error"], "{}", run.describe());
        };
        let range = "HEAD~1..HEAD";
        let bare = sandbox.repo("no-store");
        let empty = quiet(sandbox, "no-ledger");
        for policy in ["linked", "transcripts", "signed"] {
            refused(&bare, &["check", "--policy", policy, range]);
            refused(&empty, &["check", "--policy", policy, range]);
            refused(&empty, &["check", "--policy", policy, "HEAD..HEAD"]);
        }
        assert!(!bare.register_dir().exists(), "check made a register");
        let repo = quiet(sandbox, "code");
        repo.record(&[link_record(&repo.head(), ONE, AT, MANUAL)]);
        for args in [
            &["check", "--policy", "linked", "nope..HEAD"][..],
            &["check", "--policy", "linked", "HEAD:src..HEAD"],
            &["check", "--policy", "linked"],
            &["check", range],
            &["check", "--policy", range],
            &["check", "--policy", "Linked", range],
            &["check", "--policy", "everything", range],
            &[
                "check",
                "--policy",
                "linked",
                "--policy",
                "everything",
                range,
            ],
            &["check", "--policy", "linked", "--strict", range],
        ] {
            refused(&repo, args);
        }
        check(&repo, &["linked"], range, 0);
    });
}

// Scenario 4, the empty range. REQ-FORGE-003: a merge request without commits would fail its pipeline, or pass without a word.
#[test]
fn check_of_an_empty_range_holds_and_says_so() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let commit = repo.commit_raw(&[], &naming("Not in the range", &[ONE]));
        repo.record(&[link_record(&commit, TWO, AT, MANUAL)]);
        for range in ["HEAD..HEAD", "HEAD..HEAD~1"] {
            let document = check(&repo, &["linked", "transcripts"], range, 0);
            assert_eq!(document.at("range.commits").number(), 0);
            for policy in document.at("policies").items() {
                assert_eq!(policy.at("checked").number(), 0);
            }
            let run = repo.ask(&["check", "--policy", "linked", range]);
            // Reading 11: "the answer says that it looked at nothing" gives no words.
            let said = plain(&run.ok().out()).to_lowercase();
            let words = ["nothing", "no commit", "0 commits", "empty"];
            assert!(
                words.iter().any(|word| said.contains(word)),
                "{}",
                run.describe()
            );
        }
    });
}

// Scenario 4, the verdict with standard output closed. REQ-FORGE-003: `check … | head -1` in a pipeline would turn a violation
// into a success.
#[test]
fn check_keeps_its_verdict_when_nobody_reads() {
    on_each_git(|sandbox| {
        let repo = quiet(sandbox, "code");
        let good = repo.commit_raw(&[], &naming("Good", &[ONE]));
        agent_link(&repo, &good, ONE);
        let bad = repo.commit_raw(&[], &naming("Bad", &[TWO]));
        for (policy, commit, status) in [
            ("linked", &good, 0),
            ("linked", &bad, 1),
            ("signed", &good, 2),
        ] {
            for form in [&[][..], &["--json"]] {
                let range = only(commit);
                let args = [&["check"], form, &["--policy", policy, &range]].concat();
                check(&repo, &[policy], &range, status);
                let command = repo.env.register_command(&repo.dir, &args);
                let run = Started::with_closed_stdout(command).wait();
                run.status(status);
            }
        }
    });
}

// Scenario 1, as `check` sees it. REQ-FORGE-003, REQ-LINEAGE-002, REQ-LINEAGE-005: a pipeline would pass a commit whose session
// nobody recorded, or refuse one that was repaired.
#[test]
fn check_follows_a_lineage_through_its_repairs() {
    on_each_git(|sandbox| {
        let made = lineage(sandbox);
        let (repo, key) = (&made.repo, &made.key);
        repo.settle();
        check(repo, &["linked", "transcripts"], "main..topic", 0);
        let named = "no link to the named session";
        for commit in [
            &made.picked,
            &made.rebased[0],
            &made.rebased[1],
            &made.squashed,
        ] {
            let members = [
                ("commit", commit.as_str()),
                ("session.key", key),
                ("mark", "named"),
            ];
            assert_failures(
                &check(repo, &["linked"], &only(commit), 1),
                &[(named, &members)],
            );
            repo.resolve(&[commit, "--write"]);
            check(repo, &["linked", "transcripts"], &only(commit), 0);
        }
        for (commit, way) in [
            (&made.retold, &["--accept-candidates"][..]),
            (&made.bare_squash, &["--from", "main..topic"]),
        ] {
            let members = [("commit", commit.as_str()), ("mark", "address")];
            assert_failures(
                &check(repo, &["linked"], &only(commit), 1),
                &[("no link", &members)],
            );
            repo.resolve(&[&[commit.as_str()], way, &["--write"]].concat());
            check(repo, &["linked"], &only(commit), 0);
        }
    });
}
