//! Builds the reference fixture and measures what REQ-NFR-004 and REQ-NFR-005 bound. See [`USAGE`].

#![forbid(unsafe_code)]

mod drain;
mod fixture;
mod hooks;
mod ledger;
mod machine;
mod measure;
mod place;
mod report;
mod results;
mod size;
mod stats;
mod transcript;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use fixture::Copy;
use measure::{Bench, Times, print, say};
use place::{Error, Programs, absolute, make_dir, write};
use results::Results;
use size::Kind;

const USAGE: &str = "\
Usage: cargo build --release -p gitregister
       cargo run --release -p perf -- <command> <dir> [<options>]

Commands:
  fixture  Make the fixtures in <dir>: sha1, sha256 and absent. One that is there is left.
  hooks    Measure the hooks, in a copy of the fixture (<dir>/copy-...) that is removed at the end
  ledger   Measure the commands that read and write the register, in such a copy
  drain    Measure what happens after a hook has returned, in such a copy
  report   Print the report of what was measured last

Options:
  --format <name>    Only this fixture: sha1, sha256 or absent. The measurements take sha1 without it.
  --part <n>         fixture: a fixture of one n-th of the size, to try things out
  --program <file>   The gitregister to measure, instead of the one beside this program
  --git <file>       The git to measure with, instead of the first on PATH
  --runs <n>         How often each is measured at most (200)
  --warm-ups <n>     How many runs come before that and do not count, at most (20)
  --seconds <n>      After how long a measurement ends (20)
  --to <file>        report: write it into this file";

struct Options {
    command: String,
    dir: PathBuf,
    kinds: Vec<Kind>,
    part: usize,
    programs: Programs,
    times: Times,
    to: Option<PathBuf>,
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.is_empty() || arguments.iter().any(|one| one == "--help" || one == "-h") {
        print(USAGE);
        return ExitCode::SUCCESS;
    }
    match options(&arguments).and_then(|options| run(&options)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            say(&format!("perf: {why}"));
            ExitCode::FAILURE
        }
    }
}

fn options(arguments: &[String]) -> Result<Options, Error> {
    let mut plain = Vec::new();
    let mut kind = None;
    let mut part = 1;
    let mut times = Times {
        warm_ups: 20,
        runs: 200,
        most: Duration::from_secs(20),
    };
    let (mut program, mut git, mut to) = (None, None, None);
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        if !argument.starts_with("--") {
            plain.push(argument.clone());
            continue;
        }
        let value = arguments
            .next()
            .ok_or(format!("{argument} needs a value"))?;
        let number = || match value.parse::<usize>() {
            Ok(number) if number > 0 => Ok(number),
            _ => Err(format!("{argument} takes a number above 0, not '{value}'")),
        };
        match argument.as_str() {
            "--format" => {
                let named = Kind::ALL.into_iter().find(|kind| kind.name() == value);
                kind = Some(named.ok_or(format!("there is no fixture '{value}'"))?);
            }
            "--part" => part = number()?,
            "--runs" => times.runs = number()?,
            "--warm-ups" => times.warm_ups = number()?,
            "--seconds" => times.most = Duration::from_secs(number()? as u64),
            "--program" => program = Some(absolute(Path::new(value))?),
            "--git" => git = Some(absolute(Path::new(value))?),
            "--to" => to = Some(PathBuf::from(value)),
            _ => return Err(format!("there is no option {argument}; see --help")),
        }
    }
    let [command, dir] = plain.as_slice() else {
        return Err("it takes a command and a directory; see --help".to_string());
    };
    let kinds = match (kind, command.as_str()) {
        (Some(kind), _) => vec![kind],
        (None, "fixture") => Kind::ALL.to_vec(),
        (None, _) => vec![Kind::Reference("sha1")],
    };
    let register = program.map_or_else(beside, Ok)?;
    let git = match git {
        Some(git) => Some(git.parent().ok_or("--git takes a file")?.to_path_buf()),
        None => None,
    };
    make_dir(Path::new(dir))?;
    Ok(Options {
        command: command.clone(),
        dir: absolute(Path::new(dir))?,
        kinds,
        part,
        programs: Programs { register, git },
        times,
        to,
    })
}

/// The `gitregister` that cargo built into the directory of this program.
fn beside() -> Result<PathBuf, Error> {
    let own = std::env::current_exe().map_err(|why| why.to_string())?;
    let program = own.with_file_name("gitregister");
    if cfg!(debug_assertions) {
        say("this is not a release build: its numbers say nothing");
    }
    match program.is_file() {
        true => absolute(&program),
        false => Err(format!(
            "{} is missing: run 'cargo build --release -p gitregister' first",
            program.display()
        )),
    }
}

fn run(options: &Options) -> Result<(), Error> {
    let dir = &options.dir;
    match options.command.as_str() {
        "fixture" => {
            for kind in &options.kinds {
                fixture::build(dir, *kind, options.part, &options.programs)?;
            }
            Ok(())
        }
        "report" => {
            let report = report::report(dir)?;
            match &options.to {
                Some(file) => write(file, report),
                None => {
                    print(&report);
                    Ok(())
                }
            }
        }
        command if results::COMMANDS.contains(&command) => measured(options, command),
        command => Err(format!("there is no command '{command}'; see --help")),
    }
}

/// Runs one of the commands that measure, and keeps what it found for the report.
fn measured(options: &Options, command: &str) -> Result<(), Error> {
    for kind in &options.kinds {
        if *kind == Kind::Absent {
            return Err("'ledger' measures the fixture 'absent' beside the other one".to_string());
        }
        print(&format!(
            "{command}, {}: {}",
            kind.name(),
            fixture::counts(&options.dir, *kind)?
        ));
        let copy = Copy::new(&options.dir, *kind, &options.programs)?;
        let mut results = Results {
            facts: machine::facts(&copy.place)?,
            loads: vec![machine::load()],
            rows: Vec::new(),
        };
        let mut bench = Bench::new(copy.place.clone(), options.times)?;
        match command {
            "hooks" => hooks::run(&mut bench)?,
            "ledger" => ledger::run(&mut bench, &options.dir, &options.programs)?,
            _ => drain::run(&mut bench)?,
        }
        results.loads.push(machine::load());
        results.rows = bench.rows;
        let loads: Vec<String> = results
            .loads
            .iter()
            .map(|load| format!("{load:.2}"))
            .collect();
        print(&format!(
            "load average: {} at the start and the end",
            loads.join(" and ")
        ));
        results.save(&options.dir, kind.name(), command)?;
    }
    Ok(())
}
