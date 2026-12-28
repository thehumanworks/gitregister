//! `forge comment`: REQ-FORGE-001 and REQ-FORGE-002 (ARCHITECTURE §5.11, FORMATS §8, DECISIONS D69). Stand-ins answer for the
//! forges, and no token here is one.

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;

use e2e::fake::letters;
use e2e::forge::{self, Forge, Product};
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

    /// The first digits of the one snapshot of a session.
    fn capture(&self, session: &str) -> String {
        let id = session_id(session);
        let of_session = format!("refs/register/sessions/{}/{id}", &id[..2]);
        let args = ["ls-tree", "--name-only", &of_session, "snapshots/"];
        let printed = self.repo.store().git(&args);
        let (_, id) = printed.trim().rsplit_once('/').unwrap();
        assert_eq!(id.len(), 64, "{printed}");
        id[..12].to_string()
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

/// From now on the store has a copy of the ledger of a remote, which has all that the ledger has.
fn is_shared(repo: &Repo) {
    let (copy, own) = (
        "refs/register/remotes/origin/ledger",
        "refs/register/ledger",
    );
    repo.store().git(&["update-ref", copy, own]);
}

fn clone_in(sandbox: &Sandbox, name: &str, product: Product) -> Repo {
    let repo = sandbox.repo(name);
    let url = format!("https://{}/group/project.git", product.host());
    repo.git(&["remote", "add", "origin", &url]);
    repo.register(&["init"]).ok();
    repo
}

/// What a request is called on a forge.
fn kind(product: Product) -> &'static str {
    match product {
        Product::GitHub => "pull request",
        Product::GitLab => "merge request",
    }
}

fn name(product: Product) -> &'static str {
    match product {
        Product::GitHub => "GitHub",
        Product::GitLab => "GitLab",
    }
}

