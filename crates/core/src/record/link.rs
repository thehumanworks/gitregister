//! Links and their evidence (FORMATS section 3.1).

use register_kernel::canonical::Value;
use register_kernel::limits::MAX_INT;
use register_kernel::names;

use super::RecordError;
use super::fields::{Fields, parsed, sorted, time, to_array, to_object, to_text};
use crate::ids::{CommitId, RecordId, SessionKey, Time};

/// The largest file count that evidence states; it also stands for more.
const MAX_FILES: u32 = 99_999;
/// The most voids that one link answers.
const MAX_AFTER: usize = 16;

/// What a session did for a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// The session made the commit.
    Agent,
    /// The session edited files of the commit.
    Assisted,
    /// Copied from the commit that an amend or a rebase replaced.
    Rewritten,
    /// Read from a trailer, or copied from a commit that this one stands for.
    Derived,
    /// Stated by a person.
    Manual,
}

impl LinkKind {
    const ALL: [LinkKind; 5] = [
        LinkKind::Agent,
        LinkKind::Assisted,
        LinkKind::Rewritten,
        LinkKind::Derived,
        LinkKind::Manual,
    ];

    /// The word for the kind in a record.
    pub fn as_str(self) -> &'static str {
        match self {
            LinkKind::Agent => "agent",
            LinkKind::Assisted => "assisted",
            LinkKind::Rewritten => "rewritten",
            LinkKind::Derived => "derived",
            LinkKind::Manual => "manual",
        }
    }

    fn parse(text: &str) -> Option<LinkKind> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// How Git rewrote a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rewrite {
    Amend,
    Rebase,
}

/// A forge whose pull or merge requests lead from one commit to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forge {
    GitHub,
    GitLab,
}

/// One reason for a link. FORMATS section 3.1 says what each one states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Evidence {
    /// The committing process carried the marker of this provider.
    Env(String),
    /// A shell tool call of the session made the commit.
    ToolCommit,
    /// The session edited this many paths of the commit: 1 to 99,999.
    Files(u32),
    /// The observation was made after the fact.
    Scan,
    /// The commit message names the session.
    Trailer,
    /// Copied from the origin when Git rewrote it.
    Rewrite(Rewrite),
    /// Copied from the origin through the pull or merge request of this number, 1 to 2^53 - 1.
    Forge(Forge, u64),
    /// Copied from an origin with an equivalent patch.
    PatchId,
    /// Copied from a commit of a range that the user named.
    Range,
}

impl Evidence {
    /// The tag that stands for the evidence in a record.
    pub fn tag(&self) -> String {
        match self {
            Evidence::Env(provider) => format!("env:{provider}"),
            Evidence::ToolCommit => "tool-commit".to_string(),
            Evidence::Files(count) => format!("files:{count}"),
            Evidence::Scan => "scan".to_string(),
            Evidence::Trailer => "trailer".to_string(),
            Evidence::Rewrite(Rewrite::Amend) => "rewrite:amend".to_string(),
            Evidence::Rewrite(Rewrite::Rebase) => "rewrite:rebase".to_string(),
            Evidence::Forge(Forge::GitHub, number) => format!("forge:github:{number}"),
            Evidence::Forge(Forge::GitLab, number) => format!("forge:gitlab:{number}"),
            Evidence::PatchId => "patch-id".to_string(),
            Evidence::Range => "range".to_string(),
        }
    }

    /// The evidence that `tag` stands for, if it is a valid tag.
    pub fn parse(tag: &str) -> Option<Evidence> {
        match tag {
            "tool-commit" => return Some(Evidence::ToolCommit),
            "scan" => return Some(Evidence::Scan),
            "trailer" => return Some(Evidence::Trailer),
            "rewrite:amend" => return Some(Evidence::Rewrite(Rewrite::Amend)),
            "rewrite:rebase" => return Some(Evidence::Rewrite(Rewrite::Rebase)),
            "patch-id" => return Some(Evidence::PatchId),
            "range" => return Some(Evidence::Range),
            _ => {}
        }
        let (family, value) = tag.split_once(':')?;
        match family {
            "env" => names::is_provider(value).then(|| Evidence::Env(value.to_string())),
            "files" => {
                let count = u32::try_from(positive(value)?).ok()?;
                (count <= MAX_FILES).then_some(Evidence::Files(count))
            }
            "forge" => {
                let (forge, number) = value.split_once(':')?;
                let forge = match forge {
                    "github" => Forge::GitHub,
                    "gitlab" => Forge::GitLab,
                    _ => return None,
                };
                let number = positive(number)?;
                (number <= MAX_INT).then_some(Evidence::Forge(forge, number))
            }
            _ => None,
        }
    }
}

