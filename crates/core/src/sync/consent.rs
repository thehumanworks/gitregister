//! What the user agreed to for a remote, in the state file `remotes/<remote>/consent`, and whether it still stands
//! (REQ-SYNC-001).

use std::collections::BTreeSet;
use std::fmt;

use register_kernel::canonical::Value;

use super::Level;
use super::file::{self, FileError, Parsed, field, text};
use crate::event::RemoteName;
use crate::ids::Time;

/// The type of the state file.
const TYPE: &str = "consent";

/// The most bytes in a URL.
const MAX_URL_BYTES: usize = 4096;

/// What the user agreed to: a level, for the URLs that the name of the remote stood for.
///
/// A URL can hold a password. So this has no `Debug` that prints one, and only [`Consent::shown`] is for people:
/// [`Consent::encode`] is the content of the file and nothing else.
#[derive(Clone, PartialEq, Eq)]
pub struct Consent {
    at: Time,
    level: Level,
    fetch: BTreeSet<String>,
    push: BTreeSet<String>,
    commits: Option<RemoteName>,
    bytes: Vec<u8>,
}

/// The URLs of a consent as a person may see them, sorted as the consent has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub fetch: Vec<String>,
    pub push: Vec<String>,
}

/// What the configuration says now. It has no `Debug`, because a URL can hold a password.
#[derive(Clone, Copy)]
pub struct Resolved<'a> {
    /// Every URL that Git would fetch from, in any order.
    pub fetch: &'a [String],
    /// Every URL that Git would push to, in any order.
    pub push: &'a [String],
    /// The value of `register.<remote>.commits`, when it is set.
    pub commits: Option<&'a RemoteName>,
}

/// Whether anything may be sent to a remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Sharing was never enabled, or is switched off. Nothing is sent.
    Never,
    /// Something is not as the user agreed to it. Nothing is sent until `share` is run again.
    Changed(Changed),
    /// What this level allows may be sent.
    Good(Level),
}

/// What is not as the user agreed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changed {
    /// The URLs that the name of the remote stands for.
    Urls,
    /// The level, which is greater now.
    Level,
    /// The remote whose commits count as published.
    Commits,
}

/// Whether what the user agreed to still holds, given the level in the configuration and what the remote stands for now.
/// A file that is damaged or of a newer version is no consent.
pub fn standing(stored: Option<&Consent>, level: Level, now: Resolved<'_>) -> Standing {
    let Some(stored) = stored.filter(|_| level != Level::None) else {
        return Standing::Never;
    };
    // Neither the order nor a repeat changes where something goes.
    let is_same = |agreed: &BTreeSet<String>, now: &[String]| {
        agreed.iter().eq(now.iter().collect::<BTreeSet<_>>())
    };
    if !is_same(&stored.fetch, now.fetch) || !is_same(&stored.push, now.push) {
        Standing::Changed(Changed::Urls)
    } else if level > stored.level {
        Standing::Changed(Changed::Level)
    } else if stored.commits.as_ref() != now.commits {
        Standing::Changed(Changed::Commits)
    } else {
        Standing::Good(level)
    }
}

impl Consent {
    /// The consent to `level` for these URLs, given at `at`. It is an error when the level is `None`, when there is no
    /// URL to push to, and when a URL is empty, longer than 4,096 bytes or has a U+0000.
    pub fn new(at: Time, level: Level, now: Resolved<'_>) -> Result<Consent, FileError> {
        if level == Level::None {
            return Err(FileError::BadField("level"));
        }
        let fetch = urls(now.fetch).ok_or(FileError::BadField("fetch"))?;
        let push = urls(now.push).filter(|push| !push.is_empty());
        let push = push.ok_or(FileError::BadField("push"))?;
        let commits = now.commits.cloned();
        let array =
            |urls: &BTreeSet<String>| Value::Array(urls.iter().map(|url| text(url)).collect());
        let fields = [
            ("level", text(level.as_str())),
            ("fetch", array(&fetch)),
            ("push", array(&push)),
        ];
        let named = commits
            .as_ref()
            .map(|name| ("commits", text(name.as_str())));
        let bytes = file::write(TYPE, at, fields.into_iter().chain(named))?;
        Ok(Consent {
            at,
            level,
            fetch,
            push,
            commits,
            bytes,
        })
    }

