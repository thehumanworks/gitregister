//! The program: gives the arguments and the machine to the library, and its answer to the system.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::env::{args_os, set_current_dir};
use std::ffi::{OsStr, OsString};
use std::io::{IsTerminal, stderr, stdout};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

use register_cli::{Start, end_quietly, run, runs_in_background};
use register_host::{HostError, Mode, RealHost};

/// Runs the binary under either of its names.
pub(crate) fn main() -> ExitCode {
    let mut arguments = args_os();
    let called = arguments.next().unwrap_or_default();
    let arguments: Vec<OsString> = arguments.collect();
    if manual(&called, &arguments) {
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

/// Git handles `git register --help` itself, but sends `git register show --help` here. A Cargo installation
/// without manuals (or a machine without man) still has the executable's own help.
fn manual(called: &OsStr, arguments: &[OsString]) -> bool {
    let [name, flag] = arguments else {
        return false;
    };
    if flag != "--help"
        || Path::new(called).file_name() != Some(OsStr::new("git-register"))
        || std::env::var_os("GIT_EXEC_PATH").is_none()
    {
        return false;
    }
    use register_cli::table::{COMMANDS, find};
    let Some(command) = name.to_str().and_then(|name| find(COMMANDS, name)) else {
        return false;
    };
    Command::new("man")
        .arg(format!("git-register-{}", command.name))
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
