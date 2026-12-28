//! One measurement: a program is run again and again, and then once more to count what it starts and what it needs.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::place::{Error, Place, make_dir, open, output, read, shown, write};
use crate::results::Row;
use crate::stats::percentile;

/// How often each is measured.
#[derive(Clone, Copy, Debug)]
pub struct Times {
    pub warm_ups: usize,
    pub runs: usize,
    /// When a measurement has taken this long it ends, but not before it has run three times.
    pub most: Duration,
}

/// The fewest runs, however long they take.
const FEWEST: usize = 3;

/// What one run took.
#[derive(Clone, Copy, Debug, Default)]
pub struct Took {
    pub time: Duration,
    /// The most memory that the program had, in bytes. Only a counted run asks.
    pub memory: Option<u64>,
}

impl From<Duration> for Took {
    fn from(time: Duration) -> Took {
        Took { time, memory: None }
    }
}

/// Whose Git processes count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whose {
    /// Of everything that is not a drain in the background: a hook, a command.
    Foreground,
    /// Of the drain that a hook started.
    Drain,
}

/// What is measured.
#[derive(Clone, Copy, Debug)]
pub struct What<'a> {
    pub name: &'a str,
    /// What the 95th percentile must stay under, by the requirement.
    pub bound: Option<Duration>,
    pub whose: Whose,
}

/// The measurements of one command.
pub struct Bench {
    pub place: Place,
    pub times: Times,
    pub rows: Vec<Row>,
    counting: PathBuf,
}

impl Bench {
    pub fn new(place: Place, times: Times) -> Result<Bench, Error> {
        let counting = place.root.join("counting");
        make_dir(&counting)?;
        let git = output(place.command("sh", &["-c", "command -v git"]))?;
        let quoted = |path: &str| path.replace('\'', r"'\''");
        let log = counting.join("started");
        let script = COUNTER
            .replace("{git}", &quoted(git.trim()))
            .replace("{log}", &quoted(e2e::text(&log)));
        write(&counting.join("git"), script)?;
        let file = counting.join("git").display().to_string();
        output(place.command("chmod", &["755", &file]))?;
        Ok(Bench {
            place,
            times,
            rows: Vec::new(),
            counting,
        })
    }

    /// Measures. `run` prepares, runs the program once in the place that it is given, and says how long that took without
    /// the preparation. Its second argument is new for each run.
    pub fn measure(
        &mut self,
        what: What<'_>,
        mut run: impl FnMut(&Place, usize) -> Result<Took, Error>,
    ) -> Result<(), Error> {
        let mut number = 0;
        let mut one = |place: &Place| {
            number += 1;
            run(place, number - 1).map_err(|why| format!("{}: {why}", what.name))
        };
        let start = Instant::now();
        for _ in 0..self.times.warm_ups {
            one(&self.place)?;
            if start.elapsed() > self.times.most / 5 {
                break;
            }
        }
        let start = Instant::now();
        let mut times = Vec::new();
        while times.len() < self.times.runs {
            times.push(one(&self.place)?.time);
            if times.len() >= FEWEST && start.elapsed() > self.times.most {
                break;
            }
        }
        // Once more with a Git that writes down each start. This run is not one of the measured ones.
        let mut place = self.place.clone();
        place.counting = Some(self.counting.clone());
        let log = self.counting.join("started");
        write(&log, "")?;
        let counted = one(&place)?;
        place.settle()?;
        let started = started(&read(&log)?, what.whose);
        let of = |percent| percentile(&times, percent).unwrap_or_default();
        let row = Row {
            name: what.name.to_string(),
            bound: what.bound,
            runs: times.len(),
            median: of(50),
            p95: of(95),
            max: of(100),
            git: started.len(),
            memory: counted.memory,
            counted: counted.time,
            started,
        };
        print(&row.line());
        self.rows.push(row);
        Ok(())
    }

    /// Measures a command of the program, which is the same in each run.
    pub fn command(
        &mut self,
        name: &str,
        bound: Option<Duration>,
        args: &[&str],
    ) -> Result<(), Error> {
        let what = What {
            name,
            bound,
            whose: Whose::Foreground,
        };
        self.measure(what, |place, _| time(place, place.register_command(args)))
    }
}

/// A `git` that writes down who started it, for how long it ran and with which arguments, a line for each.
const COUNTER: &str = r#"#!/bin/sh
who=$(ps -ww -o args= -p "$PPID")
start=$(date +%s%N)
'{git}' "$@"
status=$?
end=$(date +%s%N)
printf '%s\t%s\t%s\n' "$who" "$((end - start))" "$(printf '%s' "$*" | tr '\n' ' ')" >> '{log}'
exit $status
"#;

