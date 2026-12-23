//! `register.exclude`: which sessions `import` leaves out, compared with what Git finds for the same pathspecs.

use std::fs;
use std::os::unix::fs::symlink;

use register_core::capture::Exclude;
use register_core::json::Json;

use crate::import::{EXAMPLE, word};
use crate::machines::watched;
use crate::{Fixture, git, real, run_on, write};

// REQ-PRIV-004: a session that changed an excluded file is not captured, however its transcript names the file.
#[test]
fn a_session_that_changed_an_excluded_file_is_left_out() {
    let fixture = Fixture::with_store("sha1");
    let inside = EXAMPLE.replace("/work/project", &fixture.code);
    fixture.configure("register.exclude", "private");
    assert_eq!(word(&fixture.imported(&inside)), "captured");
    let refs = fixture.refs();
    fixture.configure("register.exclude", "src/*.rs");
    let state = fs::read(fixture.state_file()).unwrap();
    let relative = inside.replace(&format!("\"{}/src/a.rs\"", fixture.code), "\"src/a.rs\"");
    assert_ne!(relative, inside);
    // The call has no directory of its own, so the name starts at the one of the header.
    let below = relative
        .replacen(&fixture.code, &format!("{}/src", fixture.code), 1)
        .replace("\"src/a.rs\"]", "\"a.rs\"]");
    for content in [&inside, &relative, &below, &(inside.clone() + "more\n")] {
        assert_eq!(
            fixture.imported(content),
            "excluded: not captured  my-agent:run_42\n  The session changed a file that register.exclude names. Nothing new is recorded.\n"
        );
    }
    assert_eq!(fixture.refs(), refs);
    assert_eq!(fs::read(fixture.state_file()).unwrap(), state);
    // Only changed files count, and not what else a transcript names.
    let read_only = inside.replace("\"files\"", "\"seen\"");
    assert_eq!(word(&fixture.imported(&read_only)), "captured");
}

/// A repository with a directory `private`, which is excluded, one `src`, and links to both: `link` beside the repository
/// is its other name, and `alias`, `public`, `one.txt`, `top` and `away` in it lead to `private`, to `src`, to a file in
/// `private`, to the root and out of the repository.
fn with_links() -> Fixture {
    let fixture = Fixture::with_store("sha1");
    fixture.configure("register.exclude", "private/");
    let code = &fixture.code;
    for file in ["private/x", "private/deep/x", "src/a.rs"] {
        write(&format!("{code}/{file}"), b"x");
    }
    write(&fixture.dir.at("outside/deep/x"), b"x");
    symlink(code, fixture.dir.at("link")).unwrap();
    symlink("private", format!("{code}/alias")).unwrap();
    symlink("src", format!("{code}/public")).unwrap();
    symlink("private/x", format!("{code}/one.txt")).unwrap();
    symlink("/", format!("{code}/top")).unwrap();
    symlink(fixture.dir.at("outside/deep"), format!("{code}/away")).unwrap();
    fixture
}

/// A session that worked in `directory` and changed `file`.
fn session(directory: &str, file: &str) -> String {
    let session = EXAMPLE.replace("/work/project/src/a.rs", file);
    assert!(session.contains(&format!("\"files\":[\"{file}\"]")));
    session.replace("/work/project", directory)
}

/// What `import` says about a session: the result and the scope.
fn result(fixture: &Fixture, content: &str) -> (String, Option<String>) {
    fixture.put(content);
    let ran = fixture.run(&["import", "--json", &fixture.transcript()]);
    assert_eq!(ran.status, 0, "{}", ran.err);
    let json = ran.json();
    let text = |name: &str| json.get(name).and_then(Json::as_str).map(str::to_string);
    (text("result").unwrap(), text("scope"))
}

