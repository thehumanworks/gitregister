//! What is shown of a URL (FORMATS section 6, `consent`): never the part before `@`, a query or a fragment.

use register_core::sync::transport::{Answer, At, read_push, shown_url, shown_words};

use super::{LEDGER, ledger};
use crate::support::{Rng, check};

// REQ-PRIV-001, REQ-NFR-006
#[test]
fn a_url_is_shown_without_what_is_private() {
    for (url, shown) in [
        ("https://host/x.git", "https://host/x.git"),
        ("https://host:8443/x.git", "https://host:8443/x.git"),
        ("https://user:pw@host/x.git", "https://host/x.git"),
        ("https://token@host:8443/x", "https://host:8443/x"),
        ("https://user:p@w@host/x", "https://host/x"),
        ("https://user:pw@host", "https://host"),
        ("https://user:pw@[::1]:80/x", "https://[::1]:80/x"),
        ("https://[::1]/x", "https://[::1]/x"),
        ("https://host/x?token=pw#pw", "https://host/x"),
        ("https://host/x#pw?pw", "https://host/x"),
        ("https://host?pw", "https://host"),
        ("ssh://git@host/x", "ssh://host/x"),
        ("file:///a@b/x", "file:///a@b/x"),
        // Git prints this one as it is.
        (
            "helper::https://user:pw@host/x?pw",
            "helper::https://host/x",
        ),
        ("a::b::https://user:pw@host/x", "a::b::https://host/x"),
        ("helper::user:pw@host/x", "helper::user:host/x"),
        ("git@host:group/x.git", "host:group/x.git"),
        // The host is what Git speaks to, whatever stands behind it.
        ("https://host/@other/x", "https://host/@other/x"),
        ("host:a@other/x", "host:other/x"),
        // No URL that works, with a password that would have to be written in another way.
        ("https://user:p/w@host/x", "https://user"),
        ("https://user:p?w@host/x", "https://user"),
        ("https://user:p#w@host/x", "https://user"),
        // With a name before the host an `@` behind the first `/` is a part of the path. One before it ends a password:
        // somebody forgot the scheme, and the name is the address of a person.
        (
            "git@host.example:org/repo@v2.git",
            "host.example:org/repo@v2.git",
        ),
        (
            "[git@host.example:22]:org/repo@v2.git",
            "[host.example:22]:org/repo@v2.git",
        ),
        (
            "me@example.com:secret@host.example/x",
            "example.com:host.example/x",
        ),
        (
            "me@example.com:sec@ret@host.example/x@y",
            "example.com:host.example/x@y",
        ),
        (
            "[me@example.com]:secret@host.example/x",
            "[example.com]:host.example/x",
        ),
        (
            "[me@example.com:22]:secret@host.example/x",
            "[example.com:22]:host.example/x",
        ),
        // The cost: nothing tells this one from those.
        ("git@host.example:repo@v2.git", "host.example:v2.git"),
        (
            "[git@host.example:22]:repo@v2.git",
            "[host.example:22]:v2.git",
        ),
        // Without a name before the host somebody forgot the scheme, wherever the `@` stands.
        ("ada:Zq7/more@host.example:x", "ada:host.example:x"),
        ("ada:Zq7://more@host.example:x", "ada:host.example:x"),
        ("x@https://user:pw@host", "https://host"),
        // Brackets keep the colons of an address apart from the one before the path. The name can be inside them.
        ("user@[::1]:x", "[::1]:x"),
        ("[user@::1]:x", "[::1]:x"),
        ("[user@host:22]:x", "[host:22]:x"),
        ("[user:p/w@host:22]:x@y", "[host:22]:y"),
        ("user:p/w@[::1]:x", "[::1]:x"),
        ("[::1]:x", "[::1]:x"),
        ("[host:x", "[host:x"),
        ("[user@host:x", "host:x"),
        ("ssh://[user@host:22]/x", "ssh://[host:22]/x"),
        ("ssh://user@[::1]:22/x", "ssh://[::1]:22/x"),
        // Git decodes such a URL before it reads it, and only a `/` ends its host.
        ("ssh://user%40host/x", "ssh://host/x"),
        ("ssh://user@more%40host/x", "ssh://host/x"),
        ("ssh://us?er@host/x", "ssh://host/x"),
        ("git://us#er@host/x?pw", "git://host/x"),
        ("ssh://host?pw", "ssh://host"),
        ("https://host?us@er", "https://host"),
        // Git reads the host `user` and the port 12 in this one, so there is no password in it.
        ("https://user:12/w@host/x", "https://user:12/w@host/x"),
        // Known limits (ARCHITECTURE section 5.5): Git reads a helper `ada` and a path on the host `corp`, and nobody can use
        // a password there. They are shown as Git reads them.
        ("ada::SECRET@host.example/x", "ada::SECRET@host.example/x"),
        (
            "https://corp/ada:SECRET@host.example/x",
            "https://corp/ada:SECRET@host.example/x",
        ),
        // With a `/` too many. curl takes up to three for two, so Git logs in to `host` with the first of these. Git reads a
        // path without a host in the one of `ssh`, and a host `https` in those with one `/` or none.
        ("https:///user:pw@host/x", "https:///host/x"),
        ("http:///token@host:80/x?pw", "http:///host:80/x"),
        ("https:////user:pw@host/x", "https:////host/x"),
        ("https:///user:p/w@host/x", "https:///user"),
        ("ssh:///user:pw@host/x", "ssh:///host/x"),
        ("ssh:///user%40host/x", "ssh:///host/x"),
        ("git:///user:pw@host/x", "git:///host/x"),
        ("a::https:///user:pw@host/x", "a::https:///host/x"),
        // The same with every other scheme, with capital letters, and with a sign that curl takes for a part of the name.
        ("HTTPS:///user:pw@host/x", "HTTPS:///host/x"),
        ("a::HTTP:///user:pw@host/x", "a::HTTP:///host/x"),
        ("ftp:///user:pw@host/x", "ftp:///host/x"),
        ("https:///\\user:pw@host/x", "https:///host/x"),
        ("https:///host/x@y", "https:///host/x@y"),
        ("https:///", "https:///"),
        ("https:/user:pw@host/x", "https:host/x"),
        ("https:user:pw@host/x", "https:host/x"),
        ("https:/host/x", "https:/host/x"),
        // Paths.
        ("file:///a:b@c/x", "file:///a:b@c/x"),
        ("a::file:///a:b@c/x", "a::file:///a:b@c/x"),
        ("file:////a@b/x", "file:////a@b/x"),
        ("/a/b@c/x?y#z", "/a/b@c/x?y#z"),
        ("../a:b@c", "../a:b@c"),
        ("", ""),
        ("@", "@"),
        ("://", "://"),
        ("https://@", "https://"),
    ] {
        assert_eq!(shown_url(url), shown, "{url}");
    }
}

