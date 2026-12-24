//! What may be shown of a URL: never the part before `@`, a query or a fragment, because each can hold a password or a
//! token (FORMATS section 6, `consent`).

/// The URL as it may be shown, also one of a helper (`<helper>::<address>`), which Git itself prints as it is.
///
/// The host that is shown is the one that Git speaks to. Of an address that no Git can use, because a password in it is not
/// written as it has to be, less is shown rather than more. A path on this machine is shown whole.
pub fn shown_url(url: &str) -> String {
    let mut shown = url.to_string();
    loop {
        let (helpers, address) = at_address(&shown);
        let next = [helpers, &shown_address(address)].concat();
        // Each round makes it shorter.
        if next.len() >= shown.len() {
            return shown;
        }
        shown = next;
    }
}

/// Words of Git or of a remote with every URL in them as it may be shown. `urls` are the ones that are known, which are
/// found also where a space or a quote in them hides their end.
pub fn shown_words(words: &str, urls: &[String]) -> String {
    let mut words = words.to_string();
    for url in urls {
        // A helper gets the address alone.
        for private in [url, at_address(url).1] {
            let shown = shown_url(private);
            if shown != private {
                words = words.replace(private, &shown);
            }
        }
    }
    let mut all = String::new();
    let mut rest = words.as_str();
    while let Some((before, _)) = rest.split_once("://") {
        let before_scheme = before.trim_end_matches(is_of_scheme);
        let from = rest.strip_prefix(before_scheme).unwrap_or_default();
        let (url, after) = match from.find(ends_url) {
            Some(end) => from.split_at_checked(end).unwrap_or((from, "")),
            None => (from, ""),
        };
        all.push_str(before_scheme);
        all.push_str(&shown_url(url));
        rest = after;
    }
    all.push_str(rest);
    all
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

fn shown_address(address: &str) -> String {
    if let Some((scheme, rest)) = address.split_once("://")
        && scheme.chars().all(is_of_scheme)
    {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at_checked(end).unwrap_or_default();
        let host = after_at(authority);
        let start = [scheme, "://"].concat();
        return match without_bad_port(host) {
            Some(name) => [&start, name].concat(),
            None => {
                let path = path.split(['?', '#']).next().unwrap_or_default();
                [&start, host, path].concat()
            }
        };
    }
    // `<user>@<host>:<path>`. A `/` before the `:` makes it a path on this machine.
    match address.split_once(':') {
        Some((host, path)) if !host.contains('/') => [after_at(host), ":", after_at(path)].concat(),
        _ => address.to_string(),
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
