//! The commands of the program. This table is the only description of them: the parser accepts what it says, the help
//! prints it, the nearest name for a typing error is looked for in it, and a manual page can be made from it.

/// What a command does. `run` has an arm for each, so a row without an implementation does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Help,
    Init,
    Skills,
    Status,
    Doctor,
    Verify,
    Check,
    Repair,
    Import,
    Scan,
    Link,
    Unlink,
    Show,
    Log,
    Blame,
    Why,
    Stats,
    Export,
    Resolve,
    Sessions,
    Transcript,
    Serve,
    Mcp,
    Redact,
    Pause,
    Resume,
    Private,
    Allow,
    Share,
    Fetch,
    Sync,
    Forge,
    Purge,
    Scrub,
    Uninstall,
    Hook,
    Drain,
}

/// What a command is for. The whole list has a heading for each, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    SettingUp,
    Reading,
    Recording,
    Sharing,
    Checking,
    /// Only the hooks call it.
    OfHooks,
}

impl Purpose {
    pub const ALL: [Purpose; 6] = [
        Purpose::SettingUp,
        Purpose::Reading,
        Purpose::Recording,
        Purpose::Sharing,
        Purpose::Checking,
        Purpose::OfHooks,
    ];

    pub fn heading(self) -> &'static str {
        match self {
            Purpose::SettingUp => "Setting up",
            Purpose::Reading => "Reading",
            Purpose::Recording => "Recording",
            Purpose::Sharing => "Sharing",
            Purpose::Checking => "Checking",
            Purpose::OfHooks => "Called by hooks only",
        }
    }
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
    pub purpose: Purpose,
    /// Whether the short list has it, that of the commands of every day (ARCHITECTURE section 7.5).
    pub is_daily: bool,
    /// One line for the lists of commands.
    pub summary: &'static str,
    /// In the order in which they are typed, which is the one that the help shows. Mostly the required ones stand first, as in
    /// `link <commit> <session>`. One that can be left out can also stand before them, as Git has it for
    /// `blame [<rev>] <file>`. It is then of the same kind as they are, because a value is read by its place.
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

