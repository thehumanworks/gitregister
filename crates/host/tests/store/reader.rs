//! The Git that stays open for questions about objects, with the Git on `PATH` and with the oldest one that is supported if
//! a test run names it (REQ-NFR-005, REQ-STORE-007).

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use register_host::{Host, HostError, Layout, Limits, Locked, Mode, Output, RealHost, Repo, Store};

use crate::make::{adding, link, redacted, session, snapshot};
use crate::plant::{self, git_with};
use crate::running::{Running, wait_until_gone};
use crate::support::{plain_env, put_program};
use crate::{FORMATS, Fixture, moves};

/// The variable that names a second `git` program.
const OLD_GIT: &str = "GITREGISTER_TEST_OLD_GIT";

const PATH: &str = "GITREGISTER_TEST_PATH";
const PLACE: &str = "GITREGISTER_TEST_PLACE";
const NAME: &str = "GITREGISTER_TEST_NAME";

pub const FACTS: [&str; 3] = ["cat-file", "--batch-check", "--buffer"];
pub const CONTENT: [&str; 3] = ["cat-file", "--batch", "--buffer"];

/// The Git on the path, and the old one if there is one to test with.
pub fn gits() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap();
    let git = std::env::split_paths(&path).map(|dir| dir.join("git"));
    let git = git.into_iter().find(|git| git.is_file()).unwrap();
    let old = std::env::var_os(OLD_GIT).map(PathBuf::from);
    [git].into_iter().chain(old).collect()
}

/// A register whose Git writes down the number of its process and its arguments when it starts, and once more when a reader
/// is still running then.
pub struct Noted {
    pub fixture: Fixture,
    pub path: String,
    log: String,
    has_one_reader: bool,
}

