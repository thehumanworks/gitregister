//! Antigravity from `init` to the link of a commit: its file, its command, and a stand-in for the program that runs the
//! hooks of that file and writes a transcript. The program itself is not here, and nothing reads the user's `~/.gemini`.

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use register_adapters::Moment;
use register_core::ids::SessionKey;
use register_core::json::{Json, Limits, parse, write as compact};
use register_core::record::Scope;
use register_host::{Limits as StoreLimits, Store};

use super::drained::wait_until;
use super::{World, lines, read};
use crate::doctor::expect;
use crate::{git, real};

const ID: &str = "5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5";

/// The folders by which the program is found.
const PROGRAMS: [&str; 3] = ["antigravity-cli", "antigravity", "antigravity-ide"];

impl World {
    /// A world in which Antigravity is there.
    fn with_antigravity() -> World {
        let world = World::new();
        fs::create_dir_all(world.dir.at("home/.gemini/antigravity-cli")).unwrap();
        world
    }

    fn antigravity_file(&self) -> String {
        self.dir.at("home/.gemini/config/hooks.json")
    }

    /// The command of the handler for an event.
    fn antigravity_command(&self, event: &str) -> String {
        let file = read(&self.antigravity_file());
        let file = parse(file.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        let handlers = file.get("gitregister").and_then(|hook| hook.get(event));
        let [handler] = handlers.and_then(Json::as_array).unwrap() else {
            panic!("{event}");
        };
        assert_eq!(handler.get("timeout"), Some(&Json::Number("5".to_string())));
        let command = handler.get("command").and_then(Json::as_str);
        command.unwrap().to_string()
    }

    /// Runs a handler as the program does: with `sh -c`, in the folder of `hooks.json`. It answers with an empty object.
    fn antigravity_says(&self, event: &str, input: &str) {
        let command = self.antigravity_command(event);
        let mut handler = self.command("/bin/sh", &["-c", &command]);
        let handler = handler
            .current_dir(self.dir.at("home/.gemini/config"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = handler.spawn().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        let said = (output.status.code(), &*output.stdout, &*output.stderr);
        assert_eq!(said, (Some(0), &b"{}\n"[..], &b""[..]));
    }
}

/// A conversation that is going on.
struct Conversation<'w> {
    world: &'w World,
    /// Its `workspacePaths`.
    paths: Vec<String>,
    transcript: String,
    steps: usize,
}

impl Conversation<'_> {
    fn new(world: &World, paths: Vec<String>) -> Conversation<'_> {
        let place = format!(
            "home/.gemini/antigravity-cli/brain/{ID}/.system_generated/logs/transcript.jsonl"
        );
        let transcript = world.dir.at(&place);
        fs::create_dir_all(transcript.rsplit_once('/').unwrap().0).unwrap();
        Conversation {
            world,
            paths,
            transcript,
            steps: 0,
        }
    }

    fn says(&self, event: &str) {
        let paths: Vec<Json> = self.paths.iter().cloned().map(Json::String).collect();
        let more = match event {
            "Stop" => r#","executionNum":1,"terminationReason":"NO_TOOL_CALL","fullyIdle":true"#,
            _ => "",
        };
        let input = format!(
            "{{\"conversationId\":\"{ID}\",\"workspacePaths\":{},\"transcriptPath\":\"{}\",\"modelName\":\"auto\"{more}}}",
            compact(&Json::Array(paths)),
            self.transcript
        );
        self.world.antigravity_says(event, &input);
    }

    /// Adds a line with the time of the clock.
    fn step(&mut self, kind: &str, members: &str) {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = Moment::from_seconds(now.unwrap().as_secs()).unwrap();
        let line = format!(
            "{{\"step_index\":{},\"source\":\"MODEL\",\"type\":\"{kind}\",\"status\":\"DONE\",\"created_at\":\"{}\",{members}}}\n",
            self.steps,
            now.to_rfc3339()
        );
        self.steps += 1;
        let mut options = fs::File::options();
        let file = options.create(true).append(true).open(&self.transcript);
        file.unwrap().write_all(line.as_bytes()).unwrap();
    }

