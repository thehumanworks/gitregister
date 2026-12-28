//! The arguments of the three transport commands. Each is built from validated values here and nowhere else, and
//! [`Command::parse`] knows exactly what is built, so that the shell can refuse every other form of them.

use super::{Ask, Refusal, RemoteRef, Unfit};
use crate::event::RemoteName;
use crate::ids::CommitId;

/// What every command starts with: no hook files, and no maintenance, which a fetch would start in the store and which
/// would drop from it what the code repository also has.
const COMMON: [&str; 6] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "maintenance.auto=false",
    "-c",
    "gc.auto=0",
];

/// The settings of every fetch. The pack is kept as it came, so that the store also has what the code repository has; no
/// commit-graph over the commits of the code repository gets into the store; no bundle is loaded, whose refs Git would
/// write into the code repository; and to learn what that repository has, Git runs a command that names no refs. Without
/// one it offers those refs to the remote, or runs the command that the user has set.
const FETCH_SETTINGS: [&str; 8] = [
    "-c",
    "fetch.unpackLimit=1",
    "-c",
    "fetch.writeCommitGraph=false",
    "-c",
    "fetch.bundleURI=",
    "-c",
    "core.alternateRefsCommand=true",
];

/// Nothing is offered to the remote, so it sends everything.
const OFFER_NOTHING: [&str; 2] = ["-c", "fetch.negotiationAlgorithm=noop"];

/// Tells the shell to keep the objects of the code repository out of sight. Git does not know the setting, and takes it
/// without a word.
const ALONE: [&str; 2] = ["-c", "gitregister.alone=true"];

const FETCH: [&str; 6] = [
    "fetch",
    "--no-write-fetch-head",
    "--no-tags",
    "--no-recurse-submodules",
    "--refmap=",
    "--no-filter",
];

/// The options for pushing that the user has for branches are not for these refs. To negotiate, Git would start a fetch of
/// its own without the settings above. And it would send along a tag that somebody put on a commit of the ledger.
const PUSH: [&str; 8] = [
    "-c",
    "push.pushOption=",
    "-c",
    "push.negotiate=false",
    "push",
    "--porcelain",
    "--no-recurse-submodules",
    "--no-follow-tags",
];

const LOOK: &str = "ls-remote";

/// After it nothing is read as an option.
const END_OF_OPTIONS: &str = "--";

const TIP: &str = "--negotiation-tip=";
const LEASE: &str = "--force-with-lease=";

/// What stands before and after the name of a ref in the five other names for which Git takes it when the remote has them
/// and not the ref itself.
const OTHER_NAMES: [(&str, &str); 5] = [
    ("refs/", ""),
    ("refs/tags/", ""),
    ("refs/heads/", ""),
    ("refs/remotes/", ""),
    ("refs/remotes/", "/HEAD"),
];

/// The leases of one change.
const LEASES: usize = OTHER_NAMES.len() + 1;

/// After an ID: the commit itself. Git takes a bare ID for a branch or a tag of the user when one has the ID for its name,
/// and pushes what that one has.
const ITSELF: &str = "^0";

const HOOK: &str = "hook.";
const IS_OFF: &str = ".enabled=false";

/// The name of a hook that the configuration defines, when it can be turned off by its name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct HookName(String);

impl HookName {
    /// The name in the bytes of a configuration. `-c` ends the name of a setting at the first `=`, and arguments here are
    /// text without a U+0000.
    pub fn new(name: &[u8]) -> Result<HookName, Refusal> {
        match std::str::from_utf8(name) {
            Ok(text) if !text.contains(['=', '\0', '\n']) => Ok(HookName(text.to_string())),
            _ => {
                let name = String::from_utf8_lossy(name);
                Err(Refusal::new(format!("hook.{name}"), Unfit::HookName))
            }
        }
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a fetch tells the remote that is here already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// Nothing, so everything is sent, unless the code repository has the very commit that is asked for.
    Nothing,
    /// Nothing, and the shell keeps the objects of the code repository out of sight, so everything is sent in any case.
    /// Git ends with an error then, because it does not find what the refs of that repository name. The objects are in the
    /// store all the same.
    Alone,
    /// This commit, which the store holds whole by itself.
    Tip(CommitId),
}

/// What one ref of a remote is to become, and the value that it must have until then. Git compares and swaps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    name: RemoteRef,
    new: Option<CommitId>,
    expected: Option<CommitId>,
}

