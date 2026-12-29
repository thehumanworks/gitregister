//! `blame`: REQ-QUERY-003 (ARCHITECTURE §5.7, §7.1 and §7.3, FORMATS §8, DECISIONS D54).

use std::path::Path;
use std::time::{Duration, Instant};

use e2e::json::quote;
use e2e::transport::{script, with_each_git};
use e2e::{Format, Json, Repo, Run, Sandbox, Started, link_record, session_id, text};

const RUN_1: &str = "my-agent:run_1";
const CODEX: &str = "codex:s-2";
const EVIDENCE: &str = r#""kind":"agent","evidence":["env:my-agent"]"#;
const AT: u64 = 1_766_440_000;
/// `AT` as the documents have it.
const AT_WORDS: &str = "2025-12-22T21:46:40Z";

const NAMED_NOTE: &str = "~ and a number: so many sessions are named in the message, not recorded. 'gitregister show <commit>' lists them.\n";
const SHALLOW_NOTE: &str = "This clone is shallow: a line that is older than what it has is blamed on the oldest commit that it has.\n";

/// The file of most tests: its name now, and its name in the first commit that has it.
const FILE: &str = "src/parse.txt";
const OLD_FILE: &str = "src/old.txt";

/// A line of the text form. `width` is that of the last number.
fn line(id: &str, column: &str, number: usize, width: usize, text: &str) -> String {
    let id = id.get(..12).unwrap_or(id);
    let id = if id.is_empty() { "not committed" } else { id };
    format!("{id:13} ({column:22} {number:width$}) {text}\n")
}

