//! `transcript`.

mod crossed;
mod fetched;
mod older;
mod purged;
mod refused;
mod said;
mod schedules;
mod served;
mod steps;
mod undone;
pub mod world;

use std::cell::Cell;
use std::ffi::OsString;
use std::io::{self, ErrorKind, Write};

use register_adapters::{Entry, Format, Kind, Limits, Links, entries, write_filtered_view};
use register_cli::{Start, run};
use register_core::json::{Json, parse};
use register_core::plan::{Snapshot, Transcript};
use register_core::record::{Manifest, Scope, SessionBody, SessionParts, TranscriptInfo};
use register_host::{Applied, Locked, Store};
use register_render::terminal;
use register_render::{Kinds, Session, html, markdown};

use crate::import::{EXAMPLE, MORE, key};
use crate::plant::{self, file, session_format};
use crate::recorded::tombstone;
use crate::{Fixture, make, real};

const KEY: &str = "my-agent:run_42";

/// What `render` writes for the session in a form.
fn rendered(fixture: &Fixture, form: &str, kinds: Kinds) -> String {
    let (mut host, layout) = (real(&fixture.code), fixture.layout());
    let mut store = Store::new(&mut host, &layout, register_host::Limits::default());
    let snapshot = fixture.state().current()[0].clone();
    let content = store.read_session_content(&key(), Some(&snapshot)).unwrap();
    let content = content.unwrap();
    let manifest = content.tree().manifest(&snapshot).unwrap();
    let links: Vec<_> = fixture
        .ledger()
        .pairs()
        .iter()
        .map(|pair| pair.commit().clone())
        .collect();
    let session = Session {
        manifest,
        links: Links::Whole(&links),
    };
    let read = || {
        let bytes = content.transcript()?;
        Some(entries(Format::GenericJsonl, bytes, Limits::TRANSCRIPT).unwrap())
    };
    let mut out = String::new();
    let written = match form {
        "text" => terminal::write_session(&session, Some(0), read(), kinds, false, &mut out),
        "markdown" => {
            let options = markdown::Options {
                kinds,
                max_text: None,
            };
            markdown::write_session(&session, Some(0), read(), options, &mut out)
        }
        "html" => html::write_session(&session, Some(0), read(), kinds, &mut out),
        _ => {
            let is_shown = |entry: &Entry| kinds.contains(entry.kind);
            write_filtered_view(manifest, Links::Whole(&links), read(), is_shown, &mut out)
                .unwrap();
            out.push('\n');
            Ok(())
        }
    };
    written.unwrap();
    out
}

const FORMS: [&str; 4] = ["text", "markdown", "json", "html"];

// REQ-QUERY-005, REQ-QUERY-006: every form is what `render` and `adapters` write, with every filter.
#[test]
fn a_session_in_every_form() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    fixture.ok(&["link", "HEAD~1", KEY]);
    for form in FORMS {
        let print = |more: &[&str]| {
            fixture.ok(&[&["transcript", KEY, "--format", form][..], more].concat())
        };
        assert_eq!(print(&[]), rendered(&fixture, form, Kinds::ALL));
        for (names, kinds) in [
            (&["prompt"][..], &[Kind::Prompt][..]),
            (&["tool"], &[Kind::Tool]),
            (&["response"], &[Kind::Response]),
            (
                &["prompt", "response", "prompt"],
                &[Kind::Prompt, Kind::Response],
            ),
        ] {
            let options: Vec<&str> = names.iter().flat_map(|name| ["--kind", *name]).collect();
            let kinds = Kinds::new(kinds).unwrap();
            assert_eq!(
                print(&options),
                rendered(&fixture, form, kinds),
                "{form} {names:?}"
            );
        }
    }
    assert_eq!(
        fixture.ok(&["transcript", KEY]),
        rendered(&fixture, "text", Kinds::ALL)
    );
    let json = fixture.ok(&["transcript", KEY, "--format", "json"]);
    assert_eq!(fixture.ok(&["transcript", KEY, "--json"]), json);
    assert_eq!(
        fixture.ok(&["transcript", KEY, "--json", "--format", "json"]),
        json
    );
    // By its ID too.
    let id = key().id().as_str().to_string();
    assert_eq!(fixture.ok(&["transcript", &id[..8], "--json"]), json);
}

