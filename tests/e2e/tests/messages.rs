//! Messages of commits that a clone brings can have any size: what `log`, `show` and `blame` hold of them, and what they show
//! (REQ-NFR-008, REQ-QUERY-006; ARCHITECTURE §7.1, "What is kept of a commit's message"; FORMATS §8, `subjectIsCut`).

use std::path::{Path, PathBuf};

use e2e::json::quote;
use e2e::transport::{script, with_each_git};
use e2e::{Format, Json, Repo, Run, Sandbox, text};

/// The most that the program may hold, in units of 1,024 bytes: 64 MB.
const MOST_HELD: u64 = 62_500;

const UNREAD: &str = "(its message is too large to be read)";

/// A repository whose commits each add a line to `f`, with these messages, the oldest first.
fn history(sandbox: &Sandbox, name: &str, messages: impl Iterator<Item = Vec<u8>>) -> Repo {
    let repo = sandbox.empty_repo(name, Format::Sha1);
    let (mut stream, mut lines) = (Vec::new(), String::new());
    for (number, message) in messages.enumerate() {
        lines.push_str(&format!("line {number}\n"));
        let head = format!(
            "commit refs/heads/main\ncommitter A <a@example.com> {} +0000\ndata {}\n",
            1_766_500_000 + number,
            message.len()
        );
        stream.extend_from_slice(head.as_bytes());
        stream.extend_from_slice(&message);
        let change = format!("\nM 100644 inline f\ndata {}\n{lines}\n", lines.len());
        stream.extend_from_slice(change.as_bytes());
    }
    let args = ["fast-import", "--quiet", "--force"];
    let made = repo.env.git_at(&repo.dir, 1_766_500_000, &args, &stream);
    assert_eq!(made.status, Some(0), "{}", made.err());
    repo.git(&["reset", "-q", "--hard", "main"]);
    repo.register(&["init"]).ok();
    repo
}

/// The Git on the path, or the one that is given.
fn real_git(given: Option<&Path>) -> PathBuf {
    let on_path = || {
        let path = std::env::var_os("PATH").expect("the caller has a PATH");
        let mut found = std::env::split_paths(&path).map(|dir| dir.join("git"));
        found.find(|git| git.is_file()).expect("Git is on PATH")
    };
    given.map_or_else(on_path, Path::to_path_buf)
}

