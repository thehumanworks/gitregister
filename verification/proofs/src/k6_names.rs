//! K6: identifiers, ref names and tree paths (FORMATS §2 to §4).
//!
//! The grammars are written here a second time, as plain loops over bytes. The harnesses compare
//! each validator with its grammar, each builder with the spelling that FORMATS states, and each
//! parser with that spelling. `session_id` is left to tests: it gives the hash of a key that
//! `split_session_key` accepts, and these two are only checked apart, here and in `k5_sha256`.
//!
//! Texts are any text of a few bytes, ASCII or not, or any ASCII text up to the length at which
//! the names end. No validator allows a character that is not ASCII; that a long text with such
//! a character is refused is left to tests.
//!
//! The stand-ins that only these harnesses need stand next to them.

use std::cell::Cell;
// By this name, `kani::stub` finds the trait; by its own, the derive macro.
use std::cmp::PartialEq as Compare;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use core::ascii::Char;
use core::str::pattern::{Pattern, Utf8Pattern};

use register_kernel::names::{
    LedgerPath, SessionPath, is_class, is_commit_id, is_hash_id, is_native_id, is_provider,
    is_record_type, is_remote_name, ledger_path, parse_ledger_path, parse_record_path,
    parse_remote_session_ref, parse_session_path, parse_session_ref, remote_ledger_ref,
    remote_session_ref, session_path, session_ref, split_session_key,
};

use crate::stand_ins::{is_same, text_at_start};

// ---- The grammars of FORMATS §2 and §3.0

/// Whether every byte of `text` is `allowed`.
fn all(text: &[u8], allowed: fn(u8) -> bool) -> bool {
    let mut all = true;
    let mut at = 0;
    while at < text.len() {
        all &= allowed(text[at]);
        at += 1;
    }
    all
}

/// `[0-9a-f]{len}`
pub fn is_hex(text: &[u8], len: usize) -> bool {
    text.len() == len && all(text, |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// `[0-9a-f]{40}|[0-9a-f]{64}`
fn is_commit(text: &[u8]) -> bool {
    is_hex(text, 40) || is_hex(text, 64)
}

/// `[a-z0-9]([a-z0-9-]{0,30}[a-z0-9])?`
fn is_agent(text: &[u8]) -> bool {
    let mut right = 1 <= text.len() && text.len() <= 32;
    let mut at = 0;
    while at < text.len() {
        let inside = 0 < at && at + 1 < text.len();
        right &= match text[at] {
            b'a'..=b'z' | b'0'..=b'9' => true,
            b'-' => inside,
            _ => false,
        };
        at += 1;
    }
    right
}

/// `[A-Za-z0-9._-]`
fn is_word(byte: u8) -> bool {
    matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-')
}

/// `[A-Za-z0-9._-]{1,128}`
fn is_native(text: &[u8]) -> bool {
    1 <= text.len() && text.len() <= 128 && all(text, is_word)
}

/// `[a-z]{1,16}`: the type of a record.
fn is_type(text: &[u8]) -> bool {
    1 <= text.len() && text.len() <= 16 && all(text, |byte| matches!(byte, b'a'..=b'z'))
}

/// `[a-z]{1,16}` and not `format`: a class directory. `format` is the file at the top of the tree.
fn is_class_directory(text: &[u8]) -> bool {
    is_type(text) && !matches!(text, [b'f', b'o', b'r', b'm', b'a', b't'])
}

/// `[A-Za-z0-9_][A-Za-z0-9._-]{0,63}`, not ending in `.` or `.lock`: a remote name, but for the
/// rule that it has no `..`.
fn is_remote_but_for_dots(text: &[u8]) -> bool {
    let len = text.len();
    1 <= len
        && len <= 64
        && all(text, is_word)
        && text[0] != b'.'
        && text[0] != b'-'
        && text[len - 1] != b'.'
        && !(len >= 5
            && text[len - 5] == b'.'
            && text[len - 4] == b'l'
            && text[len - 3] == b'o'
            && text[len - 2] == b'c'
            && text[len - 1] == b'k')
}

/// Whether two dots stand next to each other.
fn has_two_dots(text: &[u8]) -> bool {
    let mut found = false;
    let mut at = 1;
    while at < text.len() {
        found |= text[at - 1] == b'.' && text[at] == b'.';
        at += 1;
    }
    found
}

/// A remote name.
fn is_remote(text: &[u8]) -> bool {
    is_remote_but_for_dots(text) && !has_two_dots(text)
}

// ---- Texts

/// Any ASCII character. A byte that is not ASCII becomes NUL, which an arbitrary byte can be
/// anyway, so this leaves nothing out.
fn one() -> Char {
    Char::from_u8(kani::any()).unwrap_or(Char::Null)
}

/// Any ASCII text of exactly `LEN` characters.
fn any_ascii<const LEN: usize>() -> [Char; LEN] {
    let mut text = [Char::Null; LEN];
    let mut at = 0;
    while at < LEN {
        text[at] = one();
        at += 1;
    }
    text
}

/// The start of `text`, of any length.
fn up_to<const MAX: usize>(text: &[Char; MAX]) -> &str {
    let len: usize = kani::any();
    if len < MAX {
        text[..len].as_str()
    } else {
        text.as_str()
    }
}

/// Any ASCII text of 0 to `MAX` characters that stays for the whole run.
pub fn part_up_to<const MAX: usize>() -> &'static str {
    let text: &'static [Char; MAX] = Box::leak(Box::new(any_ascii::<MAX>()));
    up_to(text)
}

// ---- Validators

/// Whether the needle of a search is `..`, the only text that a validator searches for.
fn is_two_dots<P: Pattern>(needle: &P) -> bool {
    match needle.as_utf8_pattern() {
        Some(Utf8Pattern::StringPattern(needle)) => matches!(needle.as_bytes(), [b'.', b'.']),
        _ => false,
    }
}

/// The longest text in which the stand-in below looks for two dots: long enough for a first
/// character, two dots and the end `.lock`. In texts of more than 16 bytes std searches by blocks
/// of 16, where the solver does not follow.
const MAX_PLAIN_SEARCH: usize = 8;

/// Stands in for `str::contains` where `..` is looked for in up to 8 ASCII characters, and fails
/// for all else.
fn contains_two_dots<P: Pattern>(text: &str, needle: P) -> bool {
    assert!(is_two_dots(&needle));
    let text = text.as_bytes();
    assert!(text.len() <= MAX_PLAIN_SEARCH && all(text, |byte| byte < 0x80));
    has_two_dots(text)
}

/// `contains_two_dots` gives the answer of `str::contains`. Bound: every ASCII text of 0 to 8
/// characters, one length after the other: with an arbitrary length the solver follows std into
/// the search by blocks.
#[kani::proof]
#[kani::unwind(10)]
fn two_dots_are_found_as_by_std() {
    let text = any_ascii::<MAX_PLAIN_SEARCH>();
    let mut len = 0;
    while len <= MAX_PLAIN_SEARCH {
        let text = text[..len].as_str();
        assert!(contains_two_dots(text, "..") == text.contains(".."));
        len += 1;
    }
}

/// The last answer of `contains_or_not`.
static CONTAINS: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The text that a stand-in with any answer has to be asked about next.
    static NEXT: Cell<&'static str> = const { Cell::new("") };
}

