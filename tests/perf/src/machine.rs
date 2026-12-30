//! What a report says of the machine.

use std::path::Path;
use std::process::Command;

use crate::place::{Error, Place, output};

/// The facts about the machine and the programs, each with its name.
pub fn facts(place: &Place) -> Result<Vec<(String, String)>, Error> {
    let of = |program: &str, args: &[&str]| {
        let printed = output(place.command(program, args)).unwrap_or_default();
        printed.trim().to_string()
    };
    let mut facts = vec![
        ("system", of("uname", &["-srm"])),
        ("processor", processor(&of("nproc", &[]))),
        ("file system", file_system(place)),
        ("Git", of("git", &["version"])),
    ];
    if let Some(old) = old_git() {
        facts.push(("the other Git of the dev shell", of(&old, &["version"])));
    }
    facts.push((
        "gitregister",
        of(
            &place.programs.register.display().to_string(),
            &["--version"],
        ),
    ));
    facts.push(("source", source()));
    let facts = facts.into_iter();
    Ok(facts
        .map(|(name, value)| (name.to_string(), value))
        .collect())
}

/// The old Git, which the dev shell names in this variable.
pub fn old_git() -> Option<String> {
    std::env::var("GITREGISTER_OLD_GIT").ok()
}

fn processor(count: &str) -> String {
    let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = info.lines().find(|line| line.starts_with("model name"));
    let model = model
        .and_then(|line| line.split_once(':'))
        .map(|(_, name)| name.trim());
    format!(
        "{count} cores, {}",
        model.unwrap_or("of a kind that is not known")
    )
}

/// The kind of the file system that the fixture is on.
fn file_system(place: &Place) -> String {
    let printed = output(place.command("df", &["-PT", "."])).unwrap_or_default();
    let kind = printed
        .lines()
        .nth(1)
        .and_then(|line| line.split_whitespace().nth(1));
    kind.unwrap_or("not known").to_string()
}

/// The checkout at the perf manifest path when facts are collected. Either binary may have been built elsewhere.
fn source() -> String {
    let mut command = Command::new("git");
    command.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")));
    command.args(["describe", "--always", "--dirty", "--exclude=*"]);
    output(command).map_or("not known".to_string(), |line| line.trim().to_string())
}

/// The load average over one minute.
pub fn load() -> f64 {
    let first = |text: String| text.split_whitespace().next()?.parse().ok();
    if let Some(load) = std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(first)
    {
        return load;
    }
    let printed = output(Command::new("uptime")).unwrap_or_default();
    let load = printed
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .replace(',', " ");
    first(load).unwrap_or(f64::NAN)
}
