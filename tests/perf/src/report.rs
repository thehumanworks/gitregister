//! The report: every number that the requirements name, beside its bound.

use std::path::Path;

use crate::fixture::counts;
use crate::place::Error;
use crate::results::{COMMANDS, Results, Row};
use crate::size::Kind;
use crate::stats::{QUIET, is_quiet, milliseconds};

/// What REQ-NFR-004 and REQ-NFR-005 name, and the measurements that say it, by the beginning of their names.
const NAMED: [(&str, &str, &[&str]); 7] = [
    (
        "REQ-NFR-004",
        "Each Git hook returns within 20 ms",
        &[
            "post-commit",
            "post-rewrite",
            "pre-push",
            "prepare-commit-msg",
        ],
    ),
    (
        "REQ-NFR-004",
        "Processing a commit afterwards takes under 1 s",
        &["a commit of "],
    ),
    (
        "REQ-NFR-004",
        "Capturing a 30 MiB transcript takes under 2 s",
        &[
            "an answer in a session of 30 MiB",
            "import of a transcript of 30 MiB",
        ],
    ),
    (
        "REQ-NFR-005",
        "`show` for one commit answers in under 100 ms",
        &["show <commit>"],
    ),
    (
        "REQ-NFR-005",
        "Recording a link takes under 100 ms",
        &["link <commit>"],
    ),
    (
        "REQ-NFR-005",
        "Verifying 100 new ledger commits takes under 1 s",
        &["verify, 100 new"],
    ),
    (
        "REQ-NFR-005",
        "A full `verify` takes under 60 s",
        &["verify --full"],
    ),
];

/// The report as Markdown, from what the other commands kept.
pub fn report(dir: &Path) -> Result<String, Error> {
    let mut found = Vec::new();
    for kind in Kind::ALL {
        for command in COMMANDS {
            if let Some(results) = Results::load(dir, kind.name(), command)? {
                found.push((kind, command, results));
            }
        }
    }
    if found.is_empty() {
        return Err(format!("nothing was measured in {}", dir.display()));
    }
    let mut lines = vec!["# Performance".to_string(), String::new()];
    let loads: Vec<f64> = found
        .iter()
        .flat_map(|(_, _, one)| one.loads.clone())
        .collect();
    let most = loads.iter().copied().fold(0.0, f64::max);
    lines.push(match is_quiet(&loads) {
        true => format!("quiet: yes (no load average above {QUIET}, the highest was {most:.2})"),
        false => format!("quiet: no (the highest load average was {most:.2}; a quiet machine has at most {QUIET})"),
    });
    lines.push(String::new());
    lines.push(HOW.trim().to_string());
    lines.push(String::new());

    lines.extend(["## The machine".to_string(), String::new()]);
    lines.extend(table(&["What", "Value"], &facts(&found)));
    lines.extend(["## The fixtures".to_string(), String::new()]);
    for kind in Kind::ALL {
        if let Ok(counts) = counts(dir, kind) {
            lines.push(format!("- `{}`: {counts}", kind.name()));
        }
    }
    lines.push(String::new());

    for kind in Kind::ALL {
        let of_kind = found.iter().filter(|(one, _, _)| *one == kind);
        let rows: Vec<&Row> = of_kind.flat_map(|(_, _, one)| &one.rows).collect();
        if rows.is_empty() {
            continue;
        }
        lines.push(format!("## What the requirements name, `{}`", kind.name()));
        lines.push(String::new());
        let head = [
            "Requirement",
            "Measurement",
            "Bound",
            "p95",
            "Median",
            "Max",
            "Runs",
            "Git",
            "Result",
        ];
        lines.extend(table(&head, &named(&rows)));
        lines.push(format!("## What else was measured, `{}`", kind.name()));
        lines.push(String::new());
        let others = rows.iter().filter(|row| !is_named(row));
        let others: Vec<_> = others
            .map(|row| {
                let time = |time| format!("{} ms", milliseconds(time));
                let (p95, median, max) = (time(row.p95), time(row.median), time(row.max));
                vec![
                    code(&row.name),
                    p95,
                    median,
                    max,
                    row.runs.to_string(),
                    row.git.to_string(),
                ]
            })
            .collect();
        lines.extend(table(
            &["Measurement", "p95", "Median", "Max", "Runs", "Git"],
            &others,
        ));
        lines.push(format!(
            "## What Git was asked for, and memory, `{}`",
            kind.name()
        ));
        lines.push(String::new());
        let asked: Vec<_> = rows
            .iter()
            .map(|row| vec![code(&row.name), row.memory(), row.profile()])
            .collect();
        lines.extend(table(
            &["Measurement", "Memory", "Processes of Git in one run"],
            &asked,
        ));
    }
    lines.extend(slow(&found));
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.push(String::new());
    Ok(lines.join("\n"))
}

