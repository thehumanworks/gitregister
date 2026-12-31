//! The configuration of the user that a capture reads (ARCHITECTURE section 4.5), and the keys for the forge (section 5.11).

use register_core::capture::{Exclude, Rules};
use register_core::event::RemoteName;
use register_core::forge::{Said, Setting};
use register_core::ids::CommitId;
use register_host::{Host, HostError, MAX_OUTPUT_BYTES, Repo};

use crate::VERSION;

/// The most bytes of a transcript, unless the user says otherwise (REQ-STORE-005).
const DEFAULT_MAX_BYTES: usize = 128 * 1024 * 1024;

/// The largest limit that can be configured. What is stored has to be read back, and one answer of Git is limited.
const LARGEST_MAX_BYTES: u64 = MAX_OUTPUT_BYTES - 1024 * 1024;

/// The most names of environment variables (DETECTORS section 4).
const MAX_ENV_NAMES: usize = 256;

const MAX_BYTES: &str = "register.maxTranscriptBytes";
const LITERAL: &str = "register.redact.literal";
const ENV: &str = "register.redact.env";
const EXCLUDE: &str = "register.exclude";
/// Whether a command that a pipeline runs fails on what a person is only told of.
const STRICT: &str = "register.strict";
/// Which forge the one host is that is not public. For one remote it is [`forge_of`].
pub const FORGE: &str = "register.forge";

/// The keys that are read, as Git writes them.
const KEYS: &str =
    r"^register\.(maxtranscriptbytes|exclude|redact\.(literal|env))$|^core\.(bare|worktree)$";

/// The configuration, checked.
#[derive(Debug)]
pub struct Config {
    pub max_bytes: usize,
    pub rules: Rules,
    /// The variables of `register.redact.env` whose values cannot be searched for.
    pub skipped_env: Vec<String>,
    pub exclude: Exclude,
    /// Where the main worktree is, when it is not beside the Git directory.
    pub core_worktree: Option<String>,
    /// Whether the main repository has no worktree.
    pub is_core_bare: bool,
}

/// Why the configuration cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    Host(HostError),
    /// The value of a key is of no use. The text names the key and never holds the value.
    Unusable {
        key: String,
        problem: String,
    },
}

impl ConfigError {
    pub fn unusable(key: &str, problem: impl ToString) -> ConfigError {
        let (key, problem) = (key.to_string(), problem.to_string());
        ConfigError::Unusable { key, problem }
    }
}

/// Reads the configuration of the repository.
pub fn read(host: &mut impl Host) -> Result<Config, ConfigError> {
    from_entries(&entries(host, KEYS)?, |name| host.env(name))
}

/// The extra addresses that mark an agent commit (FORMATS section 7).
pub fn agents(host: &mut impl Host) -> Result<Vec<String>, ConfigError> {
    let key = "register.check.agent";
    let args = [
        "config",
        "--get-regexp",
        "--show-scope",
        "-z",
        r"^register\.check\.agent$",
    ];
    let entries = printed(host, &args)?;
    values_of(key, &entries)
        .map(|(_, value)| {
            value
                .filter(|address| !address.is_empty())
                .map(str::to_string)
                .ok_or_else(|| ConfigError::unusable(key, format!("{key} needs an e-mail address")))
        })
        .collect()
}

/// The key that says which forge the host of a remote is.
pub fn forge_of(remote: &RemoteName) -> String {
    format!("register.{}.forge", remote.as_str())
}

/// What the configuration says of the forge of a remote, or of all when there is none to ask about. The key of the remote comes
/// first: when it says something, the other one does not matter (DECISIONS D100).
pub fn forge(host: &mut impl Host, remote: Option<&RemoteName>) -> Result<Said, ConfigError> {
    let args = [
        "config",
        "--get-regexp",
        "--show-scope",
        "-z",
        r"^register\.(.+\.)?forge$",
    ];
    let printed = printed(host, &args)?;
    if let Some(remote) = remote
        && let Some(setting) = setting_of(&forge_of(remote), &printed)?
    {
        return Ok(Said::OfRemote(setting));
    }
    Ok(setting_of(FORGE, &printed)?.map_or(Said::Nothing, Said::OfAll))
}

