//! The four Git hooks: what is there now in each of the three ways, and moving from that to one of them, or to none.

mod kept;
pub mod setting;

use register_core::install::git::{
    self, Found, Holds, Hook, Removal, Way, add, calls, holds, program as program_in, remove,
};
use register_core::install::{Change, Program};
use register_host::{EntryKind, HOOK_PROBE, Host, HostError, Layout, Repo};

use super::step::{ByHand, Done, Step};
use super::{Edit, File, Manner, look};
use setting::{Owner, Setting, answer};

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
            let kept = match way {
                Way::Configuration => self.keep(host, at, hook, may_change_shared, manner),
                Way::OwnFiles | Way::Lines => None,
            };
            if let Some(kept) = kept {
                steps.push(kept.step);
                if kept.is_in_effect {
                    steps.extend(self.unset(host, at, hook, manner));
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
                steps.extend(self.own.take(host, at, hook, manner));
            }
            if way != Way::Lines {
                steps.extend(self.take_shared(host, at, hook, why_left, manner));
            }
        }
        steps
    }

    /// Takes everything away, whatever the way, but for the lines in a directory that `core.hooksPath` names when
    /// `why_left` says why they stay (DECISIONS D44). The caller has the lock, if there is a register.
    pub fn uninstall(
        &self,
        host: &mut impl Host,
        why_left: Option<&str>,
        manner: &Manner<'_>,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        for (at, hook) in Hook::ALL.into_iter().enumerate() {
            steps.extend(self.unset(host, at, hook, manner));
            steps.extend(self.own.take(host, at, hook, manner));
            steps.extend(self.take_shared(host, at, hook, why_left, manner));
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
        let directory = self.hooks_path.as_ref();
        let directory = directory.and_then(|hooks_path| hooks_path.directory.as_ref());
        directory.is_some_and(|directory| directory.files.iter().any(has_lines))
    }

    /// Takes the lines out of a hook in the directory that `core.hooksPath` names, or says why they are left there.
    fn take_shared(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        why_left: Option<&str>,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let directory = self.hooks_path.as_ref()?.directory.as_ref()?;
        let Some(why) = why_left else {
            return directory.take(host, at, hook, manner);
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

/// Why a hook with a call of a person is not changed.
const BY_HAND: &str = "it calls gitregister already, in a line that was added by hand";

/// Whether a file has lines of `init`, whole or damaged.
fn has_lines(file: &File) -> bool {
    let without = file.bytes().map(remove);
    without.is_some_and(|without| without != Ok(Removal::Unchanged))
}

/// Whether a person put a call into the file of a hook by hand, as `init` asks for where it cannot do it itself.
fn has_call_by_hand(file: &File, hook: Hook) -> bool {
    let bytes = file.bytes().filter(|_| !has_lines(file));
    bytes.is_some_and(|bytes| calls(bytes, hook))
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
    fn is_run(&self, at: usize) -> bool {
        !matches!(self.files.get(at), Some(File::Regular { mode, .. }) if mode & EXECUTABLE == 0)
    }

    /// Whether a person put a call of the program into the file of a hook that Git runs.
    pub fn is_by_hand(&self, at: usize, hook: Hook) -> bool {
        let file = self.files.get(at).filter(|_| self.is_run(at));
        file.is_some_and(|file| has_call_by_hand(file, hook))
    }

    fn step(&self, hook: Hook, done: Done) -> Step {
        Step::new(hook.name(), &self.path_of(hook), done)
    }

    /// Writes the file of a hook, or puts the lines into the one that is there.
    fn add(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        program: &Program,
        manner: &Manner<'_>,
    ) -> Step {
        if self.is_by_hand(at, hook) {
            return self.step(hook, Done::Left(BY_HAND.to_string()));
        }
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
    fn take(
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
fn directory(host: &mut impl Host, path: String, is_own: bool) -> Directory {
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
