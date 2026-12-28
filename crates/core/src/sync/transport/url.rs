//! What may be shown of a URL: never the part before `@`, a query or a fragment, because each can hold a password or a
//! token (FORMATS section 6, `consent`).

use std::cmp::Reverse;

use super::printed::{forms, has, without};

/// The URL as it may be shown, also one of a helper (`<helper>::<address>`), which Git itself prints as it is.
///
/// The host that is shown is the one that Git speaks to. Of an address that no Git can use, because a password in it is not
/// written as it has to be, less is shown rather than more. A path on this machine is shown whole. So is one on a host that
/// has a name before it, but for what ends with an `@` before its first `/`.
pub fn shown_url(url: &str) -> String {
    let mut shown = url.to_string();
    let mut had_name = false;
    loop {
        let (helpers, address) = at_address(&shown);
        let (next, has_name) = shown_address(address, had_name);
        let next = [helpers, &next].concat();
        // Each round makes it shorter.
        if next.len() >= shown.len() {
            return shown;
        }
        shown = next;
        had_name = has_name;
    }
}

/// Whether a text is what [`shown_url`] gives for some URL. The path of one can have an `@` when a name stood before the
/// host, and nothing else tells that any more.
pub(in crate::sync) fn is_shown_url(url: &str) -> bool {
    shown_url(url) == url || shown_url(&["x@", url].concat()) == url
}

/// A name of the user with fewer bytes is no token (most are `git`), and it can be a part of any word or host.
const MIN_SECRET_NAME_BYTES: usize = 8;

/// Words of Git or of a remote as they may be passed on, or None when they are held back (ARCHITECTURE section 5.5).
///
/// `urls` are all of the remote, as they are configured and as Git rewrites them. A program can print a part of one in more
/// forms than anybody thinks of, but for a name in which nothing is quoted, escaped or cut. So there are words only when
/// [`shown_url`] hides nothing but such a name of each URL. Then every URL in them is as it may be shown, a bare
/// `<user>:<password>@` is gone, and so is the name, wherever it stands and also as a program prints it, when it is long
/// enough to be a secret and the URL does not show it anyway.
pub fn shown_words(words: &str, urls: &[String]) -> Option<String> {
    let names: Option<Vec<&str>> = urls.iter().map(|url| plain_name(url)).collect();
    let names = names?;
    let mut shown = words.to_string();
    for url in urls {
        // They are found also where a space or a quote in them hides their end.
        let without_it = shown_url(url);
        if without_it != *url {
            shown = shown.replace(url, &without_it);
        }
    }
    shown = with_shown_urls(&shown);
    let names = names.into_iter().zip(urls);
    let secret = names.filter(|(name, url)| {
        name.len() >= MIN_SECRET_NAME_BYTES && !shown_url(url).contains(*name)
    });
    let mut private: Vec<String> = secret.flat_map(|(name, _)| forms(name)).collect();
    // One can be a part of another.
    private.sort_by_key(|part| Reverse(part.len()));
    for part in &private {
        shown = without(&shown, part);
    }
    shown = without_bare_passwords(&shown);
    // What is left can come together to one of them again. Only somebody who knows it can write words like that.
    Some(match private.iter().any(|part| has(&shown, part)) {
        true => String::new(),
        false => shown,
    })
}

/// The name before the host in a URL that has nothing else before an `@`, or an empty one in a URL without an `@`. None for
/// every other URL: it can have a password, or a name that a program prints in another way. None also when [`shown_url`]
/// leaves out anything but this name, whatever that is, so that the words never have what is not shown.
fn plain_name(url: &str) -> Option<&str> {
    let address = scheme_of(url).map_or(url, |(_, address)| address);
    // Git reads an encoded one in some URLs.
    if address.contains("%40") {
        return None;
    }
    let shown = shown_url(url);
    let Some((name, rest)) = address.split_once('@') else {
        return (shown == url).then_some("");
    };
    let is_plain = |char: char| char.is_ascii_alphanumeric() || "._-".contains(char);
    let scheme = url.strip_suffix(address).unwrap_or_default();
    let is_only_hidden = shown == url || shown == [scheme, rest].concat();
    (is_only_hidden && !rest.contains('@') && name.chars().all(is_plain)).then_some(name)
}

