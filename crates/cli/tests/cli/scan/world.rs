//! A repository in which agents work, a person commits, and drains and scans come in any order: the steps of the model
//! `verification/models/drain/Scan.tla`, with real Git and real files. What the model promises of it is in `steps`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use register_core::capture::Captured;
use register_core::drain::{Parsed, SessionState};
use register_core::event::Phase;
use register_core::ids::{CommitId, SessionKey};
use register_core::ledger::{Ledger, Stored};
use register_core::record::{Body, Evidence, Link, LinkKind, Rewrite};
use register_kernel::sha256::hex_digest;

use super::{git_at, head};
use crate::disturbed::Disturbed;
use crate::drain::commits::{BEGIN, commit_in, made};
use crate::drain::rewrites::replaced;
use crate::drain::waiting::at;
use crate::drain::{CLAUDE_ID, claude, name, spoke};
use crate::random::Rng;
use crate::{Fixture, Ran, copy, run_on};

/// The agents: `S` has hooks, `T` is a sub-agent that it started, `D` has hooks too, and `U` has none.
pub const AGENTS: [char; 4] = ['a', 'b', 'd', 'e'];
const S: usize = 0;
const T: usize = 1;
const U: usize = 3;
const SUB: &str = "b1b2c3d4e5f60718";

/// A step of somebody. An agent is a number, and a commit is one of those that there are, counted round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// An agent edits a new file, and its transcript is whole from then on.
    Writes(usize),
    /// An agent commits. Its transcript does not say so yet. It will show the ID, or only the words of the command.
    Commits {
        by: usize,
        shows_id: bool,
        is_marked: bool,
        is_told: bool,
    },
    /// An agent commits, and another one runs a command with the words of a commit in the same second.
    CommitsBeside {
        by: usize,
        beside: usize,
    },
    /// A commit of a person, while an agent runs a command with the words of one.
    WordsBeside(usize),
    /// A person commits a file that an agent wrote last.
    Edited {
        of: usize,
        is_told: bool,
    },
    /// A person amends the last commit. The hook tells of the pair, or its event is lost.
    Amends {
        is_told: bool,
    },
    /// The hook of an agent speaks.
    Says(usize, Phase),
    Drains,
    Scans,
    /// A scan that ends when it has changed the disk so often.
    IsCut(usize),
    Pauses,
    Resumes,
    Purges(usize),
    /// A person withdraws a link of a commit.
    Withdraws(usize),
}

/// What agents and people do, and programs that nobody cuts short.
pub fn any_step(rng: &mut Rng) -> Step {
    let agent = rng.below(AGENTS.len());
    let is = |rng: &mut Rng| rng.below(3) > 0;
    match rng.below(20) {
        0..4 => Step::Writes(agent),
        4..8 => Step::Commits {
            by: agent,
            shows_id: is(rng),
            is_marked: !is(rng),
            is_told: is(rng),
        },
        8 => Step::WordsBeside(agent),
        9 => Step::Edited {
            of: agent,
            is_told: is(rng),
        },
        10 | 11 => Step::Amends { is_told: !is(rng) },
        12..15 => {
            let phases = [Phase::Start, Phase::Stop, Phase::Stop, Phase::End];
            Step::Says([S, S, 2][rng.below(3)], *rng.pick(&phases))
        }
        15 | 16 => Step::Drains,
        _ => Step::Scans,
    }
}

/// An agent and its transcript.
struct Agent {
    key: SessionKey,
    /// Its file, as [`Fixture::place_at`] names it.
    place: String,
    text: String,
    /// What it did and its transcript does not have yet.
    pending: String,
    /// The second of the last entry that the transcript has.
    last: u64,
    /// The last file that it wrote and nobody committed.
    edited: Option<String>,
    /// Whether a scan captured it before its first event: then that event is no news (the header of the model).
    is_unheard: bool,
    is_purged: bool,
}