/// What a key says, as far as it counts. `none` counts from everywhere. Which forge a host is says only the repository's own
/// configuration: a value of the user or the system would hold in every clone, and whoever is asked is given a token (DECISIONS
/// D67).
fn setting_of(key: &str, printed: &[u8]) -> Result<Option<Setting>, ConfigError> {
    let problem = format!("{key} is none of github, gitlab and none");
    let mut found = Ok(None);
    for (is_own, value) in values_of(key, printed) {
        found = match (value.and_then(Setting::parse), is_own) {
            (Some(Setting::None), _) => Ok(Some(Setting::None)),
            (Some(setting), true) => Ok(Some(setting)),
            // It does not count, so it takes nothing back either.
            (Some(_), false) => found,
            (None, _) => Err(ConfigError::unusable(key, &problem)),
        };
    }
    found
}

/// What `register.strict` says, as Git reads a boolean. It is asked for by itself, so a wrong value stops only the commands that
/// go by it, and never a drain or an import.
pub fn strict(host: &mut impl Host) -> Result<bool, ConfigError> {
    let args = ["config", "--get", "--type=bool", STRICT];
    let output = host
        .git(Repo::Code, &args, b"")
        .map_err(ConfigError::Host)?;
    match (output.status, output.stdout.trim_ascii_end()) {
        (0, b"true") => Ok(true),
        // 1 is for no such key.
        (0, b"false") | (1, _) => Ok(false),
        _ => {
            let problem = format!("{STRICT} is neither true nor false");
            Err(ConfigError::unusable(STRICT, problem))
        }
    }
}

/// The values of a key in what Git prints with `--show-scope`, and whether each is of the repository's own configuration. One
/// that is not there, or is no UTF-8, is none. Git has the later ones count: the system, the user, the repository, its worktree,
/// the command line.
fn values_of<'p>(key: &str, printed: &'p [u8]) -> impl Iterator<Item = (bool, Option<&'p str>)> {
    let mut parts = printed.split(|byte| *byte == 0);
    let entries = std::iter::from_fn(move || Some((parts.next()?, parts.next()?)));
    entries.filter_map(move |(scope, entry)| {
        let mut entry = entry.splitn(2, |byte| *byte == b'\n');
        if entry.next() != Some(key.as_bytes()) {
            return None;
        }
        let value = entry.next();
        let value = value.and_then(|value| std::str::from_utf8(value).ok());
        Some((matches!(scope, b"local" | b"worktree"), value))
    })
}

/// What the configuration says of the commits up to which the ledgers of remotes need no signature (REQ-LEDGER-006).
pub struct SignedFrom {
    printed: Vec<u8>,
}

impl SignedFrom {
    pub fn read(host: &mut impl Host) -> Result<SignedFrom, ConfigError> {
        let args = [
            "config",
            "--get-regexp",
            "--show-scope",
            "-z",
            r"^register\..+\.signedfrom$",
        ];
        let printed = printed(host, &args)?;
        Ok(SignedFrom { printed })
    }

    /// The commit that is named for a remote. Only the repository's own configuration counts: a value from elsewhere would hold
    /// in every clone, and leaves the check as strict as it is without one.
    pub fn of(&self, remote: &str) -> Result<Option<CommitId>, ConfigError> {
        let key = format!("register.{remote}.signedfrom");
        let own = values_of(&key, &self.printed).filter(|(is_own, _)| *is_own);
        let Some((_, value)) = own.last() else {
            return Ok(None);
        };
        let commit = value.and_then(CommitId::new);
        commit.map(Some).ok_or_else(|| not_in_ledger(remote))
    }
}

/// The key that says from where on the ledger of a remote has to be signed.
pub fn signed_from_of(remote: &str) -> String {
    format!("register.{remote}.signedFrom")
}

/// The error for a value of [`signed_from_of`] that names no commit of the ledger.
pub fn not_in_ledger(remote: &str) -> ConfigError {
    let key = signed_from_of(remote);
    let problem = format!(
        "{key} is not the whole ID of a commit in the ledger of {remote} as last seen here, so no signature was checked"
    );
    ConfigError::unusable(&key, problem)
}

/// What Git prints of the keys that match: each entry is the key, a line feed and the value, or the key alone, and a NUL.
pub fn entries(host: &mut impl Host, keys: &str) -> Result<Vec<u8>, ConfigError> {
    printed(host, &["config", "--get-regexp", "-z", keys])
}