// REQ-QUERY-005, ARCHITECTURE section 7.5: a filter changes which entries are printed. The steps, times and tokens stay
// those of the whole session in every form.
#[test]
fn a_filter_changes_no_number() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    for kind in ["prompt", "tool", "response"] {
        let numbers = |more: &[&str]| {
            let ran = fixture.run(&[&["transcript", KEY, "--json"][..], more].concat());
            let json = ran.json();
            let entries = json.get("transcript").unwrap().as_array().unwrap().len();
            let of = ["startedAt", "endedAt", "metrics"].map(|name| json.get(name).cloned());
            (entries, of)
        };
        let (whole, shown) = (numbers(&[]), numbers(&["--kind", kind]));
        assert_eq!(whole.0, 4);
        assert!(shown.0 < whole.0 && shown.1 == whole.1, "{kind}");
        for form in ["text", "markdown", "html"] {
            let line = |more: &[&str]| {
                let out = fixture.ok(&[&["transcript", KEY, "--format", form][..], more].concat());
                let at = out.find("Active time").unwrap();
                out[at..]
                    .split("Linked commits")
                    .next()
                    .unwrap()
                    .to_string()
            };
            let whole = line(&[]);
            assert!(whole.contains("54 s") && whole.contains("1,200"), "{whole}");
            assert_eq!(line(&["--kind", kind]), whole);
        }
    }
}

