//! Finding out the facts for the checks. The lock is the only thing that is touched, and only when its file is there.

use register_host::{
    EntryKind, GitVersion, Host, HostError, Layout, Limits, Locked, ObjectFormat, Repo, Store,
    StoreError,
};

use super::checks::{self, BinaryFact, Check, Leftovers, NAMES, Outcome, StoreFact};
use crate::VERSION;
use crate::machine::Machine;
use crate::place::{StoreState, list, store_state};

/// Everything that is looked at.
pub struct Facts {
    git: Result<GitVersion, HostError>,
    repository: Result<Layout, HostError>,
    /// None without a repository.
    inside: Option<Inside>,
}

/// What is looked at in a repository.
struct Inside {
    store: Result<StoreFact, HostError>,
    permissions: Result<Option<u32>, HostError>,
    lock: Result<Option<Locked>, HostError>,
    binary: BinaryFact,
    /// None without a store that can be read.
    content: Option<Content>,
}

/// What is looked at in a store.
struct Content {
    leftovers: Result<Leftovers, HostError>,
    loose: Result<usize, HostError>,
    ledger: Result<bool, StoreError>,
}

pub fn gather(machine: &mut impl Machine) -> Facts {
    let git = git_version(machine);
    let repository = machine.discover();
    let inside = repository
        .as_ref()
        .ok()
        .map(|layout| inside(machine, layout));
    Facts {
        git,
        repository,
        inside,
    }
}

impl Facts {
    /// The outcome of every check, in the order of their names.
    pub fn checks(&self, program: &str) -> Vec<Check> {
        let skip = |why: &str| Outcome::Skip(why.to_string());
        let git = checks::git(&self.git);
        // Without a Git that works, nothing was learned about the repository.
        let repository = match git {
            Outcome::Fail { .. } => skip("needs git"),
            _ => checks::repository(&self.repository),
        };
        let mut outcomes = vec![git, repository];
        if let (Ok(layout), Some(inside)) = (&self.repository, &self.inside) {
            outcomes.push(checks::store(&inside.store, layout, program));
            outcomes.push(checks::permissions(&inside.permissions, layout));
            outcomes.push(checks::lock(&inside.lock));
            match &inside.content {
                Some(content) => outcomes.extend([
                    checks::leftovers(&content.leftovers, program),
                    checks::objects(&content.loose, program),
                    checks::ledger(&content.ledger, program),
                ]),
                None => outcomes.extend([(); 3].map(|()| skip("needs a register"))),
            }
            outcomes.push(checks::binary(&inside.binary));
        }
        outcomes.resize(NAMES.len(), skip("needs a repository"));
        let check = |(name, outcome)| Check { name, outcome };
        NAMES.into_iter().zip(outcomes).map(check).collect()
    }
}

fn git_version(host: &mut impl Host) -> Result<GitVersion, HostError> {
    let output = host.run("git", &["version"], b"")?;
    GitVersion::parse(&output.stdout).ok_or(HostError::GitVersionUnknown)
}

fn inside(host: &mut impl Host, layout: &Layout) -> Inside {
    let register = layout.register();
    let permissions = there(host.metadata(&register)).map(|found| found.map(|found| found.mode));
    let lock = lock(host, &format!("{register}/lock"));
    let mut store = store(host, layout);
    let is_readable = matches!(store, Ok(StoreFact::Repository { .. }));
    let content = is_readable.then(|| Content {
        leftovers: leftovers(host, layout),
        loose: loose(host, layout),
        ledger: ledger(host, layout),
    });
    if let (
        Ok(StoreFact::Repository {
            has_newer_format, ..
        }),
        Some(content),
    ) = (&mut store, &content)
    {
        *has_newer_format = content.ledger.as_ref().is_err_and(checks::is_newer);
    }
    Inside {
        store,
        permissions,
        lock,
        binary: binary(host),
        content,
    }
}

