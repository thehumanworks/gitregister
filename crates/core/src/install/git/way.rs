//! Which of the three ways to install the hooks applies.

use std::fmt;

use super::Holds;

/// What `init` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// Whether `core.hooksPath` is set in any scope.
    pub hooks_path_is_set: bool,
    /// What each of the four hooks is in the repository's own hooks directory.
    pub hooks: [Holds; 4],
    /// Whether this Git runs hooks that the configuration defines.
    pub git_runs_configured_hooks: bool,
    /// Whether the configuration has a hook of somebody else in a section with the name of one of ours.
    pub a_section_is_taken: bool,
}

/// What the user asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Asked {
    /// `--hooks files` or `--hooks config`.
    pub mechanism: Option<Mechanism>,
    /// `--shared-hooks`: a hooks directory that `core.hooksPath` names may be changed.
    pub shared_hooks: bool,
}

/// The value of `--hooks`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mechanism {
    Files,
    Configuration,
}

/// How all four hooks are installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Way 1: files that only `init` writes, in the repository's own hooks directory.
    OwnFiles,
    /// Way 2: keys in the repository's own configuration.
    Configuration,
    /// Way 3: files where no hook is and lines in the hooks that are there, in the directory that Git uses.
    Lines,
}

/// Why no hook is installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The hooks would go into a directory that `core.hooksPath` names, and `--shared-hooks` was not given.
    SharedDirectory,
    /// `--hooks config` was given and this Git does not run such hooks.
    ConfigurationNotRun,
    /// `--hooks config` was given and somebody else's hook has the name of one of ours.
    SectionTaken,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::SharedDirectory => {
                "core.hooksPath names a hooks directory that is not this repository's own; \
                 use --shared-hooks to change the hooks there"
            }
            Refusal::ConfigurationNotRun => {
                "this Git does not run hooks from its configuration (2.54 and later do); \
                 use --hooks files"
            }
            Refusal::SectionTaken => {
                "the configuration has a section that init would write, with a command that is not of \
                 gitregister; use --hooks files, or give that section another name"
            }
        })
    }
}

impl std::error::Error for Refusal {}

/// The first way that applies to what was found and that the user did not rule out.
pub fn choose(found: &Found, asked: &Asked) -> Result<Way, Refusal> {
    let may_configure = found.git_runs_configured_hooks && !found.a_section_is_taken;
    let is_free = !found.hooks_path_is_set && !found.hooks.contains(&Holds::Other);
    match asked.mechanism {
        Some(Mechanism::Configuration) if !found.git_runs_configured_hooks => {
            Err(Refusal::ConfigurationNotRun)
        }
        Some(Mechanism::Configuration) if found.a_section_is_taken => Err(Refusal::SectionTaken),
        Some(Mechanism::Configuration) => Ok(Way::Configuration),
        _ if is_free => Ok(Way::OwnFiles),
        None if may_configure => Ok(Way::Configuration),
        _ if found.hooks_path_is_set && !asked.shared_hooks => Err(Refusal::SharedDirectory),
        _ => Ok(Way::Lines),
    }
}