/// A commit, as a document has it.
fn commit(id: &str, subject: &str, linked: &[&str], named: &[&str]) -> String {
    let linked = linked.iter().map(|key| {
        let kind = key.split(':').next().unwrap();
        format!(
            r#"{{"key":"{key}","id":"{}","provider":{{"kind":"{kind}"}},"transcript":{{"state":"never captured","otherSnapshots":[],"scrubbedSnapshots":[]}},"diverged":false,"mayBeIncomplete":false,"links":[{{"kind":"agent","evidence":["env:{kind}"],"at":"{AT_WORDS}","observations":1}}],"withdrawn":false,"withdrawals":[]}}"#,
            session_id(key)
        )
    });
    let named = named.iter().map(|key| {
        let id = session_id(key);
        format!(r#"{{"key":"{key}","id":"{id}","hasEntry":false}}"#)
    });
    format!(
        r#"{{"id":"{id}","subject":{},"isHere":true,"sessions":[{}],"named":[{}],"mayBeIncomplete":false}}"#,
        quote(subject),
        Vec::from_iter(linked).join(","),
        Vec::from_iter(named).join(",")
    )
}

/// `start`, `lines`, the commit (empty for none), the first line there and the path there.
type Hunk<'a> = (usize, usize, &'a str, usize, &'a str);

fn document(path: &str, rev: &str, hunks: &[Hunk<'_>], commits: &[&str]) -> String {
    let hunks = hunks.iter().map(|(start, lines, id, there, old)| {
        let commit = match *id {
            "" => String::new(),
            id => format!(r#""commit":"{id}","#),
        };
        let old = match *old == path {
            true => String::new(),
            false => format!(r#","originalPath":{}"#, quote(old)),
        };
        format!(r#"{{"start":{start},"lines":{lines},{commit}"originalStart":{there}{old}}}"#)
    });
    let rev = match rev {
        "" => String::new(),
        rev => format!(r#""rev":"{rev}","#),
    };
    format!(
        "{{\"path\":{},{rev}\"hunks\":[{}],\"commits\":[{}],\"historyIsCut\":false,\"mayBeIncomplete\":false,\"queueNotRead\":false}}\n",
        quote(path),
        Vec::from_iter(hunks).join(","),
        commits.join(",")
    )
}

/// The commit that a document has for each line, and none for one that is not committed.
fn commits_of(json: &Json) -> Vec<Option<String>> {
    let hunks = json.at("hunks").items().iter();
    let lines = hunks.flat_map(|hunk| {
        let commit = hunk.get("commit").map(|id| id.text().to_string());
        std::iter::repeat_n(commit, hunk.at("lines").number() as usize)
    });
    lines.collect()
}

/// The same as `git blame` says it.
fn commits_by_git(repo: &Repo, args: &[&str]) -> Vec<Option<String>> {
    let printed = repo.git(&[&["blame", "--line-porcelain"], args].concat());
    let is_id = |word: &&str| {
        matches!(word.len(), 40 | 64) && word.bytes().all(|byte| byte.is_ascii_hexdigit())
    };
    let words = printed.lines().filter_map(|line| line.split(' ').next());
    let ids = words.filter(is_id);
    ids.map(|id| {
        id.bytes()
            .any(|digit| digit != b'0')
            .then(|| id.to_string())
    })
    .collect()
}

/// A file whose lines come from three commits, of which one is linked to a session, one names one in its message, and one has
/// none. It had another name in the first. The last line is not committed.
struct History {
    repo: Repo,
    /// The commits, the oldest first.
    ids: [String; 3],
}

impl History {
    fn new(sandbox: &Sandbox, format: Format) -> History {
        let repo = sandbox.repo_with(format.name(), format);
        repo.write(OLD_FILE, "fn parse() {\n\tlet x = 1; // \u{1b}[31m\n}\n");
        let first = repo.commit("Add the parser");
        std::fs::remove_file(repo.dir.join(OLD_FILE)).unwrap();
        repo.write(
            FILE,
            "fn parse() {\n\tlet x = 1; // \u{1b}[31m\n\tlet y = 2;\n}\n",
        );
        let second = repo.commit(&format!("Move it\n\nAgent-Session: {CODEX}\n"));
        let all = "fn parse() {\n\tlet x = 1; // \u{1b}[31m\n\tlet y = 2;\n}\n// plain\n";
        repo.write(FILE, all);
        let third = repo.commit("Say something");
        repo.write(FILE, &format!("{all}// mine\n"));
        let history = History {
            repo,
            ids: [first, second, third],
        };
        history.record_in(&history.repo);
        history
    }

    /// Makes the register of a clone, with the link of the first commit.
    fn record_in(&self, repo: &Repo) {
        repo.register(&["init"]).ok();
        repo.store()
            .add_records(&[link_record(&self.ids[0], RUN_1, AT, EVIDENCE)]);
    }

    /// The first `count` lines of the text form.
    fn lines(&self, count: usize) -> Vec<String> {
        let [first, second, third] = &self.ids;
        let lines = [
            line(first, "1 my-agent", 1, 1, "fn parse() {"),
            line(first, "1 my-agent", 2, 1, "\tlet x = 1; // \\u{1b}[31m"),
            line(second, "~1", 3, 1, "\tlet y = 2;"),
            line(first, "1 my-agent", 4, 1, "}"),
            line(third, "-", 5, 1, "// plain"),
            line("", "-", 6, 1, "// mine"),
        ];
        lines[..count].to_vec()
    }

    fn hunks(&self, count: usize) -> Vec<Hunk<'_>> {
        let [first, second, third] = &self.ids;
        let hunks = [
            (1, 2, first.as_str(), 1, OLD_FILE),
            (3, 1, second, 3, FILE),
            (4, 1, first, 3, OLD_FILE),
            (5, 1, third, 5, FILE),
            (6, 1, "", 6, FILE),
        ];
        hunks[..count].to_vec()
    }

    fn commits(&self) -> [String; 3] {
        let [first, second, third] = &self.ids;
        [
            commit(first, "Add the parser", &[RUN_1], &[]),
            commit(second, "Move it", &[], &[CODEX]),
            commit(third, "Say something", &[], &[]),
        ]
    }

    /// The whole answers for the first `lines` lines, in `hunks` hunks.
    #[track_caller]
    fn check(&self, repo: &Repo, args: &[&str], rev: &str, lines: usize, hunks: usize) {
        let run = repo.register_watched(&[&["blame"], args].concat());
        let expected = self.lines(lines).concat() + "\n" + NAMED_NOTE;
        assert_eq!((run.ok().out(), run.err()), (expected, String::new()));
        let run = repo.register_watched(&[&["blame", "--json"], args].concat());
        let commits = self.commits();
        let commits: Vec<&str> = commits.iter().map(String::as_str).collect();
        let commits = &commits[..if lines == 4 { 2 } else { 3 }];
        assert_eq!(
            run.ok().out(),
            document(FILE, rev, &self.hunks(hunks), commits)
        );
    }
}

/// A sandbox for each Git and each format of the names of objects.
fn with_each(test: impl Fn(&Sandbox, Format)) {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            test(&Sandbox::plain(git), format);
        }
    });
}

// REQ-QUERY-003, REQ-QUERY-006, REQ-STORE-004, REQ-NFR-008, REQ-LINEAGE-002: a user would not find who wrote a line, or read a
// line that is not committed as somebody's.
#[test]
fn the_blame_of_a_file() {
    with_each(|sandbox, format| {
        let history = History::new(sandbox, format);
        let (repo, [first, second, third]) = (&history.repo, &history.ids);
        history.check(repo, &[FILE], "", 6, 5);
        history.check(repo, &["--", FILE], "", 6, 5);
        history.check(repo, &["HEAD", FILE], third, 5, 4);
        history.check(repo, &["main", "--", FILE], third, 5, 4);
        history.check(repo, &["HEAD~1", FILE], second, 4, 3);
        history.check(repo, &[&second[..10], FILE], second, 4, 3);

        // From a directory in it, by each of the names that the file has there.
        let below = repo.from_dir("src");
        let absolute = repo.dir.join(FILE);
        for name in [
            "parse.txt",
            "./parse.txt",
            "../src/parse.txt",
            text(&absolute),
        ] {
            history.check(&below, &[name], "", 6, 5);
            history.check(&below, &["HEAD", name], third, 5, 4);
        }

        // In another worktree of the repository, where nothing is changed.
        let topic = sandbox.worktree(repo, &format!("topic-{}", format.name()));
        history.check(&topic, &[FILE], "", 5, 4);
        history.check(&topic.from_dir("src"), &["HEAD", "parse.txt"], third, 5, 4);

        // Some of the lines, with the numbers that they have in the file.
        let all = history.lines(6);
        let run = repo.register(&["blame", "-L", "2,3", FILE]);
        let expected = format!("{}{}\n{NAMED_NOTE}", all[1], all[2]);
        assert_eq!(run.ok().out(), expected);
        let run = repo.register(&["blame", "--json", "-L", "2,3", FILE]);
        let commits = history.commits();
        let expected = document(
            FILE,
            "",
            &[(2, 1, first, 2, OLD_FILE), (3, 1, second, 3, FILE)],
            &[&commits[0], &commits[1]],
        );
        assert_eq!(run.ok().out(), expected);
        let run = repo.register(&["blame", "-L", "6,6", "-L", "1,1", FILE]);
        assert_eq!(run.ok().out(), format!("{}{}", all[0], all[5]));
        let run = repo.register(&["blame", "-L", "5,99", "HEAD", FILE]);
        assert_eq!(run.ok().out(), all[4]);

        // The old name, where the file had it.
        let run = repo.register(&["blame", first, OLD_FILE, "--json"]);
        let hunks = [(1, 3, first.as_str(), 1, OLD_FILE)];
        let expected = document(OLD_FILE, first, &hunks, &[&commits[0]]);
        assert_eq!(run.ok().out(), expected);
    });
}

// REQ-QUERY-003, REQ-STORE-003: a server has no working tree, so there is nothing to blame without a commit.
#[test]
fn a_bare_repository_needs_a_commit() {
    with_each(|sandbox, format| {
        let history = History::new(sandbox, format);
        let bare = sandbox.clone_of(&history.repo, "bare.git", &["--bare"]);
        history.record_in(&bare);
        for (dir, path) in [("", FILE), ("refs", FILE), ("", "./src//parse.txt")] {
            let bare = bare.from_dir(dir);
            history.check(&bare, &["HEAD", path], &history.ids[2], 5, 4);
        }
        // Git would look for the file in the directory of the repository.
        std::fs::write(bare.dir.join("description"), "x\n").unwrap();
        for path in [FILE, "description"] {
            bare.register_watched(&["blame", path])
                .refused(2)
                .says("there is no working tree here")
                .says("gitregister blame HEAD <file>");
        }
        for path in ["../x", "/src/parse.txt", "."] {
            bare.register(&["blame", "HEAD", path]).refused(2);
        }
        // The Git directory of another repository is no working tree either.
        let inside = history.repo.from_dir(".git");
        inside.register(&["blame", FILE]).refused(2);
    });
}

// REQ-QUERY-003, DECISIONS D52: a user who tells Git to pass over a commit would get two answers to who wrote a line.
#[test]
fn the_settings_of_the_user_apply() {
    with_each(|sandbox, format| {
        let repo = sandbox.repo_with(format.name(), format);
        repo.write("f.txt", "one two\nthree four\nfive six\n");
        let first = repo.commit("Words");
        repo.write("f.txt", "one two\nthree  four\nfive six\n");
        let second = repo.commit("Reformat");
        repo.register(&["init"]).ok();
        let ask = |expected: [&str; 3]| {
            for args in [&["f.txt"][..], &["HEAD", "f.txt"]] {
                let json = repo.register_watched(&[&["blame", "--json"], args].concat());
                let commits = commits_of(&json.ok().json());
                assert_eq!(commits, commits_by_git(&repo, args));
                assert_eq!(commits, expected.map(|id| Some(id.to_string())));
            }
        };
        ask([&first, &second, &first]);
        repo.write("ignored", &format!("{second}\n"));
        repo.git(&["config", "blame.ignoreRevsFile", "ignored"]);
        ask([&first, &first, &first]);
        // A run of lines is one hunk, also when Git marks only one of them as taken from an earlier commit.
        let json = repo.register(&["blame", "--json", "f.txt"]).json();
        assert_eq!(json.at("hunks").items().len(), 1);
        // What changes the output for people changes nothing here.
        let before = repo.register(&["blame", "f.txt"]).ok().out();
        for (key, value) in [
            ("blame.markIgnoredLines", "true"),
            ("blame.showEmail", "true"),
            ("blame.blankBoundary", "true"),
            ("blame.date", "relative"),
            ("blame.coloring", "highlightRecent"),
            ("color.ui", "always"),
            ("core.abbrev", "7"),
            ("core.quotePath", "false"),
            ("alias.blame", "!false"),
            ("core.pager", "false"),
        ] {
            repo.git(&["config", key, value]);
            assert_eq!(
                repo.register(&["blame", "f.txt"]).ok().out(),
                before,
                "{key}"
            );
        }
    });
}

/// A program that leaves a mark, and then does what it was given for.
fn marking(sandbox: &Sandbox, name: &str, does: &str) -> (String, std::path::PathBuf) {
    let (program, mark) = (sandbox.path(name), sandbox.path(&format!("{name}-ran")));
    script(&program, &format!("echo x >>'{}'\n{does}\n", text(&mark)));
    (text(&program).to_string(), mark)
}

// REQ-STORE-004, DECISIONS D54: a query would write objects and a ref into the repository, or start a program of the user
// that has nothing to do with it. `register_watched` compares every file of the Git directory, the index too, and every ref.
#[test]
fn a_blame_writes_nothing_and_starts_no_program() {
    with_each(|sandbox, format| {
        let history = History::new(sandbox, format);
        let repo = &history.repo;
        // Of the first commit all but the time of the file is as in the index, which a refresh would write.
        repo.write("readme.txt", "one\ntwo\n");
        let (converts, converted) = marking(sandbox, "convert", "cat \"$1\"");
        let (cleans, cleaned) = marking(sandbox, "clean", "cat");
        let (watches, watched) = marking(sandbox, "watch", "exit 1");
        repo.write(".git/info/attributes", "*.txt diff=x\n");
        for (key, value) in [
            ("diff.x.textconv", converts.as_str()),
            ("diff.x.cachetextconv", "true"),
            ("diff.x.command", &converts),
            ("filter.y.clean", &cleans),
            ("filter.y.required", "true"),
            ("core.fsmonitor", &watches),
        ] {
            repo.git(&["config", key, value]);
        }
        let check = |repo: &Repo| {
            history.check(repo, &[FILE], "", 6, 5);
            history.check(repo, &["HEAD", FILE], &history.ids[2], 5, 4);
        };
        check(repo);
        assert!(!converted.exists(), "the conversion ran");
        assert!(!watched.exists(), "the program of core.fsmonitor ran");
        assert_eq!(repo.git(&["for-each-ref", "refs/notes"]), "");

        // The user's filter makes of the file what is compared with the commits, so it is started without a commit alone.
        repo.write(".git/info/attributes", "*.txt filter=y diff=x\n");
        history.check(repo, &["HEAD", FILE], &history.ids[2], 5, 4);
        assert!(!cleaned.exists(), "the filter ran for a commit");
        history.check(repo, &[FILE], "", 6, 5);
        assert!(cleaned.exists(), "the filter did not run");
        assert!(!converted.exists() && !watched.exists());
    });
}

/// Stops the file-system daemon of one repository when a test ends, however it ends. Git asks the daemon of this directory
/// to end, and no other one hears it.
struct NoDaemon<'r>(&'r Repo);

impl Drop for NoDaemon<'_> {
    fn drop(&mut self) {
        // An old Git does not have it, and mostly there is none.
        self.0.git_run(&["fsmonitor--daemon", "stop"]);
    }
}