/// What `git config` prints, which is nothing when no key matches.
fn printed(host: &mut impl Host, args: &[&str]) -> Result<Vec<u8>, ConfigError> {
    let output = host.git(Repo::Code, args, b"").map_err(ConfigError::Host)?;
    match output.status {
        // 1 is for no such key at all.
        0 | 1 => Ok(output.stdout),
        status => Err(ConfigError::Host(HostError::GitFailed {
            operation: "config",
            status,
        })),
    }
}

/// The configuration where there is no repository.
pub fn without_repository() -> Result<Config, ConfigError> {
    from_entries(b"", |_| None)
}

/// Reads what `git config -z` prints: each entry is the key, a line feed and the value, or the key alone, and a NUL.
fn from_entries(
    printed: &[u8],
    env: impl Fn(&str) -> Option<String>,
) -> Result<Config, ConfigError> {
    let mut max_bytes = DEFAULT_MAX_BYTES;
    let (mut literals, mut names, mut excluded) = (Vec::new(), Vec::new(), Vec::new());
    let mut core_worktree = None;
    let mut is_core_bare = false;
    for entry in printed.split(|byte| *byte == 0) {
        let mut parts = entry.splitn(2, |byte| *byte == b'\n');
        let key = parts.next().unwrap_or_default();
        let value = parts.next();
        let text = |key| {
            let value = value.ok_or(ConfigError::unusable(key, format!("{key} has no value")))?;
            let text = std::str::from_utf8(value);
            text.map(str::to_string)
                .map_err(|_| ConfigError::unusable(key, format!("a value of {key} is not UTF-8")))
        };
        match key {
            b"register.maxtranscriptbytes" => {
                let bytes = size(&text(MAX_BYTES)?);
                let bytes = bytes.filter(|bytes| (1..=LARGEST_MAX_BYTES).contains(bytes));
                let bytes = bytes.and_then(|bytes| usize::try_from(bytes).ok());
                max_bytes = bytes.ok_or(ConfigError::unusable(
                    MAX_BYTES,
                    format!(
                        "{MAX_BYTES} is not a number of bytes from 1 to {LARGEST_MAX_BYTES}, such as 134217728 or 128m"
                    ),
                ))?;
            }
            b"register.redact.literal" => literals.push(text(LITERAL)?),
            b"register.redact.env" => names.push(text(ENV)?),
            b"register.exclude" => excluded.push(text(EXCLUDE)?),
            b"core.worktree" => {
                let value = value.and_then(|value| std::str::from_utf8(value).ok());
                core_worktree = value.map(str::to_string);
            }
            b"core.bare" => is_core_bare = value.is_none_or(is_true),
            _ => {}
        }
    }

    if names.len() > MAX_ENV_NAMES {
        let problem = format!("{ENV} has more than {MAX_ENV_NAMES} values");
        return Err(ConfigError::unusable(ENV, problem));
    }
    if let Some(index) = names.iter().position(|name| !is_env_name(name)) {
        let problem = format!(
            "value {} of {ENV} is not the name of a variable; it takes names and not secrets",
            index + 1
        );
        return Err(ConfigError::unusable(ENV, problem));
    }
    // A variable that is not set hides nothing.
    let set = names
        .into_iter()
        .filter_map(|name| Some((env(&name)?, name)));
    let (values, names): (Vec<String>, Vec<String>) = set.unzip();
    let rules = Rules::new(&literals, &values, VERSION)
        .map_err(|error| ConfigError::unusable(LITERAL, error))?;
    let skipped = rules.custom().skipped_env().iter();
    Ok(Config {
        max_bytes,
        skipped_env: skipped
            .filter_map(|index| names.get(*index).cloned())
            .collect(),
        rules,
        exclude: Exclude::new(&excluded).map_err(|error| ConfigError::unusable(EXCLUDE, error))?,
        core_worktree,
        is_core_bare,
    })
}

/// A number as Git writes them: with `k`, `m` or `g` for the units of 1024.
fn size(text: &str) -> Option<u64> {
    let units = [('k', 1 << 10), ('m', 1 << 20), ('g', 1 << 30)];
    let unit = units.iter().find_map(|(letter, unit)| {
        let digits = text.strip_suffix([*letter, letter.to_ascii_uppercase()])?;
        Some((digits, *unit))
    });
    let (digits, unit) = unit.unwrap_or((text, 1));
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok()?.checked_mul(unit)
}

