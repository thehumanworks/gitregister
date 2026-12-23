//! Edges of `register_core::session_tree` that the vectors do not have.

use std::collections::BTreeSet;

use register_core::ids::{SessionKey, SnapshotId, Time};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::record::{
    Body, Manifest, Provider, Record, RecordError, Scope, SessionBody, SessionParts, Stats,
    StatsParts, TranscriptInfo,
};
use register_core::session_tree::{
    Judged, MAX_SNAPSHOTS, SessionTree, SessionTreeError, SessionTreeProblem,
};
use register_kernel::limits::{MAX_CANONICAL_BYTES, MAX_TIME};
use register_kernel::sha256::hex_digest;

use SessionTreeProblem::{
    BadFormat, Hash, Mode, Newer, NoFormat, NoManifest, NoTranscript, NotItsId, Repeated, Shape,
    Size, TooLarge, TooManySnapshots,
};

const SESSION: &str = "codex:a";
const FORMAT: &[u8] = b"gitregister-session 1\n";
/// Like a manifest of a later version: this version knows only the type and the version.
const NEWER_MANIFEST: &[u8] = br#"{"more":[],"t":"snapshot","v":2}"#;

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

fn manifest(session: &str, ended: u64, transcript: &[u8]) -> Manifest {
    let session = key(session);
    let counts = StatsParts {
        prompts: 1,
        responses: 1,
        tools: 0,
        redactions: 0,
        tokens: None,
    };
    let info = TranscriptInfo::new(transcript.len() as u64, "x", &hex_digest(transcript));
    let body = SessionBody::new(SessionParts {
        provider: Provider::new(session.provider(), None, None, None, None).unwrap(),
        session,
        parent: None,
        started: None,
        ended: Time::new(ended).unwrap(),
        stats: Stats::new(counts).unwrap(),
        transcript: info.unwrap(),
        replaces: vec![],
        scope: Scope::Repo,
    });
    Manifest::new(body.unwrap(), Some("a title".into())).unwrap()
}

/// The files of a tree. Tests change them before they are read.
#[derive(Clone)]
struct Files(Vec<(String, u32, Vec<u8>)>);

impl Files {
    fn new(format: &[u8]) -> Files {
        Files(vec![("format".into(), MODE_FILE, format.to_vec())])
    }

    fn add(mut self, path: &str, bytes: &[u8]) -> Files {
        self.0.push((path.into(), MODE_FILE, bytes.to_vec()));
        self
    }

    fn snapshot(self, manifest: &Manifest, transcript: &[u8]) -> Files {
        self.add(&manifest_path(manifest), manifest.encode())
            .add(&transcript_path(manifest), transcript)
    }

    fn without(mut self, path: &str) -> Files {
        let before = self.0.len();
        self.0.retain(|file| file.0 != path);
        assert_eq!(self.0.len() + 1, before, "{path}");
        self
    }

    fn with_mode(mut self, path: &str, mode: u32) -> Files {
        self.0.iter_mut().find(|file| file.0 == path).unwrap().1 = mode;
        self
    }

    fn leaves(&self) -> Vec<Leaf<'_>> {
        let files = self.0.iter();
        files
            .map(|(path, mode, bytes)| Leaf {
                path,
                mode: *mode,
                content: Content::Bytes(bytes),
            })
            .collect()
    }

    fn read(&self) -> Result<SessionTree, SessionTreeError> {
        SessionTree::read(&key(SESSION), self.leaves())
    }

    fn refused(&self) -> (String, SessionTreeProblem) {
        let error = self.read().expect_err("a refusal");
        (error.path, error.problem)
    }
}

fn manifest_path(manifest: &Manifest) -> String {
    format!("snapshots/{}/manifest", manifest.snapshot_id().as_str())
}

fn transcript_path(manifest: &Manifest) -> String {
    format!("snapshots/{}/transcript", manifest.snapshot_id().as_str())
}

/// Two snapshots of the session, sorted by ID, with their transcripts.
fn two() -> [(Manifest, Vec<u8>); 2] {
    let mut both = [&b"one"[..], b"three"].map(|t| (manifest(SESSION, 7, t), t.to_vec()));
    both.sort_by_key(|(manifest, _)| manifest.snapshot_id().clone());
    both
}

