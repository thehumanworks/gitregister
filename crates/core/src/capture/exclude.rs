//! `register.exclude`: which sessions are not captured because of the files that they changed (REQ-PRIV-004).
//!
//! A pathspec is matched as Git does it without magic: a file or a directory by its path from the top of a worktree,
//! where `*` stands for any text, also with a `/` in it, and `?` for one byte. Magic (`:(icase)`, `:!`, `:/`), classes
//! (`[a-z]`) and escapes (`\*`) are refused, so that nobody relies on one that does nothing. Beyond Git, an absolute
//! pathspec also matches files outside the worktrees.

use std::fmt;

use super::paths::{below, components};

/// The pathspecs, validated.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Exclude(Vec<Spec>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Spec {
    is_absolute: bool,
    /// Without empty components and `.`. A `/` at the end means that only files below it match.
    pattern: String,
}

/// Why a pathspec is refused. It says which one and never shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExcludeError {
    Empty {
        index: usize,
    },
    /// It starts with `:`.
    Magic {
        index: usize,
    },
    /// It has `[`, `\`, or `..` as a component.
    Unsupported {
        index: usize,
    },
}

impl fmt::Display for ExcludeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (index, problem) = match self {
            ExcludeError::Empty { index } => (index, "is empty; use '.' for all files"),
            ExcludeError::Magic { index } => (
                index,
                "starts with ':', and pathspec magic is not supported; use a path, '*' and '?'",
            ),
            ExcludeError::Unsupported { index } => (
                index,
                "has '[', '\\' or '..', which are not supported; use a path, '*' and '?'",
            ),
        };
        let number = index.saturating_add(1);
        write!(f, "value {number} of register.exclude {problem}")
    }
}

impl std::error::Error for ExcludeError {}

impl Exclude {
    /// The pathspecs, if all of them can be used.
    pub fn new(specs: &[String]) -> Result<Exclude, ExcludeError> {
        let specs = specs.iter().enumerate();
        let specs: Result<_, _> = specs.map(|(index, spec)| Spec::new(spec, index)).collect();
        specs.map(Exclude)
    }

    /// True when nothing is excluded.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The places that the absolute pathspecs start at: all of one, or up to the first component with a `*` or a `?`.
    ///
    /// A directory above can have another name through a symbolic link, so the caller finds out where each place is and
    /// hands that to [`Exclude::with_real_roots`].
    pub fn roots(&self) -> Vec<String> {
        let absolute = self.0.iter().filter(|spec| spec.is_absolute);
        absolute.map(|spec| format!("/{}", spec.root().0)).collect()
    }

    /// These pathspecs, and the absolute ones once more with the real names of [`Exclude::roots`], given in that order.
    pub fn with_real_roots(&self, real: &[String]) -> Exclude {
        let mut specs = self.0.clone();
        let absolute = self.0.iter().filter(|spec| spec.is_absolute);
        for (spec, real) in absolute.zip(real) {
            let named: Vec<&str> = real.split('/').filter(|part| !part.is_empty()).collect();
            let mut pattern = named.join("/");
            let rest = spec.root().1;
            // Below the root of the filesystem there is no name in front of the rest.
            pattern.push_str(match pattern.is_empty() {
                true => rest.trim_start_matches('/'),
                false => rest,
            });
            specs.push(Spec {
                is_absolute: true,
                pattern,
            });
        }
        Exclude(specs)
    }

    /// Whether a file that a session changed is excluded by this name. A path that is not absolute starts at `directory`,
    /// or at the top of the worktree when that is not known.
    ///
    /// The names are compared as they are written. A file that was reached through a symbolic link has another one, so the
    /// caller also finds out where each of [`Exclude::places`] is and asks again with that.
    pub fn matches(&self, file: &str, directory: Option<&str>, worktrees: &[String]) -> bool {
        let absolute = absolute(file, directory);
        // Without a directory the names of the worktree and of the file are not known, so only the rest is compared.
        let from_top = format!("/{file}");
        let path = components(absolute.as_ref().unwrap_or(&from_top)).unwrap_or_default();
        let relative = match absolute {
            Some(_) => below(&path, worktrees),
            None => vec![path.clone()],
        };
        let relative: Vec<String> = relative.iter().map(|path| path.join("/")).collect();
        let whole = path.join("/");
        self.0.iter().any(|spec| match spec.is_absolute {
            true => absolute.is_some() && spec.matches(&whole),
            false => relative.iter().any(|path| spec.matches(path)),
        })
    }

