//! That the viewer changes nothing and keeps nobody waiting.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind;
use std::rc::Rc;

use register_cli::{Start, run};

use super::*;
use crate::disturbed::Disturbed;
use crate::drain::{CLAUDE, CLAUDE_ID, claude, name};
use crate::import::EXAMPLE;
use crate::machines::watched;
use crate::recorded::{linked, transcript};
use crate::{git, run_on, take};

const KEY: &str = "my-agent:run_42";
const NONE: &str = "this repository has no register yet. Run 'gitregister init'.";

/// A repository in which every kind of page has something to show: a session that is here, one that is not, one that is only
/// named, a link that was withdrawn, and an event that waits.
fn full() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.record("codex:gone", "A prompt", 1);
    fixture.record("codex:named", "A prompt", 2);
    fixture.ok(&["link", "HEAD~1", KEY]);
    fixture.ok(&["link", "HEAD", "codex:gone"]);
    fixture.ok(&["link", "HEAD", KEY]);
    fixture.ok(&["unlink", "HEAD", KEY]);
    fixture.forget("codex:gone");
    let message = "Named\n\nAgent-Session: codex:named";
    git(
        &fixture.code,
        &["commit", "-q", "--allow-empty", "-m", message],
    );
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    fixture.stop(1, &claude(CLAUDE_ID), &transcript);
    fixture
}

/// A request for each route, and for the ways through one that differ.
fn requests(fixture: &Fixture) -> Vec<String> {
    let id = fixture.id("HEAD~1");
    let paths = [
        "/".to_string(),
        "/?all=1".to_string(),
        "/?rev=HEAD~1".to_string(),
        "/?rev=nothing".to_string(),
        format!("/view/commit/{id}"),
        format!("/view/session/{KEY}?find=issue&kind=prompt"),
        "/view/session/codex:gone".to_string(),
        "/view/session/codex:nobody".to_string(),
        format!("/commits/{id}"),
        format!("/agent_sessions/{KEY}"),
        "/agent_sessions/codex:gone".to_string(),
        "/-/readiness".to_string(),
        "/-/liveness".to_string(),
        "/-/assets/viewer.css".to_string(),
    ];
    let gets = paths.iter().map(|path| request_for(path));
    let body = format!("{{\"shas\":[\"{id}\"]}}");
    let length = body.len();
    let lookup = format!(
        "POST /commits/sessions/lookup HTTP/1.1\r\nHOSTTOKENContent-Length: {length}\r\n\r\n{body}"
    );
    gets.chain([lookup]).collect()
}

// REQ-SERVE-001, REQ-SERVE-002: after every route nothing is changed in the repository and the register, no lock was asked
// for, and no Git was started that could write or fetch.
#[test]
fn nothing_is_written() {
    let fixture = full();
    let before = fixture.everything();
    // It ends the test when anything is written.
    let mut machine = watched(real(&fixture.code));
    let mut watching = &mut machine;
    let mut site = Site::new(&mut watching);
    for request in requests(&fixture) {
        site.ask(&request);
        let head = request.replacen("GET", "HEAD", 1);
        site.ask(&head);
        site.ask(&request.replacen("GET", "PUT", 1));
        site.ask(&request.replace("HOST", "HOSTOrigin: http://attacker.example\r\n"));
    }
    assert!(!machine.calls.is_empty());
    for call in &machine.calls {
        let word = call.split(' ').next().unwrap();
        assert!(
            !word.contains("lock") && !["run", "start"].contains(&word),
            "{call}"
        );
        let Some((_, command)) = call.split_once(": git ") else {
            continue;
        };
        let word = command.split(' ').next().unwrap();
        let reads = [
            "rev-list",
            "rev-parse",
            "cat-file",
            "ls-tree",
            "for-each-ref",
        ];
        assert!(reads.contains(&word), "{call}");
    }
    assert!(fixture.everything() == before, "something was changed");
    // The event still waits, and the page says so.
    assert_eq!(fixture.queued(), [name(1)]);
    let page = read_aloud(&get(&fixture, "/").page());
    assert!(
        page.contains("1 event waits, and what it tells of is not on this page"),
        "{page}"
    );
}

// REQ-SERVE-001, REQ-CAPTURE-008: whatever the server is at, the lock is free, and a drain comes to its end meanwhile.
#[test]
fn nobody_waits_for_the_server() {
    let fixture = full();
    let (code, lock) = (fixture.code.clone(), fixture.layout().lock());
    let mut machine = watched(real(&fixture.code));
    let looks = Rc::new(Cell::new(0));
    let looked = Rc::clone(&looks);
    machine.meanwhile = Some(Box::new(move |_| {
        // The server waits for this, so a lock of its own would never be let go of.
        let mut other = real(&code);
        take(&mut other, &lock);
        register_host::Host::unlock(&mut other, &lock).unwrap();
        looked.set(looked.get() + 1);
    }));
    let mut watching = &mut machine;
    let mut site = Site::new(&mut watching);
    for request in requests(&fixture) {
        site.ask(&request);
    }
    assert!(looks.get() > 20);

    let drained = Rc::new(Cell::new(false));
    let (fixture, done) = (Rc::new(fixture), Rc::clone(&drained));
    let within = Rc::clone(&fixture);
    machine.meanwhile = Some(Box::new(move |_| {
        if !done.replace(true) {
            within.drain_with(&mut Disturbed::new(&within.code));
            assert!(within.queued().is_empty(), "the drain did nothing");
        }
    }));
    let mut watching = &mut machine;
    Site::new(&mut watching).get("/").page();
    assert!(drained.get());
}

