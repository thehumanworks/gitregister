//! The commands of the program. This table is the only description of them: the parser accepts what it says, the help
//! prints it, the nearest name for a typing error is looked for in it, and a manual page can be made from it.

/// What a command does. `run` has an arm for each, so a row without an implementation does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Help,
    Init,
    Status,
    Doctor,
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
            "In a register with more than 10,000 records most of them are counted by their names and not opened. The output then says so.",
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
