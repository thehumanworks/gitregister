//! The checks of the hooks (ARCHITECTURE section 5.9): whether Git and the agents call the program, and whether there is a
//! program at the place where the hooks look for it.

mod fix;
mod switch;

use register_core::install::Program;
use register_core::install::agent::{Agent, Event, Reason};
use register_core::install::git::Hook;
use register_host::{Host, HostError, Layout};

use super::checks::{Outcome, fail, ok, unreadable, warn};
use crate::install::File;
use crate::install::agents::{self, Place};
use crate::install::git_hooks::State;
use crate::install::git_hooks::setting::Owner;
use crate::install::{is_directory, is_on_path, is_program};
use switch::Switch;

/// Everything that is looked at.
pub struct Hooks {
    git: Result<State, HostError>,
    /// What switches a hook of the configuration off that is whole there, in the order of `Hook::ALL`.
    switches: [Option<Switch>; 4],
    agents: [Result<Place, String>; Agent::ALL.len()],
    /// The directory of Grok Build, once Cursor, if one is there.
    grok_build: Option<String>,
    /// The paths in the hooks where no program is.
    missing: Vec<String>,
    /// Whether `gitregister` on `PATH` runs. Asked only when a hook depends on it.
    is_on_path: Option<bool>,
    /// Whether nobody works here, so that hooks are not missed.
    is_bare: bool,
}

/// What there is to say where nobody works and no hook is.
const BARE: &str = "a bare repository records no work";

/// How one Git hook is in effect.
struct InEffect {
    by_file: Option<Program>,
    by_setting: Option<Program>,
    /// Whether a person put a call into the hook, of which nothing more is known.
    by_hand: bool,
}

impl InEffect {
    fn is(&self) -> bool {
        self.by_file.is_some() || self.by_setting.is_some() || self.by_hand
    }
}

impl Hooks {
    pub fn look(host: &mut impl Host, layout: &Layout) -> Hooks {
        let mut hooks = Hooks {
            git: State::look(host, layout),
            switches: [const { None }; 4],
            agents: Agent::ALL.map(|agent| agents::place(host, agent)),
            grok_build: grok_build(host),
            missing: Vec::new(),
            is_on_path: None,
            is_bare: layout.is_bare,
        };
        if let Ok(state) = &hooks.git {
            let each = Hook::ALL.into_iter().enumerate().zip(&mut hooks.switches);
            for ((at, hook), switch) in each {
                if in_effect(state, at, hook).0.by_setting.is_some() {
                    *switch = Switch::look(host, hook);
                }
            }
        }
        let programs = hooks.programs();
        for path in programs.iter().filter_map(Program::path) {
            if !is_program(host, path) {
                hooks.missing.push(path.to_string());
            }
        }
        let needs_path = programs.iter().any(|program| program.path().is_none());
        if needs_path || !hooks.missing.is_empty() {
            hooks.is_on_path = Some(is_on_path(host));
        }
        hooks
    }

    /// The programs that the hooks call, each once.
    fn programs(&self) -> Vec<Program> {
        let mut all = Vec::new();
        if let Ok(state) = &self.git {
            for (at, hook) in Hook::ALL.into_iter().enumerate() {
                let (in_effect, _) = in_effect(state, at, hook);
                all.extend(in_effect.by_file);
                all.extend(in_effect.by_setting);
            }
        }
        for place in self.agents.iter().flatten().filter(|place| is_used(place)) {
            all.extend(place.programs().into_iter().flatten().flatten());
        }
        let mut each: Vec<Program> = Vec::new();
        for program in all {
            if !each.contains(&program) {
                each.push(program);
            }
        }
        each
    }

    /// What is said to a person who has Grok Build. It reads the settings of Claude Code, and nothing here can turn that off.
    pub fn grok_build(&self) -> Option<Outcome> {
        let directory = self.grok_build.as_ref()?;
        Some(ok(format!(
            "{directory} is there; Grok Build (once Cursor) runs Claude Code's hooks too, and gitregister ignores those calls"
        )))
    }

    /// Whether a push starts our hook in the directory and settings Git actually uses.
    pub fn has_pre_push(&self) -> bool {
        self.git.as_ref().is_ok_and(|state| {
            Hook::ALL
                .into_iter()
                .enumerate()
                .any(|(i, hook)| hook == Hook::PrePush && in_effect(state, i, hook).0.is())
        })
    }

