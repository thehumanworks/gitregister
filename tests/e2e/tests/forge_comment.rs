//! `forge comment`: REQ-FORGE-001 and REQ-FORGE-002 (ARCHITECTURE §5.11, FORMATS §8, DECISIONS D69). Stand-ins answer for the
//! forges, and no token here is one.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use e2e::fake::letters;
use e2e::forge::{Forge, Product};
use e2e::notes::{ACCOUNT, Writes};
use e2e::reading::tombstone;
use e2e::{
    Json, Repo, Run, Sandbox, Started, Transcript, link_record, session_id, text, void_record,
};

/// The forge, the program that asks it and the variable with the token for `curl`.
type Way = (Product, Option<&'static str>);

const WAYS: [Way; 4] = [
    (Product::GitHub, None),
    (Product::GitHub, Some("GH_TOKEN")),
    (Product::GitLab, None),
    (Product::GitLab, Some("GITLAB_TOKEN")),
];
const OWN: [Way; 2] = [WAYS[0], WAYS[2]];

const RUN_1: &str = "my-agent:run_1";
const CODEX: &str = "codex:s-3";
const NAMED: &str = "gemini-cli:named";
const AGENT: &str = r#""kind":"agent","evidence":["tool-commit"]"#;
const AT: u64 = 1_766_440_000;
const FIRST_LINE: &str = "<!-- gitregister:comment -->";
const SOMEBODY: u64 = 42;
/// Stands in everything that must not leave this machine.
const MARKER: &str = "PRIVATE-WORDS";

/// The commits of the request. None of them is in the repository, as after a rebase on the forge.
fn commits() -> [String; 3] {
    ["1", "2", "3"].map(|digit| digit.repeat(40))
}

fn digits(session: &str) -> String {
    session_id(session)[..12].to_string()
}

/// A clone, and a forge with a request that has three commits: with a session, with one that its message names, with none.
struct Request {
    sandbox: Sandbox,
    repo: Repo,
    forge: Forge,
    way: Way,
    token: String,
}

impl Request {
    fn new(way: Way) -> Request {
        let sandbox = Sandbox::new();
        let program = match way.1 {
            Some(_) => "curl",
            None => way.0.program(),
        };
        let forge = Forge::new(&sandbox, way.0, "forge", &[program]);
        let [one, two, three] = commits();
        let of_two = format!(
            "{MARKER} Fix\n\nAgent-Session: {NAMED}\nCo-authored-by: A <{MARKER}@example.com>\n"
        );
        let commits = [
            (one.as_str(), MARKER),
            (two.as_str(), of_two.as_str()),
            (three.as_str(), ""),
        ];
        forge.open_request(7, &commits);
        let repo = clone_in(&sandbox, "code", way.0);
        repo.store()
            .add_records(&[link_record(&one, RUN_1, AT, AGENT)]);
        Request {
            sandbox,
            repo,
            forge,
            way,
            token: letters(59, 40),
        }
    }

    /// The environment of a command: the stand-ins alone, and a token when `curl` is used.
    fn run_in(&self, repo: &Repo, args: &[&str], more: &[(&str, &str)]) -> Run {
        let path = self.forge.path();
        let mut variables = vec![("PATH", text(&path))];
        variables.extend(self.way.1.map(|name| (name, self.token.as_str())));
        variables.extend(more);
        let args = [&["forge", "comment"], args].concat();
        let run = repo.env.register_with(&repo.dir, &args, &variables);
        run.is_safe_for_a_terminal()
            .hides(MARKER)
            .hides(&self.token);
        assert!(!self.forge.calls().contains(&self.token));
        run
    }

    fn run(&self, args: &[&str]) -> Run {
        self.run_in(&self.repo, args, &[])
    }

    #[track_caller]
    fn json(&self, args: &[&str]) -> Json {
        self.run(&[args, &["--json"]].concat()).ok().json()
    }

    /// What a run did, and how many further comments it deleted.
    #[track_caller]
    fn action(&self) -> (String, u64) {
        let json = self.json(&["7"]);
        (
            json.at("action").text().to_string(),
            json.at("deleted").number(),
        )
    }

    /// Records a session that worked in the repository alone.
    fn import(&self, session: &str, parent: Option<&str>) {
        let mut transcript = Transcript::new("my-agent", session).cwd(&self.repo.dir);
        if let Some(parent) = parent {
            transcript = transcript.header("parent", parent);
        }
        let file = transcript.prompt("x").save(&self.sandbox.path("t.jsonl"));
        self.repo.register(&["import", &file]).ok();
    }

    /// The text that a run would write now.
    #[track_caller]
    fn dry_body(&self) -> String {
        let json = self.json(&["7", "--dry-run"]);
        json.at("body").text().to_string()
    }

    fn write_method(&self) -> &'static str {
        match self.way.0 {
            Product::GitHub => "PATCH",
            Product::GitLab => "PUT",
        }
    }

    fn add(&self, session: &str) {
        let [one, ..] = commits();
        self.repo
            .store()
            .add_records(&[link_record(&one, session, AT, AGENT)]);
    }
}