/// A commit.
#[derive(Clone)]
pub struct Made {
    pub id: CommitId,
    pub seconds: u64,
    pub by: Option<usize>,
    /// Whether the transcript will show its ID.
    shows_id: bool,
    /// Another agent that ran the words of a commit then.
    beside: Option<usize>,
    /// Whose file is in it.
    file_of: Option<usize>,
    /// The number of its event.
    event: Option<u64>,
    /// The commit that took its place.
    pub replaced_by: Option<usize>,
}

impl Made {
    /// One in which no agent has a part.
    fn of(id: CommitId, seconds: u64) -> Made {
        Made {
            id,
            seconds,
            by: None,
            shows_id: false,
            beside: None,
            file_of: None,
            event: None,
            replaced_by: None,
        }
    }
}

/// A link that is recorded.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Recorded {
    pub commit: CommitId,
    pub session: SessionKey,
    pub kind: &'static str,
    pub from: Option<CommitId>,
    pub evidence: BTreeSet<String>,
}

/// What the ledger says of links.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Links {
    pub records: BTreeSet<Recorded>,
    pub voids: BTreeSet<(CommitId, SessionKey)>,
}

impl Links {
    pub fn of(ledger: &Ledger) -> Links {
        let mut links = Links::default();
        let all = ledger
            .records_under("links/")
            .chain(ledger.records_under("voids/"));
        for (_, stored) in all {
            let Stored::Known(record) = stored else {
                panic!("a record of a newer version");
            };
            match record.body() {
                Body::Link(link) => {
                    links.records.insert(recorded(link));
                }
                Body::Void(void) => {
                    let pair = (void.commit().clone(), void.session().clone());
                    links.voids.insert(pair);
                }
                _ => panic!("{record:?}"),
            }
        }
        links
    }

    /// Whether a commit has a link with a session that this says of it.
    pub fn have(&self, commit: &CommitId, session: &SessionKey, is: fn(&Recorded) -> bool) -> bool {
        let mut records = self.records.iter();
        records.any(|one| one.commit == *commit && one.session == *session && is(one))
    }
}

fn recorded(link: &Link) -> Recorded {
    Recorded {
        commit: link.commit().clone(),
        session: link.session().clone(),
        kind: link.kind().as_str(),
        from: link.origin().cloned(),
        evidence: link.evidence().iter().map(Evidence::tag).collect(),
    }
}

/// Whether a link says that the session made the commit by a call.
pub fn by_a_call(link: &Recorded) -> bool {
    link.kind == LinkKind::Agent.as_str() && link.evidence.contains("tool-commit")
}

/// The world.
pub struct World {
    pub fixture: Fixture,
    /// Seconds after `BEGIN`.
    pub clock: u64,
    events: u64,
    agents: Vec<Agent>,
    pub commits: Vec<Made>,
    pub is_paused: bool,
}

fn line(id: &str, seconds: u64, cwd: &str, kind: &str, content: &str) -> String {
    let (of, rest) = match id.split_once('.') {
        Some((session, agent)) => (
            session,
            format!("\"isSidechain\":true,\"agentId\":\"{agent}\""),
        ),
        None => (id, "\"isSidechain\":false".to_string()),
    };
    let (hour, minute, second) = (8 + seconds / 3600, seconds / 60 % 60, seconds % 60);
    let model = match kind {
        "assistant" => "\"model\":\"claude-opus-5-6\",\"id\":\"m\",\"type\":\"message\",",
        _ => "",
    };
    format!(
        "{{\"type\":\"{kind}\",{rest},\"uuid\":\"u{seconds}\",\"sessionId\":\"{of}\",\"cwd\":\"{cwd}\",\"version\":\"2.1.356\",\"timestamp\":\"2026-11-03T{hour:02}:{minute:02}:{second:02}.000Z\",\"message\":{{{model}\"role\":\"{kind}\",\"content\":{content}}}}}\n"
    )
}

