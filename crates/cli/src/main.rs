//! The program: gives the arguments and the machine to the library, and its answer to the system.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::env::{args_os, set_current_dir};
use std::ffi::OsString;
use std::io::{IsTerminal, stderr, stdout};
use std::path::Path;
use std::process::ExitCode;

use register_cli::{Start, run};
use register_host::{HostError, Mode, RealHost};

fn main() -> ExitCode {
    let mut arguments = args_os();
    let called = arguments.next().unwrap_or_default();
    let arguments: Vec<OsString> = arguments.collect();
    let start = Start {
        called: &called,
        arguments: &arguments,
        is_terminal: stdout().is_terminal(),
    };
    ExitCode::from(run(
        &start,
        open,
        &mut stdout().lock(),
        &mut stderr().lock(),
    ))
}

/// The machine as seen from the working directory, after changing into each directory in turn, as `git -C` does.
fn open(directories: &[&Path]) -> Result<RealHost, HostError> {
    for directory in directories {
        // For Git an empty one means to stay.
        if directory.as_os_str().is_empty() {
            continue;
        }
        set_current_dir(directory).map_err(|error| HostError::Io {
            operation: "change to the directory",
            path: directory.display().to_string(),
            kind: error.kind(),
            code: error.raw_os_error(),
        })?;
    }
    RealHost::from_process(Mode::Foreground)
}
