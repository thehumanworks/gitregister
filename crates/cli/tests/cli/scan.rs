//! What `scan` looks at: how far back, which files, which commits.

mod files;
mod reflog;
mod since;

use register_cli::scan::{bound, is_strict};
use register_core::ids::Time;
use register_core::scan::Bound;

use crate::{Fixture, git, real, write};

// REQ-CAPTURE-007 (ARCHITECTURE section 5.10): what the user says counts, and else the first `init`. When nobody knows that, the
// words name the three forms.
#[test]
fn the_bound_is_what_the_user_says_or_the_first_init() {
    let fixture = Fixture::with_store("sha1");
    let layout = fixture.layout();
    let of = |asked| bound(&mut real(&fixture.code), &layout, asked);
    let from = |at| Ok(Bound::From(Time::new(at).unwrap()));
    let names_the_forms = |found: Result<Bound, String>| {
        let words = found.unwrap_err();
        assert!(words.ends_with("or the word all."), "{words}");
        for form in ["--since", " 2026-12-01 ", " 2026-12-01T09:30:00+01:00,"] {
            assert!(words.contains(form), "{words}");
        }
        words
    };
    let of_nobody = names_the_forms(of(None));
    assert!(of_nobody.contains("it is not known when"), "{of_nobody}");

    let file = format!("{}/state/since", fixture.register());
    write(&file, br#"{"at":1790000000,"t":"since","v":1}"#);
    assert_eq!(of(None), from(1_790_000_000));
    assert_eq!(of(Some("2026-12-01")), from(1_796_083_200));
    assert_eq!(of(Some("all")), Ok(Bound::All));
    let wrong = names_the_forms(of(Some("hunter2")));
    assert!(!wrong.contains("hunter2"), "{wrong}");
    // Of a file that says nothing nobody guesses.
    for content in ["", r#"{"at":1,"t":"since","v":2}"#, r#"{"at":1}"#] {
        write(&file, content.as_bytes());
        assert_eq!(names_the_forms(of(None)), of_nobody);
        assert_eq!(of(Some("2026-12-01")), from(1_796_083_200));
    }
}

// REQ-CAPTURE-008: every way in which Git writes a boolean, and which of several counts. A wrong value stops the command that asks, and
// not one that has no use for it.
#[test]
fn strict_is_a_boolean_of_git() {
    let fixture = Fixture::with_store("sha1");
    let config = format!("{}/.git/config", fixture.code);
    let own = std::fs::read_to_string(&config).unwrap();
    let set = |lines: &str| {
        write(&config, format!("{own}[register]\n{lines}").as_bytes());
        is_strict(&mut real(&fixture.code), "gitregister")
    };
    for (lines, expected) in [
        ("", false),
        ("strict = true\n", true),
        ("strict = YES\n", true),
        ("strict = on\n", true),
        ("strict = 1\n", true),
        ("strict = 2\n", true),
        ("strict\n", true),
        ("Strict = True\n", true),
        ("strict = false\n", false),
        ("strict = No\n", false),
        ("strict = off\n", false),
        ("strict = 0\n", false),
        ("strict =\n", false),
        ("strict = true\nstrict = false\n", false),
        ("strict = false\nstrict = true\n", true),
        ("stricter = true\n", false),
    ] {
        assert_eq!(set(lines), Ok(expected), "{lines:?}");
    }
    let words = set("strict = hunter2\n").unwrap_err();
    let expected = "register.strict is neither true nor false. Run 'git config --show-origin --get-all register.strict' to see where it is set, and correct it there.";
    assert_eq!(words, expected);
    let ran = fixture.run(&["drain"]);
    assert_eq!((ran.status, ran.err.as_str()), (0, ""));
    // The one that the user has for every repository holds here too.
    write(&config, own.as_bytes());
    let home = fixture.dir.at("home");
    write(
        &format!("{home}/.gitconfig"),
        b"[register]\nstrict = true\n",
    );
    let found = is_strict(&mut real(&fixture.code), "gitregister");
    assert_eq!(found, Ok(true));
    git(&fixture.code, &["config", "register.strict", "false"]);
    let found = is_strict(&mut real(&fixture.code), "gitregister");
    assert_eq!(found, Ok(false));
}