// REQ-QUERY-005, REQ-LINK-003, REQ-PRIV-002, REQ-NFR-007, ARCHITECTURE section 7.5: a whole transcript or nothing. In every
// state without one, every form has an empty output, a message that names the state and what to do, and status 2.
#[test]
fn without_a_transcript_nothing_is_printed() {
    let captured = || {
        let fixture = Fixture::with_store("sha1");
        fixture.imported(EXAMPLE);
        fixture.ok(&["link", "HEAD", KEY]);
        fixture
    };
    let snapshot = |fixture: &Fixture| fixture.snapshots(KEY)[0].clone();
    type Make<'m> = &'m dyn Fn() -> Fixture;
    let cases: [(&str, &str, &[&str], Make<'_>); 9] = [
        (
            "not here",
            "",
            &["is not here", "'gitregister import <file>'"],
            &|| {
                let fixture = captured();
                fixture.forget(KEY);
                fixture
            },
        ),
        (
            "never captured",
            "",
            &["was never captured here", "'gitregister import <file>'"],
            &|| Fixture::with_store("sha1"),
        ),
        (
            "never captured",
            "",
            &["was never captured here", "'gitregister import <file>'"],
            &|| {
                let fixture = Fixture::with_store("sha1");
                fixture.ok(&["link", "HEAD", KEY]);
                fixture
            },
        ),
        (
            "purged",
            "2026-11-18T11:06:40Z",
            &[
                "was purged at 2026-11-18 11:06 UTC",
                "'gitregister sessions'",
            ],
            &|| {
                let fixture = captured();
                fixture.add(vec![tombstone(KEY, None)]);
                fixture
            },
        ),
        (
            "scrubbed",
            "2026-11-18T11:06:40Z",
            &[
                "scrubbed at 2026-11-18 11:06 UTC",
                "'gitregister import <file>'",
            ],
            &|| {
                let fixture = captured();
                fixture.add(vec![tombstone(KEY, Some(&snapshot(&fixture)))]);
                fixture
            },
        ),
        (
            "newer format",
            "",
            &["a newer gitregister", "Update gitregister"],
            &|| {
                let fixture = captured();
                fixture.replace_content(KEY, &[file("format", "gitregister-session 2\n")]);
                fixture
            },
        ),
        (
            "newer format",
            "",
            &["a newer gitregister", "Update gitregister"],
            &|| {
                let fixture = Fixture::with_store("sha1");
                fixture.ok(&["link", "HEAD", KEY]);
                let directory = format!("sessions/{}", key().id().as_str());
                let record = format!("{{\"session\":\"{KEY}\",\"t\":\"session\",\"v\":2}}");
                fixture.plant(&[(&directory, &record)]);
                fixture
            },
        ),
        (
            "damaged",
            "",
            &["is damaged", "'gitregister doctor'"],
            &|| {
                let fixture = captured();
                let path = format!("snapshots/{}/manifest", snapshot(&fixture).as_str());
                fixture.replace_content(KEY, &[session_format(), file(path, "{}")]);
                fixture
            },
        ),
        (
            "damaged",
            "",
            &["is damaged", "'gitregister doctor'"],
            &|| {
                // The object of the transcript is gone.
                let fixture = captured();
                let name = register_kernel::names::session_ref(key().id().as_str()).unwrap();
                let path = format!(
                    "{name}:snapshots/{}/transcript",
                    snapshot(&fixture).as_str()
                );
                let id = crate::git(fixture.store(), &["rev-parse", &path]);
                let object = format!(
                    "{}/objects/{}/{}",
                    fixture.store(),
                    &id[..2],
                    id[2..].trim()
                );
                std::fs::remove_file(object).unwrap();
                fixture
            },
        ),
    ];
    for (state, removed_at, says, make) in cases {
        let fixture = make();
        let mut messages = Vec::new();
        for form in FORMS {
            for more in [&[][..], &["--kind", "tool"]] {
                let ran = fixture.run(&[&["transcript", KEY, "--format", form][..], more].concat());
                assert_eq!(ran.status, 2, "{state} {form}");
                assert_eq!(ran.err.lines().count(), 1, "{}", ran.err);
                for part in says.iter().chain(&[KEY]) {
                    assert!(ran.err.contains(part), "{state} {form}: {}", ran.err);
                }
                assert!(ran.err.matches("is damaged").count() <= 1, "{}", ran.err);
                if form == "json" {
                    let error = ran.err.trim_end().strip_prefix("gitregister: ");
                    let removed = match removed_at {
                        "" => String::new(),
                        at => format!(",\"removedAt\":\"{at}\""),
                    };
                    let expected = format!(
                        "{{\"session\":{{\"key\":\"{KEY}\",\"id\":\"{}\"}},\"transcript\":{{\"state\":\"{state}\"{removed}}},\"error\":{}}}\n",
                        key().id().as_str(),
                        register_core::json::write(&Json::String(error.unwrap().to_string()))
                    );
                    assert_eq!(ran.out, expected);
                } else {
                    assert_eq!(ran.out, "", "{state} {form}");
                }
                messages.push(ran.err);
            }
        }
        messages.dedup();
        assert_eq!(messages.len(), 1, "{messages:?}");
        // `show` has the same word for it, when the ledger knows the session.
        if !fixture.refs().is_empty() {
            let json = fixture.run(&["show", "HEAD", "--json"]).out;
            assert!(json.contains(&format!("\"state\":\"{state}\"")), "{json}");
        }
    }
}

/// Stores bytes under a sound manifest that gives them this format.
pub fn stored_as(format: &str, content: &str) -> Fixture {
    let fixture = Fixture::with_store("sha1");
    let content = make::redacted(content);
    let as_x = make::manifest(&key(), 0, content.as_bytes());
    let about = as_x.body();
    let sha256 = about.transcript().sha256();
    let body = SessionBody::new(SessionParts {
        session: key(),
        parent: None,
        provider: about.provider().clone(),
        started: None,
        ended: about.ended(),
        stats: about.stats().clone(),
        transcript: TranscriptInfo::new(content.as_bytes().len() as u64, format, sha256).unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    let manifest = Manifest::new(body.unwrap(), None).unwrap();
    let mut plan = make::adding(None, vec![make::entry(&manifest)]);
    let snapshot = Snapshot {
        manifest,
        transcript: Transcript::Hashed(&content),
    };
    plan.replace_session(&key(), None, vec![snapshot]).unwrap();
    let (mut host, layout) = (real(&fixture.code), fixture.layout());
    let mut store = Store::new(&mut host, &layout, register_host::Limits::default());
    let done = store.apply(&plan, Locked::Unsupported);
    assert!(matches!(done, Ok(Applied::Done(_))));
    fixture
}

// REQ-NFR-007, REQ-QUERY-005: a transcript that was stored soundly and cannot be read. Nothing of it is printed, and a
// newer format is told from bytes that make no sense.
#[test]
fn a_stored_transcript_that_cannot_be_read() {
    for (format, content, state) in [
        ("new-jsonl", EXAMPLE, "newer format"),
        (
            "generic-jsonl",
            &EXAMPLE.replace("\"v\":1", "\"v\":2"),
            "newer format",
        ),
        ("generic-jsonl", "no header\n", "damaged"),
    ] {
        let fixture = stored_as(format, content);
        for form in ["text", "markdown", "html"] {
            let err = fixture.refused(&["transcript", KEY, "--format", form]);
            let next = match state {
                "damaged" => "Run 'gitregister doctor'",
                _ => "Update gitregister",
            };
            assert!(err.contains(next), "{err}");
        }
        let ran = fixture.run(&["transcript", KEY, "--json"]);
        let json = ran.json();
        let word = json.get("transcript").unwrap().get("state").unwrap();
        assert_eq!((ran.status, word.as_str()), (2, Some(state)));
    }
    let fixture = stored_as("generic-jsonl", EXAMPLE);
    assert!(fixture.ok(&["transcript", KEY]).contains("Pick up"));
}

// REQ-QUERY-005, FORMATS section 4: the files of the session are right, and the commit around them is not the one that the
// format fixes for them.
#[test]
fn another_commit_around_the_right_files_is_damage() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let name = register_kernel::names::session_ref(key().id().as_str()).unwrap();
    let directory = format!("snapshots/{}", fixture.snapshots(KEY)[0].as_str());
    let [manifest, transcript] = ["manifest", "transcript"].map(|part| {
        let path = format!("{directory}/{part}");
        let object = format!("{name}:{path}");
        let content = plant::git_with(&fixture.store(), &["cat-file", "blob", &object], b"");
        // The end of the last line is not in what the helper gives.
        file(path, content + if part == "transcript" { "\n" } else { "" })
    });
    fixture.replace_content(KEY, &[session_format(), manifest, transcript]);
    let err = fixture.refused(&["transcript", KEY]);
    assert!(
        err.contains("is damaged") && err.contains("'gitregister doctor'"),
        "{err}"
    );
    let json = fixture.run(&["transcript", KEY, "--json"]).json();
    let state = json.get("transcript").unwrap().get("state").unwrap();
    assert_eq!(state.as_str(), Some("damaged"));
}

// REQ-QUERY-005: the advice for a transcript that is not here is right.
#[test]
fn a_file_that_is_imported_again_is_here_again() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    let whole = fixture.ok(&["transcript", KEY]);
    fixture.forget(KEY);
    assert_eq!(fixture.run(&["transcript", KEY]).status, 2);
    fixture.imported(EXAMPLE);
    assert_eq!(fixture.ok(&["transcript", KEY]), whole);
}

// REQ-CAPTURE-005: both states of a session can be read, by enough digits of their IDs.
#[test]
fn both_captures_of_a_diverged_session() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(&[EXAMPLE, MORE].concat());
    let first = fixture.state().current()[0].as_str().to_string();
    fixture.imported(&EXAMPLE.replace("Pick up", "Leave"));
    let state = fixture.state();
    let other = state
        .current()
        .iter()
        .find(|id| id.as_str() != first)
        .unwrap();
    let other = other.as_str();
    let ran = fixture.run(&["transcript", KEY]);
    assert_eq!(ran.status, 0);
    assert!(ran.out.contains("Pick up") && !ran.out.contains("Leave issue"));
    let note = |this: &str, other: &str| {
        format!(
            "gitregister: {KEY} has diverged: this is snapshot {}. Print the others with --snapshot {}.\n",
            &this[..12],
            &other[..12]
        )
    };
    assert_eq!(ran.err, note(&first, other));
    for name in [other, &other[..8], &other[..12].to_uppercase()] {
        let ran = fixture.run(&["transcript", KEY, "--snapshot", name]);
        assert!(ran.out.contains("Leave issue") && !ran.out.contains("Pick up"));
        assert_eq!((ran.status, ran.err), (0, note(other, &first)));
    }
    let same = fixture.run(&["transcript", KEY, "--snapshot", &first]);
    assert_eq!(same.out, ran.out);
    for (name, says) in [
        (&other[..7], "is no snapshot ID"),
        ("nothexdigits", "is no snapshot ID"),
        (
            &"0".repeat(64),
            "has no current snapshot whose ID starts with",
        ),
        (&"0".repeat(65), "is no snapshot ID"),
    ] {
        let err = fixture.refused(&["transcript", KEY, "--snapshot", name]);
        assert!(err.contains(says), "{err}");
    }

    // One is scrubbed: the other is the session, and this one was removed.
    let id = |start: &str| {
        let mut all = state.current().iter();
        all.find(|id| id.as_str() == start).unwrap()
    };
    fixture.add(vec![tombstone(KEY, Some(id(other)))]);
    let ran = fixture.run(&["transcript", KEY, "--snapshot", other]);
    let gone = format!(
        "gitregister: snapshot {} of {KEY} was scrubbed at 2026-11-18 11:06 UTC. 'gitregister transcript {KEY}' prints the capture that is left.\n",
        &other[..12]
    );
    assert_eq!((ran.status, ran.out, ran.err), (2, String::new(), gone));
    assert!(fixture.ok(&["transcript", KEY]).contains("Pick up"));
    fixture.add(vec![tombstone(KEY, Some(id(&first)))]);
    for arguments in [&[][..], &["--snapshot", other]] {
        let err = fixture.refused(&[&["transcript", KEY][..], arguments].concat());
        assert!(
            err.contains("no capture of my-agent:run_42 is left"),
            "{err}"
        );
    }
}