/// The commands of Git that were started, each with its time in front, without the options that are the same for all.
fn started(log: &str, whose: Whose) -> Vec<String> {
    let mut found = Vec::new();
    for line in log.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(who), Some(time), Some(args)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let is_drain = who.trim_end().ends_with(" drain");
        if is_drain == (whose == Whose::Drain) {
            let ms = time.parse::<f64>().unwrap_or_default() / 1e6;
            found.push(format!("{ms:.1} ms  {}", short(args)));
        }
    }
    found
}

/// The subcommand of a command line and what follows it.
fn short(args: &str) -> String {
    let mut words = args.split_whitespace().peekable();
    while let Some(word) = words.peek() {
        match *word {
            "-c" | "-C" => drop((words.next(), words.next())),
            word if word.starts_with('-') => drop(words.next()),
            _ => break,
        }
    }
    let words: Vec<&str> = words.collect();
    let line = words.join(" ");
    match line.char_indices().nth(100) {
        Some((at, _)) => format!("{}...", &line[..at]),
        None => line,
    }
}

/// Runs a command to its end and says how long it took. What it prints is thrown away.
pub fn time(place: &Place, mut command: Command) -> Result<Took, Error> {
    let said = place.root.join("said");
    let errors = std::fs::File::create(&said).map_err(|why| why.to_string())?;
    command.stdout(Stdio::null()).stderr(errors);
    let failed = |why| format!("cannot start it: {why}");
    let is_counted = place.counting.is_some();
    let start = Instant::now();
    let mut child = command.spawn().map_err(failed)?;
    let mut memory = None;
    if is_counted {
        while child.try_wait().map_err(failed)?.is_none() {
            memory = memory_of(child.id()).max(memory);
            std::thread::sleep(Duration::from_micros(500));
        }
    }
    let status = child.wait().map_err(failed)?;
    let time = start.elapsed();
    if !status.success() {
        return Err(format!("{}: {status}\n{}", shown(&command), read(&said)?));
    }
    Ok(Took { time, memory })
}

/// The same with standard input from a file.
pub fn time_with(
    place: &Place,
    mut command: Command,
    input: &std::path::Path,
) -> Result<Took, Error> {
    command.stdin(open(input)?);
    time(place, command)
}

/// The most memory that a process had until now. None where the system has no `/proc`.
pub fn memory_of(process: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{process}/status")).ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))?;
    let kib: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
    Some(kib * 1024)
}

/// The commands that took longest, and how many there were of each kind.
pub fn profile(started: &[String]) -> String {
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for line in started {
        let command = line.split_once("  ").map_or("", |(_, command)| command);
        *kinds
            .entry(command.split(' ').next().unwrap_or(""))
            .or_default() += 1;
    }
    let kinds = kinds.iter().map(|(kind, count)| match count {
        1 => kind.to_string(),
        _ => format!("{count} {kind}"),
    });
    kinds.collect::<Vec<_>>().join(", ")
}

/// Prints a result. A reader that has gone away does not end the program, which has a copy of the fixture to remove.
pub fn print(what: &str) {
    let _ = writeln!(std::io::stdout(), "{}", what.trim_end());
}

/// Says what is being done, on standard error, where it is not in the way of the results.
pub fn say(what: &str) {
    let _ = writeln!(std::io::stderr(), "{what}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processes_of_a_hook_and_of_its_drain_are_told_apart() {
        let log = "/bin/gitregister hook post-commit\t1500000\t-c core.x=false rev-parse HEAD\n\
                   /bin/gitregister drain\t20000000\t--git-dir=/x cat-file --batch\n\nbroken\n";
        assert_eq!(started(log, Whose::Drain), ["20.0 ms  cat-file --batch"]);
        assert_eq!(started(log, Whose::Foreground), ["1.5 ms  rev-parse HEAD"]);
        assert_eq!(short("-c a.b=c -C /x --bare log -1"), "log -1");
        assert_eq!(short(&"é".repeat(101)), format!("{}...", "é".repeat(100)));
        assert_eq!(short(""), "");
    }

    #[test]
    fn a_profile_counts_the_commands() {
        let started = ["1.0 ms  log -1", "2.0 ms  cat-file a", "3.0 ms  cat-file b"];
        assert_eq!(profile(&started.map(String::from)), "2 cat-file, log");
        assert_eq!(profile(&[]), "");
    }
}
