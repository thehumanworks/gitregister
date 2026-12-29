//! Writes the manual pages for installation in share/man/man1.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let Some(directory) = args.next().filter(|_| args.next().is_none()) else {
        let _ = writeln!(io::stderr(), "Usage: gitregister-man <directory>");
        return ExitCode::from(2);
    };
    if let Err(error) = write(Path::new(&directory)) {
        let _ = writeln!(
            io::stderr(),
            "gitregister-man: cannot write the manuals ({error}). Choose a writable directory."
        );
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}

fn write(directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    for (name, words) in register_cli::help::manuals() {
        fs::write(directory.join(name), words)?;
    }
    Ok(())
}
