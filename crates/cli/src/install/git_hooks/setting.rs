//! The section that the configuration of the repository has for one hook: whose it is, and the changes of it.
//!
//! An event without a command stops every commit. So in every order of steps here the command is there before the event
//! and goes after it, and nobody else changes the hooks meanwhile (ARCHITECTURE section 5.9). Where the file system has no
//! locks somebody else can, so what was set is looked at once more.

use register_core::install::Program;
use register_core::install::git::Hook;
use register_host::{Host, HostError, Repo};

/// What the section has. A key can be there more than once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setting {
    commands: Vec<String>,
    events: Vec<String>,
    /// The values of the key that switches a hook off.
    enabled: Vec<String>,
    /// Whether it has a key that says nothing to Git.
    has_others: bool,
}

/// Whose hook a section defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// It defines none. There can be other keys, which are not ours.
    Nobody,
    /// One of its commands is one that `init` writes, or it has only the event, which is what is left of ours.
    Ours,
    Somebody,
}

impl Setting {
    /// Whose it is: that depends on its command and not on its name (DECISIONS D44).
    pub fn owner(&self, hook: Hook) -> Owner {
        let is_ours = |command: &String| hook.configured(command).is_some();
        match self.commands.is_empty() {
            true if self.events.is_empty() => Owner::Nobody,
            true => Owner::Ours,
            false if self.commands.iter().any(is_ours) => Owner::Ours,
            false => Owner::Somebody,
        }
    }

    /// The program that Git runs because of it, when it has all that this version writes and Git uses it.
    pub fn program(&self, hook: Hook) -> Option<Program> {
        let [command] = self.commands.as_slice() else {
            return None;
        };
        let program = hook.configured(command)?;
        // An older command belongs to us, but init must upgrade it before it sees push input.
        let [(_, current), _] = hook.configuration(&program);
        (self.is_whole(hook) && &current == command).then_some(program)
    }

    /// Whether there is an event without its command, at which Git gives up.
    pub fn is_event_alone(&self) -> bool {
        self.has_no_command() && !self.is_disabled()
    }

    /// Whether there is one command, and Git runs it for the hook.
    fn is_whole(&self, hook: Hook) -> bool {
        self.commands.len() == 1 && self.events == [hook.name()] && !self.is_disabled()
    }

    /// The last value of a key counts.
    fn is_disabled(&self) -> bool {
        let last = self.enabled.last().map(|value| value.to_ascii_lowercase());
        last.is_some_and(|value| ["false", "no", "off", "0", ""].contains(&value.as_str()))
    }

    /// Makes it what `init` writes for `program`. The keys of somebody stay, but not one that switches the hook off.
    pub fn set(&self, host: &mut impl Host, hook: Hook, program: &Program) -> Result<(), String> {
        let is_whole = self.is_whole(hook);
        if !is_whole {
            remove_key(host, hook, "event", &self.events)?;
            if self.commands.len() > 1 {
                remove_key(host, hook, "command", &self.commands)?;
            }
            if self.is_disabled() {
                remove_key(host, hook, "enabled", &self.enabled)?;
            }
        }
        let [command, event] = hook.configuration(program);
        let command = ["config", "--local", &command.0, &command.1];
        change(host, &command)?;
        if !is_whole {
            change(host, &["config", "--local", &event.0, &event.1])?;
        }
        // An `uninstall` between the two takes the command with the section.
        let found = look(host).map_err(|error| error.to_string())?;
        let mut found = Hook::ALL.into_iter().zip(found);
        match found.any(|(of, found)| of == hook && found.has_no_command()) {
            true => change(host, &command),
            false => Ok(()),
        }
    }

    /// Whether there is an event without its command, also one that is switched off.
    fn has_no_command(&self) -> bool {
        self.commands.is_empty() && !self.events.is_empty()
    }

    /// Removes the two keys, and in one step the whole section when it has nothing else.
    pub fn unset(&self, host: &mut impl Host, hook: Hook) -> Result<(), String> {
        if self.enabled.is_empty() && !self.has_others {
            let section = hook.section();
            return change(host, &["config", "--local", "--remove-section", &section]);
        }
        remove_key(host, hook, "event", &self.events)?;
        remove_key(host, hook, "command", &self.commands)
    }
}

/// Removes every value of a key, if it has any.
fn remove_key(
    host: &mut impl Host,
    hook: Hook,
    name: &str,
    values: &[String],
) -> Result<(), String> {
    if values.is_empty() {
        return Ok(());
    }
    let key = format!("{}.{name}", hook.section());
    change(host, &["config", "--local", "--unset-all", &key])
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

/// Reads the sections of the four hooks in the repository's own configuration.
pub fn look(host: &mut impl Host) -> Result<[Setting; 4], HostError> {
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
            "enabled" => setting.enabled.push(value.to_string()),
            _ => setting.has_others = true,
        }
    }
    Ok(settings)
}

/// What `git config` prints, or none when there is no such key.
pub fn answer(host: &mut impl Host, args: &[&str]) -> Result<Option<String>, HostError> {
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
