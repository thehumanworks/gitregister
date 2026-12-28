//! `forge comment`: one comment on a pull or merge request with the sessions of its commits (REQ-FORGE-001, REQ-FORGE-002).
//!
//! What is sent next is decided by `register_core::forge::keeping` alone. Here is only what asks the forge, reads the ledger
//! and gives the answers back. A write is sent once, whatever comes back.

mod known;
mod page;
mod private;

use std::collections::BTreeSet;

use register_core::forge::comments::{
    ACCOUNT, GRAPHQL, Listed, NoNumber, Pipeline, VIEWER, read_account, read_comments,
    read_commit_count, read_listed, read_viewer, request_number, sent,
};
use register_core::forge::held::Holding;
use register_core::forge::keeping::{
    Bounds, End, Landed, Made, Next, NotDone, Page, Sending, Stop, Write, begin,
};
use register_core::forge::question::{MAX_PAGES, NotUnderstood, PAGE};
use register_core::forge::shown::Named;
use register_core::forge::{Project, name};
use register_core::record::Forge;
use register_host::forge::{Answer, Method, ask};
use register_host::{Layout, ObjectFormat};
use register_render::comment::{Facts, comment};

use super::ask::{List, Questions};
use super::gitlab_of_pipeline;
use crate::machine::Machine;
use crate::words::{digits, repeated, things};

use known::known;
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
        has_unknown_classes: false,
        written: Written::default(),
    };
    let end = run.finish(asked.is_dry);
    let end = end.map_err(|why| match run.did_before() {
        Some(did) => format!("{why} {did}"),
        None => why,
    })?;
    Ok(Done {
        project: project.clone(),
        request,
        end,
        remote: remote.to_string(),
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
    let ([whose, which], none) = match project.forge() {
        Forge::GitHub => (
            ["GITHUB_REPOSITORY", "GITHUB_REF"],
            "GITHUB_REF is not refs/pull/<number>/merge",
        ),
        Forge::GitLab => (
            ["CI_MERGE_REQUEST_PROJECT_PATH", "CI_MERGE_REQUEST_IID"],
            "CI_MERGE_REQUEST_IID has none",
        ),
    };
    let [whose, which] = [whose, which].map(|name| machine.env(name));
    let server = match project.forge() {
        Forge::GitHub => machine.env("GITHUB_SERVER_URL"),
        Forge::GitLab => gitlab_of_pipeline(machine),
    };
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
    /// Whether the ledger has a class of records that this version does not know.
    has_unknown_classes: bool,
    written: Written,
}

/// What a run did on the forge so far, as the answers have shown.
#[derive(Default)]
struct Written {
    created: Option<u64>,
    replaced: Option<u64>,
    /// How many others it deleted.
    deleted: u64,
}

impl Written {
    fn add(&mut self, landed: Landed) {
        match landed {
            Landed::Created(id) => self.created = Some(id),
            // Its own text once more is nothing new to say.
            Landed::Replaced(id) => self.replaced = Some(id).filter(|id| self.created != Some(*id)),
            // Another run was faster, so nothing is left of this one's.
            Landed::Removed(id) if self.created == Some(id) => self.created = None,
            Landed::Removed(_) => self.deleted += 1,
        }
    }
}

impl<M: Machine> Run<'_, M> {
    fn finish(&mut self, is_dry: bool) -> Result<End, String> {
        let mut next = begin(self.account()?, Bounds::OF_A_RUN);
        loop {
            next = match next {
                Next::Read(reading) => {
                    let page = self.comments(reading.page())?;
                    reading.read(page)
                }
                Next::Make(making) => {
                    let made = self.text(&making.named())?;
                    making.made(made)
                }
                Next::Send(sending) if is_dry => return Ok(sending.outlook()),
                Next::Send(sending) => self.send(sending)?,
                Next::End(end) => return Ok(end),
                Next::Stop(stop) => return Err(self.stopped(stop)),
            };
        }
    }

    /// What it did before it stopped, if anything.
    fn did_before(&self) -> Option<String> {
        let Written {
            created,
            replaced,
            deleted,
        } = self.written;
        let mut did = Vec::new();
        did.extend(created.map(|id| format!("created comment {id}")));
        did.extend(replaced.map(|id| format!("replaced the text of comment {id}")));
        if deleted > 0 {
            did.push(format!("deleted {}", things(deleted, "further comment")));
        }
        (!did.is_empty()).then(|| {
            format!(
                "Before that, this run {} on {} {}. The next run finds what is there.",
                did.join(" and "),
                kind(self.forge()),
                self.request
            )
        })
    }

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
    fn comments(&mut self, page: usize) -> Result<Page, String> {
        let project = self.questions.project;
        let answer = self
            .questions
            .get(&project.comments_of(self.request, page))?;
        if answer.status == 404 {
            return Err(self.no_request());
        }
        self.questions.expect_done(&answer)?;
        let comments = read_comments(self.forge(), &answer.body);
        Ok(Page {
            comments: comments.map_err(|NotUnderstood| self.questions.odd())?,
            has_next: answer.has_next,
        })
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

    /// The text for the commits that the request has now, by the ledger as it is now. `named` is what the comments that are there
    /// name.
    fn text(&mut self, named: &Named<'_>) -> Result<Made, String> {
        let (commits, is_cut) = self.commits()?;
        let (machine, program) = (&mut *self.questions.machine, self.questions.program);
        let known = known(machine, self.layout, &commits, named, program)?;
        self.has_unknown_classes = known.has_unknown_classes;
        Ok(comment(&Facts {
            forge: self.forge(),
            ledger: &known.ledger,
            commits: &commits,
            is_cut,
            holding: Holding {
                sessions: &known.held,
                remotes: &known.remotes,
            },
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
        if let Some(landed) = sending.landed(status, &answer.body) {
            self.written.add(landed);
        }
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
                "{} {} has {} comments or more on {}, and no more are read. So nothing says whether gitregister's own is among them, and nothing {}was written.",
                kind,
                self.request,
                digits((MAX_PAGES * PAGE) as u64),
                name(forge),
                if self.did_before().is_some() {
                    "more "
                } else {
                    ""
                }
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