    /// The outcomes, in the order of the names of the checks.
    pub fn checks(&self, program: &str) -> Vec<Outcome> {
        let mut outcomes = vec![self.git(program), self.program(program)];
        let agents = self.agents.iter().zip(Agent::ALL);
        outcomes.extend(agents.map(|(place, agent)| match place {
            Ok(place) if self.is_bare && !place.has_ours() => Outcome::Skip(BARE.to_string()),
            _ => of_agent(
                place,
                agent,
                &self.command(program, self.way(), Some(agent)),
            ),
        }));
        outcomes
    }

    fn git(&self, program: &str) -> Outcome {
        let state = match &self.git {
            Ok(state) => state,
            Err(error) => return unreadable(error),
        };
        // The worst comes first: nobody can commit until it is gone.
        let alone = state.events_alone();
        if !alone.is_empty() {
            let is = if alone.len() == 1 { "is" } else { "are" };
            let commands = alone.iter();
            let commands = commands.map(|key| format!("git config --local --unset-all {key}"));
            return fail(
                format!(
                    "{} {is} set in {} without the command that belongs to it, and Git 2.54 and later refuses every commit and push because of that",
                    alone.join(" and "),
                    state.config
                ),
                commands.collect::<Vec<String>>().join(" && "),
            );
        }
        let init = self.init(program);
        let hooks = Hook::ALL.into_iter().enumerate();
        let hooks: Vec<_> = hooks
            .map(|(at, hook)| (hook.name(), self.in_effect(state, at, hook)))
            .collect();
        let wrong: Vec<String> = hooks
            .iter()
            .filter(|(_, (is, _))| !is.is())
            .map(|(name, (_, why))| {
                format!("{name} {}", why.as_deref().unwrap_or("is not installed"))
            })
            .collect();
        let is_none_there = hooks.iter().all(|(_, (is, why))| !is.is() && why.is_none());
        if is_none_there && self.is_bare {
            return Outcome::Skip(BARE.to_string());
        }
        if is_none_there {
            // Lines in a directory that the setting named before cannot be found from here. That they are not where Git
            // looks now can be said.
            let place = match (&state.hooks_path, state.in_use()) {
                (Some(_), Some(directory)) => format!(
                    " in {}, where core.hooksPath makes Git look",
                    directory.path
                ),
                _ => String::new(),
            };
            return warn(
                format!(
                    "none is installed{place}, so commits are not linked to sessions by themselves"
                ),
                init,
            );
        }
        if !wrong.is_empty() {
            let mut each = hooks.iter().enumerate();
            let is_shared = each.any(|(at, (_, (is, _)))| !is.is() && state.is_shared(at));
            let wrong_hooks = hooks.iter().zip(&self.switches);
            let wrong_hooks = wrong_hooks.filter(|((_, (is, _)), _)| !is.is());
            let switches: Vec<&Option<Switch>> = wrong_hooks.map(|(_, switch)| switch).collect();
            let mut fix = Vec::new();
            if switches.iter().any(|switch| switch.is_none()) {
                fix.push(if is_shared { self.again(program) } else { init });
            }
            fix.extend(switches.into_iter().flatten().map(Switch::away));
            let found = format!("not in effect: {}", wrong.join("; "));
            return fail(found, fix.join(" && "));
        }
        // Each of these notes everything twice.
        let names = |is_twice: &dyn Fn(&InEffect) -> bool| {
            let twice = hooks.iter().filter(|(_, (is, _))| is_twice(is));
            twice.map(|(name, _)| *name).collect::<Vec<&str>>()
        };
        let by_setting =
            names(&|is| (is.by_file.is_some() || is.by_hand) && is.by_setting.is_some());
        let by_hand = names(&|is| is.by_file.is_some() && is.by_hand);
        let twice: Vec<String> = [
            ("as files and in the configuration", by_setting),
            (
                "by the lines of init and by a call that was added by hand",
                by_hand,
            ),
        ]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .map(|(how, names)| format!("installed twice, {how}: {}", names.join(", ")))
        .collect();
        if !twice.is_empty() {
            // What a plain `init` leaves in a directory that others use: lines beside a call, and lines whose program is gone,
            // beside which it leaves the configuration too.
            let mut each = Hook::ALL.into_iter().enumerate();
            let is_left = each.any(|(at, hook)| state.is_shared(at) && state.calls_twice(at, hook));
            let fix = match is_left || self.is_missing_in_shared() {
                true => self.again(program),
                false => init,
            };
            return fail(twice.join("; "), fix);
        }
        // Git runs the hooks, and beside them it finds what a move to the configuration did not come to delete. In a directory
        // that others use, a single file without its bits can be their choice, and to delete it is no advice.
        let is_moved = hooks.iter().all(|(_, (is, _))| is.by_setting.is_some());
        let may_name = state.hooks_path.is_none() || is_moved;
        let is_named = |at: usize| {
            let hook = hooks.get(at);
            may_name && hook.is_some_and(|(_, (is, _))| is.by_setting.is_some())
        };
        let left = state.passed_by().into_iter().enumerate();
        let left = left.filter(|(at, _)| is_named(*at));
        let left: Vec<String> = left.filter_map(|(_, path)| path).collect();
        let others = state.others_passed_by().into_iter().enumerate();
        let others = others.filter(|(at, _)| is_named(*at));
        let others: Vec<(String, String)> = others.filter_map(|(_, other)| other).collect();
        // Here each is there in one way.
        let by_file = hooks.iter().filter(|(_, (is, _))| is.by_setting.is_none());
        let directory = state.in_use().map_or("", |directory| &directory.path);
        if !left.is_empty() || !others.is_empty() {
            let moved = names(&|is| is.by_setting.is_some());
            let mut found = match (is_moved, &moved[..]) {
                (true, _) => format!("the hooks are in effect in {}", state.config),
                (false, [one]) => format!(
                    "{one} is in effect in {}, and the others in {directory}",
                    state.config
                ),
                (false, some) => format!(
                    "{} are in effect in {}, and the others in {directory}",
                    some.join(" and "),
                    state.config
                ),
            };
            if !left.is_empty() {
                found.push_str(&format!(
                    ", and files that a move to there left are not deleted yet: {}; Git prints a hint about each that it passes by, because they are not executable",
                    left.join(", ")
                ));
            }
            let (paths, commands): (Vec<String>, Vec<String>) = others.into_iter().unzip();
            if !paths.is_empty() {
                found.push_str(&format!(
                    "; Git does not run the lines that are not of gitregister in {}, because the file is not executable",
                    paths.join(", nor in ")
                ));
            }
            let shared = match state.hooks_path {
                Some(_) => " --shared-hooks",
                None => "",
            };
            // First the lines of `init` go, so that a file that runs again does not note everything a second time.
            let mut fix = vec![self.command(program, &format!(" --hooks config{shared}"), None)];
            fix.extend(commands);
            return warn(found, fix.join(" && "));
        }
        match by_file.count() {
            0 => ok(format!(
                "all 4 in {}; a Git client older than 2.54 does not run them",
                state.config
            )),
            4 => ok(format!("all 4 in {directory}")),
            some => ok(format!(
                "{some} in {directory}, {} in {}; a Git client older than 2.54 does not run those",
                Hook::ALL.len().saturating_sub(some),
                state.config
            )),
        }
    }

