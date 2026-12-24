//! The four Git hooks: what is there now in each of the three ways, and moving from that to one of them, or to none.

use register_core::install::git::{
    self, Found, Holds, Hook, Removal, Way, add, holds, program as program_in, remove,
};
use register_core::install::{Change, Program};
use register_host::{EntryKind, HOOK_PROBE, Host, HostError, Layout, Repo};

use super::step::{ByHand, Done, Step};
use super::{Edit, File, Manner, look};

/// The most that is read of a hook file.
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
    /// Whether the setting is one of this repository, and not one of the user or the system.
    pub is_own_setting: bool,
    /// None when the value is empty, or relative and there is no worktree that it starts at.
    pub directory: Option<Directory>,
}

/// What the configuration of the repository has in the section of one hook.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setting {
    commands: Vec<String>,
    events: Vec<String>,
    is_disabled: bool,
    /// Whether it has a key that `init` never writes.
    has_others: bool,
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

impl Setting {
    pub fn is_there(&self) -> bool {
        *self != Setting::default()
    }

    /// The program that Git runs because of it, when it is all that this version writes.
    pub fn program(&self, hook: Hook) -> Option<Program> {
        let [command] = self.commands.as_slice() else {
            return None;
        };
        (self.is_whole(hook)).then(|| hook.configured(command))?
    }

    /// Whether there is one command, and Git runs it for the hook.
    fn is_whole(&self, hook: Hook) -> bool {
        self.commands.len() == 1 && self.events == [hook.name()] && !self.is_disabled
    }
}

impl State {
    pub fn look(host: &mut impl Host, layout: &Layout) -> Result<State, HostError> {
        let own = directory(host, format!("{}/hooks", layout.common_dir), true);
        Ok(State {
            config: format!("{}/config", layout.common_dir),
            hooks_path: hooks_path(host, layout, &own.path)?,
            own,
            settings: settings(host)?,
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
        }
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
    /// user allowed changes in a directory that `core.hooksPath` names.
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
        let mut steps = Vec::new();
        for (at, hook) in Hook::ALL.into_iter().enumerate() {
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
                steps.extend(self.take_shared(host, at, hook, may_change_shared, manner));
            }
        }
        steps
    }

    /// Takes everything away, whatever the way. `may_change_shared` is as in `install`.
    pub fn uninstall(
        &self,
        host: &mut impl Host,
        may_change_shared: bool,
        manner: &Manner<'_>,
    ) -> Vec<Step> {
        let mut steps = Vec::new();
        for (at, hook) in Hook::ALL.into_iter().enumerate() {
            steps.extend(self.unset(host, at, hook, manner));
            steps.extend(self.own.take(host, at, hook, manner));
            steps.extend(self.take_shared(host, at, hook, may_change_shared, manner));
        }
        steps
    }

    /// Takes the lines out of a hook in the directory that `core.hooksPath` names. When that setting is not one of this
    /// repository, others use the lines too, and they stay unless the user said otherwise.
    fn take_shared(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        may_change_shared: bool,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let hooks_path = self.hooks_path.as_ref()?;
        let directory = hooks_path.directory.as_ref()?;
        if hooks_path.is_own_setting || may_change_shared {
            return directory.take(host, at, hook, manner);
        }
        let file = directory.files.get(at)?;
        if !has_lines(file) {
            return None;
        }
        let why = "it has lines of gitregister that other repositories use too; delete them by hand when no repository needs them";
        let path = directory.path_of(hook);
        Some(Step::new(hook.name(), &path, Done::Left(why.to_string())))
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
        if old.program(hook).as_ref() == Some(program) {
            return self.step(hook, Done::InPlace);
        }
        let done = match old.is_there() {
            true => Done::Updated,
            false => Done::Added,
        };
        if manner.is_plan {
            return self.step(hook, done);
        }
        // The command comes first: an event without a command stops every commit.
        let [command, event] = hook.configuration(program);
        let section = hook.section();
        let mut runs: Vec<Vec<&str>> = Vec::new();
        if old.is_there() && !old.is_whole(hook) {
            runs.push(vec!["config", "--local", "--remove-section", &section]);
        }
        runs.push(vec!["config", "--local", &command.0, &command.1]);
        if !old.is_whole(hook) {
            runs.push(vec!["config", "--local", &event.0, &event.1]);
        }
        for args in runs {
            if let Err(why) = change(host, &args) {
                return self.step(hook, Done::NotPossible(why));
            }
        }
        self.step(hook, done)
    }