impl Noted {
    pub fn new(object_format: &str, git: &Path) -> Noted {
        let fixture = Fixture::new(object_format);
        let (bin, log) = (fixture.dir.at("noted"), fixture.dir.at("started"));
        let script = format!(
            "#!/bin/sh
            readers=$(sed -n 's/^\\([0-9]*\\) .* cat-file --batch.*/\\1/p' '{log}' 2> /dev/null)
            for reader in $readers; do
                kill -s 0 $reader 2> /dev/null && {{ echo \"$*\" >> '{log}.beside'; break; }}
            done
            echo \"$$ $*\" >> '{log}'
            exec '{}' \"$@\"
            ",
            git.display()
        );
        put_program(format!("{bin}/git"), script, 0o755);
        Noted {
            path: format!("{bin}:{}", std::env::var("PATH").unwrap()),
            fixture,
            log,
            has_one_reader: git == gits()[0],
        }
    }

    pub fn host(&self) -> RealHost {
        host_with(&self.fixture.code, &self.path)
    }

    fn layout(&self) -> &Layout {
        &self.fixture.layout
    }

    pub fn store(&self) -> String {
        self.fixture.layout.store()
    }

    /// The numbers of the readers that were started, with what they were asked for on the command line.
    fn readers(&self) -> Vec<(String, String)> {
        let started = fs::read_to_string(&self.log).unwrap_or_default();
        let lines = started.lines().filter_map(|line| {
            let (number, words) = line.split_once(' ')?;
            let (_, words) = words.split_once(" cat-file ")?;
            Some((number.to_string(), words.to_string()))
        });
        lines.collect()
    }

    /// The commands that were started, and those of them that were while a reader was running.
    pub fn started(&self) -> [Vec<String>; 2] {
        let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
        let all = read(&self.log);
        let all = all.lines().filter_map(|line| line.split_once(' '));
        let beside = read(&format!("{}.beside", self.log));
        [
            all.map(|(_, words)| words.to_string()).collect(),
            beside.lines().map(str::to_string).collect(),
        ]
    }

    pub fn blob(&self, content: &str) -> String {
        plant::object(&self.store(), "blob", content.as_bytes())
    }
}

pub fn host_with(code: &str, path: &str) -> RealHost {
    let mut env = plain_env(Path::new("/dev/null"));
    env.retain(|(name, _)| name != "PATH");
    env.push(("PATH".into(), path.into()));
    RealHost::new(code.into(), env, "/bin/sh".into(), Mode::Background)
}

fn ask(host: &mut RealHost, question: [&str; 3], names: &str) -> Result<Output, HostError> {
    host.git(Repo::Store, &question, names.as_bytes())
}

/// The answer to a question that Git answers whole.
pub fn answer(host: &mut RealHost, question: [&str; 3], names: &str) -> String {
    let output = ask(host, question, names).unwrap();
    assert_eq!((output.status, output.stderr), (0, Vec::new()));
    String::from_utf8(output.stdout).unwrap()
}

/// Whether there is a process with this number.
fn is_running(number: &str) -> bool {
    let kill = format!("kill -s 0 {number} 2> /dev/null");
    let done = Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", &kill])
        .status();
    done.unwrap().success()
}

/// What the command itself prints. The input is too small to fill a pipe.
fn printed(store: &str, args: &[&str], input: &str) -> Vec<u8> {
    let mut child = Command::new("git")
        .envs([crate::support::ceiling()])
        .args(args)
        .current_dir(store)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    output.stdout
}

// REQ-NFR-005: the answers are those of the two commands with the same input, for every kind of name, and one process gives
// all of them. An old Git needs two.
#[test]
fn a_reader_answers_like_the_commands_that_it_stands_for() {
    for git in gits() {
        for format in FORMATS {
            let noted = Noted::new(format, &git);
            let store = noted.store();
            let files = [
                plant::file("a/b", "text\nwith lines\n"),
                plant::file("c", ""),
            ];
            let commit = plant::commit(&store, &files);
            plant::point(&store, "refs/register/ledger", commit.as_str());
            let commit = commit.as_str();
            let blob = noted.blob("\n5\n");
            let names = [
                commit.to_string(),
                format!("{commit}^{{tree}}"),
                format!("{commit}:a/b"),
                format!("{commit}:a"),
                format!("{commit}:c"),
                format!("{commit}:no file"),
                "refs/register/ledger:a/b".to_string(),
                "refs/register/none:a/b".to_string(),
                "0".repeat(commit.len()),
                blob.clone(),
                blob,
                String::new(),
                "--batch".to_string(),
                "flush".to_string(),
                " x ".to_string(),
            ];
            let mut host = noted.host();
            // Together, and each by itself. The last line of an input can lack its line feed.
            let together = names.join("\n");
            let alone = names.iter().map(|name| format!("{name}\n"));
            for input in [together.clone(), format!("{together}\n")]
                .into_iter()
                .chain(alone)
            {
                for (question, option) in [(FACTS, "--batch-check"), (CONTENT, "--batch")] {
                    let answer = ask(&mut host, question, &input).unwrap();
                    let expected = printed(&store, &["cat-file", option], &input);
                    assert_eq!((answer.status, answer.stdout), (0, expected), "{input}");
                }
            }
            assert_eq!(answer(&mut host, FACTS, ""), "");
            let started: Vec<String> = noted.readers().into_iter().map(|(_, args)| args).collect();
            let expected: &[&str] = match noted.has_one_reader {
                true => &["--batch-command --buffer"],
                false => &["--batch-check", "--batch"],
            };
            assert_eq!(started, expected);
        }
    }
}

// REQ-NFR-005, REQ-NFR-008: many names at once are more than a pipe takes, and so are their answers, and neither side waits
// for the other for ever.
#[test]
fn a_question_and_its_answer_can_be_larger_than_a_pipe() {
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        let large = noted.blob(&"0123456789abcde\n".repeat(200_000));
        let mut host = noted.host();
        let names = format!("{large}\n").repeat(30_000);
        let facts = answer(&mut host, FACTS, &names);
        assert_eq!(facts, format!("{large} blob 3200000\n").repeat(30_000));
        let content = answer(&mut host, CONTENT, &format!("{large}\n").repeat(3));
        assert_eq!(content.len(), 3 * (3_200_000 + 1 + large.len() + 14));
        // The answers are 256 MiB and more. The reader is ended, and the next question gets a new one.
        let error = ask(&mut host, CONTENT, &format!("{large}\n").repeat(84)).unwrap_err();
        assert!(matches!(error, HostError::OutputTooLarge { .. }), "{error}");
        assert_eq!(
            answer(&mut host, FACTS, &large),
            format!("{large} blob 3200000\n")
        );
        let ended = noted.readers();
        let of_content = |args: &str| args != "--batch-check";
        let ended = ended.iter().find(|(_, args)| of_content(args)).unwrap();
        wait_until_gone("the reader ends", "0", &[&ended.0]);
    }
}

// REQ-STORE-007, REQ-NFR-005: what somebody wrote after a reader began is found by the next question, also what it said is
// missing, whether it is in a file of its own or in a pack, and where a ref points to is looked up again. What `gc` packs
// and removes meanwhile is found as well.
#[test]
fn an_open_reader_sees_what_is_written_later() {
    for git in gits() {
        for format in FORMATS {
            let noted = Noted::new(format, &git);
            let store = noted.store();
            let mut host = noted.host();
            let first = noted.blob("first");
            assert_eq!(
                answer(&mut host, CONTENT, &first),
                format!("{first} blob 5\nfirst\n")
            );
            assert_eq!(
                answer(&mut host, FACTS, &first),
                format!("{first} blob 5\n")
            );

            // The IDs are made elsewhere, so that the reader is asked before the objects are there.
            let elsewhere = Fixture::new(format);
            let elsewhere = elsewhere.layout.store();
            for (text, is_packed) in [("loose", false), ("packed", true)] {
                let id = plant::object(&elsewhere, "blob", text.as_bytes());
                assert_eq!(answer(&mut host, FACTS, &id), format!("{id} missing\n"));
                assert_eq!(answer(&mut host, CONTENT, &id), format!("{id} missing\n"));
                noted.blob(text);
                if is_packed {
                    plant::pack(&store, &id);
                }
                let expected = format!("{id} blob {}\n", text.len());
                assert_eq!(answer(&mut host, FACTS, &id), expected);
                assert_eq!(
                    answer(&mut host, CONTENT, &id),
                    format!("{expected}{text}\n")
                );
            }

            let ledger = "refs/register/ledger";
            assert_eq!(
                answer(&mut host, FACTS, ledger),
                format!("{ledger} missing\n")
            );
            let mut last = String::new();
            for (number, is_packed) in [(1, false), (2, false), (3, true), (4, true), (5, false)] {
                let files = [plant::file("number", number.to_string())];
                last = plant::commit(&store, &files).as_str().to_string();
                plant::point(&store, ledger, &last);
                if is_packed {
                    git_with(&store, &["pack-refs", "--all"], b"");
                }
                let line = answer(&mut host, FACTS, ledger);
                assert!(line.starts_with(&last), "{number}: {line}");
                let content = answer(&mut host, CONTENT, &format!("{ledger}:number"));
                assert!(
                    content.ends_with(&format!(" blob 1\n{number}\n")),
                    "{content}"
                );
            }
            git_with(&store, &["repack", "-a", "-d", "-q"], b"");
            git_with(&store, &["prune", "--expire=now"], b"");
            let content = answer(&mut host, CONTENT, &format!("{last}:number"));
            assert!(content.ends_with("\n5\n"));
            assert_eq!(
                answer(&mut host, FACTS, &first),
                format!("{first} missing\n")
            );
            let count = if noted.has_one_reader { 1 } else { 2 };
            assert_eq!(noted.readers().len(), count);
        }
    }
}

// REQ-STORE-007: the same with the writer of this program, on one host. Nobody has to end a reader after a write.
#[test]
fn a_store_that_writes_reads_what_it_wrote() {
    for git in gits() {
        let mut noted = Noted::new("sha1", &git);
        let mut host = noted.host();
        let layout = noted.layout().clone();
        let mut head = None;
        for number in 0..4 {
            let of = session(number);
            let text = redacted(&format!("text {number}\n"));
            let mut store = Store::new(&mut host, &layout, Limits::default());
            assert!(store.read_session(&of).unwrap().is_none());
            let mut plan = adding(head, vec![link(number, number, 0)]);
            plan.replace_session(&of, None, vec![snapshot(&of, 1, &text)])
                .unwrap();
            let moved = moves(store.apply(&plan, Locked::Unsupported));
            let new = moved.ledger.unwrap();
            assert_eq!(store.read_ledger(&new).unwrap().len() as u64, number + 1);
            let read = store.read_session_content(&of, None).unwrap().unwrap();
            assert_eq!(read.tree().snapshots().len(), 1);
            if number == 2 {
                store.pack(Locked::Unsupported).unwrap();
            }
            head = Some(new);
        }
        assert_eq!(noted.fixture.head(), head);
    }
}

// REQ-STORE-007: no reader is open while this program writes, so what comes after a write never has to wait for one or
// ask one that began before it. One that had nothing to do ends by itself and not by a signal.
#[test]
fn a_write_ends_the_reader_first() {
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        let blob = noted.blob("x");
        let mut host = noted.host();
        for args in [
            &["update-ref", "--stdin"][..],
            &["gc", "--quiet"],
            &["fast-import", "--quiet"],
        ] {
            answer(&mut host, FACTS, &blob);
            answer(&mut host, CONTENT, &blob);
            let (last, _) = noted.readers().pop().unwrap();
            // A command that only reads leaves it open.
            host.git(Repo::Store, &["for-each-ref"], b"").unwrap();
            assert!(is_running(&last));
            let done = host.git(Repo::Store, args, b"").unwrap();
            assert_eq!(done.status, 0, "{args:?}");
            assert!(!noted.readers().iter().any(|(number, _)| is_running(number)));
        }
        let count = if noted.has_one_reader { 1 } else { 2 };
        assert_eq!(noted.readers().len(), 3 * count);
    }
}

