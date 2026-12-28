//! Secrets that the user names: literals and the values of environment variables (DETECTORS section 4).

use std::collections::VecDeque;
use std::fmt;

use super::unit::Unit;
use super::{ENV, Finding, KINDS, LITERAL};

const MIN_LEN: usize = 4;
const MAX_LEN: usize = 1024;
const MAX_COUNT: usize = 256;

/// User-defined secrets, validated. Two that are equal find the same.
#[derive(PartialEq, Eq)]
pub struct Custom {
    matcher: Matcher,
    skipped_env: Vec<usize>,
}

/// Why a list of literals is refused. It says which one and never shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomError {
    TooShort {
        index: usize,
    },
    TooLong {
        index: usize,
    },
    /// It is a part of what a redaction marker looks like.
    InsideMarker {
        index: usize,
    },
    /// More than 256 literals, or more than 256 environment values.
    TooMany,
}

impl fmt::Display for CustomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (index, problem) = match self {
            CustomError::TooShort { index } => {
                (index, "is shorter than 4 bytes; use a longer part")
            }
            CustomError::TooLong { index } => {
                (index, "is longer than 1024 bytes; use a part of it")
            }
            CustomError::InsideMarker { index } => (
                index,
                "is a part of a redaction marker such as [REDACTED:literal]; use a longer text",
            ),
            CustomError::TooMany => {
                return write!(
                    f,
                    "register.redact.literal and register.redact.env take at most 256 values each"
                );
            }
        };
        let number = index.saturating_add(1);
        write!(f, "value {number} of register.redact.literal {problem}")
    }
}

impl std::error::Error for CustomError {}

/// Shows no secret.
impl fmt::Debug for Custom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Custom")
            .field("skipped_env", &self.skipped_env)
            .finish_non_exhaustive()
    }
}

impl Custom {
    /// No user-defined secrets.
    pub fn none() -> Custom {
        Custom {
            matcher: Matcher::new(),
            skipped_env: Vec::new(),
        }
    }

    /// `literals` must all be valid. `env_values` that are not valid are skipped.
    pub fn new(literals: &[String], env_values: &[String]) -> Result<Custom, CustomError> {
        if literals.len().max(env_values.len()) > MAX_COUNT {
            return Err(CustomError::TooMany);
        }
        let mut custom = Custom::none();
        for (index, literal) in literals.iter().enumerate() {
            check(literal, index)?;
            custom.matcher.add(literal, LITERAL);
        }
        for (index, value) in env_values.iter().enumerate() {
            match check(value, index) {
                Ok(()) => custom.matcher.add(value, ENV),
                Err(_) => custom.skipped_env.push(index),
            }
        }
        custom.matcher.connect();
        Ok(custom)
    }

    /// The indexes of the environment values that are too short, too long or inside a marker.
    pub fn skipped_env(&self) -> &[usize] {
        &self.skipped_env
    }

    pub(super) fn find(&self, unit: &Unit) -> Vec<Finding> {
        let mut found = Vec::new();
        // An occurrence that shares no byte with a marker lies between two of them.
        for gap in unit.gaps() {
            self.matcher.find(gap.offset, gap.bytes(), &mut found);
        }
        found
    }
}

fn check(secret: &str, index: usize) -> Result<(), CustomError> {
    if secret.len() < MIN_LEN {
        Err(CustomError::TooShort { index })
    } else if secret.len() > MAX_LEN {
        Err(CustomError::TooLong { index })
    } else if KINDS
        .iter()
        .any(|kind| format!("[REDACTED:{kind}]").contains(secret))
    {
        Err(CustomError::InsideMarker { index })
    } else {
        Ok(())
    }
}

/// Finds many texts in one pass, whatever they are (the algorithm of Aho and Corasick).
///
/// Each node stands for the start of at least one of the texts. After each byte the search is at the node of
/// the longest start that the text read so far ends with.
#[derive(PartialEq, Eq)]
struct Matcher {
    /// The first node stands for the empty text.
    nodes: Vec<Node>,
    /// For each byte whether a searched text starts with it. At most places of a text none does.
    starts: [bool; 256],
}