// REQ-STORE-004, ARCHITECTURE §5.7: a query would leave a program running that watches the user's files.
#[test]
fn a_blame_starts_no_daemon() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let history = History::new(&sandbox, Format::Sha1);
        let repo = &history.repo;
        let _daemon = NoDaemon(repo);
        repo.git(&["config", "core.fsmonitor", "true"]);
        history.check(repo, &[FILE], "", 6, 5);
        history.check(repo, &["HEAD", FILE], &history.ids[2], 5, 4);
        let left = std::fs::read_dir(repo.git_dir()).unwrap();
        let left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let left: Vec<String> = left.filter(|name| name.contains("fsmonitor")).collect();
        assert!(left.is_empty(), "{left:?}");
        let status = repo.git_run(&["fsmonitor--daemon", "status"]);
        assert_ne!(status.status, Some(0), "{}", status.describe());
    });
}

/// Waits for a program that must not wait for a pipe. When it does, somebody opens the pipe, so that nothing stays behind.
#[track_caller]
fn wait_with_pipe(mut started: Started, pipe: &Path) -> Run {
    let start = Instant::now();
    while !started.has_ended() {
        if start.elapsed() > Duration::from_secs(60) {
            // Git has it open for reading, or waits until somebody writes.
            drop(std::fs::File::options().write(true).open(pipe));
            let run = started.wait();
            panic!("it waited for the pipe\n{}", run.describe());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    started.wait()
}

// REQ-QUERY-003, ARCHITECTURE §5.7: a query would never end. Git reads the mailmap for names that are not shown.
#[test]
fn a_pipe_as_the_mailmap_is_not_read() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let history = History::new(&sandbox, Format::Sha1);
        let repo = &history.repo;
        let pipe = sandbox.path("pipe");
        let mut make = repo.env.command("mkfifo", &repo.dir);
        make.arg(&pipe);
        Started::new(make, b"").wait().ok();
        repo.git(&["config", "mailmap.file", text(&pipe)]);
        for args in [&["blame", FILE][..], &["blame", "HEAD", FILE]] {
            let run = wait_with_pipe(repo.start(args), &pipe);
            run.ok().says("fn parse() {");
        }
    });
}