/// Stands in for `str::contains` where `..` is looked for, and gives any answer. Fails when it is
/// asked about another text than the harness says.
fn contains_or_not<P: Pattern>(text: &str, needle: P) -> bool {
    assert!(is_two_dots(&needle) && is_same(text, NEXT.get()));
    let answer = kani::any();
    CONTAINS.store(answer, Relaxed);
    answer
}

/// Each validator accepts exactly its grammar. Bound: every text of 0 to 6 bytes, ASCII or not.
#[kani::proof]
#[kani::unwind(8)]
#[kani::stub(str::contains, contains_two_dots)]
fn validators_are_right_about_short_texts() {
    let bytes: [u8; 6] = kani::any();
    let len: usize = kani::any();
    let bytes = if len < 6 { &bytes[..len] } else { &bytes };
    // The part of the bytes that is a text: every text of up to six bytes is one of these.
    let text = text_at_start(bytes);
    let bytes = text.as_bytes();
    assert!(is_commit_id(text) == is_commit(bytes));
    assert!(is_hash_id(text) == is_hex(bytes, 64));
    assert!(is_provider(text) == is_agent(bytes));
    assert!(is_native_id(text) == is_native(bytes));
    assert!(is_record_type(text) == is_type(bytes));
    assert!(is_class(text) == is_class_directory(bytes));
    assert!(is_remote_name(text) == is_remote(bytes));
}

/// `is_class` and `is_provider` accept exactly their grammars, `is_class` every word that is short
/// enough but `format`. Bound: every ASCII text of 0 to 33 characters. The longest valid class has
/// 16, the longest valid provider 32.
#[kani::proof]
#[kani::unwind(35)]
fn a_class_and_a_provider_are_told_from_other_text() {
    let text = any_ascii::<33>();
    let text = up_to(&text);
    assert!(is_class(text) == is_class_directory(text.as_bytes()));
    assert!(is_provider(text) == is_agent(text.as_bytes()));
}

/// `is_record_type` accepts exactly its grammar, and with it `format`. Bound: every ASCII text of 0
/// to 33 characters, as for a class. The longest valid type has 16.
#[kani::proof]
#[kani::unwind(35)]
fn a_record_type_is_told_from_other_text() {
    let text = any_ascii::<33>();
    let text = up_to(&text);
    assert!(is_record_type(text) == is_type(text.as_bytes()));
}

/// `is_native_id` accepts exactly its grammar. Bound: every ASCII text of 0 to 129 characters. The
/// longest valid one has 128.
#[kani::proof]
#[kani::unwind(131)]
fn a_native_id_is_told_from_other_text() {
    let text = any_ascii::<129>();
    let text = up_to(&text);
    assert!(is_native_id(text) == is_native(text.as_bytes()));
}