// REQ-QUERY-005, REQ-NFR-007
#[test]
fn what_cannot_be_printed_is_refused() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    for (arguments, says) in [
        (
            &["--format", "pdf"][..],
            "'pdf' is no format of a transcript",
        ),
        (&["--kind", "poem"], "'poem' is no kind of entry"),
        (
            &["--json", "--format", "html"],
            "--json and another --format",
        ),
    ] {
        let ran = fixture.run(&[&["transcript", KEY][..], arguments].concat());
        assert!(ran.status == 2 && ran.err.contains(says), "{}", ran.err);
        assert!(ran.err.ends_with("Run 'gitregister help transcript'.\n"));
    }

    // Text that names no session has none to speak of.
    let ran = fixture.run(&["transcript", "0123456789", "--json"]);
    assert_eq!((ran.status, ran.json().get("session")), (2, None));
}

/// Takes `left` bytes and then fails.
struct Closing<'c> {
    left: usize,
    writes: &'c Cell<usize>,
    kind: ErrorKind,
}

impl Write for Closing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(self.kind.into());
        }
        self.writes.set(self.writes.get() + 1);
        let taken = bytes.len().min(self.left);
        self.left -= taken;
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// REQ-QUERY-005, REQ-INST-005: a page goes out piece by piece, a reader that has gone in the middle of it ends the
// program quietly, and a full disk does not.
#[test]
fn a_page_ends_where_its_reader_does() {
    let fixture = Fixture::with_store("sha1");
    let line = |number: usize| {
        format!(
            "{{\"kind\":\"response\",\"text\":\"{number} {}\"}}\n",
            "x".repeat(1000)
        )
    };
    fixture.imported(&(EXAMPLE.to_string() + &(0..1000).map(line).collect::<String>()));
    for form in FORMS {
        for (left, kind, expected) in [
            (0, ErrorKind::BrokenPipe, 0),
            (1, ErrorKind::BrokenPipe, 0),
            (300_000, ErrorKind::BrokenPipe, 0),
            (300_000, ErrorKind::StorageFull, 2),
            (usize::MAX, ErrorKind::BrokenPipe, 0),
        ] {
            let arguments = ["transcript", KEY, "--format", form].map(OsString::from);
            let start = Start {
                called: "gitregister".as_ref(),
                arguments: &arguments,
                is_terminal: false,
            };
            let writes = Cell::new(0);
            let mut out = Closing {
                left,
                writes: &writes,
                kind,
            };
            let mut err = Vec::new();
            let status = run(&start, |_| Ok(real(&fixture.code)), &mut out, &mut err);
            let err = String::from_utf8(err).unwrap();
            assert_eq!(status, expected, "{form} {left} {err}");
            assert_eq!(
                err.contains("cannot write the output: no storage space"),
                expected == 2
            );
            assert_eq!(err.is_empty(), expected == 0);
            match left {
                usize::MAX => assert!((10..40).contains(&writes.get()), "{}", writes.get()),
                300_000 => assert!((4..8).contains(&writes.get()), "{}", writes.get()),
                _ => {}
            }
        }
    }
}