// REQ-NFR-009: a user would take the oldest commit of a shallow clone for the one that wrote a line.
#[test]
fn a_shallow_clone_says_where_its_history_ends() {
    with_each(|sandbox, format| {
        let history = History::new(sandbox, format);
        let repo = sandbox.clone_of(&history.repo, "shallow", &["--depth=1"]);
        repo.register(&["init"]).ok();
        let oldest = repo.head();
        let whole = std::fs::read_to_string(repo.dir.join(FILE)).unwrap();
        repo.write(FILE, &format!("{whole}// new\n"));
        let new = repo.commit("New");
        let is_cut = |args: &[&str]| {
            let json = repo.register_watched(&[&["blame", "--json"], args].concat());
            json.ok().json().at("historyIsCut").canonical() == "true"
        };
        // Whether the user wants to see a first commit as such in `git blame` changes nothing.
        for show_root in ["false", "true"] {
            repo.git(&["config", "blame.showRoot", show_root]);
            let run = repo.register(&["blame", "-L", "5,6", FILE]);
            let old = line(&oldest, "-", 5, 1, "// plain");
            let last = line(&new, "-", 6, 1, "// new");
            assert_eq!(run.ok().out(), format!("{old}{last}\n{SHALLOW_NOTE}"));
            assert_eq!(
                repo.register(&["blame", "-L", "6,6", FILE]).ok().out(),
                last
            );
            assert!(is_cut(&[FILE]) && is_cut(&["HEAD~1", FILE]));
            assert!(!is_cut(&["-L", "6,6", FILE]));
            // A first commit in a whole clone has nothing before it.
            let first = ["blame", "--json", "readme.txt"];
            let json = history.repo.register(&first).ok().json();
            assert_eq!(json.at("historyIsCut").canonical(), "false");
        }
    });
}

