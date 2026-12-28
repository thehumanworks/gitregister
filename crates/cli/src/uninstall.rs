//! `uninstall`: takes away what `init` put into this repository, and the recorded data and the hooks of the agents only
//! when asked (REQ-INST-004).

use register_core::install::agent::Agent;
use register_host::{Layout, Locked};
use register_render::terminal::Safe;

use crate::advice;
use crate::install::agents;
use crate::install::git_hooks::State;
use crate::install::step::{Done, Step};
use crate::install::{Manner, has_register, take_lock_to_remove};
use crate::machine::Machine;
use crate::output::{Answer, Status};
use crate::place::{StoreState, enter, store_state};
use crate::status::recorded::{self, MAX_OPENED, Recorded};
use crate::words::things;

/// What a person asked for.
pub struct Asked {
    /// `--agents`.
    pub agents: bool,
    /// `--shared-hooks`: a hooks directory that is not the repository's own may be changed.
    pub shared_hooks: bool,
    /// `--delete-data`.
    pub delete_data: bool,
}

/// The answer of `gitregister uninstall`.
pub fn run(machine: &mut impl Machine, asked: &Asked, program: &str) -> Answer {
    uninstall(machine, asked, program).unwrap_or_else(Answer::failed)
}

/// The error is for what stops the command before it changes anything.
fn uninstall(machine: &mut impl Machine, asked: &Asked, program: &str) -> Result<Answer, String> {
    let of_host = |error| advice::of_host(&error, program);
    let layout = enter(machine, program)?;
    let register = layout.register();
    // Before the first look: whoever has the lock is at work with the hooks, or with what would be deleted.
    let mut lock = take_lock_to_remove(machine, &layout, program)?;
    let mut state = State::look(machine, &layout).map_err(of_host)?;
    if lock.is_none() && has_register(machine, &layout).map_err(of_host)? {
        // An `init` that began after the question whether there is a register is at work, and it has seen no lock.
        lock = take_lock_to_remove(machine, &layout, program)?;
        state = State::look(machine, &layout).map_err(of_host)?;
    }

    let mut options = String::new();
    for (is_asked, option) in [
        (asked.agents, " --agents"),
        (asked.shared_hooks, " --shared-hooks"),
    ] {
        options.push_str(if is_asked { option } else { "" });
    }
    let manner = Manner {
        is_plan: false,
        command: &format!("{program} uninstall"),
        options: &options,
    };
    let why_left = format!(
        "it has lines of gitregister that other repositories may use too; '{program} uninstall --shared-hooks' removes them"
    );
    let why_left = (!asked.shared_hooks).then_some(why_left.as_str());
    let steps = state.uninstall(machine, why_left, &manner);
    let is_still_called =
        (why_left.is_some() && state.has_shared_lines()) || state.has_call_by_hand();
    let mut has_failed = steps.iter().any(Step::has_failed);
    let mut lines = section("Git hooks:", "No Git hook of gitregister is here.", &steps);
    lines.extend(where_git_looks(&state, &steps));
    let has_register = lock.is_some();
    let lock = match asked.delete_data {
        true => lock,
        false => {
            let _ = machine.unlock(&layout.lock());
            None
        }
    };

    let steps = of_agents(machine, &layout, asked.agents, &manner);
    has_failed |= steps.iter().any(Step::has_failed);
    let nothing = "No agent has hooks of gitregister.";
    lines.extend(section("Agent hooks:", nothing, &steps));

    let mut problem = None;
    match lock {
        Some(lock) => match delete(machine, &layout, lock, program) {
            Ok(line) => lines.push(line),
            Err(error) => problem = Some(error),
        },
        None if has_register => {
            lines.push(format!("The recorded data stays in {register}: the sessions and links, the state and the queue."));
            lines.push(format!("  '{program} uninstall --delete-data' deletes it."));
            if !asked.agents && !steps.is_empty() {
                lines.push(format!("  Sessions of these agents are still noted there; '{program} pause' stops that."));
            }
            if is_still_called {
                lines.push(format!("  Commits here are still noted there, by the hooks that were left; '{program} pause' stops that."));
            }
        }
        None => lines.push("There is no recorded data here.".to_string()),
    }
    let status = match (&problem, has_failed) {
        (Some(_), _) => Status::Failed,
        (None, true) => Status::No,
        (None, false) => Status::Done,
    };
    Ok(Answer {
        problem,
        status,
        ..Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
    })
}

