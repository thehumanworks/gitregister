//! The hooks that `init` finds and leaves as the way of this repository: a call that a person added, and the lines in a
//! directory of somebody else (ARCHITECTURE section 5.9, DECISIONS D44).

use register_core::install::git::{Hook, Way};
use register_host::Host;

use super::State;
use super::directory::has_lines;
use super::setting::Owner;
use crate::install::step::{Done, Step};
use crate::install::{Manner, is_on_path, is_program};

/// Why `init` does not change a hook with a call of a person.
const BY_HAND: &str = "it calls gitregister already, in a line that was added by hand";

/// The same for `uninstall`.
pub const STAYS: &str =
    "it calls gitregister in a line that was added by hand; take that line out by hand";

/// A hook that is there in a file and that `init` does not move to the configuration.
pub struct Kept {
    pub step: Step,
    /// Whether it is known to work, so that the configuration is not needed for it.
    pub is_in_effect: bool,
}

impl State {
    /// Whether a hook stays as it is although `way` is to be the way, because that would come on top and every event would be
    /// noted twice (ARCHITECTURE section 5.9): in any directory a call that a person added, which `init` cannot take away,
    /// and in one that `core.hooksPath` names the lines of `init`, unless the user allowed that they go. A hook with a call
    /// loses the lines of `init`, by the same permission.
    pub fn keep(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        way: Way,
        may_change_shared: bool,
        manner: &Manner<'_>,
    ) -> Option<Kept> {
        let twice = format!(
            "it calls gitregister twice, in the lines of init and in a line that was added by hand, so everything it notes is noted twice; '{} --hooks files --shared-hooks' takes the lines of init out, for every repository that uses the directory, and leaves the other",
            manner.command
        );
        let why = match self.calls_twice(at, hook) && self.is_shared(at) && !may_change_shared {
            true => &twice,
            false => BY_HAND,
        };
        if let Some(step) = self.by_hand(at, hook, why) {
            return Some(Kept {
                step,
                is_in_effect: true,
            });
        }
        if way != Way::Configuration {
            return None;
        }
        let directory = self.hooks_path.as_ref()?.directory.as_ref()?;
        if may_change_shared || !directory.is_run(at) {
            return None;
        }
        let command = manner.command;
        let again = format!(
            "'{command} --hooks files --shared-hooks' writes them again, for every repository that uses the directory"
        );
        let has_setting = self.settings.get(at)?.owner(hook) == Owner::Ours;
        let done = match directory.program(at, hook)? {
            Err(why) => Done::NotPossible(format!("it {why}; {again}")),
            Ok(program) => {
                let path = program.path().filter(|path| is_program(host, path));
                let is_there = path.is_some() || is_on_path(host);
                let on_path = "the gitregister on PATH";
                match is_there {
                    true => Done::Left(format!(
                        "its lines run {} for this repository too, so nothing is put beside them; '{command} --hooks config --shared-hooks' takes them away from every repository that uses the directory",
                        path.unwrap_or(on_path)
                    )),
                    false => Done::NotPossible(format!(
                        "its lines run {}, and there is no such program; {again}",
                        program.path().unwrap_or(on_path)
                    )),
                }
            }
        };
        let is_in_effect = matches!(done, Done::Left(_));
        // A hook that is in the configuration already works from there.
        (is_in_effect || !has_setting).then(|| Kept {
            step: directory.step(hook, done),
            is_in_effect,
        })
    }

    /// Says of a hook that Git runs and that has a call by hand that it is left, and why.
    pub fn by_hand(&self, at: usize, hook: Hook, why: &str) -> Option<Step> {
        let directory = self
            .in_use()
            .filter(|directory| directory.is_by_hand(at, hook))?;
        Some(directory.step(hook, Done::Left(why.to_string())))
    }

    /// Whether a hook that Git runs has lines of `init` that are in effect, and a call by hand beside them.
    pub fn calls_twice(&self, at: usize, hook: Hook) -> bool {
        self.in_use().is_some_and(|directory| {
            directory.is_by_hand(at, hook) && matches!(directory.program(at, hook), Some(Ok(_)))
        })
    }

    /// Whether Git runs a hook that has a call by hand.
    pub fn has_call_by_hand(&self) -> bool {
        let mut hooks = Hook::ALL.into_iter().enumerate();
        self.in_use()
            .is_some_and(|directory| hooks.any(|(at, hook)| directory.is_by_hand(at, hook)))
    }

    /// Whether the lines of a hook are in a directory that `core.hooksPath` names, where a plain `init` leaves them.
    pub fn is_shared(&self, at: usize) -> bool {
        let directory = self.hooks_path.as_ref();
        let directory = directory.and_then(|hooks_path| hooks_path.directory.as_ref());
        directory.is_some_and(|directory| {
            directory.is_run(at) && directory.files.get(at).is_some_and(has_lines)
        })
    }
}
