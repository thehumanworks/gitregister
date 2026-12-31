//! The signature of the commit that is published (ARCHITECTURE section 5.5, "Signing"; DECISIONS D47 and D99): whether one is
//! required, with which key, the one command that makes the commit, and whether what came of it is what was asked for.
//!
//! The user's own Git signs. What is decided here is only what Git cannot know: the commit names no person, so Git would
//! look for a key of nobody.

use std::fmt;

use register_kernel::names;

use crate::ids::{CommitId, Time};
use crate::plan::{PUBLISH, Run, WRITER};

/// How each signature begins that Git can look at, whatever format it has, and how a line of it begins when all of it is there.
const ARMOUR: &[u8] = b"-----BEGIN ";
const ARMOUR_END: &[u8] = b"-----END ";

/// The settings that decide, as a pattern for `git config --get-regexp -z`.
pub const SETTINGS: &str =
    r"^(register\.sign|commit\.gpgsign|user\.(signingkey|name|email)|gpg\.format)$";

/// The two keys that say whether signing is required, as a person writes them.
const REGISTER_SIGN: &str = "register.sign";
const COMMIT_SIGN: &str = "commit.gpgSign";

/// The largest number that Git takes for a boolean.
const MAX_NUMBER: i64 = 2_147_483_647;

/// The start of the command. Without it an `i18n.commitEncoding` of the user adds a header to the commit.
const START: [&str; 2] = ["-c", "i18n.commitEncoding=UTF-8"];
/// The settings that Git does not read. They are for the host, which gives Git the time, and the directory that has its
/// objects, in variables.
const AT: &str = "gitregister.at=";
const PLACE: &str = "gitregister.in=";
const SUBCOMMAND: &str = "commit-tree";
const SIGN: &str = "-S";

/// The last value of a setting. Git has the later ones count.
#[derive(Clone, Copy, Default)]
enum Setting<'a> {
    #[default]
    Unset,
    /// The key stands alone, which is true for a boolean.
    Alone,
    Value(&'a [u8]),
}

impl<'a> Setting<'a> {
    /// The value, if it is text.
    fn text(self) -> Option<&'a str> {
        match self {
            Setting::Value(value) => std::str::from_utf8(value).ok(),
            Setting::Unset | Setting::Alone => None,
        }
    }
}

/// The settings of the user about signing. It has no `Debug`, because they name a person.
#[derive(Clone, Default)]
pub struct Settings<'a> {
    register_sign: Setting<'a>,
    commit_sign: Setting<'a>,
    signing_key: Setting<'a>,
    format: Setting<'a>,
    name: Setting<'a>,
    email: Setting<'a>,
}

/// Whether the published commit has to be signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Required {
    #[default]
    No,
    Yes,
    /// The value of this key is no boolean, so it cannot be told. That is never "no".
    Unknown(&'static str),
}

/// The key to sign with, as Git is told.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Key(Option<String>);

/// Without the key, because it can name a person.
impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Key").finish_non_exhaustive()
    }
}

/// What the settings of the user come to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signing {
    pub required: Required,
    /// The key that signs when it is required.
    pub key: Key,
}