/// How many objects of its history a clone lacks.
fn missing(repo: &Repo) -> usize {
    repo.git(&["rev-list", "--objects", "--all", "--missing=print"])
        .matches('?')
        .count()
}

const PARTIAL: &str = "This is a partial clone: if it lacks a version of the file, 'git blame' with the same arguments fetches it.";

// REQ-NFR-009, REQ-PRIV-001, ARCHITECTURE §7.3: a query would make Git contact the remote, or say that there is no such file.
#[test]
fn a_partial_clone_is_not_completed_by_a_blame() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let history = History::new(&sandbox, Format::Sha1);
        // The remote is there and would answer.
        let repo = sandbox.clone_of(&history.repo, "partial", &["--filter=blob:none"]);
        history.record_in(&repo);
        let blob = |name: &str| {
            let name = format!("{name}:{FILE}");
            history.repo.git(&["rev-parse", &name])[..12].to_string()
        };
        let before = missing(&repo);
        assert!(before > 0, "the clone has every object");
        if git.is_some() {
            for args in [&["blame", FILE][..], &["blame", "HEAD", "src/main.txt"]] {
                let run = repo.register_watched(args);
                run.refused(2).says("a file cannot be blamed here: this is a partial clone, and Git 2.34 would fetch what it lacks. Install Git 2.45 or later.");
            }
            assert_eq!(missing(&repo), before, "objects were fetched");
            return;
        }
        // Of this file every version is here.
        let run = repo.register_watched(&["blame", "src/main.txt"]);
        run.ok().says(") fn main\n");
        for args in [&["blame", FILE][..], &["blame", "HEAD", FILE]] {
            let run = repo.register_watched(args);
            run.refused(2).says(&format!(
                "this partial clone lacks 1 version of '{FILE}', without which it cannot be blamed: {}. 'git blame' with the same arguments fetches it. Then run the command again. Git says: fatal: ",
                blob("HEAD~1")
            ));
        }
        // Here Git itself says that there is no such path.
        let run = repo.register_watched(&["blame", "HEAD~1", FILE]);
        run.refused(2).says("lacks 1 version").says(&blob("HEAD~1"));
        // The version that is missing has another name.
        let run = repo.register_watched(&["blame", "HEAD~2", OLD_FILE]);
        run.refused(2)
            .says(&format!("lacks 1 version of '{OLD_FILE}'"));
        // A name is no pattern, which would find versions of other files.
        for name in ["nope", "src/*.txt", ":(glob)src/**"] {
            let run = repo.register_watched(&["blame", "HEAD", name]);
            run.refused(2)
                .says(&format!(
                    "gitregister: Git cannot blame '{name}'. {PARTIAL} Git says: fatal: no such path {name} in {}\n",
                    repo.head()
                ));
        }
        let run = repo.register_watched(&["blame", "--json", FILE]);
        assert!(run.status(2).json().at("error").text().contains("lacks 1"));
        assert_eq!(missing(&repo), before, "objects were fetched");

        // Of the version that is missing now only an older commit knows, by another name. Git's words sound as if somebody had
        // tried to fetch it.
        repo.git(&["cat-file", "blob", &format!("HEAD~1:{FILE}")]);
        let before = missing(&repo);
        let run = repo.register_watched(&["blame", FILE]);
        run.refused(2)
            .says(&format!(
                "Git cannot blame '{FILE}'. {PARTIAL} Git says: fatal: "
            ))
            .hides("lacks 1 version");
        assert_eq!(missing(&repo), before, "objects were fetched");

        let bare = ["--filter=tree:0", "--bare"];
        let bare = sandbox.clone_of(&history.repo, "no-trees", &bare);
        history.record_in(&bare);
        let packs = || {
            std::fs::read_dir(bare.dir.join("objects/pack"))
                .unwrap()
                .count()
        };
        let before = packs();
        let run = bare.register(&["blame", "HEAD", FILE]);
        run.refused(2)
            .says("this partial clone lacks directories of the history")
            .says(" Git says: ");
        assert_eq!(packs(), before, "objects were fetched");
        // And what Git is told to do then works.
        repo.git(&["blame", FILE]);
        history.record_in(&repo);
        repo.register(&["blame", FILE]).ok();
    });
}

