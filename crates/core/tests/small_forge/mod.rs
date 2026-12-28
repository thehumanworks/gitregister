//! A small forge with the steps and the faults of the model `verification/models/comment/Comment.tla`: writes that land at
//! once, late or never, runs that step in between, a person who edits, takes over, deletes or copies, pages that are cut
//! before a comment is left out of them, a list that lags, a push, ledgers that grow apart, and a session that a clone holds
//! back. The promises about a single write are checked at every one.

pub mod texts;

use std::collections::BTreeMap;

use register_core::forge::comments::Comment;
use register_core::forge::keeping::{Action, Bounds, End, Next, Page, Stop, Write, begin};
use register_core::forge::mark::{is_equal, is_marked};

use texts::{Knows, LISTS, ORDINARY, Ours, Records, Text, VOID, edited, made, own, with};

/// The account that the clones write with, and that of somebody else, who runs gitregister too.
pub const ME: u64 = 41;
pub const OTHER: u64 = 42;
pub const CLONES: usize = 3;

/// The last clone has an account of its own.
pub fn account(clone: usize) -> u64 {
    if clone + 1 < CLONES { ME } else { OTHER }
}

/// A comment on the forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    pub by: u64,
    pub is_system: bool,
    pub body: String,
    /// Whether the accounts may not read it. It has its place on a page all the same.
    pub is_hidden: bool,
    /// Whether it ever had the first line.
    was_marked: bool,
}

pub fn posted(by: u64, body: String) -> Posted {
    Posted {
        by,
        is_system: false,
        is_hidden: false,
        was_marked: is_marked(&body),
        body,
    }
}

pub fn hidden() -> Posted {
    Posted {
        is_hidden: true,
        ..posted(7, "not for everybody".to_string())
    }
}

/// A run of the command, and what only the test knows of it.
#[derive(Debug, Clone)]
pub struct Running {
    pub next: Next,
    creates: usize,
    created: Option<u64>,
    /// What the last page that showed a comment said of it: its text, or none when it was not ours. Then what the run wrote.
    seen: BTreeMap<u64, Option<String>>,
    /// What it knew when it made its text.
    knows: Knows,
    /// Whether it replaced a text for the sake of something that only it has.
    took_off: bool,
    /// Whether there was nothing new for it at any moment since it began.
    has_nothing_new: bool,
}

/// A write that its run gave up on.
#[derive(Debug, Clone)]
pub struct Late {
    by: u64,
    write: Write,
    body: String,
}

/// Which steps a sequence may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct World {
    /// Whether things go wrong: what `trouble` counts in the model.
    pub trouble: bool,
    /// Whether runs of one account can be at work at once.
    pub overlap: bool,
    /// Whether there is a session that a clone can hold back, and a remote that clones share with.
    pub holds: bool,
    /// Whether a commit can leave the request.
    pub loses: bool,
}

pub struct Field {
    world: World,
    /// How many comments a page has.
    pub page: usize,
    /// Whether an answer says if there is a next page. Without that a page is full or the last.
    pub says_next: bool,
    is_named: bool,
    /// The ID of a comment is its place, from 1.
    pub comments: Vec<Option<Posted>>,
    /// Which commits the request has, as the number of the list.
    pub list: usize,
    pub records: [Records; CLONES],
    pub shared: Records,
    pub holds: [bool; CLONES],
    pub runs: [Option<Running>; CLONES],
    pub late: Vec<Late>,
    /// The clones and texts of the runs that ended well.
    pub ended: Vec<(usize, Text)>,
    /// The clones that took a text off for the sake of something that only they have, with the number of runs that had ended by
    /// then and the records that the clone had.
    pub taken_off: Vec<(usize, usize, Records)>,
    /// The accounts of runs that left a second comment for its newer text.
    pub left_two: Vec<u64>,
    /// How many writes the forge has performed.
    pub writes: usize,
}

impl Field {
    pub fn new(world: World, choice: u64) -> Field {
        let says_next = choice >> 12 & 3 != 0;
        let is_named = world.holds && choice >> 14 & 1 == 1;
        let mut comments = vec![Some(posted(ME, "a comment of a person".to_string()))];
        if choice & 1 == 1 {
            let old = made(1, with(0)).body;
            comments.push(Some(posted(OTHER, old.clone())));
            comments.push(Some(Posted {
                is_system: true,
                ..posted(ME, old)
            }));
        }
        if says_next {
            comments.extend((0..choice >> 16 & 3).map(|_| Some(hidden())));
        }
        let any = |clone: usize| (choice >> (20 + 13 * clone)) as Records & own(clone);
        let mut field = Field {
            world,
            page: 1 + (choice >> 1) as usize % 3,
            says_next,
            is_named,
            comments,
            list: 1,
            records: [0, 1, 2].map(any),
            shared: 0,
            holds: [false; CLONES],
            runs: [None, None, None],
            late: Vec::new(),
            ended: Vec::new(),
            taken_off: Vec::new(),
            left_two: Vec::new(),
            writes: 0,
        };
        if !world.holds {
            field.records = field.records.map(|records| records & ORDINARY);
        }
        field
    }

