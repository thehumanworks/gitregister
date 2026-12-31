//! The Git subcommand installed by Cargo. It has the same entry point as the standalone program.

#![forbid(unsafe_code)]

#[path = "../main.rs"]
mod program;

fn main() -> std::process::ExitCode {
    program::main()
}