    /// The consent in the bytes of a state file.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Consent>, FileError> {
        let Some(value) = file::read(bytes, TYPE)? else {
            return Ok(Parsed::Newer);
        };
        let all = |key| {
            field(&value, key, |urls| {
                let urls = urls.as_array()?.iter();
                urls.map(|url| url.as_str().map(str::to_string)).collect()
            })
        };
        let (fetch, push): (Vec<String>, Vec<String>) = (all("fetch")?, all("push")?);
        let commits = match value.get("commits") {
            Some(_) => Some(field(&value, "commits", |name| {
                RemoteName::new(name.as_str()?)
            })?),
            None => None,
        };
        let now = Resolved {
            fetch: &fetch,
            push: &push,
            commits: commits.as_ref(),
        };
        let level = field(&value, "level", |level| Level::parse(level.as_str()?).ok())?;
        let consent = Consent::new(file::at(&value)?, level, now)?;
        // A value has one encoding, so an unknown key and a list in another order show here.
        if consent.bytes != bytes {
            return Err(FileError::NotExact);
        }
        Ok(Parsed::Known(consent))
    }

    /// The bytes of the state file. They hold the URLs with every password.
    pub fn encode(&self) -> &[u8] {
        &self.bytes
    }

    /// When the user agreed.
    pub fn at(&self) -> Time {
        self.at
    }

    /// What the user agreed to, `Ledger` or `All`.
    pub fn level(&self) -> Level {
        self.level
    }

    /// The remote whose commits count as published, when one was named.
    pub fn commits(&self) -> Option<&RemoteName> {
        self.commits.as_ref()
    }

    /// The URLs for people: each without the part between `://` and `@`, and cut after the `?` or `#` of a query or a
    /// fragment.
    pub fn shown(&self) -> Shown {
        let all = |urls: &BTreeSet<String>| urls.iter().map(|url| for_people(url)).collect();
        Shown {
            fetch: all(&self.fetch),
            push: all(&self.push),
        }
    }
}

impl fmt::Debug for Consent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Consent")
            .field("at", &self.at)
            .field("level", &self.level)
            .field("commits", &self.commits)
            .finish_non_exhaustive()
    }
}

/// The URLs as a consent has them, or `None` when a file cannot hold one of them.
fn urls(urls: &[String]) -> Option<BTreeSet<String>> {
    let is_valid = |url: &String| (1..=MAX_URL_BYTES).contains(&url.len()) && !url.contains('\0');
    urls.iter()
        .all(is_valid)
        .then(|| urls.iter().cloned().collect())
}

/// `url` as a person may see it. The user and the password go: they are before the last `@` of the host part, which ends at
/// the first `/`, `?` or `#` after the scheme. A query or a fragment can hold a token, so only its first character stays.
/// A URL inside a URL is treated in the same way.
///
/// Without `://` it is a path, or `user@host:path`, which has no place for a password, and stays as it is.
fn for_people(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let query = rest
        .find(['?', '#'])
        .and_then(|at| rest.split_at_checked(at));
    let (address, cut) = match query {
        Some((address, query)) if query.starts_with('?') => (address, "?…"),
        Some((address, _)) => (address, "#…"),
        None => (rest, ""),
    };
    let parts = address.split("://").map(|part| {
        let (host, path) = match part.find('/').and_then(|at| part.split_at_checked(at)) {
            Some(parts) => parts,
            None => (part, ""),
        };
        let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
        ["://", host, path].concat()
    });
    let parts: String = parts.collect();
    [scheme, &parts, cut].concat()
}