    /// The absolute paths at which a file that a session changed can be, as they are written: one, or one in each
    /// worktree when it is not known where a relative path starts.
    pub fn places(file: &str, directory: Option<&str>, worktrees: &[String]) -> Vec<String> {
        match absolute(file, directory) {
            Some(path) => vec![path],
            None => worktrees
                .iter()
                .map(|top| format!("{top}/{file}"))
                .collect(),
        }
    }
}

/// The absolute path that is written, or none when it starts at a directory that is not known.
fn absolute(file: &str, directory: Option<&str>) -> Option<String> {
    if file.starts_with('/') {
        return Some(file.to_string());
    }
    let directory = directory.filter(|directory| directory.starts_with('/'))?;
    Some(format!("{directory}/{file}"))
}

impl Spec {
    fn new(spec: &str, index: usize) -> Result<Spec, ExcludeError> {
        if spec.is_empty() {
            return Err(ExcludeError::Empty { index });
        }
        if spec.starts_with(':') {
            return Err(ExcludeError::Magic { index });
        }
        let parts = || spec.split('/');
        if spec.contains(['[', '\\']) || parts().any(|part| part == "..") {
            return Err(ExcludeError::Unsupported { index });
        }
        let named: Vec<&str> = parts().filter(|part| !matches!(*part, "" | ".")).collect();
        let mut pattern = named.join("/");
        if !pattern.is_empty() && matches!(parts().next_back(), Some("" | ".")) {
            pattern.push('/');
        }
        Ok(Spec {
            is_absolute: spec.starts_with('/'),
            pattern,
        })
    }

    /// The pattern up to the last `/` before the first `*` or `?`, or up to a `/` at its end, and the rest from there.
    fn root(&self) -> (&str, &str) {
        let pattern = self.pattern.as_str();
        let end = match pattern.find(['*', '?']) {
            Some(wild) => pattern
                .get(..wild)
                .and_then(|before| before.rfind('/'))
                .unwrap_or(0),
            None => pattern.trim_end_matches('/').len(),
        };
        pattern.split_at_checked(end).unwrap_or((pattern, ""))
    }

    /// `path` has no `/` at its start.
    fn matches(&self, path: &str) -> bool {
        let below = path.strip_prefix(&self.pattern);
        let is_literal = below.is_some_and(|below| {
            self.pattern.is_empty()
                || self.pattern.ends_with('/')
                || below.is_empty()
                || below.starts_with('/')
        });
        is_literal || is_glob_match(self.pattern.as_bytes(), path.as_bytes())
    }
}

/// Whether `pattern`, in which `*` stands for any bytes and `?` for one, is the whole of `text`.
fn is_glob_match(pattern: &[u8], text: &[u8]) -> bool {
    let (mut pattern, mut text) = (pattern, text);
    // Behind the last `*`, and where its text ends so far. Only that one ever has to take more.
    let mut last_star: Option<(&[u8], &[u8])> = None;
    loop {
        match (pattern, text) {
            ([b'*', rest @ ..], _) => {
                last_star = Some((rest, text));
                pattern = rest;
            }
            ([], []) => return true,
            ([one, rest @ ..], [byte, after @ ..]) if *one == b'?' || one == byte => {
                (pattern, text) = (rest, after);
            }
            _ => {
                let Some((behind, [_, longer @ ..])) = last_star else {
                    return false;
                };
                last_star = Some((behind, longer));
                (pattern, text) = (behind, longer);
            }
        }
    }
}
