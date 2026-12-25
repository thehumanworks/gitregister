//! What the configuration says about a remote. The host's tests compare the URLs with those that Git shows.

use register_core::sync::transport::{READ_SETTINGS, Refusal, Remote, Settings, Unfit};

use super::remote;

/// The output for some settings: `<key>=<value>`, or a key alone.
fn printed(settings: &[&str]) -> Vec<u8> {
    let entries = settings
        .iter()
        .map(|setting| match setting.split_once('=') {
            Some((key, value)) => format!("{key}\n{value}\0"),
            None => format!("{setting}\0"),
        });
    entries.collect::<String>().into_bytes()
}

fn origin(settings: &[&str]) -> Result<Remote, Refusal> {
    Settings::read(&printed(settings)).remote(&remote("origin"))
}

/// What is wrong with the remote, and with which setting.
fn refused(settings: &[&str]) -> Option<(String, Unfit)> {
    let refusal = origin(settings).err()?;
    Some((refusal.setting().to_string(), refusal.unfit()))
}

/// The same for a push to a remote that can be looked at.
fn refused_push(settings: &[&str]) -> Option<(String, Unfit)> {
    let settings = [&["remote.origin.url=/x"], settings].concat();
    let refusal = origin(&settings).ok()?.check_push().err()?;
    Some((refusal.setting().to_string(), refusal.unfit()))
}

fn urls(settings: &[&str]) -> (Vec<String>, Vec<String>) {
    let remote = origin(settings).ok().unwrap();
    (remote.fetch_urls().to_vec(), remote.push_urls().to_vec())
}

// REQ-SYNC-009
#[test]
fn one_read_of_the_configuration_is_enough() {
    assert_eq!(
        READ_SETTINGS,
        ["config", "--get-regexp", "-z", r"^(hook|remote|url)\."]
    );
}

// REQ-SYNC-006
#[test]
fn hooks_are_found_by_name() {
    let output = printed(&[
        "hook.b.command=x",
        "hook.b.event=pre-push",
        "hook.a.b.command=y",
        "hook.b.enabled",
        "hook.jobs=3",
        "remote.origin.url=/x",
        "hook.Upper.event=pre-push",
    ]);
    let hooks = Settings::read(&output).hooks().unwrap();
    let names: Vec<&str> = hooks.iter().map(|name| name.as_str()).collect();
    assert_eq!(names, ["Upper", "a.b", "b"]);
    // The value can have line breaks and more, and does not make a hook.
    let output = printed(&["hook.a.command=x\nhook.z.command\ny"]);
    assert_eq!(Settings::read(&output).hooks().unwrap().len(), 1);
    let output = printed(&["hook.a.command=x"]);
    let odd = [&output[..], b"hook.a=b.command\nx\0"].concat();
    let refusal = Settings::read(&odd).hooks().unwrap_err();
    assert_eq!(
        (refusal.setting(), refusal.unfit()),
        ("hook.a=b", Unfit::HookName)
    );
}

