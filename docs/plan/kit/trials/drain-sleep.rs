//! Standalone test driver for drain-sleep.py. Nothing here is linked into the product.
#![forbid(unsafe_code)]

use register_cli::{Machine, Start};
use register_host::forge::Bounds;
use register_host::*;
use std::{
    env, fs,
    path::PathBuf,
    process::{self, ExitCode},
    thread,
    time::{Duration, Instant},
};

struct Trial {
    real: RealHost,
    offset: u64,
    directory: PathBuf,
    first: bool,
    held: bool,
}

impl Trial {
    fn before_git(&mut self, args: &[&str]) {
        if self.first && !self.held && args.contains(&"update-ref") {
            assert!(args.contains(&"--stdin"));
            self.held = true;
            publish(&self.directory, "held", process::id().to_string());
            let start = Instant::now();
            while !self.directory.join("resume").exists() {
                assert!(start.elapsed() < Duration::from_secs(60));
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

// Publish a whole message even if the other process reads immediately.
fn publish(directory: &std::path::Path, name: &str, value: String) {
    let pending = directory.join(format!("{name}.tmp"));
    fs::write(&pending, value).unwrap();
    fs::rename(pending, directory.join(name)).unwrap();
}

fn main() -> ExitCode {
    let directory = PathBuf::from(env::var_os("TRIAL_DIR").unwrap());
    let first = env::var("TRIAL_FIRST").unwrap() == "1";
    let offset = env::var("TRIAL_OFFSET_NS").unwrap().parse().unwrap();
    let args: Vec<_> = env::args_os().skip(1).collect();
    assert!(register_cli::runs_in_background(&args));
    let start = Start {
        called: std::ffi::OsStr::new("gitregister"),
        arguments: &args,
        is_terminal: false,
    };
    let run = register_cli::run(
        &start,
        |dirs| {
            assert!(dirs.is_empty());
            Ok(Trial {
                real: RealHost::from_process(Mode::Background)?,
                directory: directory.clone(),
                first,
                offset,
                held: false,
            })
        },
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    if args.len() == 1 && args[0] == "drain" {
        publish(
            &directory,
            if first { "first" } else { "second" },
            format!("{} {offset} {run}", process::id()),
        );
    }
    ExitCode::from(run)
}

// The trial script takes the unsupported-lock helper from the CLI tests and
// forwards the Host and Machine methods of this checkout to the real host.
include!(env!("TRIAL_ADAPTER"));