impl<'a> Settings<'a> {
    /// Reads what Git prints for [`SETTINGS`]: each entry is the key, a line feed and the value, or the key alone, and a
    /// NUL.
    pub fn read(printed: &'a [u8]) -> Settings<'a> {
        let mut settings = Settings::default();
        for entry in printed.split(|byte| *byte == 0) {
            let mut parts = entry.splitn(2, |byte| *byte == b'\n');
            let place = match parts.next().unwrap_or_default() {
                b"register.sign" => &mut settings.register_sign,
                b"commit.gpgsign" => &mut settings.commit_sign,
                b"user.signingkey" => &mut settings.signing_key,
                b"gpg.format" => &mut settings.format,
                b"user.name" => &mut settings.name,
                b"user.email" => &mut settings.email,
                _ => continue,
            };
            *place = parts.next().map_or(Setting::Alone, Setting::Value);
        }
        settings
    }

    /// Whether signing is required, and the key for it.
    pub fn signing(&self) -> Signing {
        Signing {
            required: self.required(),
            key: self.key(),
        }
    }

    /// Whether signing is required: `register.sign` says so, and `commit.gpgsign` when that is not set.
    pub fn required(&self) -> Required {
        let (key, setting) = match self.register_sign {
            Setting::Unset => (COMMIT_SIGN, self.commit_sign),
            setting => (REGISTER_SIGN, setting),
        };
        let is_true = match setting {
            Setting::Unset => Some(false),
            Setting::Alone => Some(true),
            Setting::Value(value) => boolean(value),
        };
        match is_true {
            Some(true) => Required::Yes,
            Some(false) => Required::No,
            None => Required::Unknown(key),
        }
    }

    /// Which key signs. Where none is named Git decides by the same settings, and says what it lacks.
    pub fn key(&self) -> Key {
        if !matches!(self.signing_key, Setting::Unset) {
            let key = self.signing_key.text();
            return Key(key.filter(|key| !key.is_empty()).map(str::to_string));
        }
        // Git asks `gpg.ssh.defaultKeyCommand` or the agent. It knows this word in this form alone.
        if self.format.text() == Some("ssh") {
            return Key(None);
        }
        // For OpenPGP and X.509 it looks for a key of the committer, who is no person here. A format that is not known is
        // for Git to refuse.
        let person = self.name.text().zip(self.email.text());
        Key(person.map(|(name, email)| format!("{name} <{email}>")))
    }
}

/// What Git takes a value for: one of its words, or a number with a unit of 1024 and its powers. None for what it refuses.
pub fn boolean(value: &[u8]) -> Option<bool> {
    let text = std::str::from_utf8(value).ok()?;
    let is = |word: &str| text.eq_ignore_ascii_case(word);
    if ["true", "yes", "on"].into_iter().any(is) {
        return Some(true);
    }
    if ["", "false", "no", "off"].into_iter().any(is) {
        return Some(false);
    }
    let text = text.trim_start_matches(|one: char| one.is_ascii_whitespace());
    let units = [('k', 1 << 10), ('m', 1 << 20), ('g', 1 << 30)];
    let unit = units.iter().find_map(|(letter, unit)| {
        let digits = text.strip_suffix([*letter, letter.to_ascii_uppercase()])?;
        Some((digits, *unit))
    });
    let (digits, unit): (&str, i64) = unit.unwrap_or((text, 1));
    let digits = digits.strip_prefix(['+', '-']).unwrap_or(digits);
    // As in C: `0x` for sixteen, `0` for eight.
    let (digits, base) = match digits.strip_prefix("0x").or(digits.strip_prefix("0X")) {
        Some(digits) => (digits, 16),
        None if digits.starts_with('0') => (digits, 8),
        None => (digits, 10),
    };
    // Rust would read a second sign.
    if digits.starts_with(['+', '-']) {
        return None;
    }
    let number = i64::from_str_radix(digits, base).ok()?.checked_mul(unit)?;
    (number <= MAX_NUMBER).then_some(number != 0)
}

/// The ID of a tree: 40 or 64 lowercase hex digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeId(String);

impl TreeId {
    /// The ID that `text` is, if it is one.
    pub fn new(text: &str) -> Option<TreeId> {
        names::is_commit_id(text).then(|| TreeId(text.to_string()))
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The commit that a remote gets as its ledger, before it is made.
#[derive(Clone, PartialEq, Eq)]
pub struct ToSign {
    pub tree: TreeId,
    /// The ledger that the remote has, or none for its first one. After it comes the one that was accepted last, in the commit with
    /// which `sync --restore` joins the two.
    pub parents: Vec<CommitId>,
    pub at: Time,
    pub key: Key,
    /// The attempt whose directory has the tree and the parent, and gets the commit.
    pub place: Run,
}

/// The argument that names the directory of an attempt to sign, after a `-c`.
pub fn place(run: Run) -> String {
    format!("{PLACE}{}", run.name())
}

/// The attempt that such an argument names.
pub fn parse_place(argument: &str) -> Option<Run> {
    Run::parse(argument.strip_prefix(PLACE)?)
}

/// What a commit is that Git made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made {
    /// The one that was asked for, with a signature. Whether the signature is good was not looked at.
    Signed,
    /// The one that was asked for, without a signature, or with something in its place that no Git takes for one.
    NotSigned,
    /// Another one.
    Other,
}

/// The message of the commit, which is the standard input of the command.
pub fn message() -> String {
    format!("{PUBLISH}\n")
}

/// The name and the address of the author and the committer, who is no person.
pub fn writer() -> (&'static str, &'static str) {
    let parts = WRITER.split_once(" <").unwrap_or((WRITER, ""));
    (parts.0, parts.1.trim_end_matches('>'))
}

impl ToSign {
    /// The arguments of Git that make the commit.
    pub fn args(&self) -> Vec<String> {
        let mut args: Vec<String> = START.map(str::to_string).into();
        args.extend(["-c".to_string(), format!("{AT}{}", self.at.seconds())]);
        args.extend(["-c".to_string(), place(self.place)]);
        args.push(SUBCOMMAND.to_string());
        args.push(format!("{SIGN}{}", self.key.0.as_deref().unwrap_or("")));
        for parent in &self.parents {
            args.extend(["-p".to_string(), parent.as_str().to_string()]);
        }
        args.push(self.tree.0.clone());
        args
    }