/// The words with everything that has a `://` as it may be shown.
fn with_shown_urls(words: &str) -> String {
    let mut all = String::new();
    let mut rest = words;
    while let Some((before, _)) = rest.split_once("://") {
        let before_scheme = before.trim_end_matches(is_of_scheme);
        let from = rest.strip_prefix(before_scheme).unwrap_or_default();
        let (scheme, address) = from.split_once("://").unwrap_or_default();
        let (slashes, address) = at_slashes(scheme, address);
        // A quote can also be a part of a password.
        let end = address.find(|char: char| char.is_ascii_whitespace() || "/?#".contains(char));
        let authority = end.and_then(|end| address.get(..end)).unwrap_or(address);
        let address = match authority.rsplit_once('@') {
            Some((private, _)) => address
                .strip_prefix(private)
                .and_then(|address| address.strip_prefix('@'))
                .unwrap_or_default(),
            None => address,
        };
        let end = address.find(ends_url).unwrap_or(address.len());
        let (address, after) = address.split_at_checked(end).unwrap_or_default();
        all.push_str(before_scheme);
        all.push_str(&shown_url(&[scheme, "://", slashes, address].concat()));
        rest = after;
    }
    all.push_str(rest);
    all
}

/// The words without each run before an `@` that has a `:` in it. White space and a `/` end a run.
fn without_bare_passwords(words: &str) -> String {
    let runs = words.split_inclusive(|char: char| char.is_ascii_whitespace() || char == '/');
    let shown = runs.map(|run| match run.rsplit_once('@') {
        Some((private, host)) if private.contains(':') => host,
        _ => run,
    });
    shown.collect()
}

/// What is taken for a password in the path on a host that has a name before it, and what comes behind its `@`. Behind the
/// first `/` an `@` is a part of the path.
fn at_password(path: &str) -> Option<(&str, &str)> {
    let (first, _) = path.split_once('/').unwrap_or((path, ""));
    let (password, _) = first.rsplit_once('@')?;
    let behind = path.strip_prefix(password)?.strip_prefix('@')?;
    Some((password, behind))
}

/// The scheme of an address and what follows its `://`.
fn scheme_of(address: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    scheme.chars().all(is_of_scheme).then_some((scheme, rest))
}

/// Each `/` too many behind the `://` of a scheme, and the address behind them. curl takes up to three for two, and logs in to
/// the host that follows. Git reads a path without a host in some, and there the login stands all the same. Behind `file` a
/// path on this machine begins with one.
fn at_slashes<'a>(scheme: &str, rest: &'a str) -> (&'a str, &'a str) {
    let address = match scheme {
        "file" => rest,
        _ => rest.trim_start_matches('/'),
    };
    (rest.strip_suffix(address).unwrap_or_default(), address)
}

/// The schemes of which Git itself reads the whole URL. It decodes it first, and only a `/` ends the host then.
const READ_BY_GIT: [&str; 4] = ["ssh", "git", "git+ssh", "ssh+git"];

/// The part with the host of what follows a scheme, and what comes behind it.
fn at_path<'a>(scheme: &str, rest: &'a str) -> (&'a str, &'a str) {
    let ends: &[char] = match READ_BY_GIT.contains(&scheme) {
        true => &['/'],
        false => &['/', '?', '#'],
    };
    let end = rest.find(ends).unwrap_or(rest.len());
    rest.split_at_checked(end).unwrap_or((rest, ""))
}

/// The user and the host in the part of a URL with the host. The `@` between them can be an encoded one.
fn at_host(authority: &str) -> Option<(&str, &str)> {
    let (written, encoded) = (authority.rsplit_once('@'), authority.rsplit_once("%40"));
    let host_of = |found: &(&str, &str)| found.1.len();
    // The last one has the shorter host.
    written.into_iter().chain(encoded).min_by_key(host_of)
}