/// Asks macOS for the memory that a process has now. It is the number that `ps` prints.
const ASK_MACOS: &str = r#"import ctypes, sys
info = (ctypes.c_uint64 * 12)()
ask = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidinfo
got = ask(int(sys.argv[1]), 4, ctypes.c_uint64(0), info, 96)
print(info[1] // 1024 if got == 96 else "proc_pidinfo knows no such process")
"#;

/// A command of the shell that prints how much memory the process with the number `$1` holds, in units of 1,024 bytes.
/// Linux says the most that was ever held, the others what is held now. Only one that has measured this process is taken:
/// a build by Nix on macOS has no `ps` on its `PATH`, and may not start the one in `/bin`, which runs as root.
fn meter(sandbox: &Sandbox) -> String {
    let proc = "while read -r name number _; do [ \"$name\" != VmHWM: ] || echo \"$number\"; done </proc/$1/status";
    let ask = sandbox.path("held.py");
    std::fs::write(&ask, ASK_MACOS).unwrap();
    let macos = format!("python3 -I -S '{}' \"$1\"", text(&ask));
    let commands = [
        proc,
        "ps -o rss= -p \"$1\"",
        "/bin/ps -o rss= -p \"$1\"",
        &macos,
    ];
    let mut why = String::new();
    for command in commands {
        let own = std::process::id().to_string();
        let mut shell = std::process::Command::new("/bin/sh");
        let done = shell.args(["-c", command, "sh", &own]).output().unwrap();
        let said = String::from_utf8_lossy(&done.stdout);
        if said.trim().parse::<u64>().is_ok_and(|held| held > 0) {
            return command.to_string();
        }
        let errors = String::from_utf8_lossy(&done.stderr);
        why += &format!("\n{command}\n  {} {}", said.trim(), errors.trim());
    }
    panic!(
        "nothing here says how much memory a process holds. It takes /proc, or a ps that may run, or python3 on macOS:{why}"
    );
}

/// Puts a stand-in in front of Git that writes down what the program holds each time that Git has ended. The pipe is
/// still open then, so the program waits with the whole answer in its memory: this does not depend on who is faster.
/// Each time there is one line, also when nothing was measured.
fn watch(sandbox: &Sandbox, git: Option<&Path>) -> PathBuf {
    let held = sandbox.path("held");
    let body = format!(
        "'{}' \"$@\"\nstatus=$?\nheld() {{\n{}\n}}\necho $(held $PPID 2>&1 </dev/null) >>'{}'\nexit $status\n",
        text(&real_git(git)),
        meter(sandbox),
        text(&held)
    );
    script(&sandbox.env.bin().join("git"), &body);
    held
}

/// Runs a command and gives the most that it was seen to hold, in units of 1,024 bytes.
fn measured(repo: &Repo, held: &Path, args: &[&str]) -> (Run, u64) {
    let _ = std::fs::remove_file(held);
    let run = repo.register(args);
    let seen = std::fs::read_to_string(held).unwrap_or_default();
    let most = most_of(&seen);
    let most = most.unwrap_or_else(|why| panic!("{args:?} was not measured: {why}"));
    (run, most)
}

/// The largest of the numbers that the stand-in wrote, one for each Git, or why there is none for one of them.
fn most_of(seen: &str) -> Result<u64, String> {
    let mut most = None;
    for line in seen.lines() {
        match line.parse::<u64>() {
            Ok(held) if held > 0 => most = most.max(Some(held)),
            _ => {
                return Err(format!("after one Git there is no number, but '{line}'"));
            }
        }
    }
    most.ok_or_else(|| "it ran no Git through the stand-in on the PATH".to_string())
}

// Not about the product. A test about memory that did not measure would pass for any.
#[test]
fn what_was_not_measured_is_no_number() {
    assert_eq!(most_of("4544\n30720\n12\n"), Ok(30_720));
    for (seen, why) in [
        ("", "ran no Git"),
        ("\n", "but ''"),
        ("4544\n\n", "but ''"),
        ("0\n", "but '0'"),
        ("4544\nthere is no ps\n", "but 'there is no ps'"),
    ] {
        let error = most_of(seen).unwrap_err();
        assert!(error.contains(why), "{seen:?}: {error}");
    }
}

/// A first paragraph of this many lines, each of 25 bytes.
fn paragraph(number: usize, lines: usize) -> String {
    let line = |at: usize| format!("commit {number:04} line {at:07}\n");
    (0..lines).map(line).collect()
}

/// The first paragraph as Git gives it: one line. Then what is kept of it.
fn cut(paragraph: &str) -> String {
    paragraph.replace('\n', " ")[..4_096].to_string()
}

/// Asserts what the four commands say of a history whose subjects are these, the oldest first, and that they hold little.
fn is_bounded(what: &str, repo: &Repo, held: &Path, subjects: &[(String, bool)]) {
    let ids = repo.git(&["rev-list", "--reverse", "main"]);
    let commits: Vec<(&str, &(String, bool))> = ids.lines().zip(subjects).collect();
    assert_eq!(commits.len(), subjects.len());
    let range = format!("main~{}..main", subjects.len() - 1);
    for args in [
        &["log"][..],
        &["show", &range],
        &["blame", "f"],
        &["blame", "--json", "f"],
    ] {
        let (run, most) = measured(repo, held, args);
        println!("{what}: {args:?} {most} kB, {} printed", run.stdout.len());
        assert_eq!(run.status, Some(0), "{args:?} {}", run.err());
        assert!(most <= MOST_HELD, "{what}: {args:?} held {most} kB");
        let mut newest = commits.iter().rev();
        let end = |is_cut: bool| if is_cut { "…" } else { "" };
        match args[0] {
            "log" => {
                let expected = newest.map(|(id, (subject, is_cut))| {
                    format!("{}  {:22}  {subject}{}\n", &id[..12], "-", end(*is_cut))
                });
                assert!(run.out() == expected.collect::<String>(), "{what}");
            }
            "show" => {
                let out = run.out();
                let headings = out
                    .lines()
                    .filter(|line| line.starts_with(|first: char| first.is_ascii_hexdigit()));
                let expected = newest.by_ref().take(commits.len() - 1);
                let expected = expected.map(|(id, (subject, is_cut))| {
                    format!("{}  {subject}{}", &id[..12], end(*is_cut))
                });
                assert!(headings.eq(expected), "{what}");
            }
            _ if args.contains(&"--json") => {
                let json = run.json();
                let shown = json.at("commits").items();
                assert_eq!(shown.len(), commits.len());
                for (commit, (id, (subject, is_cut))) in shown.iter().zip(&commits) {
                    assert_eq!(commit.at("id").text(), *id);
                    assert!(commit.at("subject").text() == subject, "{what}");
                    let is_said = commit.get("subjectIsCut").map(Json::canonical);
                    assert_eq!(is_said.as_deref(), is_cut.then_some("true"), "{what}");
                }
            }
            _ => assert_eq!(run.out().lines().count(), commits.len()),
        }
    }
}

// REQ-NFR-008, ARCHITECTURE §7.1: a small clone whose messages are large took 700 MB and more.
#[test]
fn large_messages_are_held_within_a_bound() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let count = 40;
        let short: Vec<String> = (0..count)
            .map(|number| format!("Commit {number}"))
            .collect();
        let long: Vec<String> = (0..count)
            .map(|number| paragraph(number, 160_000))
            .collect();
        let people = (0..count).map(|number| {
            let line = |at: usize| format!("Co-authored-by: A <a{at}-{number}@example.com>\n");
            let lines: String = (0..150_000).map(line).collect();
            format!("{}\n\n{lines}", short[number]).into_bytes()
        });
        let of_short = short.iter().map(|subject| (subject.clone(), false));
        let of_short: Vec<(String, bool)> = of_short.collect();
        let of_long: Vec<(String, bool)> = long.iter().map(|one| (cut(one), true)).collect();
        let bytes = |messages: &[String]| -> Vec<Vec<u8>> {
            messages
                .iter()
                .map(|one| one.clone().into_bytes())
                .collect()
        };
        let repos = [
            (
                "short",
                history(&sandbox, "short", bytes(&short).into_iter()),
                &of_short,
            ),
            (
                "paragraph",
                history(&sandbox, "long", bytes(&long).into_iter()),
                &of_long,
            ),
            ("co-authors", history(&sandbox, "people", people), &of_short),
        ];
        let held = watch(&sandbox, git);
        for (what, repo, subjects) in &repos {
            is_bounded(what, repo, &held, subjects);
        }
    });
}

