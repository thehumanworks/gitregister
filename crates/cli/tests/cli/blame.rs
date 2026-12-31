//! `blame`: what is asked of Git and of the store, and what is said when not everything is known. The end-to-end tests have
//! the rest.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use register_core::blame::{Hunk, parse};
use register_core::ids::CommitId;
use register_core::json::Json;
use register_host::{GitVersion, Output};

use crate::machines::{printed, watched};
use crate::{Fixture, Ran, git, real, run_on, write};

const KEY: &str = "my-agent:run_42";

fn flag(json: &Json, name: &str) -> bool {
    json.get(name).unwrap().as_bool().unwrap()
}

/// Commits a file with this content, and gives the ID of the commit.
fn commit(fixture: &Fixture, name: &str, content: &str, message: &str) -> String {
    write(&format!("{}/{name}", fixture.code), content.as_bytes());
    git(&fixture.code, &["add", "--", name]);
    let args = ["commit", "-q", "-m", message, "--", name];
    git(&fixture.code, &args);
    fixture.id("HEAD")
}

fn failed(status: i32) -> Output {
    Output {
        status,
        stdout: Vec::new(),
        stderr: b"fatal: something with a \x1b[31msecret\n".to_vec(),
    }
}

// REQ-QUERY-003, REQ-NFR-007: a record that only a newer version can read could add a session or withdraw a link. The line and
// the document say so.
#[test]
fn a_commit_that_may_have_more_sessions_is_marked() {
    const LEGEND: &str =
        "?: the commit may have more sessions. 'gitregister show <commit>' says why.\n";
    let fixture = Fixture::with_store("sha1");
    let head = commit(&fixture, "f", "one\n", "One");
    fixture.ok(&["link", "HEAD", KEY]);
    let is_marked = |fixture: &Fixture| {
        let json = fixture.run(&["blame", "f", "--json"]).json();
        flag(&json, "mayBeIncomplete")
    };
    let line = |column: &str| format!("{}  ({column:22} 1) one\n", &head[..12]);
    assert_eq!(fixture.ok(&["blame", "f"]), line("1 my-agent"));
    assert!(!is_marked(&fixture));
    let record = format!("{{\"commit\":\"{head}\",\"t\":\"link\",\"v\":2}}");
    fixture.plant(&[(&format!("links/{head}"), &record)]);
    let expected = format!("{}\n{LEGEND}", line("1 my-agent ?"));
    assert_eq!(fixture.ok(&["blame", "f"]), expected);
    assert!(is_marked(&fixture));

    // What a newer version says of the session itself changes no line.
    let two = Fixture::with_store("sha1");
    let head = commit(&two, "f", "one\n", "One");
    two.ok(&["link", "HEAD", KEY]);
    let id = crate::recorded::key(KEY).id().as_str().to_string();
    let entry = format!("{{\"session\":\"{KEY}\",\"t\":\"session\",\"v\":2}}");
    two.plant(&[(&format!("sessions/{id}"), &entry)]);
    assert_eq!(two.ok(&["blame", "f"]).lines().count(), 1);
    assert!(is_marked(&two));

    // A class of records that it does not know can be about anything.
    let other = Fixture::with_store("sha1");
    commit(&other, "f", "one\n", "One");
    other.plant(&[(&format!("notes/{head}"), "{\"t\":\"note\",\"v\":1}")]);
    let out = other.ok(&["blame", "f"]);
    assert!(out.ends_with(" 1) one\n\nThe register has records of a kind that only a newer gitregister knows, so this may be incomplete: update to see everything.\n"), "{out}");
    assert!(is_marked(&other));
}

