//! The four Git hooks: what is there now in each of the three ways, and moving from that to one of them, or to none.

mod directory;
mod kept;
pub mod setting;

use std::time::Duration;

use register_core::install::Program;
use register_core::install::git::{Found, Holds, Hook, Way, holds};
use register_host::{HOOK_PROBE, Host, HostError, Layout, Repo};

use super::step::{Done, Step};
use super::{File, Manner};
use crate::machine::Machine;
use directory::{Directory, directory, has_lines};
use kept::STAYS;
use setting::{Owner, Setting, answer};

/// How long a hook file is still there after Git passes it by. A Git that found it before has started it by then, and its
/// shell has opened it. The first start of a new file takes longest on macOS, which looks at the file and kills the program
/// when its name goes meanwhile: 0.15 seconds, and up to 0.4 on a busy machine.
const UNTIL_STARTED: Duration = Duration::from_secs(1);

/// Where `core.hooksPath` leads, when that is not the repository's own directory.
pub struct HooksPath {
    pub value: String,
    /// None when the value is empty, or relative and there is no worktree that it starts at.
    pub directory: Option<Directory>,
}

/// Everything about the four hooks.
pub struct State {
    /// The file with the configuration of the repository.
    pub config: String,
    /// The repository's own directory.
    pub own: Directory,
    pub hooks_path: Option<HooksPath>,
    pub settings: [Setting; 4],
    pub git_runs_configured_hooks: bool,
}

impl State {
    pub fn look(host: &mut impl Host, layout: &Layout) -> Result<State, HostError> {
        let own = directory(host, format!("{}/hooks", layout.common_dir), true);
        Ok(State {
            config: format!("{}/config", layout.common_dir),
            hooks_path: hooks_path(host, layout, &own.path)?,
            own,
            settings: setting::look(host)?,
            git_runs_configured_hooks: probe(host)?,
        })
    }

    /// The facts that the choice of a way needs.
    pub fn found(&self) -> Found {
        Found {
            hooks_path_is_set: self.hooks_path.is_some(),
            hooks: self.own.files.each_ref().map(|file| match file {
                File::Nothing => Holds::Nothing,
                File::Regular { bytes, .. } => holds(Some(bytes)),
                File::Other { .. } => Holds::Other,
            }),
            git_runs_configured_hooks: self.git_runs_configured_hooks,
            a_section_is_taken: !self.taken().is_empty(),
        }
    }

    /// The sections that have the names of ours and a command of somebody else.
    pub fn taken(&self) -> Vec<String> {
        let hooks = Hook::ALL.into_iter().zip(&self.settings);
        let taken = hooks.filter(|(hook, setting)| setting.owner(*hook) == Owner::Somebody);
        taken.map(|(hook, _)| hook.section()).collect()
    }

    /// The directory whose files Git runs, if it is known.
    pub fn in_use(&self) -> Option<&Directory> {
        match &self.hooks_path {
            Some(hooks_path) => hooks_path.directory.as_ref(),
            None => Some(&self.own),
        }
    }

    /// Puts all four hooks in place in one way, and takes away what is there in another. Each hook is first there in the
    /// new way and then gone in the old one, so that no commit falls between them. `may_change_shared` is whether the
    /// user allowed changes in a directory that `core.hooksPath` names. The caller has the lock.
    pub fn install(
        &self,
        host: &mut impl Host,
        way: Way,
        program: &Program,
        may_change_shared: bool,
        manner: &Manner<'_>,
    ) -> Vec<Step> {
        let target = match way {
            Way::Configuration => None,
            Way::OwnFiles => Some(&self.own),
            Way::Lines => self.in_use(),
        };
        // `None` when the lines there are taken away too.
        let why_left = format!(
            "it has lines of gitregister that do nothing as they are; '{} --hooks files --shared-hooks' writes them again, for every repository that uses the directory",
            manner.command
        );
        let why_left = (!may_change_shared).then_some(why_left.as_str());
        let mut steps = Vec::new();
        for (at, hook) in Hook::ALL.into_iter().enumerate() {
            if let Some(kept) = self.keep(host, at, hook, way, may_change_shared, manner) {
                steps.push(kept.step);
                if kept.is_in_effect {
                    steps.extend(self.unset(host, at, hook, manner));
                    // They would come on top of a call by hand, or are where Git does not look.
                    steps.extend(self.own.take(host, at, hook, None, manner));
                    if may_change_shared {
                        steps.extend(self.take_shared(host, at, hook, None, None, manner));
                    }
                }
                continue;
            }
            let step = match target {
                Some(directory) => directory.add(host, at, hook, program, manner),
                None => self.set(host, at, hook, program, manner),
            };
            // What a person has to do by hand is the new way. Any other failure leaves the old one in place.
            let is_there = !step.has_failed() || step.by_hand.is_some();
            steps.push(step);
            if !is_there {
                continue;
            }
            if target.is_some() {
                steps.extend(self.unset(host, at, hook, manner));
            }
            if !target.is_some_and(|target| target.path == self.own.path) {
                steps.extend(self.own.take(host, at, hook, None, manner));
            }
            if way != Way::Lines {
                steps.extend(self.take_shared(host, at, hook, why_left, None, manner));
            }
        }
        steps
    }

