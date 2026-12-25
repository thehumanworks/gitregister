//! What the configuration says about a remote: its URLs, the hooks to turn off, and why nothing is sent to it or asked of
//! it. All of it comes from one read of the configuration.

use std::fmt;

use super::HookName;
use crate::event::RemoteName;

/// The arguments of the one read. Git prints `<key><line break><value><U+0000>` for each entry, in the order in which they
/// count, and `<key><U+0000>` for one without a value.
pub const READ_SETTINGS: [&str; 4] = ["config", "--get-regexp", "-z", r"^(hook|remote|url)\."];

/// The directory of the refs of the register on a remote.
const REGISTER: &[u8] = b"refs/register/";

/// The transports that hand the variables for the object directories to a program of the user. That program then takes the
/// objects of the store for its own, and a push reports success without sending them.
const PROGRAMS: [&str; 2] = ["ext", "fd"];

/// What is wrong with a remote or with the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    /// A hook has a name with which it cannot be turned off.
    HookName,
    /// The remote has no URL in the configuration.
    NoUrl,
    /// Another remote has the same name but for the case of its letters. Where a file system does not tell the two apart,
    /// they would have one consent.
    SameLetters,
    /// A URL is empty, or it is not UTF-8.
    UnclearUrl,
    /// A URL uses the transport `ext::` or `fd::`.
    Program,
    /// The remote is a mirror. A push with it deletes the refs that are not here.
    Mirror,
    /// A refspec for fetching maps a name of the register. After a push Git would write the ref that it asks for.
    Mapping,
}

/// Why nothing is done with a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    setting: String,
    unfit: Unfit,
}

impl Refusal {
    pub(super) fn new(setting: String, unfit: Unfit) -> Refusal {
        Refusal { setting, unfit }
    }

    /// The setting that is in the way.
    pub fn setting(&self) -> &str {
        &self.setting
    }

    /// What is wrong with it.
    pub fn unfit(&self) -> Unfit {
        self.unfit
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The name of a hook can have any character in it.
        write!(f, "`{}` ", self.setting.escape_debug())?;
        f.write_str(match self.unfit {
            Unfit::HookName => {
                "is a hook that cannot be turned off for one command, because its name has a `=` or is not UTF-8. Give the hook another name"
            }
            Unfit::NoUrl => "is not set, so there is no such remote. Add it with `git remote add`",
            Unfit::SameLetters => {
                "is another remote whose name differs from this one only in the case of its letters, and what is agreed for one of them could count for the other. Give one of them another name with `git remote rename`"
            }
            Unfit::UnclearUrl => {
                "is empty in one place or is not UTF-8, so it is not clear where the remote is. Remove that entry"
            }
            Unfit::Program => {
                "uses the transport `ext::` or `fd::`, with which records do not arrive although Git says so. Use another URL"
            }
            Unfit::Mirror => {
                "makes the remote a mirror, and a push to a mirror deletes what is not here. Remove the setting, or use another remote"
            }
            Unfit::Mapping => {
                "maps names under refs/register/, so a push would write a ref into this repository that breaks `git gc`. Remove that refspec, or narrow it to branches"
            }
        })
    }
}

impl std::error::Error for Refusal {}

/// The settings about hooks, remotes and URLs, in the order in which they count. It has no `Debug`, because a URL can hold
/// a password.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Settings<'a>(Vec<Setting<'a>>);

#[derive(Clone, PartialEq, Eq)]
struct Setting<'a> {
    /// The first part of the key.
    section: &'a [u8],
    /// The part between the first dot and the last. It can have dots.
    of: &'a [u8],
    /// The last part, in small letters.
    name: &'a [u8],
    /// None when the configuration has no `=` after the key.
    value: Option<&'a [u8]>,
}

/// Where a remote is, and whether it may be pushed to. It has no `Debug`, because a URL can hold a password.
#[derive(Clone, PartialEq, Eq)]
pub struct Remote {
    configured: Vec<String>,
    fetch: Vec<String>,
    push: Vec<String>,
    push_key: &'static str,
    refused_push: Option<Refusal>,
}

impl Remote {
    /// Every URL of it, as it is configured and after every rewrite. What Git says can have any of them.
    pub fn all_urls(&self) -> Vec<String> {
        [&self.configured[..], &self.fetch, &self.push].concat()
    }

    /// The URLs for fetching, after every rewrite. Git looks at the first one and fetches from it.
    pub fn fetch_urls(&self) -> &[String] {
        &self.fetch
    }

    /// The URLs that a push goes to, all of them, after every rewrite.
    pub fn push_urls(&self) -> &[String] {
        &self.push
    }