/// A valid tree with both.
fn good() -> Files {
    two()
        .iter()
        .fold(Files::new(FORMAT), |files, (manifest, transcript)| {
            files.snapshot(manifest, transcript)
        })
}

// REQ-NFR-007
#[test]
fn a_format_file_with_a_larger_number_is_newer_and_any_other_text_is_bad() {
    let long = [b"gitregister-session 1".as_slice(), &[b'0'; 100_000], b"\n"].concat();
    let newer: [&[u8]; 6] = [
        b"gitregister-session 2\n",
        b"gitregister-session 9\n",
        b"gitregister-session 10\n",
        b"gitregister-session 11\n",
        b"gitregister-session 18446744073709551617\n",
        &long,
    ];
    for format in newer {
        // Also when the rest makes no sense to this version.
        for files in [
            Files::new(format),
            Files::new(format).add("blobs/x", b""),
            Files::new(format).add("a", b""),
        ] {
            assert_eq!(files.refused(), ("format".into(), Newer));
        }
    }
    let bad: [&[u8]; 14] = [
        b"",
        b"\n",
        b"gitregister-session 1",
        b"gitregister-session 1 \n",
        b"gitregister-session 1\n\n",
        b"gitregister-session 2",
        b"gitregister-session 2\r\n",
        b"gitregister-session 2 \n",
        b"gitregister-session \n",
        b"gitregister-session 0\n",
        b"gitregister-session 02\n",
        b"gitregister-session +2\n",
        b"gitregister-session 2a\n",
        b"gitregister-ledger 2\n",
    ];
    for format in bad {
        let refused = Files::new(format).refused();
        assert_eq!(refused, ("format".into(), BadFormat), "{format:?}");
    }
}

// REQ-NFR-007
#[test]
fn a_newer_manifest_is_reported_before_any_other_problem() {
    // Its hash is not the directory, which this version does not judge.
    let path = format!("snapshots/{}/manifest", "e".repeat(64));
    let newer = good().add(&path, NEWER_MANIFEST);
    let expected = (path.clone(), Newer);
    assert_eq!(newer.refused(), expected);
    let [(first, _), (second, _)] = &two();
    let cases = [
        newer.clone().add("a", b""),
        newer.clone().add("snapshots/z", b""),
        newer.clone().without("format"),
        newer.clone().without(&manifest_path(first)),
        newer.clone().without(&transcript_path(second)),
        newer.clone().with_mode("format", 0o120_000),
        newer.clone().with_mode(&path, 0o100_755),
        newer.clone().add(&path, NEWER_MANIFEST),
        newer.clone().add(&path, first.encode()),
    ];
    for files in cases {
        assert_eq!(files.refused(), expected);
    }
    // Two newer files: the first of them.
    let both = Files::new(b"gitregister-session 2\n").add(&path, NEWER_MANIFEST);
    assert_eq!(both.refused(), ("format".into(), Newer));
}

// REQ-NFR-008
#[test]
fn the_first_problem_in_path_order_is_reported() {
    let [(a, _), (b, _)] = &two();
    let (a_manifest, a_transcript) = (manifest_path(a), transcript_path(a));
    let (b_manifest, b_transcript) = (manifest_path(b), transcript_path(b));
    let a_notes = a_manifest.replace("manifest", "notes");
    let cases = [
        (good().add("a", b"").without("format"), "a", Shape),
        (good().add("g", b"").without("format"), "format", NoFormat),
        // A file that is missing counts at its path, also when a later file is broken.
        (
            good().without(&a_transcript).with_mode(&b_manifest, 0),
            &a_transcript,
            NoTranscript,
        ),
        (
            good().without(&b_transcript).with_mode(&a_manifest, 0),
            &a_manifest,
            Mode,
        ),
        (
            good().without(&a_manifest).without(&b_transcript),
            &a_manifest,
            NoManifest,
        ),
        (
            good().without(&a_transcript).without(&b_manifest),
            &a_transcript,
            NoTranscript,
        ),
        (
            good().without(&a_transcript).add(&a_notes, b""),
            &a_notes,
            Shape,
        ),
        (
            good().without(&a_manifest).add(&a_notes, b""),
            &a_manifest,
            NoManifest,
        ),
        // Also when the file beside it is broken.
        (
            good().without(&a_manifest).with_mode(&a_transcript, 0),
            &a_manifest,
            NoManifest,
        ),
        // A file that is there and broken is not missing.
        (
            good().with_mode(&a_transcript, 0o040_000),
            &a_transcript,
            Mode,
        ),
        (
            good().without(&a_manifest).add(&a_manifest, b.encode()),
            &a_manifest,
            NotItsId,
        ),
        (good().add(&b_transcript, b"three"), &b_transcript, Repeated),
        (good().add("format", FORMAT), "format", Repeated),
        (good().add("", b""), "", Shape),
    ];
    for (files, path, problem) in cases {
        assert_eq!(files.refused(), (path.to_string(), problem));
        let mut leaves = files.leaves();
        leaves.reverse();
        let reversed = SessionTree::read(&key(SESSION), leaves);
        assert_eq!(reversed, files.read());
    }
}