/// The words as they are passed on for a remote with these URLs.
fn passed(words: &str, urls: &[&str]) -> Option<String> {
    let urls: Vec<String> = urls.iter().map(|url| url.to_string()).collect();
    shown_words(words, &urls)
}

// REQ-PRIV-001, REQ-NFR-006: also in what Git says, however it writes the URL.
#[test]
fn words_are_shown_without_what_is_private() {
    let urls = ["helper::https://host/x", "user@host:x"];
    for (words, shown) in [
        ("", ""),
        ("nothing here @ all?", "nothing here @ all?"),
        (
            "fatal: unable to access 'https://user:pw@host/x?t=pw/': no\nsee https://a@b/#c\n",
            "fatal: unable to access 'https://host/x': no\nsee https://b/\n",
        ),
        ("helper::https://user:pw@host/x", "helper::https://host/x"),
        ("(<https://user:pw@host>)", "(<https://host>)"),
        // As the configuration has it.
        ("at user@host:x.", "at host:x."),
        (
            "https://a@host/x or what? See b@c",
            "https://host/x or what? See b@c",
        ),
        ("https://user:pw@host/x\x1b[0m", "https://host/x\x1b[0m"),
        ("://", "://"),
        ("\u{e9}://user:pw@h \u{e9}", "\u{e9}://h \u{e9}"),
    ] {
        assert_eq!(passed(words, &urls).as_deref(), Some(shown), "{words}");
    }
}