#[derive(Default, PartialEq, Eq)]
struct Node {
    /// The nodes that are one byte longer.
    next: Vec<(u8, usize)>,
    /// The node of the longest shorter start that this one ends with.
    shorter: usize,
    /// Length and kind of the longest searched text that this one ends with; of equal ones, of the one added first.
    longest: Option<(usize, &'static str)>,
}

impl Matcher {
    fn new() -> Self {
        Matcher {
            nodes: vec![Node::default()],
            starts: [false; 256],
        }
    }

    fn child(&self, node: usize, byte: u8) -> Option<usize> {
        let next = &self.nodes.get(node)?.next;
        next.iter()
            .find(|(key, _)| *key == byte)
            .map(|(_, child)| *child)
    }

    /// Adds a text to search for. The kind of the first of two equal texts counts.
    fn add(&mut self, text: &str, kind: &'static str) {
        let start = text.bytes().next().map(usize::from);
        if let Some(is_start) = start.and_then(|byte| self.starts.get_mut(byte)) {
            *is_start = true;
        }
        let mut at = 0;
        for byte in text.bytes() {
            at = self.child(at, byte).unwrap_or_else(|| {
                let child = self.nodes.len();
                self.nodes.push(Node::default());
                if let Some(node) = self.nodes.get_mut(at) {
                    node.next.push((byte, child));
                }
                child
            });
        }
        if let Some(node) = self.nodes.get_mut(at) {
            node.longest.get_or_insert((text.len(), kind));
        }
    }

    /// Fills in `shorter`, and `longest` where only a shorter text ends. To be called once, after the last `add`.
    fn connect(&mut self) {
        // Shorter starts come first, so what a node needs of its `shorter` one is there.
        let mut open = VecDeque::from([0]);
        while let Some(at) = open.pop_front() {
            let (next, shorter) = match self.nodes.get(at) {
                Some(node) => (node.next.clone(), node.shorter),
                None => continue,
            };
            for (byte, child) in next {
                // What is one byte long ends with no shorter start but the empty one.
                let shorter = if at == 0 { 0 } else { self.step(shorter, byte) };
                let longest = self.nodes.get(shorter).and_then(|node| node.longest);
                if let Some(node) = self.nodes.get_mut(child) {
                    node.shorter = shorter;
                    node.longest = node.longest.or(longest);
                }
                open.push_back(child);
            }
        }
    }

    /// The node after `byte` is read at `node`. Each turn goes to a shorter start, so it ends.
    fn step(&self, node: usize, byte: u8) -> usize {
        let mut at = node;
        loop {
            if let Some(child) = self.child(at, byte) {
                return child;
            }
            if at == 0 {
                return 0;
            }
            at = self.nodes.get(at).map_or(0, |node| node.shorter);
        }
    }

    /// Adds findings that together cover every occurrence of a searched text in `text`, and no byte outside one.
    ///
    /// For every place where searched texts end, the longest is told, with its kind; the others lie inside it. It may
    /// be told as a part of the finding before it, when it overlaps or touches that one. Such a finding stands for
    /// several occurrences and keeps the kind of the first of them.
    fn find(&self, offset: usize, text: &[u8], found: &mut Vec<Finding>) {
        if self.nodes.len() < 2 {
            return;
        }
        let mut node = 0;
        for (at, byte) in text.iter().enumerate() {
            if node == 0 && self.starts.get(usize::from(*byte)) != Some(&true) {
                continue;
            }
            node = self.step(node, *byte);
            let Some((len, kind)) = self.nodes.get(node).and_then(|node| node.longest) else {
                continue;
            };
            let end = offset.saturating_add(at).saturating_add(1);
            let start = end.saturating_sub(len);
            // In a long run such as `0000…` every place is an occurrence of `0000`. The second of three that
            // overlap or touch grows instead of a third one being added. They become one marker, and its kind is
            // that of the first, which starts before the others.
            if let [.., first, second] = found.as_mut_slice()
                && first.start < second.start
                && second.start <= first.end
                && second.start <= start
                && start <= second.end
            {
                second.end = end;
                continue;
            }
            found.push(Finding { start, end, kind });
        }
    }
}
