//! Every program that this process starts and that can change the store. The reader that is open ends before each of them,
//! and what they brought is found by the next question (REQ-STORE-007, REQ-NFR-005, ARCHITECTURE section 5.1).

use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::Command;

use register_core::event::RemoteName;
use register_core::ids::SessionId;
use register_core::sync::transport::{self, Change, Offer, RemoteRef, What};
use register_host::{Host, RealHost, Repo, STORE_WRITERS};
use register_kernel::names::LEDGER_REF;

use crate::plant::{self, git_with};
use crate::reader::{CONTENT, FACTS, Noted, answer, gits, host_with};
use crate::support::{Footprint, git, put_program};
use crate::{FORMATS, Fixture, wait_until};

const HOW: &str = "GITREGISTER_TEST_HOW";
const ARGS: &str = "GITREGISTER_TEST_ARGS";
const INPUT: &str = "GITREGISTER_TEST_INPUT";
const PATH: &str = "GITREGISTER_TEST_PATH";
const PLACE: &str = "GITREGISTER_TEST_PLACE";
const NAME: &str = "GITREGISTER_TEST_NAME";

/// Between the arguments in one variable.
const APART: &str = "\u{1f}";

/// Which call of the host starts the program.
#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    Store,
    Code,
    /// Another program in the background. In the product it is gitregister, and it drains the queue.
    Spawn,
    /// The store went, and is made again.
    Ensure,
}

const ALL: [How; 4] = [How::Store, How::Code, How::Spawn, How::Ensure];

/// One program that can change the store.
#[derive(Debug)]
struct Writer {
    how: How,
    args: Vec<String>,
    input: Vec<u8>,
    /// How its command line is known.
    word: &'static str,
    /// The name of an object that the store has only afterwards.
    brings: Option<String>,
}

impl Writer {
    fn new(how: How, word: &'static str, args: &[&str]) -> Writer {
        Writer {
            how,
            args: args.iter().map(|arg| arg.to_string()).collect(),
            input: Vec::new(),
            word,
            brings: None,
        }
    }

    fn start(&self, host: &mut RealHost) {
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        match self.how {
            How::Store => drop(host.git(Repo::Store, &args, &self.input).unwrap()),
            // A fetch alone ends with an error although it brought everything.
            How::Code => drop(host.git(Repo::Code, &args, b"").unwrap()),
            How::Spawn => host.spawn_detached(&args).unwrap(),
            How::Ensure => {
                let store = host.discover().unwrap().store();
                fs::rename(&store, format!("{store}.gone")).unwrap();
                assert!(host.ensure_store().unwrap());
            }
        }
    }
}

/// A repository whose store can be written to in every way, and a remote that has something for it.
struct Site {
    noted: Noted,
    /// Its store is the remote.
    _remote: Fixture,
    writers: Vec<Writer>,
    /// An object that is there from the start.
    blob: String,
}

fn transport(what: What) -> Vec<String> {
    let remote = RemoteName::new("origin").unwrap();
    let hooks = Vec::new();
    transport::Command {
        hooks,
        remote,
        what,
    }
    .args()
}

fn session(digit: &str) -> RemoteRef {
    RemoteRef::session(&SessionId::new(&digit.repeat(64)).unwrap()).unwrap()
}