/// `is_commit_id` and `is_hash_id` accept exactly 40 or 64 lowercase hex digits, and 64 of them.
/// Bound: every ASCII text of 0 to 65 characters, one length after the other, because most of
/// them are settled by their length alone.
#[kani::proof]
#[kani::unwind(67)]
fn an_id_is_told_from_other_text() {
    let text = any_ascii::<65>();
    let mut len = 0;
    while len <= 65 {
        let text = text[..len].as_str();
        assert!(is_commit_id(text) == is_commit(text.as_bytes()));
        assert!(is_hash_id(text) == is_hex(text.as_bytes(), 64));
        len += 1;
    }
}

/// `is_remote_name` accepts exactly its grammar. Bound: every ASCII text of 0 to 8 characters.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(str::contains, contains_two_dots)]
fn a_remote_name_is_told_from_other_text() {
    let text = any_ascii::<MAX_PLAIN_SEARCH>();
    let text = up_to(&text);
    assert!(is_remote_name(text) == is_remote(text.as_bytes()));
}

/// The same for longer names, up to one character over the limit of 64, but for one thing: the
/// answer of `str::contains`, whether the name has two dots, is taken from std as it is. The
/// harness lets it be yes or no whatever the name, and `is_remote_name` accepts exactly the names
/// that fit the rest of the grammar when it is no. Bound: every ASCII text of 0 to 65 characters.
#[kani::proof]
#[kani::unwind(67)]
#[kani::stub(str::contains, contains_or_not)]
fn a_long_remote_name_is_told_from_other_text() {
    let text = part_up_to::<65>();
    NEXT.set(text);
    let right = is_remote_name(text);
    let two_dots = CONTAINS.load(Relaxed);
    assert!(right == (is_remote_but_for_dots(text.as_bytes()) && !two_dots));
}

// ---- Builders

/// Whether `part` stands in `name` from `at` on.
pub fn stands(name: &[u8], at: usize, part: &[u8]) -> bool {
    let mut same = true;
    let mut i = 0;
    while i < part.len() {
        same &= at + i < name.len() && name[at + i] == part[i];
        i += 1;
    }
    same
}

/// Compares a built name with the parts that it has to be made of. It looks at one place of the
/// name, which can be any: what holds for it holds for all of them. The solver does not get
/// through names of this length byte by byte.
pub struct Built<'a> {
    name: &'a [u8],
    /// The place: a byte of the name, or its end.
    at: usize,
    /// Where the next part begins.
    next: usize,
    right: bool,
}

impl<'a> Built<'a> {
    pub fn new(name: &'a str) -> Self {
        let name = name.as_bytes();
        let at: usize = kani::any();
        let at = if at < name.len() { at } else { name.len() };
        // What is before the name and after it counts as a slash.
        let before = if at > 0 { name[at - 1] } else { b'/' };
        let byte = if at < name.len() { name[at] } else { b'/' };
        // Safe wherever Git or a file system sees it: no component is empty, none starts with `-`,
        // and there is no `..`.
        let harmful =
            before == b'/' && (byte == b'/' || byte == b'-') || before == b'.' && byte == b'.';
        Built {
            name,
            at,
            next: 0,
            right: !harmful,
        }
    }

    /// The next part has to be `part`.
    pub fn then(mut self, part: &str) -> Self {
        let part = part.as_bytes();
        if self.at < self.name.len() && self.next <= self.at && self.at - self.next < part.len() {
            self.right &= self.name[self.at] == part[self.at - self.next];
        }
        self.next += part.len();
        self
    }

    /// Whether the name is these parts and nothing else, and safe.
    pub fn is_right(self) -> bool {
        self.right && self.next == self.name.len()
    }
}

/// A text of the length of an ID, with any ASCII in the first two places and in the last two, and
/// digits between them. That a wrong character in any place makes an ID invalid is shown for the
/// validators; a builder has to ask them, and to put the ID where it belongs. (The kernel cuts an
/// ID after two characters, if one begins there. With a digit in the third place the solver knows
/// that one does, and so how long the parts of the name are.)
pub fn an_id<const LEN: usize>() -> [Char; LEN] {
    let mut text = [Char::Digit7; LEN];
    text[0] = one();
    text[1] = one();
    text[LEN - 2] = one();
    text[LEN - 1] = one();
    text
}

/// `session_ref` gives `refs/register/sessions/<ss>/<session id>` for 64 hex digits, and nothing for
/// other text of that length. Bound: every text that `an_id` gives. That no other length is a
/// session ID is shown for the validators.
#[kani::proof]
#[kani::unwind(66)]
fn a_session_ref_is_built_as_stated() {
    let id = an_id::<64>();
    let (dir, id) = (id[..2].as_str(), id.as_str());
    let name = session_ref(id);
    assert!(name.is_some() == is_hex(id.as_bytes(), 64));
    if let Some(name) = name {
        let name = Built::new(&name).then("refs/register/sessions/").then(dir);
        assert!(name.then("/").then(id).is_right());
    }
}