// REQ-STORE-007: whoever waits for the end of a reader sees that it had time to end.
#[test]
fn an_idle_reader_is_not_killed() {
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        let ended = noted.fixture.dir.at("ended");
        // The real Git is a child of this one, which can only say so when no signal ended it.
        let bin = noted.path.split(':').next().unwrap();
        let script = format!(
            "#!/bin/sh\n'{}' \"$@\"\necho \"$? $*\" >> '{ended}'\n",
            git.display()
        );
        put_program(format!("{bin}/git"), script, 0o755);
        let mut host = noted.host();
        let blob = noted.blob("x");
        answer(&mut host, FACTS, &blob);
        answer(&mut host, CONTENT, &blob);
        drop(host);
        let ended = fs::read_to_string(&ended).unwrap();
        let readers = ended.lines().filter(|line| line.contains(" cat-file "));
        let count = if noted.has_one_reader { 1 } else { 2 };
        assert_eq!(readers.filter(|line| line.starts_with("0 ")).count(), count);
    }
}

// REQ-NFR-008, REQ-LEDGER-003: Git ends at an object that is damaged. What it printed before is the answer, with its status,
// and the next question is answered.
#[test]
fn a_reader_that_ends_is_followed_by_another() {
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        let [good, bad] = ["good", "bad"].map(|text| noted.blob(text));
        let path = format!("{}/objects/{}/{}", noted.store(), &bad[..2], &bad[2..]);
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(&path).unwrap();
        // The head of the object is right, and the rest is not there.
        fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
        let mut host = noted.host();
        for round in 1..=3 {
            let names = format!("{good}\n{bad}\n{good}\n");
            let output = ask(&mut host, CONTENT, &names).unwrap();
            assert_ne!(output.status, 0);
            let printed = String::from_utf8_lossy(&output.stdout).into_owned();
            assert!(
                printed.starts_with(&format!("{good} blob 4\ngood\n")),
                "{printed}"
            );
            assert_eq!(printed.matches(&good).count(), 1, "{printed}");
            assert_eq!(
                answer(&mut host, CONTENT, &good),
                format!("{good} blob 4\ngood\n")
            );
            assert_eq!(noted.readers().len(), round + 1);
        }
        // Somebody ends it.
        let (number, _) = noted.readers().pop().unwrap();
        let ended = Command::new("kill")
            .envs([crate::support::ceiling()])
            .args(["-KILL", &number])
            .status();
        assert!(ended.unwrap().success());
        let error = ask(&mut host, CONTENT, &good).unwrap_err();
        assert!(
            matches!(error, HostError::Killed { signal: 9, .. }),
            "{error}"
        );
        assert_eq!(
            answer(&mut host, CONTENT, &good),
            format!("{good} blob 4\ngood\n")
        );
    }
}