// REQ-PRIV-004: a file has as many names as there are links to it and to the directories above it. The session is left
// out when the one that the transcript has, or the one that the file really has, is excluded.
#[test]
fn an_excluded_file_is_known_by_every_name() {
    let fixture = with_links();
    let (code, link) = (&fixture.code, fixture.dir.at("link"));
    let outside = fixture.dir.at("outside");
    // Without its target a link still says where it led.
    symlink("private/lost", format!("{code}/lost.txt")).unwrap();
    symlink("lost.txt", format!("{code}/lost.too")).unwrap();
    symlink("private/none", format!("{code}/lost")).unwrap();
    symlink("loop", format!("{code}/loop")).unwrap();
    for (directory, file, is_excluded) in [
        // The repository by its other name.
        (&link, format!("{link}/private/x"), true),
        (&link, "private/x".to_string(), true),
        (&link, format!("{link}/private/deep/x"), true),
        (&link, format!("{link}/src/a.rs"), false),
        // A link inside it, to a directory and to a file.
        (code, format!("{code}/alias/x"), true),
        (code, format!("{code}/alias/deep/x"), true),
        (code, "alias/x".to_string(), true),
        (code, format!("{code}/one.txt"), true),
        (code, format!("{code}/public/a.rs"), false),
        (&link, format!("{link}/alias/x"), true),
        // Files and directories that were deleted since.
        (&link, format!("{link}/private/gone"), true),
        (&link, format!("{link}/private/gone/deep/x"), true),
        (code, format!("{code}/alias/gone/x"), true),
        (code, format!("{code}/gone/../alias/x"), true),
        (&link, format!("{link}/src/gone"), false),
        (&link, format!("{link}/gone/x"), false),
        (code, format!("{code}/lost.txt"), true),
        (code, format!("{code}/lost.too"), true),
        (&link, format!("{link}/lost/deep/x"), true),
        (code, format!("{code}/loop/private/x"), false),
        // `..` goes up from where the link leads, and not from where it is.
        (code, format!("{code}/src/../alias/deep/../x"), true),
        (code, format!("{code}/away/../../link/private/x"), true),
        (code, format!("{code}/top{code}/private/x"), true),
    ] {
        let expected = match is_excluded {
            true => ("excluded".to_string(), None),
            false => ("captured".to_string(), Some("repo".to_string())),
        };
        let refs = fixture.refs();
        let found = result(&fixture, &session(directory, &file));
        assert_eq!(found, expected, "{file}");
        assert_eq!(fixture.refs() == refs, is_excluded, "{file}");
    }

    let found = result(&fixture, &session(code, &format!("{outside}/deep/x")));
    assert_eq!(found, ("captured".to_string(), Some("mixed".to_string())));

    // The directory itself, a link by its own name, and one that leads out of the repository.
    for (spec, file) in [
        ("private", format!("{code}/alias")),
        ("alias", format!("{code}/alias/x")),
        ("away/", format!("{code}/away/x")),
        (&format!("{outside}/"), format!("{code}/away/x")),
        (&format!("{outside}/"), format!("{code}/away/gone")),
    ] {
        git(code, &["config", "register.exclude", spec]);
        let found = result(&fixture, &session(code, &file));
        assert_eq!(found.0, "excluded", "{spec} {file}");
    }
}

// REQ-PRIV-004: an absolute pathspec names a place, by whichever of its names. That is so up to the first component with a
// `*` or a `?`, which can stand for several.
#[test]
fn an_absolute_pathspec_is_known_by_every_name() {
    let fixture = with_links();
    let code = &fixture.code;
    let (link, outside) = (fixture.dir.at("link"), fixture.dir.at("outside"));
    symlink(&outside, fixture.dir.at("far")).unwrap();
    let far = fixture.dir.at("far");
    for (spec, file, is_excluded) in [
        (format!("{link}/src/"), format!("{code}/src/a.rs"), true),
        (format!("{link}/src"), format!("{code}/src/a.rs"), true),
        (format!("{code}/src"), format!("{link}/src/a.rs"), true),
        (format!("{link}/src/*.rs"), format!("{code}/src/a.rs"), true),
        (format!("{link}/s?c/a.rs"), format!("{code}/src/a.rs"), true),
        (format!("{link}/gone/x"), format!("{code}/gone/x"), true),
        (format!("{far}/deep"), format!("{outside}/deep/x"), true),
        (format!("{far}/deep/x"), format!("{outside}/deep/x"), true),
        (format!("{code}/alias"), format!("{code}/private/x"), true),
        // As it is written it still counts.
        (format!("{link}/s*"), format!("{link}/src/a.rs"), true),
        (format!("{link}/src/a"), format!("{code}/src/a.rs"), false),
        (format!("{link}/src/b*"), format!("{code}/src/a.rs"), false),
        (format!("{far}/deep/x/"), format!("{outside}/deep/x"), false),
        // It names no place: `*` stands for `link`, and that it is another name is not looked for.
        (
            format!("{}*k/src", link.trim_end_matches("link")),
            format!("{code}/src/a.rs"),
            false,
        ),
    ] {
        git(code, &["config", "register.exclude", &spec]);
        let found = result(&fixture, &session(code, &file));
        assert_eq!(found.0 == "excluded", is_excluded, "{spec} {file}");
    }
}