/// `remote_ledger_ref` gives `refs/register/remotes/<remote>/ledger` for a remote name, and nothing
/// for other text. Bound: every ASCII text of 0 to 8 characters.
#[kani::proof]
#[kani::unwind(10)]
#[kani::stub(str::contains, contains_two_dots)]
fn a_remote_ledger_ref_is_built_as_stated() {
    let remote = any_ascii::<8>();
    // One length in each of the ways, which is one that the solver knows.
    match kani::any() {
        0 => builds_a_remote_ledger_ref(&remote[..0]),
        1 => builds_a_remote_ledger_ref(&remote[..1]),
        2 => builds_a_remote_ledger_ref(&remote[..2]),
        3 => builds_a_remote_ledger_ref(&remote[..3]),
        4 => builds_a_remote_ledger_ref(&remote[..4]),
        5 => builds_a_remote_ledger_ref(&remote[..5]),
        6 => builds_a_remote_ledger_ref(&remote[..6]),
        7 => builds_a_remote_ledger_ref(&remote[..7]),
        _ => builds_a_remote_ledger_ref(&remote),
    }
}

fn builds_a_remote_ledger_ref(remote: &[Char]) {
    let remote = remote.as_str();
    let name = remote_ledger_ref(remote);
    assert!(name.is_some() == is_remote(remote.as_bytes()));
    if let Some(name) = name {
        let name = Built::new(&name)
            .then("refs/register/remotes/")
            .then(remote);
        assert!(name.then("/ledger").is_right());
    }
}

/// The characters of the remote names with which the refs of a remote's sessions are checked: as
/// many as `a.lock` has, the shortest name in which only the end is wrong.
const REMOTE: usize = 6;

/// `remote_session_ref` gives `refs/register/remotes/<remote>/sessions/<ss>/<session id>` for a remote
/// name and 64 hex digits, and nothing for other texts of these lengths. Bound: every ASCII text
/// of 6 characters for the remote, and every text that `an_id` gives. Other lengths of the remote
/// only move what comes after it; they are checked for the ref of the ledger.
#[kani::proof]
#[kani::unwind(66)]
#[kani::stub(str::contains, contains_two_dots)]
fn a_remote_session_ref_is_built_as_stated() {
    let remote = any_ascii::<REMOTE>();
    let remote = remote.as_str();
    let id = an_id::<64>();
    let (dir, id) = (id[..2].as_str(), id.as_str());
    let name = remote_session_ref(remote, id);
    assert!(name.is_some() == (is_remote(remote.as_bytes()) && is_hex(id.as_bytes(), 64)));
    if let Some(name) = name {
        let name = Built::new(&name)
            .then("refs/register/remotes/")
            .then(remote);
        let name = name.then("/sessions/").then(dir).then("/").then(id);
        assert!(name.is_right());
    }
}

/// Checks `ledger_path` for a record of one of the four classes, with any key of 40 or of 64
/// characters that `an_id` gives.
fn builds_a_record_path(class: usize, key: &[Char]) {
    let record = an_id::<64>();
    let (dir, key, record) = (key[..2].as_str(), key.as_str(), record.as_str());
    let (commit, session) = (key, key);
    let (path, class, of_a_commit) = match class {
        0 => (
            ledger_path(LedgerPath::Link { commit, record }),
            "links",
            true,
        ),
        1 => (
            ledger_path(LedgerPath::Void { commit, record }),
            "voids",
            true,
        ),
        2 => (
            ledger_path(LedgerPath::Session { session, record }),
            "sessions",
            false,
        ),
        _ => (
            ledger_path(LedgerPath::Tombstone { session, record }),
            "tombstones",
            false,
        ),
    };
    let valid = is_hex(record.as_bytes(), 64)
        && if of_a_commit {
            is_commit(key.as_bytes())
        } else {
            is_hex(key.as_bytes(), 64)
        };
    assert!(path.is_some() == valid);
    if let Some(path) = path {
        let path = Built::new(&path).then(class).then("/").then(dir).then("/");
        assert!(path.then(key).then("/").then(record).is_right());
    }
}

/// `ledger_path` gives `<class>/<kk>/<key>/<record id>` with the class directory that FORMATS §3
/// states, for a Link and a Void with a commit ID of 40 hex digits, and nothing when an ID has
/// another character or when a SessionEntry or a Tombstone has so short a key. Bound: every text
/// of 40 characters for the key and of 64 for the record ID that `an_id` gives.
#[kani::proof]
#[kani::unwind(66)]
fn a_path_with_a_short_key_is_built_as_stated() {
    let key = an_id::<40>();
    match kani::any() {
        0 => builds_a_record_path(0, &key),
        1 => builds_a_record_path(1, &key),
        2 => builds_a_record_path(2, &key),
        _ => builds_a_record_path(3, &key),
    }
}

/// The same with a key of 64 characters, which all four classes take.
#[kani::proof]
#[kani::unwind(66)]
fn a_path_with_a_long_key_is_built_as_stated() {
    let key = an_id::<64>();
    match kani::any() {
        0 => builds_a_record_path(0, &key),
        1 => builds_a_record_path(1, &key),
        2 => builds_a_record_path(2, &key),
        _ => builds_a_record_path(3, &key),
    }
}

