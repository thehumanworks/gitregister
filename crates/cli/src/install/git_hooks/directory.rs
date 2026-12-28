//! A directory with the files of the four hooks: what they hold, and putting the lines of `init` into them and out again.

use register_core::install::git::{
    self, Holds, Hook, Removal, add, calls, holds, program as program_in, remove,
};
use register_core::install::{Change, Program};
use register_host::{EntryKind, Host};

use crate::install::step::{ByHand, Done, RunAgain, Step};
use crate::install::{Edit, File, Manner, look};
use crate::shell;

/// The most that is read of a hook file. Nothing larger is written either: nobody could take the lines out again.
const MOST_READ: u64 = 1024 * 1024;

/// The mode of a hook file that is created.
const MODE: u32 = 0o755;

/// The bits that let a file be run.
const EXECUTABLE: u32 = 0o111;

/// A directory with hooks, and what is at each of the four names, in the order of `Hook::ALL`.
pub struct Directory {
    pub path: String,
    pub files: [File; 4],
}

/// Whether a file has lines of `init`, whole or damaged.
pub(super) fn has_lines(file: &File) -> bool {
    let without = file.bytes().map(remove);
    without.is_some_and(|without| without != Ok(Removal::Unchanged))
}

/// Whether a person put a call into the file of a hook by hand, as `init` asks for where it cannot do it itself. The file
/// can have the lines of `init` too, which do not count.
fn has_call_by_hand(file: &File, hook: Hook) -> bool {
    file.bytes().is_some_and(|bytes| match remove(bytes) {
        Ok(Removal::Unchanged) => calls(bytes, hook),
        Ok(Removal::Write(rest)) => calls(&rest, hook),
        Ok(Removal::Delete) | Err(_) => false,
    })
}

/// What became of a file that a removal deletes, when Git was to pass it by first: the permission bits that it has now, or
/// what went wrong. None for a file that is not deleted.
pub(super) type PassedBy = Option<Result<u32, Done>>;

impl Directory {
    pub fn path_of(&self, hook: Hook) -> String {
        format!("{}/{}", self.path.trim_end_matches('/'), hook.name())
    }