// REQ-SYNC-009: as `git remote get-url` has it.
#[test]
fn urls_are_rewritten_like_git_does() {
    let one = |url: &str| vec![url.to_string()];
    let both = |url: &str| (one(url), one(url));
    assert_eq!(urls(&["remote.origin.url=/x"]), both("/x"));
    assert_eq!(
        urls(&[
            "remote.origin.url=/x",
            "remote.other.url=/z",
            "remote.origin.url=/y"
        ]),
        (
            vec!["/x".into(), "/y".into()],
            vec!["/x".into(), "/y".into()]
        )
    );
    assert_eq!(
        urls(&["remote.origin.url=/x", "remote.origin.pushurl=/y"]),
        (one("/x"), one("/y"))
    );
    // The longest start counts, of the same length the base that is named first.
    let work = "remote.origin.url=work:a/b";
    assert_eq!(urls(&[work, "url./r/.insteadof=work:"]), both("/r/a/b"));
    assert_eq!(
        urls(&[work, "url./r/.insteadof=work:", "url./s/.insteadof=work:a/"]),
        both("/s/b")
    );
    assert_eq!(
        urls(&[work, "url./r/.insteadof=work:", "url./s/.insteadof=work:"]),
        both("/r/a/b")
    );
    // `/s/` is first, and its second start is as long as that of `/r/`.
    assert_eq!(
        urls(&[
            work,
            "url./s/.insteadof=x",
            "url./r/.insteadof=work:",
            "url./s/.insteadof=work:"
        ]),
        both("/s/a/b")
    );
    // `pushInsteadOf` counts when there is no `pushurl`, and leaves out the URLs that it does not fit.
    let push = "url./p/.pushinsteadof=work:";
    assert_eq!(urls(&[work, push]), (one("work:a/b"), one("/p/a/b")));
    assert_eq!(
        urls(&[work, "remote.origin.url=/y", push]),
        (vec!["work:a/b".into(), "/y".into()], one("/p/a/b"))
    );
    assert_eq!(urls(&["remote.origin.url=/y", push]), both("/y"));
    let url = "remote.origin.pushurl=work:c";
    assert_eq!(urls(&[work, url, push]), (one("work:a/b"), one("work:c")));
    assert_eq!(
        urls(&[work, url, push, "url./r/.insteadof=work:"]),
        (one("/r/a/b"), one("/r/c"))
    );
}

// REQ-SYNC-006, REQ-NFR-009: with these Git says that a push arrived when it did not.
#[test]
fn programs_that_get_the_object_variables_are_refused() {
    let found = |name: &str| Some((format!("remote.origin.{name}"), Unfit::Program));
    for url in ["ext::sh -c x", "EXT::x", "fd::3", "fd::3,4/x", "ext://x"] {
        let setting = format!("remote.origin.url={url}");
        assert_eq!(refused(&[&setting]), found("url"), "{url}");
        let push = format!("remote.origin.pushurl={url}");
        assert_eq!(
            refused(&["remote.origin.url=/x", &push]),
            found("pushurl"),
            "{url}"
        );
        assert_eq!(
            refused(&["remote.origin.url=/x", &setting]),
            found("url"),
            "{url}"
        );
    }
    assert_eq!(
        refused(&["remote.origin.url=work:x", "url.ext::x .insteadof=work:"]),
        found("url")
    );
    assert_eq!(
        refused(&["remote.origin.url=work:x", "url.fd::.pushinsteadof=work:"]),
        found("url")
    );
    for vcs in ["ext", "FD"] {
        let vcs = format!("remote.origin.vcs={vcs}");
        assert_eq!(refused(&["remote.origin.url=/x", &vcs]), found("vcs"));
    }
    for url in [
        "/ext::x",
        "./ext::x",
        "next::x",
        "ext",
        "ext:x",
        "host:ext::x",
        "https://x/ext::y",
        "file:///x",
        "ssh://x/y",
        "git@host:x",
    ] {
        assert_eq!(
            refused(&[&format!("remote.origin.url={url}")]),
            None,
            "{url}"
        );
    }
    assert_eq!(
        refused(&[
            "remote.origin.url=/x",
            "remote.origin.vcs=hg",
            "remote.b.url=ext::x"
        ]),
        None
    );
}

// REQ-SYNC-006: a push to these damages the remote, or this repository.
#[test]
fn a_mirror_is_not_pushed_to() {
    let mirror = Some(("remote.origin.mirror".to_string(), Unfit::Mirror));
    for value in ["=true", "=1", "=yes", "=ON", "=odd", ""] {
        let setting = format!("remote.origin.mirror{value}");
        assert_eq!(refused_push(&[&setting]), mirror, "{value}");
    }
    for value in ["=false", "=0", "=No", "=off", "="] {
        let setting = format!("remote.origin.mirror{value}");
        assert_eq!(refused_push(&[&setting]), None, "{value}");
    }
    // The last one counts.
    let (yes, no) = ("remote.origin.mirror=true", "remote.origin.mirror=false");
    assert_eq!(refused_push(&[no, yes]), mirror);
    assert_eq!(refused_push(&[yes, no]), None);
    assert_eq!(refused_push(&["remote.other.mirror=true"]), None);
}