/// The number that `text` writes as `[1-9][0-9]*`, if it fits.
fn positive(text: &str) -> Option<u64> {
    // `parse` alone would also take a sign and leading zeros.
    let is_plain = text.bytes().all(|byte| byte.is_ascii_digit()) && !text.starts_with('0');
    if is_plain { text.parse().ok() } else { None }
}

/// One observation that a session produced or contributed to a commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    commit: CommitId,
    session: SessionKey,
    kind: LinkKind,
    evidence: Vec<Evidence>,
    origin: Option<CommitId>,
    after: Vec<RecordId>,
    at: Time,
}

impl Link {
    /// The link, with `evidence` and `after` sorted and without repeats, if it follows the rules of its kind.
    /// `after` is empty except on a manual link.
    pub fn new(
        commit: CommitId,
        session: SessionKey,
        kind: LinkKind,
        mut evidence: Vec<Evidence>,
        origin: Option<CommitId>,
        mut after: Vec<RecordId>,
        at: Time,
    ) -> Result<Link, RecordError> {
        // The variants can hold numbers and names that no tag has.
        if evidence
            .iter()
            .any(|item| Evidence::parse(&item.tag()).is_none())
        {
            return Err(RecordError::BadValue("evidence"));
        }
        evidence.sort_by_cached_key(Evidence::tag);
        evidence.dedup();
        after.sort();
        after.dedup();
        let link = Link {
            commit,
            session,
            kind,
            evidence,
            origin,
            after,
            at,
        };
        link.checked()
    }

    /// The link itself, if it follows the rules of its kind. Its evidence has valid tags, and its lists are sorted and
    /// without repeats.
    fn checked(self) -> Result<Link, RecordError> {
        let provider = self.session.provider();
        let mut evidence = self.evidence.iter();
        if evidence.any(|item| matches!(item, Evidence::Env(name) if name != provider)) {
            return Err(RecordError::Rule(
                "the env evidence must name the provider of the session",
            ));
        }
        check_evidence(self.kind, &self.evidence)?;
        check_origin(
            self.kind,
            &self.evidence,
            &self.commit,
            self.origin.as_ref(),
        )?;
        if !self.after.is_empty() && self.kind != LinkKind::Manual {
            return Err(RecordError::Rule("only a manual link can have after"));
        }
        if self.after.len() > MAX_AFTER {
            return Err(RecordError::Rule("after holds at most 16 IDs"));
        }
        Ok(self)
    }

