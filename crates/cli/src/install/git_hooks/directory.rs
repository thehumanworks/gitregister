//! A directory with the files of the four hooks: what they hold, and putting the lines of `init` into them and out again.

use register_core::install::git::{
    self, Holds, Hook, Removal, add, calls, holds, program as program_in, remove,
};
use register_core::install::{Change, Program};
use register_host::{EntryKind, Host};

use crate::install::step::{ByHand, Done, Step};
use crate::install::{Edit, File, Manner, look};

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

    /// Takes the lines out of the file of a hook, or removes the file when it has nothing else. None when there are none.
    pub(super) fn take(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let file = self.files.get(at).filter(|file| has_lines(file))?;
        let path = self.path_of(hook);
        let done = match file {
            File::Nothing => return None,
            File::Other { why, .. } => Done::NotPossible(format!(
                "{why}; delete the lines of gitregister in it by hand"
            )),
            File::Regular { bytes, mode } => match remove(bytes) {
                Ok(Removal::Unchanged) => return None,
                Ok(Removal::Delete) => manner.delete(host, &path, bytes, Done::Deleted),
                Ok(Removal::Write(new)) => {
                    let edit = Edit {
                        old: Some(bytes),
                        new: &new,
                        mode: *mode,
                    };
                    manner.write(host, &path, &edit, Done::Removed)
                }
                Err(reason) => Done::NotPossible(reason.to_string()),
            },
        };
        Some(self.step(hook, done))
    }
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
