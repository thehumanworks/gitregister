//! `share`: shows what sharing with a remote means, and records what the user agrees to (REQ-SYNC-001, REQ-SYNC-002). It
//! asks no remote for anything.

use register_core::event::RemoteName;
use register_core::ids::Time;
use register_core::json::Json;
use register_core::sync::consent::{Consent, Resolved, Standing, standing};
use register_core::sync::transport::{Remote, shown_url};
use register_core::sync::{Level, Places, check_one_push_url, words};
use register_host::transport::{Transport, TransportError};
use register_host::{HostError, Layout};
use register_render::terminal::Safe;

use crate::advice;
use crate::fetch::known;
use crate::machine::Machine;
use crate::output::{Answer, object};
use crate::place::{StoreState, enter, in_the_way, store_state};
use crate::sync::settings::{self, Key, OfRemote, Settings};
use crate::sync::state::{Files, Name};
use crate::view::text;
use crate::words::repeated;

/// What the user typed.
pub struct Asked<'a> {
    pub remote: &'a str,
    pub level: Option<&'a str>,
    pub commits: Option<&'a str>,
}

impl Asked<'_> {
    /// Whether the command is to stop the sharing, which it does with or without a register.
    pub fn is_to_stop(&self) -> bool {
        self.level == Some(Level::None.as_str())
    }
}

/// What the command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Shared,
    Unchanged,
    Stopped,
    NotShared,
}

impl Outcome {
    /// The word for it (FORMATS section 8, `share`).
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Shared => "shared",
            Outcome::Unchanged => "unchanged",
            Outcome::Stopped => "stopped",
            Outcome::NotShared => "not shared",
        }
    }
}

/// What is shown of a remote.
struct View {
    remote: RemoteName,
    /// The level that holds after the command.
    level: Level,
    commits: Option<RemoteName>,
    /// The URLs, or why there are none to show.
    place: Result<Remote, String>,
    outcome: Outcome,
    /// Whether the consent that was there is for other URLs.
    has_moved: bool,
}

/// The answer of `gitregister share`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    match share(machine, asked, program) {
        Ok(view) => view.answer(program),
        Err(problem) => Answer::failed(problem),
    }
}

