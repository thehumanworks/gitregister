//! From the arguments to a request, by the rules of the table. It does no input or output.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::unix::ffi::OsStrExt;

use crate::nearest::nearest;
use crate::table::{Command, GLOBAL, HELP, HELP_SHORT, JSON, Kind, Opt, Place, find};

/// A value from the command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Path(OsString),
}

/// What the arguments ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request<'t> {
    /// The command, if one was named.
    pub command: Option<&'t Command>,
    /// The options in the order in which they were given.
    pub options: Vec<(&'t Opt, Option<Value>)>,
    /// The other arguments. With `--help` or `--version` there can be fewer than the command needs.
    pub positionals: Vec<Value>,
}

impl Request<'_> {
    /// Whether an option was given.
    pub fn has(&self, option: &Opt) -> bool {
        self.options.iter().any(|(given, _)| *given == option)
    }

    /// The values that an option was given, in order.
    pub fn values(&self, option: &Opt) -> impl Iterator<Item = &Value> {
        let given = self
            .options
            .iter()
            .filter(move |(given, _)| *given == option);
        given.filter_map(|(_, value)| value.as_ref())
    }
}

/// Why the arguments are refused. Text of the user in it is not escaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageError {
    UnknownCommand {
        given: String,
        nearest: Option<&'static str>,
    },
    UnknownOption {
        given: String,
        /// The command that does not have it, if one was named.
        command: Option<&'static str>,
        nearest: Option<&'static str>,
    },
    /// An option that only commands have stands alone.
    NoCommand {
        option: &'static str,
    },
    NoValue {
        option: &'static str,
        value: &'static str,
    },
    /// An option that takes no value was given one.
    NotAValue {
        option: &'static str,
    },
    Twice {
        option: &'static str,
    },
    /// The value has to be text and is not UTF-8.
    NotText {
        name: &'static str,
        given: String,
    },
    MissingArgument {
        name: &'static str,
    },
    TooMany {
        given: String,
    },
}

impl UsageError {
    /// That there is no such command, with the name that was probably meant.
    pub fn unknown_command(table: &'static [Command], given: &str) -> UsageError {
        UsageError::UnknownCommand {
            given: given.to_string(),
            nearest: nearest(given, table.iter().map(|command| command.name)),
        }
    }
}

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let nearest = match self {
            UsageError::UnknownCommand { given, nearest } => {
                write!(f, "there is no command '{given}'.")?;
                nearest
            }
            UsageError::UnknownOption {
                given,
                command,
                nearest,
            } => {
                match command {
                    Some(command) => write!(f, "'{command}' has no option '{given}'.")?,
                    None => write!(f, "there is no option '{given}'.")?,
                }
                nearest
            }
            UsageError::NoCommand { option } => {
                write!(f, "'{option}' needs a command.")?;
                &None
            }
            UsageError::NoValue { option, value } => {
                write!(f, "'{option}' needs a value: {option} <{value}>.")?;
                &None
            }
            UsageError::NotAValue { option } => {
                write!(f, "'{option}' takes no value.")?;
                &None
            }
            UsageError::Twice { option } => {
                write!(f, "'{option}' was given twice.")?;
                &None
            }
            UsageError::NotText { name, given } => {
                write!(f, "<{name}> has to be UTF-8 text, and '{given}' is not.")?;
                &None
            }
            UsageError::MissingArgument { name } => {
                write!(f, "the argument <{name}> is missing.")?;
                &None
            }
            UsageError::TooMany { given } => {
                write!(f, "'{given}' is one argument too many.")?;
                &None
            }
        };
        match nearest {
            Some(name) => write!(f, " Did you mean '{name}'?"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for UsageError {}

/// Reads the arguments that follow the name of the program.
pub fn parse(
    table: &'static [Command],
    arguments: &[OsString],
) -> Result<Request<'static>, UsageError> {
    let mut request = Request {
        command: None,
        options: Vec::new(),
        positionals: Vec::new(),
    };
    let mut options_ended = false;
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let bytes = argument.as_bytes();
        if options_ended || bytes == b"-" || !bytes.starts_with(b"-") {
            take_word(table, &mut request, argument)?;
        } else if bytes == b"--" {
            options_ended = true;
        } else {
            take_option(&mut request, argument, || rest.next())?;
        }
    }

    // What stood before the command could not be checked against it.
    if request.has(&JSON) {
        match request.command {
            None => return Err(UsageError::NoCommand { option: JSON.name }),
            Some(command) if !command.json => {
                return Err(unknown_option(JSON.name, Some(command)));
            }
            Some(_) => {}
        }
    }
    let is_answered_without = GLOBAL
        .iter()
        .any(|option| option.value.is_none() && request.has(option));
    let expected = request
        .command
        .map_or(&[][..], |command| command.positionals);
    match expected.get(request.positionals.len()) {
        Some(next) if next.required && !is_answered_without => {
            let name = next.place.name;
            Err(UsageError::MissingArgument { name })
        }
        _ => Ok(request),
    }
}