// REQ-PRIV-001, REQ-NFR-006, ARCHITECTURE section 5.5: Git and ssh also print a name and a password without a URL around
// them. The password is then one of another URL than those of the remote.
#[test]
fn a_name_leaves_the_words_in_every_shape() {
    let denied = "ada@host: Permission denied (publickey).";
    let no_repository = "fatal: '/x' does not appear to be a git repository";
    let at_github = "github.com: Permission denied";
    let token = "TOKENof40bytes0123456789abcdefghijklmnop";
    let of_token = format!("https://{token}@host/x");
    let says_token = format!("no {token}, {token}@host");
    let rows: &[(&str, &str, &str)] = &[
        // A run with a `:` before the `@` is a name and a password.
        (
            "",
            "fatal: unable to look up ada:SECRET@127.0.0.1:1 (port 1)",
            "fatal: unable to look up 127.0.0.1:1 (port 1)",
        ),
        ("", "a ada:SECRET@host b", "a host b"),
        ("", "a ada:SEC@RET@host b", "a host b"),
        ("", "(ada:SECRET@[::1]:80)", "[::1]:80)"),
        ("", ":@host", "host"),
        ("", "at ada:x/y:SECRET@host", "at ada:x/host"),
        ("", "at ada:x\ty:SECRET@host\nz", "at ada:x\thost\nz"),
        ("", "mail ada@host: no", "mail ada@host: no"),
        ("", "https://ada:SEC'RET@host/x y", "https://host/x y"),
        ("", "https://host?a@b c", "https://host c"),
        // With a `/` too many, and a path.
        ("", "https:///ada:SEC'RET@host/x y", "https:///host/x y"),
        ("", "'https:////SECRET@host/x'", "'https:////host/x'"),
        ("", "https:/ada:SECRET@host/x", "https:/host/x"),
        ("", "at file:///a@b/x y", "at file:///a@b/x y"),
        // The name in the URL of the remote goes wherever it stands, when it has the 8 bytes of a secret.
        ("https://longname@host/x", "a longname, longname@b", "a , b"),
        (
            "https://sevenby@host/x",
            "a sevenby, sevenby@b",
            "a sevenby, sevenby@b",
        ),
        ("TOKENofMANYbytes@host:x", "no TOKENofMANYbytes!", "no !"),
        (&of_token, &says_token, "no , host"),
        ("longname@host:x", "longname@host: no", "host: no"),
        ("https://SECRETKEY@host/x", "bad SECRETKEY.", "bad ."),
        // A short one goes only where it is seen to be one.
        ("ssh://ada@host/x", denied, denied),
        ("ada@host:x", denied, denied),
        ("ada@host:x", "no 'ada@host:x'", "no 'host:x'"),
        (
            "https://me@host/x",
            "at me:x@host, https://me@host/y, me@home",
            "at host, https://host/y, me@home",
        ),
        // `git` is the name on most hosts, a word of Git's own and a part of the names of hosts.
        ("ssh://git@github.com/x", no_repository, no_repository),
        ("ssh://git@github.com/x", at_github, at_github),
        ("git@github.com:x", at_github, at_github),
        // OpenSSH writes a host in lower case. Only the letters of ASCII have two cases here.
        ("https://LONGname@host/x", "longNAME: longname@a", ": a"),
        // No name.
        ("https://host:80/x", "host 80", "host 80"),
        ("https://@host/x", "from @ host", "from @ host"),
        // Only the remote itself could make it come together again. Then nothing of the words is left.
        ("https://SECRETSS@host/x", "SECRSECRETSSETSS", ""),
    ];
    for (url, words, shown) in rows {
        let urls: &[&str] = if url.is_empty() { &[] } else { &[url] };
        assert_eq!(
            passed(words, urls).as_deref(),
            Some(*shown),
            "{url} {words}"
        );
    }
    // The first 100 bytes of what is longer. Shorter starts can be anything.
    let long: String = (0..60).map(|at| format!("{at:02}")).collect();
    let url = format!("ssh://{long}@host/x");
    for (words, shown) in [
        (&long[..], ""),
        (&long[..100], ""),
        (&long[..99], &long[..99]),
        (&long[..101], &long[100..101]),
    ] {
        assert_eq!(passed(words, &[&url]).as_deref(), Some(shown), "{words}");
    }
}