// REQ-NFR-008: colour in a terminal alone, and only for words of ours.
#[test]
fn a_terminal_gets_colours() {
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", KEY]);
    for (arguments, has_colour) in [
        (&["transcript", KEY][..], true),
        (&["show", "HEAD"], true),
        (&["transcript", KEY, "--format", "markdown"], false),
        (&["transcript", KEY, "--json"], false),
        (&["show", "HEAD", "--json"], false),
    ] {
        let given: Vec<OsString> = arguments.iter().map(OsString::from).collect();
        let print = |is_terminal| {
            let start = Start {
                called: "gitregister".as_ref(),
                arguments: &given,
                is_terminal,
            };
            let mut out = Vec::new();
            assert_eq!(
                run(
                    &start,
                    |_| Ok(real(&fixture.code)),
                    &mut out,
                    &mut Vec::new()
                ),
                0
            );
            String::from_utf8(out).unwrap()
        };
        let (coloured, plain) = (print(true), print(false));
        assert_eq!(coloured.contains('\u{1b}'), has_colour, "{arguments:?}");
        // What is as it should be has no colour.
        let is_page = arguments == ["show", "HEAD"];
        assert_eq!(coloured.contains("transcript  here\n"), is_page);
        let codes = ["\u{1b}[31m", "\u{1b}[32m", "\u{1b}[33m", "\u{1b}[0m"];
        let bare = codes
            .iter()
            .fold(coloured, |text, code| text.replace(code, ""));
        assert_eq!(bare, plain);
    }
}