// REQ-QUERY-003, REQ-NFR-005: a file has as many commits as it likes. Each is looked up once, a thousand at a time.
#[test]
fn each_commit_is_looked_up_once() {
    let fixture = Fixture::with_store("sha1");
    let count = 1_100;
    let mut stream = String::from("reset refs/heads/long\n");
    let mut content = String::new();
    for number in 1..=count {
        content.push_str(&format!("{number}\n"));
        stream += &format!(
            "commit refs/heads/long\ncommitter A <a@example.com> {number} +0000\ndata 1\nxM 644 inline f\ndata {}\n{content}\n",
            content.len()
        );
    }
    crate::plant::git_with(
        &fixture.code,
        &["fast-import", "--quiet"],
        stream.as_bytes(),
    );
    for (arguments, readings) in [
        (&["blame", "long", "f", "--json"][..], 2),
        (&["blame", "long", "f"], 2),
        // Two hunks of the same commit, and one of another.
        (&["blame", "-L", "1,2", "long", "f"], 1),
    ] {
        let mut machine = watched(real(&fixture.code));
        let ran = run_on(arguments, &mut machine);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let asked = machine.given.iter();
        let asked = asked.filter(|(call, _)| call.contains("%B") && call.contains("--stdin"));
        let inputs: Vec<&String> = asked.map(|(_, input)| input).collect();
        assert_eq!(inputs.len(), readings);
        let ids: Vec<&str> = inputs.iter().flat_map(|input| input.lines()).collect();
        let once: std::collections::BTreeSet<&&str> = ids.iter().collect();
        assert_eq!(once.len(), ids.len());
        let blames = machine.calls.iter().filter(|call| call.contains(" blame "));
        assert_eq!(blames.count(), 1);
        if arguments.contains(&"--json") {
            let json = ran.json();
            let commits = json.get("commits").unwrap().as_array().unwrap();
            let listed = commits.iter().map(|one| one.get("id").unwrap().as_str());
            assert_eq!(listed.map(Option::unwrap).collect::<Vec<_>>(), ids);
            assert_eq!(ids.len(), count);
        } else if readings == 2 {
            assert_eq!(ran.out.lines().count(), count);
        }
    }
}

