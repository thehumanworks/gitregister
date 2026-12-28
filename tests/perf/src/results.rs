//! What a run found, as a person reads it and as it is kept for the report.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::measure::profile;
use crate::place::{Error, make_dir, read, write};
use crate::stats::milliseconds;

/// One measurement.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub name: String,
    pub bound: Option<Duration>,
    pub runs: usize,
    pub median: Duration,
    pub p95: Duration,
    pub max: Duration,
    /// How many processes of Git one run started.
    pub git: usize,
    /// The most memory of the program in one run, in bytes.
    pub memory: Option<u64>,
    /// What the run took in which Git was counted, which is slower than the others.
    pub counted: Duration,
    /// The commands of Git in that run, each with its time.
    pub started: Vec<String>,
}

impl Row {
    /// Whether the bound was kept, if there is one.
    pub fn is_met(&self) -> Option<bool> {
        self.bound.map(|bound| self.p95 < bound)
    }

    pub fn verdict(&self) -> &'static str {
        match self.is_met() {
            Some(true) => "met",
            Some(false) => "missed",
            None => "no bound",
        }
    }

    pub fn memory(&self) -> String {
        let mib = |bytes| format!("{} MiB", bytes / (1024 * 1024));
        self.memory.map_or("-".to_string(), mib)
    }

    /// The line that a command prints.
    pub fn line(&self) -> String {
        let bound = self.bound.map(milliseconds);
        let bound = bound.map_or(String::new(), |bound| {
            format!(" (bound {bound} ms: {})", self.verdict())
        });
        format!(
            "{}: median {} ms, p95 {} ms, max {} ms, {} runs; {} Git processes; memory {}{bound}",
            self.name,
            milliseconds(self.median),
            milliseconds(self.p95),
            milliseconds(self.max),
            self.runs,
            self.git,
            self.memory(),
        )
    }

    /// What Git was asked for, in short.
    pub fn profile(&self) -> String {
        profile(&self.started)
    }
}

/// What one command of this program found in one fixture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    /// The machine, the programs, the fixture and the times of the run.
    pub facts: Vec<(String, String)>,
    /// The load averages at the start and at the end.
    pub loads: Vec<f64>,
    pub rows: Vec<Row>,
}

/// The commands whose results a report has.
pub const COMMANDS: [&str; 3] = ["hooks", "ledger", "drain"];

fn file(dir: &Path, format: &str, command: &str) -> PathBuf {
    dir.join("results").join(format!("{format}.{command}"))
}

impl Results {
    pub fn save(&self, dir: &Path, format: &str, command: &str) -> Result<(), Error> {
        make_dir(&dir.join("results"))?;
        write(&file(dir, format, command), self.written())
    }

    /// What was kept, or none if the command was not run for this fixture.
    pub fn load(dir: &Path, format: &str, command: &str) -> Result<Option<Results>, Error> {
        let file = file(dir, format, command);
        if !file.is_file() {
            return Ok(None);
        }
        let kept = Results::read(&read(&file)?);
        kept.map(Some).ok_or(format!(
            "{} is of no use; run '{command}' again",
            file.display()
        ))
    }

    /// Lines of words with tabs between them. The first word says what the line is.
    fn written(&self) -> String {
        let mut lines = Vec::new();
        let plain = |text: &str| text.replace(['\t', '\n'], " ");
        for (name, value) in &self.facts {
            lines.push(format!("fact\t{}\t{}", plain(name), plain(value)));
        }
        lines.extend(self.loads.iter().map(|load| format!("load\t{load}")));
        for row in &self.rows {
            let ns = |time: Duration| time.as_nanos().to_string();
            let numbers = [
                row.bound.map_or("-".to_string(), ns),
                row.runs.to_string(),
                ns(row.median),
                ns(row.p95),
                ns(row.max),
                row.git.to_string(),
                row.memory
                    .map_or("-".to_string(), |bytes| bytes.to_string()),
                ns(row.counted),
            ];
            lines.push(format!("row\t{}\t{}", plain(&row.name), numbers.join("\t")));
            lines.extend(row.started.iter().map(|one| format!("git\t{}", plain(one))));
        }
        lines.push(String::new());
        lines.join("\n")
    }

    fn read(text: &str) -> Option<Results> {
        let mut results = Results::default();
        for line in text.lines() {
            let words: Vec<&str> = line.split('\t').collect();
            match words.as_slice() {
                ["fact", name, value] => {
                    results.facts.push((name.to_string(), value.to_string()));
                }
                ["load", load] => results.loads.push(load.parse().ok()?),
                ["git", one] => results.rows.last_mut()?.started.push(one.to_string()),
                [
                    "row",
                    name,
                    bound,
                    runs,
                    median,
                    p95,
                    max,
                    git,
                    memory,
                    counted,
                ] => {
                    let ns = |word: &str| word.parse().ok().map(Duration::from_nanos);
                    results.rows.push(Row {
                        name: name.to_string(),
                        bound: ns(bound),
                        runs: runs.parse().ok()?,
                        median: ns(median)?,
                        p95: ns(p95)?,
                        max: ns(max)?,
                        git: git.parse().ok()?,
                        memory: memory.parse().ok(),
                        counted: ns(counted)?,
                        started: Vec::new(),
                    });
                }
                _ => return None,
            }
        }
        Some(results)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(p95: u64, bound: Option<u64>) -> Row {
        Row {
            name: "a hook".to_string(),
            bound: bound.map(Duration::from_millis),
            runs: 200,
            p95: Duration::from_millis(p95),
            started: vec!["1.0 ms  log -1".to_string()],
            git: 1,
            ..Row::default()
        }
    }

    // "Within 20 ms" is kept by less than 20 ms, as the other bounds say "under".
    #[test]
    fn a_bound_is_kept_by_less_than_it() {
        assert_eq!(row(19, Some(20)).verdict(), "met");
        assert_eq!(row(20, Some(20)).verdict(), "missed");
        assert_eq!(row(20, None).verdict(), "no bound");
    }

    #[test]
    fn results_are_read_as_they_were_written() {
        let results = Results {
            facts: vec![("Git".to_string(), "git version 2".to_string())],
            loads: vec![0.5, 1.25],
            rows: vec![
                row(19, Some(20)),
                Row {
                    memory: Some(7),
                    started: Vec::new(),
                    ..row(3, None)
                },
            ],
        };
        assert_eq!(Results::read(&results.written()), Some(results));
        assert_eq!(Results::read("row\tx"), None);
        assert_eq!(Results::read("git\tx"), None);
    }
}