impl Change {
    /// The ref gets this commit. `expected` is none for a ref that must not be there yet.
    pub fn write(name: RemoteRef, new: CommitId, expected: Option<CommitId>) -> Change {
        Change {
            name,
            new: Some(new),
            expected,
        }
    }

    /// The ref of a session goes. None for the ledger, which is never deleted.
    pub fn delete(name: RemoteRef, expected: CommitId) -> Option<Change> {
        (!name.is_ledger()).then_some(Change {
            name,
            new: None,
            expected: Some(expected),
        })
    }

    /// The ref.
    pub fn name(&self) -> &RemoteRef {
        &self.name
    }

    /// The commit that it gets, or none when it goes.
    pub fn new_value(&self) -> Option<&CommitId> {
        self.new.as_ref()
    }

    /// The commit that it has to have until then, or none when it must not be there.
    pub fn expected(&self) -> Option<&CommitId> {
        self.expected.as_ref()
    }

    /// What each name must have until then. Git uses the first lease whose name fits the ref that it is about to write, and
    /// each of these names fits itself. So a push that Git took for one of the other names is refused by the lease that
    /// expects nothing there, and never let through by that of the ref (DECISIONS D51).
    fn leases(&self) -> impl Iterator<Item = String> {
        let name = self.name.as_str();
        let others = OTHER_NAMES
            .iter()
            .map(move |(before, after)| [LEASE, before, name, after, ":"].concat());
        others.chain([[LEASE, name, ":", text(self.expected.as_ref())].concat()])
    }

    /// What stands before the `:` of the refspec, and in the report of Git about this change.
    pub(super) fn source(&self) -> String {
        let new = self.new.as_ref();
        new.map_or(String::new(), |new| [new.as_str(), ITSELF].concat())
    }

    fn refspec(&self) -> String {
        [&self.source(), ":", self.name.as_str()].concat()
    }

    /// The change that has this lease for its own name, and this refspec.
    fn parse(lease: &str, refspec: &str) -> Option<Change> {
        let (name, expected) = lease.strip_prefix(LEASE)?.split_once(':')?;
        let (new, _) = refspec.split_once(':')?;
        let (name, expected) = (RemoteRef::parse(name)?, id(expected)?);
        match (id(new.strip_suffix(ITSELF).unwrap_or(new))?, expected) {
            (Some(new), expected) => Some(Change::write(name, new, expected)),
            (None, Some(expected)) => Change::delete(name, expected),
            (None, None) => None,
        }
    }
}

/// The digits of an ID, or nothing.
fn text(id: Option<&CommitId>) -> &str {
    id.map_or("", CommitId::as_str)
}

/// The ID in a place that may be empty. The outer none is that something else is there.
fn id(text: &str) -> Option<Option<CommitId>> {
    match text {
        "" => Some(None),
        text => CommitId::new(text).map(Some),
    }
}

/// Which command one is, as far as the shell treats them in different ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// `ls-remote`
    Look,
    /// `fetch`
    Fetch,
    /// `fetch` with the objects of the code repository out of sight
    FetchAlone,
    /// `push`
    Push,
}

/// What a command is to do at the remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// Lists refs.
    Look(Vec<Ask>),
    /// Gets the objects of what one ref has by then. No ref is written.
    Fetch(RemoteRef, Offer),
    /// Gets the objects of this commit, or fails, whatever the refs of the remote have by then (DECISIONS D93 point 5). Nothing is
    /// offered, and no ref is written. Git takes a full ID for an ID also where a branch has that name.
    FetchCommit {
        commit: CommitId,
        /// As [`Offer::Alone`]. Otherwise Git asks nobody for a commit that is here.
        is_alone: bool,
    },
    /// Changes refs, each only while it has the value that is expected.
    Push(Vec<Change>),
}

/// One transport command on the code repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// The hooks of the configuration. An empty hooks path does not stop them.
    pub hooks: Vec<HookName>,
    pub remote: RemoteName,
    pub what: What,
}