/// Whether Git takes a value for true.
pub fn is_true(value: &[u8]) -> bool {
    let is = |word: &str| value.eq_ignore_ascii_case(word.as_bytes());
    !["", "false", "no", "off", "0"].into_iter().any(is)
}

/// Whether the environment can have a variable of this name.
fn is_env_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('=')
}

#[cfg(test)]
mod tests {
    use register_core::record::Forge;
    use register_host::Output;
    use register_host::fake::{Call, FakeHost};

    use super::*;

    /// What is said of the remote `a.b` when Git prints this.
    fn said(status: i32, printed: &[u8]) -> Result<Said, ConfigError> {
        let args = [
            "config",
            "--get-regexp",
            "--show-scope",
            "-z",
            r"^register\.(.+\.)?forge$",
        ];
        let mut host = FakeHost::new();
        let (stdout, stderr) = (printed.to_vec(), Vec::new());
        let output = Output {
            status,
            stdout,
            stderr,
        };
        host.expect(Call::git(Repo::Code, &args, b""), Ok(output));
        let found = forge(&mut host, RemoteName::new("a.b").as_ref());
        assert!(host.unexpected().is_empty());
        found
    }

    // REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: which value counts, by where it is.
    #[test]
    fn the_forge_of_a_host_is_set_in_the_repository() {
        let github = Some(Setting::Forge(Forge::GitHub));
        let gitlab = Some(Setting::Forge(Forge::GitLab));
        let (none, nothing) = (Some(Setting::None), None);
        for (entries, expected) in [
            (&[][..], &nothing),
            (&[("local", "github")], &github),
            (&[("worktree", "github")], &github),
            (&[("local", "github"), ("worktree", "gitlab")], &gitlab),
            (&[("local", "github"), ("local", "none")], &none),
            (&[("system", "github")], &nothing),
            (&[("global", "gitlab")], &nothing),
            (&[("command", "gitlab")], &nothing),
            (&[("system", "none")], &none),
            (&[("global", "none")], &none),
            (&[("command", "none")], &none),
            // What comes later takes the place of what came before, unless it does not count.
            (&[("global", "none"), ("local", "github")], &github),
            (&[("system", "none"), ("global", "github")], &none),
            (&[("global", "none"), ("global", "github")], &none),
            (&[("system", "github"), ("global", "none")], &none),
            (
                &[
                    ("system", "none"),
                    ("global", "github"),
                    ("local", "gitlab"),
                ],
                &gitlab,
            ),
            (&[("global", "nonsense"), ("local", "github")], &github),
            (&[("global", "gitlab"), ("local", "github")], &github),
            (&[("local", "github"), ("command", "gitlab")], &github),
            (&[("local", "github"), ("command", "none")], &none),
        ] {
            for key in ["register.forge", "register.a.b.forge"] {
                let printed = entries.iter().map(|(scope, value)| {
                    let entry = format!("{scope}\0{key}\n{value}\0");
                    entry.into_bytes()
                });
                let printed = Vec::from_iter(printed).concat();
                let expected = match (*expected, key) {
                    (None, _) => Said::Nothing,
                    (Some(setting), "register.forge") => Said::OfAll(setting),
                    (Some(setting), _) => Said::OfRemote(setting),
                };
                assert_eq!(said(0, &printed), Ok(expected), "{key} {entries:?}");
            }
        }
        assert_eq!(said(1, b""), Ok(Said::Nothing));
    }

    // REQ-FORGE-005, REQ-NFR-006: one of three words, and no other value is shown.
    #[test]
    fn the_forge_is_one_of_three_words() {
        for printed in [
            &b"local\0register.forge\nhunter2\0"[..],
            b"global\0register.forge\nhunter2\0",
            b"local\0register.forge\0",
            b"local\0register.forge\n\0",
            b"local\0register.forge\n\xff\0",
            b"local\0register.forge\nnone\0local\0register.forge\nGitHub\0",
            b"system\0register.forge\nhunter2\0global\0register.forge\ngithub\0",
        ] {
            let problem = "register.forge is none of github, gitlab and none";
            let expected = Err(ConfigError::unusable(FORGE, problem));
            assert_eq!(said(0, printed), expected);
        }
        let status = 3;
        let failed = HostError::GitFailed {
            operation: "config",
            status,
        };
        assert_eq!(said(status, b""), Err(ConfigError::Host(failed)));
    }