/// A call that began a second before this one and ended a second after it.
fn call(id: &str, seconds: u64, cwd: &str, tool: &str, input: &str, output: &str) -> String {
    let used = format!(
        "[{{\"type\":\"tool_use\",\"id\":\"t{seconds}\",\"name\":\"{tool}\",\"input\":{input}}}]"
    );
    let result = format!(
        "[{{\"type\":\"tool_result\",\"tool_use_id\":\"t{seconds}\",\"content\":\"{output}\"}}]"
    );
    line(id, seconds - 1, cwd, "assistant", &used) + &line(id, seconds + 1, cwd, "user", &result)
}

impl Agent {
    fn native(&self) -> &str {
        self.key.as_str().strip_prefix("claude-code:").unwrap()
    }

    /// Runs a command that commits. The transcript does not have it yet.
    fn runs_words(&mut self, seconds: u64, cwd: &str, output: &str) {
        let input = "{\"command\":\"git commit -qm x\"}";
        let done = call(self.native(), seconds, cwd, "Bash", input, output);
        self.pending += &done;
    }
}

impl World {
    /// Four agents that have just begun, none of which a hook has told of.
    pub fn new() -> World {
        let fixture = Fixture::with_store("sha1");
        fixture.begun_at(0);
        let folder = format!("p/../{}", fixture.project(&fixture.code));
        let agents = AGENTS.map(|first| {
            let id = format!("{first}{}", &CLAUDE_ID[1..]);
            let parent = format!("{}{}", AGENTS[S], &CLAUDE_ID[1..]);
            let (native, place) = match first == AGENTS[T] {
                true => (
                    format!("{parent}.{SUB}"),
                    format!("{folder}/{parent}/subagents/agent-{SUB}.jsonl"),
                ),
                false => (id.clone(), format!("{folder}/{id}.jsonl")),
            };
            let text = line(&native, 1, &fixture.code, "user", "\"Work.\"");
            fixture.place_at(&place, 1, &text);
            Agent {
                key: claude(&native),
                place,
                text,
                pending: String::new(),
                last: 1,
                edited: None,
                is_unheard: false,
                is_purged: false,
            }
        });
        World {
            fixture,
            clock: 10,
            events: 0,
            agents: agents.into(),
            commits: Vec::new(),
            is_paused: false,
        }
    }

    pub fn key(&self, agent: usize) -> &SessionKey {
        &self.agents[agent].key
    }

    pub fn is_purged(&self, agent: usize) -> bool {
        self.agents[agent].is_purged
    }

    /// A machine that can drain and scan now.
    pub fn machine(&self) -> Disturbed {
        let mut machine = at(&self.fixture, self.clock);
        machine.drains = true;
        machine
    }

    /// Does one step. A step that is not possible now is none.
    pub fn does(&mut self, step: Step) {
        self.clock += 10;
        match step {
            Step::Writes(by) => self.writes(by),
            Step::Commits {
                by,
                shows_id,
                is_marked,
                is_told,
            } => {
                let marker = is_marked.then_some(by);
                self.commits(Some(by), shows_id, marker, None, is_told);
            }
            Step::CommitsBeside { by, beside } => {
                self.commits(Some(by), true, None, None, true);
                let (at, code) = (self.clock, self.fixture.code.clone());
                self.agents[beside].runs_words(at, &code, "done");
            }
            Step::WordsBeside(agent) => self.commits(None, false, None, Some(agent), true),
            Step::Edited { of, is_told } => {
                if let Some(file) = self.agents[of].edited.take() {
                    let id = commit_in(&self.fixture.code, self.clock, &[&file]);
                    let mut commit = Made::of(id, self.clock);
                    commit.file_of = Some(of);
                    self.keeps(commit, None, is_told);
                }
            }
            Step::Amends { is_told } => self.amends(is_told),
            Step::Says(agent, phase) => self.says(agent, phase),
            Step::Drains => self.fixture.drain_with(&mut self.machine()),
            Step::Scans => {
                self.scan();
            }
            Step::IsCut(change) => self.is_cut(change),
            Step::Pauses => {
                self.is_paused = true;
                self.runs(&["pause"]);
            }
            Step::Resumes => {
                self.is_paused = false;
                self.runs(&["resume"]);
            }
            Step::Purges(agent) => self.purges(agent),
            Step::Withdraws(commit) => self.withdraws(commit),
        }
        self.clock += 10;
    }