/// None for what is not there.
fn there<T>(answer: Result<T, HostError>) -> Result<Option<T>, HostError> {
    match answer {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.is_not_found() => Ok(None),
        Err(error) => Err(error),
    }
}

/// Tries the lock and lets go of it at once, unless it was never used. The file is not created.
fn lock(host: &mut impl Host, path: &str) -> Result<Option<Locked>, HostError> {
    if there(host.metadata(path))?.is_none() {
        return Ok(None);
    }
    let locked = host.try_lock(path)?;
    if locked == Locked::Held {
        host.unlock(path)?;
    }
    Ok(Some(locked))
}

fn store(host: &mut impl Host, layout: &Layout) -> Result<StoreFact, HostError> {
    match store_state(host, layout)? {
        StoreState::Absent => return Ok(StoreFact::Absent),
        StoreState::Broken => return Ok(StoreFact::NotARepository),
        StoreState::Present => {}
    }
    let args = ["rev-parse", "--is-bare-repository", "--show-object-format"];
    let output = host.git(Repo::Store, &args, b"")?;
    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = text.lines().collect();
    Ok(match (output.status, lines.as_slice()) {
        (0, [is_bare, object_format]) => StoreFact::Repository {
            is_bare: *is_bare == "true",
            object_format: object_format.to_string(),
            has_newer_format: false,
        },
        _ => StoreFact::NotARepository,
    })
}

fn leftovers(host: &mut impl Host, layout: &Layout) -> Result<Leftovers, HostError> {
    let args = ["for-each-ref", "--format=%(refname)", "refs/register/tmp/"];
    let output = host.git(Repo::Store, &args, b"")?;
    if output.status != 0 {
        return Err(HostError::GitFailed {
            operation: "for-each-ref",
            status: output.status,
        });
    }
    let store = layout.store();
    Ok(Leftovers {
        // Git ends each name with a line break.
        refs: output.stdout.iter().filter(|byte| **byte == b'\n').count(),
        crash_reports: files(host, &store, |name| name.starts_with("fast_import_crash_"))?,
        // An unfinished single object always comes with an unfinished pack.
        files: files(host, &format!("{store}/objects/pack"), |name| {
            name.starts_with("tmp_") || name.ends_with(".keep")
        })?,
    })
}

fn loose(host: &mut impl Host, layout: &Layout) -> Result<usize, HostError> {
    let format: ObjectFormat = layout.object_format;
    let one = format!("{}/objects/17", layout.store());
    files(host, &one, |name| checks::is_loose_object(name, format))
}

/// How many files in a directory have a name that counts.
fn files(
    host: &mut impl Host,
    path: &str,
    counts: impl Fn(&str) -> bool,
) -> Result<usize, HostError> {
    let entries = list(host, path)?
        .into_iter()
        .flat_map(|listing| listing.entries);
    let files = entries.filter(|entry| entry.kind == EntryKind::File && counts(&entry.name));
    Ok(files.count())
}

/// Reads the top of the ledger. True when there is one.
fn ledger<H: Host>(host: &mut H, layout: &Layout) -> Result<bool, StoreError> {
    let mut store = Store::new(host, layout, Limits::default());
    let Some(head) = store.ledger_head()? else {
        return Ok(false);
    };
    store.read_ledger_part(&head, &[], &[]).map(|_| true)
}

/// Asks what Git would run for `git register`. Its version is all that tells one program from another.
fn binary(host: &mut impl Host) -> BinaryFact {
    match host.run("git-register", &["--version"], b"") {
        Ok(output) if output.status == 0 && output.stdout == version_line().as_bytes() => {
            BinaryFact::This
        }
        Err(HostError::ProgramNotFound { .. }) => BinaryFact::NotFound,
        Ok(_) | Err(_) => BinaryFact::Other,
    }
}

fn version_line() -> String {
    format!("gitregister {VERSION}\n")
}