    /// How a hook is in effect when the switches count too, and what is there of it that is not.
    fn in_effect(&self, state: &State, at: usize, hook: Hook) -> (InEffect, Option<String>) {
        let (mut is, why) = in_effect(state, at, hook);
        let Some(Switch { key, file }) = self.switches.get(at).and_then(Option::as_ref) else {
            return (is, why);
        };
        is.by_setting = None;
        let switched = format!("is in the configuration, and {key} in {file} switches it off");
        let why = why.into_iter().chain([switched]);
        (is, Some(why.collect::<Vec<String>>().join(", and ")))
    }

    /// Whether lines that a plain `init` leaves run a program that is not there.
    fn is_missing_in_shared(&self) -> bool {
        let Ok(state) = &self.git else { return false };
        let is_missing = |program: Program| {
            let path = program.path();
            path.is_none_or(|path| self.missing.iter().any(|missing| missing == path))
        };
        Hook::ALL.into_iter().enumerate().any(|(at, hook)| {
            let (is, _) = in_effect(state, at, hook);
            state.is_shared(at) && is.by_file.is_some_and(is_missing)
        })
    }

    fn program(&self, program: &str) -> Outcome {
        let programs = self.programs();
        if programs.is_empty() {
            return Outcome::Skip("no hook is installed".to_string());
        }
        let missing = self.missing.join(", ");
        let init = match self.is_missing_in_shared() {
            true => self.again(program),
            false => self.init(program),
        };
        let fix = format!("run '{init}' with the gitregister that is to be used");
        match (self.is_on_path, missing.is_empty()) {
            (Some(false), true) => fail(
                "the hooks run the gitregister on PATH, and there is none that works, so nothing is recorded",
                fix,
            ),
            (Some(false), false) => fail(
                format!(
                    "the hooks run {missing}, which is not there, and there is no gitregister on PATH, so nothing is recorded"
                ),
                fix,
            ),
            (_, false) => warn(
                format!(
                    "the hooks run {missing}, which is not there; the gitregister on PATH takes its place"
                ),
                fix,
            ),
            (_, true) => {
                let names = programs.iter();
                let names =
                    names.map(|program| program.path().unwrap_or("the gitregister on PATH"));
                ok(names.collect::<Vec<&str>>().join(", "))
            }
        }
    }
}