// REQ-NFR-005, REQ-NFR-008: a Git that ends within an answer, or closes its output there, gives what it printed and its status,
// whether the answer is small or so large that the reader pauses in it. It is not asked again.
#[test]
fn an_answer_that_is_not_whole_is_told_with_the_status() {
    const COUNT: usize = 60_000;
    let git = &gits()[0];
    for lines in [0, 1, 100, 1_000, 50_000] {
        for (end, status) in [
            ("exit 3", Ok(3)),
            ("exit 0", Ok(0)),
            ("kill -s KILL $$", Err(9)),
            ("exec >&-; sleep 0.1; exit 4", Ok(4)),
        ] {
            let noted = Noted::new("sha1", git);
            let blob = noted.blob("x");
            let line = format!("{blob} blob 1\n");
            let been = noted.fixture.dir.at("been");
            let bin = noted.path.split(':').next().unwrap();
            // The first one that is asked about objects prints some lines and a part of one, a few at a time.
            let script = format!(
                "#!/bin/sh
                case \"$*\" in *' cat-file '*)
                    if [ ! -e '{been}' ]; then
                        : > '{been}'; yes '{}' | head -n {lines}; printf 01234567; {end}
                    fi;;
                esac
                exec '{}' \"$@\"
                ",
                line.trim_end(),
                git.display()
            );
            put_program(format!("{bin}/git"), script, 0o755);
            let mut host = noted.host();
            let output = ask(&mut host, FACTS, &format!("{blob}\n").repeat(COUNT));
            match status {
                Ok(status) => {
                    let stdout = [line.repeat(lines), "01234567".to_string()].concat();
                    let expected = Output {
                        status,
                        stdout: stdout.into_bytes(),
                        stderr: Vec::new(),
                    };
                    assert!(output == Ok(expected), "{lines} lines, then {end}");
                }
                Err(signal) => {
                    let program = "git".to_string();
                    assert_eq!(output, Err(HostError::Killed { program, signal }));
                }
            }
            assert_eq!(answer(&mut host, FACTS, &blob), line);
        }
    }
}