impl Site {
    fn new(format: &str, program: &Path) -> Site {
        let mut noted = Noted::new(format, program);
        let store = noted.store();
        let remote = Fixture::new(format);
        let there = remote.layout.store();
        git(
            &noted.fixture.code,
            &["config", "remote.origin.url", &there],
        );
        noted.fixture.before = Footprint::of(&noted.fixture.code);
        let blob = noted.blob("from the start");

        let mut writers = Vec::new();
        let stream = b"blob\ndata 9\nimported\n\n";
        writers.push(Writer {
            input: stream.to_vec(),
            brings: Some(plant::object(&there, "blob", b"imported\n")),
            ..Writer::new(How::Store, "fast-import", &["fast-import", "--quiet"])
        });

        let packed = plant::object(&there, "blob", b"packed\n");
        let mut pack = Command::new("sh");
        pack.envs([crate::support::ceiling()]);
        let made = pack
            .args(["-c", "echo $0 | git pack-objects -q --stdout", &packed])
            .current_dir(&there)
            .output();
        writers.push(Writer {
            input: made.unwrap().stdout,
            brings: Some(packed),
            ..Writer::new(How::Store, "index-pack", &["index-pack", "--stdin"])
        });

        let text =
            format!("tree {blob}\nauthor a <a> 1 +0000\ncommitter a <a> 1 +0000\n\nsigned\n");
        writers.push(Writer {
            input: text.clone().into_bytes(),
            brings: Some(plant::object(&there, "commit", text.as_bytes())),
            ..Writer::new(
                How::Store,
                "hash-object",
                &["hash-object", "-t", "commit", "-w", "--stdin"],
            )
        });

        let commit = plant::commit(&store, &[plant::file("a", "moved to\n")]);
        writers.push(Writer {
            input: format!("create {LEDGER_REF} {}\n", commit.as_str()).into_bytes(),
            brings: Some(LEDGER_REF.to_string()),
            ..Writer::new(How::Store, "update-ref", &["update-ref", "--stdin"])
        });
        writers.push(Writer::new(How::Store, "gc", &["gc", "--quiet"]));

        let offers = [Offer::Nothing, Offer::Tip(commit.clone()), Offer::Alone];
        for (digit, offer) in ["1", "2", "3"].into_iter().zip(offers) {
            let files = [plant::file("a", format!("for {digit}\n"))];
            let there_only = plant::commit(&there, &files);
            let name = session(digit);
            plant::point(&there, name.as_str(), there_only.as_str());
            let args = transport(What::Fetch(name, offer));
            writers.push(Writer {
                args,
                brings: Some(there_only.as_str().to_string()),
                ..Writer::new(How::Code, "fetch", &[])
            });
        }
        // An old Git can fetch during a push (ARCHITECTURE section 5.5).
        let change = Change::write(session("4"), commit, None);
        writers.push(Writer {
            args: transport(What::Push(vec![change])),
            ..Writer::new(How::Code, "push", &[])
        });
        writers.push(Writer::new(
            How::Spawn,
            "--version",
            &["-c", "git --version"],
        ));
        // The last one, because nothing of the above is there afterwards.
        writers.push(Writer::new(How::Ensure, "init", &[]));
        Site {
            noted,
            _remote: remote,
            writers,
            blob,
        }
    }
}

/// Whether a command line has this word.
fn has(line: &str, word: &str) -> bool {
    line.split(' ').any(|one| one == word)
}

// REQ-STORE-007: a command that writes and is not in the list above would not be tested.
#[test]
fn every_writer_is_known_here() {
    let site = Site::new("sha1", &gits()[0]);
    let mut words: Vec<&str> = site.writers.iter().map(|one| one.word).collect();
    for word in STORE_WRITERS {
        assert!(words.contains(&word), "{word}");
    }
    words.retain(|word| !STORE_WRITERS.contains(word));
    assert_eq!(
        words,
        ["fetch", "fetch", "fetch", "push", "--version", "init"]
    );
    assert!(
        ALL.iter()
            .all(|how| site.writers.iter().any(|one| one.how == *how))
    );
}

// REQ-STORE-007, REQ-NFR-005: one host all along, whose caller only asks again.
#[test]
fn no_reader_is_open_while_a_program_can_write_and_what_it_brings_is_found() {
    for git in gits() {
        for format in FORMATS {
            let site = Site::new(format, &git);
            let mut host = site.noted.host();
            let kept = format!("{} blob 14\n", site.blob);
            for writer in &site.writers {
                assert_eq!(answer(&mut host, FACTS, &site.blob), kept);
                answer(&mut host, CONTENT, &site.blob);
                let name = writer.brings.as_ref();
                if let Some(name) = name {
                    assert_eq!(answer(&mut host, FACTS, name), format!("{name} missing\n"));
                }
                // Here one is running, or the rest would say nothing.
                host.git(Repo::Store, &["count-objects"], b"").unwrap();
                let [all, beside] = site.noted.started();
                assert_eq!(all.last(), beside.last());
                let count = all.len();

                writer.start(&mut host);
                let is_it = |line: &&String| has(line, writer.word);
                let new = || site.noted.started()[0].split_off(count);
                wait_until(writer.word, || new().iter().any(|line| is_it(&line)));
                let [_, now_beside] = site.noted.started();
                assert_eq!(now_beside, beside, "{writer:?}");
                if let Some(name) = name {
                    let found = answer(&mut host, FACTS, name);
                    assert!(!found.contains("missing"), "{writer:?}: {found}");
                }
            }
            // The store is another one by now.
            let missing = format!("{} missing\n", site.blob);
            assert_eq!(answer(&mut host, FACTS, &site.blob), missing);
        }
    }
}

