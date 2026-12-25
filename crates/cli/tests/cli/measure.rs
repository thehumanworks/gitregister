//! The measurements for REQ-NFR-004 and REQ-NFR-005. They run only on request, because their results are numbers to read:
//!
//! `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli measure -- --nocapture`

use std::process::Command;
use std::time::{Duration, Instant};

use register_adapters::{Format, Limits as ReaderLimits, facts};
use register_core::detect::Custom;
use register_core::redaction::{Options, redact_transcript};
use register_kernel::sha256::hex_digest;

use crate::disturbed::Disturbed;
use crate::import::{EXAMPLE, word};
use crate::{Fixture, make, run_on};

const BYTES: usize = 30 * 1024 * 1024;
const TIMES: usize = 15;

/// A transcript of about 30 MiB: prompts, tool calls with long results, and a secret in every fiftieth entry.
pub fn large() -> String {
    let mut text: String = EXAMPLE.split_inclusive('\n').take(1).collect();
    let mut number = 0;
    while text.len() < BYTES {
        let secret = match number % 50 {
            0 => concat!(
                "export GITHUB_TOKEN=ghp",
                "_0123456789abcdefghijklmnopqrstuvwxyz"
            ),
            _ => "cargo test --workspace",
        };
        let at = 1_790_000_000 + number;
        let result = format!("line {number} of the output: ok, 0 failed;\\n").repeat(40);
        text += &format!(
            "{{\"kind\":\"tool\",\"at\":{at},\"end\":{at},\"tool\":{{\"name\":\"Bash\",\"args\":{{\"command\":\"{secret}\"}},\"result\":\"{result}\",\"status\":\"success\"}},\"shell\":true}}\n"
        );
        number += 1;
    }
    text
}

fn median(mut times: Vec<Duration>) -> f64 {
    times.sort();
    times[times.len() / 2].as_secs_f64() * 1000.0
}

fn time(name: &str, mut job: impl FnMut()) {
    let one = |_| {
        let start = Instant::now();
        job();
        start.elapsed()
    };
    let times = (0..TIMES).map(one).collect();
    println!("{name}: median {:.0} ms of {TIMES}", median(times));
}

// REQ-NFR-004
#[test]
fn measure() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let text = large();
    println!("{} bytes, {} lines", text.len(), text.lines().count());
    let custom = Custom::none();
    let options = Options {
        custom: &custom,
        max_bytes: 32 * 1024 * 1024,
        line: ReaderLimits::TRANSCRIPT.line,
    };
    let redacted = redact_transcript(text.as_bytes(), &options).unwrap();
    println!("{} redactions", redacted.found.len());
    let stored = redacted.transcript.as_bytes();

    let fixture = Fixture::with_store("sha1");
    fixture.put(&text);
    time("read", || {
        drop(std::fs::read(fixture.transcript()).unwrap())
    });
    time("redact", || {
        drop(redact_transcript(text.as_bytes(), &options))
    });
    time("facts", || {
        drop(facts(
            Format::GenericJsonl,
            stored,
            ReaderLimits::TRANSCRIPT,
        ));
    });
    time("hash once", || drop(hex_digest(stored)));

    let (mut captures, mut in_git) = (Vec::new(), Vec::new());
    let mut last = text.clone();
    for number in 0..TIMES {
        last += &format!("{{\"kind\":\"prompt\",\"text\":\"more {number}\"}}\n");
        fixture.put(&last);
        let mut machine = Disturbed::new(&fixture.code);
        let start = Instant::now();
        let ran = fixture.import_with(&mut machine);
        captures.push(start.elapsed());
        in_git.push(machine.in_git);
        assert_eq!((ran.status, word(&ran.out)), (0, "captured"), "{}", ran.err);
    }
    println!(
        "import, new or grown: median {:.0} ms of {TIMES}, of which Git {:.0} ms",
        median(captures),
        median(in_git)
    );
    let unchanged = |name| {
        let (mut imports, mut in_git, mut commands) = (Vec::new(), Vec::new(), 0);
        for _ in 0..TIMES {
            let mut machine = Disturbed::new(&fixture.code);
            let start = Instant::now();
            let ran = fixture.import_with(&mut machine);
            imports.push(start.elapsed());
            in_git.push(machine.in_git);
            commands = machine.git.len();
            assert_eq!(word(&ran.out), "unchanged");
            assert_eq!(machine.reads_of(&fixture.transcript()), 1);
        }
        println!(
            "{name}: median {:.1} ms of {TIMES}, of which {commands} commands of Git {:.1} ms",
            median(imports),
            median(in_git)
        );
    };
    unchanged("import, unchanged");
    let state = std::fs::read_to_string(fixture.state_file()).unwrap();
    for number in 1..1000 {
        let other = format!("{}/state/captured/{number:064x}", fixture.register());
        std::fs::write(other, state.replace("run.jsonl", "ran.jsonl")).unwrap();
    }
    unchanged("import, unchanged, beside 999 other sessions");
}

