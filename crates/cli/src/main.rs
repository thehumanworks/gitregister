//! The `gitregister` command: argument parsing, command dispatch and the wiring of the other crates.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::ffi::OsString;
use std::io::{self, Write};
use std::process::ExitCode;

const VERSION: &str = "0.1.0";

const USAGE: &str = "\
gitregister records AI coding-agent sessions and links them to the Git commits they produced.

Usage: gitregister [--help | --version]

Options:
  --help     Print this text
  --version  Print the version

There are no commands yet.
";

#[derive(Debug, PartialEq, Eq)]
enum Request {
    Help,
    Version,
    Unknown(OsString),
}

fn main() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match parse(&arguments) {
        Request::Help => print(USAGE),
        Request::Version => print(&format!("gitregister {VERSION}\n")),
        Request::Unknown(argument) => {
            // The debug form keeps an argument with a line break, or one that isn't UTF-8, on one line.
            // If standard error is closed, the exit code still tells.
            let _ = writeln!(
                io::stderr(),
                "gitregister: unknown argument {argument:?}; run 'gitregister --help' for usage"
            );
            ExitCode::from(2)
        }
    }
}

fn parse(arguments: &[OsString]) -> Request {
    let request = match arguments.first() {
        None => return Request::Help,
        Some(first) if first == "--help" => Request::Help,
        Some(first) if first == "--version" => Request::Version,
        Some(first) => return Request::Unknown(first.clone()),
    };
    match arguments.get(1) {
        None => request,
        Some(extra) => Request::Unknown(extra.clone()),
    }
}

/// Unlike `print!`, this doesn't panic if the reader has gone, as in `gitregister --help | head -1`.
fn print(text: &str) -> ExitCode {
    let mut stdout = io::stdout().lock();
    match stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr(), "gitregister: can't write the output: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Request, VERSION, parse};
    use std::ffi::OsString;

    #[test]
    fn arguments_choose_the_request() {
        let unknown = |argument: &str| Request::Unknown(OsString::from(argument));
        let cases: [(&[&str], Request); 9] = [
            (&[], Request::Help),
            (&["--help"], Request::Help),
            (&["--version"], Request::Version),
            (&["--versions"], unknown("--versions")),
            (&["show"], unknown("show")),
            (&[""], unknown("")),
            (&["--version", "extra"], unknown("extra")),
            (&["--help", "--nope"], unknown("--nope")),
            (&["--nope", "--help"], unknown("--nope")),
        ];
        for (arguments, expected) in cases {
            let given: Vec<OsString> = arguments.iter().map(OsString::from).collect();
            assert_eq!(parse(&given), expected, "{arguments:?}");
        }
    }

    #[test]
    fn the_version_is_the_package_version() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    }
}