/// The comments that show a link or a capture of a session that the clone holds back.
fn showing_held(json: &Json) -> Vec<u64> {
    let ids = json.at("showingHeld").items().iter();
    ids.map(|id| id.number()).collect()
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
            format!(
                "<!-- format=1 commits={digest} records=2 text={} -->",
                &e2e::sha256::hex(stored.splitn(3, '\n').nth(2).unwrap().as_bytes())[..16]
            )
        );
        let (run, named) = (digits(RUN_1), digits(NAMED));
        let capture = one.capture(RUN_1);
        let expected = format!(
            "{FIRST_LINE}
{second}

**AI agent sessions of the commits in this {request}**

- `111111111111`: `git register show 111111111111`
  - `my-agent`, `some-model-5`, session `{run}`, capture `{capture}`, agent link of 2025-12-22 21:46:40 UTC: `git register transcript {run}`
- `222222222222`: `git register show 222222222222`
  - `gemini-cli`, session `{named}`, named in the message, not recorded
- `333333333333`: no session recorded

gitregister replaces this comment when it runs again. Changes made to it by hand are lost."
        );
        assert_eq!(stored, expected);
        assert_eq!(
            json.keys(),
            [
                "forge",
                "project",
                "request",
                "isDryRun",
                "action",
                "body",
                "records",
                "deleted",
                "createdId",
                "showingHeld"
            ]
        );
        assert_eq!(
            json.at("createdId").number(),
            one.forge.notes().remove(0).id
        );
        assert_eq!(json.at("forge").text(), forge);
        assert_eq!(json.at("project").text(), "group/project");
        assert_eq!(
            (json.at("request").number(), json.at("records").number()),
            (7, 2)
        );

        // Of a private session only its digits are in the text. No remote has its link, so this clone put it there, and takes it
        // off although that text was made from more records (ARCHITECTURE section 5.11, DECISIONS D91 point 5).
        one.repo.register(&["private", RUN_1]).ok();
        let kept = one.forge.notes().remove(0);
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "replaced");
        assert!(!json.keys().contains(&"createdId"));
        assert_eq!(json.at("found.records").number(), 2);
        assert_eq!(json.at("records").number(), 0);
        let body = json.at("body").text();
        let line = format!("\n  - session `{run}`\n");
        assert!(body.contains(&line), "{body}");
        for word in ["my-agent", "some-model", "transcript", "2025", &capture] {
            assert!(!body.contains(word), "{word}: {body}");
        }

        let now = one.forge.notes();
        assert_eq!((now.len(), now[0].id), (1, kept.id));
        assert_eq!(now[0].body, body);
        assert_eq!(one.action(), did("unchanged", 0));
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
// clone that has more to say.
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
            // It can be that this clone wrote it from its own sessions.
            .says(&format!(
                "was made from 2 records, and this clone has 1. It can be this clone's own text, from before it held back a session of these commits. Delete comment {} on {} 7 and run this command again.\n",
                one.forge.notes()[0].id,
                kind(way.0)
            ))
            .hides("fetch")
            // The comment shows nothing of these.
            .hides("holds back");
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
            .says("was made from 2 records, and this clone has 1. Run '")
            .says(" fetch origin' to get the others, and then this command again.\n");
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
        // It could show anything, so that is said, and nothing is claimed.
        one.run(&["7"]).ok().says(&format!(
            "{} 7 of {} {}/group/project was left as it is: a newer gitregister wrote it. Update gitregister to replace it. This version cannot read it, so it cannot say whether it shows a link or a capture of a session that this clone holds back.\n",
            kind(way.0),
            name(way.0),
            way.0.host()
        ));
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        assert_eq!(showing_held(&json), [0; 0]);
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
            ("CI_SERVER_PORT", "443".to_string()),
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
        // Two servers of one host, told by the port. The remote is on the usual one.
        if way.0 == Product::GitLab {
            let mut port = pipeline(way.0, "group/project", 7);
            port[1].1 = "8443".to_string();
            cases.push((vec![], port));
        }
        // It does not say which project it is.
        let mut silent = pipeline(way.0, "group/project", 7);
        silent.retain(|(name, _)| {
            !["GITHUB_REPOSITORY", "CI_MERGE_REQUEST_PROJECT_PATH"].contains(name)
        });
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
        let without = "The same command without --dry-run writes.";
        one.run(&["7", "--dry-run"]).ok().says(without);
        // Where nothing is to be written, nothing says that the command would write.
        one.run(&["7"]).ok();
        let run = one.run(&["7", "--dry-run"]);
        run.ok().says("has this text already.").hides(without);
        // Only a second comment is to go.
        one.forge.post(ACCOUNT, false, FIRST_LINE);
        one.forge.take_writes();
        let run = one.run(&["7", "--dry-run"]);
        run.ok()
            .says("It would delete 1 further comment of its own there.")
            .says(without);
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 4: a forge leaves out of a page what the login may not read, and names the next
// page. The commits of the request come in pages too.
#[test]
fn a_page_that_is_not_full_is_not_the_last() {
    for way in WAYS {
        let one = Request::new(way);
        for _ in 0..2 {
            one.forge.post_hidden();
        }
        for _ in 0..98 {
            one.forge.post(SOMEBODY, false, "words");
        }
        one.forge
            .leave_the_first_page_empty(&way.0.commits_of(7, "1"));
        assert_eq!(one.action(), did("created", 0), "{way:?}");
        assert_eq!(one.forge.take_writes(), ["POST"]);
        let own = one.forge.notes().pop().unwrap();
        for commit in commits() {
            assert!(own.body.contains(&commit[..12]), "{way:?}: {}", own.body);
        }
        // It is the first of the second page, and the first has 98.
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "unchanged", "{way:?}");
        assert_eq!(json.at("found.id").number(), own.id);
        one.add(CODEX);
        assert_eq!(one.action(), did("replaced", 0));
        let replaced = format!("{} {}", one.write_method(), own.id);
        assert_eq!(one.forge.take_writes(), [replaced]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D81 point 4: without a word of pages a full page is not the last.
#[test]
fn a_forge_that_says_nothing_of_pages() {
    for way in WAYS {
        let one = Request::new(way);
        one.forge.say_nothing_of_pages();
        for _ in 0..100 {
            one.forge.post(SOMEBODY, false, "words");
        }
        assert_eq!(one.action(), did("created", 0), "{way:?}");
        one.forge.take_questions();
        assert_eq!(one.action(), did("unchanged", 0), "{way:?}");
        let questions = one.forge.take_questions();
        let comments = questions
            .iter()
            .filter(|one| one.contains("/comments?") || one.contains("/notes?"));
        let pages = comments.map(|one| one.split("&page=").nth(1).unwrap()[..1].to_string());
        assert_eq!(pages.collect::<String>(), "1221");
        assert_eq!(one.forge.take_writes(), ["POST"]);
    }
}

// REQ-LINEAGE-004, DECISIONS D81 point 4: the lists of `forge sync` end by the same rule: the requests of a commit, and the commits
// of a request.
#[test]
fn sync_reads_on_after_a_page_that_is_not_full() {
    for way in WAYS {
        let one = Request::new(way);
        // As a push after the squash leaves it: the commit of the request is not in this clone.
        let (parent, original) = (one.repo.head(), "4".repeat(40));
        one.repo.write("b.txt", "b\n");
        let squash = one.repo.commit("Squash of it");
        let link = link_record(&original, CODEX, AT, AGENT);
        one.repo.store().add_records(&[link]);
        let request = forge::Request {
            number: 9,
            is_merged: true,
            made: squash.clone(),
            is_squash: true,
            head: original.clone(),
            commits: 1,
        };
        one.forge.requests_of(&parent, &[]);
        one.forge.requests_of(&squash, &[&request]);
        one.forge.commits_of(&request, &[&original]);
        let lists = [way.0.requests_of(&squash), way.0.commits_of(9, "1")];
        for list in &lists {
            one.forge.leave_the_first_page_empty(list);
        }
        let path = one.forge.path();
        let mut variables = vec![("PATH", text(&path))];
        variables.extend(way.1.map(|name| (name, one.token.as_str())));
        let args = ["forge", "sync", "HEAD", "--json"];
        let run = one.repo.env.register_with(&one.repo.dir, &args, &variables);
        let json = run.ok().json();
        let commits = json.at("commits").items();
        assert_eq!(commits.len(), 1, "{way:?}: {}", json.canonical());
        assert_eq!(commits[0].at("id").text(), squash);
        let written = commits[0].at("written").items();
        assert_eq!(written[0].at("origin").text(), original);
        let questions = one.forge.take_questions();
        for list in lists {
            let second = list.replace("&page=1", "&page=2");
            assert!(questions.contains(&second), "{second}: {questions:?}");
        }
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 points 3 to 5: another clone has the link by way of the remote, so it can
// show it at any time. The run leaves the comment and says how it goes.
#[test]
fn a_private_session_that_was_shared_stays_on_the_page() {
    for way in OWN {
        let one = Request::new(way);
        is_shared(&one.repo);
        assert_eq!(one.action(), did("created", 0));
        let there = one.forge.notes();
        one.forge.take_writes();
        one.repo.register(&["private", RUN_1]).ok();
        let run = one.run(&["7"]);
        run.ok()
            .hides("fetch")
            // What it shows is to go in the same way, so that is said once.
            .says(&format!(
                "was made from 1 record, and this clone has 1. It can be this clone's own text, from before it held back a session of these commits. It shows a link or a capture of a session that this clone holds back, which this clone cannot take off: a remote has it, or another clone wrote the text from a record that this clone does not have. Delete comment {} on {} 7 and run this command again to take it off; others can show it again.",
                there[0].id,
                kind(way.0)
            ));
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        let numbers = ["records", "found.records", "found.id"];
        let numbers = numbers.map(|name| json.at(name).number());
        assert_eq!(numbers, [1, 1, there[0].id]);
        assert_eq!(showing_held(&json), [there[0].id]);
        assert_eq!(one.forge.take_writes(), [""; 0]);
        assert_eq!(one.forge.notes(), there);

        // The way out that the sentence names.
        one.forge.delete(there[0].id);
        assert_eq!(one.action(), did("created", 0));
        let body = one.forge.notes().remove(0).body;
        assert!(!body.contains("my-agent"), "{body}");
        assert!(body.contains(&format!("\n  - session `{}`\n", digits(RUN_1))));
        // A clone that holds nothing back has as many records, and leaves it.
        let other = clone_in(&one.sandbox, "other", way.0);
        let [first, ..] = commits();
        let link = link_record(&first, RUN_1, AT, AGENT);
        other.store().add_records(&[link]);
        let run = one.run_in(&other, &["7"], &[]);
        run.ok()
            .says("was made from 1 record, and this clone has 1. That need not mean")
            .hides("holds back");
        assert_eq!(one.forge.notes().remove(0).body, body);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5: the second comment has the link, and goes whatever its number is.
#[test]
fn a_second_comment_with_a_link_of_this_clone_alone_is_deleted() {
    let one = Request::new(WAYS[2]);
    let old = one.dry_body();
    one.repo.register(&["private", RUN_1]).ok();
    assert_eq!(one.action(), did("created", 0));
    let kept = one.forge.notes().remove(0);
    let second = one.forge.post(ACCOUNT, false, &old);
    one.forge.take_writes();
    assert_eq!(one.action(), did("unchanged", 1));
    assert_eq!(one.forge.take_writes(), [format!("DELETE {second}")]);
    assert_eq!(one.forge.notes(), [kept]);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3: the remote has the entry of a private session for the sake of an older commit,
// and the link to a commit of this request is only here. No other clone can count that entry for this request.
#[test]
fn an_entry_that_a_remote_has_for_another_commit_does_not_count() {
    for is_link_shared in [false, true] {
        let one = Request::new(WAYS[2]);
        let [first, second, _] = commits();
        let (older, mine) = ("9".repeat(40), "my-agent:mine");
        one.import("mine", None);
        let of_older = link_record(&older, mine, AT, AGENT);
        let of_first = link_record(&first, mine, AT + 60, AGENT);
        one.repo
            .store()
            .add_records(std::slice::from_ref(&of_older));
        if !is_link_shared {
            is_shared(&one.repo);
        }
        one.repo.store().add_records(&[of_first]);
        if is_link_shared {
            is_shared(&one.repo);
        }
        one.repo.register(&["private", mine]).ok();
        // The link of the other session, and with the link of this one that and the entry.
        let expected = if is_link_shared { 3 } else { 1 };
        let json = one.json(&["7"]);
        assert_eq!(json.at("records").number(), expected);
        assert!(json.at("body").text().contains(&digits(mine)));
        if is_link_shared {
            continue;
        }
        // A clone with one record more has more to say.
        let other = clone_in(&one.sandbox, "other", WAYS[2].0);
        other.store().add_records(&[
            link_record(&first, RUN_1, AT, AGENT),
            of_older,
            link_record(&second, CODEX, AT, AGENT),
        ]);
        let run = one.run_in(&other, &["7", "--json"], &[]);
        assert_eq!(run.ok().json().at("action").text(), "replaced");
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 4: two clones with as many records, and other ones, leave each other's text.
// model: Comment.ComesToRest
#[test]
fn clones_with_as_many_records_do_not_take_turns() {
    let one = Request::new(WAYS[0]);
    let other = clone_in(&one.sandbox, "other", WAYS[0].0);
    let [first, ..] = commits();
    let link = link_record(&first, CODEX, AT, AGENT);
    other.store().add_records(&[link]);
    assert_eq!(one.action(), did("created", 0));
    let there = one.forge.notes();
    one.forge.take_writes();
    for _ in 0..2 {
        let run = one.run_in(&other, &["7"], &[]);
        run.ok()
            .says("was left as it is: it was made from 1 record, and this clone has 1. That need not mean that this clone lacks one. '")
            .says(&format!(
                " fetch origin' can bring more, and then this command replaces the text. Delete comment {} on pull request 7 and run this command again to put this clone's text there now.\n",
                there[0].id
            ));
        assert_eq!(one.action(), did("unchanged", 0));
    }
    assert_eq!(one.forge.take_writes(), [""; 0]);
    assert_eq!(one.forge.notes(), there);
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004: the comment was made while the session was held back, and the clone has no record more after
// `allow`. Nothing is missing that `fetch` could bring, so the run names the other way, and that way works.
#[test]
fn after_allow_the_comment_can_be_made_again() {
    for way in OWN {
        let one = Request::new(way);
        is_shared(&one.repo);
        one.repo.register(&["private", RUN_1]).ok();
        assert_eq!(one.action(), did("created", 0));
        let kept = one.forge.notes().remove(0);
        assert!(!kept.body.contains("my-agent"), "{}", kept.body);
        one.repo.register(&["allow", RUN_1]).ok();
        one.forge.take_writes();

        let kind = kind(way.0);
        one.run(&["7"]).ok().says("was left as it is").says(&format!(
            "Delete comment {} on {kind} 7 and run this command again to put this clone's text there now.",
            kept.id
        ));
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        assert_eq!(json.at("found.id").number(), kept.id);
        assert_eq!(
            json.at("found.records").number(),
            json.at("records").number()
        );
        assert_eq!(one.forge.take_writes(), [""; 0]);

        one.forge.delete(kept.id);
        assert_eq!(one.action(), did("created", 0));
        let body = one.forge.notes().remove(0).body;
        assert!(body.contains("my-agent"), "{body}");
        assert_eq!(one.action(), did("unchanged", 0));
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004: with as many records, the text of another clone shows a session that this one holds back
// for the sake of a commit elsewhere. The deletion is asked for once.
#[test]
fn a_deletion_is_asked_for_once() {
    let one = Request::new(WAYS[0]);
    let other = clone_in(&one.sandbox, "other", WAYS[0].0);
    let [first, ..] = commits();
    other
        .store()
        .add_records(&[link_record(&first, "codex:x", AT, AGENT)]);
    let elsewhere = link_record(&"9".repeat(40), "codex:x", AT, AGENT);
    one.repo.store().add_records(&[elsewhere]);
    one.repo.register(&["private", "codex:x"]).ok();
    one.run_in(&other, &["7"], &[]).ok();
    let run = one.run(&["7"]);
    run.ok()
        .says("and this clone has 1. That need not mean")
        .says("then this command replaces the text. It shows a link")
        .says("run this command again to take it off");
    assert_eq!(run.out().matches("Delete comment").count(), 1);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 4: a person changes the text and leaves both hidden lines, as the editor of a forge
// shows them.
#[test]
fn a_text_that_was_changed_by_hand_is_replaced() {
    let one = Request::new(WAYS[0]);
    assert_eq!(one.action(), did("created", 0));
    let own = one.forge.notes().remove(0);
    one.forge.delete(own.id);
    let changed = own.body.replace("no session recorded", "looks good to me");
    let id = one.forge.post(ACCOUNT, false, &changed);
    one.forge.take_writes();
    let json = one.json(&["7"]);
    assert_eq!(json.at("action").text(), "replaced");
    assert_eq!(json.at("found").keys(), ["id", "format"]);
    let there = one.forge.notes();
    assert_eq!((there[0].id, &there[0].body), (id, &own.body));
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 2: the newer text in a later comment is not lost, and a run that cannot make it says
// that two stay. The clone that has its records puts it right.
// model: Comment.TheLastRunWins
#[test]
fn a_newer_second_comment_stays() {
    for way in OWN {
        let one = Request::new(way);
        let other = clone_in(&one.sandbox, "other", way.0);
        let [first, second, _] = commits();
        other.store().add_records(&[
            link_record(&first, RUN_1, AT, AGENT),
            link_record(&second, CODEX, AT, AGENT),
        ]);
        let json = one.run_in(&other, &["7", "--dry-run", "--json"], &[]);
        let newer = json.ok().json().at("body").text().to_string();
        assert_eq!(one.action(), did("created", 0));
        let kept = one.forge.notes().remove(0);
        let id = one.forge.post(ACCOUNT, false, &newer);
        let third = one.forge.post(ACCOUNT, false, &kept.body);
        one.add("codex:x");
        one.repo.register(&["private", "codex:x"]).ok();
        one.forge.take_writes();

        let run = one.run(&["7"]);
        run.ok()
            // One of its two is held back.
            .says(&format!(
                "was left as it is: it was made from 2 records, and this clone has 1. It can be this clone's own text, from before it held back a session of these commits. Delete comment {id} on"
            ))
            .hides("fetch")
            .says("2 comments of its own stay there, so that the newest text is not lost.")
            .says("It deleted 1 further comment");
        assert_eq!(one.forge.take_writes(), [format!("DELETE {third}")]);
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        let numbers = ["found.id", "found.records", "deleted"];
        assert_eq!(
            numbers.map(|name| json.at(name).number()),
            [id, 2, 0],
            "{way:?}"
        );
        assert_eq!(one.forge.take_writes(), [""; 0]);

        let run = one.run_in(&other, &["7", "--json"], &[]);
        let json = run.ok().json();
        assert_eq!(json.at("action").text(), "replaced");
        assert_eq!(json.at("deleted").number(), 1);
        let there = one.forge.notes();
        assert_eq!((there.len(), there[0].id), (1, kept.id));
        assert_eq!(there[0].body, newer);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 points 2 and 5: the link goes from the first comment, and the newer text of another clone
// stays in the second.
#[test]
fn a_newer_second_comment_stays_beside_one_that_is_replaced() {
    let one = Request::new(WAYS[0]);
    let other = clone_in(&one.sandbox, "other", WAYS[0].0);
    let [first, second, _] = commits();
    other.store().add_records(&[
        link_record(&first, "codex:a", AT, AGENT),
        link_record(&second, CODEX, AT, AGENT),
    ]);
    let json = one.run_in(&other, &["7", "--dry-run", "--json"], &[]);
    let newer = json.ok().json().at("body").text().to_string();
    assert_eq!(one.action(), did("created", 0));
    one.forge.post(ACCOUNT, false, &newer);
    one.repo.register(&["private", RUN_1]).ok();
    let run = one.run(&["7"]);
    run.ok()
        .says("Replaced the text of the comment on")
        .says("2 comments of its own stay there. Another one has a newer text: it was made from 2 records, and this clone has 0. Run '")
        .says(" fetch origin'");
    let there = one.forge.notes();
    assert_eq!((there.len(), &there[1].body), (2, &newer));
    assert!(!there[0].body.contains("my-agent"), "{}", there[0].body);
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D91 point 3: this version does not send a record of a newer format, so it counts when a
// remote has it, although no session is held back.
#[test]
fn a_record_of_a_newer_format_counts_when_a_remote_has_it() {
    let one = Request::new(WAYS[2]);
    let [first, ..] = commits();
    let (_, bytes) = link_record(&first, CODEX, AT, AGENT);
    let newer = String::from_utf8(bytes)
        .unwrap()
        .replace(r#""v":1"#, r#""v":2"#);
    let name = e2e::sha256::hex(newer.as_bytes());
    let path = format!("links/{}/{first}/{name}", &first[..2]);
    let before = one.json(&["7"]).at("records").number();
    one.repo.store().add_records(&[(path, newer.into_bytes())]);
    assert_eq!(one.json(&["7"]).at("records").number(), before);
    is_shared(&one.repo);
    assert_eq!(one.json(&["7"]).at("records").number(), before + 1);
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5: the first of two that stay shows the link of a session that was
// shared and then marked private. Whoever runs the command is told, also when the other one is what the run is about.
#[test]
fn the_first_of_two_that_stay_shows_a_link_of_a_held_session() {
    for way in OWN {
        let one = Request::new(way);
        let other = clone_in(&one.sandbox, "other", way.0);
        let [first, second, _] = commits();
        other.store().add_records(&[
            link_record(&first, "codex:a", AT, AGENT),
            link_record(&first, "codex:b", AT, AGENT),
            link_record(&second, CODEX, AT, AGENT),
        ]);
        let json = one.run_in(&other, &["7", "--dry-run", "--json"], &[]);
        let newer = json.ok().json().at("body").text().to_string();
        is_shared(&one.repo);
        assert_eq!(one.action(), did("created", 0));
        let kept = one.forge.notes().remove(0);
        let id = one.forge.post(ACCOUNT, false, &newer);
        one.repo.register(&["private", RUN_1]).ok();
        one.forge.take_writes();
        let run = one.run(&["7"]);
        run.ok()
            .says("was made from 3 records, and this clone has 1. Run '")
            .says(&format!(
                "\n2 comments of its own stay there, so that the newest text is not lost. One of them shows a link or a capture of a session that this clone holds back, which this clone cannot take off: a remote has it, or another clone wrote the text from a record that this clone does not have. Delete comment {} on {} 7 and run this command again to take it off; others can show it again.",
                kept.id,
                kind(way.0)
            ));
        assert_eq!(run.out().matches("holds back").count(), 1);
        assert_eq!(showing_held(&one.json(&["7"])), [kept.id]);
        assert_eq!(one.forge.take_writes(), [""; 0]);
        // The way out that the sentence names. The other one is left, and shows nothing of it.
        one.forge.delete(kept.id);
        let run = one.run(&["7"]);
        run.ok()
            .says("was made from 3 records")
            .hides("stay there")
            .hides("holds back");
        assert_eq!(one.forge.notes()[0].id, id);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5: another clone wrote the comment from a link that this clone does
// not have, and that is at no remote.
#[test]
fn the_link_that_another_clone_shows_need_not_be_at_a_remote() {
    let one = Request::new(WAYS[0]);
    let other = clone_in(&one.sandbox, "other", WAYS[0].0);
    let [first, second, _] = commits();
    other.store().add_records(&[
        link_record(&first, RUN_1, AT + 60, AGENT),
        link_record(&second, CODEX, AT, AGENT),
    ]);
    one.run_in(&other, &["7"], &[]).ok();
    one.repo.register(&["private", RUN_1]).ok();
    let run = one.run(&["7"]);
    run.ok()
        .says("was made from 2 records, and this clone has 0. Run '")
        .says(
            "which this clone cannot take off: a remote has it, or another clone wrote the text from a record that this clone does not have. Delete",
        )
        .hides("which a remote has");
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-SYNC-001, DECISIONS D91 point 3: a withdrawal of a private session goes to a remote that has the
// link and that is shared with. To another one nothing goes, so no other clone can count it.
#[test]
fn a_withdrawal_counts_when_the_remote_is_shared_with() {
    let one = Request::new(WAYS[0]);
    let [first, ..] = commits();
    one.repo.register(&["share", "origin", "none"]).ok();
    is_shared(&one.repo);
    one.repo.register(&["private", RUN_1]).ok();
    let records = || one.json(&["7", "--dry-run"]).at("records").number();
    assert_eq!(records(), 1);
    let void = void_record(&first, RUN_1, AT + 60);
    let gone = tombstone(RUN_1, None);
    one.repo.store().add_records(&[void]);
    assert_eq!(records(), 1);
    one.repo.register(&["share", "origin", "ledger"]).ok();
    assert_eq!(records(), 2);
    one.repo.store().add_records(&[gone]);
    assert_eq!(records(), 3);
    // Nobody has agreed to where it goes now.
    let url = "https://github.com/group/moved.git";
    one.repo
        .git(&["remote", "set-url", "--push", "origin", url]);
    assert_eq!(records(), 1);
    one.repo
        .git(&["config", "--unset", "remote.origin.pushurl"]);
    assert_eq!(records(), 3);
    // Nothing is pushed to a mirror, whatever was agreed to.
    one.repo.git(&["config", "remote.origin.mirror", "true"]);
    assert_eq!(records(), 1);
    one.repo.git(&["config", "--unset", "remote.origin.mirror"]);
    assert_eq!(records(), 3);
    one.repo.register(&["share", "origin", "none"]).ok();
    assert_eq!(records(), 1);
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-SYNC-001, DECISIONS D91 point 3: a tombstone goes to a remote that has any record of its session,
// also one about a commit that is not of the request. The number is the same whether the comment that is there makes the run
// read more of the ledger or not. Otherwise a run would leave its own text for a larger number that it had itself.
#[test]
fn a_tombstone_counts_whatever_else_is_read() {
    let one = Request::new(OWN[1]);
    let elsewhere = "9".repeat(40);
    let link = link_record(&elsewhere, NAMED, AT, AGENT);
    one.repo.store().add_records(&[link]);
    is_shared(&one.repo);
    one.repo.register(&["share", "origin", "ledger"]).ok();
    one.repo.store().add_records(&[tombstone(NAMED, None)]);
    one.repo.register(&["private", NAMED]).ok();
    // The link of the first commit, and the tombstone.
    assert_eq!(one.json(&["7", "--dry-run"]).at("records").number(), 2);
    let changed = format!("{}\nchanged", one.dry_body());
    one.forge.post(ACCOUNT, false, &changed);
    let json = one.json(&["7"]);
    assert_eq!(json.at("action").text(), "replaced");
    assert_eq!(json.at("records").number(), 2);
    assert_eq!(one.action(), did("unchanged", 0));
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5: both comments that stay show the link, and a third is of a newer
// format, which nobody can read here. Each is named by its ID.
#[test]
fn the_comments_that_show_a_link_of_a_held_session_are_named() {
    for way in OWN {
        let one = Request::new(way);
        let other = clone_in(&one.sandbox, "other", way.0);
        let [first, second, _] = commits();
        other.store().add_records(&[
            link_record(&first, RUN_1, AT, AGENT),
            link_record(&second, "codex:b", AT, AGENT),
            link_record(&second, CODEX, AT, AGENT),
        ]);
        let json = one.run_in(&other, &["7", "--dry-run", "--json"], &[]);
        let newer = json.ok().json().at("body").text().to_string();
        is_shared(&one.repo);
        assert_eq!(one.action(), did("created", 0));
        let ids = [
            one.forge.notes()[0].id,
            one.forge.post(ACCOUNT, false, &newer),
        ];
        one.repo.register(&["private", RUN_1]).ok();
        one.forge.take_writes();
        let held = format!(
            "2 of them show a link or a capture of a session that this clone holds back, which this clone cannot take off: a remote has it, or another clone wrote the text from a record that this clone does not have. Delete comments {} and {} on {} 7 and run this command again to take them off; others can show it again.",
            ids[0],
            ids[1],
            kind(way.0)
        );
        let stay = "comments of its own stay there, so that the newest text is not lost.";
        one.run(&["7"]).ok().says(&format!("\n2 {stay} {held}\n"));
        assert_eq!(showing_held(&one.json(&["7"])), ids);
        let body = format!("{FIRST_LINE}\n<!-- format=2 more -->\nwords");
        let unread = one.forge.post(ACCOUNT, false, &body);
        one.run(&["7"]).ok().says(&format!(
            "\n3 {stay} {held} This version cannot read comment {unread}, so it cannot say whether that one shows a link or a capture of a session that this clone holds back.\n"
        ));
        let json = one.json(&["7"]);
        assert_eq!(showing_held(&json), ids);
        assert_eq!(json.at("found.id").number(), unread);
        let more = one.forge.post(ACCOUNT, false, &body);
        one.run(&["7"]).ok().says(&format!(
            "\n4 {stay} {held} This version cannot read comments {unread} and {more}, so it cannot say whether they show a link or a capture of a session that this clone holds back.\n"
        ));
        assert_eq!(one.forge.take_writes(), [""; 0]);
    }
}

/// The text that another clone with these records would write now.
fn text_of(one: &Request, name: &str, records: &[(String, Vec<u8>)]) -> String {
    let other = clone_in(&one.sandbox, name, one.way.0);
    other.store().add_records(records);
    let run = one.run_in(&other, &["7", "--dry-run", "--json"], &[]);
    run.ok().json().at("body").text().to_string()
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, DECISIONS D95 point 1: a push took the commit away whose link the
// comment shows, another clone posted a newer comment, and then the session is held back. The same when the session has a link
// to a commit that the request has now. What stays shows nothing of it, and nothing is said of it.
// model: Comment.HeldIsTakenOff
#[test]
fn a_link_of_a_commit_that_left_goes() {
    for (way, has_another_link) in [(OWN[0], false), (OWN[1], false), (OWN[1], true)] {
        let one = Request::new(way);
        let [first, second, third] = commits();
        one.import("run_1", None);
        if has_another_link {
            let link = link_record(&second, RUN_1, AT + 9, AGENT);
            one.repo.store().add_records(&[link]);
        }
        one.forge.open_request(7, &[(&first, "")]);
        assert_eq!(one.action(), did("created", 0));
        let kept = one.forge.notes().remove(0);
        assert!(kept.body.contains("my-agent"));

        one.forge.open_request(7, &[(&second, ""), (&third, "")]);
        let theirs = ["a", "b", "c", "d"].map(|name| {
            let session = format!("codex:{name}");
            link_record(&second, &session, AT, AGENT)
        });
        let newer = text_of(&one, "other", &theirs);
        let id = one.forge.post(ACCOUNT, false, &newer);
        one.repo.register(&["private", RUN_1]).ok();
        one.forge.take_writes();
        let run = one.run(&["7"]);
        run.ok()
            .says("Replaced the text of the comment on")
            .says("2 comments of its own stay there.")
            .hides("holds back");
        let there = one.forge.notes();
        assert_eq!((there[0].id, there[1].id), (kept.id, id));
        assert_eq!(there[1].body, newer);
        assert_eq!(there[0].body.contains(&digits(RUN_1)), has_another_link);
        for word in ["my-agent", "transcript", &one.capture(RUN_1)] {
            assert!(!there[0].body.contains(word), "{}", there[0].body);
        }
        assert_eq!(
            one.forge.take_writes(),
            [format!("{} {}", one.write_method(), kept.id)]
        );
        // As the later of the two it is deleted.
        one.forge.delete(kept.id);
        let again = one.forge.post(ACCOUNT, false, &kept.body);
        one.run(&["7"]).ok().says("It deleted 1 further comment");
        assert_eq!(one.forge.take_writes(), [format!("DELETE {again}")]);
        assert_eq!(showing_held(&one.json(&["7"])), [0; 0]);
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-004, DECISIONS D91 point 5 and D95: the same when a remote has the link and the capture.
// Another clone can have written the text, so it stays, and the run says what it shows. When a remote has the link alone, the
// capture goes.
#[test]
fn what_a_remote_has_of_a_commit_that_left_stays() {
    for has_capture in [true, false] {
        let one = Request::new(OWN[1]);
        let [first, second, _] = commits();
        if !has_capture {
            is_shared(&one.repo);
        }
        one.import("run_1", None);
        if has_capture {
            is_shared(&one.repo);
        }
        one.forge.open_request(7, &[(&first, "")]);
        assert_eq!(one.action(), did("created", 0));
        one.forge.open_request(7, &[(&second, "")]);
        let link = link_record(&second, CODEX, AT, AGENT);
        let newer = text_of(&one, "other", &[link]);
        one.forge.post(ACCOUNT, false, &newer);
        one.repo.register(&["private", RUN_1]).ok();
        let there = one.forge.notes();
        one.forge.take_writes();
        let json = one.json(&["7"]);
        if has_capture {
            assert_eq!(json.at("action").text(), "left");
            assert_eq!(showing_held(&json), [there[0].id]);
            assert_eq!(one.forge.notes(), there);
        } else {
            assert_eq!(json.at("action").text(), "replaced");
            assert_eq!(showing_held(&json), [0; 0]);
        }
    }
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, DECISIONS D95 point 2: only a message names the session, and only this
// clone has a capture of it. When it is held back the line goes, and another clone with one record is not refused. A capture
// that a remote has stays, and is named.
// model: Comment.HeldIsTakenOff
#[test]
fn an_entry_that_only_this_clone_has_goes() {
    for is_there in [false, true] {
        let one = Request::new(OWN[1]);
        let [first, ..] = commits();
        let message = format!("x\n\nAgent-Session: {}", "my-agent:mine");
        one.forge.open_request(8, &[(&first, &message)]);
        one.forge.open_request(7, &[(&"5".repeat(40), &message)]);
        one.import("mine", None);
        assert_eq!(one.action(), did("created", 0));
        let own = one.forge.notes().remove(0);
        let capture = format!(
            "capture `{}`, named in the message, not recorded",
            one.capture("my-agent:mine")
        );
        assert!(own.body.contains(&capture), "{}", own.body);
        if is_there {
            is_shared(&one.repo);
        }
        one.repo.register(&["private", "my-agent:mine"]).ok();
        if is_there {
            let json = one.json(&["7"]);
            assert_eq!(json.at("action").text(), "left");
            assert_eq!(showing_held(&json), [own.id]);
            assert_eq!(one.forge.notes(), [own]);
            continue;
        }
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "replaced");
        assert_eq!(json.at("records").number(), 0);
        let body = one.forge.notes().remove(0).body;
        assert!(
            !body.contains("my-agent") && !body.contains("capture"),
            "{body}"
        );
        let other = clone_in(&one.sandbox, "other", one.way.0);
        let link = link_record(&"5".repeat(40), CODEX, AT, AGENT);
        other.store().add_records(&[link]);
        let run = one.run_in(&other, &["7", "--json"], &[]);
        assert_eq!(run.ok().json().at("action").text(), "replaced");
    }
}

// REQ-FORGE-001, REQ-FORGE-002, DECISIONS D95 point 2: one session went on in two clones, and neither has shared its capture. The
// digits differ, so the one that holds it back leaves the text of the other, says what it shows, and both come to rest.
// model: Comment.ComesToRest
#[test]
fn another_clones_entry_is_left() {
    let one = Request::new(OWN[1]);
    let commit = "5".repeat(40);
    one.forge
        .open_request(7, &[(&commit, "x\n\nAgent-Session: my-agent:mine")]);
    let other = clone_in(&one.sandbox, "other", one.way.0);
    for (repo, prompt) in [(&one.repo, "here"), (&other, "there")] {
        let transcript = Transcript::new("my-agent", "mine").header("model", "some-model-5");
        let file = transcript.cwd(&repo.dir).prompt(prompt);
        let file = file.save(&one.sandbox.path("t.jsonl"));
        repo.register(&["import", &file]).ok();
    }
    one.run_in(&other, &["7"], &[]).ok();
    let there = one.forge.notes();
    assert!(there[0].body.contains("some-model-5"));
    assert!(!there[0].body.contains(&one.capture("my-agent:mine")));
    one.repo.register(&["private", "my-agent:mine"]).ok();
    one.forge.take_writes();
    for _ in 0..2 {
        let json = one.json(&["7"]);
        assert_eq!(json.at("action").text(), "left");
        assert_eq!(showing_held(&json), [there[0].id]);
        let run = one.run_in(&other, &["7", "--json"], &[]);
        assert_eq!(run.ok().json().at("action").text(), "unchanged");
    }
    assert_eq!(one.forge.take_writes(), [""; 0]);
    assert_eq!(one.forge.notes(), there);
}

// REQ-FORGE-001, REQ-FORGE-002, REQ-PRIV-001, REQ-PRIV-004, DECISIONS D95 point 3: a person changed the comment, so that its line of
// the session does not read as gitregister's, and a newer comment is there. The text goes only when it has the digits of a
// session of which this clone alone has something.
// model: Comment.NoEditStays
#[test]
fn an_edit_by_hand_does_not_stay() {
    let one = Request::new(OWN[0]);
    let [first, ..] = commits();
    let theirs = ["a", "b", "c"].map(|name| {
        let session = format!("codex:{name}");
        link_record(&first, &session, AT, AGENT)
    });
    let newer = text_of(&one, "other", &theirs);
    let own = one.dry_body();
    let with_star = own.replace("  - `my-agent`", "* `my-agent`");
    assert_ne!(with_star, own);
    let without = with_star.replace(&digits(RUN_1), "somebody");
    let kept = one.forge.post(ACCOUNT, false, &with_star);
    one.forge.post(ACCOUNT, false, &newer);
    // Nothing is held back, so the newest text alone matters, and the first stays beside it.
    one.run(&["7"]).ok().says("was left as it is");
    assert_eq!(one.forge.take_writes(), [""; 0]);

    one.repo.register(&["private", RUN_1]).ok();
    let run = one.run(&["7"]);
    run.ok()
        .says("Replaced the text")
        .says("2 comments of its own stay there.");
    assert_eq!(one.forge.take_writes(), [format!("PATCH {kept}")]);
    let body = one.forge.notes().remove(0).body;
    assert!(!body.contains("my-agent"), "{body}");

    let one = Request::new(OWN[0]);
    one.repo.register(&["private", RUN_1]).ok();
    one.forge.post(ACCOUNT, false, &without);
    one.forge.post(ACCOUNT, false, &newer);
    assert_eq!(one.action(), did("left", 0));
    assert_eq!(one.forge.take_writes(), [""; 0]);
}