// REQ-STORE-004: after a push Git would write the ref that the refspec asks for.
#[test]
fn a_mapping_over_the_register_is_not_pushed_to() {
    let mapping = Some(("remote.origin.fetch".to_string(), Unfit::Mapping));
    for refspec in [
        "+refs/register/*:refs/remotes/origin/register/*",
        "refs/register/*:refs/x/*",
        "+refs/*:refs/all/*",
        "refs/*:refs/*",
        "*:refs/x/*",
        "refs/reg*:refs/x/*",
        "refs/register/ledger:refs/x",
        "+refs/register/ledger:refs/register/ledger",
        "refs/register/sessions/*:refs/x/*",
        "refs/register/sessions/ab/*:refs/x/*",
        "refs/register/led*er:refs/x/*",
        "refs/*/ledger:refs/x/*",
        "refs/register/ledger:",
    ] {
        let setting = format!("remote.origin.fetch={refspec}");
        assert_eq!(refused_push(&[&setting]), mapping, "{refspec}");
        // To leave the names out again does not help.
        let settings = [&setting, "remote.origin.fetch=^refs/register/*"];
        assert_eq!(refused_push(&settings), mapping, "{refspec}");
        let branches = "remote.origin.fetch=+refs/heads/*:refs/remotes/origin/*";
        assert_eq!(refused_push(&[branches, &setting]), mapping, "{refspec}");
    }
    for refspec in [
        "+refs/heads/*:refs/remotes/origin/*",
        "refs/tags/*:refs/tags/*",
        "refs/register/ledger",
        "^refs/register/*",
        "refs/registers/*:refs/x/*",
        "refs/heads/refs/register/*:refs/x/*",
        "main:refs/register/x",
        "",
        "+",
    ] {
        let setting = format!("remote.origin.fetch={refspec}");
        assert_eq!(refused_push(&[&setting]), None, "{refspec}");
    }
    assert_eq!(
        refused_push(&["remote.other.fetch=refs/*:refs/*", "remote.origin.fetch"]),
        None
    );
}

// REQ-SYNC-009: Git would take the name for a path, or the versions of Git differ in what they do.
#[test]
fn a_remote_that_is_nowhere_is_refused() {
    let found = |name: &str, unfit| Some((format!("remote.origin.{name}"), unfit));
    assert_eq!(refused(&[]), found("url", Unfit::NoUrl));
    assert_eq!(
        refused(&["remote.Origin.url=/x"]),
        found("url", Unfit::NoUrl)
    );
    assert_eq!(
        refused(&["remote.origin.x.url=/x"]),
        found("url", Unfit::NoUrl)
    );
    assert_eq!(
        refused(&["remote.origin.pushurl=/x"]),
        found("url", Unfit::NoUrl)
    );
    let x = "remote.origin.url=/x";
    for empty in ["remote.origin.url=", "remote.origin.url"] {
        assert_eq!(refused(&[x, empty]), found("url", Unfit::UnclearUrl));
        assert_eq!(refused(&[empty, x]), found("url", Unfit::UnclearUrl));
    }
    assert_eq!(
        refused(&[x, "remote.origin.pushurl="]),
        found("pushurl", Unfit::UnclearUrl)
    );
    for (key, name) in [("url", "url"), ("pushurl", "pushurl")] {
        let bytes = [
            &printed(&[x])[..],
            format!("remote.origin.{key}\n").as_bytes(),
            b"/\xff\0",
        ]
        .concat();
        let refusal = Settings::read(&bytes)
            .remote(&remote("origin"))
            .err()
            .unwrap();
        assert_eq!(
            Some((refusal.setting().to_string(), refusal.unfit())),
            found(name, Unfit::UnclearUrl)
        );
    }
}