/// What the machine has to do beside this, in the words of `uptime`. A time says little without it.
pub fn load() -> String {
    let output = Command::new("uptime")
        .envs([crate::support::ceiling()])
        .output();
    let printed = output.map_or(Vec::new(), |output| output.stdout);
    let printed = String::from_utf8_lossy(&printed).into_owned();
    let load = printed.trim_end().rsplit_once("load average");
    load.map_or(String::new(), |(_, load)| format!("load{load}"))
}

/// How long a command takes, and how much of it is Git.
fn query(fixture: &Fixture, arguments: &[&str]) {
    queries(fixture, &arguments.join(" "), |_| {
        arguments.iter().map(|word| word.to_string()).collect()
    });
}

/// The same for a command that is another each time, given which time it is.
fn queries(fixture: &Fixture, name: &str, arguments: impl Fn(usize) -> Vec<String>) {
    let (mut times, mut in_git, mut commands) = (Vec::new(), Vec::new(), 0);
    for time in 0..TIMES {
        let arguments = arguments(time);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let arguments = arguments.as_slice();
        let mut machine = Disturbed::new(&fixture.code);
        let start = Instant::now();
        let ran = run_on(arguments, &mut machine);
        times.push(start.elapsed());
        in_git.push(machine.in_git);
        commands = machine.git.len();
        assert_eq!(ran.status, 0, "{}", ran.err);
    }
    // On a machine that does other work the fastest run says the most.
    let fastest = times.iter().min().map(Duration::as_secs_f64);
    println!(
        "{name}: fastest {:.1} ms and median {:.1} ms of {TIMES}, of which {commands} calls of Git {:.1} ms ({})",
        fastest.unwrap_or_default() * 1000.0,
        median(times),
        median(in_git),
        load()
    );
}

// REQ-NFR-005
#[test]
fn measure_queries() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    let key = "my-agent:run_42";
    let fixture = Fixture::with_store("sha1");
    fixture.imported(EXAMPLE);
    fixture.ok(&["link", "HEAD", key]);
    query(&fixture, &["show", "HEAD"]);
    // A hundred commits for each session, and four sessions for each commit.
    let links = (0..100_000).map(|number| make::link(number / 4, number / 100, number));
    fixture.add(links.collect());
    println!("with {} records", fixture.ledger().len());
    for arguments in [
        &["show", "HEAD"][..],
        &["show", "HEAD~1..HEAD"],
        &["sessions", "HEAD"],
        &["sessions"],
        &["transcript", key],
        &["link", "HEAD", key],
    ] {
        query(&fixture, arguments);
    }
    fixture.commits("long", TIMES);
    queries(&fixture, "link, a new one", |time| {
        ["link", &format!("long~{time}"), key]
            .map(str::to_string)
            .to_vec()
    });

    let fixture = Fixture::with_store("sha1");
    fixture.put(large());
    assert_eq!(fixture.import().status, 0);
    fixture.ok(&["link", "HEAD", key]);
    println!("with a transcript of 30 MiB");
    query(&fixture, &["show", "HEAD"]);
    query(&fixture, &["sessions"]);
    for form in ["text", "markdown", "json", "html"] {
        query(&fixture, &["transcript", key, "--format", form]);
    }
}