fn share(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Result<View, String> {
    let of_host = |error| advice::of_host(&error, program);
    let wish = asked.level.map(|level| {
        Level::parse(level).map_err(|_| {
            format!(
                "'{}' is no level: none, ledger or all. Run '{program} help share'.",
                repeated(&shown_url(level))
            )
        })
    });
    let wish = wish.transpose()?;
    if wish == Some(Level::None) && asked.commits.is_some() {
        return Err(format!(
            "'--commits' goes with the levels ledger and all, and nothing was changed. Run '{program} help share'."
        ));
    }
    let layout = enter(machine, program)?;
    let settings = Settings::read(machine).map_err(of_host)?;
    let remote = match known(&settings, asked.remote) {
        Err(problem) if wish == Some(Level::None) => {
            let left = left_of(machine, &layout, asked.remote).map_err(of_host)?;
            left.ok_or(problem)?
        }
        known => known?,
    };
    let set = settings.of(&remote);
    let files = Files::find(machine, &layout, &remote).map_err(of_host)?;
    if let Some(link) = files.link(machine).map_err(of_host)? {
        return Err(advice::of_link(&link));
    }
    let consent = files.consent(machine).map_err(of_host)?;
    let place = Transport::new(machine, &layout).remote(&remote);

    if wish == Some(Level::None) {
        // To stop has to work for every remote, also for one that nothing may be sent to any more.
        let place = match place {
            Err(TransportError::Refused(refusal)) => Err(format!("{refusal}.")),
            place => Ok(place.map_err(|error| of_transport(error, program))?),
        };
        // Also a consent that this version cannot read goes.
        let had_consent = files.read(machine, Name::Consent).map_err(of_host)?;
        let had_consent = had_consent.is_some();
        // It goes first, because every sending needs it: a configuration that cannot be written keeps nothing on.
        if had_consent {
            files.remove(machine, Name::Consent).map_err(of_host)?;
        }
        // A remote without the key shares nothing either. With it the configuration says that somebody decided so. A second
        // worktree or an older Git can read the file of the repository without the place that says so now. If the file cannot
        // be read, it cannot be set either, and that is said.
        let is_new = set.level != Ok(Level::None)
            || !settings::is_none_here(machine, &remote).unwrap_or(false)
            || !matches!(settings::shared_by(machine, &remote), Ok(None));
        if is_new {
            stop(machine, &remote, program).map_err(|problem| {
                let name = remote.as_str();
                let nothing = match had_consent {
                    true => format!(
                        "nothing is shared with {name} any more: what was agreed to is removed"
                    ),
                    false => format!("nothing is shared with {name}: nothing is agreed to"),
                };
                format!("{nothing}. But {problem}")
            })?;
        }
        return Ok(View {
            remote,
            level: Level::None,
            commits: set.commits.unwrap_or_default(),
            place,
            outcome: match had_consent || is_new {
                true => Outcome::Stopped,
                false => Outcome::Unchanged,
            },
            has_moved: false,
        });
    }

    let place = place.map_err(|error| of_transport(error, program))?;
    if let Some(path) = files.of_other() {
        return Err(advice::of_other_name(path, remote.as_str()));
    }
    place
        .check_push()
        .map_err(|refusal| format!("{refusal}. Nothing was changed."))?;
    check_one_push_url(&remote, &place)
        .map_err(|refusal| format!("{refusal}. Nothing was changed."))?;
    let commits = match asked.commits {
        Some(name) => Some(known(&settings, name)?),
        None => None,
    };
    // Without a level this is the command run again, for what the configuration has.
    let level = wish.or(set.level.ok()).unwrap_or(Level::None);
    if level == Level::None {
        return Ok(View {
            remote,
            level,
            commits: commits.or(set.commits.unwrap_or_default()),
            place: Ok(place),
            outcome: Outcome::NotShared,
            has_moved: false,
        });
    }
    let commits = match commits {
        Some(commits) => Some(commits),
        None => set.commits.clone().map_err(|_| {
            let key = Key::Commits.of(&remote);
            format!(
                "{key} is not the name of a remote, and nothing was changed. Give the right one with '--commits <remote>', or remove the key with 'git config --unset-all {key}'."
            )
        })?,
    };
    if let Some(commits) = &commits {
        // Its branches decide what is published, so it has to be one that can be asked.
        known(&settings, commits.as_str())?;
        let place = Transport::new(machine, &layout).remote(commits);
        place.map_err(|error| of_transport(error, program))?;
    }
    let agreed = Agreed {
        remote: &remote,
        level,
        commits: commits.as_ref(),
        place: &place,
    };
    let (outcome, has_moved) =
        agreed.record(machine, &layout, &files, &set, consent.as_ref(), program)?;
    Ok(View {
        level,
        outcome,
        has_moved,
        commits,
        place: Ok(place),
        remote,
    })
}

/// Sets the level to `none`, and looks whether that is what Git gives now. A file that it reads later can have the key too.
fn stop(machine: &mut impl Machine, remote: &RemoteName, program: &str) -> Result<(), String> {
    settings::set(machine, remote, Key::Share, "none", program)?;
    let left = settings::shared_by(machine, remote);
    let Some(left) = left.map_err(|error| advice::of_host(&error, program))? else {
        return Ok(());
    };
    let (key, name, level) = (Key::Share.of(remote), remote.as_str(), left.level.as_str());
    let whose = match left.is_hidden_here {
        true => "which every other worktree reads",
        false => "which Git reads after the configuration of this repository",
    };
    Err(format!(
        "{key} is still '{level}' in {:?}, {whose}, and '{program} share {name}' would take that level again. Remove the key there, then run the command again.",
        left.file
    ))
}

/// The name when it is that of a remote that is gone, and a consent or another state of it is left.
fn left_of(
    machine: &mut impl Machine,
    layout: &Layout,
    name: &str,
) -> Result<Option<RemoteName>, HostError> {
    let Some(remote) = RemoteName::new(name) else {
        return Ok(None);
    };
    let is_left = Files::find(machine, layout, &remote)?.has_any(machine)?;
    Ok(is_left.then_some(remote))
}

fn of_transport(error: TransportError, program: &str) -> String {
    match error {
        TransportError::Host(error) => advice::of_host(&error, program),
        TransportError::Refused(refusal) => format!("{refusal}. Nothing was changed."),
        error => error.to_string(),
    }
}

/// What the user agrees to with this command.
struct Agreed<'a> {
    remote: &'a RemoteName,
    level: Level,
    commits: Option<&'a RemoteName>,
    place: &'a Remote,
}