/// Whether arguments that were refused ask for a JSON answer: they name a command that can give one, and the option.
pub fn asks_for_json(table: &[Command], arguments: &[OsString]) -> bool {
    let mut options = arguments.iter().take_while(|argument| *argument != "--");
    let can = |argument: &OsString| {
        let command = argument.to_str().and_then(|name| find(table, name));
        command.is_some_and(|command| command.json)
    };
    options.any(|argument| argument == JSON.name) && arguments.iter().any(can)
}

/// Takes an argument that is no option: the command, or what the command works on.
fn take_word(
    table: &'static [Command],
    request: &mut Request<'static>,
    argument: &OsStr,
) -> Result<(), UsageError> {
    let shown = || argument.to_string_lossy().into_owned();
    let Some(command) = request.command else {
        let row = argument.to_str().and_then(|name| find(table, name));
        request.command = Some(row.ok_or_else(|| UsageError::unknown_command(table, &shown()))?);
        return Ok(());
    };
    let last = command.positionals.last().filter(|last| last.repeats);
    let positional = command.positionals.get(request.positionals.len()).or(last);
    let positional = positional.ok_or_else(|| UsageError::TooMany { given: shown() })?;
    request.positionals.push(value(positional.place, argument)?);
    Ok(())
}

/// Takes `--name`, `--name=value` or `--name value`.
fn take_option<'a>(
    request: &mut Request<'static>,
    argument: &OsStr,
    next: impl FnOnce() -> Option<&'a OsString>,
) -> Result<(), UsageError> {
    let bytes = argument.as_bytes();
    let equals = bytes.iter().position(|byte| *byte == b'=');
    // Only a long option has its value in the same argument.
    let (name, inside) = match equals.filter(|_| bytes.starts_with(b"--")) {
        Some(at) => (&bytes[..at], Some(OsStr::from_bytes(&bytes[at + 1..]))),
        None => (bytes, None),
    };
    let name = OsStr::from_bytes(name);
    let option = if name == HELP_SHORT {
        Some(&HELP)
    } else {
        options_of(request.command).find(|option| name == option.name)
    };
    let option = option.ok_or_else(|| unknown_option(&name.to_string_lossy(), request.command))?;

    if request.has(option) && !option.repeats {
        return Err(UsageError::Twice {
            option: option.name,
        });
    }
    let value = match (option.value, inside) {
        (None, None) => None,
        (None, Some(_)) => {
            return Err(UsageError::NotAValue {
                option: option.name,
            });
        }
        (Some(place), inside) => {
            let given = inside.or_else(|| next().map(OsString::as_os_str));
            let given = given.ok_or(UsageError::NoValue {
                option: option.name,
                value: place.name,
            })?;
            Some(value(place, given)?)
        }
    };
    request.options.push((option, value));
    Ok(())
}

fn value(place: Place, given: &OsStr) -> Result<Value, UsageError> {
    match place.kind {
        Kind::Path => Ok(Value::Path(given.to_os_string())),
        Kind::Text => match given.to_str() {
            Some(text) => Ok(Value::Text(text.to_string())),
            None => Err(UsageError::NotText {
                name: place.name,
                given: given.to_string_lossy().into_owned(),
            }),
        },
    }
}

/// The options that a command accepts. Without one, those that may stand before it.
pub fn options_of(command: Option<&'static Command>) -> impl Iterator<Item = &'static Opt> {
    let own = command.map_or(&[][..], |command| command.options);
    let json = command.is_none_or(|command| command.json).then_some(&JSON);
    own.iter().chain(json).chain(GLOBAL)
}

fn unknown_option(given: &str, command: Option<&'static Command>) -> UsageError {
    UsageError::UnknownOption {
        given: given.to_string(),
        command: command.map(|command| command.name),
        nearest: nearest(given, options_of(command).map(|option| option.name)),
    }
}
