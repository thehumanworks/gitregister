//! What a run of `forge comment` sends next (ARCHITECTURE section 5.11, "The protocol"; model `verification/models/comment`).
//!
//! The forge has no lock, and another run can come in between any two requests. The rules here are those under which the
//! model has one comment and the newest text when the runs have ended. Each state of a run is a type that takes only the
//! answer it waits for, so the caller does nothing but send what it says and give the answer back. A run that gets no answer,
//! or one that is refused, is dropped by the caller; nothing is sent twice.

use std::collections::BTreeMap;

use super::comments::{Comment, read_comment};
use super::mark::{Mark, Stamp, is_equal, is_marked};
use super::question::{MAX_PAGES, PAGE};

/// How far one run goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// How many comments a page has. One with fewer is the last.
    pub page: usize,
    /// The most pages of comments that are read.
    pub pages: usize,
    /// How often the comments are listed at most.
    pub listings: usize,
}

impl Bounds {
    /// Those of the command.
    pub const OF_A_RUN: Bounds = Bounds {
        page: PAGE,
        pages: MAX_PAGES,
        listings: 5,
    };
}

/// What there is to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// To ask for a page of the comments.
    Read(Reading),
    /// To ask for the commits of the request and make the text.
    Make(Making),
    /// To send a write.
    Send(Sending),
    /// Nothing: the run has ended.
    End(End),
    /// Nothing: the run cannot come to an end that is right.
    Stop(Stop),
}

/// Why a run stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The list of comments has more pages than are read.
    TooLong,
    /// The comment went away each time that it was listed.
    TooOften,
    /// The forge says that there is no such comment, and lists it.
    StillListed,
}

/// The text of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub body: String,
    /// What it was made from, as its second line has it.
    pub stamp: Stamp,
}

/// What a run did with the comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Created,
    Replaced,
    /// It had the same text.
    Unchanged,
    /// Its text was made from more records, or by a newer version.
    Left,
}

/// The comment of its own that a run found and kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: u64,
    /// What it said before the run.
    pub mark: Mark,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub action: Action,
    /// The comment that was there. None when the run created the one that stays.
    pub found: Option<Found>,
    /// How many others of its own it deleted.
    pub deleted: u64,
    /// How many others it was to delete of which the forge said that there is no such comment.
    pub not_there: u64,
    /// Whether the forge lists the comment that the run created. True when it created none.
    pub is_listed: bool,
    pub made: Made,
}

/// What a run knows from its beginning to its end.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    /// The account that it writes with.
    account: u64,
    bounds: Bounds,
    /// The comment that it created. It creates one at most.
    created: Option<u64>,
    listings: usize,
    /// The comment whose text it could not replace, because the forge said that there is no such comment. These three are for
    /// the words at the end and decide nothing.
    refused: Option<u64>,
    is_listed: bool,
    not_there: u64,
    deleted: u64,
}

/// The comments of its own that a run knows of, by their IDs, with their texts.
type Own = BTreeMap<u64, String>;

/// The start of a run that writes with this account.
pub fn begin(account: u64, bounds: Bounds) -> Next {
    let run = Run {
        account,
        bounds,
        created: None,
        listings: 0,
        refused: None,
        is_listed: false,
        not_there: 0,
        deleted: 0,
    };
    run.look(Own::new())
}

impl Run {
    /// Lists the comments, once more when that was done before. `own` are those that count also when the list does not show
    /// them.
    fn look(mut self, own: Own) -> Next {
        if self.listings >= self.bounds.listings {
            return Next::Stop(Stop::TooOften);
        }
        self.listings = self.listings.saturating_add(1);
        self.is_listed = false;
        Next::Read(Reading {
            run: self,
            own,
            page: 1,
            goes_back: false,
        })
    }
}

/// A run that reads the comments, from the first to the last page to learn how many there are, and then from the last to the
/// first. A comment that is deleted meanwhile moves the later ones towards the first page, so on the way back none is missed
/// that stays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    run: Run,
    own: Own,
    page: usize,
    goes_back: bool,
}

impl Reading {
    /// The page to ask for. The first is 1.
    pub fn page(&self) -> usize {
        self.page
    }

    /// Goes on with the comments of that page.
    pub fn read(mut self, comments: Vec<Comment>) -> Next {
        if !self.goes_back {
            if comments.len() >= self.run.bounds.page {
                if self.page >= self.run.bounds.pages {
                    return Next::Stop(Stop::TooLong);
                }
                self.page = self.page.saturating_add(1);
                return Next::Read(self);
            }
            self.goes_back = true;
            if self.page > 1 {
                return Next::Read(self);
            }
        }
        for comment in comments {
            self.run.is_listed |= self.run.created == Some(comment.id);
            // The forge writes comments of its own in the name of whoever did what they are about.
            let is_own = !comment.is_system && comment.author == Some(self.run.account);
            if is_own && is_marked(&comment.body) {
                self.own.insert(comment.id, comment.body);
            }
        }
        if self.page > 1 {
            self.page = self.page.saturating_sub(1);
            return Next::Read(self);
        }
        Next::Make(Making {
            run: self.run,
            own: self.own,
        })
    }
}