// REQ-PRIV-004: in a linked worktree that was deleted, the names still belong to one another.
#[test]
fn an_excluded_file_of_a_deleted_worktree_is_known_too() {
    let fixture = with_links();
    let trees = fixture.dir.at("trees");
    fs::create_dir(&trees).unwrap();
    let link = fixture.dir.at("woods");
    symlink(&trees, &link).unwrap();
    let side = format!("{trees}/side");
    git(&fixture.code, &["worktree", "add", "-q", &side, "side"]);
    let gitdir = format!("{}/.git/worktrees/side/gitdir", fixture.code);
    fs::write(gitdir, format!("{link}/side/.git\n")).unwrap();
    fs::remove_dir_all(&side).unwrap();
    for file in [
        format!("{trees}/side/private/x"),
        format!("{link}/side/private/x"),
    ] {
        let found = result(&fixture, &session(&fixture.code, &file));
        assert_eq!(found.0, "excluded", "{file}");
    }
}

// REQ-PRIV-004, REQ-NFR-004: where a directory leads is asked once, however many files in it a session changed, and
// below one that is not there nothing is asked. A name that is excluded as it is written needs no question.
#[test]
fn a_directory_is_resolved_once() {
    let fixture = with_links();
    let code = &fixture.code;
    // The last file is excluded by where it is, so all others are looked at and nothing is written.
    symlink("private", format!("{code}/z")).unwrap();
    let resolved = |directory: &str, number: usize| {
        let files = (0..number).map(|number| format!("{code}/{directory}/{number}"));
        let files: Vec<String> = files.chain([format!("{code}/z/x")]).collect();
        fixture.put(session(code, "/file").replace("[\"/file\"]", &format!("{files:?}")));
        let mut machine = watched(real(code));
        let ran = run_on(&["import", &fixture.transcript()], &mut machine);
        assert_eq!(word(&ran.out), "excluded: not captured");
        let calls = machine.calls.iter();
        calls.filter(|call| call.starts_with("resolve ")).count()
    };
    let one = resolved("public/gone/deep", 1);
    assert_eq!(resolved("public/gone/deep", 500), one);
    assert_eq!(resolved("src", 500), resolved("src", 1) + 499);
    let written = resolved("private", 1);
    assert!(written < one, "{written} {one}");
}

// REQ-PRIV-004: Git and `Exclude` agree on every pathspec here and every file.
#[test]
fn pathspecs_match_as_those_of_git() {
    let fixture = Fixture::new("sha1");
    let files = [
        "a",
        "ab",
        "a.b",
        "src/a.rs",
        "src/b/a.rs",
        "src/b/c.txt",
        "srcs/a",
        "sec ret/k.pem",
        "x/src/a.rs",
        "d/a.b/c",
    ];
    for file in files {
        write(&format!("{}/{file}", fixture.code), b"x");
    }
    git(&fixture.code, &["add", "--all"]);
    let worktrees = [fixture.code.clone()];
    for spec in [
        ".",
        "a",
        "a?",
        "a*",
        "*a",
        "*",
        "src",
        "src/",
        "src/b",
        "./src//b",
        "src/*",
        "src/*.rs",
        "*.rs",
        "*/a.rs",
        "s*/a*",
        "src?a.rs",
        "*.pem",
        "sec ret",
        "sec*t/",
        "a.b",
        "a.b/",
        "*b/c",
        "d/a.b/c",
        "d/*/c",
        "nothing",
        "src/.",
        "src/b/a.rs/",
        "s?c",
        "s?c/",
        "src*",
        "src**rs",
        "?",
        "??",
    ] {
        let listed = git(&fixture.code, &["ls-files", "-z", "--", spec]);
        let exclude = Exclude::new(&[spec.to_string()]).unwrap();
        let all = git(&fixture.code, &["ls-files", "-z"]);
        let mine = all
            .split_terminator('\0')
            .filter(|file| exclude.matches(&format!("{}/{file}", fixture.code), None, &worktrees));
        let theirs: Vec<&str> = listed.split_terminator('\0').collect();
        assert_eq!(mine.collect::<Vec<_>>(), theirs, "{spec}");
    }
}
