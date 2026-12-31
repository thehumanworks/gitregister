//! One thing that `init` or `uninstall` did, or in a plan would do, as a line for a person and as data.

use register_core::json::Json;

use crate::view::text;

/// What became of a file or a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// A file that was not there.
    Created,
    /// Something in a file that has other things too.
    Added,
    /// What was there from before is now what it has to be.
    Updated,
    /// It was so already.
    InPlace,
    Removed,
    /// The whole file.
    Deleted,
    /// It was seen and is not changed, because nobody asked for it, and why.
    Left(String),
    /// It could not be done, and why.
    NotPossible(String),
}

impl Done {
    /// The word of the line, that of a plan, and the word of the data.
    fn words(&self) -> [&'static str; 3] {
        match self {
            Done::Created => ["created", "would create", "created"],
            Done::Added => ["added to", "would add to", "added"],
            Done::Updated => ["updated", "would update", "updated"],
            Done::InPlace => ["in place", "in place", "unchanged"],
            Done::Removed => ["removed from", "would remove from", "removed"],
            Done::Deleted => ["deleted", "would delete", "deleted"],
            Done::Left(_) => ["left", "would leave", "left"],
            Done::NotPossible(_) => ["not possible", "not possible", "notPossible"],
        }
    }

    fn reason(&self) -> Option<&str> {
        match self {
            Done::Left(why) | Done::NotPossible(why) => Some(why),
            _ => None,
        }
    }
}

/// What was done at one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The name of the hook or of the agent.
    pub of: &'static str,
    /// None when it cannot be told.
    pub path: Option<String>,
    /// The section of the configuration, when the path is that of a configuration.
    pub setting: Option<String>,
    pub done: Done,
    /// What a person can put there instead.
    pub by_hand: Option<ByHand>,
    /// What a person can do about a file that stays and that Git does not run.
    pub run_again: Option<RunAgain>,
}

/// What a person can add to a file that is not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByHand {
    /// Where it goes.
    pub how: String,
    /// Text to be copied, including line breaks for a complete extension.
    pub text: String,
}

/// A file that keeps lines of a person and that Git does not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAgain {
    /// Why the file stayed, and why Git does not run it.
    pub why: String,
    /// The command that lets Git run it.
    pub command: String,
}

impl Step {
    pub fn new(of: &'static str, path: &str, done: Done) -> Step {
        Step {
            of,
            path: Some(path.to_string()),
            setting: None,
            done,
            by_hand: None,
            run_again: None,
        }
    }

    /// What became of something whose path cannot be told.
    pub fn without_path(of: &'static str, done: Done) -> Step {
        Step {
            path: None,
            ..Step::new(of, "", done)
        }
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.done, Done::NotPossible(_))
    }

    /// The lines for a person. The text to copy has a line of its own.
    pub fn lines(&self, is_plan: bool) -> Vec<String> {
        let [done, planned, _] = self.done.words();
        let (word, width) = if is_plan { (planned, 17) } else { (done, 12) };
        let place = self.path.as_deref().unwrap_or(self.of);
        let mut line = format!("  {word:<width$} {place}");
        if let Some(setting) = &self.setting {
            line.push_str(&format!(" [{setting}]"));
        }
        if let Some(reason) = self.done.reason() {
            line.push_str(&format!(": {reason}"));
        }
        let mut lines = vec![line];
        if let Some(by_hand) = &self.by_hand {
            lines.push(format!("    {}:", by_hand.how));
            if by_hand.text.contains('\n') {
                lines.extend(by_hand.text.lines().map(str::to_string));
            } else {
                lines.push(format!("    {}", by_hand.text));
            }
        }
        if let Some(run_again) = &self.run_again {
            lines.push(format!("    {}; to have it run:", run_again.why));
            lines.push(format!("    {}", run_again.command));
        }
        lines
    }

    /// The same as data. `kind` is what the name is of: `hook` or `agent`.
    pub fn json(&self, kind: &str) -> Json {
        let [.., result] = self.done.words();
        let mut members = vec![(kind.to_string(), text(self.of))];
        if let Some(path) = &self.path {
            members.push(("path".to_string(), text(path)));
        }
        if let Some(setting) = &self.setting {
            members.push(("setting".to_string(), text(setting)));
        }
        members.push(("result".to_string(), text(result)));
        if let Some(reason) = self.done.reason() {
            members.push(("reason".to_string(), text(reason)));
        }
        if let Some(by_hand) = &self.by_hand {
            members.push(("byHand".to_string(), text(&by_hand.text)));
        }
        if let Some(run_again) = &self.run_again {
            members.push(("reason".to_string(), text(&run_again.why)));
            members.push(("command".to_string(), text(&run_again.command)));
        }
        Json::Object(members)
    }
}