/// Where Git looks for hooks today, when that is not where `init` had put the files that went: somebody set `core.hooksPath`
/// after it.
fn where_git_looks(state: &State, steps: &[Step]) -> Option<String> {
    let hooks_path = state.hooks_path.as_ref()?;
    let is_gone = |step: &Step| matches!(step.done, Done::Removed | Done::Deleted);
    let is_in = |directory: &str, step: &Step| {
        let path = step.path.as_deref().and_then(|path| path.rsplit_once('/'));
        path.is_some_and(|(of, _)| of == directory.trim_end_matches('/'))
    };
    let mut steps_of_own = steps.iter().filter(|step| is_in(&state.own.path, step));
    if !steps_of_own.any(is_gone) {
        return None;
    }
    let Some(directory) = &hooks_path.directory else {
        return Some(format!(
            "  core.hooksPath is {:?} today, which leads nowhere from here.",
            hooks_path.value
        ));
    };
    let there: Vec<&Step> = steps
        .iter()
        .filter(|step| is_in(&directory.path, step))
        .collect();
    let what = if there.is_empty() {
        "gitregister has none there"
    } else if there.iter().all(|step| is_gone(step)) {
        "those of gitregister there were removed too"
    } else {
        "not all of gitregister were removed there, as said above"
    };
    Some(format!(
        "  Git looks for hooks in {} today (core.hooksPath), and {what}.",
        directory.path
    ))
}

/// Deletes the register and says what went with it. The lock is held.
fn delete(
    machine: &mut impl Machine,
    layout: &Layout,
    _: Locked,
    program: &str,
) -> Result<String, String> {
    // What cannot be counted is deleted all the same: that is what the person asked for.
    let what = match store_state(machine, layout) {
        Ok(StoreState::Absent) => "nothing was recorded in it".to_string(),
        _ => match recorded::read(machine, layout, MAX_OPENED) {
            Ok(Recorded::Opened { tally, .. }) => {
                let sessions = things(tally.sessions.len() as u64, "session");
                let links = things(tally.links as u64, "link");
                format!("{sessions} and {links} went with it")
            }
            Ok(Recorded::Named { tally, .. }) => {
                let sessions = things(tally.sessions.len() as u64, "session");
                let links = things(tally.links as u64, "link record");
                format!("{sessions} and {links} went with it")
            }
            Err(_) => "it could not be read, so what went with it was not counted".to_string(),
        },
    };
    let register = layout.register();
    let removed = machine.remove_register();
    // The file of the lock is gone too, or the system releases it when this program ends.
    let _ = machine.unlock(&layout.lock());
    let is_there = removed.and_then(|()| has_register(machine, layout));
    match is_there {
        Ok(false) => Ok(format!("Deleted {register}: {what}.")),
        Ok(true) => Err(format!(
            "{register} is still there: somebody made it again at this moment, or it could not be deleted. '{program} status' says what is in it, and '{program} uninstall --delete-data' run again deletes it."
        )),
        Err(error) => Err(advice::of_host(&error, program)),
    }
}

fn section(heading: &str, nothing: &str, steps: &[Step]) -> Vec<String> {
    if steps.is_empty() {
        return vec![nothing.to_string()];
    }
    let steps = steps.iter().flat_map(|step| step.lines(false));
    [heading.to_string()].into_iter().chain(steps).collect()
}

/// Takes the handlers out of the files of the agents, or without `are_asked` says which files have them.
fn of_agents(
    machine: &mut impl Machine,
    layout: &Layout,
    are_asked: bool,
    manner: &Manner<'_>,
) -> Vec<Step> {
    let mut steps = Vec::new();
    for agent in Agent::ALL {
        // Without a home there is no file that could have something.
        let Ok(place) = agents::place_to_change(machine, layout, agent) else {
            continue;
        };
        if are_asked {
            steps.extend(place.uninstall(machine, manner));
        } else if place.has_ours() {
            let why = match &place.why_not {
                None => {
                    "it has hooks that serve every repository of yours, and --agents removes them"
                        .to_string()
                }
                Some(why) => format!("{why}; its hooks of gitregister can only be deleted by hand"),
            };
            steps.push(place.step(Done::Left(why)));
        }
    }
    steps
}