// REQ-QUERY-003, REQ-NFR-008, ARCHITECTURE §5.7 and §7.1: a line has no largest length, and a subject is cut (FORMATS §8).
#[test]
fn a_long_subject_and_a_long_line() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let (subject, long) = ("s".repeat(20_000), "long ".repeat(40_000) + "end");
        repo.write("f.txt", "one\n");
        let first = repo.commit(&subject);
        repo.write("f.txt", &format!("one\n{long}\n"));
        let second = repo.commit("Second");
        repo.register(&["init"]).ok();
        let run = repo.register(&["blame", "f.txt"]);
        let expected = line(&first, "-", 1, 1, "one") + &line(&second, "-", 2, 1, &long);
        assert!(run.ok().out() == expected);
        let kept = quote(&subject[..4_096]);
        let cut = commit(&first, &subject[..4_096], &[], &[]);
        let is_cut = format!("\"subject\":{kept},\"subjectIsCut\":true,");
        let cut = cut.replace(&format!("\"subject\":{kept},"), &is_cut);
        assert!(cut.contains(&is_cut));
        let commits = [cut, commit(&second, "Second", &[], &[])];
        let hunks = [
            (1, 1, first.as_str(), 1, "f.txt"),
            (2, 1, &second, 2, "f.txt"),
        ];
        let run = repo.register(&["blame", "f.txt", "--json"]);
        let expected = document("f.txt", "", &hunks, &[&commits[0], &commits[1]]);
        assert!(run.ok().out() == expected);
        let run = repo.register(&["show", &first]);
        let heading = format!("{}  {}…\n", &first[..12], &subject[..4_096]);
        assert!(run.ok().out().starts_with(&heading));
    });
}

/// Runs a plumbing command of Git with this on its standard input, and gives the ID that it prints.
fn made(repo: &Repo, args: &[&str], input: &[u8]) -> String {
    let mut command = repo.env.command("git", &repo.dir);
    command.args(args);
    let run = Started::new(command, input).wait();
    run.ok().out().trim_end().to_string()
}

// REQ-NFR-008, FORMATS §8: a repository can have a name of any length, and a document that repeats it for each line would take all
// the memory there is.
#[test]
fn a_long_name_in_many_hunks() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let (name, count) = ("n".repeat(100_000), 200);
        // The old lines are most of the new file, or Git would not take it for the same one.
        let old: String = (1..=count)
            .map(|number| format!("old line {number}\n"))
            .collect();
        let new = old.replace('\n', "\nnew\n");
        let commit = |name: &str, content: &str, parent: &str| {
            let blob = made(&repo, &["hash-object", "-w", "--stdin"], content.as_bytes());
            let entry = format!("100644 blob {blob}\t{name}\n");
            let tree = made(&repo, &["mktree"], entry.as_bytes());
            repo.git(&["commit-tree", "-m", "Lines", "-p", parent, &tree])
        };
        let first = commit(&name, &old, "HEAD");
        let second = commit("f", &new, &first);
        repo.git(&["reset", "-q", "--hard", &second]);
        repo.register(&["init"]).ok();
        let run = repo.register_watched(&["blame", "f"]);
        let expected = (1..=count).map(|number| {
            line(
                &first,
                "-",
                2 * number - 1,
                3,
                &format!("old line {number}"),
            ) + &line(&second, "-", 2 * number, 3, "new")
        });
        assert_eq!(run.ok().out(), expected.collect::<String>());
        let run = repo.register_watched(&["blame", "f", "--json"]);
        let error = run.status(2).json().at("error").text().to_string();
        assert!(error.contains("more than 16 MiB") && error.contains("'git blame --porcelain'"));
        let run = repo.register_watched(&["blame", "f", "--json", "-L", "1,300"]);
        assert_eq!(run.ok().json().at("hunks").items().len(), 300);
    });
}

// REQ-NFR-008: a file, its name and a subject would steer the terminal of whoever asks about a line.
#[test]
fn everything_but_a_tab_is_escaped() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    let name = "a\t\u{1b}[2J \"é\u{202e}.txt";
    std::fs::write(
        repo.dir.join(name),
        b"\ta\tb\x1b[31mred\r\n\xff\xfe\0\x07\n\xc2\x9b1m\xe2\x80\xae\nno end",
    )
    .unwrap();
    let id = repo.commit("Red \u{1b}[31m");
    let run = repo.register_watched(&["blame", name]);
    let shown = [
        "\ta\tb\\u{1b}[31mred\\u{d}",
        "\u{fffd}\u{fffd}\\u{0}\\u{7}",
        "\\u{9b}1m\\u{202e}",
        "no end",
    ];
    let lines = shown.iter().zip(1..);
    let expected: String = lines
        .map(|(text, number)| line(&id, "-", number, 1, text))
        .collect();
    assert_eq!(run.ok().out(), expected);
    let run = repo.register_watched(&["blame", name, "--json"]);
    run.ok().is_safe_for_a_terminal();
    assert_eq!(run.json().at("path").text(), name);
    assert_eq!(run.json().at("hunks.0").get("originalPath"), None);
    let run = repo.register(&["blame", "\u{1b}[2J.txt"]);
    run.refused(2).is_safe_for_a_terminal();
}