    // REQ-FORGE-005, DECISIONS D100 point 4: the key of the remote comes before the other, wherever each stands. That of another
    // remote says nothing, nor does a value that does not count.
    #[test]
    fn the_key_of_the_remote_comes_first() {
        let (hub, lab) = (Setting::Forge(Forge::GitHub), Setting::Forge(Forge::GitLab));
        let cases: [(&[u8], Said); 6] = [
            (
                b"local\0register.a.b.forge\ngitlab\0local\0register.forge\ngithub\0",
                Said::OfRemote(lab),
            ),
            (
                b"global\0register.a.b.forge\nnone\0local\0register.forge\ngithub\0",
                Said::OfRemote(Setting::None),
            ),
            (
                b"global\0register.a.b.forge\ngitlab\0local\0register.forge\ngithub\0",
                Said::OfAll(hub),
            ),
            (
                b"local\0register.forge\nhunter2\0local\0register.a.b.forge\ngitlab\0",
                Said::OfRemote(lab),
            ),
            (
                b"local\0register.b.forge\nhunter2\0local\0register.A.b.forge\ngithub\0local\0register.a.forge\nnone\0",
                Said::Nothing,
            ),
            (b"local\0register.\xff.forge\ngithub\0", Said::Nothing),
        ];
        for (printed, expected) in cases {
            assert_eq!(said(0, printed), Ok(expected), "{expected:?}");
        }
        let key = "register.a.b.forge";
        let problem = "register.a.b.forge is none of github, gitlab and none";
        let printed = b"local\0register.a.b.forge\nhunter2\0local\0register.forge\ngithub\0";
        let expected = Err(ConfigError::unusable(key, problem));
        assert_eq!(said(0, printed), expected);
    }

    // REQ-LEDGER-006: the last value of the repository's own configuration counts, whatever it is, and no other one.
    #[test]
    fn from_where_on_a_ledger_is_signed_is_set_in_the_repository() {
        let (one, two) = ("1".repeat(40), "2".repeat(64));
        let id = |text: &str| Ok(CommitId::new(text));
        let unusable = || Err(not_in_ledger("a.b"));
        for (entries, expected) in [
            (&[][..], Ok(None)),
            (&[("local", one.as_str())], id(&one)),
            (&[("worktree", &two)], id(&two)),
            (&[("local", &one), ("worktree", &two)], id(&two)),
            (&[("local", "main"), ("local", &one)], id(&one)),
            (&[("local", &one), ("local", "main")], unusable()),
            (&[("local", "")], unusable()),
            (&[("system", &one)], Ok(None)),
            (&[("global", &one)], Ok(None)),
            (&[("command", &one)], Ok(None)),
            (&[("unknown", &one)], Ok(None)),
            (&[("global", "main")], Ok(None)),
            (
                &[("global", &two), ("local", &one), ("command", "main")],
                id(&one),
            ),
        ] {
            let printed = entries.iter().map(|(scope, value)| {
                format!("{scope}\0register.a.b.signedfrom\n{value}\0").into_bytes()
            });
            let printed = Vec::from_iter(printed).concat();
            assert_eq!(SignedFrom { printed }.of("a.b"), expected, "{entries:?}");
        }
        for (printed, expected) in [
            (&b"local\0register.a.b.signedfrom\0"[..], unusable()),
            (b"local\0register.a.b.signedfrom\n\xff\0", unusable()),
            (b"local\0register.b.signedfrom\nmain\0", Ok(None)),
            (b"local\0register.A.b.signedfrom\nmain\0", Ok(None)),
        ] {
            let printed = printed.to_vec();
            assert_eq!(SignedFrom { printed }.of("a.b"), expected);
        }
    }

    fn config(entries: &[&[u8]]) -> Result<Config, ConfigError> {
        let env = |name: &str| {
            let set = [("GOOD", "long enough"), ("SHORT", "abc"), ("ALSO", "1234")];
            let value = set.iter().find(|(key, _)| *key == name)?.1;
            Some(value.to_string())
        };
        from_entries(&[entries, &[b""]].concat().join(&0), env)
    }

