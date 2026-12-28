//! The `init` that puts hooks right: with the options that keep it from installing what a person did not take.

use register_core::install::agent::Agent;
use register_core::install::git::{Asked, Hook, Mechanism, Way, choose};

use super::{Hooks, in_effect};
use crate::install::File;
use crate::install::agents::Place;
use crate::install::git_hooks::setting::Owner;

impl Hooks {
    /// The command that puts the hooks in order and adds nothing that this installation does not have.
    pub fn init(&self, program: &str) -> String {
        self.command(program, self.way(), None)
    }

    /// The command that writes the lines in a directory that `core.hooksPath` names, which a plain `init` leaves.
    pub(super) fn again(&self, program: &str) -> String {
        self.command(program, " --hooks files --shared-hooks", None)
    }

    /// `init` with the options for the way of the Git hooks, and with those for the agents that have hooks and the one that
    /// is `added`. Where no Git hook of ours is, somebody installs for the first time, and that takes no options.
    pub(super) fn command(&self, program: &str, way: &str, added: Option<Agent>) -> String {
        if !self.is_installed() {
            return format!("{program} init{way}");
        }
        let agents = self.agents.iter().zip(Agent::ALL);
        let agents = agents.map(|(place, agent)| (place.as_ref().ok(), agent));
        let wanted = agents
            .clone()
            .filter(|(place, agent)| place.is_some_and(Place::has_ours) || added == Some(*agent));
        let wanted: Vec<Agent> = wanted.map(|(_, agent)| agent).collect();
        // Without an option it is each agent that is found.
        let found = agents.filter(|(place, _)| place.is_some_and(|place| place.is_found));
        let found: Vec<Agent> = found.map(|(_, agent)| agent).collect();
        let options = match wanted.is_empty() {
            _ if wanted == found => String::new(),
            true => " --no-agents".to_string(),
            false => {
                let named = wanted.iter();
                named
                    .map(|agent| format!(" --agent {}", agent.name()))
                    .collect()
            }
        };
        format!("{program} init{way}{options}")
    }

    /// Whether there is something of a Git hook of ours, in effect or not.
    fn is_installed(&self) -> bool {
        let Ok(state) = &self.git else { return false };
        let mut hooks = Hook::ALL.into_iter().enumerate();
        hooks.any(|(at, hook)| {
            let (is, why) = in_effect(state, at, hook);
            is.is() || why.is_some()
        })
    }

    /// The option that keeps the Git hooks where they are, when `init` without it takes them elsewhere and with it can put
    /// all four in order.
    pub(super) fn way(&self) -> &'static str {
        let Ok(state) = &self.git else { return "" };
        let choice = |mechanism| {
            let shared_hooks = false;
            let asked = Asked {
                mechanism,
                shared_hooks,
            };
            choose(&state.found(), &asked)
        };
        let mut settings = state.settings.iter().zip(Hook::ALL);
        let has_setting = settings.any(|(setting, hook)| setting.owner(hook) == Owner::Ours);
        let mut hooks = Hook::ALL.into_iter().enumerate();
        let has_file = hooks.any(|(at, hook)| in_effect(state, at, hook).0.by_file.is_some());
        let mut hooks = Hook::ALL.into_iter().enumerate();
        // `init` writes no lines into a file that Git does not run, or that takes none.
        let mut take_lines = || {
            hooks.all(|(at, hook)| match state.own.files.get(at) {
                Some(File::Nothing) => true,
                Some(File::Regular { mode, .. }) if mode & 0o111 != 0 => {
                    state.own.program(at, hook).is_some()
                }
                _ => false,
            })
        };
        match (choice(None), has_setting, has_file) {
            (Ok(Way::OwnFiles), true, false)
                if choice(Some(Mechanism::Configuration)) == Ok(Way::Configuration) =>
            {
                " --hooks config"
            }
            (Ok(Way::Configuration), false, true) if state.hooks_path.is_none() && take_lines() => {
                " --hooks files"
            }
            _ => "",
        }
    }
}