/// `session_path` gives `snapshots/<snapshot id>/manifest` and `snapshots/<snapshot id>/transcript`
/// for 64 hex digits, and nothing for other text of that length. Bound: every text that `an_id`
/// gives.
#[kani::proof]
#[kani::unwind(66)]
fn a_session_path_is_built_as_stated() {
    let snapshot = an_id::<64>();
    let snapshot = snapshot.as_str();
    let (path, file) = if kani::any() {
        (
            session_path(SessionPath::Manifest { snapshot }),
            "/manifest",
        )
    } else {
        (
            session_path(SessionPath::Transcript { snapshot }),
            "/transcript",
        )
    };
    assert!(path.is_some() == is_hex(snapshot.as_bytes(), 64));
    if let Some(path) = path {
        let path = Built::new(&path)
            .then("snapshots/")
            .then(snapshot)
            .then(file);
        assert!(path.is_right());
    }
}

// ---- Parsers
//
// A parser cuts its text with `str::split_once` and then looks at the parts. The place of a cut
// depends on every byte before it, and the solver does not get through a parser that follows
// each possible place in a text of more than a hundred bytes. So the two halves are checked apart:
//
// - `split_once` cuts where it says, at the first delimiter: `a_text_is_cut_at_the_first_delimiter`.
// - Whatever parts it gives, the parser accepts exactly those that are valid, gives back these
//   parts, and cuts what is left after the cut before: the harnesses with `split_anywhere`.
//
// Together: a parser accepts a text exactly when it is spelled as the harnesses of the builders
// state, and gives the parts that the text was built of.

/// The longest text that is cut. The longest valid one is a session key of 161 characters.
const MAX_TEXT: usize = 176;

fn four() -> [Char; 4] {
    [one(), one(), one(), one()]
}

fn sixteen() -> [[Char; 4]; 4] {
    [four(), four(), four(), four()]
}

/// Any 176 ASCII characters, made without a loop: a loop here would raise the bound of all loops.
fn characters() -> [[[Char; 4]; 4]; 11] {
    [
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
        sixteen(),
    ]
}

/// Any ASCII text of 0 to 176 characters.
pub fn any_text() -> &'static str {
    let text: &'static [[[Char; 4]; 4]; 11] = Box::leak(Box::new(characters()));
    let text = text.as_flattened().as_flattened();
    let len: usize = kani::any();
    if len < MAX_TEXT {
        text[..len].as_str()
    } else {
        text.as_str()
    }
}

/// How many cuts were made, and how many of them find a delimiter.
static MADE: AtomicUsize = AtomicUsize::new(0);
static CUTS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The delimiter that the cuts have to be at.
    static DELIMITER: Cell<char> = const { Cell::new('/') };
    /// The parts that the cuts give, one after the other, up to four, and how many they are.
    static PARTS: Cell<([&'static str; 4], usize)> = const { Cell::new(([""; 4], 0)) };
}

/// Says that `text` will be cut into `parts`. The text itself is not looked at: the parser gets
/// these parts, whatever it holds.
fn cuts_begin<const COUNT: usize>(text: &'static str, parts: [&'static str; COUNT]) {
    let part = |at: usize| if at < COUNT { parts[at] } else { "" };
    PARTS.set(([part(0), part(1), part(2), part(3)], COUNT));
    NEXT.set(text);
    CUTS.store(COUNT - 1, Relaxed);
    MADE.store(0, Relaxed);
}

/// How many cuts were made. A parser that gives up before the last cut has not seen all parts, and
/// has no reason to refuse the text if they are valid.
fn cuts_made() -> usize {
    MADE.load(Relaxed)
}

/// Stands in for `str::split_once`: gives the next part, and for what follows it the last part or,
/// when there is more to cut, any four characters. Which these are is all the same, because the
/// parser only hands them on to the next cut. After as many cuts as `CUTS` says, it finds no
/// delimiter. Fails unless it is asked about the text that the last cut left, and when it is asked
/// once more after the last part.
fn split_anywhere<P: Pattern>(text: &str, delimiter: P) -> Option<(&str, &str)> {
    let at_delimiter = matches!(
        delimiter.as_utf8_pattern(),
        Some(Utf8Pattern::CharPattern(delimiter)) if delimiter == DELIMITER.get()
    );
    let (parts, count) = PARTS.get();
    let made = MADE.fetch_add(1, Relaxed);
    assert!(at_delimiter && is_same(text, NEXT.get()) && made + 1 < count);
    if made == CUTS.load(Relaxed) {
        return None;
    }
    let after = if made + 2 == count {
        parts[made + 1]
    } else {
        part::<4>()
    };
    NEXT.set(after);
    Some((parts[made], after))
}

/// Whether `dir` is the first two characters of `id`.
fn is_fan_out(dir: &str, id: &str) -> bool {
    let (dir, id) = (dir.as_bytes(), id.as_bytes());
    dir.len() == 2 && id.len() >= 2 && dir[0] == id[0] && dir[1] == id[1]
}

/// Whether `text` is `word`.
pub fn is(text: &str, word: &[u8]) -> bool {
    text.len() == word.len() && stands(text.as_bytes(), 0, word)
}

