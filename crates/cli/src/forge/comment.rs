//! `forge comment`: one comment on a pull or merge request with the sessions of its commits (REQ-FORGE-001, REQ-FORGE-002).
//!
//! What is sent next is decided by `register_core::forge::keeping` alone. Here is only what asks the forge, reads the ledger
//! and gives the answers back. A write is sent once, whatever comes back.

pub mod marks;
mod page;
mod private;

use std::collections::BTreeSet;

use register_core::forge::comments::{
    ACCOUNT, Comment, GRAPHQL, Listed, NoNumber, Pipeline, VIEWER, read_account, read_comments,
    read_commit_count, read_listed, read_viewer, request_number, sent,
};
use register_core::forge::keeping::{
    Bounds, End, Made, Next, NotDone, Sending, Stop, Write, begin,
};
use register_core::forge::question::{MAX_PAGES, NotUnderstood, PAGE};
use register_core::forge::{Project, name};
use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::ledger::Ledger;
use register_core::record::Forge;
use register_host::forge::{Answer, Method, ask};
use register_host::{Layout, ObjectFormat};
use register_render::comment::{Facts, comment};

use super::ask::{List, Questions};
use crate::advice;
use crate::machine::Machine;
use crate::place::open;
use crate::words::{digits, repeated};

pub use page::{json, lines};

/// The arguments of `forge comment`.
pub struct Asked<'a> {
    /// The number of the request. The environment of a pipeline has it, too.
    pub number: Option<&'a str>,
    /// The remote whose forge is asked.
    pub remote: Option<&'a str>,
    /// Whether it only says what would be written.
    pub is_dry: bool,
}

/// Everything that `forge comment` says.
pub struct Done {
    pub project: Project,
    pub request: u64,
    pub end: End,
    /// The name of the remote.
    pub remote: String,
    /// How many sessions of the commits this clone holds back.
    pub held: usize,
    pub has_unknown_classes: bool,
}

/// What a request is called on a forge.
fn kind(forge: Forge) -> &'static str {
    match forge {
        Forge::GitHub => "pull request",
        Forge::GitLab => "merge request",
    }
}

/// Keeps the comment.
pub fn keep(
    machine: &mut impl Machine,
    layout: &Layout,
    project: &Project,
    remote: &str,
    asked: &Asked<'_>,
    program: &str,
) -> Result<Done, String> {
    let request = number(machine, project, asked.number)?;
    let mut run = Run {
        questions: Questions::new(machine, project, program),
        layout,
        request,
        held: 0,
        has_unknown_classes: false,
    };
    let mut next = begin(run.account()?, Bounds::OF_A_RUN);
    let end = loop {
        next = match next {
            Next::Read(reading) => {
                let comments = run.comments(reading.page())?;
                reading.read(comments)
            }
            Next::Make(making) => making.made(run.text()?),
            Next::Send(sending) if asked.is_dry => break sending.outlook(),
            Next::Send(sending) => run.send(sending)?,
            Next::End(end) => break end,
            Next::Stop(stop) => return Err(run.stopped(stop)),
        };
    };
    Ok(Done {
        project: project.clone(),
        request,
        end,
        remote: remote.to_string(),
        held: run.held,
        has_unknown_classes: run.has_unknown_classes,
    })
}

/// The number that is given, else that of the pipeline that this runs in, when its request is one of this project.
fn number(machine: &impl Machine, project: &Project, given: Option<&str>) -> Result<u64, String> {
    let kind = kind(project.forge());
    if let Some(given) = given {
        return request_number(given).ok_or_else(|| {
            format!(
                "'{}' is not the number of a {kind}. Give the number alone.",
                repeated(given)
            )
        });
    }
    let ([server, whose, which], none) = match project.forge() {
        Forge::GitHub => (
            ["GITHUB_SERVER_URL", "GITHUB_REPOSITORY", "GITHUB_REF"],
            "GITHUB_REF is not refs/pull/<number>/merge",
        ),
        Forge::GitLab => (
            [
                "CI_SERVER_HOST",
                "CI_MERGE_REQUEST_PROJECT_PATH",
                "CI_MERGE_REQUEST_IID",
            ],
            "CI_MERGE_REQUEST_IID has none",
        ),
    };
    let [server, whose, which] = [server, whose, which].map(|name| machine.env(name));
    let pipeline = Pipeline {
        server: server.as_deref(),
        project: whose.as_deref(),
        number: which.as_deref(),
    };
    project.number_in(&pipeline).map_err(|why| match why {
        NoNumber::None => format!(
            "it is not known which {kind} is meant: no number was given, and {none}, as it is in the pipeline of one. Give the number."
        ),
        NoNumber::OfAnotherProject => format!(
            "it is not known which {kind} of {project} is meant: no number was given, and the {kind} of this pipeline is one of another project, or the pipeline does not say of which. Give the number."
        ),
    })
}