    pub fn bounds(&self) -> Bounds {
        Bounds {
            page: self.page,
            pages: 1_000,
            ..Bounds::OF_A_RUN
        }
    }

    pub fn knows(&self, clone: usize) -> Knows {
        Knows {
            records: self.records[clone],
            holds: self.holds[clone],
            shared: self.shared,
            is_named: self.is_named,
        }
    }

    /// Puts a comment at the end of the list and gives its ID.
    pub fn post(&mut self, one: Posted) -> u64 {
        self.comments.push(Some(one));
        self.comments.len() as u64
    }

    /// The comments of an account that begin with the first line, by ID.
    pub fn ours(&self, account: u64) -> Ours<'_> {
        let comments = self.comments.iter().enumerate();
        let ours = comments.filter_map(|(at, one)| {
            let one = one.as_ref()?;
            let is_ours = one.by == account && !one.is_system && is_marked(&one.body);
            is_ours.then_some((at as u64 + 1, one.body.as_str()))
        });
        ours.collect()
    }

    /// What the comments of an account say, by ID.
    pub fn texts(&self, account: u64) -> BTreeMap<u64, Text> {
        let ours = self.ours(account).into_iter();
        ours.map(|(id, body)| (id, Text::read(body))).collect()
    }

    /// A page of the list, as the forge gives it at this moment, or as it was before the comment `before` was there. The pages
    /// are cut first, and then what nobody here may read is left out.
    pub fn page(&self, page: usize, before: Option<u64>) -> Page {
        let there = self.comments.iter().enumerate();
        let there = there.filter_map(|(at, one)| Some((at as u64 + 1, one.as_ref()?)));
        let there: Vec<(u64, &Posted)> = there
            .filter(|(id, _)| before.is_none_or(|before| *id < before))
            .collect();
        let on_it = there.iter().skip((page - 1) * self.page).take(self.page);
        let readable = on_it.filter(|(_, one)| !one.is_hidden);
        let comments = readable.map(|(id, one)| Comment {
            id: *id,
            author: Some(one.by),
            is_system: one.is_system,
            body: one.body.clone(),
        });
        Page {
            comments: comments.collect(),
            has_next: self.says_next.then_some(page * self.page < there.len()),
        }
    }

    /// What the forge does with a write, and what it answers.
    pub fn perform(&mut self, by: u64, write: Write, body: &str) -> (u16, String) {
        self.writes += 1;
        match write {
            Write::Create => {
                let id = self.post(posted(by, body.to_string()));
                (201, format!(r#"{{"id":{id}}}"#))
            }
            Write::Replace(id) => match &mut self.comments[id as usize - 1] {
                Some(one) => {
                    one.body = body.to_string();
                    (200, format!(r#"{{"id":{id}}}"#))
                }
                None => (404, r#"{"message":"Not Found"}"#.to_string()),
            },
            Write::Remove(id) => match self.comments[id as usize - 1].take() {
                Some(_) => (204, String::new()),
                None => (404, r#"{"message":"Not Found"}"#.to_string()),
            },
        }
    }

    pub fn begins(&mut self, clone: usize) {
        let mine = account(clone);
        let is_busy = (0..CLONES).any(|one| account(one) == mine && self.runs[one].is_some());
        if self.runs[clone].is_some() || (is_busy && !self.world.overlap) {
            return;
        }
        self.runs[clone] = Some(Running {
            next: begin(mine, self.bounds()),
            creates: 0,
            created: None,
            seen: BTreeMap::new(),
            knows: with(0),
            took_off: false,
            has_nothing_new: true,
        });
        self.look_again();
    }

    /// A comment of the account of a clone, by any number.
    pub fn one_of_ours(&self, clone: usize, pick: usize) -> Option<u64> {
        let ours = self.ours(account(clone));
        let place = pick % ours.len().max(1);
        ours.into_keys().nth(place)
    }

    /// The comment that the run of a clone has created, when it is the last one of its account.
    pub fn just_created(&self, clone: usize) -> Option<u64> {
        let created = self.runs[clone].as_ref()?.created;
        let last = self.ours(account(clone)).into_keys().last();
        created.filter(|_| created == last)
    }

    /// The next step of a run. A page comes from the list as it was before the comment `before` was there.
    pub fn steps(&mut self, clone: usize, before: Option<u64>) {
        let mine = account(clone);
        let Some(mut run) = self.runs[clone].take() else {
            return;
        };
        run.next = match run.next.clone() {
            Next::Read(reading) => {
                run.has_nothing_new &= before.is_none();
                let page = self.page(reading.page(), before);
                for one in &page.comments {
                    let is_ours =
                        one.author == Some(mine) && !one.is_system && is_marked(&one.body);
                    if is_ours {
                        run.seen.insert(one.id, Some(one.body.clone()));
                    } else if let Some(said) = run.seen.get_mut(&one.id) {
                        *said = None;
                    }
                }
                reading.read(page)
            }
            Next::Make(making) => {
                run.knows = self.knows(clone);
                making.made(made(self.list, run.knows))
            }
            Next::Send(sending) => {
                let (write, body) = (sending.write(), sending.body().to_string());
                if self.judge(&mut run, mine, write, &body) {
                    let took_off = (clone, self.ended.len(), run.knows.records);
                    self.taken_off.push(took_off);
                }
                let (status, answer) = self.perform(mine, write, &body);
                if write == Write::Create {
                    run.created = Some(self.comments.len() as u64);
                }
                match write {
                    Write::Create => run.seen.insert(self.comments.len() as u64, Some(body)),
                    Write::Replace(id) if status == 200 => run.seen.insert(id, Some(body)),
                    Write::Replace(id) | Write::Remove(id) => run.seen.remove(&id),
                };
                sending.answered(status, answer.as_bytes()).unwrap()
            }
            Next::End(_) | Next::Stop(_) => panic!("it has ended"),
        };
        match &run.next {
            Next::End(end) => self.ends(clone, &run, end),
            Next::Stop(stop) => {
                assert_eq!(*stop, Stop::TooOften);
                assert!(self.world.trouble || self.world.overlap);
            }
            _ => self.runs[clone] = Some(run),
        }
    }

    /// A run ends and has nothing on its way.
    fn ends(&mut self, clone: usize, run: &Running, end: &End) {
        let knows_of_one = run.seen.values().any(Option::is_some);
        assert!(run.creates > 0 || knows_of_one, "ReportedIsThere");
        self.ended.push((clone, Text::read(&end.made.body)));
        if !end.stay.is_empty() {
            // Nothing is replaced beside a newer text but one that has to go, and the run may have created that one itself.
            assert!(end.action == Action::Left || run.took_off, "{end:?}");
            self.left_two.push(account(clone));
        }
    }

    /// The promises that hold for each write. True when it takes off a text that has to go.
    fn judge(&self, run: &mut Running, mine: u64, write: Write, body: &str) -> bool {
        assert!(!run.has_nothing_new, "UnchangedSendsNothing");
        let own = Text::read(body);
        let has_to_go = |there: Text| there.shows() & run.knows.alone() != 0;
        let (Write::Replace(id) | Write::Remove(id)) = write else {
            run.creates += 1;
            assert_eq!(run.creates, 1, "ARunCreatesOnce");
            return false;
        };
        // A person can have made it theirs since the last page that showed it, and no page has said so.
        let Some(Some(there)) = run.seen.get(&id) else {
            panic!("OnlyOursIsReplaced");
        };
        if let Some(there) = &self.comments[id as usize - 1] {
            let is_ours = there.by == mine && !there.is_system && there.was_marked;
            assert!(is_ours, "OnlyOursIsReplaced");
        }
        let there = Text::read(there);
        let is_as_new = |one: Text| {
            one.list > there.list || (one.list == there.list && one.number() >= there.number())
        };
        let is_safe = if let Write::Replace(_) = write {
            run.took_off |= has_to_go(there);
            there.list != own.list || there.number() < own.number()
        } else {
            let others = run.seen.iter().filter(|(other, _)| **other != id);
            let others = others.filter_map(|(_, said)| said.as_deref().map(Text::read));
            others.into_iter().any(is_as_new)
        };
        assert!(
            is_safe || has_to_go(there),
            "ANewerTextIsLeft: {there:?} {own:?}"
        );
        has_to_go(there)
    }

    /// Ends a run without an answer to its request.
    fn is_cut_short(&mut self, clone: usize) {
        if let Some(run) = self.runs[clone].take()
            && let Next::Send(sending) = run.next
        {
            self.late.push(Late {
                by: account(clone),
                write: sending.write(),
                body: sending.body().to_string(),
            });
            assert!(sending.answered(502, b"").is_err());
        }
    }

    /// A clone comes to one more record.
    pub fn grows(&mut self, clone: usize, pick: usize) {
        let records = self.records[clone];
        let mut can = own(clone);
        if !self.world.holds {
            can &= ORDINARY;
        }
        if records & texts::LINKS == 0 {
            can &= !VOID;
        }
        let missing: Vec<u32> = (0..16)
            .filter(|bit| can & !records & 1 << bit != 0)
            .collect();
        if let Some(bit) = missing.get(pick % missing.len().max(1)) {
            self.records[clone] |= 1 << bit;
        }
    }

    /// `sync`: what the remote has comes, and what may go goes.
    fn syncs(&mut self, clone: usize) {
        self.records[clone] |= self.shared;
        self.shared |= self.knows(clone).sends();
    }

    pub fn one_step(&mut self, choice: u64) {
        let what = choice % if self.world.trouble { 28 } else { 18 };
        let pick = (choice >> 16) as usize;
        let clone = pick % CLONES;
        let more = pick / CLONES;
        match what {
            0..=1 => self.begins(clone),
            2..=11 => self.steps(clone, None),
            12 => {
                let last = if self.world.loses { LISTS } else { 2 };
                self.list = last.min(self.list + 1 + more % 2);
            }
            13 => self.grows(clone, more),
            // Somebody else's comment comes or goes, and the pages move.
            14 => {
                let is_hidden = self.says_next && more.is_multiple_of(2);
                let one = match is_hidden {
                    true => hidden(),
                    false => posted(7, "x".to_string()),
                };
                self.post(one);
            }
            15 => {
                let is_strange = |one: &Option<Posted>| one.as_ref().is_some_and(|one| one.by == 7);
                let strange = self.comments.iter().position(is_strange);
                if let Some(at) = strange {
                    self.comments[at] = None;
                }
            }
            16 if self.world.holds => self.syncs(clone),
            17 if self.world.holds && clone + 1 < CLONES => self.holds[clone] = true,
            18..=19 => self.is_cut_short(clone),
            20 => self.steps(clone, self.one_of_ours(clone, more)),
            21..=22 if !self.late.is_empty() => {
                let late = self.late.remove(pick % self.late.len());
                if what == 21 {
                    self.perform(late.by, late.write, &late.body);
                }
            }
            23..=26 => {
                let ours = self.ours(account(clone));
                let ours: Vec<(u64, String)> = ours
                    .into_iter()
                    .map(|(id, body)| (id, body.to_string()))
                    .collect();
                let ours = ours.get(more % ours.len().max(1));
                let any = 1 + more as u64 / 7 % self.comments.len() as u64;
                match (what, ours) {
                    (23, Some((id, body))) => {
                        self.changes(*id, Some(edited(body, more / 7)));
                    }
                    (24, Some((id, _))) => self.changes(*id, Some("mine now".to_string())),
                    (25, Some((id, _))) => self.changes(*id, None),
                    (26, _) => self.changes(any, None),
                    _ => {}
                }
            }
            27 => {
                let body = edited(&made(self.list, self.knows(clone)).body, more);
                self.post(posted(account(clone), body));
            }
            _ => {}
        }
        self.look_again();
    }

    /// A person changes a comment, or deletes it.
    pub fn changes(&mut self, id: u64, body: Option<String>) {
        let place = &mut self.comments[id as usize - 1];
        match (place.as_mut(), body) {
            (Some(one), Some(body)) => one.body = body,
            _ => *place = None,
        }
    }

    /// Notes for each run whether there is still nothing new for it.
    pub fn look_again(&mut self) {
        for clone in 0..CLONES {
            let ours = self.ours(account(clone));
            let own = made(self.list, self.knows(clone)).body;
            let is_so = ours.len() == 1 && ours.values().all(|body| is_equal(body, &own));
            if let Some(run) = &mut self.runs[clone] {
                run.has_nothing_new &= is_so;
            }
        }
    }

    /// Lets every run that is at work come to its end.
    pub fn finish(&mut self) {
        for turn in 0..10_000 {
            if self.runs.iter().all(Option::is_none) {
                return;
            }
            self.steps(turn % CLONES, None);
            self.look_again();
        }
        panic!("EveryRunEnds");
    }

    /// One run of a clone with nobody beside it, and how it ended.
    pub fn runs_alone(&mut self, clone: usize) -> End {
        let knows = self.knows(clone);
        self.runs_with(account(clone), knows)
    }

    pub fn runs_with(&mut self, account: u64, knows: Knows) -> End {
        let mut next = begin(account, self.bounds());
        loop {
            next = match next {
                Next::Read(reading) => {
                    let page = self.page(reading.page(), None);
                    reading.read(page)
                }
                Next::Make(making) => making.made(made(self.list, knows)),
                Next::Send(sending) => {
                    let (write, body) = (sending.write(), sending.body().to_string());
                    let (status, answer) = self.perform(account, write, &body);
                    sending.answered(status, answer.as_bytes()).unwrap()
                }
                Next::End(end) => return end,
                Next::Stop(stop) => panic!("{stop:?}"),
            };
        }
    }
}