// REQ-NFR-008
#[test]
fn a_file_that_must_be_loaded_is_too_large_when_it_is_not() {
    let id = "e".repeat(64);
    let path = format!("snapshots/{id}/manifest");
    // The largest that is looked at. It is not canonical, and that is another problem.
    let largest = good().add(&path, &vec![b' '; MAX_CANONICAL_BYTES]);
    let (_, problem) = largest.refused();
    assert!(matches!(
        problem,
        SessionTreeProblem::Manifest(RecordError::NotCanonical(_))
    ));
    let larger = good().add(&path, &vec![b' '; MAX_CANONICAL_BYTES + 1]);
    assert_eq!(larger.refused(), (path.clone(), TooLarge));

    let files = good();
    let [(first, _), _] = &two();
    for path in ["format", &manifest_path(first)] {
        let mut leaves = files.leaves();
        let leaf = leaves.iter_mut().find(|leaf| leaf.path == path).unwrap();
        leaf.content = Content::Measured {
            bytes: 1,
            sha256: &id,
        };
        let error = SessionTree::read(&key(SESSION), leaves).unwrap_err();
        assert_eq!((&*error.path, error.problem), (path, TooLarge));
    }
}

// REQ-LEDGER-003
#[test]
fn a_measured_transcript_counts_like_its_bytes() {
    let files = good();
    let [(first, transcript), _] = &two();
    let path = transcript_path(first);
    let hashes: Vec<String> = files.0.iter().map(|file| hex_digest(&file.2)).collect();
    let mut leaves = files.leaves();
    for (leaf, sha256) in leaves.iter_mut().zip(&hashes) {
        if let Content::Bytes(bytes) = leaf.content
            && leaf.path.ends_with("/transcript")
        {
            let bytes = bytes.len() as u64;
            leaf.content = Content::Measured { bytes, sha256 };
        }
    }
    let read = |leaves: &[Leaf<'_>]| SessionTree::read(&key(SESSION), leaves.iter().copied());
    assert_eq!(read(&leaves), files.read());

    let at = leaves.iter().position(|leaf| leaf.path == path).unwrap();
    let (size, right) = (transcript.len() as u64, hex_digest(transcript));
    let (other, upper) = (hex_digest(b"other"), right.to_uppercase());
    let cases = [
        (size + 1, &*right, Size),
        (size - 1, &right, Size),
        (u64::MAX, &right, Size),
        (size + 1, &other, Size),
        (size, &other, Hash),
        (size, &upper, Hash),
        (size, "", Hash),
    ];
    for (bytes, sha256, problem) in cases {
        leaves[at].content = Content::Measured { bytes, sha256 };
        let path = path.clone();
        assert_eq!(read(&leaves), Err(SessionTreeError { path, problem }));
    }
}

fn ledger_of(manifests: &[&Manifest]) -> Ledger {
    let mut ledger = Ledger::new();
    for manifest in manifests {
        let entry = Body::Session(manifest.entry().clone());
        assert!(ledger.insert(Record::new(entry).unwrap()));
    }
    ledger
}

// REQ-STORE-002
#[test]
fn a_tree_without_snapshots_is_valid_and_has_no_commit() {
    let empty = Files::new(FORMAT).read().unwrap();
    assert_eq!(empty.snapshots(), Vec::<&SnapshotId>::new());
    assert_eq!(empty.commit(&"0".repeat(40)), None);
    let [(a, _), (b, _)] = &two();
    let ledger = ledger_of(&[a, b]);
    assert_eq!(empty.judge(&ledger), Judged::default());
    assert_eq!(empty.merge(&empty, &ledger), vec![]);
    let full = good().read().unwrap();
    let kept = |from_theirs| [a, b].map(|one| (one.snapshot_id().clone(), from_theirs));
    assert_eq!(empty.merge(&full, &ledger), kept(true));
    assert_eq!(full.merge(&empty, &ledger), kept(false));
}

// REQ-STORE-002
#[test]
fn a_ledger_without_the_session_uses_nothing() {
    let tree = good().read().unwrap();
    let other = manifest("codex:b", 7, b"one");
    for ledger in [Ledger::new(), ledger_of(&[&other])] {
        let judged = tree.judge(&ledger);
        assert_eq!(judged.ignored.iter().collect::<Vec<_>>(), tree.snapshots());
        assert_eq!((judged.used, judged.mismatched), (vec![], vec![]));
        assert_eq!(tree.merge(&tree, &ledger), vec![]);
    }
}

// REQ-NFR-008
#[test]
fn a_tree_of_another_session_adds_nothing_to_a_merge() {
    let other = manifest("codex:b", 7, b"one");
    let files = Files::new(FORMAT).snapshot(&other, b"one");
    let theirs = SessionTree::read(&key("codex:b"), files.leaves()).unwrap();
    let ours = good().read().unwrap();
    let [(a, _), (b, _)] = &two();
    let ledger = ledger_of(&[a, b, &other]);
    assert_eq!(theirs.judge(&ledger).used, [other.snapshot_id().clone()]);
    assert_eq!(ours.merge(&theirs, &ledger), ours.merge(&ours, &ledger));
    assert_eq!(theirs.merge(&ours, &ledger), theirs.merge(&theirs, &ledger));
}

/// This many snapshots of the session, sorted by ID, with their transcripts.
fn many(count: usize) -> Vec<(Manifest, Vec<u8>)> {
    let one = |number: usize| {
        let transcript = number.to_string().into_bytes();
        (manifest(SESSION, 7, &transcript), transcript)
    };
    let mut all: Vec<_> = (0..count).map(one).collect();
    all.sort_by_key(|(manifest, _)| manifest.snapshot_id().clone());
    all
}

fn files_of(snapshots: &[(Manifest, Vec<u8>)]) -> Files {
    let empty = Files::new(FORMAT);
    snapshots
        .iter()
        .fold(empty, |files, (manifest, transcript)| {
            files.snapshot(manifest, transcript)
        })
}

// REQ-NFR-008, REQ-CAPTURE-005
#[test]
fn a_tree_with_more_snapshots_than_the_limit_is_refused() {
    assert_eq!(MAX_SNAPSHOTS, 511);
    let all = many(513);
    let full = files_of(&all[..511]);
    assert_eq!(full.read().unwrap().snapshots().len(), 511);
    // Any 511 are too few, wherever the missing one would be.
    assert!(files_of(&all[1..512]).read().is_ok());

    let more = files_of(&all[..512]);
    let last = manifest_path(&all[511].0);
    assert_eq!(more.refused(), (last.clone(), TooManySnapshots));
    // The first that is too many, and not the last.
    assert_eq!(files_of(&all).refused(), (last.clone(), TooManySnapshots));

    // A directory counts whatever is in it, and the first problem in path order is reported.
    let second = transcript_path(&all[1].0);
    let broken = more.clone().without(&second);
    assert_eq!(broken.refused(), (second, NoTranscript));
    let halves = more.clone().without(&last);
    assert_eq!(halves.refused(), (last.clone(), NoManifest));
    let halves = more.clone().without(&transcript_path(&all[511].0));
    assert_eq!(halves.refused(), (last.clone(), TooManySnapshots));
    // A later version may allow more.
    let newer = files_of(&all[..512]).without("format");
    let newer = newer.add("format", b"gitregister-session 2\n");
    assert_eq!(newer.refused(), ("format".into(), Newer));
    // Not a snapshot twice.
    let twice = full.add(&manifest_path(&all[510].0), b"");
    assert_eq!(twice.refused(), (manifest_path(&all[510].0), Repeated));
}

// REQ-NFR-008: a tree with too many snapshots is refused before a manifest is read or a transcript is compared, so what
// is wrong with their content is not found. What the paths, the modes, the sizes and the file `format` show comes as it always does.
#[test]
fn the_content_of_a_tree_with_too_many_snapshots_is_not_looked_at() {
    let all = many(512);
    let more = files_of(&all);
    let too_many = (manifest_path(&all[511].0), TooManySnapshots);
    let (first, transcript) = (manifest_path(&all[0].0), transcript_path(&all[0].0));
    let with = |path: &str, bytes: &[u8]| more.clone().without(path).add(path, bytes);
    let of_other = manifest("codex:b", 7, b"one");
    for files in [
        with(&first, b"nonsense"),
        with(&first, all[1].0.encode()),
        with(&first, of_other.encode()),
        // A newer version that has more snapshots says so in the file `format` (FORMATS section 4).
        with(&first, NEWER_MANIFEST),
        with(&transcript, b"another size"),
        with(&transcript, &vec![b'x'; all[0].1.len()]),
    ] {
        assert_eq!(files.refused(), too_many);
    }
    // One snapshot less, and the content counts again.
    let full = files_of(&all[..511]).without(&first);
    let full = full.add(&first, NEWER_MANIFEST);
    assert_eq!(full.refused(), (first.clone(), Newer));

    let last = transcript_path(&all[511].0);
    let cases = [
        (more.clone().add("a", b""), "a", Shape),
        (more.clone().add("snapshots/z", b""), "snapshots/z", Shape),
        (more.clone().with_mode(&transcript, 0), &transcript, Mode),
        (more.clone().add(&first, b""), &first, Repeated),
        (more.clone().without(&first), &first, NoManifest),
        (more.clone().without("format"), "format", NoFormat),
        (with("format", b"x"), "format", BadFormat),
        (
            with(&first, &vec![b' '; MAX_CANONICAL_BYTES + 1]),
            &first,
            TooLarge,
        ),
    ];
    for (files, path, problem) in cases {
        let expected = match path {
            // Behind the first that is too many.
            "snapshots/z" => too_many.clone(),
            path => (path.to_string(), problem),
        };
        assert_eq!(files.refused(), expected);
    }
    for files in [more.clone().with_mode(&last, 0), more.without(&last)] {
        assert_eq!(files.refused(), too_many);
    }
}

// REQ-CAPTURE-005: FORMATS section 4, "at most 511 snapshots".
#[test]
fn a_merge_keeps_the_smallest_ids_up_to_the_limit() {
    let all = many(700);
    let manifests: Vec<&Manifest> = all.iter().map(|(manifest, _)| manifest).collect();
    let ledger = ledger_of(&manifests);
    let tree = |chosen: &dyn Fn(usize) -> bool| {
        let some = (0..700).filter(|at| chosen(*at)).map(|at| all[at].clone());
        files_of(&some.collect::<Vec<_>>()).read().unwrap()
    };
    let first = |count: usize| -> Vec<SnapshotId> {
        let ids = manifests.iter().map(|one| one.snapshot_id().clone());
        ids.take(count).collect()
    };
    let ids = |kept: Vec<(SnapshotId, bool)>| -> Vec<SnapshotId> {
        kept.into_iter().map(|(id, _)| id).collect()
    };
    // Exactly full, and one more, whichever side has it.
    let (even, odd) = (tree(&|at| at % 2 == 0), tree(&|at| at % 2 == 1));
    let odd_below = |end: usize| tree(&move |at| at % 2 == 1 && at < end);
    let even_below = |end: usize| tree(&move |at| at % 2 == 0 && at < end);
    assert_eq!(
        ids(even_below(511).merge(&odd_below(511), &ledger)),
        first(511)
    );
    assert_eq!(
        ids(even_below(512).merge(&odd_below(512), &ledger)),
        first(511)
    );
    for (ours, theirs) in [(&even, &odd), (&odd, &even)] {
        let kept = ours.merge(theirs, &ledger);
        for (at, (_, from_theirs)) in kept.iter().enumerate() {
            let is_ours = std::ptr::eq(ours, &even) == (at % 2 == 0);
            assert_eq!(*from_theirs, !is_ours);
        }
        assert_eq!(ids(kept), first(511));
    }

    // In whatever order three copies meet, the same is left. What the ledger removed takes no place.
    let third = |rest: usize| tree(&move |at| at % 3 == rest);
    let (a, b, c) = (third(0), third(1), third(2));
    let joined = |one: &SessionTree, other: &SessionTree| {
        let kept: BTreeSet<SnapshotId> = ids(one.merge(other, &ledger)).into_iter().collect();
        tree(&|at| kept.contains(manifests[at].snapshot_id()))
    };
    for (one, two, three) in [(&a, &b, &c), (&c, &a, &b), (&b, &c, &a)] {
        assert_eq!(ids(joined(one, two).merge(three, &ledger)), first(511));
        assert_eq!(ids(one.merge(&joined(two, three), &ledger)), first(511));
    }
    let fewer = ledger_of(&manifests[100..]);
    let expected: Vec<SnapshotId> = first(611)[100..].to_vec();
    assert_eq!(ids(even.merge(&odd, &fewer)), expected);
}

// REQ-STORE-002
#[test]
fn a_commit_needs_a_commit_style_id_and_takes_any_time() {
    let tree_at = |ended| {
        let one = manifest(SESSION, ended, b"one");
        let files = Files::new(FORMAT).snapshot(&one, b"one");
        files.read().unwrap()
    };
    let tree = tree_at(0);
    let hex = |length| "a".repeat(length);
    let not_ids = [
        String::new(),
        hex(39),
        hex(41),
        hex(63),
        hex(65),
        hex(40).to_uppercase(),
        format!("{}\n", hex(40)),
        format!("{}\nparent", hex(33)),
    ];
    for id in not_ids {
        assert_eq!(tree.commit(&id), None, "{id:?}");
    }
    let session = hex_digest(SESSION.as_bytes());
    for (ended, id) in [(0, hex(40)), (MAX_TIME, hex(64))] {
        let who = format!("gitregister <gitregister@localhost> {ended} +0000");
        let expected =
            format!("tree {id}\nauthor {who}\ncommitter {who}\n\nsession {session}\n").into_bytes();
        assert_eq!(tree_at(ended).commit(&id), Some(expected));
    }
}

// REQ-NFR-006, REQ-NFR-008
#[test]
fn an_error_names_the_path_escaped_and_says_what_is_wrong() {
    let all = [
        (NoFormat, "missing"),
        (BadFormat, "format"),
        (Newer, "update gitregister"),
        (Mode, "100644"),
        (Shape, "no file at such a path"),
        (TooLarge, "larger"),
        (
            SessionTreeProblem::Manifest(RecordError::MissingKey("ended")),
            "`ended` is missing",
        ),
        (NotItsId, "another snapshot ID"),
        (SessionTreeProblem::OtherSession, "another session"),
        (NoManifest, "manifest of this transcript is missing"),
        (NoTranscript, "transcript of this snapshot is missing"),
        (Size, "size"),
        (Hash, "hash"),
        (Repeated, "more than once"),
        (TooManySnapshots, "at most 511 snapshots"),
    ];
    for (problem, words) in all {
        let is_newer = problem == Newer;
        let path = "a\n\u{1b}[31m\u{202e}b".to_string();
        let text = SessionTreeError { path, problem }.to_string();
        assert!(text.contains(words), "{text}");
        assert!(
            text.contains(r"a\n\u{1b}[31m\u{202e}b: ") || is_newer && text.contains(r"\u{1b}"),
            "{text}"
        );
        assert!(!text.contains(|c: char| c.is_control()), "{text:?}");
        // A tree that a newer version wrote is not called invalid.
        assert_eq!(text.contains("not a valid session tree"), !is_newer);
    }
}
