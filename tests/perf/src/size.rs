//! How large the fixtures are, and which sessions their commits have.

/// The agent that all sessions of the fixture are of.
pub const AGENT: &str = "perf-agent";

/// How large a fixture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub commits: usize,
    pub links_of_a_commit: usize,
    pub sessions: usize,
    /// Sessions whose transcript is there, of 1 MiB each.
    pub transcripts: usize,
    /// How many commits one ledger commit of the fixture has the links of.
    pub batch: usize,
}

/// Commits that follow each other and have the same sessions.
const SAME: usize = 5;

impl Size {
    /// The size of the fixture with this name, divided by `part`.
    pub fn of(kind: Kind, part: usize) -> Size {
        let part = part.max(1);
        let commits = |full: usize| (full / part).max(100).next_multiple_of(SAME);
        match kind {
            Kind::Reference(_) => {
                let commits = commits(10_000);
                Size {
                    commits,
                    links_of_a_commit: 10,
                    sessions: commits / SAME * 10,
                    transcripts: (commits / 50).max(1),
                    batch: 20,
                }
            }
            Kind::Absent => {
                let commits = commits(100_000);
                Size {
                    commits,
                    links_of_a_commit: 1,
                    sessions: commits / SAME,
                    transcripts: 0,
                    // The most that `resolve` takes at once.
                    batch: 1000,
                }
            }
        }
    }

    pub fn links(&self) -> usize {
        self.commits * self.links_of_a_commit
    }

    /// The sessions of a commit, by its number.
    pub fn sessions_of(&self, commit: usize) -> std::ops::Range<usize> {
        let first = commit / SAME * self.links_of_a_commit;
        first..first + self.links_of_a_commit
    }

    /// The session with the transcript of this number.
    pub fn session_with(&self, transcript: usize) -> usize {
        transcript * (self.sessions / self.transcripts.max(1))
    }
}

/// Which fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The one of REQ-NFR-004 and REQ-NFR-005, with this object format.
    Reference(&'static str),
    /// A clone that has the links of commits which it does not have.
    Absent,
}

impl Kind {
    pub const ALL: [Kind; 3] = [
        Kind::Reference("sha1"),
        Kind::Reference("sha256"),
        Kind::Absent,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Reference(format) => format,
            Kind::Absent => "absent",
        }
    }

    pub fn format(self) -> &'static str {
        match self {
            Kind::Reference(format) => format,
            Kind::Absent => "sha1",
        }
    }
}

/// The name of a session, without its agent.
pub fn session(number: usize) -> String {
    format!("run-{number:06}")
}

pub fn key(number: usize) -> String {
    format!("{AGENT}:{}", session(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_fixture_has_the_size_that_is_asked_for() {
        let size = Size::of(Kind::Reference("sha1"), 1);
        assert_eq!((size.commits, size.links()), (10_000, 100_000));
        assert_eq!((size.sessions, size.transcripts), (20_000, 200));
        let absent = Size::of(Kind::Absent, 1);
        assert_eq!((absent.commits, absent.links()), (100_000, 100_000));
    }

    #[test]
    fn every_session_has_a_link_and_the_transcripts_are_of_different_ones() {
        for part in [1, 3, 10, 100, 100_000] {
            for kind in Kind::ALL {
                let size = Size::of(kind, part);
                let last = size.sessions_of(size.commits - 1);
                assert_eq!(last.end, size.sessions, "{kind:?} {part}");
                let mut with: Vec<_> = (0..size.transcripts)
                    .map(|n| size.session_with(n))
                    .collect();
                with.dedup();
                assert_eq!(with.len(), size.transcripts);
                assert!(with.iter().all(|session| *session < size.sessions));
            }
        }
    }
}