// REQ-QUERY-003: numbers stand below each other, and a file without lines has none.
#[test]
fn the_numbers_of_the_lines() {
    let sandbox = Sandbox::new();
    let repo = sandbox.registered("code");
    repo.write("empty", "");
    let twelve: String = (1..=12).map(|number| format!("{number}\n")).collect();
    repo.write("twelve", &twelve);
    let id = repo.commit("Files");
    assert_eq!(repo.register(&["blame", "empty"]).ok().out(), "");
    let run = repo.register(&["blame", "empty", "--json"]);
    assert_eq!(run.ok().out(), document("empty", "", &[], &[]));
    let out = repo.register(&["blame", "twelve"]).ok().out();
    let lines = (1..=12).map(|number| line(&id, "-", number, 2, &number.to_string()));
    assert_eq!(out, lines.collect::<String>());
    // A file that is added and not committed has no commit at all.
    repo.write("added", "x\n");
    repo.git(&["add", "added"]);
    assert_eq!(
        repo.register(&["blame", "added"]).ok().out(),
        line("", "-", 1, 1, "x")
    );
    let run = repo.register(&["blame", "added", "--json"]);
    let hunks = [(1, 1, "", 1, "added")];
    assert_eq!(run.ok().out(), document("added", "", &hunks, &[]));
}

// REQ-INST-005, REQ-QUERY-003: a user would not know what is wrong, or a mistake would run something else.
#[test]
fn what_cannot_be_blamed_is_said() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let history = History::new(&sandbox, Format::Sha1);
        let repo = &history.repo;
        repo.write("new.txt", "not added\n");
        std::fs::remove_file(repo.dir.join("src/main.txt")).unwrap();
        let help = "Run 'gitregister help blame'.";
        let nowhere = "ab".repeat(20);
        // What Git says, without a guess of ours.
        for (args, says) in [
            (&["new.txt"][..], "no such path 'new.txt' in HEAD"),
            (
                &["HEAD", "new.txt"],
                &format!("no such path new.txt in {}", repo.head()),
            ),
            (&["src"], "no such path 'src' in HEAD"),
            (
                &["HEAD", "src"],
                &format!("no such path src in {}", repo.head()),
            ),
            (&["nope.txt"], "no such path 'nope.txt' in HEAD"),
            (&["*.txt"], "no such path '*.txt' in HEAD"),
            (&["-L", "7,9", FILE], "file src/parse.txt has only 6 lines"),
            (&["-L", "0,3", FILE], "-L invalid line number: 0"),
            (&["-L", "3,0", FILE], "-L invalid line number: 0"),
        ] {
            let run = repo.register_watched(&[&["blame"], args].concat());
            let file = args.last().unwrap();
            assert_eq!(
                run.refused(2).err(),
                format!("gitregister: Git cannot blame '{file}'. Git says: fatal: {says}\n")
            );
        }
        // It warns of a setting first, and the cause comes after that (ARCHITECTURE §5.7).
        repo.git(&["config", "blame.coloring", "bad"]);
        repo.write("one.txt", "one\n");
        repo.commit("One line");
        let run = repo.register_watched(&["blame", "-L", "7,9", "one.txt"]);
        assert_eq!(
            run.refused(2).err(),
            "gitregister: Git cannot blame 'one.txt'. Git says: fatal: file one.txt has only 1 line\n"
        );
        repo.git(&["config", "--unset", "blame.coloring"]);
        repo.git(&["reset", "-q", "--soft", "HEAD~1"]);
        repo.git(&["reset", "-q"]);
        for (value, says) in [
            ("nofile", "could not open object name list: nofile"),
            ("new.txt", "invalid object name: not added"),
        ] {
            repo.git(&["config", "blame.ignoreRevsFile", value]);
            let run = repo.register_watched(&["blame", FILE]);
            run.refused(2).says(&format!(
                "Git cannot blame '{FILE}'. Git says: fatal: {says}\n"
            ));
        }
        repo.git(&["config", "--unset", "blame.ignoreRevsFile"]);
        let cases: [(&[&str], &str); 12] = [
            (&["src/main.txt"], "Git says: fatal: "),
            (&["HEAD~3", FILE], "Git says: fatal: "),
            (&["../x"], "is not in this repository"),
            (&["/"], "is not in this repository"),
            (&["."], "is a directory"),
            (&["nope", FILE], "'nope' names no commit"),
            (&["HEAD:src", FILE], "names no commit"),
            (&["HEAD~1..HEAD", FILE], "names no commit"),
            (&[&nowhere, FILE], "is not in this clone"),
            (&["-L", "2", FILE], help),
            (&["-L", "2,+1", FILE], help),
            (&["-L", ":fn:x", FILE], help),
        ];
        for (args, says) in cases {
            let run = repo.register_watched(&[&["blame"], args].concat());
            run.refused(2).says(says);
        }
        for args in [
            &["blame"][..],
            &["blame", "a", "b", "c"],
            &["blame", "-w", FILE],
            &["blame", "-L1,2", FILE],
            &["blame", "--contents", "x", FILE],
            &["blame", "--", "--contents=x", "a", FILE],
        ] {
            repo.register_watched(args)
                .refused(2)
                .says("gitregister help");
        }
        // What stands after `--` is no option.
        let run = repo.register_watched(&["blame", "--", "--contents=x", FILE]);
        run.refused(2).says("'--contents=x' names no commit");
        // It is there in the commit, and no longer in the working tree.
        repo.register(&["blame", "HEAD", "src/main.txt"]).ok();
        // Names that Git would take for a pattern or an option in another place.
        for name in ["*.x", ":(top)x", "-n", "~", ":!q"] {
            repo.write(name, "x\n");
            repo.git(&["add", "--", &format!("./{name}")]);
            let run = repo.register_watched(&["blame", "--", name]);
            assert_eq!(run.ok().out(), line("", "-", 1, 1, "x"), "{name}");
        }

        let empty = sandbox.empty_repo("empty", Format::Sha1);
        empty.register(&["init"]).ok();
        empty.write("f", "x\n");
        empty.git(&["add", "f"]);
        let run = empty.register_watched(&["blame", "f"]);
        run.refused(2).says("there is no commit on this branch yet");
    });
}