/// Text that would steer a terminal, end a line, or end a string.
const HOSTILE: &str =
    "a\u{1b}[2J\u{1b}]0;x\u{7}\u{9b}31m\u{202e}b\u{200b}\u{e0041}\r\u{85}\"\\`</script>\u{1f600}";

/// The strings in a document, with the names of its members.
fn strings(json: &Json, found: &mut Vec<String>) {
    match json {
        Json::String(text) => found.push(text.clone()),
        Json::Array(items) => items.iter().for_each(|item| strings(item, found)),
        Json::Object(members) => members.iter().for_each(|(name, value)| {
            found.push(name.clone());
            strings(value, found);
        }),
        _ => {}
    }
}

// REQ-NFR-008: text from outside in every place that these commands print. `run_as` looks at every character of every
// output; here is that the text is still there, and that the JSON has the same values.
#[test]
fn hostile_text_steers_nothing() {
    let fixture = Fixture::with_store("sha1");
    let quoted = register_core::json::write(&Json::String(HOSTILE.to_string()));
    let text = format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"my-agent\",\"session\":\"run_42\",\"agent\":{quoted},\"model\":{quoted},\"client\":{quoted},\"version\":{quoted}}}\n\
         {{\"kind\":\"prompt\",\"at\":1790600000,\"text\":{quoted}}}\n\
         {{\"kind\":\"tool\",\"at\":1790600001,\"tool\":{{\"name\":{quoted},\"args\":{{{quoted}:{quoted}}},\"summary\":{quoted},\"result\":{quoted},\"status\":\"failure\"}},\"files\":[{quoted}]}}\n\
         {{\"kind\":\"response\",\"at\":1790600002,\"text\":{quoted}}}\n"
    );
    fixture.imported(&text);
    git_commit(&fixture, HOSTILE);
    fixture.ok(&["link", "HEAD", KEY]);
    // The rule for titles makes spaces of control characters. The other hidden ones stay in it.
    let shown = "31m\\u{202e}b\\u{200b}\\u{e0041}";
    for arguments in [
        &["show", "HEAD"][..],
        &["sessions"],
        &["transcript", KEY],
        &["unlink", "HEAD~1", KEY],
        &["link", "HEAD", KEY],
    ] {
        let out = fixture.ok(arguments);
        assert!(
            out.contains(shown) || arguments.contains(&"HEAD~1"),
            "{arguments:?}\n{out}"
        );
    }
    for form in ["markdown", "html"] {
        let out = fixture.ok(&["transcript", KEY, "--format", form]);
        assert!(!out.contains("</script>") || form == "markdown", "{out}");
        assert!(out.contains("[2J"));
    }
    for (arguments, least) in [
        // The subject is one line, of which Git makes its own; the title has no control characters.
        (&["show", "HEAD", "--json"][..], 1),
        (&["transcript", KEY, "--json"], 6),
    ] {
        let out = fixture.ok(arguments);
        let document = parse(
            out.trim_end().as_bytes(),
            register_core::json::Limits::TRANSCRIPT_LINE,
        );
        let mut found = Vec::new();
        strings(&document.unwrap(), &mut found);
        let whole = found.iter().filter(|text| *text == HOSTILE).count();
        assert!(whole >= least, "{arguments:?} {whole}: {found:?}");
    }
    // Names that are none, in messages, and one of a branch that is there.
    for arguments in [
        &["show", HOSTILE][..],
        &["show", &format!("{HOSTILE}..HEAD")],
        &["sessions", &format!("HEAD..{HOSTILE}")],
        &["sessions", "--provider", HOSTILE],
        &["transcript", HOSTILE],
        &["transcript", KEY, "--snapshot", HOSTILE],
        &["transcript", KEY, "--format", HOSTILE],
        &["transcript", KEY, "--kind", HOSTILE],
        &["link", "HEAD", HOSTILE],
        &["link", HOSTILE, KEY],
    ] {
        let ran = fixture.run(arguments);
        assert_eq!(
            ran.status,
            if arguments.contains(&"--provider") {
                0
            } else {
                2
            }
        );
        assert!(ran.err.lines().count() <= 1);
        let ran = fixture.run(&[arguments, &["--json"]].concat());
        ran.json();
    }
    crate::git(&fixture.code, &["branch", "b\u{202e}\u{200b}c"]);
    let ran = fixture.run(&["show", "b\u{202e}\u{200b}c~1..b\u{202e}\u{200b}c"]);
    assert_eq!(ran.status, 0);
    fixture.commits("d\u{202e}", 1_002);
    let err = fixture.refused(&["show", "d\u{202e}~1001..d\u{202e}"]);
    assert!(err.contains("d\\u{202e}~1001..d\\u{202e}"), "{err}");
}

/// A commit with this message.
fn git_commit(fixture: &Fixture, message: &str) {
    crate::git(
        &fixture.code,
        &["commit", "-q", "--cleanup=verbatim", "-m", message],
    );
}
