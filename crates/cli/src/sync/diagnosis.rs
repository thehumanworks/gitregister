//! What status and doctor can tell about the remotes from this repository alone.
//! No URL leaves this module. Asking Git for a remote here reads its configuration.

use std::collections::BTreeMap;

use register_core::event::RemoteName;
use register_core::ids::Time;
use register_core::sync::consent::{Changed, Consent, Resolved, Standing, standing};
use register_core::sync::{Level, Parsed, Reason, RemoteError, Trusted};
use register_host::transport::Transport;
use register_host::{EntryKind, Host, HostError, Layout};

use super::gate::refusal;
use super::purging::Notes;
use super::settings::{OfRemote, Settings};
use super::state::{Files, Name};
use crate::place::list;

#[derive(Debug)]
pub struct Remote {
    pub name: RemoteName,
    pub level: Level,
    pub standing: Standing,
    pub no_consent: bool,
    pub unfit: Option<String>,
    pub fetched: Option<Time>,
    pub error: Option<(Reason, Time)>,
    pub unreadable: Vec<&'static str>,
    pub purging: usize,
}

pub fn read(
    host: &mut impl Host,
    layout: &Layout,
    settings: &Settings,
    purging: &Notes,
) -> Result<Vec<Remote>, HostError> {
    let mut names = BTreeMap::new();
    for name in settings.configured() {
        names.insert(name.as_str().to_string(), (name, 0));
    }
    let directory = format!("{}/state/remotes", layout.register());
    if let Some(listed) = list(host, &directory)? {
        for entry in listed.entries {
            if matches!(entry.kind, EntryKind::Dir | EntryKind::Link)
                && let Some(name) = RemoteName::new(&entry.name)
            {
                names.insert(entry.name, (name, 0));
            }
        }
    }
    // An unfinished deletion can outlive the settings and directory of its remote.
    for (name, count) in purging.remotes() {
        names.insert(name.as_str().to_string(), (name, count));
    }
    let mut rows = Vec::new();
    for (name, count) in names.into_values() {
        let set = settings.of(&name);
        let mut row = Remote {
            name,
            level: Level::None,
            standing: Standing::Never,
            no_consent: false,
            unfit: None,
            fetched: None,
            error: None,
            unreadable: Vec::new(),
            purging: count,
        };
        let consent = row.files(host, layout);
        row.sharing(host, layout, &set, consent.as_ref());
        rows.push(row);
    }
    Ok(rows)
}

impl Remote {
    /// Read nothing behind a link or under a spelling that is another remote's.
    fn files(&mut self, host: &mut impl Host, layout: &Layout) -> Option<Consent> {
        let files = Files::find(host, layout, &self.name);
        let safe = files
            .ok()
            .filter(|files| files.of_other().is_none() && matches!(files.link(host), Ok(None)));
        let Some(files) = safe else {
            self.unreadable.push("state");
            return None;
        };
        match files.read(host, Name::Trusted) {
            Ok(None) => {}
            Ok(Some(bytes)) if let Ok(Parsed::Known(t)) = Trusted::parse(&bytes) => {
                self.fetched = Some(t.at)
            }
            _ => self.unreadable.push("trusted"),
        }
        match files.read(host, Name::Error) {
            Ok(None) => {}
            Ok(Some(bytes)) if let Ok(Parsed::Known(e)) = RemoteError::parse(&bytes) => {
                self.error = Some((e.reason(), e.at()))
            }
            _ => self.unreadable.push("error"),
        }
        files.consent(host).unwrap_or_default()
    }

    fn sharing(
        &mut self,
        host: &mut impl Host,
        layout: &Layout,
        set: &OfRemote,
        consent: Option<&Consent>,
    ) {
        if set.level == Ok(Level::None) {
            return;
        }
        self.no_consent = consent.is_none();
        let level = set.level.unwrap_or(Level::None);
        self.level = consent.map_or(Level::None, |agreed| agreed.level().min(level));
        let place = Transport::new(host, layout).remote(&self.name);
        let place = match place {
            Ok(place) => {
                self.unfit = refusal(&self.name, &place);
                Some(place)
            }
            Err(_) => {
                self.unfit =
                    Some("Git cannot resolve the remote from its configuration".to_string());
                None
            }
        };
        let now = Resolved {
            fetch: place.as_ref().map_or(&[], |place| place.fetch_urls()),
            push: place.as_ref().map_or(&[], |place| place.push_urls()),
            commits: set.commits.as_ref().ok().and_then(Option::as_ref),
        };
        self.standing = match (&set.level, &set.commits) {
            (Err(_), _) => Standing::Changed(Changed {
                level: true,
                ..Changed::default()
            }),
            (_, Err(_)) => Standing::Changed(Changed {
                commits: true,
                ..Changed::default()
            }),
            _ => standing(consent, level, now),
        };
    }
}