    /// The program that Git runs because of a file of this directory, when the file has the lines of this version.
    /// The error says why Git or the lines do nothing. None when there are no lines.
    pub fn program(&self, at: usize, hook: Hook) -> Option<Result<Program, &'static str>> {
        let file = self.files.get(at)?;
        if !has_lines(file) {
            return None;
        }
        if !self.is_run(at) {
            return Some(Err("is not executable, so Git does not run it"));
        }
        let program = file.bytes().and_then(|bytes| program_in(bytes, hook));
        Some(program.ok_or("has lines of gitregister that are not as this version writes them"))
    }

    /// Whether Git runs what is at the name of a hook, as far as its mode says. It passes over a file without the bits.
    pub(super) fn is_run(&self, at: usize) -> bool {
        !matches!(self.files.get(at), Some(File::Regular { mode, .. }) if mode & EXECUTABLE == 0)
    }

    /// Whether a person put a call of the program into the file of a hook that Git runs.
    pub fn is_by_hand(&self, at: usize, hook: Hook) -> bool {
        let file = self.files.get(at).filter(|_| self.is_run(at));
        file.is_some_and(|file| has_call_by_hand(file, hook))
    }

    pub(super) fn step(&self, hook: Hook, done: Done) -> Step {
        Step::new(hook.name(), &self.path_of(hook), done)
    }

    /// Writes the file of a hook, or puts the lines into the one that is there. The caller has seen that it has no call by
    /// hand ([`super::State::keep`]).
    pub(super) fn add(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        program: &Program,
        manner: &Manner<'_>,
    ) -> Step {
        let by_hand = |why: String| Step {
            by_hand: Some(ByHand {
                how: "to have it all the same, let it run this line of shell".to_string(),
                text: hook.by_hand(program),
            }),
            ..self.step(hook, Done::NotPossible(why))
        };
        let (old, mode) = match self.files.get(at) {
            None | Some(File::Nothing) => (None, MODE),
            Some(File::Regular { bytes, mode }) => (Some(bytes.as_slice()), *mode),
            Some(File::Other { why, .. }) => return by_hand(why.clone()),
        };
        let is_ours = holds(old) == Holds::OnlyOurs;
        let is_executable = mode & EXECUTABLE != 0;
        if !is_executable && !is_ours {
            return by_hand("it is not executable, so Git does not run it".to_string());
        }
        let new = match add(old, hook, program) {
            Ok(Change::Unchanged) if is_executable => return self.step(hook, Done::InPlace),
            Ok(Change::Unchanged) => old.unwrap_or_default().to_vec(),
            Ok(Change::Write(new)) => new,
            Err(reason @ git::Reason::NotAShellScript) => return by_hand(reason.to_string()),
            Err(reason) => return self.step(hook, Done::NotPossible(reason.to_string())),
        };
        if new.len() as u64 > MOST_READ {
            let why = format!(
                "with the lines of gitregister it would be larger than {MOST_READ} bytes, and a hook of that size is not read"
            );
            // Another line by hand would be a second call beside the lines that are there.
            return match self.files.get(at).is_some_and(has_lines) {
                true => self.step(hook, Done::NotPossible(why)),
                false => by_hand(why),
            };
        }
        let done = match self.files.get(at) {
            None | Some(File::Nothing) => Done::Created,
            Some(file) if has_lines(file) => Done::Updated,
            Some(_) => Done::Added,
        };
        let edit = Edit {
            old,
            new: &new,
            // A file of ours that lost its bits gets them back.
            mode: if is_executable {
                mode
            } else {
                mode | EXECUTABLE
            },
        };
        let path = self.path_of(hook);
        self.step(hook, manner.write(host, &path, &edit, done))
    }

    /// Makes the file of a hook that a removal deletes not executable, so that Git passes it by from now on. A Git that found
    /// it before still has to start it, and its shell has to open it by its name, so the file stays for that (ARCHITECTURE
    /// section 5.9). None for a file that is not deleted.
    pub(super) fn pass_by(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        manner: &Manner<'_>,
    ) -> PassedBy {
        let File::Regular { bytes, mode } = self.files.get(at)? else {
            return None;
        };
        if holds(Some(bytes)) != Holds::OnlyOurs {
            return None;
        }
        let path = self.path_of(hook);
        let without = mode & !EXECUTABLE;
        let done = manner.set_mode(host, &path, (bytes, without), Done::Updated);
        Some(match done {
            // There are file systems that know no such bits, so they are looked at.
            Done::Updated => match look(host, &path, MOST_READ) {
                File::Regular { mode, .. } => Ok(mode),
                _ => Ok(without),
            },
            failed => Err(failed),
        })
    }

    /// Whether the file of a hook has whole lines of `init` and lines of somebody else.
    pub(super) fn is_mixed(&self, at: usize) -> bool {
        let bytes = self.files.get(at).and_then(File::bytes);
        bytes.is_some_and(|bytes| matches!(remove(bytes), Ok(Removal::Write(_))))
    }

    /// Whether Git runs the program because of lines in the file of a hook that [`Directory::take`] can take out, and only
    /// because of them.
    pub(super) fn is_run_by_lines(&self, at: usize, hook: Hook) -> bool {
        let Some(File::Regular { bytes, .. }) = self.files.get(at) else {
            return false;
        };
        let can_go = matches!(remove(bytes), Ok(Removal::Write(_) | Removal::Delete));
        can_go && self.is_run(at) && !self.is_by_hand(at, hook)
    }

    /// Gives the file of a hook that [`Directory::pass_by`] changed the bits that it had. None when that went well, and
    /// otherwise what is wrong with the file now.
    pub(super) fn give_back(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let File::Regular { bytes, mode } = self.files.get(at)? else {
            return None;
        };
        let path = self.path_of(hook);
        match manner.set_mode(host, &path, (bytes, *mode), Done::Updated) {
            Done::Updated => None,
            failed => {
                let failed = say_that_bits_went(host, &path, failed, manner);
                Some(self.step(hook, failed))
            }
        }
    }

    /// Takes the lines out of the file of a hook, or removes the file when it has nothing else. None when there are none.
    /// `passed` is what [`Directory::pass_by`] says of this file, if Git was to pass it by first.
    pub(super) fn take(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        passed: Option<&Result<u32, Done>>,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let file = self.files.get(at).filter(|file| has_lines(file))?;
        let path = self.path_of(hook);
        let mut again = None;
        let done = match file {
            File::Nothing => return None,
            File::Other { why, .. } => Done::NotPossible(format!(
                "{why}; delete the lines of gitregister in it by hand"
            )),
            File::Regular { bytes, mode } => match remove(bytes) {
                Ok(Removal::Unchanged) => return None,
                Ok(Removal::Delete) => match passed {
                    None => manner.delete(host, &path, (bytes, *mode), Done::Deleted),
                    Some(Ok(mode)) => {
                        let done = manner.delete(host, &path, (bytes, *mode), Done::Deleted);
                        say_that_bits_went(host, &path, done, manner)
                    }
                    Some(Err(failed)) => failed.clone(),
                },
                Ok(Removal::Write(new)) => {
                    let edit = Edit {
                        old: Some(bytes),
                        new: &new,
                        mode: *mode,
                    };
                    again = (!self.is_run(at)).then(|| run_again(&path));
                    manner.write(host, &path, &edit, Done::Removed)
                }
                Err(reason) => Done::NotPossible(reason.to_string()),
            },
        };
        let run_again = again.filter(|_| done == Done::Removed);
        Some(Step {
            run_again,
            ..self.step(hook, done)
        })
    }
}