// REQ-SYNC-001: where the case of a letter does not count in a file name, both would have one consent.
#[test]
fn two_remotes_that_differ_only_in_the_case_of_letters_are_refused() {
    let url = "remote.origin.url=/x";
    for other in ["remote.Origin.url=/y", "remote.ORIGIN.fetch=+a:b"] {
        let (name, _) = other.rsplit_once('.').unwrap();
        let expected = Some((name.to_string(), Unfit::SameLetters));
        assert_eq!(refused(&[url, other]), expected);
        assert_eq!(refused(&[other, url]), expected);
        let said = origin(&[url, other]).err().unwrap().to_string();
        assert!(
            said.contains("case of its letters") && said.contains("git remote rename"),
            "{said}"
        );
    }
    for other in [
        "remote.origin.pushurl=/y",
        "remote.Origin2.url=/y",
        "register.Origin.share=all",
        "url.Origin.insteadof=/z",
        "remote.Origin=/y",
    ] {
        assert_eq!(refused(&[url, other]), None, "{other}");
    }
    // It is no remote at all, whatever the other one is.
    let expected = Some(("remote.origin.url".to_string(), Unfit::NoUrl));
    assert_eq!(refused(&["remote.Origin.url=/y"]), expected);
}

// REQ-PRIV-001, ARCHITECTURE section 5.5: what is private can be in a URL as it is configured, and in what Git makes of it.
#[test]
fn a_remote_has_its_urls_before_and_after_every_rewrite() {
    let all = |entries: &[&str]| origin(entries).ok().unwrap().all_urls();
    let [url, push] = ["remote.origin.url=a:x", "remote.origin.pushurl=a:y"];
    let [instead, of_push] = ["url.b:.insteadof=a:", "url.c:.pushinsteadof=a:"];
    assert_eq!(all(&[url]), ["a:x", "a:x", "a:x"]);
    let rewritten = all(&[url, instead, of_push]);
    assert_eq!(rewritten, ["a:x", "b:x", "c:x"]);
    let both = all(&[url, push, instead, of_push]);
    assert_eq!(both, ["a:x", "a:y", "b:x", "b:y"]);
}

// REQ-NFR-008: an entry that breaks off is none.
#[test]
fn entries_that_are_not_whole_are_passed_over() {
    let whole = printed(&["remote.origin.url=/x"]);
    for end in 0..whole.len() {
        assert!(
            Settings::read(&whole[..end])
                .remote(&remote("origin"))
                .is_err()
        );
    }
    for odd in ["", "x", "x.y", ".", "..", "\n", "remote.origin"] {
        let output = [odd.as_bytes(), b"\0", &whole].concat();
        let settings = Settings::read(&output);
        assert!(settings.remote(&remote("origin")).is_ok(), "{odd:?}");
        assert_eq!(settings.hooks().unwrap(), [], "{odd:?}");
    }
}

// REQ-SYNC-006: a refusal names the setting and what to do about it, and never a URL, which can hold a password.
#[test]
fn a_refusal_says_what_to_do() {
    let text = |settings: &[&str]| match origin(settings) {
        Err(refusal) => refusal.to_string(),
        Ok(remote) => remote.check_push().unwrap_err().to_string(),
    };
    let (x, secret) = ("remote.origin.url=/x", "remote.origin.url=ext::secret");
    for (settings, setting, advice) in [
        (vec![secret], "url", "Use another URL"),
        (vec![], "url", "git remote add"),
        (vec!["remote.origin.url="], "url", "Remove that entry"),
        (
            vec![x, "remote.origin.mirror=true"],
            "mirror",
            "Remove the setting",
        ),
        (
            vec![x, "remote.origin.fetch=refs/*:refs/*"],
            "fetch",
            "narrow it",
        ),
    ] {
        let text = text(&settings);
        assert!(
            text.starts_with(&format!("`remote.origin.{setting}` ")),
            "{text}"
        );
        assert!(text.contains(advice), "{text}");
        assert!(!text.contains("secret"), "{text}");
    }
    let odd = Settings::read(b"hook.a=\x1b[1m.command\nx\0").hooks();
    let text = odd.unwrap_err().to_string();
    assert!(text.starts_with(r"`hook.a=\u{1b}[1m` "), "{text}");
    assert!(text.contains("another name"), "{text}");
}