// REQ-NFR-008: a Git that gave every answer and then ended, without having taken the question whole, is not asked again.
#[test]
fn a_reader_that_lost_its_input_is_followed_by_another() {
    const COUNT: usize = 30_000;
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        let blob = noted.blob("x");
        let line = format!("{blob} blob 1");
        let been = noted.fixture.dir.at("been");
        let bin = noted.path.split(':').next().unwrap();
        // The first one that is asked about objects reads nothing. The input is more than a pipe takes.
        let script = format!(
            "#!/bin/sh
            case \"$*\" in *' cat-file '*)
                if [ ! -e '{been}' ]; then : > '{been}'; yes '{line}' | head -n {COUNT}; exit; fi;;
            esac
            exec '{}' \"$@\"
            ",
            git.display()
        );
        put_program(format!("{bin}/git"), script, 0o755);
        let mut host = noted.host();
        let facts = answer(&mut host, FACTS, &format!("{blob}\n").repeat(COUNT));
        assert_eq!(facts, format!("{line}\n").repeat(COUNT));
        assert!(fs::exists(&been).unwrap());
        assert_eq!(answer(&mut host, FACTS, &blob), format!("{line}\n"));
    }
}

// REQ-NFR-008: the reader ends with the host, also when it was not asked for all that it can say.
#[test]
fn a_reader_ends_with_its_host() {
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        let mut host = noted.host();
        let blob = noted.blob("x");
        answer(&mut host, FACTS, &blob);
        answer(&mut host, CONTENT, &blob);
        let readers = noted.readers();
        assert!(!readers.is_empty() && readers.iter().all(|(number, _)| is_running(number)));
        drop(host);
        // It was waited for.
        assert!(!readers.iter().any(|(number, _)| is_running(number)));

        let mut host = noted.host();
        answer(&mut host, FACTS, &blob);
        let (number, _) = noted.readers().pop().unwrap();
        host.remove_register().unwrap();
        assert!(!is_running(&number));
        assert_eq!(ask(&mut host, FACTS, &blob), Err(HostError::NoStore));
        host.ensure_store().unwrap();
        assert_eq!(answer(&mut host, FACTS, &blob), format!("{blob} missing\n"));
    }
}