fn clone_in(sandbox: &Sandbox, name: &str, product: Product) -> Repo {
    let repo = sandbox.repo(name);
    let url = format!("https://{}/group/project.git", product.host());
    repo.git(&["remote", "add", "origin", &url]);
    repo.register(&["init"]).ok();
    repo
}

fn did(action: &str, deleted: u64) -> (String, u64) {
    (action.to_string(), deleted)
}

// REQ-FORGE-001, REQ-FORGE-002: one comment, whatever is run how often, and that of another account stays.
#[test]
fn one_comment_is_kept() {
    for way in WAYS {
        let one = Request::new(way);
        let foreign = one.forge.post(SOMEBODY, false, FIRST_LINE);
        // A person of the same account, and what the forge wrote in its name.
        let own_words = one.forge.post(ACCOUNT, false, "looks good");
        // GitHub has no such comments.
        let is_system = way.0 == Product::GitLab;
        let body = if is_system { FIRST_LINE } else { "words" };
        one.forge.post(ACCOUNT, is_system, body);
        let before = one.forge.notes();

        assert_eq!(one.action(), did("created", 0), "{way:?}");
        assert_eq!(one.forge.take_writes(), ["POST"]);
        let notes = one.forge.notes();
        assert_eq!(notes[..3], before[..]);
        assert_eq!((notes.len(), notes[3].author), (4, ACCOUNT));
        assert!(notes[3].body.starts_with(FIRST_LINE), "{}", notes[3].body);

        assert_eq!(one.action(), did("unchanged", 0));
        assert_eq!(one.forge.take_writes(), [""; 0]);
        assert_eq!(one.forge.notes(), notes);

        one.add(CODEX);
        assert_eq!(one.action(), did("replaced", 0));
        let id = notes[3].id;
        assert_eq!(
            one.forge.take_writes(),
            [format!("{} {id}", one.write_method())]
        );
        let after = one.forge.notes();
        assert_eq!(after[..3], before[..]);
        assert_eq!((after.len(), after[3].id), (4, id));
        assert!(after[3].body.contains(&digits(CODEX)));
        assert!(foreign < own_words);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: the whole text, which has nothing of a message, a prompt, a title or a path.
#[test]
fn the_comment_lists_every_commit() {
    for way in WAYS {
        let one = Request::new(way);
        let transcript = Transcript::new("my-agent", "run_1")
            .header("model", "some-model-5")
            .cwd(&one.repo.dir.join(MARKER))
            .prompt(&format!("{MARKER} is the title"))
            .response(MARKER);
        let file = transcript.save(&one.sandbox.path("t.jsonl"));
        one.repo.register(&["import", &file]).ok();
        let json = one.json(&["7"]);
        let stored = one.forge.notes().remove(0).body;
        assert_eq!(json.at("body").text(), stored);
        let (request, forge) = match way.0 {
            Product::GitHub => ("pull request", "github"),
            Product::GitLab => ("merge request", "gitlab"),
        };
        let second = stored.lines().nth(1).unwrap();
        let hashed = commits().map(|id| format!("{id}\n")).concat();
        let digest = &e2e::sha256::hex(hashed.as_bytes())[..16];
        assert_eq!(
            second,
            format!("<!-- format=1 commits={digest} records=2 -->")
        );
        let (run, named) = (digits(RUN_1), digits(NAMED));
        let expected = format!(
            "{FIRST_LINE}
{second}

**AI agent sessions of the commits in this {request}**

- `111111111111`: `git register show 111111111111`
  - `my-agent`, `some-model-5`, session `{run}`, agent link of 2025-12-22 21:46:40 UTC: `git register transcript {run}`
- `222222222222`: `git register show 222222222222`
  - `gemini-cli`, session `{named}`, named in the message, not recorded
- `333333333333`: no session recorded

gitregister replaces this comment when it runs again. Changes made to it by hand are lost."
        );
        assert_eq!(stored, expected);
        assert_eq!(
            json.keys(),
            [
                "forge", "project", "request", "isDryRun", "action", "body", "records", "deleted"
            ]
        );
        assert_eq!(json.at("forge").text(), forge);
        assert_eq!(json.at("project").text(), "group/project");
        assert_eq!(
            (json.at("request").number(), json.at("records").number()),
            (7, 2)
        );

        // Of a private session only its digits are in a new text. The one that is there was made from more records than
        // count now, so it stays (ARCHITECTURE section 5.11).
        one.repo.register(&["private", RUN_1]).ok();
        one.run(&["7"])
            .ok()
            .says("was made from 2 records, and this clone has 0. This clone holds back 1 session of these commits, and its records do not count.")
            .says("The comment may still show it as it was before:")
            .says("delete the comment on")
            // Nobody else has the records.
            .hides("fetch");
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        assert_eq!(json.at("found.records").number(), 2);
        let kept = one.forge.notes().remove(0);
        assert_eq!(kept.body, stored);
        let body = json.at("body").text();
        let line = format!("\n  - session `{run}`\n");
        assert!(body.contains(&line), "{body}");
        for word in ["my-agent", "some-model", "transcript", "2025"] {
            assert!(!body.contains(word), "{word}: {body}");
        }

        // The way out that the sentence names.
        one.forge.delete(kept.id);
        assert_eq!(one.action(), did("created", 0));
        assert_eq!(one.forge.notes().remove(0).body, body);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a child of a private session is private too, also when its parent is on no commit.
#[test]
fn what_a_private_session_started_is_private() {
    let one = Request::new(WAYS[0]);
    one.import("above", None);
    one.import("run_1", Some("above"));
    assert!(
        one.json(&["7", "--dry-run"])
            .at("body")
            .text()
            .contains("my-agent")
    );
    one.repo.register(&["private", "my-agent:above"]).ok();
    let json = one.json(&["7", "--dry-run"]);
    let body = json.at("body").text();
    assert!(!body.contains("my-agent"), "{body}");
    assert!(body.contains(&digits(RUN_1)));
}

// REQ-FORGE-001, REQ-PRIV-004: the user set something for the session, and what it was cannot be read. It can have been
// `private`.
#[test]
fn a_session_whose_state_cannot_be_read_shows_its_digits() {
    let one = Request::new(WAYS[2]);
    one.import("run_1", None);
    one.repo.register(&["allow", RUN_1]).ok();
    assert!(one.dry_body().contains("`my-agent`"));
    let states = one.repo.register_dir().join("state/sharing");
    let path = states.join(session_id(RUN_1));
    let allowed = fs::read(&path).unwrap();
    let is_held = |why: &str| {
        let body = one.dry_body();
        let line = format!("\n  - session `{}`\n", digits(RUN_1));
        assert!(body.contains(&line), "{why}: {body}");
        assert!(!body.contains("my-agent"), "{why}: {body}");
    };
    // More than is read of such a file, whatever the rights of the user are.
    fs::write(&path, [&allowed[..], &[b' '; 1024 * 1024]].concat()).unwrap();
    is_held("too large");
    fs::write(&path, allowed).unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o000)).unwrap();
    // The administrator of a machine can open it still.
    if fs::read(&path).is_err() {
        is_held("not to be opened");
    }
}

// REQ-FORGE-001, REQ-PRIV-004, DECISIONS D81 point 1: also when more sessions stand between them than a family has.
#[test]
fn a_private_session_far_above_makes_the_session_private() {
    let one = Request::new(WAYS[2]);
    for step in (1..=18).rev() {
        let parent = format!("above_{}", step + 1);
        let parent = (step < 18).then_some(parent.as_str());
        one.import(&format!("above_{step}"), parent);
    }
    one.import("run_1", Some("above_1"));
    assert!(one.dry_body().contains("`my-agent`"));
    one.repo.register(&["private", "my-agent:above_18"]).ok();
    let body = one.dry_body();
    assert!(!body.contains("my-agent"), "{body}");
    let line = format!("\n  - session `{}`\n", digits(RUN_1));
    assert!(body.contains(&line), "{body}");
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D81 point 1: a session of mixed scope is held back until `allow`, and
// so is what it started.
#[test]
fn a_session_of_mixed_scope_shows_its_digits_until_it_is_allowed() {
    for way in OWN {
        let one = Request::new(way);
        let [first, ..] = commits();
        let mixed = Transcript::new("my-agent", "elsewhere")
            .header("model", "mixed-model")
            .cwd(std::path::Path::new("/usr/share"))
            .prompt("x");
        let file = mixed.save(&one.sandbox.path("m.jsonl"));
        one.repo
            .register(&["import", &file])
            .ok()
            .says("mixed scope");
        one.import("child", Some("elsewhere"));
        let child = "my-agent:child";
        for session in [mixed.key().as_str(), child] {
            let link = link_record(&first, session, AT + 60, AGENT);
            one.repo.store().add_records(&[link]);
        }
        let held = |body: &str| {
            let sessions = [mixed.key(), child.to_string()];
            sessions.map(|key| body.contains(&format!("\n  - session `{}`\n", digits(&key))))
        };
        let json = one.json(&["7", "--dry-run"]);
        let body = json.at("body").text();
        assert_eq!(held(body), [true, true], "{body}");
        assert!(
            !body.contains("mixed-model") && !body.contains("21:47:40"),
            "{body}"
        );
        // Their links and entries are records that no other clone can have.
        assert_eq!(json.at("records").number(), 1);
        one.repo.register(&["allow", &mixed.key()]).ok();
        let json = one.json(&["7", "--dry-run"]);
        let body = json.at("body").text();
        assert_eq!(held(body), [false, false], "{body}");
        assert!(body.contains("`mixed-model`"), "{body}");
        assert_eq!(json.at("records").number(), 5);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 2: a clone with sessions of its own that it holds back does not silence a
// clone that has more to say, and is told of them when it leaves a comment.
#[test]
fn sessions_that_are_held_back_do_not_stand_in_the_way() {
    for way in OWN {
        let one = Request::new(way);
        let [first, second, _] = commits();
        for session in ["mine_1", "mine_2"] {
            one.import(session, None);
            let key = format!("my-agent:{session}");
            let link = link_record(&first, &key, AT, AGENT);
            one.repo.store().add_records(&[link]);
            one.repo.register(&["private", &key]).ok();
        }
        assert_eq!(one.json(&["7"]).at("records").number(), 1);
        let other = clone_in(&one.sandbox, "other", way.0);
        other.store().add_records(&[
            link_record(&first, RUN_1, AT, AGENT),
            link_record(&second, CODEX, AT, AGENT),
        ]);
        let run = one.run_in(&other, &["7", "--json"], &[]);
        assert_eq!(run.ok().json().at("action").text(), "replaced");
        let run = one.run(&["7"]);
        run.ok()
            .says("was made from 2 records, and this clone has 1.")
            .says("This clone holds back 2 sessions of these commits, and their records do not count.")
            .says("The comment may still show them as they were before:")
            .hides("fetch");
        // One that holds nothing back says nothing of it.
        one.add("codex:x");
        one.add("codex:y");
        one.run(&["7"]).ok();
        let run = one.run_in(&other, &["7"], &[]);
        run.ok()
            .says("and this clone has 2. Run '")
            .says(" fetch origin'")
            .hides("holds back")
            .hides("delete the comment");
    }
}

// REQ-FORGE-001, REQ-FORGE-002: two runs at once, each of which has listed before the other has written.
// model: Comment.OneCommentInTheEnd
#[test]
fn two_runs_at_once_leave_one_comment() {
    for way in WAYS {
        let one = Request::new(way);
        one.forge.hold_new_comments(2);
        let path = one.forge.path();
        let start = || {
            let args = ["forge", "comment", "7", "--json"];
            let mut command = one.repo.env.register_command(&one.repo.dir, &args);
            command.env("PATH", text(&path));
            if let Some(name) = way.1 {
                command.env(name, &one.token);
            }
            Started::new(command, b"")
        };
        let runs = [start(), start()].map(Started::wait);
        let creates = one.forge.take_writes();
        let creates = creates.iter().filter(|write| *write == "POST").count();
        assert_eq!(creates, 2, "both have listed before");
        let actions = runs.map(|run| run.ok().json().at("action").text().to_string());
        let notes = one.forge.notes();
        assert_eq!(notes.len(), 1, "{way:?}: {actions:?}");
        assert!(actions.contains(&"created".to_string()), "{actions:?}");
        assert_eq!(one.action(), did("unchanged", 0));
    }
}

// REQ-FORGE-001, REQ-FORGE-002: the older of two is kept.
// model: Comment.OneCommentInTheEnd
#[test]
fn a_second_comment_is_deleted() {
    for way in WAYS {
        let one = Request::new(way);
        assert_eq!(one.action(), did("created", 0));
        let kept = one.forge.notes().remove(0);
        let second = one.forge.post(ACCOUNT, false, &kept.body);
        one.forge.take_writes();
        let dry = one.json(&["7", "--dry-run"]);
        assert_eq!(dry.at("deleted").number(), 1);
        assert_eq!(one.forge.take_writes(), [""; 0]);
        assert_eq!(one.action(), did("unchanged", 1));
        assert_eq!(one.forge.take_writes(), [format!("DELETE {second}")]);
        assert_eq!(one.forge.notes(), [kept]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a clone that has not fetched takes nothing back, also not a withdrawal.
// model: Comment.ANewerTextIsLeft
#[test]
fn a_clone_with_fewer_records_leaves_the_comment() {
    for way in OWN {
        let one = Request::new(way);
        let other = clone_in(&one.sandbox, "other", way.0);
        let [first, ..] = commits();
        other
            .store()
            .add_records(&[link_record(&first, RUN_1, AT, AGENT)]);
        one.repo
            .store()
            .add_records(&[void_record(&first, RUN_1, AT + 5), tombstone(CODEX, None)]);
        assert_eq!(one.action(), did("created", 0));
        let there = one.forge.notes();
        assert!(!there[0].body.contains(&digits(RUN_1)));
        one.forge.take_writes();
        let run = one.run_in(&other, &["7"], &[]);
        run.ok()
            .says("was made from 2 records, and this clone has 1.")
            .says(" fetch origin'");
        let json = one.run_in(&other, &["7", "--json"], &[]).ok().json();
        assert_eq!(json.at("action").text(), "left");
        let numbers = ["records", "found.records", "found.id", "found.format"];
        let numbers = numbers.map(|name| json.at(name).number());
        assert_eq!(numbers, [1, 2, there[0].id, 1]);
        assert_eq!(one.forge.take_writes(), [""; 0]);
        assert_eq!(one.forge.notes(), there);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: what a newer version wrote is not for this one.
// model: Comment.ANewerTextIsLeft
#[test]
fn a_comment_of_a_newer_format_is_left() {
    for way in OWN {
        let one = Request::new(way);
        let body = format!("{FIRST_LINE}\n<!-- format=2 more -->\nwords");
        let id = one.forge.post(ACCOUNT, false, &body);
        one.run(&["7"]).ok().says("Update gitregister");
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        assert_eq!(json.at("found").keys(), ["id", "format"]);
        assert_eq!(json.at("found.id").number(), id);
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: the only comment of the second page moves to the first when one there is deleted.
// model: Comment.ACommentIsThere
#[test]
fn a_comment_that_moves_to_another_page_is_found() {
    for way in WAYS {
        let one = Request::new(way);
        assert_eq!(one.action(), did("created", 0));
        let own = one.forge.notes().remove(0);
        // The same comment, now the first of the second page.
        let one = Request::new(way);
        let first = one.forge.post(SOMEBODY, false, "words");
        for _ in 1..100 {
            one.forge.post(SOMEBODY, false, "words");
        }
        let id = one.forge.post(ACCOUNT, false, &own.body);
        one.forge.delete_after_page(2, first);
        let json = one.json(&["7"]);
        assert_eq!(one.forge.notes().len(), 100, "it was deleted");
        assert_eq!(json.at("action").text(), "unchanged");
        assert_eq!(json.at("found.id").number(), id);
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: whose the token is has to be known before anything is written.
#[test]
fn without_an_account_nothing_is_written() {
    let refused = r#"{"message":"Resource not accessible by integration"}"#;
    for way in WAYS {
        let one = Request::new(way);
        one.forge.answer("user", 403, refused);
        let run = one.run(&["7"]);
        run.refused(2)
            .says("does not say whose the login or token is")
            .says("'user'")
            .says("nothing was written");
        assert_eq!(one.forge.take_writes(), [""; 0]);
        assert_eq!(one.forge.notes(), []);
        // On GitHub the other API says it.
        let viewer = format!(r#"{{"data":{{"viewer":{{"databaseId":{ACCOUNT}}}}}}}"#);
        one.forge.answer("graphql", 200, viewer);
        let run = one.run(&["7"]);
        match way.0 {
            Product::GitHub => {
                run.ok();
                assert_eq!(one.action(), did("unchanged", 0));
            }
            Product::GitLab => {
                run.refused(2);
            }
        }
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a write that is refused, that nobody answers, or that a program calls done with the words of a
// refusal ends the run, and none is sent twice.
#[test]
fn a_write_that_was_not_done_is_not_sent_again() {
    for way in WAYS {
        for writes in [Writes::Refused(403), Writes::RefusedInWords, Writes::Lost] {
            let one = Request::new(way);
            // A new comment, then another text, then a further comment.
            for step in 0..3 {
                one.forge.take_writes_as(Some(writes));
                let before = one.forge.notes();
                let run = one.run(&["7"]);
                run.refused(2).says("run the command again");
                if let Writes::Refused(status) = writes {
                    run.says(&status.to_string());
                }
                let sent = one.forge.take_writes();
                assert_eq!(sent.len(), 1, "{way:?} {writes:?} {step}: {sent:?}");
                if !matches!(writes, Writes::Lost) {
                    assert_eq!(one.forge.notes(), before);
                }
                // The next one puts right what is there.
                one.forge.take_writes_as(None);
                one.run(&["7"]).ok();
                let notes = one.forge.notes();
                assert_eq!(notes.len(), 1, "{way:?} {writes:?} {step}");
                one.forge.take_writes();
                match step {
                    0 => one.add(CODEX),
                    _ => {
                        one.forge.post(ACCOUNT, false, &notes[0].body);
                    }
                }
            }
        }
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a forge can give other line ends back than it was given.
// model: Comment.UnchangedSendsNothing
#[test]
fn a_text_with_other_line_ends_is_the_same() {
    for way in WAYS {
        let one = Request::new(way);
        assert_eq!(one.action(), did("created", 0));
        one.forge.take_writes();
        one.forge.answer_with_carriage_returns();
        assert_eq!(one.action(), did("unchanged", 0));
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}

/// The environment of the pipeline of a request, which has this number and is in this project.
fn pipeline(product: Product, project: &str, number: u64) -> Vec<(&'static str, String)> {
    match product {
        Product::GitHub => vec![
            ("GITHUB_SERVER_URL", "https://github.com".to_string()),
            ("GITHUB_REPOSITORY", project.to_string()),
            ("GITHUB_REF", format!("refs/pull/{number}/merge")),
        ],
        Product::GitLab => vec![
            ("CI_SERVER_HOST", "gitlab.com".to_string()),
            ("CI_MERGE_REQUEST_PROJECT_PATH", project.to_string()),
            ("CI_MERGE_REQUEST_IID", number.to_string()),
        ],
    }
}

// REQ-FORGE-001, REQ-FORGE-002: the number of the argument, else that of the pipeline.
#[test]
fn the_number_comes_from_the_argument_or_the_pipeline() {
    for way in OWN {
        let one = Request::new(way);
        let run = |args: &[&str], more: &[(&'static str, String)]| {
            let more = more.iter().map(|(name, value)| (*name, value.as_str()));
            one.run_in(&one.repo, args, &Vec::from_iter(more))
        };
        // A project has no case.
        for project in ["group/project", "Group/Project"] {
            let run = run(&["--json"], &pipeline(way.0, project, 7));
            assert_eq!(run.ok().json().at("request").number(), 7);
        }
        // The argument comes first, whatever the pipeline is for.
        for project in ["group/project", "other/one"] {
            let run = run(&["7", "--json"], &pipeline(way.0, project, 8));
            assert_eq!(run.ok().json().at("request").number(), 7);
        }
        one.forge.take_writes();
        one.forge.take_questions();
        let mut without = pipeline(way.0, "group/project", 7);
        without.pop();
        let other = match way.0 {
            Product::GitHub => Product::GitLab,
            Product::GitLab => Product::GitHub,
        };
        for (args, more, says) in [
            (&[][..], vec![], "Give the number"),
            (&[], without, "Give the number"),
            // The number of the other forge is not one of this.
            (&[], pipeline(other, "group/project", 7), "Give the number"),
            (&["0"], vec![], "'0' is not the number"),
            (&["main..x"], vec![], "'main..x' is not the number"),
        ] {
            run(args, &more).refused(2).says(says);
        }
        assert_eq!(one.forge.take_questions(), [""; 0]);
        // The forge has no such request.
        one.run(&["9"]).refused(2).says(" 9 of group/project");
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 3: in another project the number of the pipeline names another request,
// whose people would be notified.
#[test]
fn the_number_of_a_pipeline_is_for_its_own_project() {
    for way in OWN {
        let one = Request::new(way);
        let url = format!("https://{}/x/y.git", way.0.host());
        one.repo.git(&["remote", "add", "other", &url]);
        let mut cases = vec![(
            vec!["--remote", "other"],
            pipeline(way.0, "group/project", 7),
        )];
        // The pipeline of a fork, whose request is in the project that it came from.
        let mut fork = pipeline(way.0, "above/project", 7);
        if way.0 == Product::GitLab {
            fork.push(("CI_PROJECT_PATH", "group/project".to_string()));
        }
        cases.push((vec![], fork));
        // The same path on another server.
        let mut elsewhere = pipeline(way.0, "group/project", 7);
        elsewhere[0].1 = match way.0 {
            Product::GitHub => "https://git.example.com".to_string(),
            Product::GitLab => "git.example.com".to_string(),
        };
        cases.push((vec![], elsewhere));
        // It does not say which project it is.
        let mut silent = pipeline(way.0, "group/project", 7);
        silent.remove(1);
        cases.push((vec![], silent));
        for (args, more) in cases {
            let more = more.iter().map(|(name, value)| (*name, value.as_str()));
            let run = one.run_in(&one.repo, &args, &Vec::from_iter(more));
            run.refused(2)
                .says("of another project")
                .says("Give the number")
                .hides("above/project");
            assert_eq!(one.forge.take_questions(), [""; 0], "{args:?}");
        }
        // With the number it is the one of the remote.
        let more = pipeline(way.0, "x/y", 7);
        let more = more.iter().map(|(name, value)| (*name, value.as_str()));
        let more = Vec::from_iter(more);
        let run = one.run_in(&one.repo, &["--remote", "other"], &more);
        run.refused(2).says(" 7 of x/y");
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a forge can say that there is no such comment where a right is missing. Then the comment is
// still listed, and nobody took it away.
#[test]
fn a_comment_that_the_forge_does_not_let_go_of_is_said() {
    for way in WAYS {
        let one = Request::new(way);
        assert_eq!(one.action(), did("created", 0));
        let kept = one.forge.notes().remove(0);
        one.forge.take_writes_as(Some(Writes::Refused(404)));
        one.add(CODEX);
        one.forge.take_writes();
        let run = one.run(&["7"]);
        run.refused(2)
            .says("there is no such comment, and still lists it")
            .says("without the right")
            .hides("somebody else");
        let replace = format!("{} {}", one.write_method(), kept.id);
        assert_eq!(one.forge.take_writes(), vec![replace; 5]);
        // The same for one that is to be deleted.
        one.forge.take_writes_as(None);
        one.run(&["7"]).ok().hides("no such comment");
        let kept = one.forge.notes().remove(0);
        one.forge.post(ACCOUNT, false, &kept.body);
        one.forge.take_writes_as(Some(Writes::Refused(404)));
        let run = one.run(&["7"]);
        run.ok()
            .says("1 further comment of its own was not deleted")
            .says("no such comment")
            .hides("It deleted");
        assert_eq!(one.action(), did("unchanged", 0));
        assert_eq!(one.forge.notes().len(), 2);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: a comment that somebody deletes at once is not there, and the words do not say that it is.
#[test]
fn a_comment_that_goes_at_once_is_not_said_to_be_there() {
    for way in WAYS {
        let one = Request::new(way);
        // The comments were listed once when the first one is made.
        one.forge.delete_after_page(1, 10_001);
        let run = one.run(&["7"]);
        run.ok()
            .says("Created the comment")
            .says("does not list it");
        assert_eq!(one.forge.take_writes(), ["POST"]);
        assert_eq!(one.forge.notes(), []);
        // The next one gets another ID and stays.
        one.run(&["7"])
            .ok()
            .says("Created the comment")
            .hides("does not list it");
        assert_eq!(one.forge.notes().len(), 1);
    }
}

// REQ-FORGE-001, REQ-FORGE-002: `--dry-run` says what would be there and sends no write.
#[test]
fn a_dry_run_writes_nothing() {
    for way in WAYS {
        let one = Request::new(way);
        let run = one.run(&["7", "--dry-run"]);
        run.ok()
            .says(FIRST_LINE)
            .says("- `333333333333`: no session recorded")
            .says(" 7 of ")
            .says("Nothing was written.");
        let json = one.json(&["7", "--dry-run"]);
        assert_eq!(json.at("action").text(), "created");
        assert!(matches!(json.at("isDryRun"), Json::Bool(true)));
        assert_eq!(one.forge.take_writes(), [""; 0]);
        assert_eq!(one.forge.notes(), []);
        assert_eq!(one.action(), did("created", 0));
        assert_eq!(one.forge.notes()[0].body, json.at("body").text());
        one.add(CODEX);
        one.forge.take_writes();
        let json = one.json(&["7", "--dry-run"]);
        assert_eq!(json.at("action").text(), "replaced");
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}
