//! The help, made from the table.

use crate::parse::options_of;
use crate::table::{Command, GLOBAL, HELP, HELP_SHORT, Opt, Positional, Purpose};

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
    lines.push(format!("Usage: {program} [-C <dir>] <command> [<options>]"));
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

/// The help of one command.
pub fn command(command: &'static Command, program: &str) -> Vec<String> {
    let mut usage = format!("Usage: {program} {}", name_of(command));
    if command.json || !command.options.is_empty() {
        usage.push_str(" [<options>]");
    }
    let mut lines = vec![usage];
    for paragraph in command.help {
        lines.push(String::new());
        lines.extend(wrap(&paragraph.replace("{program}", program)));
    }
    lines.push(String::new());
    lines.push("Options:".to_string());
    let options = options_of(Some(command)).filter(|option| option.is_for_a_person());
    lines.extend(columns(options.map(described).collect()));
    lines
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