    /// Removes the section of a hook, in one step.
    fn unset(
        &self,
        host: &mut impl Host,
        at: usize,
        hook: Hook,
        manner: &Manner<'_>,
    ) -> Option<Step> {
        let is_there = self.settings.get(at).is_some_and(Setting::is_there);
        if !is_there {
            return None;
        }
        let args = ["config", "--local", "--remove-section", &hook.section()];
        let done = match manner.is_plan {
            true => Ok(()),
            false => change(host, &args),
        };
        let done = done.map_or_else(Done::NotPossible, |()| Done::Removed);
        Some(self.step(hook, done))
    }
}

/// Runs a command that changes the configuration.
fn change(host: &mut impl Host, args: &[&str]) -> Result<(), String> {
    match host.git(Repo::Code, args, b"") {
        Ok(output) if output.status == 0 => Ok(()),
        Ok(output) => Err(format!(
            "'git config' ended with status {}; check that the file can be written and that no other program has it locked",
            output.status
        )),
        Err(error) => Err(error.to_string()),
    }
}

/// Whether a file has lines of `init`, whole or damaged.
fn has_lines(file: &File) -> bool {
    let without = file.bytes().map(remove);
    without.is_some_and(|without| without != Ok(Removal::Unchanged))
}

/// Whether a person put a call into the file of a hook by hand, as `init` asks for where it cannot do it itself. How it is
/// written there is not known, so the two words of every such call have to do.
fn has_call_by_hand(file: &File, hook: Hook) -> bool {
    let Some(bytes) = file.bytes().filter(|_| !has_lines(file)) else {
        return false;
    };
    let text = String::from_utf8_lossy(bytes);
    text.contains("gitregister") && text.contains(&format!("hook {}", hook.name()))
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
        if matches!(file, File::Regular { mode, .. } if mode & EXECUTABLE == 0) {
            return Some(Err("is not executable, so Git does not run it"));
        }
        let program = file.bytes().and_then(|bytes| program_in(bytes, hook));
        Some(program.ok_or("has lines of gitregister that are not as this version writes them"))
    }

    /// Whether a person put a call of the program into the file of a hook.
    pub fn is_by_hand(&self, at: usize, hook: Hook) -> bool {
        let file = self.files.get(at);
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
            let why = "it calls gitregister already, in a line that was added by hand";
            return self.step(hook, Done::Left(why.to_string()));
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
    let args = [
        "config",
        "--get",
        "--type=path",
        "--show-scope",
        "-z",
        "core.hooksPath",
    ];
    let Some(output) = answer(host, &args)? else {
        return Ok(None);
    };
    let mut parts = output.split('\0');
    let scope = parts.next().unwrap_or_default();
    let value = parts.next().unwrap_or_default().to_string();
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
        is_own_setting: matches!(scope, "local" | "worktree"),
        directory: path.map(|path| directory(host, path, false)),
        value,
    }))
}

/// Reads the sections of the four hooks in the repository's own configuration.
fn settings(host: &mut impl Host) -> Result<[Setting; 4], HostError> {
    let mut settings = Hook::ALL.map(|_| Setting::default());
    let args = [
        "config",
        "--get-regexp",
        "--local",
        "-z",
        "^hook\\.gitregister-",
    ];
    let output = answer(host, &args)?.unwrap_or_default();
    for entry in output.split_terminator('\0') {
        // A key without a value stands for true.
        let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
        let Some((section, name)) = key.rsplit_once('.') else {
            continue;
        };
        let hooks = Hook::ALL.into_iter().zip(&mut settings);
        let Some((_, setting)) = hooks
            .into_iter()
            .find(|(hook, _)| hook.section() == section)
        else {
            continue;
        };
        match name {
            "command" => setting.commands.push(value.to_string()),
            "event" => setting.events.push(value.to_string()),
            "enabled" => {
                let value = value.to_ascii_lowercase();
                setting.is_disabled = ["false", "no", "off", "0", ""].contains(&value.as_str());
            }
            _ => setting.has_others = true,
        }
    }
    Ok(settings)
}

/// What `git config` prints, or none when there is no such key.
fn answer(host: &mut impl Host, args: &[&str]) -> Result<Option<String>, HostError> {
    let output = host.git(Repo::Code, args, b"")?;
    match output.status {
        0 => Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned())),
        1 => Ok(None),
        status => Err(HostError::GitFailed {
            operation: "config",
            status,
        }),
    }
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