/// The host and the path of `<host>:<path>`, which has no scheme. None when it is a path on this machine, because a `/`
/// comes before the `:`. A `:` in brackets belongs to the host. They begin the address or follow an `@`.
fn host_and_path(address: &str) -> Option<(&str, &str)> {
    let (start, path) = address.split_once(':')?;
    if start.contains('/') {
        return None;
    }
    let before = address.split_once("@[").map_or("", |(before, _)| before);
    let brackets = address.strip_prefix(before).unwrap_or_default();
    let brackets = brackets.strip_prefix('@').unwrap_or(brackets);
    let behind = match brackets.starts_with('[') {
        true => brackets.split_once(']').map(|(_, behind)| behind),
        false => None,
    };
    let Some((_, path)) = behind.and_then(|behind| behind.split_once(':')) else {
        return Some((start, path));
    };
    let host = address.strip_suffix(path)?.strip_suffix(':')?;
    Some((host, path))
}

/// Whether a URL in a text is over at this character.
fn ends_url(char: char) -> bool {
    char.is_whitespace() || char.is_control() || "'\"`<>".contains(char)
}

fn is_of_scheme(char: char) -> bool {
    char.is_ascii_alphanumeric() || "+-.".contains(char)
}

/// The names of the helpers, each with its `::`, and the address behind them.
fn at_address(url: &str) -> (&str, &str) {
    let mut address = url;
    while let Some((name, after)) = address.split_once("::")
        && name.chars().all(is_of_scheme)
    {
        address = after;
    }
    (url.strip_suffix(address).unwrap_or_default(), address)
}

/// An address without what is private in it, and whether it had a name before a host and has no scheme. `had_name` says that
/// of the address of which this one is what is left.
fn shown_address(address: &str, had_name: bool) -> (String, bool) {
    if let Some((scheme, rest)) = scheme_of(address) {
        let (slashes, rest) = at_slashes(scheme, rest);
        let (authority, path) = at_path(scheme, rest);
        let host = without_user(authority, at_host(authority));
        let host = host.split(['?', '#']).next().unwrap_or_default();
        let start = [scheme, "://", slashes].concat();
        let shown = match without_bad_port(host) {
            Some(name) => [&start, name].concat(),
            None => {
                let path = path.split(['?', '#']).next().unwrap_or_default();
                [&start, host, path].concat()
            }
        };
        return (shown, false);
    }
    let Some((host, path)) = host_and_path(address) else {
        return (address.to_string(), false);
    };
    let found = host.rsplit_once('@');
    let has_name = had_name || found.is_some();
    let path = match has_name {
        true => at_password(path).map_or(path, |(_, behind)| behind),
        false => after_at(path),
    };
    let shown = [&without_user(host, found), ":", path].concat();
    (shown, has_name)
}

/// A host without the user before it, given the two apart. Brackets that are around both stay around the host.
fn without_user(all: &str, found: Option<(&str, &str)>) -> String {
    match found {
        None => all.to_string(),
        Some((user, host)) => {
            let is_inside = user.starts_with('[') && !host.starts_with('[') && host.contains(']');
            [if is_inside { "[" } else { "" }, host].concat()
        }
    }
}

fn after_at(text: &str) -> &str {
    text.rsplit_once('@').map_or(text, |(_, after)| after)
}

/// The host alone, when what follows it is no port. It is then the start of a password with a `/`, `?` or `#` in it.
fn without_bad_port(host: &str) -> Option<&str> {
    // The colons of an address in brackets are its own.
    let from = host.find(']').unwrap_or_default();
    let (_, rest) = host.split_at_checked(from)?;
    let (_, port) = rest.split_once(':')?;
    let is_port = port.bytes().all(|byte| byte.is_ascii_digit());
    host.strip_suffix(port)?
        .strip_suffix(':')
        .filter(|_| !is_port)
}