impl Command {
    /// Which of them it is.
    pub fn operation(&self) -> Operation {
        match self.what {
            What::Look(_) => Operation::Look,
            What::Fetch(_, Offer::Alone) | What::FetchCommit { is_alone: true, .. } => {
                Operation::FetchAlone
            }
            What::Fetch(..) | What::FetchCommit { .. } => Operation::Fetch,
            What::Push(_) => Operation::Push,
        }
    }

    /// The arguments of `git`, without the option that names the repository.
    pub fn args(&self) -> Vec<String> {
        let mut args = strings(&COMMON);
        for hook in &self.hooks {
            args.push("-c".to_string());
            args.push([HOOK, hook.as_str(), IS_OFF].concat());
        }
        let operands = match &self.what {
            What::Look(asked) => {
                args.push(LOOK.to_string());
                let patterns = asked.iter().flat_map(Ask::patterns);
                patterns.map(str::to_string).collect()
            }
            What::Fetch(name, offer) => {
                args.extend(fetching(offer));
                vec![name.as_str().to_string()]
            }
            What::FetchCommit { commit, is_alone } => {
                args.extend(fetching(match is_alone {
                    true => &Offer::Alone,
                    false => &Offer::Nothing,
                }));
                vec![commit.as_str().to_string()]
            }
            What::Push(changes) => {
                args.extend(strings(&PUSH));
                args.extend(changes.iter().flat_map(Change::leases));
                changes.iter().map(Change::refspec).collect()
            }
        };
        args.push(END_OF_OPTIONS.to_string());
        args.push(self.remote.as_str().to_string());
        args.extend(operands);
        args
    }

    /// The command with exactly these arguments, if there is one. One that names no ref is none: Git would list
    /// everything, or push what the user has set for branches.
    pub fn parse(args: &[&str]) -> Option<Command> {
        let mut rest = args.strip_prefix(&COMMON)?;
        let mut hooks = Vec::new();
        while let ["-c", setting, after @ ..] = rest
            && let Some(name) = setting.strip_prefix(HOOK)
        {
            hooks.push(HookName::new(name.strip_suffix(IS_OFF)?.as_bytes()).ok()?);
            rest = after;
        }
        let end = rest.iter().position(|arg| *arg == END_OF_OPTIONS)?;
        let (options, [_, remote, operands @ ..]) = rest.split_at_checked(end)? else {
            return None;
        };
        if operands.is_empty() {
            return None;
        }
        let what = if options == [LOOK] {
            What::Look(Ask::parse(operands)?)
        } else if let Some(leases) = options.strip_prefix(&PUSH) {
            let own = leases.chunks(LEASES).filter_map(<[_]>::last);
            let pairs = own.zip(operands);
            let changes = pairs.map(|(lease, refspec)| Change::parse(lease, refspec));
            What::Push(changes.collect::<Option<_>>()?)
        } else {
            let [source] = operands else {
                return None;
            };
            let offer = match options.last()?.strip_prefix(TIP) {
                Some(tip) => Offer::Tip(CommitId::new(tip)?),
                None if options.windows(2).any(|pair| pair == ALONE) => Offer::Alone,
                None => Offer::Nothing,
            };
            match CommitId::new(source) {
                Some(commit) => What::FetchCommit {
                    commit,
                    is_alone: offer == Offer::Alone,
                },
                None => What::Fetch(RemoteRef::parse(source)?, offer),
            }
        };
        let remote = RemoteName::new(remote)?;
        let command = Command {
            hooks,
            remote,
            what,
        };
        // Whatever was passed over above shows here.
        (command.args() == args).then_some(command)
    }
}

/// The arguments of a fetch before the remote.
fn fetching(offer: &Offer) -> Vec<String> {
    let mut args = strings(&FETCH_SETTINGS);
    if !matches!(offer, Offer::Tip(_)) {
        args.extend(strings(&OFFER_NOTHING));
    }
    if matches!(offer, Offer::Alone) {
        args.extend(strings(&ALONE));
    }
    args.extend(strings(&FETCH));
    if let Offer::Tip(tip) = offer {
        args.push([TIP, tip.as_str()].concat());
    }
    args
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}