struct Run<'a, M> {
    questions: Questions<'a, M>,
    layout: &'a Layout,
    request: u64,
    /// How many sessions of the commits this clone holds back.
    held: usize,
    /// Whether the ledger has a class of records that this version does not know.
    has_unknown_classes: bool,
}

impl<M: Machine> Run<'_, M> {
    fn forge(&self) -> Forge {
        self.questions.project.forge()
    }

    fn host(&self) -> &str {
        self.questions.project.host()
    }

    /// The account that the login or the token is of. Without it nothing says which comment is gitregister's own.
    fn account(&mut self) -> Result<u64, String> {
        let answer = self.questions.get(ACCOUNT)?;
        let mut status = answer.status;
        if status == 200
            && let Ok(account) = read_account(&answer.body)
        {
            return Ok(account);
        }
        let mut asked = format!("'{ACCOUNT}'");
        if self.forge() == Forge::GitHub {
            // The token of an app, such as that of a pipeline, is refused the first question.
            let answer = self.ask(Method::Post, GRAPHQL, VIEWER);
            let answer = answer.map_err(|why| format!("{why} Nothing was written."))?;
            if answer.status == 200
                && let Ok(account) = read_viewer(&answer.body)
            {
                return Ok(account);
            }
            status = answer.status;
            asked.push_str(" and for the 'viewer' of its GraphQL");
        }
        Err(format!(
            "{} does not say whose the login or token is, so nothing says which comment is gitregister's, and nothing was written. It was asked for {asked}, and the last answer had status {status}. Check that the login or token is valid and may read its own account.",
            self.host()
        ))
    }

    fn ask(&mut self, method: Method, question: &str, body: &str) -> Result<Answer, String> {
        let project = self.questions.project;
        let answer = ask(self.questions.machine, project, method, question, body);
        answer.map_err(|error| format!("{error}."))
    }

    /// One page of the comments of the request.
    fn comments(&mut self, page: usize) -> Result<Vec<Comment>, String> {
        let project = self.questions.project;
        let answer = self
            .questions
            .get(&project.comments_of(self.request, page))?;
        if answer.status == 404 {
            return Err(self.no_request());
        }
        self.questions.expect_done(&answer)?;
        let comments = read_comments(self.forge(), &answer.body);
        comments.map_err(|NotUnderstood| self.questions.odd())
    }

    fn no_request(&self) -> String {
        format!(
            "{} shows no {} {} of {} to this login or token. Check the number and the remote, and that the login or token may read the project.",
            self.host(),
            kind(self.forge()),
            self.request,
            self.questions.project.path()
        )
    }

    /// The text for the commits that the request has now, by the ledger as it is now.
    fn text(&mut self) -> Result<Made, String> {
        let (commits, is_cut) = self.commits()?;
        let (machine, program) = (&mut *self.questions.machine, self.questions.program);
        let of_store = |error| advice::of_store(&error, program);
        let head = open(machine, self.layout).ledger_head();
        let head = head.map_err(of_store)?;
        let ids: Vec<CommitId> = commits.iter().map(|one| one.id.clone()).collect();
        let named = commits.iter().flat_map(|one| &one.said.sessions);
        let mut keys: BTreeSet<SessionKey> = named.cloned().collect();
        let mut ledger = Ledger::new();
        if let Some(head) = &head {
            let mut store = open(machine, self.layout);
            let mut sessions = store.sessions_named_by(head, &ids).map_err(of_store)?;
            sessions.extend(keys.iter().map(|key| key.id().clone()));
            let sessions: Vec<SessionId> = sessions.into_iter().collect();
            let part = store.read_ledger_part(head, &ids, &sessions);
            let part = part.map_err(of_store)?;
            self.has_unknown_classes = part.has_unknown_classes;
            ledger = part.ledger;
        }
        for id in &ids {
            let pairs = ledger.pairs_of_commit(id);
            keys.extend(pairs.iter().map(|pair| pair.session().clone()));
        }
        let held = private::held(machine, self.layout, head.as_ref(), &keys, program)?;
        self.held = held.len();
        Ok(comment(&Facts {
            forge: self.forge(),
            ledger: &ledger,
            commits: &commits,
            is_cut,
            held: &held,
        }))
    }

    /// The commits of the request, each once, and whether it has more than the forge lists.
    fn commits(&mut self) -> Result<(Vec<Listed>, bool), String> {
        let (project, forge, request) = (self.questions.project, self.forge(), self.request);
        let count = match forge {
            // Its list has 250 at most. It is asked before the list, which then cannot seem cut by a push in between.
            Forge::GitHub => {
                let answer = self.questions.get(&project.request(request))?;
                if answer.status == 404 {
                    return Err(self.no_request());
                }
                self.questions.expect_done(&answer)?;
                let count = read_commit_count(&answer.body);
                count.map_err(|NotUnderstood| self.questions.odd())?
            }
            Forge::GitLab => 0,
        };
        let digits = match self.layout.object_format {
            ObjectFormat::Sha1 => 40,
            ObjectFormat::Sha256 => 64,
        };
        let question = |page| project.commits_of(request, page);
        let read = |answer: &[u8]| read_listed(forge, answer, digits);
        let List::Items { items, is_cut } = self.questions.list(question, &[404], read)? else {
            return Err(self.no_request());
        };
        let mut seen = BTreeSet::new();
        let mut commits = items;
        commits.retain(|one| seen.insert(one.id.clone()));
        let is_cut = is_cut || count > commits.len() as u64;
        Ok((commits, is_cut))
    }

    /// Sends a write, once, and goes on when its answer shows that it was done.
    fn send(&mut self, sending: Sending) -> Result<Next, String> {
        let project = self.questions.project;
        let body = sent(sending.body());
        let (method, question, body, what) = match sending.write() {
            Write::Create => {
                let question = project.new_comment(self.request);
                (Method::Post, question, body.as_str(), "create the comment")
            }
            Write::Replace(id) => {
                let method = match self.forge() {
                    Forge::GitHub => Method::Patch,
                    Forge::GitLab => Method::Put,
                };
                let question = project.comment(self.request, id);
                (method, question, body.as_str(), "replace the comment")
            }
            Write::Remove(id) => {
                let question = project.comment(self.request, id);
                let what = "delete a further comment of its own";
                (Method::Delete, question, "", what)
            }
        };
        let answer = self.ask(method, &question, body).map_err(|why| {
            format!(
                "{why} That was the answer to the request to {what}. Whether it was done is not known, and it is not sent again: run the command again, which looks first at what is there."
            )
        })?;
        let status = answer.status;
        sending.answered(status, &answer.body).map_err(|NotDone| {
            let why = match status {
                401 | 403 => " Check that the login or token is valid and may write comments there, and that it did not ask too often.",
                429 => " It was asked too often.",
                _ => "",
            };
            format!(
                "{} answered the request to {what} with status {status}, and not as it answers one that it did.{why} It is not sent again: run the command again, which looks first at what is there.",
                self.host()
            )
        })
    }

    fn stopped(&self, stop: Stop) -> String {
        let (forge, kind) = (self.forge(), kind(self.forge()));
        match stop {
            Stop::TooLong => format!(
                "{} {} has {} comments or more on {}, and no more are read. So nothing says whether gitregister's own is among them, and nothing was written.",
                kind,
                self.request,
                digits((MAX_PAGES * PAGE) as u64),
                name(forge)
            ),
            Stop::StillListed => format!(
                "{} answers the request to replace the comment on {kind} {} that there is no such comment, and still lists it. A login or token without the right to change the comment gets that answer, too. Check that right, and run the command again.",
                self.host(),
                self.request
            ),
            Stop::TooOften => format!(
                "the comment on {kind} {} went away each time that it was looked for, so somebody else changes it at the same time. Run the command again.",
                self.request
            ),
        }
    }
}