/// A run that has read the comments. The commits are asked for after them: a text that was read before cannot be about a
/// later list of commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Making {
    run: Run,
    own: Own,
}

impl Making {
    /// Goes on with the text: creates a comment when there is none of its own, or else keeps the one with the smallest ID,
    /// replaces its text if this one says something newer, and deletes the others.
    pub fn made(self, made: Made) -> Next {
        let Making { run, own } = self;
        let mut own = own.into_iter();
        let (found, action, write) = match own.next() {
            None => {
                // Somebody may have deleted the one that it created.
                let write = run.created.is_none().then_some(Write::Create);
                (None, Action::Created, write)
            }
            Some((id, text)) => {
                let mark = Mark::read(&text);
                let (action, write) = if is_equal(&text, &made.body) {
                    (Action::Unchanged, None)
                } else if mark.is_newer_than(&made.stamp) {
                    (Action::Left, None)
                } else {
                    (Action::Replaced, Some(Write::Replace(id)))
                };
                (Some(Found { id, mark }), action, write)
            }
        };
        let decided = Decided {
            run,
            made,
            found,
            action,
            others: own.map(|(id, _)| id).collect(),
        };
        match write {
            Some(write) => decided.send(write),
            None => decided.remove(),
        }
    }
}

/// A run that has decided what becomes of the comments that it read.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Decided {
    run: Run,
    made: Made,
    /// The comment that is kept. None when there was none of its own.
    found: Option<Found>,
    action: Action,
    /// Those of its own that are still to be deleted, by ID.
    others: Vec<u64>,
}

impl Decided {
    fn send(self, write: Write) -> Next {
        Next::Send(Sending {
            decided: self,
            write,
        })
    }

    /// Deletes the next of the others, or ends.
    fn remove(mut self) -> Next {
        if self.others.is_empty() {
            return self.end();
        }
        let id = self.others.remove(0);
        self.send(Write::Remove(id))
    }

    fn end(self) -> Next {
        Next::End(self.ended())
    }

    fn ended(self) -> End {
        let own = self.run.created;
        // The comment that the run created is listed as well. What another run made of it meanwhile is worth saying.
        let is_own = self.found.as_ref().is_none_or(|one| own == Some(one.id));
        let (action, found) = match self.action {
            Action::Left => (Action::Left, self.found),
            _ if is_own => (Action::Created, None),
            action => (action, self.found),
        };
        End {
            action,
            found,
            deleted: self.run.deleted,
            not_there: self.run.not_there,
            is_listed: self.run.is_listed || own.is_none(),
            made: self.made,
        }
    }
}

/// A write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Write {
    /// A new comment with the text of the run.
    Create,
    /// The text of the run in the place of what the comment with this ID says.
    Replace(u64),
    Remove(u64),
}

/// A run whose write is on its way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sending {
    decided: Decided,
    write: Write,
}

/// The answer to a write does not show that it was done. Whether it was is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotDone;

/// The status for a comment that was deleted.
const DELETED: u16 = 204;

/// The status for a comment that is not there.
const NOT_THERE: u16 = 404;

impl Sending {
    pub fn write(&self) -> Write {
        self.write
    }

    /// The text of the run.
    pub fn body(&self) -> &str {
        &self.decided.made.body
    }

    /// Goes on with the answer of the forge to the write. It counts only when it names the comment, or for a deletion has the
    /// status for one: a program can end well after a refusal and print no status, which then looks like 200.
    pub fn answered(self, status: u16, answer: &[u8]) -> Result<Next, NotDone> {
        let Sending { mut decided, write } = self;
        let named = read_comment(answer).ok();
        let named = named.filter(|_| (200..300).contains(&status));
        match write {
            Write::Create => {
                let id = named.ok_or(NotDone)?;
                decided.run.created = Some(id);
                // It counts also when the next list does not show it yet.
                Ok(decided.run.look(Own::from([(id, decided.made.body)])))
            }
            Write::Replace(id) if status == NOT_THERE => {
                let was_refused = decided.run.refused.replace(id) == Some(id);
                Ok(match decided.run.look(Own::new()) {
                    Next::Stop(Stop::TooOften) if was_refused => Next::Stop(Stop::StillListed),
                    next => next,
                })
            }
            Write::Replace(id) if named == Some(id) => Ok(decided.remove()),
            Write::Remove(_) if status == DELETED => {
                decided.run.deleted = decided.run.deleted.saturating_add(1);
                Ok(decided.remove())
            }
            // Somebody else was faster, or a right is missing.
            Write::Remove(_) if status == NOT_THERE => {
                decided.run.not_there = decided.run.not_there.saturating_add(1);
                Ok(decided.remove())
            }
            Write::Replace(_) | Write::Remove(_) => Err(NotDone),
        }
    }

    /// How the run would end if every write were done and nobody else were there.
    pub fn outlook(self) -> End {
        let is_one = matches!(self.write, Write::Remove(_));
        let left = self.decided.others.len().saturating_add(is_one.into());
        let mut end = self.decided.ended();
        end.deleted = u64::try_from(left).unwrap_or(u64::MAX);
        end
    }
}