/// Any ASCII text of `LEN` characters that stays for the whole run.
fn part<const LEN: usize>() -> &'static str {
    let text: &'static [Char; LEN] = Box::leak(Box::new(any_ascii::<LEN>()));
    text.as_str()
}

/// A text of `an_id` that stays for the whole run.
fn part_like_an_id<const LEN: usize>() -> &'static str {
    let text: &'static [Char; LEN] = Box::leak(Box::new(an_id::<LEN>()));
    text.as_str()
}

/// 65 hex digits, one more than the longest ID has.
pub const DIGITS: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef0";
/// An ID of 40 digits, one of 64, and the directory of both.
pub const SHORT: &str = DIGITS.split_at(40).0;
const LONG: &str = DIGITS.split_at(64).0;
const DIR: &str = DIGITS.split_at(2).0;

/// `parse_record_path` accepts exactly `<class>/<kk>/<key>/<record id>` and gives back the class,
/// the key and the record ID. Bound: every path that is cut into
///
/// - any ASCII class of 5 characters, any ASCII directory of 2, any key that `an_id` gives with 40
///   characters, and any record ID that `an_id` gives; or
/// - any ASCII directory of 0 to 3 characters, with a key of 64 digits; or
/// - a key of 0, 39, 41, 63 or 65 digits; or
/// - a record ID of 0, 40, 63 or 65 digits; or
/// - fewer than four parts,
///
/// where the parts that are not named are fixed valid ones. That the validators are right about
/// all other classes and IDs is shown for them; the parser has to ask them.
#[kani::proof]
#[kani::unwind(66)]
#[kani::stub(str::split_once, split_anywhere)]
fn a_record_path_is_read_as_built() {
    let path = any_text();
    let read = |class, dir, key, record| reads_a_record_path(path, [class, dir, key, record]);
    // One of these, and not one after the other: each would carry on what the last one left.
    match kani::any() {
        0 => read(
            part::<5>(),
            part::<2>(),
            part_like_an_id::<40>(),
            part_like_an_id::<64>(),
        ),

        1 => read("links", part::<0>(), LONG, LONG),
        2 => read("links", part::<1>(), LONG, LONG),
        3 => read("links", part::<2>(), LONG, LONG),
        4 => read("links", part::<3>(), LONG, LONG),

        5 => read("links", DIR, "", LONG),
        6 => read("links", DIR, &DIGITS[..39], LONG),
        7 => read("links", DIR, &DIGITS[..41], LONG),
        8 => read("links", DIR, &DIGITS[..63], LONG),
        9 => read("links", DIR, DIGITS, LONG),

        10 => read("links", DIR, SHORT, ""),
        11 => read("links", DIR, SHORT, SHORT),
        12 => read("links", DIR, SHORT, &DIGITS[..63]),
        13 => read("links", DIR, SHORT, DIGITS),

        14 => finds_too_few_parts(path, 0),
        15 => finds_too_few_parts(path, 1),
        _ => finds_too_few_parts(path, 2),
    }
}

fn reads_a_record_path(path: &'static str, parts: [&'static str; 4]) {
    cuts_begin(path, parts);
    let result = parse_record_path(path);
    let [class, dir, key, record] = parts;
    let valid = is_class_directory(class.as_bytes())
        && is_fan_out(dir, key)
        && is_commit(key.as_bytes())
        && is_hex(record.as_bytes(), 64);
    let right = match result {
        Some(read) => {
            valid
                && is_same(read.class, class)
                && is_same(read.key, key)
                && is_same(read.record, record)
        }
        None => !valid,
    };
    assert!(right && cuts_made() == 3);
}

fn finds_too_few_parts(path: &'static str, cuts: usize) {
    cuts_begin(path, ["links", DIR, SHORT, LONG]);
    CUTS.store(cuts, Relaxed);
    assert!(parse_record_path(path).is_none());
}

/// The class of a record path can be any class directory and nothing else: a path below `format/` is
/// refused, one below `forma/` or `formats/` is read. Bound: every path with an ASCII class of 0 to
/// 17 characters, one more than the longest class has; the other parts are fixed valid ones.
#[kani::proof]
#[kani::unwind(66)]
#[kani::stub(str::split_once, split_anywhere)]
fn a_path_below_format_is_no_record_path() {
    reads_a_record_path(any_text(), [part_up_to::<17>(), DIR, SHORT, LONG]);
}

/// The longest text that `is_same_word` compares: one character more than `tombstones` has.
const MAX_WORD: usize = 11;

/// Stands in for the comparison of two texts with `==` or by a `match`, where they have different
/// lengths or up to 11 characters, and fails for all else. It has no loop.
fn is_same_word(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    assert!(a.len() <= MAX_WORD);
    let at = |at: usize| at >= a.len() || a[at] == b[at];
    at(0) && at(1) && at(2) && at(3) && at(4) && at(5) && at(6) && at(7) && at(8) && at(9) && at(10)
}

/// `is_same_word` gives the answer of std. Bound: every two ASCII texts of 0 to 11 characters.
#[kani::proof]
#[kani::unwind(13)]
fn two_words_are_compared_as_by_std() {
    let (a, b) = (any_ascii::<MAX_WORD>(), any_ascii::<MAX_WORD>());
    let (a, b) = (up_to(&a), up_to(&b));
    assert!(is_same_word(a, b) == (a == b));
}