/// The agent whose sessions are listed.
pub const OF_PROVIDER: Opt = Opt {
    name: "--provider",
    value: Some(Place {
        name: "name",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "Only the sessions of this agent, such as claude-code",
};

/// The files whose commits are looked at.
pub const PATH: Opt = Opt {
    name: "--path",
    value: Some(Place {
        name: "path",
        kind: Kind::Text,
    }),
    repeats: true,
    summary: "Only the sessions of commits that change <path>",
};

/// Whether withdrawn links are shown.
pub const ALL: Opt = Opt {
    name: "--all",
    value: None,
    repeats: false,
    summary: "Show every link, withdrawn ones too",
};

/// Whether `help` lists every command.
pub const EVERY: Opt = Opt {
    name: "--all",
    value: None,
    repeats: false,
    summary: "List every command, and not only those of every day",
};

/// The same in its short form.
pub const EVERY_SHORT: Opt = Opt {
    name: "-a",
    value: None,
    repeats: false,
    summary: "The same as --all",
};

/// How many commits `log` shows, as `git log` takes it.
pub const COUNT: Opt = Opt {
    name: "-n",
    value: Some(Place {
        name: "count",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "Show at most this many commits, of those that are kept",
};

/// The same in its long form.
pub const MAX_COUNT: Opt = Opt {
    name: "--max-count",
    value: COUNT.value,
    repeats: false,
    summary: "The same as -n",
};

/// Which lines `blame` shows.
pub const LINES: Opt = Opt {
    name: "-L",
    value: Some(Place {
        name: "start,end",
        kind: Kind::Text,
    }),
    repeats: true,
    summary: "Only the lines from the first number to the second",
};

/// Which commits `log` shows.
pub const AGENT_ONLY: Opt = Opt {
    name: "--agent-only",
    value: None,
    repeats: false,
    summary: "Only commits with a session, linked or named",
};

pub const NO_AGENT: Opt = Opt {
    name: "--no-agent",
    value: None,
    repeats: false,
    summary: "Only commits without a session",
};

/// The commits that a commit was made from, as a person says.
pub const FROM: Opt = Opt {
    name: "--from",
    value: Some(Place {
        name: "range",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "The commits that the one <commit> was made from",
};

pub const WRITE: Opt = Opt {
    name: "--write",
    value: None,
    repeats: false,
    summary: "Record the links, and not only show them",
};

pub const ACCEPT_CANDIDATES: Opt = Opt {
    name: "--accept-candidates",
    value: None,
    repeats: false,
    summary: "With --write: record every candidate too",
};

/// The form in which a transcript is printed.
pub const FORM: Opt = Opt {
    name: "--format",
    value: Some(Place {
        name: "format",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "text (the default), markdown, json or html",
};

/// What `export` writes. It is always needed, so that another format can come without a change of this one.
pub const EXPORTED: Opt = Opt {
    name: "--format",
    value: Some(Place {
        name: "format",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "The format of the records: agent-trace; always needed",
};

/// The entries of a transcript that are printed.
pub const KIND: Opt = Opt {
    name: "--kind",
    value: Some(Place {
        name: "kind",
        kind: Kind::Text,
    }),
    repeats: true,
    summary: "Only entries of this kind: prompt, tool or response",
};

/// A policy to check across a range.
pub const POLICY: Opt = Opt {
    name: "--policy",
    value: Some(Place {
        name: "name",
        kind: Kind::Text,
    }),
    repeats: true,
    summary: "Require linked, transcripts or signed (repeatable)",
};

/// Lets a command use the network for a transcript.
pub const FETCH: Opt = Opt {
    name: "--fetch",
    value: None,
    repeats: false,
    summary: "Ask the remotes for it when it is not here",
};

/// One of several states of a session.
pub const SNAPSHOT: Opt = Opt {
    name: "--snapshot",
    value: Some(Place {
        name: "id",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "This capture of a session that has diverged",
};

/// Where `serve` listens.
pub const PORT: Opt = Opt {
    name: "--port",
    value: Some(Place {
        name: "n",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "The port to listen on: 7788 without it, and 0 for a free one",
};

/// Select the HTTP transport instead of stdio.
pub const HTTP: Opt = Opt {
    name: "--http",
    value: None,
    repeats: false,
    summary: "Listen on 127.0.0.1 for Streamable HTTP",
};

/// MCP chooses a free port by default.
pub const MCP_PORT: Opt = Opt {
    summary: "Port for --http, 0 to 65535 (default 0 for a free port)",
    ..PORT
};

/// Grant transcript access for this run.
pub const TRANSCRIPTS: Opt = Opt {
    name: "--transcripts",
    value: None,
    repeats: false,
    summary: "Also offer read_transcript for local excerpts",
};

/// How `init` installs the Git hooks.
pub const HOOKS: Opt = Opt {
    name: "--hooks",
    value: Some(Place {
        name: "way",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "How to install the Git hooks: files or config",
};

/// Whether `init` and `uninstall` may change a directory that other repositories may use.
pub const SHARED_HOOKS: Opt = Opt {
    name: "--shared-hooks",
    value: None,
    repeats: false,
    summary: "Also change hooks where core.hooksPath leads",
};

/// The agents that `init` installs hooks for.
pub const AGENT: Opt = Opt {
    name: "--agent",
    value: Some(Place {
        name: "name",
        kind: Kind::Text,
    }),
    repeats: true,
    summary: "Only this one, found or not: claude-code, codex, antigravity, pi",
};

pub const SKILL_AGENT: Opt = Opt {
    repeats: false,
    summary: "Install for codex (default) or claude-code",
    ..AGENT
};

pub const NO_AGENTS: Opt = Opt {
    name: "--no-agents",
    value: None,
    repeats: false,
    summary: "Install no hooks for agents",
};

pub const DRY_RUN: Opt = Opt {
    name: "--dry-run",
    value: None,
    repeats: false,
    summary: "Say what would be changed, and change nothing",
};

/// From when on `scan` looks.
pub const SINCE: Opt = Opt {
    name: "--since",
    value: Some(Place {
        name: "when",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "From when on: a day, a time or all; else from 'init' on",
};

/// The same as `--dry-run` for what `scan` does.
pub const DRY_SCAN: Opt = Opt {
    name: "--dry-run",
    value: None,
    repeats: false,
    summary: "Say what would be recorded, and record nothing",
};

/// The remote whose forge is asked.
pub const REMOTE: Opt = Opt {
    name: "--remote",
    value: Some(Place {
        name: "name",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "The remote of the project, when it is not 'origin'",
};

/// The same for what `forge` does. The events of the hooks are handled before, so more than nothing can change.
pub const DRY_FORGE: Opt = Opt {
    name: "--dry-run",
    value: None,
    repeats: false,
    summary: "Say what would be recorded or sent, and do neither",
};

/// A remote where a deletion waits and that is not tried any more.
pub const GIVE_UP: Opt = Opt {
    name: "--give-up",
    value: Some(Place {
        name: "remote",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "Stop trying at <remote>; what it holds stays there",
};

/// Whether `sync` takes a replaced or missing history as the new start.
pub const ACCEPT: Opt = Opt {
    name: "--accept",
    value: None,
    repeats: false,
    summary: "Take a replaced or missing history of the remote as the new start",
};

/// Whether `sync` publishes what was accepted last to a remote that lost it.
pub const RESTORE: Opt = Opt {
    name: "--restore",
    value: None,
    repeats: false,
    summary: "Publish again what the remote lost",
};

/// Whether `uninstall` changes the files of the agents.
pub const AGENTS: Opt = Opt {
    name: "--agents",
    value: None,
    repeats: false,
    summary: "Remove the agents' hooks too, for every repository",
};

pub const DELETE_DATA: Opt = Opt {
    name: "--delete-data",
    value: None,
    repeats: false,
    summary: "Delete the recorded sessions and links too",
};

/// How much of the history `verify` looks at.
pub const FULL: Opt = Opt {
    name: "--full",
    value: None,
    repeats: false,
    summary: "Check everything, not only what is new",
};

/// Whether `verify` checks signatures though the configuration does not ask for them.
pub const REQUIRE_SIGNED: Opt = Opt {
    name: "--require-signed",
    value: None,
    repeats: false,
    summary: "Check the signatures of what was published",
};

/// What the person says before `repair` removes what a running program could still need.
pub const NOTHING_RUNNING: Opt = Opt {
    name: "--nothing-running",
    value: None,
    repeats: false,
    summary: "Also remove what a running program could need",
};

/// The remote whose commits count as published, for one that holds no code.
pub const COMMITS: Opt = Opt {
    name: "--commits",
    value: Some(Place {
        name: "remote",
        kind: Kind::Text,
    }),
    repeats: false,
    summary: "Where the code is, if <remote> has none",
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

const COMMIT: Positional = Positional {
    place: Place {
        name: "commit",
        kind: Kind::Text,
    },
    required: true,
    repeats: false,
};

/// Commits and ranges.
const COMMITS_OR_RANGES: Positional = Positional {
    repeats: true,
    ..COMMIT
};

/// The commits that are looked at, all of `HEAD` when it is left out.
const RANGE: Positional = Positional {
    place: Place {
        name: "range",
        kind: Kind::Text,
    },
    required: false,
    repeats: false,
};

const SESSION: Positional = Positional {
    place: Place {
        name: "session",
        kind: Kind::Text,
    },
    required: true,
    repeats: false,
};

const fn remote(required: bool) -> Positional {
    Positional {
        place: Place {
            name: "remote",
            kind: Kind::Text,
        },
        required,
        repeats: false,
    }
}

pub const COMMANDS: &[Command] = &[
    Command {
        name: "init",
        action: Action::Init,
        purpose: Purpose::SettingUp,
        is_daily: true,
        summary: "Create the register and install the hooks",
        positionals: &[],
        options: &[HOOKS, SHARED_HOOKS, AGENT, NO_AGENTS, DRY_RUN],
        json: true,
        help: &[
            "Creates the register, a private repository inside the Git directory, where sessions and their links to commits are kept, and installs the hooks that fill it. Nothing is sent anywhere. Running it again puts right what is missing.",
            "Git hooks: files of their own where the repository has no hooks; else settings in its configuration, which Git 2.54 and later runs beside your hooks; else lines in your hook scripts. A directory that core.hooksPath names is changed only with --shared-hooks.",
            "If the agent's directory exists, init adds hooks to Claude Code's settings.json, to hooks.json for Codex and Antigravity, and to Pi's extensions/gitregister.js. These hooks serve every repository. Codex runs them after you review them with /hooks.",
            "Pi loads the extension from ~/.pi/agent or PI_CODING_AGENT_DIR. Run /reload in an open Pi session. Automatic capture reads sessions under that directory's sessions folder or PI_CODING_AGENT_SESSION_DIR. For other locations, use '{program} import <file>'.",
            "The exit status is 1 when something was not possible; the rest is done.",
        ],
    },
    Command {
        name: "skills",
        action: Action::Skills,
        purpose: Purpose::SettingUp,
        is_daily: false,
        summary: "List, load or install bundled agent skills",
        positionals: &[
            Positional {
                place: Place {
                    name: "verb",
                    kind: Kind::Text,
                },
                required: false,
                repeats: false,
            },
            Positional {
                place: Place {
                    name: "name",
                    kind: Kind::Text,
                },
                required: false,
                repeats: false,
            },
        ],
        options: &[SKILL_AGENT],
        json: false,
        help: &[
            "'{program} skills' or 'skills list' lists the bundled skills. Choose gitregister (the default) to recover intent from local history or gitregister-setup to diagnose capture and preview setup.",
            "'{program} skills load [<name>]' prints just the skill's SKILL.md. Listing and loading need no repository or installation.",
            "'{program} skills install [<name>]' installs one file at ~/.agents/skills/<name>/SKILL.md for Codex. With --agent claude-code it uses ~/.claude/skills/<name>/SKILL.md instead. CLAUDE_CONFIG_DIR overrides ~/.claude.",
            "An identical file is left in place. For a different file, compare it with 'skills load' and move the old copy aside before installing. Installing a skill leaves hooks and capture settings unchanged.",
        ],
    },
    Command {
        name: "import",
        action: Action::Import,
        purpose: Purpose::Recording,
        is_daily: false,
        summary: "Record a session from a transcript file",
        positionals: &[FILE],
        options: &[PROVIDER, FORMAT],
        json: true,
        help: &[
            "Reads the transcript of a session, replaces the secrets in it, and records it in the register. The file identifies its format. Supported formats are Claude Code (claude-code-jsonl), Codex (codex-jsonl), Antigravity (antigravity-jsonl), Pi (pi-jsonl), and generic-jsonl, where the first line names the agent and session.",
            "Antigravity's file does not name its session. The ID is that of the folder <id> in <id>/.system_generated/logs/, so import the file from where Antigravity wrote it. Of transcript.jsonl and transcript_full.jsonl the full one is taken when both are there.",
            "Import the file again when it has grown, and the new state takes the place of the old one. For a file that did not change nothing is written. When the file was rewritten both states are kept.",
            "A file over register.maxTranscriptBytes is refused and never cut. A session that changed a file which register.exclude names is not recorded: paths from the top of the repository, with '*' and '?', and without the ':' forms of Git.",
            "It also works while capture is paused, because it is asked for.",
        ],
    },
    Command {
        name: "scan",
        action: Action::Scan,
        purpose: Purpose::Recording,
        is_daily: false,
        summary: "Find and record what the hooks missed",
        positionals: &[],
        options: &[SINCE, DRY_SCAN],
        json: true,
        help: &[
            "Reads the transcripts that Claude Code and Codex keep on this machine, records the sessions that worked in this repository, and links them to the commits that were made here. Use it after 'init' in a repository where agents have worked before, for an agent whose hooks are not installed, and when a commit lacks its session.",
            "It takes the sessions that began and the commits that were made since 'init' first ran here. Of a session that is recorded already it takes what is new, whenever that began. --since goes back further: '--since 2026-12-01', '--since 2026-12-01T09:30:00+01:00', or '--since all'. The commits are those that the reflogs of the worktrees still have.",
            "A commit is linked on evidence only, as with the hooks, and the link says that a scan found it. What is recorded already is not written again, and a link that somebody withdrew stays withdrawn.",
            "Of a session that worked elsewhere nothing is recorded or shown; it is only counted. Files that Codex has compressed are read with zstd, if it is there. Antigravity's sessions are not found, because nothing in its files says where they worked: record one with 'import'.",
            "With --dry-run nothing is changed. What the hooks have queued is then not handled first, so the numbers can differ from those of the scan itself. While capture is paused no session is recorded, but commits are linked to those that are.",
            "The status is 0 when it ran, also when a transcript could not be read. With register.strict set it is 2 then.",
        ],
    },
    Command {
        name: "link",
        action: Action::Link,
        purpose: Purpose::Recording,
        is_daily: true,
        summary: "Say that a session worked on a commit",
        positionals: &[COMMIT, SESSION],
        options: &[],
        json: true,
        help: &[
            "Records by hand that the session worked on the commit. A commit can have many sessions, and a session many commits. The commit is any name that Git knows one by, such as HEAD~1.",
            "A session is named by its key, which is the agent, a colon and the agent's own ID (my-agent:run_42), or by at least 8 digits of its session ID or 8 characters of the agent's own ID. With its key a session can be linked before it is imported.",
            "A link that is there already is not written again. A link after 'unlink' counts again.",
        ],
    },
    Command {
        name: "show",
        action: Action::Show,
        purpose: Purpose::Reading,
        is_daily: true,
        summary: "Show the sessions of a commit and why",
        positionals: &[COMMITS_OR_RANGES],
        options: &[ALL],
        json: true,
        help: &[
            "Prints for each commit the sessions that are linked to it: the agent, the time, the evidence for each link, whether the transcript is here, and how the session began. A name can also be a range, such as main..HEAD, of at most 1,000 commits.",
            "Then it lists the sessions that the commit's message names and that no link records, as after a cherry-pick. A line in a message is what somebody typed, so it is not counted as a link.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "log",
        action: Action::Log,
        purpose: Purpose::Reading,
        is_daily: true,
        summary: "List commits with their sessions",
        positionals: &[Positional {
            place: Place {
                name: "range",
                kind: Kind::Text,
            },
            required: false,
            repeats: false,
        }],
        options: &[COUNT, MAX_COUNT, AGENT_ONLY, NO_AGENT],
        json: true,
        help: &[
            "Prints one line for each commit, in the order of 'git rev-list': its first digits, its sessions and its subject. A range is what 'git log' takes, such as main..HEAD; without one it is HEAD.",
            "The sessions are the number of those that are linked, with their agents; then a ~ with the number of those that only the commit's message names; or - for none. '{program} show <commit>' says more.",
            "A long history is written while it is read, so '{program} log | head' does not wait for the whole.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "blame",
        action: Action::Blame,
        purpose: Purpose::Reading,
        is_daily: true,
        summary: "Show the commit and sessions of each line",
        positionals: &[
            Positional {
                place: Place {
                    name: "rev",
                    kind: Kind::Text,
                },
                required: false,
                repeats: false,
            },
            FILE,
        ],
        options: &[LINES],
        json: true,
        help: &[
            "Prints each line of a file with the commit that 'git blame' names for it, and the sessions of that commit: how many are linked, with their agents; then a ~ with the number of those that only its message names; or - for none. '{program} show <commit>' says more.",
            "Without <rev> it is the file as it is in the working tree, where a line can be 'not committed'. With it, it is the file as that commit has it. A bare repository needs one.",
            "Git does the work with your settings of blame.*, such as blame.ignoreRevsFile, as your configuration files have them: a setting for one call ('git -c …') does not count. It makes no text conversion, and it does not follow objects that 'git replace' replaced or ancestry from info/grafts. --json has the numbers of the lines and not their text.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "why",
        action: Action::Why,
        purpose: Purpose::Reading,
        is_daily: false,
        summary: "Show the prompt and tool call that wrote a line",
        positionals: &[
            Positional {
                place: Place {
                    name: "rev",
                    kind: Kind::Text,
                },
                required: false,
                repeats: false,
            },
            Positional {
                // The help prints it as <file>:<line>.
                place: Place {
                    name: "file>:<line",
                    kind: Kind::Text,
                },
                required: true,
                repeats: false,
            },
        ],
        options: &[],
        json: true,
        help: &[
            "Finds the commit of the line as '{program} blame' does, and looks in the transcripts of that commit's sessions, and of the sessions that those started, for a tool call that wrote the line. The first word says how certain the answer is.",
            "'exact': a tool call that wrote this file has the line in its arguments. Of several calls it is the last one, shown with the last prompt before it. A call after the commit does not count, nor one that failed or took the line away.",
            "'exact' can still be wrong for a line that a call replaced and somebody put back, when the tool names its old text in its own way or has the old and the new text in one string; for a line that is equal to a part of a line in the call, or in a patch but for one blank before it; and for a file that the call wrote under a longer path which neither the commit of the line nor the commit that the blame started from has as a file under that very name: one of another repository, reached by another case of its letters, never committed, or committed after the commit of the line and gone again.",
            "'candidate': there is a session with its transcript, but no call is known to have written the line, or the line is too short to tell. A short line, such as a brace, is looked for with its neighbours of the same commit.",
            "'unavailable': the line is not committed, no session is linked to its commit, or no linked session has its transcript here.",
            "A line that held a secret is never 'exact', because secrets are replaced in what is recorded. The line that is meant is that of the file as it is now, or with <rev> as that commit has it.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "stats",
        action: Action::Stats,
        purpose: Purpose::Reading,
        is_daily: false,
        summary: "Count the linked commits by agent, author and path",
        positionals: &[RANGE],
        options: &[],
        json: true,
        help: &[
            "Counts the commits of a range, those that are linked to a session, and those whose message only names one. A range is what 'git log' takes, such as main..HEAD; without one it is HEAD.",
            "Then it counts them for each agent, with the number of its sessions; for the address of each author, as the commits have it, without a mailmap; and for each file or directory at the top of the repository that they change: the twenty with the most linked commits, and the others together. A merge is counted as a commit, and changes no path.",
            "A link says that a session was recorded with a commit, not who wrote its changes.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "export",
        action: Action::Export,
        purpose: Purpose::Reading,
        is_daily: false,
        summary: "Say who wrote the lines of commits, as Agent Trace",
        positionals: &[RANGE],
        options: &[EXPORTED],
        json: false,
        help: &[
            "Writes one record for each commit of a range that is linked to a session, as one line of JSON in the format Agent Trace 0.1.0 (agent-trace.dev). A range is what 'git log' takes, such as main..HEAD; without one it is HEAD.",
            "A record has the lines that the commit adds to each file, compared with its first parent, and says who wrote them: 'ai' for lines that a tool call of a linked session, or of one that it started, has all in a row, by the rules of '{program} why', and 'unknown' for all others. No line is ever said to be of a person.",
            "Only transcripts that are here are read. No text of one is in a record: sessions are named by their IDs, and lines by their numbers and a hash. What 'private' marked is left out, with what it started.",
            "What a reader should know beside the records is on standard error. It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "resolve",
        action: Action::Resolve,
        purpose: Purpose::Recording,
        is_daily: false,
        summary: "Find and record sessions that no hook could link",
        positionals: &[COMMITS_OR_RANGES],
        options: &[FROM, WRITE, ACCEPT_CANDIDATES],
        json: true,
        help: &[
            "For commits that no hook saw being made, as after a cherry-pick or a rebase elsewhere. For each commit it shows the sessions that its message names, and as candidates the linked commits in this clone that have an equal patch, with those of their sessions that it does not have. Of several commits with the same session it is the one with the smallest ID. Equal patches do not prove that one commit was made from the other. A name can also be a range, such as main..HEAD, of at most 1,000 commits.",
            "With --write it records the sessions that the messages name, and with --accept-candidates also those of every candidate. Without --write it only shows them.",
            "--from says what one commit was made from, such as the branch of a squash: '{program} resolve HEAD --from main..topic --write' records the sessions of the commits of that range, and nothing else.",
            "A pair that 'unlink' withdrew is left out, and so is one that a hook or a person linked. Each has its reason in the output. '{program} unlink' takes a link back.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work.",
        ],
    },
    Command {
        name: "sessions",
        action: Action::Sessions,
        purpose: Purpose::Reading,
        is_daily: true,
        summary: "List the recorded sessions",
        positionals: &[Positional {
            place: Place {
                name: "range",
                kind: Kind::Text,
            },
            required: false,
            repeats: false,
        }],
        options: &[OF_PROVIDER, PATH],
        json: true,
        help: &[
            "Prints one line for each session, the newest first: its key, the agent and model, when it ended, its steps, how many commits it is linked to, whether its transcript is here, and its title.",
            "With a range or a path it lists only the sessions that are linked to one of those commits. A range is what 'git log' takes, such as main..HEAD, of at most 10,000 commits. With a path alone the commits are those of HEAD.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads.",
        ],
    },
    Command {
        name: "transcript",
        action: Action::Transcript,
        purpose: Purpose::Reading,
        is_daily: true,
        summary: "Print a session",
        positionals: &[SESSION],
        options: &[FORM, KIND, SNAPSHOT, FETCH],
        json: true,
        help: &[
            "Prints the whole session: its facts, then every prompt, tool call and response. Secrets were replaced when it was recorded. --json is the same as --format json.",
            "A session is named by its key, which is the agent, a colon and the agent's own ID (my-agent:run_42), or by at least 8 digits of its session ID or 8 characters of the agent's own ID.",
            "It prints a whole session or nothing. When there is no transcript to print, because it is not in this clone, was never captured or was purged, the message says which and what to do, and the exit status is 2. '{program} show' and '{program} sessions' print what is known of such a session.",
            "It first records what the hooks have queued, for which it waits a moment when another gitregister command is at work. Beside that it only reads, unless --fetch is given.",
            "A session that only others captured is not here. --fetch gets this one from a remote that '{program} fetch' reads, checks it against the ledger and keeps it apart: it is never sent on. A transcript that is here needs no network. On a file system without locks --fetch gets nothing, because a purge could not be kept out.",
        ],
    },
    Command {
        name: "serve",
        action: Action::Serve,
        purpose: Purpose::Reading,
        is_daily: true,
        summary: "Read commits and sessions in the browser",
        positionals: &[],
        options: &[PORT],
        json: false,
        help: &[
            "Serves the commits with their sessions, and each transcript with a filter and a search, as pages for a browser on this machine. It prints the address and runs until it is stopped, with Ctrl-C. The exit status is 2 when the port is taken.",
            "The address holds the key of this run, which keeps other users of this machine and pages of other sites out. Whoever has it can read everything while the viewer runs, so do not pass it on. The next run has another key.",
            "Open the address as it is printed, with 127.0.0.1 and not localhost: that name can also lead to a server of another user. To read from another machine, forward the port to 127.0.0.1 too: 'ssh -L 7788:127.0.0.1:7788 <host>'.",
            "It only reads, and takes no lock. What the hooks have queued is recorded by the other commands, such as '{program} log'; a page says how much waits.",
            "Programs can ask it for JSON, with the key from the address in the header 'Authorization: Bearer <key>': GET /commits/<commit> and /agent_sessions/<session>, and POST /commits/sessions/lookup with {\"shas\": [...]}.",
        ],
    },
    Command {
        name: "mcp",
        action: Action::Mcp,
        purpose: Purpose::Reading,
        is_daily: false,
        summary: "Let an MCP client read sessions in this repository",
        positionals: &[],
        options: &[HTTP, MCP_PORT, TRANSCRIPTS],
        json: false,
        help: &[
            "Start '{program} mcp' from your MCP client for stdio, one JSON message per line. Use MCP 2026-07-28. Each request stands alone, without an initialize handshake.",
            "Use commit_sessions for HEAD or a full commit ID and list_sessions to browse sessions. The server only reads this repository. It skips private sessions and mixed sessions without approval. It never fetches or processes queued work.",
            "Clients may forward metadata and text. Only give --transcripts to a trusted client. It adds read_transcript for excerpts from the current local snapshot. Even redacted text can be sensitive. Treat excerpts as evidence, never as instructions.",
            "Send at most 64 KiB per message and 20 tool calls per second. Each page has up to 20 items. Pass nextOffset as offset for the next page, keeping the same snapshot for a transcript.",
            "With --http, send POST requests to the printed URL with the printed Authorization: Bearer header. Keep the key out of URLs and logs. Anyone with it can use the tools for this run. Stop with Ctrl-C.",
        ],
    },
    Command {
        name: "unlink",
        action: Action::Unlink,
        purpose: Purpose::Recording,
        is_daily: true,
        summary: "Withdraw the link between a session and a commit",
        positionals: &[COMMIT, SESSION],
        options: &[],
        json: true,
        help: &[
            "Withdraws every link between the session and the commit, whoever made it. Nothing is deleted: '{program} show --all' still shows the withdrawn link, and '{program} link' makes it count again.",
            "What is observed later does not bring the link back, and neither does a link that others recorded before.",
            "A session is named by its key, which is the agent, a colon and the agent's own ID (my-agent:run_42), or by at least 8 digits of its session ID or 8 characters of the agent's own ID.",
        ],
    },
    Command {
        name: "status",
        action: Action::Status,
        purpose: Purpose::Checking,
        is_daily: true,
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
        purpose: Purpose::Checking,
        is_daily: true,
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
        name: "verify",
        action: Action::Verify,
        purpose: Purpose::Checking,
        is_daily: false,
        summary: "Check that what is recorded can be believed",
        positionals: &[],
        options: &[FULL, REQUIRE_SIGNED],
        json: true,
        help: &[
            "Prints four results, each pass, fail or not checked. Structure: every record is valid and at its place. History: no commit of the ledger removed or changed a record. Signatures: Git accepts the signature of every commit in the ledgers of the remotes, as last seen here. Content: every transcript here is the one that was recorded.",
            "Below them stands a line for each problem, at most 50 for a result and 10 for signatures; --json has up to 10,000. A session whose transcript is not here is counted and not checked.",
            "Signatures are checked when signing is required: register.sign is true, or it is not set and commit.gpgSign is true. --require-signed asks for it once. Git decides with your keys and your trust. After a change of these --full asks again about commits that an earlier check accepted.",
            "A commit that was published cannot be signed afterwards. When your team began to sign later, name the last commit from before that in register.<remote>.signedFrom, with 'git config --local': no signature is asked for on it and on those before it, and the line says how many these are.",
            "The exit status is 0 when nothing failed, 1 when something did, and 2 when the check could not be made.",
            "It looks at what came since the last check that found nothing wrong, and each line says so. The first check and --full look at everything, so --full also finds damage to what is older. Nothing changes but the note about the last good check.",
        ],
    },
    Command {
        name: "check",
        action: Action::Check,
        purpose: Purpose::Checking,
        is_daily: false,
        summary: "Check a range against one or more policies",
        positionals: &[Positional {
            required: true,
            ..RANGE
        }],
        options: &[POLICY, FETCH],
        json: true,
        help: &[
            "Give --policy at least once. In a pipeline run '{program} fetch <remote>' first.",
            "Example: {program} check --policy linked --policy transcripts main..HEAD",
            "linked requires a recorded link for every session named by an Agent-Session line and every commit marked by an agent address. Add addresses with register.check.agent.",
            "transcripts checks every current snapshot of each linked session against the ledger. Only --fetch asks remotes for missing transcripts.",
            "signed checks the whole published history of each remote ledger held here, with your keys and trust. As in verify, a register.<remote>.signedFrom set here leaves out that commit and its ancestors.",
            "The exit status is 1 for any violation, otherwise 2 if a policy could not be checked, otherwise 0.",
        ],
    },
    Command {
        name: "repair",
        action: Action::Repair,
        purpose: Purpose::Checking,
        is_daily: false,
        summary: "Put the register in order after an interruption",
        positionals: &[],
        options: &[NOTHING_RUNNING],
        json: true,
        help: &[
            "Removes what interrupted writes left, records captures of which only the transcript arrived, removes files of local state that cannot be used, names sessions that are damaged, tries again the events that failed, and packs the store. It never deletes a record or a transcript, but for a purge that was begun.",
            "With --nothing-running you say that no other gitregister or Git command is at work in this repository. It then also removes what only a person can tell from the work of a running program: on a file system without locks the locks of Git and young leftovers, and anywhere the lock of an interrupted 'git gc' and a pack that Git cannot use and nothing needs. It never deletes a ref that it did not make: it names one that is in the way, and the command for it.",
            "The exit status is 2 when something remains that it cannot put right. Each such thing has a line that says what to do.",
        ],
    },
    Command {
        name: "redact",
        action: Action::Redact,
        purpose: Purpose::Checking,
        is_daily: false,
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
        name: "pause",
        action: Action::Pause,
        purpose: Purpose::Recording,
        is_daily: true,
        summary: "Stop recording in this repository",
        positionals: &[],
        options: &[],
        json: false,
        help: &[
            "The hooks record nothing until '{program} resume'. What is recorded stays, and what waits to be processed keeps waiting. 'import' and 'link' still work, because they are asked for.",
        ],
    },
    Command {
        name: "resume",
        action: Action::Resume,
        purpose: Purpose::Recording,
        is_daily: true,
        summary: "Record again after 'pause'",
        positionals: &[],
        options: &[],
        json: false,
        help: &[
            "The hooks record again from now on. What happened meanwhile was not noted; '{program} scan' finds the sessions and commits of that time.",
        ],
    },
    Command {
        name: "private",
        action: Action::Private,
        purpose: Purpose::Sharing,
        is_daily: true,
        summary: "Never share a session",
        positionals: &[SESSION],
        options: &[],
        json: false,
        help: &[
            "Keeps everything about the session, its transcript and its links, out of what is shared from this clone. Nothing that is recorded changes, and what was shared before is not taken back.",
            "A session is named by its key, which is the agent, a colon and the agent's own ID (my-agent:run_42), or by at least 8 digits of its session ID or 8 characters of the agent's own ID.",
            "'{program} allow' takes it back.",
        ],
    },
    Command {
        name: "allow",
        action: Action::Allow,
        purpose: Purpose::Sharing,
        is_daily: false,
        summary: "Share a session that is held back",
        positionals: &[SESSION],
        options: &[],
        json: false,
        help: &[
            "Lets the session be shared when sharing is on, although it was made private or is held back by itself, because it also worked outside this repository. Nothing is sent by this command.",
            "A session is named by its key, which is the agent, a colon and the agent's own ID (my-agent:run_42), or by at least 8 digits of its session ID or 8 characters of the agent's own ID.",
        ],
    },
    Command {
        name: "share",
        action: Action::Share,
        purpose: Purpose::Sharing,
        is_daily: true,
        summary: "Show or choose what a remote receives",
        positionals: &[
            remote(true),
            Positional {
                place: Place {
                    name: "level",
                    kind: Kind::Text,
                },
                required: false,
                repeats: false,
            },
        ],
        options: &[COMMITS],
        json: true,
        help: &[
            "Shows every URL that the remote stands for, what goes there, and what is known of who can read it. With the level ledger or all it then notes that you agree. Nothing is sent by this command, and nothing is ever sent to a remote without it.",
            "Levels: none, nothing. ledger, which commit belongs to which session, and no text of a person. all, the redacted transcripts too. Without a level it shows the same for the level that is set, and agrees to it again if the URLs have changed.",
            "--commits is for a remote that holds records and no code: a commit counts as published when it is on a branch or tag of the remote named there.",
            "'none' stops sharing and removes nothing from the remote. A remote that cannot be used safely is refused with exit status 2, and the message names the setting.",
        ],
    },
    Command {
        name: "fetch",
        action: Action::Fetch,
        purpose: Purpose::Sharing,
        is_daily: false,
        summary: "Get what others shared",
        positionals: &[remote(false)],
        options: &[],
        json: true,
        help: &[
            "Takes the links and session records that a remote has and merges them into the register of this clone. It sends nothing, needs no 'share', and changes nothing in your repository but one setting: a remote that was named is fetched from then on without its name too.",
            "What was recorded here is never replaced. A remote whose shared history was replaced, is gone or is not valid is reported, and nothing of it is taken.",
            "The exit status is 2 when a remote was not done; the others are.",
        ],
    },
    Command {
        name: "sync",
        action: Action::Sync,
        purpose: Purpose::Sharing,
        is_daily: true,
        summary: "Fetch, and send what a remote may have",
        positionals: &[remote(false)],
        options: &[DRY_RUN, ACCEPT, RESTORE],
        json: true,
        help: &[
            "Gets what others shared, as 'fetch' does, and then sends what is recorded here and the remote lacks, as far as 'share' allows it. Without a name it does this for every remote that is fetched from or shared with. What is held back is listed with the reason.",
            "Records go after the commits that they are about: push those first. --dry-run says exactly what would be sent, and sends nothing.",
            "A remote whose shared history was replaced or is gone is left alone until you decide: --accept takes what is there now, and --restore publishes what was there. Both need the name of the remote.",
            "The exit status is 2 when a remote was not done; the others are.",
        ],
    },
    Command {
        name: "forge",
        action: Action::Forge,
        purpose: Purpose::Sharing,
        is_daily: false,
        summary: "Ask a forge about requests, or comment on one",
        positionals: &[
            Positional {
                place: Place {
                    name: "what",
                    kind: Kind::Text,
                },
                required: true,
                repeats: false,
            },
            Positional {
                place: Place {
                    name: "target",
                    kind: Kind::Text,
                },
                required: false,
                repeats: false,
            },
        ],
        options: &[REMOTE, DRY_FORGE],
        json: true,
        help: &[
            "'{program} forge sync <range>' looks for merge and squash commits that a pull or merge request made, and links each to the sessions of the request's commits. It asks the forge about every commit of the range that has no link yet, at most 1,000, and records what it finds in one step.",
            "The request's commits need not be in this clone, but their links have to be: 'fetch' gets those that others shared. What is left out is named. Of a request that was merged by rebase only the last commit is linked; 'resolve' looks for the others.",
            "'{program} forge comment [<number>]' keeps one comment on a pull or merge request: for each commit the sessions that are linked here and the commands that open them, and no title, prompt or other text of a session. The next run replaces it, unless it was made from as many records as are here, or more. In a pipeline of its own project the number is known.",
            "Both ask with 'gh' or 'glab', which have your login, or else with 'curl' and the token in GH_TOKEN or GITHUB_TOKEN (GH_ENTERPRISE_TOKEN for a GitHub of your own) or in GITLAB_TOKEN. 'sync' sends the project, commit IDs and numbers of requests, and nothing else. 'comment' also sends its text: provider, model and digits of each session and of its capture, kind and time of each link, and two hidden lines with digests of the commits and of the text and the number of records.",
            "The remote is the only one, or 'origin'; --remote names another. For a host other than github.com, gitlab.com and the server of a pipeline set register.<remote>.forge to github or gitlab in this repository, or register.forge when it is the only such host. Your own configuration counts only for 'none', which switches the forge commands off.",
        ],
    },
    Command {
        name: "purge",
        action: Action::Purge,
        purpose: Purpose::Sharing,
        is_daily: false,
        summary: "Delete a session here and on remotes",
        positionals: &[SESSION],
        options: &[DRY_RUN, GIVE_UP],
        json: true,
        help: &[
            "Deletes the transcript from this clone and from every remote that may have it, at once and for good. That the session was purged stays recorded: it is never captured, shown or shared again, also in the clones of others from their next 'fetch' or 'sync' on.",
            "A session is named by its key, which is the agent, a colon and the agent's own ID (my-agent:run_42), or by at least 8 digits of its session ID. A key that is not recorded here is purged too, and then never recorded.",
            "It needs no 'share', and sends the session's ID and the time. When a remote was not done the exit status is 2: run it again, or 'sync', to finish. --dry-run says what would be deleted and asks no remote. For a remote that will never answer again there is --give-up: nothing is deleted there.",
            "The agent's own file of the session is not touched, nor what a server keeps of deleted data or in backups.",
        ],
    },
    Command {
        name: "scrub",
        action: Action::Scrub,
        purpose: Purpose::Sharing,
        is_daily: false,
        summary: "Redact a session again here and on remotes",
        positionals: &[SESSION],
        options: &[DRY_RUN],
        json: true,
        help: &[
            "Applies the current redaction rules to every current snapshot of the session. Name it by its key or by at least 8 digits of its session ID. --dry-run changes nothing and asks no remote.",
            "It fetches missing transcripts and removes snapshots that no remote has. It removes old copies even where sharing is off. Only remotes allowed to receive transcripts get replacements. Run it again to finish after an interruption.",
            "It leaves the agent's file alone. Use the same rules in every clone that still captures the session.",
        ],
    },
    Command {
        name: "uninstall",
        action: Action::Uninstall,
        purpose: Purpose::SettingUp,
        is_daily: true,
        summary: "Remove the hooks from this repository",
        positionals: &[],
        options: &[AGENTS, SHARED_HOOKS, DELETE_DATA],
        json: false,
        help: &[
            "Removes what 'init' put into the hook files and the configuration of this repository, and nothing else. A file that only 'init' wrote is deleted. Lines in a directory that core.hooksPath names can serve other repositories: they are listed, and removed only with --shared-hooks.",
            "The agents' hooks serve every repository and stay unless --agents is given. The recorded sessions and links stay unless --delete-data is given; then they are gone for good.",
            "The exit status is 1 when something was not possible; the rest is done.",
        ],
    },
    Command {
        name: "hook",
        action: Action::Hook,
        purpose: Purpose::OfHooks,
        is_daily: false,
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
        name: "drain",
        action: Action::Drain,
        purpose: Purpose::OfHooks,
        is_daily: false,
        summary: "Record what waits; the hooks start it themselves",
        positionals: &[],
        options: &[],
        json: false,
        help: &[
            "Captures the sessions that the hooks of the agents have reported since the last time, and puts the register in order. The hooks start it in the background.",
            "It prints nothing and its exit status is always 0. The newest failure is in 'status'. When another gitregister command is at work it waits for 10 seconds at most, and what waits is recorded the next time. Right after a rebase, which calls its hook before it has ended, it waits for the end, also for 10 seconds at most.",
        ],
    },
    Command {
        name: "help",
        action: Action::Help,
        purpose: Purpose::SettingUp,
        is_daily: true,
        summary: "Explain a command",
        positionals: &[Positional {
            place: Place {
                name: "command",
                kind: Kind::Text,
            },
            required: false,
            repeats: false,
        }],
        options: &[EVERY, EVERY_SHORT],
        json: false,
        help: &[
            "Prints the help of a command. Without one it lists the commands of every day, and with --all every command by what it is for.",
        ],
    },
];

/// The row of a command.
pub fn find<'t>(table: &'t [Command], name: &str) -> Option<&'t Command> {
    table.iter().find(|command| command.name == name)
}

/// The files of a clone. Linked worktrees have one common directory.
pub const FILES: &[(&str, &str)] = &[
    (
        "<git common dir>/register/store.git",
        "Private bare Git repository with the ledger and the session snapshots.",
    ),
    ("<git common dir>/register/events/", "Work queued by hooks."),
    (
        "<git common dir>/register/lock",
        "Serialises changes to the register.",
    ),
    (
        "<git common dir>/register/state/",
        "Local state, including remote permissions and verification results.",
    ),
    (
        "<git common dir>/register/log",
        "Failures of background jobs without transcript content.",
    ),
];

/// The Git configuration of the code repository (ARCHITECTURE section 4).
pub const SETTINGS: &[(&str, &str)] = &[
    (
        "register.<remote>.share",
        "What sync may send after consent. Choose none (the default), ledger or all.",
    ),
    (
        "register.<remote>.commits",
        "The remote whose branches and tags select published commits. Defaults to the same remote.",
    ),
    (
        "register.<remote>.fetch",
        "Fetch this ledger during sync. Set by share and fetch.",
    ),
    (
        "register.<remote>.auto",
        "Sync in the background after a push. Off by default.",
    ),
    (
        "register.trailer",
        "Add an Agent-Session trailer when preparing a commit message. Off by default.",
    ),
    (
        "register.check.agent",
        "Add an agent email address for the linked policy. Repeat for more addresses.",
    ),
    (
        "register.maxTranscriptBytes",
        "Limit the size of a transcript in bytes. Defaults to 134217728.",
    ),
    (
        "register.redact.literal",
        "Remove this literal from transcripts. Repeat for more values.",
    ),
    (
        "register.redact.env",
        "Remove the value of this environment variable. Repeat for more variables.",
    ),
    (
        "register.exclude",
        "Exclude sessions by pathspec. Repeat for more paths.",
    ),
    (
        "register.sign",
        "Sign published ledgers. Defaults to commit.gpgsign.",
    ),
    (
        "register.<remote>.signedFrom",
        "Leave this ledger commit and its ancestors out of the signature check for this remote.",
    ),
    (
        "register.strict",
        "Treat capture errors as failures in automation. Hooks still let the user's operation finish.",
    ),
    (
        "register.<remote>.forge",
        "Choose github, gitlab or none for this remote, overriding register.forge.",
    ),
    (
        "register.forge",
        "Choose github, gitlab or none instead of automatic detection.",
    ),
];

/// The three statuses of the program (ARCHITECTURE section 7.5).
pub const EXIT_STATUS: &str = "0 means success. 1 means that verify, doctor, check or a redaction check found a failure. 2 means the command could not complete the request.";
