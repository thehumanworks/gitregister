//! Finding out the facts for the checks. Nothing is created or written.

use register_core::sync::sign::{Required, SETTINGS, Settings};
use register_host::{
    EntryKind, GitVersion, Host, HostError, InTheWay, Layout, Leftovers, Limits, Locked,
    ObjectFormat, Repo, Store, StoreError,
};

use super::checks::{self, BinaryFact, Check, GROK_BUILD, NAMES, Outcome, SIGNING, StoreFact};
use super::hooks::Hooks;
use crate::VERSION;
use crate::config::entries;
use crate::machine::Machine;
use crate::place::{StoreState, list, store_state, there};
use crate::sync::settings::last_with_place;

/// Everything that is looked at.
pub struct Facts {
    git: Result<GitVersion, HostError>,
    repository: Result<Layout, HostError>,
    /// None without a repository.
    inside: Option<Inside>,
}

/// What is looked at in a repository.
struct Inside {
    /// The first of the register's own names that is a symbolic link. Then nothing else in the register was looked at.
    link: Option<String>,
    store: Result<StoreFact, HostError>,
    permissions: Result<Option<u32>, HostError>,
    lock: Result<Option<Locked>, HostError>,
    binary: BinaryFact,
    hooks: Hooks,
    /// A setting about signing that is no boolean, if there is one, and the file that has it, if Git names one.
    signing: Option<(&'static str, Option<String>)>,
    /// None without a store that can be read.
    content: Option<Content>,
}

/// What is looked at in a store.
struct Content {
    /// Also the names of refs that keep Git from writing one of the register.
    leftovers: Result<(Leftovers, InTheWay), StoreError>,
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
            if let Some(link) = &inside.link {
                outcomes.push(checks::link(link, program));
                outcomes.extend([(); 5].map(|()| skip("needs a register without a symbolic link")));
            } else {
                outcomes.push(checks::store(&inside.store, layout, program));
                outcomes.push(checks::permissions(&inside.permissions, layout));
                outcomes.push(checks::lock(&inside.lock));
                match &inside.content {
                    Some(content) => outcomes.extend([
                        checks::leftovers(&content.leftovers, &inside.lock, layout, program),
                        checks::objects(&content.loose, program),
                        checks::ledger(&content.ledger, program),
                    ]),
                    None => outcomes.extend([(); 3].map(|()| skip("needs a register"))),
                }
            }
            outcomes.push(checks::binary(&inside.binary));
            outcomes.extend(inside.hooks.checks(program));
        }
        outcomes.resize(NAMES.len(), skip("needs a repository"));
        let check = |(name, outcome)| Check { name, outcome };
        let mut checks: Vec<Check> = NAMES.into_iter().zip(outcomes).map(check).collect();
        let grok_build = self.inside.as_ref().map(|inside| &inside.hooks);
        let grok_build = grok_build.and_then(Hooks::grok_build);
        checks.extend(grok_build.map(|outcome| check((GROK_BUILD, outcome))));
        let signing = self
            .inside
            .as_ref()
            .and_then(|inside| inside.signing.as_ref());
        let signing = signing.map(|(key, file)| checks::signing(key, file.as_deref()));
        checks.extend(signing.map(|outcome| check((SIGNING, outcome))));
        checks
    }
}

fn git_version(host: &mut impl Host) -> Result<GitVersion, HostError> {
    let output = host.run("git", &["version"], b"")?;
    GitVersion::parse(&output.stdout).ok_or(HostError::GitVersionUnknown)
}

fn inside(host: &mut impl Host, layout: &Layout) -> Inside {
    // What cannot be looked at now cannot be looked at below either, and the check of that part says so.
    if let Ok(Some(link)) = host.link_in_register(layout) {
        return Inside {
            link: Some(link),
            store: Ok(StoreFact::Absent),
            permissions: Ok(None),
            lock: Ok(None),
            binary: binary(host),
            hooks: Hooks::look(host, layout),
            signing: signing(host),
            content: None,
        };
    }
    let register = layout.register();
    let permissions = there(host.metadata(&register)).map(|found| found.map(|found| found.mode));
    let lock = host.probe_lock(&layout.lock());
    let mut store = store(host, layout);
    let is_readable = matches!(store, Ok(StoreFact::Repository { .. }));
    let content = is_readable.then(|| Content {
        leftovers: leftovers(host, layout, &lock),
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
        link: None,
        store,
        permissions,
        lock,
        binary: binary(host),
        hooks: Hooks::look(host, layout),
        signing: signing(host),
        content,
    }
}

/// The setting that keeps a `sync` from knowing whether to sign. A configuration that Git does not give is no news of this
/// line.
fn signing(host: &mut impl Host) -> Option<(&'static str, Option<String>)> {
    let printed = entries(host, SETTINGS).ok()?;
    let Required::Unknown(key) = Settings::read(&printed).required() else {
        return None;
    };
    let last = last_with_place(host, &["--show-origin", "-z", key]).ok();
    let file = last.flatten().and_then(|(_, place)| {
        let file = place.strip_prefix("file:")?;
        Some(file.to_string())
    });
    Some((key, file))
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

/// What interrupted writes left, and which refs are in the way. Without an answer about the lock it is taken for one that
/// can be had.
fn leftovers<H: Host>(
    host: &mut H,
    layout: &Layout,
    lock: &Result<Option<Locked>, HostError>,
) -> Result<(Leftovers, InTheWay), StoreError> {
    let lock = lock.as_ref().ok().copied().flatten();
    let mut store = Store::new(host, layout, Limits::default());
    let leftovers = store.leftovers(lock.unwrap_or(Locked::Held))?;
    Ok((leftovers, store.in_the_way()?))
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