// REQ-STORE-007: a host that goes to another repository leaves the reader of the first one.
#[test]
fn a_host_that_moves_asks_the_other_store() {
    for git in gits() {
        let (noted, other) = (Noted::new("sha1", &git), Fixture::new("sha1"));
        let mut host = noted.host();
        let blob = noted.blob("x");
        assert_eq!(answer(&mut host, FACTS, &blob), format!("{blob} blob 1\n"));
        host.discover_for_hook(Some(&other.code), false).unwrap();
        assert_eq!(answer(&mut host, FACTS, &blob), format!("{blob} missing\n"));
        assert_eq!(
            answer(&mut host, CONTENT, &blob),
            format!("{blob} missing\n")
        );
    }
}

/// Not a test of its own: a process that asks, and then writes. Without a place it does nothing.
#[test]
fn child() {
    let Ok(place) = std::env::var(PLACE) else {
        return;
    };
    let get = |name: &str| std::env::var(name).unwrap();
    let how = ALL.into_iter().find(|how| format!("{how:?}") == get(HOW));
    let writer = Writer {
        input: fs::read(get(INPUT)).unwrap(),
        args: get(ARGS).split(APART).map(str::to_string).collect(),
        ..Writer::new(how.unwrap(), "", &[])
    };
    let mut host = host_with(&place, &get(PATH));
    answer(&mut host, FACTS, &get(NAME));
    answer(&mut host, CONTENT, &get(NAME));
    writer.start(&mut host);
}

// REQ-STORE-007: a program that ends at the moment when its reader has ended has not begun to write. Whoever tests, or
// thinks about, a process that is killed after a command of Git can take the reader for one like every other.
#[test]
fn whoever_is_killed_after_its_reader_has_written_nothing() {
    for git in gits() {
        // For each way to write there is a Git that kills its caller when a reader has ended. It waits before that, so that
        // a caller which does not wait for it has the time to start the writer. And it stays until its caller is gone: a
        // process can go on for a moment after the signal was sent, and that must not look like one that did not wait.
        let site = Site::new("sha1", &git);
        let dir = site.noted.fixture.dir.at("killing");
        let log = format!("{dir}/log");
        let script = format!(
            "#!/bin/sh
            echo \"$*\" >> '{log}'
            case \"$*\" in *' cat-file '*)
                '{0}' \"$@\"
                sleep 0.5
                kill -KILL $PPID
                n=0
                while kill -s 0 $PPID && [ $n -lt 6000 ]; do n=$((n + 1)); sleep 0.05; done 2> /dev/null
                exit 1;;
            esac
            exec '{0}' \"$@\"
            ",
            git.display()
        );
        put_program(format!("{dir}/git"), script, 0o755);
        let input = format!("{dir}/input");
        let before = git_with(&site.noted.store(), &["count-objects", "-v"], b"");
        for writer in &site.writers {
            fs::write(&input, &writer.input).unwrap();
            fs::write(&log, "").unwrap();
            let ended = Command::new(std::env::current_exe().unwrap())
                .envs([crate::support::ceiling()])
                .args(["--exact", "writers::child"])
                .env(PLACE, &site.noted.fixture.code)
                .env(PATH, format!("{dir}:{}", std::env::var("PATH").unwrap()))
                .env(NAME, &site.blob)
                .env(HOW, format!("{:?}", writer.how))
                .env(ARGS, writer.args.join(APART))
                .env(INPUT, &input)
                .output()
                .unwrap();
            assert_eq!(ended.status.signal(), Some(9), "{writer:?}: {ended:?}");
            let log = fs::read_to_string(&log).unwrap();
            assert!(log.contains(" cat-file "), "{log}");
            assert!(!log.lines().any(|line| has(line, writer.word)), "{log}");
            if writer.how == How::Ensure {
                let store = site.noted.store();
                fs::rename(format!("{store}.gone"), &store).unwrap();
            }
        }
        let after = git_with(&site.noted.store(), &["count-objects", "-v"], b"");
        assert_eq!(after, before);
    }
}
