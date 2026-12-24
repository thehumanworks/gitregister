//! The hooks in a directory of somebody else that stay the way of this repository (ARCHITECTURE section 5.9, DECISIONS D44).

use register_core::install::git::Hook;
use register_host::Host;

use super::setting::Owner;
use super::{BY_HAND, State, has_lines};
use crate::install::step::{Done, Step};
use crate::install::{Manner, is_on_path, is_program};

/// A hook that is there in a file and that `init` does not move to the configuration.
pub struct Kept {
    pub step: Step,
    /// Whether it is known to work, so that the configuration is not needed for it.
    pub is_in_effect: bool,
}

impl State {
    /// Whether a hook in the directory that `core.hooksPath` names stays the way although the configuration is to be it,
    /// because the configuration would come on top and every event would be noted twice (ARCHITECTURE section 5.9): lines
    /// of `init`, unless the user allowed that they go, and a call that a person added, which `init` cannot take away.
    pub fn keep(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        may_change_shared: bool,
        manner: &Manner<'_>,
    ) -> Option<Kept> {
        let directory = self.hooks_path.as_ref()?.directory.as_ref()?;
        if directory.is_by_hand(at, hook) {
            return Some(Kept {
                step: directory.step(hook, Done::Left(BY_HAND.to_string())),
                is_in_effect: true,
            });
        }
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

    /// Whether the lines of a hook are in a directory that `core.hooksPath` names, where a plain `init` leaves them.
    pub fn is_shared(&self, at: usize) -> bool {
        let directory = self.hooks_path.as_ref();
        let directory = directory.and_then(|hooks_path| hooks_path.directory.as_ref());
        directory.is_some_and(|directory| {
            directory.is_run(at) && directory.files.get(at).is_some_and(has_lines)
        })
    }
}
