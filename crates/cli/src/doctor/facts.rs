//! Finding out the facts for the checks. Nothing is written to the store. For one question to Git there is a directory with links
//! beside it for a moment.

mod remotes;

use std::collections::BTreeSet;

use register_core::sync::sign::{Required, SETTINGS, Settings};
use register_host::{
    BadPacks, EntryKind, GitVersion, Holds, Host, HostError, Layout, Limits, Locked, ObjectFormat,
    Repo, Store, StoreError, Unread,
};

use super::checks::{
    self, BinaryFact, Check, GROK_BUILD, Left, NAMES, NoSign, Outcome, SIGNING, StoreFact,
};
use super::hooks::Hooks;
use crate::config::entries;
use crate::machine::Machine;
use crate::place::{StoreState, in_the_way, list, store_state, there};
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
    no_sign: Option<NoSign>,
    blocked: Option<String>,
    binary: BinaryFact,
    hooks: Hooks,
    remotes: remotes::Remotes,
    /// A setting about signing that is no boolean, if there is one, and the file that has it, if Git names one.
    signing: Option<(&'static str, Option<String>)>,
    /// None without a store that can be read.
    content: Option<Content>,
}

/// What is looked at in a store.
struct Content {
    leftovers: Result<Left, StoreError>,
    /// The paths in the store of the files of single objects in which Git finds no object.
    damaged: Result<Vec<String>, StoreError>,
    loose: Result<usize, HostError>,
    /// What cannot be read of all that the refs need, which is asked by reading all of it. None when that cannot be told, and then
    /// other checks say why.
    unread: Option<Unread>,
    /// What is damaged of the packs, which is asked only then.
    packs: BadPacks,
    ledger: Result<bool, StoreError>,
    merges: Vec<register_core::event::RemoteName>,
}

