//! The help, made from the table.

use register_render::man;

use crate::parse::options_of;
use crate::table::{
    Action, COMMANDS, Command, EXIT_STATUS, FILES, GLOBAL, HELP, HELP_SHORT, Opt, Positional,
    Purpose, SETTINGS,
};

/// The longest line.
const WIDTH: usize = 79;

const ABOUT: &str =
    "gitregister records AI coding-agent sessions and links them to the Git commits they produced.";

/// The commands of every day, for a program that was called by the name `program`. It fits on a screen.
pub fn list(table: &[Command], program: &str) -> Vec<String> {
    let daily = table.iter().filter(|command| command.is_daily).collect();
    let mut lines = page(vec![("Commands", daily)], program);
    lines.push(format!("Run '{program} help --all' to list every command."));
    lines
}

/// Every command, by what it is for.
pub fn whole_list(table: &[Command], program: &str) -> Vec<String> {
    let groups = Purpose::ALL.map(|purpose| {
        let of_it = table.iter().filter(|command| command.purpose == purpose);
        (purpose.heading(), of_it.collect())
    });
    page(groups.to_vec(), program)
}

/// A list of commands under headings.
fn page(groups: Vec<(&str, Vec<&Command>)>, program: &str) -> Vec<String> {
    let mut lines = wrap(ABOUT);
    lines.push(String::new());
    lines.push(format!("Usage: {}", general_usage(program)));
    lines.push(String::new());
    let commands = groups.iter().flat_map(|(_, commands)| commands);
    let rows = commands.map(|command| (name_of(command), command.summary));
    // The columns are the same under every heading.
    let mut rows = columns(rows.collect()).into_iter();
    for (heading, commands) in &groups {
        lines.push(format!("{heading}:"));
        lines.extend(rows.by_ref().take(commands.len()));
        lines.push(String::new());
    }
    lines.push("Options of every command:".to_string());
    lines.extend(columns(
        GLOBAL.iter().map(|option| described(option)).collect(),
    ));
    lines.push(String::new());
    lines.push(format!(
        "Run '{program} help <command>' to read about one command."
    ));
    lines
}

fn general_usage(program: &str) -> String {
    format!("{program} [-C <dir>] <command> [<options>]")
}

fn usage(command: &Command, program: &str) -> String {
    let mut usage = format!("{program} {}", name_of(command));
    if command.json || !command.options.is_empty() {
        usage.push_str(" [<options>]");
    }
    usage
}

fn paragraphs<'a>(
    command: &'static Command,
    program: &'a str,
) -> impl Iterator<Item = String> + 'a {
    command
        .help
        .iter()
        .map(move |paragraph| paragraph.replace("{program}", program))
}

/// The help of one command.
pub fn command(command: &'static Command, program: &str) -> Vec<String> {
    let mut lines = vec![format!("Usage: {}", usage(command, program))];
    for paragraph in paragraphs(command, program) {
        lines.push(String::new());
        lines.extend(wrap(&paragraph));
    }
    lines.push(String::new());
    lines.push("Options:".to_string());
    lines.extend(columns(options_of(Some(command)).map(described).collect()));
    lines
}

/// The manuals installed for Git, with the words and accepted options of the executable.
pub fn manuals() -> Vec<(String, String)> {
    let program = "git register";
    let overview = man::Overview {
        version: crate::VERSION,
        about: ABOUT,
        usage: &general_usage(program),
        options: GLOBAL.iter().map(|option| described(option)).collect(),
        files: FILES,
        settings: SETTINGS,
        exit_status: EXIT_STATUS,
    };
    let commands: Vec<_> = COMMANDS
        .iter()
        .map(|command| man::Command {
            name: command.name,
            summary: command.summary,
            usage: usage(command, program),
            description: paragraphs(command, program).collect(),
            options: options_of(Some(command)).map(described).collect(),
            exit_status: match command.action {
                Action::Hook => "A hook always exits with status 0.",
                Action::Check | Action::Verify | Action::Doctor | Action::Redact => EXIT_STATUS,
                _ => "0 means success. 2 means the command could not complete the request.",
            },
        })
        .collect();
    man::pages(&overview, &commands)
}

/// The name of a command with its arguments.
fn name_of(command: &Command) -> String {
    let mut name = command.name.to_string();
    for positional in command.positionals {
        name.push(' ');
        name.push_str(&shown(positional));
    }
    name
}

fn shown(positional: &Positional) -> String {
    let more = if positional.repeats { "..." } else { "" };
    let name = positional.place.name;
    if positional.required {
        format!("<{name}>{more}")
    } else {
        format!("[<{name}>{more}]")
    }
}

fn described(option: &Opt) -> (String, &'static str) {
    let name = match option.value {
        Some(value) => format!("{} <{}>", option.name, value.name),
        None if *option == HELP => format!("{HELP_SHORT}, {}", option.name),
        None => option.name.to_string(),
    };
    (name, option.summary)
}

/// Two columns, the first as wide as its longest entry.
fn columns(rows: Vec<(String, &str)>) -> Vec<String> {
    let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    let row = |(name, text): &(String, &str)| format!("  {name:width$}  {text}");
    rows.iter().map(row).collect()
}

/// Breaks a paragraph into lines at its spaces.
fn wrap(paragraph: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in paragraph.split(' ') {
        match lines.last_mut() {
            Some(line) if line.len() + 1 + word.len() <= WIDTH => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-INST-005
    #[test]
    fn a_paragraph_is_broken_at_spaces_and_loses_nothing() {
        let paragraph = "word ".repeat(100) + &"x".repeat(200) + " end";
        let lines = wrap(&paragraph);
        assert_eq!(lines.join(" "), paragraph);
        for (line, next) in lines.iter().zip(&lines[1..]) {
            assert!(line.len() <= WIDTH || !line.contains(' '), "{line}");
            let word = next.split(' ').next().unwrap();
            assert!(line.len() + 1 + word.len() > WIDTH, "{line} has room");
        }
        assert_eq!(wrap("one"), ["one"]);
        let exact = format!("{} {}", "a".repeat(39), "b".repeat(39));
        assert_eq!(wrap(&exact), [exact.as_str()]);
        assert_eq!(wrap(&format!("{exact}b")).len(), 2);
    }
}
