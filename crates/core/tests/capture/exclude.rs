//! `register.exclude`.

use register_core::capture::{Exclude, ExcludeError};

fn exclude(specs: &[&str]) -> Exclude {
    let specs: Vec<String> = specs.iter().map(|spec| spec.to_string()).collect();
    Exclude::new(&specs).unwrap()
}

// REQ-PRIV-004: files, directories, `*` and `?`, from the top of a worktree. The tests of `cli` compare the same
// rules with what Git finds.
#[test]
fn a_file_matches_by_its_path_in_a_worktree() {
    let worktrees = ["/work/p".to_string(), "/trees/side".to_string()];
    let cases = [
        ("a.rs", "/work/p/a.rs", true),
        ("a.rs", "/trees/side/a.rs", true),
        ("a.rs", "/work/p/b/a.rs", false),
        ("a.rs", "/work/p/a.rsx", false),
        ("a.rs", "/elsewhere/a.rs", false),
        ("a.rs", "/work/p2/a.rs", false),
        ("src", "/work/p/src/x/y.rs", true),
        ("src/", "/work/p/src/x", true),
        ("src/", "/work/p/src", false),
        ("src/.", "/work/p/src", false),
        ("./src//x/./y", "/work/p/src/x/y", true),
        ("sr", "/work/p/src/x", false),
        (".", "/work/p/any", true),
        (".", "/elsewhere/any", false),
        ("*.pem", "/work/p/deep/key.pem", true),
        ("*.pem", "/work/p/key.pem.txt", false),
        ("s*t/*.x", "/work/p/s/e/t/a/b.x", true),
        ("a*b*c", "/work/p/abxbbc", true),
        ("a*b*c", "/work/p/abxbbd", false),
        ("a**", "/work/p/a", true),
        ("*", "/work/p/x", true),
        ("a?c", "/work/p/abc", true),
        ("a?c", "/work/p/ac", false),
        ("a?c", "/work/p/a\u{e9}c", false),
        ("a??c", "/work/p/a\u{e9}c", true),
        ("a?", "/work/p/ab/c", false),
        // The path is taken by its components.
        ("secrets", "/work/p/src/../secrets/x", true),
        ("src", "/work/p/src/../secrets/x", false),
        // Absolute ones.
        ("/work/p/a", "/work/p/a", true),
        ("/home/me/private", "/home/me/private/x", true),
        ("/home/me/private", "/home/me/privatex", false),
        ("/home/*/x", "/home/me/y/x", true),
        ("/", "/anything", true),
        // The path starts with the name of a worktree without being in it.
        ("work/p/a", "/work/p/a", false),
    ];
    for (spec, file, expected) in cases {
        let found = exclude(&[spec]).matches(file, None, &worktrees);
        assert_eq!(found, expected, "{spec} {file}");
        let several = exclude(&["no-such", spec, "nor-this"]);
        assert_eq!(several.matches(file, None, &worktrees), expected);
    }
}

// REQ-PRIV-004: the format asks for absolute paths, and a file that is named in another way must not slip through.
#[test]
fn a_relative_file_starts_at_its_directory() {
    let worktrees = ["/work/p".to_string()];
    let secrets = exclude(&["secrets", "/home/me"]);
    let cases = [
        ("secrets/x", Some("/work/p"), true),
        ("x", Some("/work/p/secrets"), true),
        ("../secrets/x", Some("/work/p/src"), true),
        ("secrets/x", Some("/work/p/src"), false),
        ("secrets/x", Some("/elsewhere"), false),
        ("x", Some("/home/me"), true),
        // Where the directory is not known, the top of the worktree is taken.
        ("secrets/x", None, true),
        ("./secrets/x", Some("relative"), true),
        ("home/me/x", None, false),
        ("x", None, false),
    ];
    for (file, directory, expected) in cases {
        let found = secrets.matches(file, directory, &worktrees);
        assert_eq!(found, expected, "{file} {directory:?}");
    }
}