// REQ-PRIV-001, REQ-NFR-006, ARCHITECTURE section 5.5: a program can print a password, or a name that is not plain, in more
// forms than anybody thinks of. So nothing is passed on for a remote with a URL that has one.
#[test]
fn words_are_held_back_unless_every_url_is_plain() {
    let plain = [
        "https://host/x",
        "host:x",
        "/a/b",
        "../x",
        "",
        "git@github.com:org/repo",
        "T-o.k_3n@host:x",
        "T@[host.example:22]:x",
        "ssh://T@[::1]:22/x",
        "git+ssh://git@host/x",
        "https://acmecorp@dev.azure.com/acmecorp/My%20Project/_git/app",
        "https://account-name@bitbucket.org/account-name/repository.git",
        "https://@host/x",
        "helper::https://host/x",
        "https://host:80/x",
        // Git takes neither for a name, and shows the whole path.
        "ada@host/x",
        "C:\\x",
    ];
    let odd = [
        // A password.
        "https://ada:SECRET@host/x",
        "https:///ada:SECRET@host/x",
        "https:/ada:SECRET@host/x",
        "https:///longname@host/x",
        "https://:SECRET@host/x",
        "ssh://me%40example.com:SECRET%2FRET@host/x",
        "ada:SECRET@host/x",
        "ada:SEC/RET@host:x",
        "me@example.com:SECRET@host/x",
        "[host.example:22]:SECRET@other.example/x",
        "[::1]:team@corp/x",
        "https://corp/ada:SECRET@host/x",
        "https://ada?x:SECRET@host/x",
        "ada://a://SECRET@host/x",
        "ada::SECRET@host/x",
        // A name with something in it that is not plain.
        "https://%6congname@host/x",
        "https://l\u{f6}ngname@host/x",
        "https://long name@host/x",
        "https://long+name@host/x",
        "https://me@example.com@host/x",
        "ssh://longname%2Fx@host/x",
        "[longname@host:22]:x",
        "ssh://[longname@host]/x",
        "helper::https://longname@host/x",
        "helper::longname@host/x",
        "./team@corp:x",
        // Git decodes these, and finds a name before the host.
        "ssh://longname%40host/x",
        "ssh://ada:SECRET%40host/x",
        "ssh://ada:SEC/RET%40host/x",
        // An `@` in a path is not told from one that ends a password.
        "git@host.example:org/repo@v2.git",
        "git@host.example:repo@v2.git",
        "https://host/@other/x",
        "/a/b@c",
        "https://host/x?a@b",
        // `share` hides more of these than a plain name: a query, a fragment, and what most likely is a password.
        "ssh://host.example/x?token=SECRET",
        "https://ada@host/x?SECRET",
        "https://host/x#SECRET",
        "helper::https://host/x?SECRET",
        "ssh://ada:SECRET/x",
        "ssh://ada:SECRET%2540host.example/x",
        "https://acmecorp@host:a/acmecorp",
    ];
    let words = "fatal: no";
    for url in plain {
        assert_eq!(passed(words, &[url]).as_deref(), Some(words), "{url}");
        for odd in odd {
            assert_eq!(passed(words, &[url, odd]), None, "{odd}");
            assert_eq!(passed("", &[odd, url]), None, "{odd}");
        }
    }
}

// REQ-PRIV-001, REQ-NFR-006: hosts hand out URLs with the name of an account before the host and in the path. The path is
// shown, so the name is no secret, and it stays in the words of Git.
#[test]
fn an_account_that_the_path_shows_stays_in_the_words() {
    let azure = "https://acmecorp@dev.azure.com/acmecorp/project/_git/app";
    let words =
        "'https://dev.azure.com/acmecorp/project/_git/app' of acmecorp, acmecorp@dev.azure.com";
    let bitbucket = "https://account-name@bitbucket.org/account-name/repository.git";
    let of_bitbucket = "account-name/repository.git of account-name";
    let rows = [
        (azure, words, words),
        (azure, "acmecorp:x@host", "host"),
        (azure, "https://acmecorp@host/y", "https://host/y"),
        (bitbucket, of_bitbucket, of_bitbucket),
        // The letters have to be the same, and it has to be the same URL.
        ("https://AcmeCorp@host/acmecorp/app", "acmecorp", ""),
        ("https://acmecorp@host/app", "acmecorp", ""),
        ("acmecorp@host:acmecorp/app", "acmecorp", "acmecorp"),
    ];
    for (url, words, shown) in rows {
        assert_eq!(
            passed(words, &[url]).as_deref(),
            Some(shown),
            "{url} {words}"
        );
    }
    let other = "https://acmecorp@host/app";
    assert_eq!(passed("acmecorp", &[azure, other]).as_deref(), Some(""));
}