// REQ-NFR-009: a version of a file that a damaged clone lacks ends the command, with a word on it.
#[test]
fn a_lost_version_of_a_file() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let history = History::new(&sandbox, Format::Sha1);
        let repo = &history.repo;
        let blob = repo.git(&["rev-parse", &format!("HEAD~1:{FILE}")]);
        let object = repo.git_dir().join("objects").join(&blob[..2]);
        std::fs::remove_file(object.join(&blob[2..])).unwrap();
        repo.register(&["blame", FILE]).refused(2).says(&format!(
            "Git cannot blame '{FILE}'. Git says: fatal: Cannot read blob {blob} for path {FILE}\n"
        ));
        repo.register(&["blame", "-L", "6,6", FILE]);
    });
}

// REQ-QUERY-003, REQ-INST-005, ARCHITECTURE §5.7: a user who compares this with `git blame` would not know why it differs.
#[test]
fn what_differs_from_git_blame_is_in_the_help() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let history = History::new(&sandbox, Format::Sha1);
        let repo = &history.repo;
        let help = repo.register(&["help", "blame"]).ok().out();
        let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
        for says in [
            "as your configuration files have them: a setting for one call ('git -c …') does not count",
            "it does not follow objects that 'git replace' replaced",
            "info/grafts",
        ] {
            assert!(help.contains(says), "{help}");
        }
        let args = ["blame", "HEAD", FILE];
        let before = repo.register(&args).ok().out();
        let by_git = repo.git(&args);
        let once = [
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "blame.ignoreRevsFile"),
            ("GIT_CONFIG_VALUE_0", "nofile"),
        ];
        let run = repo.env.register_with(&repo.dir, &args, &once);
        assert_eq!(run.ok().out(), before);
        let log = ["log", "--json"];
        let range = repo.register(&log).ok().out();
        // The last commit as if it had no parent, first with grafts and then with a replacement.
        let grafts = repo.git_dir().join("info/grafts");
        std::fs::create_dir_all(grafts.parent().unwrap()).unwrap();
        std::fs::write(&grafts, format!("{}\n", repo.git(&["rev-parse", "HEAD"]))).unwrap();
        assert_ne!(repo.git(&args), by_git);
        assert_eq!(repo.register(&args).ok().out(), before);
        assert_eq!(repo.register(&log).ok().out(), range);
        std::fs::remove_file(grafts).unwrap();
        repo.git(&["replace", "--graft", "HEAD"]);
        assert_eq!(repo.register(&log).ok().out(), range);
        assert_ne!(repo.git(&args), by_git);
        assert_eq!(repo.register(&args).ok().out(), before);
    });
}

/// Puts a program in the place of Git that answers a blame itself.
fn instead_of_blame(sandbox: &Sandbox, answer: &str) {
    let path = std::env::var_os("PATH").expect("the caller has a PATH");
    let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = git.into_iter().find(|git| git.is_file()).unwrap();
    let body = format!(
        "case \"$*\" in *' blame --porcelain '*) {answer};; *) exec '{}' \"$@\";; esac\n",
        text(&git)
    );
    script(&sandbox.env.bin().join("git"), &body);
}

// REQ-QUERY-003, ARCHITECTURE §7.2: another Git could print something else, or more than there is memory for.
#[test]
fn an_answer_that_cannot_be_read() {
    let sandbox = Sandbox::new();
    let history = History::new(&sandbox, Format::Sha1);
    let repo = &history.repo;
    instead_of_blame(&sandbox, "echo what");
    let run = repo.register(&["blame", FILE]);
    let version = repo.git(&["--version"]);
    let version = version.trim_start_matches("git version ");
    let short: Vec<&str> = version.split('.').take(2).collect();
    run.refused(2).says(&format!(
        "'git blame' of Git {} gave an answer that gitregister does not understand (line 1",
        short.join(".")
    ));
    // A byte more than 256 MiB.
    instead_of_blame(&sandbox, "head -c 268435457 /dev/zero");
    let run = repo.register(&["blame", FILE]);
    run.refused(2)
        .says("is too large to be read at once")
        .says("-L");
}