    /// The commit.
    pub fn commit(&self) -> &CommitId {
        &self.commit
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// What the session did for the commit.
    pub fn kind(&self) -> LinkKind {
        self.kind
    }

    /// The reasons for the link, sorted by tag, without repeats.
    pub fn evidence(&self) -> &[Evidence] {
        &self.evidence
    }

    /// The commit that the link was copied from.
    pub fn origin(&self) -> Option<&CommitId> {
        self.origin.as_ref()
    }

    /// The voids that a manual link answers, sorted, without repeats.
    pub fn after(&self) -> &[RecordId] {
        &self.after
    }

    /// When the observation was made.
    pub fn at(&self) -> Time {
        self.at
    }

    /// The link that the fields of a record of version 1 describe.
    pub(super) fn read(fields: Fields<'_>) -> Result<Link, RecordError> {
        let fields = fields.only(&[
            "after", "at", "commit", "evidence", "kind", "origin", "session", "t", "v",
        ])?;
        let after = fields.optional("after", sorted(RecordId::new))?;
        if after.as_ref().is_some_and(Vec::is_empty) {
            return Err(RecordError::Rule("after must not be empty; leave it out"));
        }
        let link = Link {
            commit: fields.required("commit", parsed(CommitId::new))?,
            session: fields.required("session", parsed(SessionKey::new))?,
            kind: fields.required("kind", parsed(LinkKind::parse))?,
            evidence: fields.required("evidence", sorted(Evidence::parse))?,
            origin: fields.optional("origin", parsed(CommitId::new))?,
            after: after.unwrap_or_default(),
            at: fields.required("at", time)?,
        };
        link.checked()
    }

    /// The canonical value of the record.
    pub(super) fn to_value(&self) -> Value {
        let tags: Vec<String> = self.evidence.iter().map(Evidence::tag).collect();
        let after = || to_array(self.after.iter().map(RecordId::as_str));
        to_object([
            ("t", Some(to_text("link"))),
            ("v", Some(Value::Int(1))),
            ("commit", Some(to_text(self.commit.as_str()))),
            ("session", Some(to_text(self.session.as_str()))),
            ("kind", Some(to_text(self.kind.as_str()))),
            ("evidence", Some(to_array(tags.iter().map(String::as_str)))),
            ("origin", self.origin().map(|id| to_text(id.as_str()))),
            ("after", (!self.after.is_empty()).then(after)),
            ("at", Some(Value::Int(self.at.seconds()))),
        ])
    }
}

/// The column "Evidence" of the table "Rules per kind". The evidence has no repeats, and its `env` tags are
/// all of one provider, so there is at most one of those.
fn check_evidence(kind: LinkKind, evidence: &[Evidence]) -> Result<(), RecordError> {
    let count = |family: fn(&Evidence) -> bool| evidence.iter().filter(|item| family(item)).count();
    let env = count(|item| matches!(item, Evidence::Env(_)));
    let tool = count(|item| matches!(item, Evidence::ToolCommit));
    let files = count(|item| matches!(item, Evidence::Files(_)));
    let scan = count(|item| matches!(item, Evidence::Scan));
    let rewrite = count(|item| matches!(item, Evidence::Rewrite(_)));
    let copied = count(|item| {
        matches!(
            item,
            Evidence::Trailer | Evidence::Forge(..) | Evidence::PatchId | Evidence::Range
        )
    });
    let is_allowed = match kind {
        LinkKind::Agent => matches!(
            (env, tool, files, scan, rewrite, copied),
            (1, 0 | 1, 0 | 1, 0, 0, 0) | (0, 1, 0 | 1, 0 | 1, 0, 0)
        ),
        LinkKind::Assisted => matches!(
            (env, tool, files, scan, rewrite, copied),
            (0, 0, 1, 0 | 1, 0, 0)
        ),
        LinkKind::Rewritten => (env, tool, files, scan, rewrite, copied) == (0, 0, 0, 0, 1, 0),
        LinkKind::Derived => (env, tool, files, scan, rewrite, copied) == (0, 0, 0, 0, 0, 1),
        LinkKind::Manual => evidence.is_empty(),
    };
    if is_allowed {
        Ok(())
    } else {
        Err(RecordError::Rule(
            "this evidence does not go with this kind of link",
        ))
    }
}

/// The column "origin" of the table "Rules per kind", and what an origin may be.
fn check_origin(
    kind: LinkKind,
    evidence: &[Evidence],
    commit: &CommitId,
    origin: Option<&CommitId>,
) -> Result<(), RecordError> {
    let is_copied = match kind {
        LinkKind::Agent | LinkKind::Assisted | LinkKind::Manual => false,
        LinkKind::Rewritten => true,
        LinkKind::Derived => !evidence.contains(&Evidence::Trailer),
    };
    let broken = match origin {
        None if is_copied => "this link needs an origin",
        None => return Ok(()),
        Some(_) if !is_copied => "this link takes no origin",
        Some(origin) if origin.as_str().len() != commit.as_str().len() => {
            "the origin must be as long as the commit ID"
        }
        Some(origin) if origin == commit => "the origin must differ from the commit",
        Some(_) => return Ok(()),
    };
    Err(RecordError::Rule(broken))
}