    /// Commits in a repository with the tool that runs commands, and gives the ID.
    fn commits(&mut self, code: &str) -> String {
        let command = format!("cd {code} && git commit -m work");
        let call = format!(
            "\"tool_calls\":[{{\"name\":\"run_command\",\"args\":{{\"CommandLine\":\"{command}\"}}}}]"
        );
        self.step("PLANNER_RESPONSE", &call);
        let args = ["-C", code, "commit", "-q", "--allow-empty", "-m", "work"];
        let mut made = self.world.command("git", &args);
        assert!(made.status().unwrap().success());
        let id = git(code, &["rev-parse", "HEAD"]).trim_end().to_string();
        let output = format!("\"content\":\"[main {}] work\"", &id[..7]);
        self.step("GENERIC", &output);
        // No other commit is made in a second in which this one can have been.
        std::thread::sleep(Duration::from_millis(1100));
        id
    }
}

/// The scope of the conversation in a repository. It has one snapshot, or each has the same scope.
fn scope(code: &str) -> Scope {
    let mut host = real(code);
    let layout = host.discover().unwrap();
    let mut store = Store::new(&mut host, &layout, StoreLimits::default());
    let head = store.ledger_head().unwrap().unwrap();
    let ledger = store.read_ledger(&head).unwrap();
    let key = SessionKey::new(&format!("antigravity:{ID}")).unwrap();
    let state = ledger.session(&key).unwrap();
    let scopes = state
        .current()
        .iter()
        .flat_map(|current| state.entries(current));
    let scopes: Vec<Scope> = scopes.map(|entry| entry.body().scope()).collect();
    assert!(!scopes.is_empty() && scopes.iter().all(|scope| *scope == scopes[0]));
    scopes[0]
}