    pub fn runs(&self, arguments: &[&str]) {
        let mut machine = at(&self.fixture, self.clock);
        machine.starts = true;
        let ran = run_on(arguments, &mut machine);
        assert_eq!(ran.status, 0, "{arguments:?}: {}", ran.err);
    }

    /// A whole scan now.
    pub fn scan(&self) -> Ran {
        let ran = run_on(&["scan"], &mut self.machine());
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{}", ran.out);
        ran
    }

    fn is_cut(&self, change: usize) {
        // Where a scan makes its changes depends on what there is, so it is asked on a copy.
        let (register, start) = (self.fixture.register(), self.fixture.dir.at("before"));
        copy(&register, &start);
        let mut machine = self.machine();
        run_on(&["scan"], &mut machine);
        copy(&start, &register);
        // One that finds nothing new changes nothing.
        let Some(count) = Some(machine.changes.len()).filter(|count| *count > 0) else {
            return;
        };
        let at = machine.changes[change % count];
        let mut machine = self.machine();
        machine.fault = Some((at, crate::disturbed::Fault::EndsAfter));
        run_on(&["scan"], &mut machine);
    }

    fn writes(&mut self, by: usize) {
        let (clock, code) = (self.clock, self.fixture.code.clone());
        let agent = &mut self.agents[by];
        let file = format!("w{clock}");
        let input = format!("{{\"file_path\":\"{code}/{file}\",\"content\":\"x\"}}");
        let done = call(agent.native(), clock, &code, "Write", &input, "Written.");
        agent.text += &std::mem::take(&mut agent.pending);
        agent.text += &done;
        agent.edited = Some(file);
        agent.last = clock + 1;
        self.fixture.place_at(&agent.place, clock + 1, &agent.text);
    }

    fn commits(
        &mut self,
        by: Option<usize>,
        shows_id: bool,
        marker: Option<usize>,
        beside: Option<usize>,
        is_told: bool,
    ) {
        let code = self.fixture.code.clone();
        let id = commit_in(&code, self.clock, &[&format!("c{}", self.clock)]);
        if let Some(agent) = by.or(beside) {
            let output = match shows_id {
                true => format!("[main {}] x", id.as_str()),
                false => "done".to_string(),
            };
            self.agents[agent].runs_words(self.clock, &code, &output);
        }
        let mut commit = Made::of(id, self.clock);
        (commit.by, commit.beside, commit.shows_id) = (by, beside, shows_id);
        self.keeps(commit, marker, is_told);
    }

    /// Remembers a commit of now, and queues its event if the hook told of it. The marker is an agent that it names.
    fn keeps(&mut self, mut commit: Made, marker: Option<usize>, is_told: bool) {
        commit.event = is_told.then(|| {
            // The marker of a sub-agent names the session that started it.
            let marker = marker.map(|agent| self.agents[agent].native().to_string());
            let marker = marker.as_deref().map(|id| id.split('.').next().unwrap());
            let markers: Vec<_> = marker.iter().map(|id| ("claude-code", Some(*id))).collect();
            let body = made(&self.fixture.code, self.clock, &commit.id, &markers);
            self.queue(body)
        });
        self.commits.push(commit);
    }

    fn queue(&mut self, body: register_core::event::Body) -> u64 {
        self.events += 1;
        self.fixture.queue(self.events, body);
        self.events
    }

