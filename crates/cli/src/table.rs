//! The commands of the program. This table is the only description of them: the parser accepts what it says, the help
//! prints it, the nearest name for a typing error is looked for in it, and a manual page can be made from it.

/// What a command does. `run` has an arm for each, so a row without an implementation does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Help,
    Init,
    Status,
    Doctor,
    Import,
    Redact,
    Hook,
}

/// What a value given on the command line may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text, for example a session key. It has to be UTF-8.
    Text,
    /// A path, which may have any bytes.
    Path,
}

/// A value that an option takes, or an argument by its position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// What the help calls it, without brackets.
    pub name: &'static str,
    pub kind: Kind,
}

/// An option.
#[derive(Debug, PartialEq, Eq)]
pub struct Opt {
    /// As it is typed, with its dashes.
    pub name: &'static str,
    /// The value it takes, if it takes one.
    pub value: Option<Place>,
    /// Whether it may be given more than once.
    pub repeats: bool,
    /// One line for the help.
    pub summary: &'static str,
}

/// An argument by its position.
#[derive(Debug, PartialEq, Eq)]
pub struct Positional {
    pub place: Place,
    pub required: bool,
    /// Whether it takes all arguments that are left. Only the last one of a command can.
    pub repeats: bool,
}

/// A command.
#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    pub name: &'static str,
    pub action: Action,
    /// One line for the list of commands.
    pub summary: &'static str,
    pub positionals: &'static [Positional],
    /// Its own options. Those in `GLOBAL` and `JSON` are not among them.
    pub options: &'static [Opt],
    /// Whether it has the option `JSON`.
    pub json: bool,
    /// The long help: paragraphs, which the reader's side breaks into lines. `{program}` stands for the name that the
    /// program was called by.
    pub help: &'static [&'static str],
}

pub const HELP: Opt = Opt {
    name: "--help",
    value: None,
    repeats: false,
    summary: "Print the help of a command, or this list",
};

/// The one short form there is, of `--help`. Git answers `git register --help` itself and passes this one on.
pub const HELP_SHORT: &str = "-h";

pub const VERSION: Opt = Opt {
    name: "--version",
    value: None,
    repeats: false,
    summary: "Print the version",
};

pub const DIRECTORY: Opt = Opt {
    name: "-C",
    value: Some(Place {
        name: "dir",
        kind: Kind::Path,
    }),
    repeats: true,
    summary: "Run as if started in <dir>",
};

/// The options that stand before or after any command.
pub const GLOBAL: [&Opt; 3] = [&HELP, &VERSION, &DIRECTORY];

/// The option of the commands whose row says so. It too may stand before the command.
pub const JSON: Opt = Opt {
    name: "--json",
    value: None,
    repeats: false,
    summary: "Print one JSON document instead of text",
};

