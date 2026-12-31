//! What the errors and results say, to a person and to a developer.

use register_host::transport::{End, NoAnswer, Pushed, TransportError, Words};
use register_host::{HostError, StoreError};

use crate::answers::commit;
use crate::session;

// REQ-NFR-006, REQ-NFR-008: an error says what to do, and leaves the words of the remote to the caller.
#[test]
fn an_error_says_what_to_do() {
    let words = Words::Passed("PLANTED".to_string());
    let unreachable = |why| {
        let words = words.clone();
        TransportError::Unreachable { why, words }
    };
    let a = commit('a');
    let id = a.as_str();
    let incomplete = |missing: Option<&str>| TransportError::Incomplete {
        commit: a.clone(),
        missing: missing.map(str::to_string),
    };
    let not_whole = |missing: Option<&str>| TransportError::NotWhole {
        name: session('7'),
        commit: a.clone(),
        missing: missing.map(str::to_string),
    };
    for (error, parts) in [
        (
            HostError::NoStore.into(),
            vec![HostError::NoStore.to_string()],
        ),
        (StoreError::Busy.into(), vec![StoreError::Busy.to_string()]),
        (
            unreachable(NoAnswer::NoRepository),
            vec!["git remote -v".to_string()],
        ),
        (
            unreachable(NoAnswer::PasswordWanted),
            vec!["credential helper".to_string()],
        ),
        (
            unreachable(NoAnswer::Other),
            vec!["git ls-remote".to_string()],
        ),
        (
            TransportError::NotFetched {
                commit: a.clone(),
                words: words.clone(),
            },
            vec![id.to_string(), "again".to_string()],
        ),
        (
            incomplete(Some("x\x1b")),
            vec![
                id.to_string(),
                r"the object x\u{1b} is missing".to_string(),
                "--restore".to_string(),
            ],
        ),
        (incomplete(None), vec![format!("all of {id}. ")]),
        (
            TransportError::NotInStore {
                name: session('7'),
                expected: a.clone(),
            },
            vec![
                id.to_string(),
                session('7').as_str().to_string(),
                "git register fetch".to_string(),
            ],
        ),
        (
            TransportError::NotAfter {
                expected: a.clone(),
            },
            vec![id.to_string()],
        ),
        (
            TransportError::NotCommit {
                name: session('7'),
                id: a.clone(),
            },
            vec![
                format!("{id} for {}", session('7').as_str()),
                "not a commit".to_string(),
            ],
        ),
        (
            not_whole(Some("x\x1b")),
            vec![
                format!("all of {id}, "),
                session('7').as_str().to_string(),
                r"the object x\u{1b} is missing".to_string(),
                "git register repair".to_string(),
            ],
        ),
        (
            not_whole(None),
            vec![format!("{}. ", session('7').as_str())],
        ),
    ] {
        let text = error.to_string();
        for part in parts {
            assert!(text.contains(&part), "{text}");
        }
        assert!(
            !text.contains("PLANTED") && !text.contains('\x1b'),
            "{text}"
        );
        assert!(text.ends_with('.'), "{text}");
        // A run that ends with it can have pushed something else before.
        let text = text.to_lowercase();
        assert!(!text.contains("nothing was pushed"), "{text}");
    }
}

// REQ-NFR-006, ARCHITECTURE section 5.5: why words are held back is said with what shows them, so the error does not say it a
// second time. Another reason is told as ever.
#[test]
fn an_error_without_words_leaves_what_shows_them_to_the_caller() {
    let said = |why| {
        let words = Words::HeldBack { status: 128 };
        TransportError::Unreachable { why, words }.to_string()
    };
    assert_eq!(said(NoAnswer::Other), "The remote gave no answer.");
    assert!(said(NoAnswer::NoRepository).contains("git remote -v"));
    assert!(said(NoAnswer::PasswordWanted).contains("credential helper"));
}

// REQ-NFR-006: what a developer sees of an error has all but the words of the remote.
#[test]
fn the_words_of_a_remote_are_in_no_debug_text() {
    let words = || Words::Passed("PLANTED".to_string());
    let (a, name) = (commit('a'), session('7'));
    let (commit, expected) = (a.clone(), a.clone());
    let why = NoAnswer::Other;
    let id = "CommitId(\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\")";
    for (error, text) in [
        (HostError::NoStore.into(), "Host(NoStore)".to_string()),
        (StoreError::Busy.into(), "Store(Busy)".to_string()),
        (
            TransportError::Unreachable {
                why,
                words: words(),
            },
            "Unreachable { why: Other, .. }".to_string(),
        ),
        (
            TransportError::NotFetched {
                commit: commit.clone(),
                words: words(),
            },
            format!("NotFetched {{ commit: {id}, .. }}"),
        ),
        (
            TransportError::Incomplete {
                commit: commit.clone(),
                missing: None,
            },
            format!("Incomplete {{ commit: {id}, missing: None }}"),
        ),
        (
            TransportError::NotCommit {
                name: name.clone(),
                id: commit.clone(),
            },
            format!("NotCommit {{ name: {name:?}, id: {id} }}"),
        ),
        (
            TransportError::NotWhole {
                name: name.clone(),
                commit,
                missing: None,
            },
            format!("NotWhole {{ name: {name:?}, commit: {id}, missing: None }}"),
        ),
        (
            TransportError::NotAfter {
                expected: expected.clone(),
            },
            format!("NotAfter {{ expected: {id} }}"),
        ),
        (
            TransportError::NotInStore {
                name: name.clone(),
                expected,
            },
            format!("NotInStore {{ name: {name:?}, expected: {id} }}"),
        ),
    ] {
        assert_eq!(format!("{error:?}"), text);
    }
    let pushed = Pushed {
        ends: vec![(name.clone(), End::Moved)],
        at: Vec::new(),
        no_answer: Some(why),
        words: words(),
    };
    let text =
        format!("Pushed {{ ends: [({name:?}, Moved)], at: [], no_answer: Some(Other), .. }}");
    assert_eq!(format!("{pushed:?}"), text);
}

// REQ-INST-005: the invocation changes the advice, never a path or the name of a missing object.
#[test]
fn only_the_suggested_command_uses_the_invocation_name() {
    let path = "folder/`git register repair`".to_string();
    let store = StoreError::LockedByGit { path: path.clone() };
    let remote = TransportError::Incomplete {
        commit: commit('a'),
        missing: Some(path.clone()),
    };
    let prompt = TransportError::Unreachable {
        why: NoAnswer::PasswordWanted,
        words: Words::HeldBack { status: 128 },
    };
    for program in ["gitregister", "git register"] {
        let lock = store.for_program(program).to_string();
        assert!(lock.contains(&path));
        assert!(lock.contains(&format!("`{program} repair --nothing-running`")));
        let fetch = remote.for_program(program).to_string();
        assert!(fetch.contains(&path));
        assert!(fetch.contains(&format!("`{program} sync --restore <remote>`")));
        let failed = prompt.for_program(program).to_string();
        assert!(failed.contains(&format!("`{program} sync`")));
    }
}
