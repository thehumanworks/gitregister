//! One commit in `/work/project` at the time 100, and the sessions around it.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::link::{
    Call, Commit, Edit, HexWords, NoEnv, NoLink, Observer, Session, commits, decide,
};
use register_core::record::{Evidence, Link};

pub const ID: &str = "3f786850e387550fdab836ed7e6dc881de23001b";
/// What Git prints when it has made the commit.
pub const SHOWN: &str = "[main 3f78685] x";
pub const HERE: &str = "/work/project";
pub const CLAUDE: &str = "claude-code";

pub type Decided = BTreeMap<SessionKey, Result<Link, NoLink>>;

pub fn time(seconds: u64) -> Time {
    Time::new(seconds).unwrap()
}

pub fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

pub fn edit(at: u64, path: &str) -> Edit<'_> {
    Edit {
        at: Some(time(at)),
        path,
    }
}

/// The words of an output, for as long as the tests run.
pub fn words(output: &str) -> &'static HexWords {
    Box::leak(Box::new(HexWords::of(output)))
}

/// A call in the worktree, without output.
pub fn call(start: u64, end: u64, command: &str) -> Call<'_> {
    Call {
        start: Some(time(start)),
        end: Some(time(end)),
        cwd: Some(HERE),
        commits: commits(command),
        output: None,
    }
}

pub struct Case<'a> {
    pub commit: Commit<'a>,
    pub sessions: BTreeMap<SessionKey, Session<'a>>,
    markers: BTreeMap<String, Option<String>>,
}

impl<'a> Case<'a> {
    /// The commit changed `src/a.rs`, which an earlier commit changed at 50, and added `src/new.rs`.
    pub fn new() -> Case<'a> {
        let changed = [("src/a.rs", Some(time(50))), ("src/new.rs", None)];
        Case {
            commit: Commit {
                id: CommitId::new(ID).unwrap(),
                time: time(100),
                worktree: HERE,
                others: Vec::new(),
                changed: changed.map(|(path, at)| (path.as_bytes(), at)).into(),
            },
            sessions: BTreeMap::new(),
            markers: BTreeMap::new(),
        }
    }

    pub fn marker(mut self, provider: &str) -> Case<'a> {
        self.markers.insert(provider.to_string(), None);
        self
    }

    /// A marker that names a session by its native ID.
    pub fn marker_of(mut self, provider: &str, native: &str) -> Case<'a> {
        let native = Some(native.to_string());
        self.markers.insert(provider.to_string(), native);
        self
    }

    pub fn session(mut self, name: &str, edits: &[Edit<'a>], calls: &[Call<'a>]) -> Case<'a> {
        let session = Session {
            edits: edits.to_vec(),
            calls: calls.to_vec(),
            ..Session::default()
        };
        assert!(self.sessions.insert(key(name), session).is_none());
        self
    }

    /// Says that `parent` started the session `name`.
    pub fn started(mut self, parent: &str, name: &str) -> Case<'a> {
        self.sessions.get_mut(&key(name)).unwrap().parent = Some(key(parent));
        self
    }

    /// The decision of a hook, after a check that a scan says the same about everything but the marker.
    pub fn decide(&self) -> Decided {
        let markers = self.markers.clone();
        let hook = Observer::Hook { markers };
        let hook = decide(&self.commit, &self.sessions, &hook, time(200)).unwrap();
        let scan = decide(&self.commit, &self.sessions, &Observer::Scan, time(200)).unwrap();
        assert!(hook.keys().eq(self.sessions.keys()));
        assert!(scan.keys().eq(self.sessions.keys()));
        for (hook, scan) in hook.values().zip(scan.values()) {
            let mut expected = tags(hook);
            expected.retain(|tag| !tag.starts_with("env:"));
            match (hook, scan) {
                (_, Ok(_)) => {
                    expected.push("scan".to_string());
                    expected.sort();
                    assert_eq!(tags(scan), expected);
                }
                (Ok(_), Err(why)) => {
                    assert!(expected.is_empty());
                    assert_eq!(why.env, NoEnv::Scan);
                }
                (Err(hook), Err(scan)) => {
                    let env = NoEnv::Scan;
                    assert_eq!(*scan, NoLink { env, ..*hook });
                }
            }
        }
        hook
    }

    /// What `decide` says of the session `name`, in words.
    pub fn of(&self, name: &str) -> String {
        say(&self.decide()[&key(name)])
    }
}

pub fn tags(decided: &Result<Link, NoLink>) -> Vec<String> {
    let evidence = decided.as_ref().map_or(&[][..], Link::evidence);
    evidence.iter().map(Evidence::tag).collect()
}

/// The kind and the evidence of a link, or the reasons in the order `tool-commit`, `env`, `files`.
pub fn say(decided: &Result<Link, NoLink>) -> String {
    match decided {
        Ok(link) => format!("{} {}", link.kind().as_str(), tags(decided).join(" ")),
        Err(why) => format!("{:?} {:?} {:?}", why.tool_commit, why.env, why.files),
    }
}