    fn amends(&mut self, is_told: bool) {
        let code = self.fixture.code.clone();
        let Some(old) = self.commits.last().cloned() else {
            return;
        };
        let message = format!("at {}", self.clock);
        git_at(
            &code,
            self.clock,
            &["commit", "-q", "--amend", "-m", &message],
        );
        let new = head(&code);
        let number = self.commits.len();
        self.commits[number - 1].replaced_by = Some(number);
        let mut commit = Made::of(new.clone(), self.clock);
        commit.file_of = old.file_of;
        self.keeps(commit, None, is_told);
        if is_told {
            let pair = [(old.id, new)];
            let body = replaced(&self.fixture, self.clock, Rewrite::Amend, &pair);
            self.queue(body);
        }
    }

    fn says(&mut self, agent: usize, phase: Phase) {
        if AGENTS[agent] == AGENTS[T] || AGENTS[agent] == AGENTS[U] {
            return;
        }
        let family = if agent == S { vec![S, T] } else { vec![agent] };
        let states = self.fixture.states();
        for one in family {
            let id = self.agents[one].key.id().as_str().to_string();
            let main = self.agents[agent].key.id().as_str();
            let is_captured = states.contains(&format!("captured/{id}"));
            let is_heard = states.contains(&format!("sessions/{main}"));
            self.agents[one].is_unheard |= is_captured && !is_heard;
        }
        let body = self.speech(agent, phase);
        self.queue(body);
    }

    /// What the hook of an agent says now.
    pub fn speech(&self, agent: usize, phase: Phase) -> register_core::event::Body {
        let of = &self.agents[agent];
        let path = self.fixture.of_agent(&of.place).replace("/p/../", "/");
        spoke(
            &self.fixture.code,
            BEGIN + self.clock,
            phase,
            &of.key,
            &path,
        )
    }

    fn purges(&mut self, agent: usize) {
        // With a session go those that it started.
        let family = if agent == S { vec![S, T] } else { vec![agent] };
        for one in family {
            self.fixture.purge(&self.agents[one].key);
            self.agents[one].is_purged = true;
        }
    }

    fn withdraws(&mut self, commit: usize) {
        let links = self.links();
        let ids: Vec<&CommitId> = self.commits.iter().map(|made| &made.id).collect();
        let open = links.records.iter().filter(|link| {
            let pair = (link.commit.clone(), link.session.clone());
            ids.contains(&&link.commit) && !links.voids.contains(&pair)
        });
        let open: Vec<&Recorded> = open.collect();
        if !open.is_empty() {
            let link = open[commit % open.len()];
            self.runs(&["unlink", link.commit.as_str(), link.session.as_str()]);
        }
    }

    // What there is.

    pub fn links(&self) -> Links {
        Links::of(&self.fixture.ledger())
    }

    /// Whether the transcript that the agent writes has this commit, by its ID or by the words of the command.
    pub fn is_shown(&self, commit: &Made) -> bool {
        commit
            .by
            .is_some_and(|by| self.agents[by].last > commit.seconds)
    }

    /// The agent whose transcript shows the ID of the commit, when it does.
    pub fn maker_by_id(&self, commit: &Made) -> Option<usize> {
        commit
            .by
            .filter(|_| commit.shows_id && self.is_shown(commit))
    }

    /// The one agent of which the words of a command say it, when nobody shows the ID.
    pub fn maker_by_words(&self, commit: &Made) -> Option<usize> {
        let by = commit.by.or(commit.beside)?;
        (!commit.shows_id && self.agents[by].last > commit.seconds).then_some(by)
    }

    pub fn file_of(&self, commit: &Made) -> Option<usize> {
        commit.file_of
    }

    /// The agents that are open by their state files.
    pub fn open(&self) -> Vec<usize> {
        let is_open = |agent: &usize| {
            let id = self.key(*agent).id().as_str();
            let path = format!("{}/state/sessions/{id}", self.fixture.register());
            let state = fs::read(path).ok().map(|bytes| SessionState::parse(&bytes));
            matches!(state, Some(Ok(Parsed::Known(state))) if state.is_open())
        };
        (0..AGENTS.len()).filter(is_open).collect()
    }