    /// The last part of the key that [`Remote::push_urls`] are from: `pushurl`, or `url` when that is not set.
    pub fn push_key(&self) -> &'static str {
        self.push_key
    }

    /// Whether anything may be sent there. To look and to fetch does no harm all the same.
    pub fn check_push(&self) -> Result<(), Refusal> {
        self.refused_push.clone().map_or(Ok(()), Err)
    }
}

impl<'a> Settings<'a> {
    /// Reads what [`READ_SETTINGS`] prints.
    pub fn read(output: &'a [u8]) -> Settings<'a> {
        let entries = output.split_inclusive(|byte| *byte == 0);
        let entries = entries.filter_map(|entry| {
            let entry = entry.strip_suffix(b"\0")?;
            let mut parts = entry.splitn(2, |byte| *byte == b'\n');
            let (key, value) = (parts.next()?, parts.next());
            let mut parts = key.splitn(2, |byte| *byte == b'.');
            let (section, rest) = (parts.next()?, parts.next()?);
            let mut parts = rest.rsplitn(2, |byte| *byte == b'.');
            // A key of two parts is about no remote and no hook.
            let (name, of) = (parts.next()?, parts.next()?);
            Some(Setting {
                section,
                of,
                name,
                value,
            })
        });
        Settings(entries.collect())
    }

    /// The hooks that the configuration defines, each once.
    pub fn hooks(&self) -> Result<Vec<HookName>, Refusal> {
        let hooks = self.0.iter().filter(|setting| setting.section == b"hook");
        let mut names: Vec<HookName> = hooks
            .map(|setting| HookName::new(setting.of))
            .collect::<Result<_, _>>()?;
        names.sort();
        names.dedup();
        Ok(names)
    }

    /// What a remote stands for. The error is why nothing at all is done with it.
    pub fn remote(&self, remote: &RemoteName) -> Result<Remote, Refusal> {
        let key = |name: &str| format!("remote.{}.{name}", remote.as_str());
        let values = |name| self.values(b"remote", remote.as_str().as_bytes(), name);
        let refuse = |name, unfit| Refusal::new(key(name), unfit);

        // A helper that is named here speaks for every URL.
        let is_program = |name: &[u8]| {
            let mut programs = PROGRAMS.iter();
            programs.any(|program| program.as_bytes().eq_ignore_ascii_case(name))
        };
        if values("vcs").any(|vcs| vcs.is_some_and(is_program)) {
            return Err(refuse("vcs", Unfit::Program));
        }

        let read = |name| {
            // What an empty URL means depends on the version of Git: another URL, or that those before it do not count.
            let urls = values(name).map(|url| url.filter(|url| !url.is_empty()));
            let urls: Option<Vec<&[u8]>> = urls.collect();
            urls.ok_or(refuse(name, Unfit::UnclearUrl))
        };
        let (urls, push_urls) = (read("url")?, read("pushurl")?);
        if urls.is_empty() {
            return Err(refuse("url", Unfit::NoUrl));
        }
        if let Some(other) = self.with_the_letters_of(remote) {
            return Err(Refusal::new(format!("remote.{other}"), Unfit::SameLetters));
        }
        let finish = |name, urls: Vec<Vec<u8>>| {
            if urls.iter().any(|url| scheme(url).is_some_and(is_program)) {
                return Err(refuse(name, Unfit::Program));
            }
            let urls: Result<Vec<String>, _> = urls.into_iter().map(String::from_utf8).collect();
            urls.map_err(|_| refuse(name, Unfit::UnclearUrl))
        };

        // As Git has it: `insteadOf` counts for every URL, and `pushInsteadOf` only where there is no `pushurl`. If it
        // fits for some of the URLs then, a push goes to these and to no other.
        let (rewrites, for_push) = (self.rewrites("insteadof"), self.rewrites("pushinsteadof"));
        let rewrite = |url: &[u8]| rewritten(url, &rewrites).unwrap_or_else(|| url.to_vec());
        let fetch: Vec<Vec<u8>> = urls.iter().map(|url| rewrite(url)).collect();
        let (name, push) = if push_urls.is_empty() {
            let fitting = urls.iter().filter_map(|url| rewritten(url, &for_push));
            let fitting: Vec<Vec<u8>> = fitting.collect();
            let is_none = fitting.is_empty();
            ("url", if is_none { fetch.clone() } else { fitting })
        } else {
            let urls = push_urls.iter().map(|url| rewrite(url));
            ("pushurl", urls.collect())
        };

        let is_mirror = values("mirror").last().is_some_and(is_true);
        let maps = |refspec: Option<&[u8]>| refspec.is_some_and(maps_register);
        let refused_push = if is_mirror {
            Some(refuse("mirror", Unfit::Mirror))
        } else if values("fetch").any(maps) {
            Some(refuse("fetch", Unfit::Mapping))
        } else {
            None
        };
        let configured = urls.iter().chain(&push_urls);
        let configured = configured.map(|url| String::from_utf8_lossy(url).into_owned());
        Ok(Remote {
            configured: configured.collect(),
            fetch: finish("url", fetch)?,
            push: finish(name, push)?,
            push_key: name,
            refused_push,
        })
    }

    /// Another remote whose name differs from this one only in the case of its letters. A name has no letters but those of
    /// ASCII.
    fn with_the_letters_of(&self, remote: &RemoteName) -> Option<&'a str> {
        let remotes = self.0.iter().filter(|other| other.section == b"remote");
        let mut names = remotes.filter_map(|other| std::str::from_utf8(other.of).ok());
        let this = remote.as_str();
        names.find(|name| *name != this && name.eq_ignore_ascii_case(this))
    }