// REQ-PRIV-004: the caller resolves every place that a file can be at, and asks again with what it found.
#[test]
fn a_file_has_a_place_to_be_looked_for() {
    let worktrees = ["/work/p".to_string(), "/trees/side".to_string()];
    for (file, directory, expected) in [
        ("/a/../b", Some("/work/p"), vec!["/a/../b"]),
        ("/a", None, vec!["/a"]),
        ("x", Some("/work/p/src"), vec!["/work/p/src/x"]),
        ("../x", Some("/work/p/src"), vec!["/work/p/src/../x"]),
        ("s/x", None, vec!["/work/p/s/x", "/trees/side/s/x"]),
        ("x", Some("relative"), vec!["/work/p/x", "/trees/side/x"]),
    ] {
        let found = Exclude::places(file, directory, &worktrees);
        assert_eq!(found, expected, "{file} {directory:?}");
    }
}

// REQ-PRIV-004: an absolute pathspec starts at a place, which has a real name. The caller finds that out.
#[test]
fn an_absolute_pathspec_has_a_root() {
    for (spec, root, real, file) in [
        ("/tmp/x", "/tmp/x", "/real/x", "/real/x/a"),
        ("/tmp/x", "/tmp/x", "/real/y", "/real/y"),
        ("/tmp/x/", "/tmp/x", "/real/x", "/real/x/a"),
        ("/tmp/x/*.pem", "/tmp/x", "/real/x", "/real/x/a/b.pem"),
        ("/tmp/x/a?/c", "/tmp/x", "/real/x", "/real/x/ab/c"),
        ("/tmp/x/a*b/?", "/tmp/x", "/real/x", "/real/x/ab/c"),
        ("/tmp/*", "/tmp", "/", "/anything"),
        ("/tmp/", "/tmp", "/", "/anything"),
        ("/*.pem", "/", "/", "/a.pem"),
        ("/", "/", "/", "/a"),
        ("/tmp/\u{e9}*", "/tmp", "/real", "/real/\u{e9}a"),
    ] {
        let written = exclude(&["a", spec, "*b"]);
        assert_eq!(written.roots(), [root], "{spec}");
        let both = written.with_real_roots(&[real.to_string()]);
        assert!(both.matches(file, None, &[]), "{spec} {file}");
    }
    let both = exclude(&["/l/x/", "/m/*.pem"]);
    let real = ["/r/x".to_string(), "/s".to_string()];
    let both = both.with_real_roots(&real);
    for (file, expected) in [
        ("/r/x/a", true),
        ("/l/x/a", true),
        ("/s/a.pem", true),
        ("/m/a.pem", true),
        // The `/` at the end still asks for something below.
        ("/r/x", false),
        ("/r/xa", false),
        ("/r/a.pem", false),
        ("/s/a", false),
    ] {
        assert_eq!(both.matches(file, None, &[]), expected, "{file}");
    }
}

// REQ-PRIV-004: what is not supported is refused, and the message has the number and not the value.
#[test]
fn a_pathspec_that_would_do_nothing_is_refused() {
    let new = |spec: &str| Exclude::new(&["fine".to_string(), spec.to_string()]);
    let index = 1;
    for (spec, error) in [
        ("", ExcludeError::Empty { index }),
        (":!x", ExcludeError::Magic { index }),
        (":(icase)x", ExcludeError::Magic { index }),
        ("x[ab]", ExcludeError::Unsupported { index }),
        ("private\\*", ExcludeError::Unsupported { index }),
        ("../private", ExcludeError::Unsupported { index }),
        ("private/..", ExcludeError::Unsupported { index }),
    ] {
        assert_eq!(new(spec), Err(error.clone()), "{spec}");
        let message = error.to_string();
        assert!(message.starts_with("value 2 of register.exclude "));
        assert!(!message.contains("private"));
        assert!(message.contains("use "), "{message}");
    }
    assert!(new("a..b").is_ok());
    assert!(new("a:b").is_ok());
    assert!(exclude(&[]).is_empty());
    assert!(!exclude(&["a"]).is_empty());
    assert!(!exclude(&[]).matches("/a", None, &["/".to_string()]));
}
