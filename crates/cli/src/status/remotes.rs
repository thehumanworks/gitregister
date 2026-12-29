//! The per-remote rows of status. Use the same local paths and refs as the session
//! count. Compare names, including records of a newer format, without opening them.

use std::collections::BTreeSet;

use register_adapters::Moment;
use register_core::ids::Time;
use register_core::json::Json;
use register_core::sync::Reason;
use register_core::sync::consent::Standing;
use register_host::{Host, Layout, Overview, Store};
use register_kernel::names::FORMAT_PATH;

use super::events::Waiting;
use crate::output::{integer, object};
use crate::place::open;
use crate::sync::diagnosis::Remote;

#[derive(Debug)]
pub(super) struct Row {
    remote: Remote,
    pushed: bool,
    signing: bool,
    age: Option<u64>,
    not_there: Option<usize>,
}

impl Row {
    pub fn new(host: &mut impl Host, layout: &Layout, remote: Remote, waiting: &Waiting) -> Row {
        let pushed = waiting.pushed.contains(remote.name.as_str());
        let signing = pushed
            && open(host, layout)
                .waiting_for(&remote.name)
                .unwrap_or(false);
        let age = remote
            .error
            .map(|(_, at)| (host.now() / 1_000_000_000).saturating_sub(at.seconds()));
        Row {
            remote,
            pushed,
            signing,
            age,
            not_there: Some(0),
        }
    }

    pub fn unknown(&mut self) {
        self.not_there = None;
    }

    pub fn compare<H: Host>(
        &mut self,
        store: &mut Store<'_, H>,
        refs: &Overview,
        paths: &[String],
    ) {
        let name = self.remote.name.as_str();
        let remote = refs.remotes.get(name).and_then(|copy| copy.ledger.as_ref());
        let records = paths.iter().filter(|p| *p != FORMAT_PATH);
        self.not_there = match remote {
            None => Some(records.count()),
            Some(head) if Some(head) == refs.ledger.as_ref() => Some(0),
            Some(head) => store.ledger_paths(head).ok().map(|there| {
                let there: BTreeSet<String> = there.into_iter().collect();
                records.filter(|path| !there.contains(*path)).count()
            }),
        };
    }

    fn consent(&self) -> &'static str {
        match self.remote.standing {
            Standing::Never => "none",
            Standing::Good(_) => "stands",
            Standing::Changed(_) => "share again",
        }
    }

    pub fn line(&self, program: &str) -> String {
        let name = self.remote.name.as_str();
        let level = self.remote.level.as_str();
        let mut details = vec![format!("{name}  {level}, consent {}", self.consent())];
        if let Standing::Changed(changed) = self.remote.standing {
            let changes = match self.remote.no_consent {
                true => "no consent here".to_string(),
                false => format!("{} changed", changed.names().join(", ")),
            };
            details.push(format!("{changes}, run '{program} share {name}'"));
        }
        if self.remote.unfit.is_some() || !self.remote.unreadable.is_empty() {
            details.push(format!("check the remote with '{program} doctor'"));
        }
        let fetched = self.remote.fetched.and_then(date);
        if let Some(fetched) = fetched {
            details.push(format!("fetched {fetched}"));
        }
        details.push(match self.not_there {
            Some(1) => "1 record absent as of the last sync".to_string(),
            Some(n) => format!("{n} records absent as of the last sync"),
            None => format!("records there unknown, run '{program} doctor'"),
        });
        match self.remote.purging {
            0 => {}
            1 => details.push("1 deletion unfinished".to_string()),
            n => details.push(format!("{n} deletions unfinished")),
        }
        if self.pushed {
            details.push(
                match self.signing {
                    true => "push waiting for the key",
                    false => "push waiting",
                }
                .to_string(),
            );
        }
        if let (Some((reason, _)), Some(age)) = (self.remote.error, self.age) {
            let retry = match reason {
                Reason::Incomplete => "retried at the next sync",
                _ => "no automatic retry",
            };
            details.push(format!("{} {} ago, {retry}", reason.as_str(), age_of(age)));
        }
        if self.pushed || self.remote.error.is_some() || self.remote.unreadable.contains(&"error") {
            details.push(format!("run '{program} sync {name}'"));
        }
        details.join(", ")
    }

    pub fn json(&self) -> Json {
        let mut data = Vec::new();
        let mut put = |name: &str, value| data.push((name.to_string(), value));
        put(
            "remote",
            Json::String(self.remote.name.as_str().to_string()),
        );
        put(
            "level",
            Json::String(self.remote.level.as_str().to_string()),
        );
        put("consent", Json::String(self.consent().to_string()));
        if let Standing::Changed(changed) = self.remote.standing {
            let names = changed
                .names()
                .into_iter()
                .map(|name| Json::String(name.to_string()));
            put("changed", Json::Array(names.collect()));
        }
        if let Some(fetched) = self.remote.fetched.and_then(date) {
            put("fetchedAt", Json::String(fetched));
        }
        put(
            "notThere",
            self.not_there.map_or(Json::Null, |n| integer(n as u64)),
        );
        put("hasPushWaiting", Json::Bool(self.pushed));
        if let Some((reason, at)) = self.remote.error
            && let Some(at) = date(at)
        {
            put(
                "error",
                object([
                    ("kind", Json::String(reason.as_str().to_string())),
                    ("at", Json::String(at)),
                ]),
            );
        }
        put("purging", integer(self.remote.purging as u64));
        Json::Object(data)
    }
}

fn date(time: Time) -> Option<String> {
    Some(Moment::from_seconds(time.seconds())?.to_rfc3339())
}

fn age_of(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}
