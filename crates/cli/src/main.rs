//! The program: gives the arguments and the machine to the library, and its answer to the system.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::env::{args_os, set_current_dir};
use std::ffi::OsString;
use std::io::{IsTerminal, stderr, stdin, stdout};
use std::path::Path;
use std::process::ExitCode;

use register_cli::{Start, end_quietly, run, runs_in_background};
use register_host::{HostError, LOOK_AT_PATHS, Mode, RealHost, answer_looks};

fn main() -> ExitCode {
    let mut arguments = args_os();
    let called = arguments.next().unwrap_or_default();
    let arguments: Vec<OsString> = arguments.collect();
    if arguments == [LOOK_AT_PATHS] {
        // Another process of this program has started this one and reads its answers. When that is gone nobody needs them.
        let _ = answer_looks(stdin(), stdout());
        return ExitCode::SUCCESS;
    }
    let mode = if runs_in_background(&arguments) {
        end_quietly();
        Mode::Background
    } else {
        Mode::Foreground
    };
    let start = Start {
        called: &called,
        arguments: &arguments,
        is_terminal: stdout().is_terminal(),
    };
    ExitCode::from(run(
        &start,
        |directories| open(directories, mode),
        &mut stdout().lock(),
        &mut stderr().lock(),
    ))
}

/// The machine as seen from the working directory, after changing into each directory in turn, as `git -C` does.
fn open(directories: &[&Path], mode: Mode) -> Result<RealHost, HostError> {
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
    RealHost::from_process(mode)
}