/// Runs a blame on a repository where these commands of Git give other answers.
fn with_answers(fixture: &Fixture, instead: Vec<(&'static str, Output)>) -> Ran {
    let mut machine = watched(real(&fixture.code));
    machine.instead = instead;
    let ran = run_on(&["blame", "HEAD", "file"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    ran
}

// REQ-NFR-009, REQ-INST-005, ARCHITECTURE section 5.7: what is missing in a partial clone is said, and in another one it is not
// looked for.
#[test]
fn what_a_blame_lacks_is_said() {
    const LIST: &str = "--objects --missing=print";
    let fixture = Fixture::with_store("sha1");
    let lists = |ids: &[&str]| {
        let lines = ids.iter().map(|id| format!("?{}\n", id.repeat(40)));
        let lines = format!("{} file\n{}", "9".repeat(40), lines.collect::<String>());
        printed(&lines).unwrap()
    };
    const SAYS: &str = "Git says: fatal: something with a \\u{1b}[31msecret\n";
    let cannot = format!("gitregister: Git cannot blame 'file'. {SAYS}");
    let said = with_answers(
        &fixture,
        vec![(" blame ", failed(128)), (LIST, lists(&["a"]))],
    );
    assert_eq!(said.err, cannot);

    fixture.configure("remote.origin.promisor", "true");
    let fetches = |count: &str, ids: &str, them: &str| {
        format!(
            "gitregister: this partial clone lacks {count} of 'file', without which it cannot be blamed: {ids}. 'git blame' with the same arguments fetches {them}. Then run the command again. {SAYS}"
        )
    };
    let [a, b, c] = ["a", "b", "c"].map(|digit| digit.repeat(12));
    for (list, expected) in [
        (lists(&["a"]), fetches("1 version", &a, "it")),
        (
            lists(&["a", "b", "c"]),
            fetches("3 versions", &format!("{a}, {b}, {c}"), "them"),
        ),
        (
            lists(&["a", "b", "c", "d", "e"]),
            fetches("5 versions", &format!("{a}, {b}, {c}, and 2 more"), "them"),
        ),
        // It can be under a name that the file had before.
        (
            lists(&[]),
            format!(
                "gitregister: Git cannot blame 'file'. This is a partial clone: if it lacks a version of the file, 'git blame' with the same arguments fetches it. {SAYS}"
            ),
        ),
        (
            failed(128),
            "gitregister: this partial clone lacks directories of the history, so 'file' cannot be blamed. 'git blame' with the same arguments fetches them. Then run the command again. ".to_string() + SAYS,
        ),
    ] {
        let said = with_answers(&fixture, vec![(" blame ", failed(128)), (LIST, list)]);
        assert_eq!(said.err, expected);
    }
}

// REQ-INST-005, REQ-NFR-008, ARCHITECTURE section 5.7: only Git knows why it cannot blame a file. Its first line is passed on, as
// far as 300 bytes go, and nothing in it steers a terminal.
#[test]
fn the_first_line_of_git_is_passed_on() {
    let fixture = Fixture::with_store("sha1");
    let (x, wide) = ("x".repeat(300), "é".repeat(151));
    let cases: [(&[u8], String); 16] = [
        (
            b"fatal: file f has only 3 lines\n",
            "fatal: file f has only 3 lines".to_string(),
        ),
        (b"fatal: no end", "fatal: no end".to_string()),
        // A warning can stand before the cause (ARCHITECTURE section 5.7).
        (
            b"warning: invalid value\nerror: x\nfatal: two\nfatal: three\n",
            "fatal: two".to_string(),
        ),
        (
            b"\r\nwarning: one\r\n fatal: two\r\n",
            "fatal: two".to_string(),
        ),
        (
            &[b"warning: one\nfatal: ", x.as_bytes()].concat(),
            format!("fatal: {}…", &x[..293]),
        ),
        // Only the start of a line says so.
        (b"one\nit is fatal: two\n", "one".to_string()),
        (b"warning: one\nfatality: two\n", "warning: one".to_string()),
        (b"one\r\ntwo\n", "one".to_string()),
        (b"\n  \n three \nfour\n", "three".to_string()),
        (
            b"\xff\t\x1b]0;x\x07\n",
            "\u{fffd}\\u{9}\\u{1b}]0;x\\u{7}".to_string(),
        ),
        ("a\u{202e}b\n".as_bytes(), "a\\u{202e}b".to_string()),
        (x.as_bytes(), x.clone()),
        (&[x.as_bytes(), b"y\n"].concat(), format!("{x}…")),
        // A sign is not cut apart, and neither is what stands for one.
        (wide.as_bytes(), format!("{}…", "é".repeat(150))),
        (
            &[&x.as_bytes()[..295], b"\x1b"].concat(),
            format!("{}…", &x[..295]),
        ),
        (
            &[&x.as_bytes()[..294], b"\x1b"].concat(),
            format!("{}\\u{{1b}}", &x[..294]),
        ),
    ];
    let of = |said: &[u8]| {
        let output = Output {
            stderr: said.to_vec(),
            ..failed(128)
        };
        with_answers(&fixture, vec![(" blame ", output)]).err
    };
    for (said, shown) in cases {
        let expected = format!("gitregister: Git cannot blame 'file'. Git says: {shown}\n");
        assert_eq!(of(said), expected);
    }
    for nothing in [&b""[..], b"\n \r\n"] {
        assert_eq!(
            of(nothing),
            "gitregister: Git cannot blame 'file'. Run 'git blame' with the same arguments to see why.\n"
        );
    }
}

// REQ-NFR-008, FORMATS section 8: the document repeats a path for each hunk that has it. It is refused before anything is made
// of it.
#[test]
fn a_document_has_a_limit_for_repeated_paths() {
    const MOST: usize = 16 * 1024 * 1024;
    let fixture = Fixture::with_store("sha1");
    let id = fixture.id("HEAD");
    // Each second line is of the file as it is called now, and that path is not in the document.
    let answer = |last: usize| {
        let mut answer = String::new();
        for number in 0..16 {
            let long = "n".repeat(if number == 15 { last } else { MOST / 16 });
            for (at, path) in [(1, long.as_str()), (2, "file")] {
                let line = 2 * number + at;
                answer += &format!("{id} {} {line} 1\nfilename {path}\n\tx\n", line + 9 * at);
            }
        }
        printed(&answer).unwrap()
    };
    let run = |last: usize, more: &[&str]| {
        let mut machine = watched(real(&fixture.code));
        machine.instead = vec![(" blame ", answer(last))];
        let ran = run_on(&[&["blame", "HEAD", "file"], more].concat(), &mut machine);
        // Git describes the commit of the name first, and those of the lines after the blame.
        let described = machine.calls.iter().filter(|call| call.contains("%B"));
        let told = described.count() > 1;
        (ran, told)
    };
    let (ran, told) = run(MOST / 16, &["--json"]);
    assert_eq!((ran.status, told), (0, true));
    let paths = ran.out.split("\"originalPath\":\"").skip(1);
    let lengths: Vec<Option<usize>> = paths.map(|path| path.find('"')).collect();
    assert_eq!(lengths, [Some(MOST / 16)].repeat(16));
    assert_eq!(ran.out.matches("\"originalStart\"").count(), 32);

    let (ran, told) = run(MOST / 16 + 1, &["--json"]);
    assert_eq!((ran.status, told), (2, false));
    let error = ran.json();
    let error = error.get("error").unwrap().as_str().unwrap();
    assert_eq!(
        error,
        "the paths that lines of 'file' had in earlier commits take more than 16 MiB, the most that one document has. Name some of the lines, such as -L 1,100, or run 'git blame --porcelain' with the same arguments."
    );
    // The text has no path.
    let (ran, _) = run(MOST / 16 + 1, &[]);
    assert_eq!((ran.status, ran.out.lines().count()), (0, 32));
}

// REQ-NFR-009, ARCHITECTURE section 7.3: a Git that would fetch what a partial clone lacks is not asked for a blame.
#[test]
fn an_old_git_in_a_partial_clone_is_not_asked() {
    let fixture = Fixture::with_store("sha1");
    let run = |minor: u32| {
        let mut machine = watched(real(&fixture.code));
        machine.layout.as_mut().unwrap().git_version = GitVersion { major: 2, minor };
        let ran = run_on(&["blame", "HEAD", "file"], &mut machine);
        let is_asked = machine.calls.iter().any(|call| call.contains(" blame "));
        assert_eq!(is_asked, ran.status == 0);
        ran.err
    };
    assert_eq!(run(44), "", "a whole clone is asked");
    fixture.configure("remote.origin.promisor", "true");
    assert_eq!(run(45), "");
    assert_eq!(
        run(44),
        "gitregister: a file cannot be blamed here: this is a partial clone, and Git 2.44 would fetch what it lacks. Install Git 2.45 or later.\n"
    );
}

// REQ-QUERY-003, ARCHITECTURE section 7.2: what cannot be understood is no answer, and a commit can go while this runs.
#[test]
fn an_answer_that_does_not_fit_is_refused() {
    let fixture = Fixture::with_store("sha1");
    let place = format!("{} 1 1 1\n", "a".repeat(40));
    let GitVersion { major, minor } = fixture.layout().git_version;
    for (answer, why) in [
        ("what\n".to_string(), "line 1 names no commit and place"),
        (format!("{place}\tx\n"), "line 2 comes without a path"),
        (place, "it ends too early"),
    ] {
        let said = with_answers(&fixture, vec![(" blame ", printed(&answer).unwrap())]);
        assert_eq!(
            said.err,
            format!(
                "gitregister: 'git blame' of Git {major}.{minor} gave an answer that gitregister does not understand ({why}). Check that this is a released version of Git.\n"
            )
        );
    }
    let said = with_answers(&fixture, vec![("%B%x00 --stdin", printed("").unwrap())]);
    assert_eq!(
        said.err,
        "gitregister: a commit that Git blames for a line is not here any more. Run the command again.\n"
    );
}

/// The Git on the path, and the oldest one that is supported.
fn gits() -> Vec<PathBuf> {
    let old =
        std::env::var_os("GITREGISTER_TEST_OLD_GIT").expect("GITREGISTER_TEST_OLD_GIT is not set");
    vec![PathBuf::from("git"), PathBuf::from(old)]
}

/// What a blame prints as bytes.
fn blamed(program: &Path, dir: &str, args: &[&str]) -> Vec<u8> {
    let output = Command::new(program)
        .args(["blame"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}");
    output.stdout
}

/// Commit, number there, number here, path and text of a line.
type Line = (Option<CommitId>, u64, u64, String, Vec<u8>);

/// The lines, from the form of Git that repeats everything for each of them. The paths have no special sign.
fn line_by_line(printed: &[u8]) -> Vec<Line> {
    let mut found = Vec::new();
    let mut place: Vec<String> = Vec::new();
    let mut path = String::new();
    for line in printed.split_inclusive(|byte| *byte == b'\n') {
        let line = &line[..line.len() - 1];
        if let Some(text) = line.strip_prefix(b"\t") {
            let number = |at: usize| str::parse::<u64>(&place[at]).unwrap();
            let id = CommitId::new(&place[0]).filter(|id| id.as_str().contains(|c| c != '0'));
            found.push((id, number(1), number(2), path.clone(), text.to_vec()));
            place.clear();
        } else if place.is_empty() {
            let line = String::from_utf8(line.to_vec()).unwrap();
            place = line.split(' ').map(str::to_string).collect();
        } else if let Some(name) = line.strip_prefix(b"filename ") {
            path = String::from_utf8(name.to_vec()).unwrap();
        }
    }
    found
}

// REQ-QUERY-003: everything that Git prints of the repositories of these tests is understood, and means what the longer form of
// the same command says.
#[test]
fn what_git_really_prints_is_read() {
    let mut whole = 0;
    for program in gits() {
        for format in ["sha1", "sha256"] {
            let fixture = Fixture::new(format);
            let code = fixture.code.as_str();
            let ten: String = (1..=10)
                .map(|number| format!("line {number} of it\n"))
                .collect();
            commit(&fixture, "a", &ten, "filename x");
            git(code, &["mv", "a", "b"]);
            let moved = ten.replace("line 3 ", "\tline 3 ").replace("line 9 ", "");
            commit(&fixture, "b", &moved, "boundary\n\nMore\n");
            let third = commit(
                &fixture,
                "b",
                &moved.replace("line 5", "row 5"),
                "\u{1b}[31m",
            );
            write(
                &format!("{code}/b"),
                (moved.replace("line 7", "row 7") + "no end").as_bytes(),
            );
            commit(&fixture, "bytes", "\0\u{1}\r\n\n\t\n\"\n", "x");
            commit(&fixture, "none", "", "x");
            write(&format!("{code}/ignored"), format!("{third}\n").as_bytes());
            let ignores = ["--ignore-revs-file", "ignored", "b"];
            for args in [
                &["file"][..],
                &["HEAD", "file"],
                &["staged"],
                &["b"],
                &["HEAD", "b"],
                &["HEAD~2", "b"],
                &["-L", "3,5", "-L", "8,9", "b"],
                &["-M", "-C", "b"],
                &["--root", "b"],
                &["-s", "-f", "-n", "b"],
                &ignores,
                &["bytes"],
                &["none"],
            ] {
                let short = blamed(&program, code, &[&["--porcelain"], args].concat());
                let blame = parse(&short).unwrap();
                let long = blamed(&program, code, &[&["--line-porcelain"], args].concat());
                let mut lines = blame.lines.iter();
                let mut found = Vec::new();
                for hunk in &blame.hunks {
                    for at in 0..hunk.lines {
                        let Hunk {
                            commit,
                            original_path,
                            ..
                        } = hunk;
                        let (there, here) = (hunk.original_start + at, hunk.start + at);
                        let text = lines.next().unwrap().to_vec();
                        found.push((commit.clone(), there, here, original_path.to_string(), text));
                    }
                }
                assert_eq!(lines.next(), None);
                assert_eq!(found, line_by_line(&long), "{args:?}");
                whole += found.len();
            }
            // Names that Git puts in quotes.
            for name in ["a\tb", "a \"q\" \\", "größe", "\u{1}\u{7f}\n"] {
                commit(&fixture, name, "x\n", "x");
                for quoted in ["core.quotePath=true", "core.quotePath=false"] {
                    git(code, &["config", "core.quotePath", &quoted[15..]]);
                    let printed = blamed(&program, code, &["--porcelain", "HEAD", "--", name]);
                    assert_eq!(parse(&printed).unwrap().hunks[0].original_path[..], *name);
                }
            }
            assert!(fs::metadata(format!("{code}/none")).is_ok());
        }
    }
    assert!(whole > 100, "{whole}");
}