/// Not a test of its own: the body of the process that is killed. Without a place it does nothing.
#[test]
fn child() {
    let Ok(place) = std::env::var(PLACE) else {
        return;
    };
    // Nobody ends it when the test itself is killed. A question can hang then too, so another thread has the time.
    const MOST: Duration = Duration::from_secs(300);
    std::thread::spawn(|| {
        sleep(MOST);
        std::process::exit(1)
    });
    let (path, name) = (std::env::var(PATH).unwrap(), std::env::var(NAME).unwrap());
    let mut host = host_with(&place, &path);
    answer(&mut host, FACTS, &name);
    answer(&mut host, CONTENT, &name);
    println!("ready");
    std::io::stdout().flush().unwrap();
    if name.ends_with('\n') {
        sleep(MOST);
    }
    loop {
        answer(&mut host, CONTENT, &name);
    }
}

/// Starts a process that asks once, or one that reads the same object again and again.
fn start(noted: &Noted, name: &str, is_idle: bool) -> Running {
    let name = if is_idle {
        format!("{name}\n")
    } else {
        name.to_string()
    };
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.envs([crate::support::ceiling()]);
    command
        .args(["--exact", "reader::child", "--nocapture"])
        .env(PLACE, &noted.fixture.code)
        .env(PATH, &noted.path)
        .env(NAME, name)
        .stdout(Stdio::piped());
    let mut child = Running::start(&mut command);
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("ready")));
    child
}

// REQ-STORE-007: a process that is killed, while its reader has nothing to do or in the middle of a read, leaves none
// behind. Only the process itself is killed, so the reader has to notice.
#[test]
fn a_killed_process_leaves_no_reader() {
    for git in gits() {
        let noted = Noted::new("sha1", &git);
        // Many times what a pipe takes, so that at nearly every moment Git waits until more of it is read.
        let large = noted.blob(&"0123456789abcde\n".repeat(1_000_000));
        for round in 0..6 {
            let mut child = start(&noted, &large, round % 2 == 0);
            child.kill().unwrap();
            child.wait().unwrap();
            let readers = noted.readers();
            let numbers = readers.iter().map(|(number, _)| number);
            let numbers = Vec::from_iter(BTreeSet::from_iter(numbers));
            let count = if noted.has_one_reader { 1 } else { 2 };
            assert_eq!(numbers.len(), count * (round + 1));
            wait_until_gone("the readers end", "0", &numbers);
        }
    }
}