/// `parse_ledger_path` accepts the paths of the four known classes and of no other, tells them
/// apart, and gives back the key and the record ID; a SessionEntry and a Tombstone only with a key
/// of 64 digits. Bound: every path with an ASCII class of 0 to 11 characters and a key of 40
/// digits; the other parts are fixed valid ones. That it refuses what is no record path is seen
/// in one: it takes the path apart with `parse_record_path`.
#[kani::proof]
#[kani::unwind(66)]
#[kani::stub(str::split_once, split_anywhere)]
#[kani::stub(<str as Compare>::eq, is_same_word)]
fn a_ledger_path_with_a_short_key_is_read_as_built() {
    let path = any_text();
    if kani::any() {
        cuts_begin(path, ["links", DIR, SHORT, SHORT]);
        assert!(parse_ledger_path(path).is_none());
    } else {
        reads_a_ledger_path(path, SHORT);
    }
}

/// The same with a key of 64 digits.
#[kani::proof]
#[kani::unwind(66)]
#[kani::stub(str::split_once, split_anywhere)]
#[kani::stub(<str as Compare>::eq, is_same_word)]
fn a_ledger_path_with_a_long_key_is_read_as_built() {
    reads_a_ledger_path(any_text(), LONG);
}

fn reads_a_ledger_path(path: &'static str, key: &'static str) {
    let class = part_up_to::<11>();
    cuts_begin(path, [class, DIR, key, LONG]);
    let result = parse_ledger_path(path);
    let long = key.len() == 64;
    let (links, voids) = (is(class, b"links"), is(class, b"voids"));
    let (sessions, tombstones) = (is(class, b"sessions"), is(class, b"tombstones"));
    let (right, k, r) = match result {
        Some(LedgerPath::Link { commit, record }) => (links, commit, record),
        Some(LedgerPath::Void { commit, record }) => (voids, commit, record),
        Some(LedgerPath::Session { session, record }) => (sessions && long, session, record),
        Some(LedgerPath::Tombstone { session, record }) => (tombstones && long, session, record),
        None => (
            !(links || voids || long && (sessions || tombstones)),
            key,
            LONG,
        ),
    };
    assert!(right && is_same(k, key) && is_same(r, LONG) && cuts_made() == 3);
}

/// Whether `read` is what a parser of a session's ref has to give for this directory and ID, if the
/// name began as it should.
fn is_the_session(read: Option<&str>, dir: &str, id: &str, began: bool) -> bool {
    let valid = began && is_hex(id.as_bytes(), 64) && is_fan_out(dir, id);
    let right = match read {
        Some(read) => valid && is_same(read, id),
        None => !valid,
    };
    right && cuts_made() == usize::from(began)
}

/// `parse_session_ref` accepts exactly `refs/register/sessions/<ss>/<session id>` and gives back the
/// session ID. Bound: every ASCII name of 0 to 176 characters, and after the prefix any ASCII
/// directory of 0 to 3 characters with any ASCII ID of 0 to 65, or no delimiter.
#[kani::proof]
#[kani::unwind(67)]
#[kani::stub(str::split_once, split_anywhere)]
fn a_session_ref_is_read_as_built() {
    let name = any_text();
    let prefix = b"refs/register/sessions/";
    let began = stands(name.as_bytes(), 0, prefix);
    let rest = if began { &name[prefix.len()..] } else { "" };
    let (dir, id) = (part_up_to::<3>(), part_up_to::<65>());
    cuts_begin(rest, [dir, id]);
    if kani::any() {
        CUTS.store(0, Relaxed);
        assert!(parse_session_ref(name).is_none());
    } else {
        assert!(is_the_session(parse_session_ref(name), dir, id, began));
    }
}

/// `parse_remote_session_ref` accepts exactly `refs/register/remotes/<remote>/sessions/<ss>/<session
/// id>` for the remote that it is asked about, if that is a remote name, and gives back the
/// session ID. Bound: every ASCII remote of 6 characters, and the names as above. The remote only
/// takes part as a prefix that has to be there and as the argument of `is_remote_name`.
#[kani::proof]
#[kani::unwind(67)]
#[kani::stub(str::contains, contains_two_dots)]
#[kani::stub(str::split_once, split_anywhere)]
fn a_remote_session_ref_is_read_as_built() {
    let remote = any_ascii::<REMOTE>();
    let remote = remote.as_str();
    let name = any_text();
    let bytes = name.as_bytes();
    let began = is_remote(remote.as_bytes())
        && stands(bytes, 0, b"refs/register/remotes/")
        && stands(bytes, 22, remote.as_bytes())
        && stands(bytes, 22 + REMOTE, b"/sessions/");
    let rest = if began { &name[32 + REMOTE..] } else { "" };
    let (dir, id) = (part_up_to::<3>(), part_up_to::<65>());
    cuts_begin(rest, [dir, id]);
    if kani::any() {
        CUTS.store(0, Relaxed);
        assert!(parse_remote_session_ref(remote, name).is_none());
    } else {
        let read = parse_remote_session_ref(remote, name);
        assert!(is_the_session(read, dir, id, began));
    }
}