const HOW: &str = "
Wall times include starting the program and its Git processes. A hook is the file that `init` wrote, called as Git
calls it. Post-hook work is timed from the start of the hook until the ledger has the new link or the queue is empty.

By default `perf` runs up to 20 warm-ups (`--warm-ups`) followed by up to 200 timed runs (`--runs`). The time limit
(`--seconds`, default 20) applies to each measurement. Warm-ups stop after exceeding a fifth of that limit. The clock
then restarts. The time limit can end sampling only after at least three timed runs. A `--runs` limit of one or two
still takes precedence.

`Runs` gives the actual sample count for each row. Saved results omit the configured limits and the warm-up count.
With fewer than 20 samples the 95th percentile is the slowest run. A bound is met when the 95th percentile is below it.
One extra run outside the sample provides the Git process count (`Git`) and the program's peak memory excluding Git
(`Memory`).

The machine table gives the measured program's `--version`. The checkout row shows the revision in the `perf` source
directory at measurement time. The measured binary's build commit may differ.
";

/// Every number of the requirements, with a line that says so when it was not measured.
fn named(rows: &[&Row]) -> Vec<Vec<String>> {
    let mut lines = Vec::new();
    for (requirement, words, names) in NAMED {
        let head = || format!("{requirement}: {words}");
        for name in names {
            let found: Vec<_> = rows
                .iter()
                .filter(|row| row.name.starts_with(name))
                .collect();
            if found.is_empty() {
                let mut line = vec![head(), code(name)];
                line.extend(["-"; 6].map(String::from));
                line.push("**not measured**".to_string());
                lines.push(line);
            }
            for row in found {
                let time = |time| format!("{} ms", milliseconds(time));
                let verdict = match row.is_met() {
                    Some(false) => format!("**{}**", row.verdict()),
                    _ => row.verdict().to_string(),
                };
                lines.push(vec![
                    head(),
                    code(&row.name),
                    row.bound.map_or("-".to_string(), time),
                    time(row.p95),
                    time(row.median),
                    time(row.max),
                    row.runs.to_string(),
                    row.git.to_string(),
                    verdict,
                ]);
            }
        }
    }
    lines
}

fn is_named(row: &Row) -> bool {
    let mut names = NAMED.iter().flat_map(|(_, _, names)| *names);
    names.any(|name| row.name.starts_with(name))
}

/// The machine and the programs once, and the times and loads of each command.
fn facts(found: &[(Kind, &str, Results)]) -> Vec<Vec<String>> {
    let mut lines: Vec<Vec<String>> = Vec::new();
    for (kind, command, results) in found {
        for (name, value) in &results.facts {
            let label = match name.as_str() {
                "gitregister" => "measured gitregister version",
                "source" => "perf checkout at measurement time",
                other => other,
            };
            let line = vec![label.to_string(), value.clone()];
            // Two values for one name mean that the commands did not run with the same programs. Both are shown.
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        let loads: Vec<String> = results
            .loads
            .iter()
            .map(|load| format!("{load:.2}"))
            .collect();
        let name = format!("load average, `{command}` in `{}`", kind.name());
        lines.push(vec![name, format!("{} (start, end)", loads.join(", "))]);
    }
    lines
}

/// Where the time goes, for each number that misses its bound.
fn slow(found: &[(Kind, &str, Results)]) -> Vec<String> {
    let mut lines = Vec::new();
    for (kind, _, results) in found {
        for row in results
            .rows
            .iter()
            .filter(|row| row.is_met() == Some(false))
        {
            lines.push(format!("### {}, `{}`", code(&row.name), kind.name()));
            lines.push(String::new());
            lines.push(format!(
                "One run took {} ms while each Git was watched (this makes a run slower). Its processes of Git, some of which run at the same time or wait for the program:",
                milliseconds(row.counted)
            ));
            lines.extend([String::new(), "```text".to_string()]);
            lines.extend(row.started.iter().cloned());
            lines.extend(["```".to_string(), String::new()]);
        }
    }
    if !lines.is_empty() {
        lines.splice(
            0..0,
            [
                "## Where the time goes when a bound is missed".to_string(),
                String::new(),
            ],
        );
    }
    lines
}

fn code(text: &str) -> String {
    format!("`{text}`")
}

fn table(head: &[&str], rows: &[Vec<String>]) -> Vec<String> {
    let line = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
    let cell = |text: &str| text.replace('|', "\\|");
    let mut lines = vec![
        line(head.iter().map(|text| cell(text)).collect()),
        line(vec!["---".to_string(); head.len()]),
    ];
    lines.extend(
        rows.iter()
            .map(|row| line(row.iter().map(|text| cell(text)).collect())),
    );
    lines.push(String::new());
    lines
}
