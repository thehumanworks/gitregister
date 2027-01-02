//! From the arguments to a request, by the rules of the table. It does no input or output.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::unix::ffi::OsStrExt;

use crate::nearest::nearest;
use crate::table::{
    Command, EVERY, EVERY_SHORT, GLOBAL, HELP, HELP_SHORT, JSON, Kind, Opt, Place, VERSION, find,
};
use crate::words::repeated;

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

/// Arguments that the table does not allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The first thing that is wrong.
    pub error: UsageError,
    /// Everything that could be read, before the error and after it. It tells how to print the error.
    pub request: Request<'static>,
}

/// Why the arguments are refused. A message repeats the start of what was given, which is not escaped.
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
                write!(f, "there is no command '{}'.", repeated(given))?;
                nearest
            }
            UsageError::UnknownOption {
                given,
                command,
                nearest,
            } => {
                let given = repeated(given);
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
                let given = repeated(given);
                write!(f, "<{name}> has to be UTF-8 text, and '{given}' is not.")?;
                &None
            }
            UsageError::MissingArgument { name } => {
                write!(f, "the argument <{name}> is missing.")?;
                &None
            }
            UsageError::TooMany { given } => {
                write!(f, "'{}' is one argument too many.", repeated(given))?;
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

/// Reads the arguments that follow the name of the program. All of them are read, also after one that is wrong: whether
/// `--help` or `--json` was asked for does not depend on where it stands. With `--help` nothing is refused.
pub fn parse(
    table: &'static [Command],
    arguments: &[OsString],
) -> Result<Request<'static>, Box<Refused>> {
    let mut request = Request {
        command: None,
        options: Vec::new(),
        positionals: Vec::new(),
    };
    let mut first_error = None;
    let mut options_ended = false;
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let bytes = argument.as_bytes();
        let taken = if options_ended || bytes == b"-" || !bytes.starts_with(b"-") {
            match first_error {
                // After a name that is no command, the next word is none either.
                Some(UsageError::UnknownCommand { .. }) => Ok(()),
                _ => take_word(table, &mut request, argument),
            }
        } else if bytes == b"--" {
            options_ended = true;
            Ok(())
        } else {
            take_option(&mut request, argument, || rest.next())
        };
        first_error = first_error.or(taken.err());
    }
    let first_error = first_error.or_else(|| incomplete(&request));
    // With `--help` it is not refused, and it is no option of the command either.
    if let Some(command) = request.command {
        let is_of_other = |option: &Opt| {
            [&EVERY, &EVERY_SHORT].contains(&option) && !command.options.contains(option)
        };
        request.options.retain(|(option, _)| !is_of_other(option));
    }
    match first_error {
        Some(error) if !request.has(&HELP) => Err(Box::new(Refused { error, request })),
        _ => Ok(request),
    }
}

/// What is wrong with arguments each of which could be read.
fn incomplete(request: &Request<'static>) -> Option<UsageError> {
    // What stood before the command could not be checked against it.
    if request.has(&JSON) {
        match request.command {
            None if !request.has(&VERSION) => {
                return Some(UsageError::NoCommand { option: JSON.name });
            }
            Some(command) if !command.json => {
                return Some(unknown_option(JSON.name, Some(command)));
            }
            _ => {}
        }
    }
    for option in [&EVERY, &EVERY_SHORT] {
        let has_it = |command: &Command| command.options.contains(option);
        if request.has(option) && !request.command.is_some_and(has_it) {
            return Some(unknown_option(option.name, None));
        }
    }
    let is_answered_without = GLOBAL
        .iter()
        .any(|option| option.value.is_none() && request.has(option));
    let expected = request
        .command
        .map_or(&[][..], |command| command.positionals);
    // One that can be left out can stand before one that cannot, so they are counted.
    let mut required = expected.iter().filter(|one| one.required);
    let name = required.nth(request.positionals.len())?.place.name;
    (!is_answered_without).then_some(UsageError::MissingArgument { name })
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
    // Only a long option has its value in the same argument. Behind a `://` the sign is a part of a URL, perhaps of the
    // password in it, and a message needs all of a URL to hide that.
    let is_of_url = |at: usize| bytes[..at].windows(3).any(|three| three == b"://");
    let (name, inside) = match equals.filter(|at| bytes.starts_with(b"--") && !is_of_url(*at)) {
        Some(at) => (&bytes[..at], Some(OsStr::from_bytes(&bytes[at + 1..]))),
        None => (bytes, None),
    };
    let name = OsStr::from_bytes(name);
    let option = if name == HELP_SHORT {
        Some(&HELP)
    } else {
        // A command without a JSON form is refused with a document all the same, so the option is taken here and
        // refused at the end. So is what only `help` has, before it is known whether `--help` stands somewhere.
        let of_help = request.command.is_none().then_some([&EVERY, &EVERY_SHORT]);
        let options = options_of(request.command).chain([&JSON]);
        let mut options = options.chain(of_help.into_iter().flatten());
        options.find(|option| name == option.name)
    };
    let option = option.ok_or_else(|| unknown_option(&name.to_string_lossy(), request.command))?;

    let given = match option.value {
        None if inside.is_some() => {
            return Err(UsageError::NotAValue {
                option: option.name,
            });
        }
        None => None,
        // Taken before anything else is checked: whatever is wrong, it is a value and no option.
        Some(place) => match inside.or_else(|| next().map(OsString::as_os_str)) {
            Some(given) => Some((place, given)),
            None => {
                return Err(UsageError::NoValue {
                    option: option.name,
                    value: place.name,
                });
            }
        },
    };
    if request.has(option) && !option.repeats {
        return Err(UsageError::Twice {
            option: option.name,
        });
    }
    let value = given
        .map(|(place, given)| value(place, given))
        .transpose()?;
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
        nearest: {
            let options = options_of(command).filter(|option| option.is_for_a_person());
            nearest(given, options.map(|option| option.name))
        },
    }
}