/// `parse_session_path` accepts exactly `snapshots/<snapshot id>/manifest` and
/// `snapshots/<snapshot id>/transcript`, tells them apart and gives back the snapshot ID. Bound:
/// every ASCII path of 0 to 176 characters, and after the prefix any ASCII ID of 0 to 65
/// characters with any ASCII file of 0 to 11, or no delimiter.
#[kani::proof]
#[kani::unwind(67)]
#[kani::stub(str::split_once, split_anywhere)]
fn a_session_path_is_read_as_built() {
    let path = any_text();
    let began = stands(path.as_bytes(), 0, b"snapshots/");
    let rest = if began { &path[10..] } else { "" };
    let (id, file) = (part_up_to::<65>(), part_up_to::<11>());
    cuts_begin(rest, [id, file]);
    if kani::any() {
        CUTS.store(0, Relaxed);
        assert!(parse_session_path(path).is_none());
        return;
    }
    let result = parse_session_path(path);
    let valid = began && is_hex(id.as_bytes(), 64);
    let (manifest, transcript) = (is(file, b"manifest"), is(file, b"transcript"));
    let right = match result {
        Some(SessionPath::Manifest { snapshot }) => valid && manifest && is_same(snapshot, id),
        Some(SessionPath::Transcript { snapshot }) => valid && transcript && is_same(snapshot, id),
        None => !(valid && (manifest || transcript)),
    };
    assert!(right && cuts_made() == usize::from(began));
}

/// `split_session_key` accepts exactly `<provider>:<native session id>` and gives back both parts.
/// Bound: any ASCII provider and any ASCII native ID of 0 to 33 characters each, or no delimiter.
/// That a native ID can have up to 128 is shown for its validator.
#[kani::proof]
#[kani::unwind(35)]
#[kani::stub(str::split_once, split_anywhere)]
fn a_session_key_is_split_into_its_parts() {
    DELIMITER.set(':');
    let key = any_text();
    let (provider, native) = (part_up_to::<33>(), part_up_to::<33>());
    cuts_begin(key, [provider, native]);
    if kani::any() {
        CUTS.store(0, Relaxed);
        assert!(split_session_key(key).is_none());
        return;
    }
    let valid = is_agent(provider.as_bytes()) && is_native(native.as_bytes());
    let right = match split_session_key(key) {
        Some(read) => valid && is_same(read.0, provider) && is_same(read.1, native),
        None => !valid,
    };
    assert!(right && cuts_made() == 1);
}

/// Stands in for `memchr`, the search of std for a byte: the first place of `byte` in up to 176
/// bytes. It has no loop.
fn first_place(byte: u8, bytes: &[u8]) -> Option<usize> {
    assert!(bytes.len() <= MAX_TEXT);
    // Each step looks at the places from the last to the first, so that the first one wins.
    let one = |found: Option<usize>, at: usize| {
        if at < bytes.len() && bytes[at] == byte {
            Some(at)
        } else {
            found
        }
    };
    let four = |found, at| one(one(one(one(found, at + 3), at + 2), at + 1), at);
    let sixteen = |found, at| four(four(four(four(found, at + 12), at + 8), at + 4), at);
    let half = |found, at| {
        sixteen(
            sixteen(
                sixteen(sixteen(sixteen(found, at + 64), at + 48), at + 32),
                at + 16,
            ),
            at,
        )
    };
    half(half(sixteen(None, 160), 80), 0)
}

/// `first_place` gives the answer of `memchr`. Bound: every byte in every ASCII text of 0 to 176
/// characters.
#[kani::proof]
#[kani::unwind(18)]
fn a_byte_is_found_as_by_std() {
    let text = any_text().as_bytes();
    let byte: u8 = kani::any();
    assert!(core::slice::memchr::memchr(byte, text) == first_place(byte, text));
}

/// `str::split_once` cuts an ASCII text at the first place of an ASCII delimiter: the delimiter
/// stands between the two pieces, it is not in the first one, and nothing else is left out. It
/// gives `None` only when the delimiter is not in the text. Bound: every ASCII text of 0 to 176
/// characters and every ASCII delimiter.
#[kani::proof]
#[kani::unwind(2)]
#[kani::stub(core::slice::memchr::memchr, first_place)]
fn a_text_is_cut_at_the_first_delimiter() {
    let text = any_text();
    let bytes = text.as_bytes();
    let delimiter = one();
    // Any place of the text: what holds for this one holds for all.
    let place: usize = kani::any();
    match text.split_once(delimiter.to_char()) {
        Some((before, after)) => {
            let at = before.len();
            assert!(at < bytes.len() && bytes[at] == delimiter.to_u8());
            assert!(is_same(before, &text[..at]) && is_same(after, &text[at + 1..]));
            assert!(place >= at || bytes[place] != delimiter.to_u8());
        }
        None => assert!(place >= bytes.len() || bytes[place] != delimiter.to_u8()),
    }
}