    fn values(
        &self,
        section: &'static [u8],
        of: &[u8],
        name: &str,
    ) -> impl Iterator<Item = Option<&'a [u8]>> {
        let entries = self.0.iter().filter(move |setting| {
            setting.section == section && setting.of == of && setting.name == name.as_bytes()
        });
        entries.map(|setting| setting.value)
    }

    /// Each base with the starts of URLs that it takes the place of. The bases are in the order of their first entry.
    fn rewrites(&self, name: &str) -> Vec<(&'a [u8], Vec<&'a [u8]>)> {
        let mut rewrites: Vec<(&[u8], Vec<&[u8]>)> = Vec::new();
        for setting in &self.0 {
            let is_one = setting.section == b"url" && setting.name == name.as_bytes();
            let Some(start) = setting.value.filter(|_| is_one) else {
                continue;
            };
            match rewrites.iter_mut().find(|(base, _)| *base == setting.of) {
                Some((_, starts)) => starts.push(start),
                None => rewrites.push((setting.of, vec![start])),
            }
        }
        rewrites
    }
}

/// The URL with its start replaced by the base that has the longest start of it, or of equally long ones the first.
fn rewritten(url: &[u8], rewrites: &[(&[u8], Vec<&[u8]>)]) -> Option<Vec<u8>> {
    let mut best: Option<(&[u8], &[u8])> = None;
    for (base, starts) in rewrites {
        for start in starts {
            let is_better = best.is_none_or(|(_, longest)| start.len() > longest.len());
            if url.starts_with(start) && is_better {
                best = Some((base, start));
            }
        }
    }
    let (base, start) = best?;
    Some([base, url.strip_prefix(start)?].concat())
}

/// The transport that a URL names, as in `<transport>::<address>` or `<transport>://<address>`.
fn scheme(url: &[u8]) -> Option<&[u8]> {
    let is_of_scheme = |byte: &u8| byte.is_ascii_alphanumeric() || b"+-.".contains(byte);
    let end = url.iter().position(|byte| !is_of_scheme(byte))?;
    let (scheme, rest) = url.split_at_checked(end)?;
    (rest.starts_with(b"::") || rest.starts_with(b"://")).then_some(scheme)
}

/// Whether a value of a switch says yes. What Git could not read as an answer counts as yes too.
fn is_true(value: Option<&[u8]>) -> bool {
    let no = ["", "false", "no", "off", "0"];
    value.is_none_or(|value| {
        !no.iter()
            .any(|no| value.eq_ignore_ascii_case(no.as_bytes()))
    })
}

/// Whether a refspec for fetching gives a place here to some name under `refs/register/`. One that leaves names out
/// (`^…`) gives none, and it does not keep Git from writing what another one asks for.
fn maps_register(refspec: &[u8]) -> bool {
    let refspec = refspec.strip_prefix(b"+").unwrap_or(refspec);
    let mut parts = refspec.splitn(2, |byte| *byte == b':');
    let (Some(from), Some(_)) = (parts.next(), parts.next()) else {
        return false;
    };
    let mut parts = from.splitn(2, |byte| *byte == b'*');
    match (parts.next(), parts.next()) {
        // Whatever follows the `*`, some name of the register ends like that.
        (Some(start), Some(_)) => start.starts_with(REGISTER) || REGISTER.starts_with(start),
        _ => from.starts_with(REGISTER),
    }
}