/// The links that `show` gives for a commit: session, kind and evidence.
fn links(world: &World, code: &str, commit: &str) -> Vec<(String, String, String)> {
    let ran = world.run(&["-C", code, "show", commit, "--json"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    let links = crate::drain::commits::links_in(&ran.json()).into_iter();
    let links = links.map(|(session, kind, evidence)| {
        let session = session.as_str().to_string();
        (session, kind, evidence.join(","))
    });
    links.collect()
}

fn by_its_command() -> (String, String, String) {
    let session = format!("antigravity:{ID}");
    (session, "agent".to_string(), "tool-commit".to_string())
}

// REQ-CAPTURE-004, REQ-INST-002, REQ-INST-003, REQ-INST-004: found by any of the three folders, its file is made with the
// hook and nothing else, and given back empty.
#[test]
fn the_file_of_antigravity_is_created() {
    for program in PROGRAMS {
        let world = World::new();
        let folder = world.dir.at(&format!("home/.gemini/{program}"));
        fs::create_dir_all(&folder).unwrap();
        let path = world.antigravity_file();
        let plan = world.ok(&["init", "--dry-run"]);
        assert!(plan.contains(&path), "{plan}");
        assert!(!fs::exists(&path).unwrap());

        let out = world.ok(&["init"]);
        assert_eq!(lines(&out, "created").last(), Some(&path.as_str()), "{out}");
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
        let commands = ["SessionStart", "Stop"].map(|event| world.antigravity_command(event));
        assert_eq!(commands[0], commands[1]);
        assert!(commands[0].contains(&world.program()));
        assert!(commands[0].contains("hook agent antigravity "));
        let file = parse(read(&path).as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        let hook = file.get("gitregister").and_then(Json::as_object).unwrap();
        assert_eq!((file.as_object().unwrap().len(), hook.len()), (1, 2));

        let after = world.files();
        let again = world.ok(&["init"]);
        assert_eq!(
            lines(&again, "in place").last(),
            Some(&path.as_str()),
            "{again}"
        );
        assert_eq!(world.files(), after);

        let doctor = world.run(&["doctor"]);
        expect(&doctor, "antigravity", "ok", &path, None);
        let status = world.ok(&["status"]);
        let hooked = "on; agent hooks: claude-code, codex, antigravity\n";
        assert!(status.contains(hooked), "{status}");

        let left = world.ok(&["uninstall"]);
        assert!(
            lines(&left, "left").last().unwrap().starts_with(&path),
            "{left}"
        );
        let out = world.ok(&["uninstall", "--agents"]);
        assert_eq!(lines(&out, "removed from").last(), Some(&path.as_str()));
        assert_eq!(read(&path), "{}\n");
    }
}

// REQ-CAPTURE-004, REQ-INST-002: without one of the folders it gets nothing, unless it is named.
#[test]
fn antigravity_is_left_out_when_it_is_not_there() {
    let world = World::new();
    // The folder that Gemini CLI had is no sign.
    fs::create_dir_all(world.dir.at("home/.gemini/config")).unwrap();
    let out = world.ok(&["init"]);
    let [left, pi] = lines(&out, "left")[..] else {
        panic!("{out}");
    };
    assert!(left.starts_with(&world.antigravity_file()), "{left}");
    assert!(pi.contains("init --agent pi"), "{pi}");
    let advice = "init --agent antigravity' creates it";
    assert!(left.ends_with(advice), "{left}");
    for program in PROGRAMS {
        assert!(left.contains(program), "{left}");
    }
    let doctor = world.run(&["doctor"]);
    expect(&doctor, "antigravity", "skip", "home/.gemini", None);
    assert!(!fs::exists(world.antigravity_file()).unwrap());
    world.put(&world.antigravity_file(), b"{}", 0o600);
    let out = world.ok(&["init"]);
    let advice = "init --agent antigravity' changes it all the same";
    assert!(lines(&out, "left")[0].ends_with(advice), "{out}");
    assert_eq!(read(&world.antigravity_file()), "{}");

    fs::remove_dir_all(world.dir.at("home/.gemini")).unwrap();
    let out = world.ok(&["init", "--agent", "antigravity"]);
    assert_eq!(lines(&out, "created"), [world.antigravity_file()], "{out}");
    world.antigravity_command("Stop");
    // What it was told to install is looked at, whether the program is there or not.
    let doctor = world.run(&["doctor"]);
    expect(&doctor, "antigravity", "ok", "hooks.json", None);
    world.ok(&["uninstall", "--agents"]);
    assert_eq!(read(&world.antigravity_file()), "{}\n");
}

// REQ-INST-002, REQ-INST-004: the named hooks of others keep every byte, and the file has them back alone.
#[test]
fn the_named_hooks_of_somebody_stay() {
    for file in [
        "{}",
        "{ }\n",
        "{\n  \"lint\": {\n    \"enabled\": true,\n    \"Stop\": [ { \"command\": \"theirs\", \"timeout\": 1.50 } ]\n  }\n}\n",
        "{\"lint\":{\"PreToolUse\":[{\"matcher\":\"*\",\"hooks\":[{\"command\":\"theirs\"}]}]}}",
        "{\r\n\t\"a\": \"\\u00e9 \\/\",\r\n\t\"b\": {}\r\n}\r\n",
    ] {
        let world = World::with_antigravity();
        let path = world.antigravity_file();
        world.put(&path, file.as_bytes(), 0o640);
        let out = world.ok(&["init"]);
        assert_eq!(lines(&out, "added to"), [&path], "{out}");
        let new = read(&path);
        let mut left = new.chars();
        assert!(file.chars().all(|c| left.any(|other| other == c)), "{new}");
        world.antigravity_command("SessionStart");
        world.ok(&["init"]);
        assert_eq!(read(&path), new);
        world.ok(&["uninstall", "--agents"]);
        assert_eq!(read(&path), file);
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, 0o640);
    }
}

// REQ-INST-002: a file that is not what it should be is left alone, also one in which somebody has a hook of our name. The
// person is told what to add, and the rest is done.
#[test]
fn a_file_of_antigravity_that_cannot_be_changed_is_left_alone() {
    let link = "a link";
    let named = "has a hook named `gitregister` that init did not write";
    for (why, file, mode, doctor_says) in [
        ("does not hold a JSON object", "[]", 0o600, "cannot be used"),
        ("byte offset", "PLANTED{", 0o600, "cannot be used"),
        ("byte offset", "", 0o600, "cannot be used"),
        (
            "it is read-only",
            "{}",
            0o400,
            "config/hooks.json, so its sessions are not recorded by themselves",
        ),
        (
            "it is a symbolic link",
            link,
            0o600,
            "has not all of the hooks",
        ),
        (
            named,
            "{\"gitregister\": {\"Stop\": [{\"command\": \"PLANTED\"}]}}",
            0o600,
            "cannot be used",
        ),
        (named, "{\"gitregister\": {}}", 0o600, "cannot be used"),
    ] {
        let world = World::with_antigravity();
        let path = world.antigravity_file();
        if file == link {
            world.put(&world.dir.at("dotfiles"), b"{}", mode);
            fs::create_dir_all(world.dir.at("home/.gemini/config")).unwrap();
            symlink(world.dir.at("dotfiles"), &path).unwrap();
        } else {
            world.put(&path, file.as_bytes(), mode);
        }
        let before = read(&path);
        let ran = world.run(&["init"]);
        assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
        let [line] = lines(&ran.out, "not possible")[..] else {
            panic!("{}", ran.out);
        };
        assert!(line.starts_with(&format!("{path}: ")), "{line}");
        assert!(line.contains(why), "{line}");
        assert!(!ran.out.contains("PLANTED"), "{}", ran.out);
        assert!(ran.out.contains("\"gitregister\""), "{}", ran.out);
        let by_hand = ran.out.lines().map(str::trim_start);
        let by_hand = by_hand.filter(|line| line.starts_with("{\"SessionStart\""));
        let [hook] = by_hand.collect::<Vec<_>>()[..] else {
            panic!("{}", ran.out);
        };
        // The four hooks of Git and the two other agents.
        assert_eq!(lines(&ran.out, "created").len(), 6, "{}", ran.out);
        assert_eq!(read(&path), before);
        let is_link = fs::symlink_metadata(&path).unwrap().is_symlink();
        assert_eq!(is_link, file == link);
        let doctor = world.run(&["doctor"]);
        expect(
            &doctor,
            "antigravity",
            "warn",
            doctor_says,
            Some("gitregister init"),
        );
        // There is nothing of ours in it.
        assert_eq!(world.run(&["uninstall", "--agents"]).status, 0);
        assert_eq!(read(&path), before);

        // What a person puts there by hand is what `init` would have written.
        if file == "[]" {
            let file = format!("{{\"gitregister\": {hook}}}");
            world.put(&path, file.as_bytes(), 0o600);
            let out = world.ok(&["init"]);
            assert_eq!(
                lines(&out, "in place").last(),
                Some(&path.as_str()),
                "{out}"
            );
        }
    }
}

// REQ-INST-004: a hook of ours that somebody changed is theirs. `uninstall` says where it is and does not touch it.
#[test]
fn a_changed_hook_is_named_and_left() {
    let world = World::with_antigravity();
    world.ok(&["init"]);
    let path = world.antigravity_file();
    let changed = read(&path).replacen(
        "\"SessionStart\"",
        "\"enabled\": false,\n    \"SessionStart\"",
        1,
    );
    world.put(&path, changed.as_bytes(), 0o600);
    let ran = world.run(&["uninstall", "--agents"]);
    assert_eq!((ran.status, ran.err.as_str()), (1, ""), "{}", ran.out);
    let [line] = lines(&ran.out, "not possible")[..] else {
        panic!("{}", ran.out);
    };
    assert!(line.starts_with(&path), "{line}");
    assert!(ran.out.contains("by hand"), "{}", ran.out);
    assert_eq!(read(&path), changed);
}

// REQ-INST-002: without a home nobody knows where the file is.
#[test]
fn the_file_of_antigravity_needs_a_home() {
    let mut world = World::with_antigravity();
    for home in ["", "relative"] {
        world.env = vec![("HOME".to_string(), home.to_string())];
        let ran = world.run(&["init", "--agent", "antigravity"]);
        assert_eq!(ran.status, 1, "{}", ran.out);
        let line = lines(&ran.out, "not possible")[0];
        assert!(line.starts_with("antigravity: "), "{line}");
        assert!(line.contains("set HOME to an absolute path"), "{line}");
    }
}

// REQ-CAPTURE-004: `doctor` says once what becomes of the calls of Grok Build, for a person who has it.
#[test]
fn doctor_says_that_another_program_runs_the_hooks() {
    for folder in [None, Some(".cursor"), Some(".grok")] {
        let world = World::new();
        if let Some(folder) = folder {
            fs::create_dir(world.dir.at(&format!("home/{folder}"))).unwrap();
        }
        world.ok(&["init"]);
        let ran = world.run(&["doctor"]);
        assert_eq!(ran.status, 0, "{}", ran.out);
        let said = ran.out.lines().filter(|line| line.contains("Grok Build"));
        let said: Vec<&str> = said.collect();
        let Some(folder) = folder else {
            assert_eq!(said, [""; 0]);
            continue;
        };
        let [line] = said[..] else {
            panic!("{}", ran.out);
        };
        let place = world.dir.at(&format!("home/{folder}"));
        assert!(line.starts_with("ok ") && line.contains(&place), "{line}");
        assert!(
            line.contains("Claude Code") && line.contains("ignores"),
            "{line}"
        );
    }
}

// REQ-CAPTURE-004, REQ-LINK-006, REQ-LINK-007: from the first hook to the link, without a step of the user, in a transcript that has no more than the times and the output of its commands.
#[test]
fn a_commit_in_antigravity_is_linked_to_its_conversation() {
    let world = World::with_antigravity();
    world.ok(&["init"]);
    let code = world.code();
    let mut conversation = Conversation::new(&world, vec![code.clone()]);
    conversation.says("SessionStart");
    conversation.step("USER_INPUT", "\"content\":\"Commit it.\"");
    let commit = conversation.commits(&code);
    conversation.step("PLANNER_RESPONSE", "\"content\":\"Done.\"");
    conversation.says("Stop");
    wait_until("the events", || world.waiting() == 0);
    assert_eq!(links(&world, &code, &commit), [by_its_command()]);
    let shown = world.ok(&["show", &commit]);
    let key = by_its_command().0;
    assert!(
        shown.contains(&key) && shown.contains("tool-commit"),
        "{shown}"
    );
    assert_eq!(links(&world, &code, "HEAD~1"), []);
    assert_eq!(scope(&code), Scope::Repo);

    // It goes on: the next turn brings the next commit, and the session stays one.
    let next = conversation.commits(&code);
    conversation.step("PLANNER_RESPONSE", "\"content\":\"Done again.\"");
    conversation.says("Stop");
    wait_until("the events", || world.waiting() == 0);
    assert_eq!(links(&world, &code, &next), [by_its_command()]);
    assert_eq!(links(&world, &code, &commit), [by_its_command()]);
    let status = world.ok(&["status"]);
    assert!(status.contains("recorded      1 session, "), "{status}");
    assert!(status.contains("0 events, 0 failed"), "{status}");
    assert!(!fs::exists(format!("{}/log", world.register())).unwrap());
}

// REQ-CAPTURE-004, REQ-PRIV-004: a conversation about two repositories is a session of each, and each has the link of its own
// commit. The drain of each runs in it, so no event waits. Only shell commands ran in either one, and the transcript has what
// was said about both, so it is `mixed` in both.
#[test]
fn a_conversation_in_two_repositories_is_in_both() {
    let world = World::with_antigravity();
    let (one, two) = (world.code(), world.dir.at("second"));
    let made = Command::new("cp")
        .envs([crate::support::ceiling()])
        .args(["-R", &one, &two])
        .status();
    assert!(made.unwrap().success());
    world.ok(&["init"]);
    world.ok(&["-C", &two, "init"]);
    let mut conversation = Conversation::new(&world, vec![one.clone(), two.clone()]);
    conversation.says("SessionStart");
    conversation.step("USER_INPUT", "\"content\":\"Commit both.\"");
    let commits = [&one, &two].map(|code| conversation.commits(code));
    conversation.step("PLANNER_RESPONSE", "\"content\":\"Done.\"");
    conversation.says("Stop");
    for (code, commit) in [&one, &two].into_iter().zip(&commits) {
        wait_until("the events", || {
            let status = world.ok(&["-C", code, "status"]);
            status.contains("0 events, 0 failed")
        });
        assert_eq!(links(&world, code, commit), [by_its_command()]);
        let status = world.ok(&["-C", code, "status"]);
        assert!(status.contains("recorded      1 session, "), "{status}");
        let link = "1 link of a commit and a session, 0 withdrawn";
        assert!(status.contains(link), "{status}");
        assert_eq!(scope(code), Scope::Mixed);
    }
    // The drain that a hook started there is at its end before the directory goes.
    let mut options = fs::File::options();
    let lock = options
        .write(true)
        .open(format!("{two}/.git/register/lock"));
    lock.unwrap().lock().unwrap();
}

// REQ-CAPTURE-004, REQ-PRIV-004: two worktrees are one repository, so nothing was outside.
#[test]
fn a_conversation_in_two_worktrees_stays_in_the_repository() {
    let world = World::with_antigravity();
    world.ok(&["init"]);
    let (code, linked) = (world.code(), world.dir.at("linked"));
    git(&code, &["worktree", "add", "-q", "-b", "linked", &linked]);
    let mut conversation = Conversation::new(&world, vec![code.clone(), linked.clone()]);
    conversation.says("SessionStart");
    conversation.step("USER_INPUT", "\"content\":\"Commit it.\"");
    let commit = conversation.commits(&code);
    conversation.step("PLANNER_RESPONSE", "\"content\":\"Done.\"");
    conversation.says("Stop");
    wait_until("the events", || world.waiting() == 0);
    assert_eq!(scope(&code), Scope::Repo);
    assert_eq!(links(&world, &code, &commit), [by_its_command()]);
}

// REQ-LINK-005 (DECISIONS D60): no variable is known by which Antigravity marks what it runs, so its commit gets no trailer.
// It is linked all the same. The commit of an agent with a marker in the same repository has one.
#[test]
fn a_commit_in_antigravity_has_no_trailer() {
    let mut world = World::with_antigravity();
    world.ok(&["init"]);
    let code = world.code();
    git(&code, &["config", "register.trailer", "true"]);
    let mut conversation = Conversation::new(&world, vec![code.clone()]);
    conversation.says("SessionStart");
    let commit = conversation.commits(&code);
    // The transcript has to reach past the second of the commit, or its event waits for more.
    conversation.step("PLANNER_RESPONSE", "\"content\":\"Done.\"");
    conversation.says("Stop");
    wait_until("the events", || world.waiting() == 0);
    assert_eq!(links(&world, &code, &commit), [by_its_command()]);
    let message = |of: &str| git(&code, &["log", "-1", "--format=%B", of]);
    assert_eq!(message(&commit).trim_end(), "work");

    let marks = [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", ID)];
    let marks = marks.map(|(name, value)| (name.to_string(), value.to_string()));
    world.env.extend(marks);
    world.git(&["commit", "-q", "--allow-empty", "-m", "work"]);
    let trailer = format!("Agent-Session: claude-code:{ID}");
    assert_eq!(message("HEAD").trim_end(), format!("work\n\n{trailer}"));
}

// REQ-PRIV-004, REQ-CAPTURE-004 (ARCHITECTURE section 7.1): `GIT_DIR` in the environment of the program names one repository.
// The conversation is in those of its paths, `mixed` when there are two, and each drain works in its own.
#[test]
fn the_environment_of_the_program_does_not_name_its_repositories() {
    for is_both in [true, false] {
        let mut world = World::with_antigravity();
        let (one, two) = (world.code(), world.dir.at("second"));
        let made = Command::new("cp")
            .envs([crate::support::ceiling()])
            .args(["-R", &one, &two])
            .status();
        assert!(made.unwrap().success());
        world.ok(&["init"]);
        world.ok(&["-C", &two, "init"]);
        world.env = vec![
            ("GIT_DIR".to_string(), format!("{one}/.git")),
            ("GIT_WORK_TREE".to_string(), one.clone()),
        ];
        let paths = match is_both {
            true => vec![one.clone(), two.clone()],
            false => vec![two.clone()],
        };
        let mut conversation = Conversation::new(&world, paths.clone());
        conversation.step("USER_INPUT", "\"content\":\"Look at it.\"");
        conversation.says("Stop");
        world.env.clear();
        let expected = match is_both {
            true => Scope::Mixed,
            false => Scope::Repo,
        };
        for code in &paths {
            wait_until("the events", || {
                let status = world.ok(&["-C", code, "status"]);
                status.contains("0 events, 0 failed") && status.contains("1 session")
            });
            assert_eq!(scope(code), expected);
        }
        if !is_both {
            let status = world.ok(&["-C", &one, "status"]);
            assert!(!status.contains("1 session"), "{status}");
        }
        for code in &paths {
            let mut options = fs::File::options();
            let lock = options
                .write(true)
                .open(format!("{code}/.git/register/lock"));
            lock.unwrap().lock().unwrap();
        }
    }
}

// REQ-PRIV-004: the drain of a hook sees every directory that the hook told of, so a relative name is excluded.
#[test]
fn a_conversation_in_a_directory_and_one_that_is_excluded_is_left_out() {
    for is_first in [true, false] {
        let world = World::with_antigravity();
        world.ok(&["init"]);
        let code = world.code();
        git(&code, &["config", "register.exclude", "private"]);
        let private = format!("{code}/private");
        fs::create_dir(&private).unwrap();
        let mut paths = vec![code.clone(), private];
        if !is_first {
            paths.reverse();
        }
        let mut conversation = Conversation::new(&world, paths);
        let edit = "\"tool_calls\":[{\"name\":\"edit_file\",\"args\":{\"Path\":\"x\"}}]";
        conversation.step("PLANNER_RESPONSE", edit);
        conversation.step("GENERIC", "\"content\":\"Edited.\"");
        conversation.says("Stop");
        wait_until("the events", || world.waiting() == 0);
        let status = world.ok(&["status"]);
        assert!(!status.contains("1 session"), "{status}");
    }
}