// REQ-NFR-008: the same through a clone, with three times the commits: what is held does not grow with their number.
#[test]
fn large_messages_of_a_clone_are_held_within_a_bound() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let count = 120;
        let long = || (0..count).map(|number| paragraph(number, 160_000));
        let source = history(&sandbox, "source", long().map(String::into_bytes));
        let repo = sandbox.clone_of(&source, "clone", &[]);
        repo.register(&["init"]).ok();
        let subjects: Vec<(String, bool)> = long().map(|one| (cut(&one), true)).collect();
        let held = watch(&sandbox, git);
        is_bounded("clone", &repo, &held, &subjects);
    });
}

// REQ-NFR-008, REQ-QUERY-002, REQ-QUERY-006: one message that is larger than any answer of Git may be takes no other commit
// away.
#[test]
fn a_message_that_is_too_large_to_be_read() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let huge = "0123456 89 abcdef\n".repeat(300_000_000 / 18 + 1);
        let messages = ["One", &huge, "Three\n\nAgent-Session: codex:s-3"];
        let messages = messages.map(|one| one.as_bytes().to_vec());
        let repo = history(&sandbox, "code", messages.into_iter());
        let ids = repo.git(&["rev-list", "main"]);
        let [three, two, one] = ids.lines().collect::<Vec<_>>().try_into().unwrap();
        let line = |id: &str, column: &str, subject: &str| {
            format!("{}  {column:22}  {subject}\n", &id[..12])
        };
        let run = repo.register(&["log"]);
        let expected =
            line(three, "~1", "Three") + &line(two, "?", UNREAD) + &line(one, "-", "One");
        assert!(run.ok().out().starts_with(&expected), "{}", run.out());
        run.says("?: the commit may have more sessions.");

        let document = |commit: &str, is_unsure: bool| {
            format!("{commit}\"sessions\":[],\"named\":[],\"mayBeIncomplete\":{is_unsure}}}")
        };
        let of_two = document(&format!("{{\"id\":\"{two}\",\"isHere\":true,"), true);
        let of_one = document(
            &format!(
                "{{\"id\":\"{one}\",\"subject\":{},\"isHere\":true,",
                quote("One")
            ),
            false,
        );
        for args in [
            &["log", "--json", "main~1"][..],
            &["show", "--json", two, one],
        ] {
            let run = repo.register(args);
            let expected = format!(
                "{{\"commits\":[{of_two},{of_one}],\"rangeIsCut\":false,\"mayBeIncomplete\":true,"
            );
            assert!(run.ok().out().starts_with(&expected), "{}", run.out());
        }
        for name in ["main~1", two] {
            let run = repo.register(&["show", name]);
            run.ok().says(&format!("{}  {UNREAD}\n", &two[..12]));
        }
        let run = repo.register(&["show", "main~2..main"]);
        run.ok()
            .says(&format!("{}  {UNREAD}\n", &two[..12]))
            .says("codex:s-3");
        let run = repo.register(&["blame", "f"]);
        assert_eq!(
            run.ok()
                .out()
                .lines()
                .filter(|line| line.contains(" line "))
                .count(),
            3
        );
    });
}