/// The agent that a transcript is of.
pub const PROVIDER: Opt = Opt {
    name: "--provider",
    value: Some(Place {
        name: "name",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "The agent; it must be the one that the file names",
};

/// The format of a transcript.
pub const FORMAT: Opt = Opt {
    name: "--format",
    value: Some(Place {
        name: "format",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "The format of the file, instead of finding it out",
};

/// What `redact` is asked to do.
pub const CHECK: Opt = Opt {
    name: "--check",
    value: None,
    repeats: false,
    summary: "Report what would be redacted; always needed",
};

/// The one file that a command reads.
const FILE: Positional = Positional {
    place: Place {
        name: "file",
        kind: Kind::Text,
    },
    required: true,
    repeats: false,
};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "init",
        action: Action::Init,
        summary: "Create the register of this repository",
        positionals: &[],
        options: &[],
        json: false,
        help: &[
            "Creates the register: a private Git repository inside the Git directory of this repository, where sessions and their links to commits are kept. All worktrees share it.",
            "Nothing else changes. No commit, ref, file or setting of your repository is touched, and nothing is sent anywhere. Running it again does nothing.",
        ],
    },
    Command {
        name: "status",
        action: Action::Status,
        summary: "Show what is recorded, what waits and what failed",
        positionals: &[],
        options: &[],
        json: true,
        help: &[
            "Shows on one screen whether capture is on, how many sessions and links are recorded, what waits to be processed, what failed last, and how much disk the register uses.",
            "In a register with more than 10,000 records no record is opened, and what their names say is counted: sessions, link records and the commits they are about, void records, tombstones. The output then says 'counted by name'.",
            "It only reads, and takes no lock.",
        ],
    },
    Command {
        name: "doctor",
        action: Action::Doctor,
        summary: "Check the installation and the register",
        positionals: &[],
        options: &[],
        json: true,
        help: &[
            "Prints one line for each check: ok, warn, fail, or skip when it could not be made. Anything that is wrong has its fix on the line below.",
            "The exit status is 1 when a check fails. Warnings alone give 0.",
            "It changes nothing.",
        ],
    },
    Command {
        name: "import",
        action: Action::Import,
        summary: "Record a session from a transcript file",
        positionals: &[FILE],
        options: &[PROVIDER, FORMAT],
        json: true,
        help: &[
            "Reads the transcript of a session, replaces the secrets in it, and records it in the register. The file is a session file of Claude Code (format claude-code-jsonl), a rollout file of Codex (format codex-jsonl), or one in the format generic-jsonl: JSON lines, of which the first names the agent and the session. Which of the three it is shows in the file itself.",
            "Import the file again when it has grown, and the new state takes the place of the old one. For a file that did not change nothing is written. When the file was rewritten both states are kept.",
            "A file over register.maxTranscriptBytes is refused and never cut. A session that changed a file which register.exclude names is not recorded: paths from the top of the repository, with '*' and '?', and without the ':' forms of Git.",
            "It also works while capture is paused, because it is asked for.",
        ],
    },
    Command {
        name: "redact",
        action: Action::Redact,
        summary: "Report the secrets in a file, without showing them",
        positionals: &[FILE],
        options: &[CHECK],
        json: true,
        help: &[
            "Prints one line for each secret that would be replaced if the file were imported: the line where it starts, its kind and its length, and never the secret.",
            "Inside a repository the secrets of register.redact.literal and register.redact.env are looked for too.",
            "The exit status is 1 when something was found, and 0 when nothing was. It changes nothing.",
        ],
    },
    Command {
        name: "hook",
        action: Action::Hook,
        summary: "What Git and the agents call; not for people",
        positionals: &[
            Positional {
                place: Place {
                    name: "name",
                    kind: Kind::Text,
                },
                required: true,
                repeats: false,
            },
            Positional {
                place: Place {
                    name: "arg",
                    kind: Kind::Path,
                },
                required: false,
                repeats: true,
            },
        ],
        options: &[],
        json: false,
        help: &[
            "Git calls it with the name of a hook (post-commit, post-rewrite, pre-push, prepare-commit-msg) and that hook's arguments, and an agent calls 'hook agent <provider>' with one JSON object on standard input.",
            "It notes in the register what happened and returns; the work is done later, in the background. prepare-commit-msg adds the trailer 'Agent-Session' to the message of a commit that an agent makes, if register.trailer is true.",
            "It prints nothing and its status is always 0, so that no commit, push or session fails because of it. What went wrong is shown by '{program} status'. In a repository without a register, and while capture is paused, it does nothing.",
        ],
    },
    Command {
        name: "help",
        action: Action::Help,
        summary: "Explain a command",
        positionals: &[Positional {
            place: Place {
                name: "command",
                kind: Kind::Text,
            },
            required: false,
            repeats: false,
        }],
        options: &[],
        json: false,
        help: &["Prints the help of a command, or the list of commands when none is named."],
    },
];

/// The row of a command.
pub fn find<'t>(table: &'t [Command], name: &str) -> Option<&'t Command> {
    table.iter().find(|command| command.name == name)
}