    /// The time of the commit and where it is made, when these arguments are the command in exactly this form, and none for
    /// all others.
    pub fn time_and_place(args: &[&str]) -> Option<(Time, Run)> {
        let (at, place, rest) = match args.strip_prefix(&START[..])? {
            ["-c", at, "-c", place, SUBCOMMAND, key, rest @ ..] if key.starts_with(SIGN) => {
                (at, place, rest)
            }
            _ => return None,
        };
        let place = parse_place(place)?;
        let (parents, tree) = match rest {
            [tree] => (&[][..], tree),
            ["-p", parent, tree] => (&[parent][..], tree),
            ["-p", first, "-p", second, tree] => (&[first, second][..], tree),
            _ => return None,
        };
        let is_commit = |id: &&&str| CommitId::new(id).is_some();
        let is_rest = parents.iter().all(is_commit) && TreeId::new(tree).is_some();
        let at = at.strip_prefix(AT)?;
        let time = Time::new(at.parse().ok()?)?;
        // A number has other forms too, and one alone is written here.
        (is_rest && time.seconds().to_string() == at).then_some((time, place))
    }

    /// What the commit with the content `text` is. The status of Git does not say it: Git 2.34 ends with 0 and has made
    /// a commit without a signature when the program that signs gives none and does not fail.
    pub fn judge(&self, text: &[u8]) -> Made {
        let mut head = format!("tree {}\n", self.tree.as_str());
        for parent in &self.parents {
            head.push_str(&format!("parent {}\n", parent.as_str()));
        }
        let when = self.at.seconds();
        head.push_str(&format!(
            "author {WRITER} {when} +0000\ncommitter {WRITER} {when} +0000\n"
        ));
        let end = format!("\n{}", message());
        let rest = text.strip_prefix(head.as_bytes());
        let Some(headers) = rest.and_then(|rest| rest.strip_suffix(end.as_bytes())) else {
            return Made::Other;
        };
        if headers.is_empty() {
            return Made::NotSigned;
        }
        // The lines of one header: each after the first begins with a space.
        let mut lines = headers.split_inclusive(|byte| *byte == b'\n');
        let first = lines.next().unwrap_or_default();
        let first = first.strip_prefix(header(self.tree.as_str()));
        let mut signature = Vec::new();
        for line in [first].into_iter().chain(lines.map(Some)) {
            let line = line.and_then(|line| line.strip_prefix(b" ")?.strip_suffix(b"\n"));
            let Some(line) = line else {
                return Made::Other;
            };
            signature.push(line);
        }
        // Git looks for the start of a signature at its first byte. A program can also have stopped in the middle of one.
        let begins = signature
            .first()
            .is_some_and(|line| line.starts_with(ARMOUR));
        let ends = signature.iter().any(|line| line.starts_with(ARMOUR_END));
        match begins && ends {
            true => Made::Signed,
            false => Made::NotSigned,
        }
    }
}

/// Whether the commit `id` with the content `text` has a signature, good or bad. Git looks at the first header of the name
/// that belongs to the format of the repository, and at no other.
pub fn has_signature(id: &CommitId, text: &[u8]) -> bool {
    let header = header(id.as_str());
    let mut headers = text
        .split(|byte| *byte == b'\n')
        .take_while(|line| !line.is_empty());
    headers.any(|line| {
        let rest = line.strip_prefix(header);
        rest.is_some_and(|rest| rest.starts_with(b" "))
    })
}

/// The name of the header with the signature, in a repository whose IDs are like this one.
fn header(id: &str) -> &'static [u8] {
    match id.len() {
        64 => b"gpgsig-sha256",
        _ => b"gpgsig",
    }
}
