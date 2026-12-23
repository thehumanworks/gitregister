//! The measurement for REQ-NFR-004. It runs only on request, because its result is a number to read:
//!
//! `GITREGISTER_MEASURE=1 cargo test --release -p gitregister --test cli measure -- --nocapture`

use std::time::{Duration, Instant};

use register_adapters::{Format, Limits as ReaderLimits, facts};
use register_core::detect::Custom;
use register_core::redaction::{Options, redact_transcript};
use register_kernel::sha256::hex_digest;

use crate::Fixture;
use crate::disturbed::Disturbed;
use crate::import::{EXAMPLE, word};

const BYTES: usize = 30 * 1024 * 1024;
const TIMES: usize = 7;

/// A transcript of about 30 MiB: prompts, tool calls with long results, and a secret in every fiftieth entry.
fn large() -> String {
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