    /// Whether the transcript of an agent stops before this second.
    pub fn is_behind(&self, agent: usize, seconds: u64) -> bool {
        self.agents[agent].last <= seconds
    }

    /// Whether what the store has of an agent shows the commit.
    pub fn has_stored(&self, agent: usize, commit: &Made) -> bool {
        let stored = self.fixture.stored(self.key(agent));
        let word = match commit.shows_id {
            true => commit.id.as_str().to_string(),
            false => format!("\"t{}\"", commit.seconds),
        };
        stored.iter().any(|text| text.contains(&word))
    }

    /// During the scan's first drain a session ref can advance before its ledger entry or capture note. The transcripts
    /// in this world only grow, so even after a replacement the named snapshot is a verifiable prefix of one in the store.
    fn has_captured(&self, ledger: &Ledger, agent: usize, commit: &Made) -> bool {
        let key = self.key(agent);
        let id = key.id().as_str();
        let bytes = fs::read(format!("{}/state/captured/{id}", self.fixture.register())).unwrap();
        let Some(Parsed::Known(captured)) = Captured::parse(&bytes) else {
            panic!("invalid capture note for {id}");
        };
        let state = ledger.session(key).unwrap();
        let [entry] = state.entries(&captured.snapshot) else {
            panic!("expected one ledger entry for {:?}", captured.snapshot);
        };
        let info = entry.body().transcript();
        let length = usize::try_from(info.bytes()).unwrap();
        let stored = self.fixture.stored(key);
        let text = stored
            .iter()
            .filter_map(|text| text.get(..length))
            .find(|prefix| hex_digest(prefix.as_bytes()) == info.sha256())
            .expect("the captured transcript must be present in the store");
        text.contains(commit.id.as_str())
    }

    /// The commits that wait, and that no drain looks at again without news.
    fn waiting(&self) -> Vec<&Made> {
        let (queued, tried) = (self.fixture.queued(), self.fixture.tried());
        let Some((_, decided)) = tried.split_once("\"decided\":[") else {
            return Vec::new();
        };
        let decided = decided.split(']').next().unwrap();
        let waits = |made: &&Made| {
            made.event.is_some_and(|number| {
                queued.contains(&name(number)) && decided.contains(&name(number))
            })
        };
        self.commits.iter().filter(waits).collect()
    }

    /// The commits that wait though the store, or what `captured/` says of it, shows who made them.
    pub fn untold(&self, is_by_captured: bool) -> Vec<(CommitId, usize)> {
        let ledger = self.fixture.ledger();
        let (links, states) = (Links::of(&ledger), self.fixture.states());
        let has = |kind: &str, agent: usize| {
            states.contains(&format!("{kind}/{}", self.key(agent).id().as_str()))
        };
        let mut untold = Vec::new();
        for commit in self.waiting() {
            let Some(by) = self.maker_by_id(commit) else {
                continue;
            };
            let agent = &self.agents[by];
            let is_candidate = has("sessions", by) || (by == T && has("sessions", S));
            let pair = (commit.id.clone(), agent.key.clone());
            if is_candidate
                && !agent.is_unheard
                && !agent.is_purged
                && (!is_by_captured || has("captured", by))
                && !links.voids.contains(&pair)
                && !links.have(&commit.id, &agent.key, by_a_call)
                && if is_by_captured {
                    self.has_captured(&ledger, by, commit)
                } else {
                    self.has_stored(by, commit)
                }
            {
                untold.push((commit.id.clone(), by));
            }
        }
        untold
    }

    /// The state of the store that no scan may change while it is paused: the refs of the sessions.
    pub fn snapshots(&self) -> BTreeMap<String, String> {
        let refs = self.fixture.refs();
        let of_sessions = refs.lines().filter(|line| line.contains("/sessions/"));
        let parts = of_sessions.filter_map(|line| line.split_once('\t'));
        parts
            .map(|(id, name)| (name.to_string(), id.to_string()))
            .collect()
    }
}