/// Whether the shown form is the URL, or the URL without one name of plain characters and the `@` behind it.
fn hides_a_plain_name_at_most(url: &str, shown: &str) -> bool {
    let is_plain = |char: char| char.is_ascii_alphanumeric() || "._-".contains(char);
    let is_without = |(at, _): (usize, &str)| {
        let before = &url[..at];
        let start = before.trim_end_matches(is_plain).len();
        let mut starts = start..=at;
        starts.any(|start| [&url[..start], &url[at + 1..]].concat() == shown)
    };
    shown == url || url.match_indices('@').any(is_without)
}

// REQ-PRIV-001, REQ-NFR-006, ARCHITECTURE section 5.5: what `share` hides and what the words of Git may show never part ways.
#[test]
fn words_are_passed_on_only_when_the_url_is_shown_but_for_a_plain_name() {
    let any = |rng: &mut Rng, size: usize| {
        let pieces = [
            "ssh://", "https://", "a::", "://", ":", "@", "/", "?", "#", "%40", "%2540", "ada",
            "host", "80", "[", "]", ".", "-", " ", "\u{e9}",
        ];
        (0..size).map(|_| *rng.pick(&pieces)).collect::<String>()
    };
    check(20_000, 9, any, |url| {
        let words = passed("no", &[url]);
        words.is_none() || hides_a_plain_name_at_most(url, &shown_url(url))
    });
    // The property has something to say on both sides.
    assert!(hides_a_plain_name_at_most("ssh://ada@h/x", "ssh://h/x"));
    assert!(!hides_a_plain_name_at_most("ssh://a:b@h/x", "ssh://h/x"));
    assert!(!hides_a_plain_name_at_most("ssh://h/x?y", "ssh://h/x"));
}

/// Words with these parts and what Git and other programs have around them.
fn any_words(rng: &mut Rng, size: usize, parts: &[String]) -> String {
    let around = [
        "", " ", "@", "/", ":", "https://", "host", "\n", "a", "*", "x:y@",
    ];
    let mut word = || match rng.below(2) {
        0 => rng.pick(parts).clone(),
        _ => rng.pick(&around).to_string(),
    };
    (0..size).map(|_| word()).collect()
}

// REQ-PRIV-001, REQ-NFR-008: whatever Git says about a remote with a plain name, that is not in it afterwards when it can be a
// secret, and a short one takes nothing with it.
#[test]
fn no_words_have_a_name_of_the_remote() {
    let any = |rng: &mut Rng, size: usize| {
        let plain = ["a", "B", "3", ".", "_", "-", "ab", "Zq7Zq7Zq7Zq7"];
        let pieces = 1 + rng.below(16);
        let name: String = (0..pieces).map(|_| *rng.pick(&plain)).collect();
        let start = name[..name.len().min(100)].to_string();
        let parts = [name.clone(), name.to_ascii_lowercase(), start];
        let words = any_words(rng, size, &parts);
        (format!("https://{name}@host/x"), name, words)
    };
    check(8_000, 12, any, |(url, name, words)| {
        let shown = passed(words, &[url]).unwrap();
        let low = shown.to_ascii_lowercase();
        let name = name.to_ascii_lowercase();
        let start = &name[..name.len().min(100)];
        let is_long = name.len() >= 8;
        // Short ones take nothing out of words that have none of the shapes.
        let has_shape = words.contains('@') || words.contains("://");
        let is_whole = is_long || has_shape || shown == *words;
        shown.len() <= words.len() && !(is_long && low.contains(start)) && is_whole
    });
}

// REQ-PRIV-001, REQ-NFR-008: whatever a password or a name that is not plain has in it, no words are passed on.
#[test]
fn no_words_are_passed_on_for_any_url_with_a_password() {
    let any = |rng: &mut Rng, size: usize| {
        let odd: Vec<char> = "aB3.-_:/?#[]@%+~!$&*(),;='\" \t\n\u{e9}".chars().collect();
        let mut text = |size: usize| (0..size).map(|_| *rng.pick(&odd)).collect::<String>();
        let (name, password) = (text(size / 2), text(size));
        let user = match rng.below(3) {
            0 => format!("{name}+"),
            1 => format!("{name}%41{password}"),
            _ => format!("{name}:{password}"),
        };
        let start = *rng.pick(&[
            "",
            "ssh://",
            "https://",
            "https:///",
            "ssh:////",
            "git://",
            "a::",
            "a::https://",
            "[",
        ]);
        let at = *rng.pick(&["@", "@", "%40"]);
        format!("{start}{user}{at}host:x")
    };
    check(8_000, 12, any, |url| {
        let urls = ["https://host/x", url, "git@host:x"];
        passed(url, &urls).is_none() && passed("no", &[url]).is_none()
    });
}