    /// Takes everything away, whatever the way, but for the lines in a directory that `core.hooksPath` names when
    /// `why_left` says why they stay (DECISIONS D44). The caller has the lock, if there is a register. Git passes the files
    /// that are deleted by for a while first, so that a commit of this moment does not fail (REQ-CAPTURE-008).
    pub fn uninstall(
        &self,
        machine: &mut impl Machine,
        why_left: Option<&str>,
        manner: &Manner<'_>,
    ) -> Vec<Step> {
        let own = self.own.pass_by(machine, manner);
        let shared = self.shared().filter(|_| why_left.is_none());
        let shared = shared.map(|shared| shared.pass_by(machine, manner));
        let shared = shared.unwrap_or_default();
        let mut passed = own.iter().chain(&shared).flatten();
        if passed.any(Result::is_ok) {
            machine.pause(UNTIL_STARTED);
        }
        let mut steps = Vec::new();
        for ((at, hook), (own, shared)) in Hook::ALL
            .into_iter()
            .enumerate()
            .zip(own.iter().zip(&shared))
        {
            steps.extend(self.unset(machine, at, hook, manner));
            steps.extend(self.own.take(machine, at, hook, own.as_ref(), manner));
            steps.extend(self.take_shared(machine, at, hook, why_left, shared.as_ref(), manner));
            steps.extend(self.by_hand(at, hook, STAYS));
        }
        steps
    }

    /// The keys of the events that have no command, at which Git gives up.
    pub fn events_alone(&self) -> Vec<String> {
        let hooks = Hook::ALL.into_iter().zip(&self.settings);
        let alone = hooks.filter(|(_, setting)| setting.is_event_alone());
        alone
            .map(|(hook, _)| format!("{}.event", hook.section()))
            .collect()
    }

    /// Whether a hook in the directory that `core.hooksPath` names has lines of `init`.
    pub fn has_shared_lines(&self) -> bool {
        self.shared()
            .is_some_and(|directory| directory.files.iter().any(has_lines))
    }

    /// The directory that `core.hooksPath` names.
    fn shared(&self) -> Option<&Directory> {
        self.hooks_path.as_ref()?.directory.as_ref()
    }

    /// Takes the lines out of a hook in the directory that `core.hooksPath` names, or says why they are left there.
    fn take_shared(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        why_left: Option<&str>,
        passed: Option<&Result<u32, Done>>,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let directory = self.shared()?;
        let Some(why) = why_left else {
            return directory.take(host, at, hook, passed, manner);
        };
        has_lines(directory.files.get(at)?).then(|| {
            let path = directory.path_of(hook);
            Step::new(hook.name(), &path, Done::Left(why.to_string()))
        })
    }

    fn step(&self, hook: Hook, done: Done) -> Step {
        Step {
            setting: Some(hook.section()),
            ..Step::new(hook.name(), &self.config, done)
        }
    }

    /// Sets the two keys of a hook.
    fn set(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        program: &Program,
        manner: &Manner<'_>,
    ) -> Step {
        let default = Setting::default();
        let old = self.settings.get(at).unwrap_or(&default);
        let done = match old.owner(hook) {
            // The choice of the way has seen to it that this is not so.
            Owner::Somebody => return self.step(hook, Done::NotPossible(TAKEN.to_string())),
            Owner::Ours if old.program(hook).as_ref() == Some(program) => Done::InPlace,
            Owner::Ours => Done::Updated,
            Owner::Nobody => Done::Added,
        };
        if manner.is_plan || done == Done::InPlace {
            return self.step(hook, done);
        }
        let set = old.set(host, hook, program);
        self.step(hook, set.map_or_else(Done::NotPossible, |()| done))
    }

    /// Takes the keys of a hook out of the configuration, or says that they are somebody else's.
    fn unset(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let setting = self.settings.get(at)?;
        let done = match setting.owner(hook) {
            Owner::Nobody => return None,
            Owner::Somebody => Done::Left(TAKEN.to_string()),
            Owner::Ours if manner.is_plan => Done::Removed,
            Owner::Ours => {
                let unset = setting.unset(host, hook);
                unset.map_or_else(Done::NotPossible, |()| Done::Removed)
            }
        };
        Some(self.step(hook, done))
    }
}

/// Why a section with the name of one of ours is not changed.
const TAKEN: &str = "it has a command that is not of gitregister, so it is somebody else's";

/// Asks Git for `core.hooksPath` in every scope. None when it is not set, or when it is the repository's `own` directory
/// under another name.
fn hooks_path(
    host: &mut impl Host,
    layout: &Layout,
    own: &str,
) -> Result<Option<HooksPath>, HostError> {
    let args = ["config", "--get", "--type=path", "-z", "core.hooksPath"];
    let Some(output) = answer(host, &args)? else {
        return Ok(None);
    };
    let value = output.split('\0').next().unwrap_or_default().to_string();
    let path = match &layout.worktree {
        _ if value.is_empty() => None,
        _ if value.starts_with('/') => Some(value.clone()),
        Some(worktree) => Some(format!("{worktree}/{value}")),
        None => None,
    };
    let path = path.map(|path| host.absolute(&path)).transpose()?;
    if let Some(path) = &path {
        let is_own = path == own
            || host
                .resolve(path)
                .is_ok_and(|path| host.resolve(own) == Ok(path));
        if is_own {
            return Ok(None);
        }
    }
    Ok(Some(HooksPath {
        directory: path.map(|path| directory(host, path, false)),
        value,
    }))
}

/// The status with which Git gives up.
const FATAL: i32 = 128;

/// Asks whether Git runs hooks that the configuration defines. An older Git does not know the command, and says so with
/// another status than the one with which Git gives up over a hook that has an event and no command. Such a hook, ours or
/// not, means that Git reads them.
fn probe(host: &mut impl Host) -> Result<bool, HostError> {
    let output = host.git(Repo::Code, &HOOK_PROBE, b"")?;
    if output.status == FATAL {
        return Ok(true);
    }
    let listed = String::from_utf8_lossy(&output.stdout);
    Ok(output.status == 0 && listed.lines().any(|line| line == "gitregister-probe"))
}
