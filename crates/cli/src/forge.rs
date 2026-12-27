//! `forge`: what is asked of GitHub or GitLab, only when somebody runs it (ARCHITECTURE section 5.11).

mod ask;
pub mod comment;
mod page;
mod sync;

use register_core::event::RemoteName;
use register_core::forge::{NoProject, Project, Servers, Setting, name};
use register_core::record::Forge;
use register_core::sync::transport::shown_url;
use register_host::transport::{Transport, TransportError};
use register_host::{HostError, Layout, Repo};

use crate::advice;
use crate::config;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::enter_store;
use crate::words::repeated;

/// The remote that is taken when there are several and none is named.
const ORIGIN: &str = "origin";

/// The arguments of `forge sync`.
pub struct Asked<'a> {
    pub range: &'a str,
    /// The remote whose forge is asked.
    pub remote: Option<&'a str>,
    /// Whether it only says what would be recorded.
    pub is_dry: bool,
}

/// The answer of `gitregister forge sync`.
pub fn sync(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    let found = enter_store(machine, program).and_then(|layout| {
        let project = project(machine, &layout, asked.remote, program)?;
        sync::find(machine, &layout, &project, asked, program)
    });
    match found {
        Ok(found) => Answer {
            json: page::json(&found, asked),
            ..Answer::done(page::lines(&found, asked, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

/// The answer of `gitregister forge comment`.
pub fn comment(machine: &mut impl Machine, asked: &comment::Asked<'_>, program: &str) -> Answer {
    let done = enter_store(machine, program).and_then(|layout| {
        let project = project(machine, &layout, asked.remote, program)?;
        let remotes = remotes(machine).map_err(|error| advice::of_host(&error, program))?;
        let remote = remote(&remotes, asked.remote)?;
        comment::keep(machine, &layout, &project, remote.as_str(), asked, program)
    });
    match done {
        Ok(done) => Answer {
            json: comment::json(&done, asked),
            ..Answer::done(comment::lines(&done, asked, program))
        },
        Err(problem) => Answer::failed(problem),
    }
}

/// The project on a forge that a remote leads to. It reaches no network.
fn project(
    machine: &mut impl Machine,
    layout: &Layout,
    named: Option<&str>,
    program: &str,
) -> Result<Project, String> {
    let setting = config::forge(machine).map_err(|error| advice::of_config(&error, program))?;
    if setting == Some(Setting::None) {
        // Whatever the remotes are.
        return Err(refused(&NoProject::SwitchedOff, ""));
    }
    let remotes = remotes(machine).map_err(|error| advice::of_host(&error, program))?;
    let remote = remote(&remotes, named)?;
    let place = Transport::new(machine, layout).remote(&remote);
    let place = place.map_err(|error| match error {
        TransportError::Host(error) => advice::of_host(&error, program),
        TransportError::Refused(refusal) => format!("{refusal}."),
        error => error.to_string(),
    })?;
    // Git fetches from the first one.
    let url = place.fetch_urls().first().map_or("", String::as_str);
    let (github, gitlab) = (
        machine.env("GITHUB_SERVER_URL"),
        machine.env("CI_SERVER_HOST"),
    );
    let servers = Servers::new(github.as_deref(), gitlab.as_deref());
    Project::find(url, setting, &servers).map_err(|why| refused(&why, remote.as_str()))
}

/// The names of the remotes that have a URL, as the configuration has them.
fn remotes(machine: &mut impl Machine) -> Result<Vec<String>, HostError> {
    let args = [
        "config",
        "--get-regexp",
        "--name-only",
        "-z",
        r"^remote\..*\.url$",
    ];
    let output = machine.git(Repo::Code, &args, b"")?;
    // 1 is for no such key at all.
    if !matches!(output.status, 0 | 1) {
        return Err(HostError::GitFailed {
            operation: "config",
            status: output.status,
        });
    }
    let printed = String::from_utf8_lossy(&output.stdout);
    let mut names: Vec<String> = Vec::new();
    for key in printed.split_terminator('\0') {
        let name = key.strip_prefix("remote.");
        let name = name.and_then(|rest| rest.strip_suffix(".url"));
        // A remote can have several URLs.
        if let Some(name) = name.filter(|name| names.iter().all(|other| other != name)) {
            names.push(name.to_string());
        }
    }
    Ok(names)
}

/// The remote to ask about: the one that is named, else the only one, else `origin`.
fn remote(remotes: &[String], named: Option<&str>) -> Result<RemoteName, String> {
    let is_there = |name: &str| remotes.iter().any(|remote| remote == name);
    let name = match (named, remotes) {
        // Somebody may have typed a URL with a password.
        (Some(name), _) if !is_there(name) => {
            return Err(format!(
                "there is no remote '{}' here. 'git remote' lists the remotes; give the name of one, and not a URL.",
                repeated(&shown_url(name))
            ));
        }
        (Some(name), _) => name,
        (None, []) => {
            return Err(
                "this repository has no remote, so there is no forge to ask. Add the one of the project with 'git remote add'."
                    .to_string(),
            );
        }
        (None, [only]) => only,
        (None, _) if is_there(ORIGIN) => ORIGIN,
        (None, _) => {
            return Err(format!(
                "this repository has several remotes, and none is called '{ORIGIN}'. Name the one of the project with --remote <name>."
            ));
        }
    };
    RemoteName::new(name).ok_or_else(|| {
        format!(
            "gitregister does not take '{}' for the name of a remote. Give it another one with 'git remote rename'.",
            repeated(name)
        )
    })
}

/// Why the remote leads to no project, and what to do. No part of its URL but the host is shown.
fn refused(why: &NoProject, remote: &str) -> String {
    match why {
        NoProject::SwitchedOff => format!(
            "{key} is 'none', so no forge is asked. 'git config --show-origin --get-all {key}' shows where it is set. Remove it there, or let this repository ask with 'git config --local {key} github', or gitlab.",
            key = config::FORGE
        ),
        NoProject::NoHost => format!(
            "the remote '{}' is on no forge: its URL is a path on this machine, or has no host that can be asked. Name another remote with --remote <name>.",
            repeated(remote)
        ),
        NoProject::UnknownHost(host) => format!(
            "nothing says which forge {host} is, and it is not guessed. Run 'git config --local {key} gitlab' if it is a GitLab, or 'git config --local {key} github' if it is a GitHub Enterprise. It has to be set in the repository itself: a value in the configuration of the user or the system does not count for this.",
            key = config::FORGE
        ),
        NoProject::NoPath { forge, host } => {
            let form = match forge {
                Forge::GitHub => "<owner>/<name>",
                Forge::GitLab => "<group>/<name>",
            };
            format!(
                "the URL of the remote '{}' names no project of {} on {host}, which has the form {form}. Check it with 'git remote --verbose'.",
                repeated(remote),
                name(*forge)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-FORGE-005, REQ-NFR-006: the remote that is named, else the only one, else `origin`.
    #[test]
    fn the_remote_is_chosen_as_the_architecture_says() {
        let of = |remotes: &[&str], named| {
            let remotes = Vec::from_iter(remotes.iter().map(|name| name.to_string()));
            remote(&remotes, named).map(|remote| remote.as_str().to_string())
        };
        let taken = |name: &str| Ok(name.to_string());
        assert_eq!(of(&["hub"], None), taken("hub"));
        assert_eq!(of(&["hub", "origin", "lab"], None), taken("origin"));
        assert_eq!(of(&["hub", "origin"], Some("hub")), taken("hub"));
        for (remotes, named, says) in [
            (&[][..], None, "has no remote"),
            (&["hub", "lab"], None, "--remote <name>"),
            (&["hub"], Some("lab"), "there is no remote 'lab'"),
            (&["a..b"], None, "git remote rename"),
        ] {
            let problem = of(remotes, named).unwrap_err();
            assert!(problem.contains(says), "{problem}");
        }
        let problem = of(&["hub"], Some("https://a:hunter2@github.com/o/r")).unwrap_err();
        assert!(!problem.contains("hunter2"), "{problem}");
    }
}