pub fn gather(machine: &mut impl Machine, program: &str) -> Facts {
    let git = git_version(machine);
    let repository = machine.discover();
    let inside = repository
        .as_ref()
        .ok()
        .map(|layout| inside(machine, layout, program));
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
            let init = inside.hooks.init(program);
            if let Some(link) = &inside.link {
                outcomes.push(checks::link(link, &init));
                outcomes.extend([(); 5].map(|()| skip("needs a register without a symbolic link")));
            } else {
                outcomes.push(checks::store(&inside.store, layout, &init, program));
                outcomes.push(checks::permissions(&inside.permissions, layout));
                let state = checks::lock(&inside.lock, inside.no_sign.as_ref());
                outcomes.push(match &inside.blocked {
                    None => state,
                    Some(path) => checks::warn(
                        format!("a drain cannot remove {path:?}"),
                        format!("check its contents and permissions, then run '{program} repair'"),
                    ),
                });
                match &inside.content {
                    Some(content) => outcomes.extend([
                        checks::leftovers(
                            &content.leftovers,
                            &content.damaged,
                            content.unread.as_ref().is_some_and(is_whole),
                            &inside.lock,
                            layout,
                            program,
                        ),
                        checks::objects(
                            &content.loose,
                            content.unread.as_ref(),
                            &content.packs,
                            layout,
                            program,
                        ),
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
        if let Some(inside) = &self.inside {
            checks.extend(inside.remotes.checks(&inside.hooks, program));
            if let Some(content) = &inside.content {
                for remote in &content.merges {
                    let found = format!("the merge was cut short for {}",remote.as_str());
                    checks.push(check(("merge",checks::warn(found,format!("{program} repair")))));
                }
            }
        }
        checks
    }
}

fn is_whole(unread: &Unread) -> bool {
    unread.objects.is_empty() && !unread.has_broken_ref
}

fn git_version(host: &mut impl Host) -> Result<GitVersion, HostError> {
    let output = host.run("git", &["version"], b"")?;
    GitVersion::parse(&output.stdout).ok_or(HostError::GitVersionUnknown)
}

fn inside(host: &mut impl Machine, layout: &Layout, program: &str) -> Inside {
    // What cannot be looked at now cannot be looked at below either, and the check of that part says so.
    if let Ok(Some(link)) = host.link_in_register(layout) {
        return Inside {
            link: Some(link),
            store: Ok(StoreFact::Absent),
            permissions: Ok(None),
            lock: Ok(None),
            no_sign: None,
            blocked: None,
            binary: binary(host),
            hooks: Hooks::look(host, layout),
            signing: signing(host),
            remotes: remotes::Remotes::default(),
            content: None,
        };
    }
    let register = layout.register();
    let permissions = there(host.metadata(&register)).map(|found| found.map(|found| found.mode));
    let lock = host.probe_lock(&layout.lock());
    let no_sign = no_sign(host, layout);
    let mut store = store(host, layout, program);
    let is_readable = matches!(store, Ok(StoreFact::Repository { .. }));
    let content = is_readable.then(|| {
        let unread = unread(host, layout).ok();
        let lost = unread.as_ref().map(|unread| lost(host, layout, unread));
        // Without an answer nothing is said of a loss.
        let (lost, packs) = lost.and_then(Result::ok).unwrap_or_default();
        Content {
            leftovers: leftovers(host, layout, &lock, &lost),
            damaged: damaged(host, layout, &lock),
            loose: loose(host, layout),
            unread,
            packs,
            ledger: ledger(host, layout),
            merges: crate::sync::merges::pending(host,layout).unwrap_or_default(),
        }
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
        no_sign,
        blocked: crate::drain::announce::blocked(host, layout).unwrap_or(None),
        binary: binary(host),
        hooks: Hooks::look(host, layout),
        signing: signing(host),
        remotes: remotes::Remotes::look(host, layout),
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

/// Looks at the place of the sign of a waiting command (`place::sign`) and does not follow a link there.
fn no_sign(host: &mut impl Host, layout: &Layout) -> Option<NoSign> {
    let path = format!("{}/lock.wait", layout.register());
    let what = match host.metadata(&path).ok()?.kind {
        EntryKind::File => return None,
        EntryKind::Link => "a symbolic link",
        EntryKind::Dir => "a directory",
        EntryKind::Other => "no regular file",
    };
    Some(NoSign { path, what })
}

fn store(host: &mut impl Machine, layout: &Layout, program: &str) -> Result<StoreFact, HostError> {
    match store_state(host, layout)? {
        StoreState::Absent => return Ok(StoreFact::Absent),
        StoreState::Broken if in_the_way(host, layout, program).is_some() => {
            return Ok(StoreFact::Pieces);
        }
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

/// What interrupted writes left, and the refs that are not the register's, with those that lead to one of the `lost` objects. Without
/// an answer about the lock it is taken for one that can be had.
fn leftovers<H: Host>(
    host: &mut H,
    layout: &Layout,
    lock: &Result<Option<Locked>, HostError>,
    lost: &BTreeSet<String>,
) -> Result<Left, StoreError> {
    let lock = lock.as_ref().ok().copied().flatten();
    let mut store = Store::new(host, layout, Limits::default());
    let leftovers = store.leftovers(lock.unwrap_or(Locked::Held))?;
    let strangers = store.strangers()?;
    let mut leads_to_lost = Vec::new();
    for stranger in &strangers {
        if let (Holds::Object(id), false) = (&stranger.holds, lost.is_empty())
            && !store.lost_below(id, lost)?.is_empty()
        {
            leads_to_lost.push(stranger.name.clone());
        }
    }
    Ok(Left {
        leftovers,
        strangers,
        leads_to_lost,
    })
}

/// The IDs of what is lost, and what is damaged of the packs. A damaged file is no loss while a pack has the object whole: `git gc`
/// takes that one.
fn lost<H: Host>(
    host: &mut H,
    layout: &Layout,
    unread: &Unread,
) -> Result<(BTreeSet<String>, BadPacks), StoreError> {
    let of = |has_file: bool| {
        let objects = unread.objects.iter();
        let objects = objects.filter(move |object| object.is_taken == has_file);
        objects.map(|object| object.id.clone())
    };
    let mut lost: BTreeSet<String> = of(false).collect();
    let mut store = Store::new(host, layout, Limits::default());
    let single: Vec<String> = of(true).collect();
    let whole = store.whole_in_packs(&single)?;
    lost.extend(single.into_iter().filter(|id| !whole.contains(id)));
    // Every pack is read for that, so a store that is whole is not asked.
    let packs = match is_whole(unread) {
        true => BadPacks::default(),
        false => store.bad_packs(&lost)?,
    };
    Ok((lost, packs))
}

/// Without locks no repair of today takes such a file away (DECISIONS D96, point 7), so nobody is sent to one.
fn damaged<H: Host>(
    host: &mut H,
    layout: &Layout,
    lock: &Result<Option<Locked>, HostError>,
) -> Result<Vec<String>, StoreError> {
    if *lock == Ok(Some(Locked::Unsupported)) {
        return Ok(Vec::new());
    }
    Store::new(host, layout, Limits::default()).no_objects()
}

/// Reads all of the store, without its lock. A purge can take away meanwhile what a ref led to when this began, so what seems to be
/// lost is looked at once more, from the refs that are there then. That is quick, because no transcript is read twice.
fn unread<H: Host>(host: &mut H, layout: &Layout) -> Result<Unread, StoreError> {
    let mut whole = BTreeSet::new();
    let mut store = Store::new(host, layout, Limits::default());
    let unread = store.unreadable(&mut whole)?;
    match unread.objects.is_empty() {
        true => Ok(unread),
        false => store.unreadable(&mut whole),
    }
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
    format!("{}\n", crate::version::label())
}