// REQ-SERVE-001: each request reads anew: a commit, a session and a link that came meanwhile are there.
#[test]
fn what_is_made_meanwhile_is_there() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    assert!(site.get("/").page().contains("No commit has a session."));
    for round in ["first", "second"] {
        git(
            &fixture.code,
            &["commit", "-q", "--allow-empty", "-m", round],
        );
        let session = format!("codex:{round}");
        fixture.record(&session, &format!("The {round} prompt"), 1);
        fixture.ok(&["link", "HEAD", &session]);
        let text = read_aloud(&site.get("/").page());
        assert_in_order(
            &text,
            &[
                round,
                &fixture.id("HEAD")[..12],
                &format!("The {round} prompt"),
                &session,
            ],
        );
        let page = site.get(&format!("/view/session/{session}")).page();
        assert!(page.contains(&format!("The {round} prompt")));
    }
}

// REQ-SERVE-002, REQ-INST-004: at whatever moment of an answer the register goes, the answer is that there is none, and
// nothing of it is made again. The next requests get the same answer, until there is a register again.
#[test]
fn a_register_that_goes_is_not_made_again() {
    let fixture = full();
    // Moved away it is gone for the server, and as nobody writes to it, it is the same when it comes back.
    let (register, away) = (fixture.register(), fixture.dir.at("away"));
    let mut moments = 0;
    for request in requests(&fixture) {
        // Two are the same whatever there is, and some go the way of another one.
        let others = ["/-/liveness", "/-/assets", "/?all", "/?rev", "codex:nobody"];
        if others.iter().any(|other| request.contains(other)) {
            continue;
        }
        for at in 1.. {
            let mut machine = Disturbed::new(&fixture.code);
            let gone = Rc::new(Cell::new(false));
            let (from, to, went) = (register.clone(), away.clone(), Rc::clone(&gone));
            machine.before_call = Some((
                at,
                Box::new(move || {
                    fs::rename(&from, &to).unwrap();
                    went.set(true);
                }),
            ));
            let mut disturbed = &mut machine;
            let mut site = Site::new(&mut disturbed);
            let answer = site.ask(&request);
            if !gone.get() {
                assert_ne!(answer.status, 503, "{request}: {}", answer.body);
                break;
            }
            moments += 1;
            for answer in [answer, site.ask(&request)] {
                assert_eq!(answer.status, 503, "{request} at {at}: {}", answer.body);
                let expected = match answer.content_type.as_str() {
                    JSON => format!("{{\"error\":\"{NONE}\"}}\n"),
                    _ => format!("{NONE}\n"),
                };
                assert_eq!(answer.body, expected, "{request} at {at}");
            }
            assert!(!fs::exists(&register).unwrap(), "{request} at {at}");
            fs::rename(&away, &register).unwrap();
        }
    }
    assert!(moments > 50, "{moments}");
}

// REQ-SERVE-001: a register that is made again while the server runs is the one that it shows.
#[test]
fn a_register_that_comes_back_is_shown() {
    let fixture = full();
    let mut machine = real(&fixture.code);
    let mut site = Site::new(&mut machine);
    let id = fixture.id("HEAD~1");
    assert!(site.get("/").page().contains("codex:gone"));
    real(&fixture.code).remove_register().unwrap();
    site.get("/").of(503, TEXT);
    site.get("/-/readiness").of(503, TEXT);
    site.get("/-/liveness").of(200, TEXT);
    assert_eq!(real(&fixture.code).ensure_store(), Ok(true));
    let text = read_aloud(&site.get("/").page());
    assert!(!text.contains("codex:gone"), "{text}");
    fixture.add(vec![linked(&id, "codex:new", &["files:1"], None)]);
    let text = read_aloud(&site.get("/").page());
    assert!(
        text.contains("codex:new") && !text.contains("codex:gone"),
        "{text}"
    );
}

// REQ-SERVE-001: a port that is none, and a repository without a register. One that is taken is in `binary.rs`.
#[test]
fn what_keeps_it_from_starting() {
    let fixture = Fixture::with_store("sha1");
    for wrong in ["65536", "-1", "http", ""] {
        let said = fixture.refused(&["serve", "--port", wrong]);
        assert!(
            said.starts_with("gitregister: --port takes a number from 0 to 65535"),
            "{said}"
        );
    }
    real(&fixture.code).remove_register().unwrap();
    let ran = run_on(&["serve", "--port", "0"], real(&fixture.code));
    assert_eq!((ran.status, ran.err), (2, format!("gitregister: {NONE}\n")));
    assert!(!fs::exists(fixture.register()).unwrap());
}