/// How a hook is in effect, and what is there of it that is not.
fn in_effect(state: &State, at: usize, hook: Hook) -> (InEffect, Option<String>) {
    let mut why = Vec::new();
    let mut by_file = None;
    let by_hand = state
        .in_use()
        .is_some_and(|directory| directory.is_by_hand(at, hook));
    match state
        .in_use()
        .and_then(|directory| directory.program(at, hook))
    {
        Some(Ok(program)) => by_file = Some(program),
        Some(Err(problem)) => why.push(problem.to_string()),
        None => {}
    }
    if let Some(hooks_path) = &state.hooks_path
        && state.own.program(at, hook).is_some()
    {
        why.push(format!(
            "is a file in {}, which Git does not use because core.hooksPath is {:?}",
            state.own.path, hooks_path.value
        ));
    }
    let mut by_setting = None;
    let settings = state.settings.get(at);
    if let Some(setting) = settings.filter(|setting| setting.owner(hook) == Owner::Ours) {
        match setting.program(hook) {
            Some(_) if !state.git_runs_configured_hooks => why.push(
                "is in the configuration, and this Git does not run hooks from there".to_string(),
            ),
            Some(program) => by_setting = Some(program),
            None => {
                why.push("is in the configuration, and not as this version writes it".to_string())
            }
        }
    }
    let why = (!why.is_empty()).then(|| why.join(", and "));
    let in_effect = InEffect {
        by_file,
        by_setting,
        by_hand,
    };
    (in_effect, why)
}

/// Whether the agent is found, or somebody asked for its hooks without that.
fn is_used(place: &Place) -> bool {
    place.is_found || place.has_ours()
}

/// The first directory of the program that is in the user's home.
fn grok_build(host: &mut impl Host) -> Option<String> {
    let home = host.env("HOME").filter(|home| home.starts_with('/'))?;
    let directories =
        [".cursor", ".grok"].map(|name| format!("{}/{name}", home.trim_end_matches('/')));
    let mut directories = directories.into_iter();
    directories.find(|directory| is_directory(host, directory))
}

/// `init` is the command that adds the hooks of this agent.
fn of_agent(place: &Result<Place, String>, agent: Agent, init: &str) -> Outcome {
    let place = match place {
        Ok(place) if is_used(place) => place,
        Ok(place) => return Outcome::Skip(place.is_absent.clone()),
        Err(why) => return Outcome::Skip(why.clone()),
    };
    let path = &place.path;
    let programs = match place.programs() {
        Ok(programs) => programs,
        Err(reason @ Reason::SomebodysExtension) => {
            return warn(
                format!("{path} cannot be used: {reason}"),
                format!("move this file aside, then run '{init}'"),
            );
        }
        Err(reason) => return warn(format!("{path} cannot be used: {reason}"), init),
    };
    let events = Event::ALL.into_iter().zip(&programs);
    let events = events.filter(|(event, _)| agent.events().contains(event));
    let missing = events.filter(|(_, program)| program.is_none());
    let missing: Vec<&str> = missing.map(|(event, _)| event.name()).collect();
    if missing.is_empty() {
        return ok(match agent {
            Agent::ClaudeCode | Agent::Antigravity => format!("hooks in {path}"),
            Agent::Pi => format!("extension in {path}"),
            Agent::Codex => format!(
                "hooks in {path}; whether you have reviewed them in codex (/hooks), without which it does not run them, cannot be seen from here"
            ),
        });
    }
    let found = match (&place.file, missing.len() == agent.events().len()) {
        (File::Other { why, .. }, _) => format!("{path} has not all of the hooks, and {why}"),
        // Nothing in the environment of its commands names the session.
        (_, true) if agent == Agent::Antigravity => {
            format!("no hooks in {path}, so its sessions are not recorded by themselves")
        }
        (_, true) => format!("no hooks in {path}, so its sessions are found only by their commits"),
        (_, false) => format!("{path} has no hook for {}", missing.join(", ")),
    };
    warn(found, init)
}