impl Agreed<'_> {
    /// Writes it down, unless all of it stands. `old` is what the user agreed to before. Gives the outcome, and whether that
    /// was for other URLs.
    fn record(
        &self,
        machine: &mut impl Machine,
        layout: &Layout,
        files: &Files,
        set: &OfRemote,
        old: Option<&Consent>,
        program: &str,
    ) -> Result<(Outcome, bool), String> {
        let of_host = |error| advice::of_host(&error, program);
        let now = Resolved {
            fetch: self.place.fetch_urls(),
            push: self.place.push_urls(),
            commits: self.commits,
        };
        let stands = standing(old, self.level, now);
        let is_same = old.is_some_and(|old| old.level() == self.level)
            && stands == Standing::Good(self.level)
            && set.level == Ok(self.level)
            && set.fetch
            && set.commits.as_ref() == Ok(&self.commits.cloned());
        if is_same {
            return Ok((Outcome::Unchanged, false));
        }

        // Everything that can be refused comes before the first change.
        let at = Time::new(machine.now() / 1_000_000_000).ok_or(
            "the clock of this machine is wrong, and the time has to be noted. Set it right, then run the command again.",
        )?;
        let consent = Consent::new(at, self.level, now).map_err(|_| {
            format!(
                "a URL of {} is longer than 4,096 bytes, and nothing was changed. Look at them with 'git remote -v'.",
                self.remote.as_str()
            )
        })?;
        match store_state(machine, layout).map_err(of_host)? {
            StoreState::Present => {}
            StoreState::Broken => {
                let deleted = in_the_way(machine, layout, program);
                return Err(deleted.unwrap_or_else(|| advice::of_broken_store(layout, program)));
            }
            StoreState::Absent => {
                let made = machine.ensure_store();
                // The pieces of a deleted register can come after that look.
                made.map_err(|error| {
                    in_the_way(machine, layout, program).unwrap_or_else(|| of_host(error))
                })?;
            }
        }
        // The old consent goes first and the new one comes last: whatever ends this in between, nothing is enabled that the
        // user did not see.
        files.remove(machine, Name::Consent).map_err(of_host)?;
        let mut keys = vec![(Key::Share, self.level.as_str()), (Key::Fetch, "true")];
        if let Some(commits) = self.commits
            && set.commits.as_ref() != Ok(&Some(commits.clone()))
        {
            keys.push((Key::Commits, commits.as_str()));
        }
        for (key, value) in keys {
            settings::enable(machine, self.remote, key, value, program)?;
        }
        files
            .write(machine, Name::Consent, consent.encode())
            .map_err(of_host)?;
        let has_moved = matches!(stands, Standing::Changed(changed) if changed.urls);
        Ok((Outcome::Shared, has_moved))
    }
}

impl View {
    fn answer(&self, program: &str) -> Answer {
        let lines = self.lines(program);
        let commits = self.commits.as_ref();
        let commits = commits.map(|commits| ("commits", text(commits.as_str())));
        let urls = |of: fn(&Remote) -> &[String]| {
            let urls = self.place.as_ref().map_or(&[][..], of).iter();
            Json::Array(urls.map(|url| text(&shown_url(url))).collect())
        };
        let urls = object([
            ("fetch", urls(Remote::fetch_urls)),
            ("push", urls(Remote::push_urls)),
        ]);
        let members = [
            Some(("remote", text(self.remote.as_str()))),
            Some(("level", text(self.level.as_str()))),
            commits,
            Some(("urls", urls)),
            Some(("result", text(self.outcome.as_str()))),
        ];
        let members = members.into_iter().flatten();
        Answer {
            json: members
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
            ..Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
        }
    }

    fn lines(&self, program: &str) -> Vec<String> {
        let remote = self.remote.as_str();
        let mut lines = vec![format!("{remote}: {}", self.outcome.as_str())];
        match &self.place {
            Ok(place) => {
                let of = |name: &str, urls: &[String]| -> Vec<String> {
                    let urls = urls.iter();
                    urls.map(|url| format!("  {name:<8} {}", shown_url(url)))
                        .collect()
                };
                lines.extend(of("fetch", place.fetch_urls()));
                lines.extend(of("push", place.push_urls()));
            }
            Err(problem) => lines.push(format!("  no URL: {problem}")),
        }
        lines.push(format!(
            "  {:<8} {}: {}",
            "level",
            self.level.as_str(),
            words::what_goes(self.level)
        ));
        if let Some(commits) = &self.commits {
            let commits = commits.as_str();
            lines.push(format!(
                "  {:<8} {commits}: what is on its branches and tags counts as published",
                "commits"
            ));
        }
        let places = self.place.as_ref().ok().map(Places::of);
        let of_places = places.and_then(words::of_places);
        lines.extend(of_places.map(str::to_string));
        lines.extend(words::READERS.map(str::to_string));
        match self.outcome {
            Outcome::Shared | Outcome::Unchanged => {}
            Outcome::Stopped => lines.push(format!(
                "Nothing was removed from the remote: what was sent stays there. '{program} purge' is for that."
            )),
            Outcome::NotShared => {
                let commits = self.commits.as_ref();
                let commits = commits.map_or(String::new(), |commits| {
                    format!(" --commits {}", commits.as_str())
                });
                lines.push(format!(
                    "Nothing is shared with {remote}, and nothing was changed. To share, run '{program} share {remote} ledger{commits}' or '{program} share {remote} all{commits}'."
                ));
            }
        }
        if self.has_moved {
            lines.push(format!(
                "The URLs are others than before, and what was sent stays at the old ones. If the repository at the new ones is new and empty, '{program} sync --restore {remote}' brings the records to it."
            ));
        }
        // As the specification has it, whatever name the program was called by.
        lines.push(format!(
            "See what would be sent: git register sync --dry-run {remote}"
        ));
        lines
    }
}