// REQ-SERVE-003: without bytes from the random source there is no key, and without a key nothing is served or printed.
#[test]
fn it_does_not_serve_without_a_key() {
    let fixture = Fixture::with_store("sha1");
    let mut machine = Disturbed::new(&fixture.code);
    machine.has_no_random_source = true;
    let ran = run_on(&["serve", "--port", "0"], &mut machine);
    assert_eq!((ran.status, ran.out.as_str()), (2, ""));
    assert!(
        ran.err.starts_with("gitregister: there is no key that keeps other users of this machine out, so nothing is served: "),
        "{}",
        ran.err
    );
}

/// Standard output that has no room, for the bytes or only when it is flushed.
struct Full {
    takes_bytes: bool,
    kind: ErrorKind,
}

impl Write for Full {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self.takes_bytes {
            true => Ok(bytes.len()),
            false => Err(self.kind.into()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Err(self.kind.into())
    }
}

// REQ-SERVE-001: when the address cannot be said nobody would find the server, so there is none.
#[test]
fn it_does_not_serve_where_nobody_knows() {
    let fixture = Fixture::with_store("sha1");
    let arguments = ["serve", "--port", "0"].map(OsString::from);
    let start = Start {
        called: "gitregister".as_ref(),
        arguments: &arguments,
        is_terminal: false,
    };
    for takes_bytes in [true, false] {
        for (kind, status) in [(ErrorKind::BrokenPipe, 0), (ErrorKind::StorageFull, 2)] {
            let (mut out, mut err) = (Full { takes_bytes, kind }, Vec::new());
            let ended = run(&start, |_| Ok(real(&fixture.code)), &mut out, &mut err);
            assert_eq!(ended, status);
            let is_said = err.starts_with(b"gitregister: cannot write the output: ");
            assert!(is_said == (status == 2) && err.is_empty() != is_said);
        }
    }
}

// REQ-SERVE-001: a page says how many events wait, and counts nothing else that lies beside them.
#[test]
fn the_events_that_wait_are_counted() {
    let fixture = Fixture::with_store("sha1");
    let events = format!("{}/events", fixture.register());
    assert!(!get(&fixture, "/").page().contains("wait"));
    for number in 1..=3 {
        fixture.queue_bytes(&name(number), b"");
    }
    fixture.queue_bytes("notes.txt", b"of a person");
    fs::create_dir_all(format!("{events}/{}", name(4))).unwrap();
    fixture.queue_bytes(&format!("failed/{}", name(5)), b"");
    for path in ["/", "/view/commit/HEAD"] {
        let path = path.replace("HEAD", &fixture.id("HEAD"));
        let text = read_aloud(&get(&fixture, &path).page());
        assert!(
            text.contains(" 3 events wait, and what they tell of"),
            "{text}"
        );
    }
}

// REQ-SERVE-001: a capture that replaces the transcript while its page is made does not make it look as if it had never been
// here, whatever moment it chooses.
#[test]
fn a_capture_meanwhile_is_not_taken_for_a_loss() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    let mut moments = 0;
    for at in 1.. {
        let session = format!("codex:s{at}");
        fixture.record(&session, "The first prompt", 1);
        // The same session went on, so its first capture is replaced.
        let more = transcript(&session, "The first prompt", 1);
        let last = "{\"kind\":\"prompt\",\"at\":1790700000,\"text\":\"The next prompt\"}\n";
        let (within, went) = (Rc::clone(&fixture), Rc::new(Cell::new(false)));
        let captured = Rc::clone(&went);
        let mut machine = Disturbed::new(&fixture.code);
        machine.before_call = Some((
            at,
            Box::new(move || {
                within.imported(&format!("{more}{last}"));
                captured.set(true);
            }),
        ));
        let mut disturbed = &mut machine;
        let page = Site::new(&mut disturbed).get(&format!("/view/session/{session}"));
        let text = read_aloud(&page.page());
        assert_in_order(&text, &["Transcript here", "The first prompt"]);
        if !went.get() {
            break;
        }
        assert_eq!(fixture.snapshots(&session).len(), 1);
        moments += 1;
    }
    assert!(moments > 5, "{moments}");
}

// REQ-SERVE-001, REQ-SERVE-003: somebody who writes without an end does not keep a page from coming.
#[test]
fn a_page_comes_whatever_others_write() {
    let fixture = Rc::new(Fixture::with_store("sha1"));
    fixture.record("codex:gone", "A prompt", 1);
    fixture.forget("codex:gone");
    let mut machine = watched(real(&fixture.code));
    let (within, written) = (Rc::clone(&fixture), Cell::new(0));
    machine.meanwhile = Some(Box::new(move |_| {
        written.set(written.get() + 1);
        let commit = format!("{:040x}", written.get());
        within.add(vec![linked(&commit, "codex:other", &["files:1"], None)]);
    }));
    let mut watching = &mut machine;
    let page = Site::new(&mut watching)
        .get("/view/session/codex:gone")
        .page();
    assert!(read_aloud(&page).contains("Transcript not here"), "{page}");
}