/// What a person can do about a file that keeps lines of theirs and that Git does not run. It can have been a file of ours
/// alone to which they added the lines after a command had taken its bits ([`Directory::pass_by`]) and was interrupted.
fn run_again(path: &str) -> RunAgain {
    RunAgain {
        why: "it stays because it has lines that are not of gitregister, and it is not executable, so Git does not run them, perhaps because an earlier init or uninstall was interrupted".to_string(),
        command: make_executable(path),
    }
}

/// The command that gives a file its executable bits, for a POSIX shell, whatever is in its path.
pub(super) fn make_executable(path: &str) -> String {
    format!("chmod +x {}", shell::quoted(path.as_bytes()))
}

/// Says of a file that stays after [`Directory::pass_by`] why Git does not run it, if it is still without its bits.
fn say_that_bits_went(host: &mut impl Host, path: &str, done: Done, manner: &Manner<'_>) -> Done {
    let Done::NotPossible(why) = done else {
        return done;
    };
    Done::NotPossible(match look(host, path, MOST_READ) {
        File::Regular { mode, .. } if mode & EXECUTABLE == 0 => format!(
            "{}; {} took its executable bits before, so Git does not run it",
            why.trim_end_matches('.'),
            manner.name()
        ),
        _ => why,
    })
}

/// Looks at the four names in a directory. The own directory of a repository is not changed through a link in its place
/// (ARCHITECTURE section 7.2); one that the user names with `core.hooksPath` may be behind one.
pub(super) fn directory(host: &mut impl Host, path: String, is_own: bool) -> Directory {
    let is_link = is_own
        && host
            .metadata(&path)
            .is_ok_and(|found| found.kind == EntryKind::Link);
    let files = Hook::ALL.map(|hook| {
        let file = look(host, &format!("{path}/{}", hook.name()), MOST_READ);
        if !is_link {
            return file;
        }
        File::Other {
            why: "its directory is a symbolic link".to_string(),
            bytes: file.bytes().map(<[u8]>::to_vec),
        }
    });
    Directory { path, files }
}