// REQ-PRIV-001, REQ-NFR-008: no user name, password, query or fragment is in any text that is shown.
#[test]
fn nothing_private_is_ever_shown() {
    let url = |rng: &mut Rng, size: usize| {
        let helper = *rng.pick(&["", "", "a::", "a::b-c::"]);
        let odd: Vec<char> = "ab:@%+-._~!$&*(),;=[]".chars().collect();
        let secret: String = (0..size).map(|_| *rng.pick(&odd)).collect();
        let host = *rng.pick(&["host", "host:80", "[::1]:80"]);
        let slashes = *rng.pick(&["", "", "/", "//"]);
        let end = *rng.pick(&["", "/", "/x", "/x@y"]);
        let query = *rng.pick(&["", "?SECRET", "#SECRET", "?a=SECRET#SECRET"]);
        let shown = format!("{helper}https://{slashes}{host}{end}");
        (
            format!("{helper}https://{slashes}USER:{secret}SECRET@{host}{end}{query}"),
            shown,
        )
    };
    check(2_000, 12, url, |(url, shown)| {
        let words = passed(&format!("no: '{url}' {url}\n"), &[]);
        let expected = format!("no: '{shown}' {shown}\n");
        shown_url(url) == *shown && words == Some(expected)
    });
    let any = |rng: &mut Rng, size: usize| {
        let pieces = [
            "://", "::", ":", "@", "/", "?", "#", "a", " ", "'", "\u{e9}", "[",
        ];
        (0..size).map(|_| *rng.pick(&pieces)).collect::<String>()
    };
    check(3_000, 20, any, |text| {
        let url = shown_url(text);
        let words = passed(text, &[]).unwrap();
        // What is shown once is shown the same again. Only a name that stood before the host says that a later `@` belongs
        // to the path, and it is not there any more.
        let mut address = url.as_str();
        let mut had_name = false;
        loop {
            // One without a host can look like a helper without a name.
            let host = address.split_once(':').map(|(host, _)| host);
            had_name |= host.is_some_and(|host| text.contains(&format!("@{host}:")));
            match address.split_once("::") {
                Some((name, after)) if name.chars().all(|char| char == 'a') => address = after,
                _ => break,
            }
        }
        let is_same = shown_url(&url) == url || had_name && shown_url(&format!("x@{url}")) == url;
        let of_words = passed(text, &[text]);
        let is_shorter = of_words.is_none_or(|words| words.len() <= text.len());
        url.len() <= text.len() && words.len() <= text.len() && is_shorter && is_same
    });
}

// REQ-PRIV-001, REQ-NFR-006: Git prints the URL of a helper with its password.
#[test]
fn a_report_has_no_password_in_any_text() {
    let id = "a".repeat(40);
    let output = format!(
        "To helper::https://USER:SECRET@host/x?SECRET\n!\t{id}^0:{LEDGER}\t[remote rejected] (see https://USER:SECRET@host/y)\nDone\n"
    );
    let read = |urls: &[String]| {
        let report = read_push(output.as_bytes(), &[ledger(None, 'a')], urls);
        assert_eq!(report[0].url, "helper::https://host/x");
        report
    };
    let answer = |report: &[At]| report[0].refs.values().next().unwrap().clone();
    // For a remote whose own URL has a password there are no words at all.
    let of_remote = read(&["helper::https://USER:SECRET@host/x?SECRET".to_string()]);
    assert_eq!(answer(&of_remote), Answer::NotTaken(None));
    let report = read(&["https://host/x".to_string()]);
    let words = "[remote rejected] (see https://host/y)".to_string();
    assert_eq!(answer(&report), Answer::NotTaken(Some(words)));
    // The words of a remote and its URL are for a person who asks for them, not for a log.
    let debug = format!("{report:?}");
    for private in ["SECRET", "USER", "host", "rejected"] {
        assert!(!debug.contains(private), "{debug}");
    }
    assert!(
        debug.contains(LEDGER) && debug.contains("NotTaken"),
        "{debug}"
    );
}