    // REQ-STORE-005: the sizes that Git understands, within what can be read back.
    #[test]
    fn the_size_limit_is_a_number_of_git() {
        let limit = |value: &str| {
            let entry = [b"register.maxtranscriptbytes\n", value.as_bytes()].concat();
            config(&[&entry]).map(|config| config.max_bytes)
        };
        assert_eq!(config(&[]).unwrap().max_bytes, 134_217_728);
        let sizes = [("1", 1), ("700", 700), ("2k", 2048), ("3M", 3 << 20)];
        for (text, bytes) in sizes {
            assert_eq!(limit(text), Ok(bytes));
        }
        assert_eq!(limit("255m"), Ok(255 << 20));
        for text in [
            "",
            "0",
            "k",
            "-1",
            "+1",
            "1.5m",
            "1 k",
            "abcd",
            "256m",
            "267386881",
            "1g",
            "99999999999999999999",
            "18014398509481985k",
        ] {
            let Err(ConfigError::Unusable { key, problem }) = limit(text) else {
                panic!("{text}");
            };
            assert_eq!(key, "register.maxTranscriptBytes");
            assert!(problem.starts_with(&key));
            assert!(!problem.contains("abcd"));
        }
        // The last one counts, as Git has it.
        let two: [&[u8]; 2] = [
            b"register.maxtranscriptbytes\n5",
            b"register.maxtranscriptbytes\n6",
        ];
        assert_eq!(config(&two).unwrap().max_bytes, 6);
    }

    // REQ-REDACT-003: values that cannot be used are refused, with the key and without the value.
    #[test]
    fn a_secret_that_cannot_be_used_is_refused_by_its_key() {
        let long = [b"register.redact.literal\n".to_vec(), vec![b'x'; 1025]].concat();
        let many = [&b"register.redact.env\nA"[..]; 257];
        let cases: [(&[&[u8]], &str); 9] = [
            (&[b"register.redact.literal\nxyz"], LITERAL),
            (&[b"register.redact.literal\nREDACTED"], LITERAL),
            (&[b"register.redact.literal\nxyz\xff1234"], LITERAL),
            (&[b"register.redact.literal"], LITERAL),
            (&[&long], LITERAL),
            (
                &[b"register.redact.env\nA", b"register.redact.env\nxyz=1"],
                ENV,
            ),
            (&[b"register.redact.env\n"], ENV),
            (&many, ENV),
            (&[b"register.exclude\n:!xyz"], EXCLUDE),
        ];
        for (entries, expected) in cases {
            let Err(ConfigError::Unusable { key, problem }) = config(entries) else {
                panic!("{entries:?}");
            };
            assert_eq!(key, expected);
            assert!(problem.contains(&key), "{problem}");
            for value in ["xyz", "REDACTED ", "xxx"] {
                assert!(!problem.contains(value), "{problem}");
            }
        }
        assert!(config(&many[..256]).is_ok());
    }

    // REQ-REDACT-003: the values come from the environment. One that cannot be searched for is named.
    #[test]
    fn variables_give_their_values() {
        let names: [&[u8]; 4] = [
            b"register.redact.env\nNOT_SET",
            b"register.redact.env\nSHORT",
            b"register.redact.env\nGOOD",
            b"register.redact.env\nALSO",
        ];
        let config_of = config(&names).unwrap();
        assert_eq!(config_of.skipped_env, ["SHORT"]);
        let found = register_core::detect::scan("a long enough 1234 abc", config_of.rules.custom());
        assert_eq!(found.len(), 2);
        // Only a variable that is set makes the rules those of the user.
        assert!(config(&names[..1]).unwrap().rules.digest().is_some());
        assert!(config(&names[..2]).unwrap().rules.digest().is_none());
    }

    #[test]
    fn the_main_worktree_is_found_as_git_has_it() {
        let bare = |entry: &[u8]| config(&[entry]).unwrap().is_core_bare;
        for (entry, expected) in [
            (&b"core.bare\ntrue"[..], true),
            (b"core.bare", true),
            (b"core.bare\nYes", true),
            (b"core.bare\nFALSE", false),
            (b"core.bare\noff", false),
            (b"core.bare\n0", false),
            (b"core.bare\n", false),
            (b"", false),
        ] {
            assert_eq!(bare(entry), expected);
        }
        let worktree = config(&[b"core.worktree\n../a\nb"]).unwrap().core_worktree;
        assert_eq!(worktree.as_deref(), Some("../a\nb"));
    }
}
