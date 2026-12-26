//! A strict reader for the pages of the viewer: what a browser would show, where its links and forms lead, and
//! everything that a page could run or load.
//!
//! It is stricter than a browser: text that a browser would repair (a bare `<`, an attribute without quotes that holds
//! an odd character) fails the test, because the page is made by a program that has no need of it.

/// A piece of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A start tag: its name in lower case, and its attributes with their values decoded.
    Open(String, Vec<(String, String)>),
    /// An end tag.
    Close(String),
    /// Text, decoded.
    Text(String),
}

/// Elements whose content is text for the reader of HTML, never tags.
const RAW: [&str; 4] = ["script", "style", "textarea", "title"];

/// A page in pieces, with the path that it was asked under (`/<key>/view/…?…`).
#[derive(Clone, Debug)]
pub struct Page {
    pub at: String,
    pub pieces: Vec<Piece>,
}

/// A form: where it leads and the fields that a browser would send as they stand.
#[derive(Clone, Debug)]
pub struct Form {
    pub action: String,
    pub method: String,
    pub fields: Vec<Field>,
}

/// A field of a form.
#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub value: String,
    pub kind: String,
    /// Whether a browser sends it as it stands: a checkbox only when it is checked.
    pub is_sent: bool,
    pub attributes: Vec<(String, String)>,
}

impl Page {
    /// Reads a page. `at` is the target that it was asked with.
    #[track_caller]
    pub fn read(html: &str, at: &str) -> Page {
        let mut pieces = Vec::new();
        let mut rest = html;
        while !rest.is_empty() {
            let Some(start) = rest.find('<') else {
                pieces.push(Piece::Text(decoded(rest)));
                break;
            };
            if start > 0 {
                pieces.push(Piece::Text(decoded(&rest[..start])));
                rest = &rest[start..];
            }
            if let Some(after) = rest.strip_prefix("<!--") {
                let end = after.find("-->").expect("the end of a comment");
                rest = &after[end + 3..];
                continue;
            }
            if rest
                .get(..9)
                .is_some_and(|start| start.eq_ignore_ascii_case("<!doctype"))
            {
                let end = rest.find('>').expect("the end of the document type");
                rest = &rest[end + 1..];
                continue;
            }
            let (piece, after) = tag(rest);
            rest = after;
            if let Piece::Open(name, _) = &piece
                && RAW.contains(&name.as_str())
            {
                let close = format!("</{name}");
                let end = rest
                    .to_ascii_lowercase()
                    .find(&close)
                    .expect("the end of an element with raw text");
                let text = match name.as_str() {
                    "script" | "style" => rest[..end].to_string(),
                    _ => decoded(&rest[..end]),
                };
                pieces.push(piece);
                pieces.push(Piece::Text(text));
                rest = &rest[end..];
                continue;
            }
            pieces.push(piece);
        }
        Page {
            at: at.to_string(),
            pieces,
        }
    }

    /// What a person reads in the body: each run of blanks is one space, and elements end words. The text of `pre`
    /// loses its line ends too; [`Page::texts`] keeps them.
    pub fn text(&self) -> String {
        let joined: Vec<String> = self.texts();
        joined
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The pieces of text of the body, as they are.
    pub fn texts(&self) -> Vec<String> {
        let mut in_head = false;
        let mut texts = Vec::new();
        for piece in &self.pieces {
            match piece {
                Piece::Open(name, _) if name == "head" => in_head = true,
                Piece::Close(name) if name == "head" => in_head = false,
                Piece::Text(text) if !in_head => texts.push(text.clone()),
                _ => {}
            }
        }
        texts
    }

    /// The text of the body without any mark-up between, so that a text with marks in it reads as one.
    pub fn joined(&self) -> String {
        self.texts().concat()
    }

    /// Every start tag of this name, with its attributes.
    pub fn tags(&self, name: &str) -> Vec<&[(String, String)]> {
        self.pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Open(other, attributes) if other == name => Some(attributes.as_slice()),
                _ => None,
            })
            .collect()
    }

    /// The text inside each element of this name, which must not hold another of the same name.
    pub fn inside(&self, name: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut open: Option<String> = None;
        for piece in &self.pieces {
            match piece {
                Piece::Open(other, _) if other == name => open = Some(String::new()),
                Piece::Close(other) if other == name => found.extend(open.take()),
                Piece::Text(text) => {
                    if let Some(inner) = &mut open {
                        inner.push_str(text);
                    }
                }
                _ => {}
            }
        }
        found
    }

    /// Every link of the page as the target that a browser would ask for, in their order.
    #[track_caller]
    pub fn links(&self) -> Vec<String> {
        self.tags("a")
            .iter()
            .filter_map(|attributes| value(attributes, "href"))
            .map(|href| self.resolved(href))
            .collect()
    }

    /// The links with the text that they stand under.
    #[track_caller]
    pub fn named_links(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        let mut open: Option<(String, String)> = None;
        for piece in &self.pieces {
            match piece {
                Piece::Open(name, attributes) if name == "a" => {
                    open =
                        value(attributes, "href").map(|href| (String::new(), self.resolved(href)));
                }
                Piece::Close(name) if name == "a" => found.extend(open.take()),
                Piece::Text(text) => {
                    if let Some((name, _)) = &mut open {
                        name.push_str(text);
                    }
                }
                _ => {}
            }
        }
        found
    }

    /// The IDs of the commits that the page links to, each once, in the order of their first link.
    #[track_caller]
    pub fn commits(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for link in self.links() {
            let Some((_, rest)) = link.split_once("/view/commit/") else {
                continue;
            };
            let id = rest.split(['?', '#']).next().unwrap_or_default();
            if !found.iter().any(|other| other == id) {
                found.push(id.to_string());
            }
        }
        found
    }

    /// The forms of the page.
    #[track_caller]
    pub fn forms(&self) -> Vec<Form> {
        let mut forms: Vec<Form> = Vec::new();
        let mut is_open = false;
        for piece in &self.pieces {
            match piece {
                Piece::Open(name, attributes) if name == "form" => {
                    is_open = true;
                    let action = value(attributes, "action").unwrap_or_default();
                    forms.push(Form {
                        action: self.resolved(action),
                        method: value(attributes, "method")
                            .unwrap_or("get")
                            .to_ascii_lowercase(),
                        fields: Vec::new(),
                    });
                }
                Piece::Close(name) if name == "form" => is_open = false,
                Piece::Open(name, attributes) if is_open && name == "input" => {
                    let kind = value(attributes, "type").unwrap_or("text").to_string();
                    let field = Field {
                        name: value(attributes, "name").unwrap_or_default().to_string(),
                        value: value(attributes, "value").unwrap_or_default().to_string(),
                        is_sent: match kind.as_str() {
                            "checkbox" | "radio" => value(attributes, "checked").is_some(),
                            "submit" | "button" | "reset" => false,
                            _ => value(attributes, "name").is_some(),
                        },
                        kind,
                        attributes: attributes.clone(),
                    };
                    forms.last_mut().expect("a form is open").fields.push(field);
                }
                _ => {}
            }
        }
        forms
    }

    /// The target that a browser asks for when it follows `href` on this page. An address that names a scheme, a host
    /// or a path from the root fails the test: the links of a page are relative (ARCHITECTURE §5.12).
    #[track_caller]
    pub fn resolved(&self, href: &str) -> String {
        let shown = crate::viewer::masked(href);
        assert!(!href.starts_with('/'), "not a relative link: {shown}");
        let first = href.split(['/', '?', '#']).next().unwrap_or_default();
        assert!(!first.contains(':'), "a browser sees a scheme in {shown}");
        assert!(
            !href.contains(['\\', '\n', '\t', ' ']),
            "a link with a character that a browser changes: {shown}"
        );
        let href = href.split('#').next().unwrap_or_default();
        let (path, query) = match href.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (href, None),
        };
        let (at, at_query) = match self.at.split_once('?') {
            Some((at, query)) => (at, Some(query)),
            None => (self.at.as_str(), None),
        };
        if path.is_empty() {
            return match query.or(at_query) {
                Some(query) => format!("{at}?{query}"),
                None => at.to_string(),
            };
        }
        let mut parts: Vec<&str> = at.split('/').collect();
        parts.pop();
        let mut ends_open = false;
        for part in path.split('/') {
            ends_open = matches!(part, "." | "..");
            match part {
                "." => {}
                // The first part is the empty one before the first slash.
                ".." if parts.len() > 1 => drop(parts.pop()),
                ".." => {}
                part => parts.push(part),
            }
        }
        if ends_open {
            parts.push("");
        }
        let path = parts.join("/");
        match query {
            Some(query) => format!("{path}?{query}"),
            None => path,
        }
    }

    /// Checks that nothing in the page can run, and that it loads its one style sheet and nothing else.
    #[track_caller]
    pub fn assert_inert(&self, key: &str) {
        for piece in &self.pieces {
            let Piece::Open(name, attributes) = piece else {
                continue;
            };
            assert!(
                KNOWN.contains(&name.as_str()),
                "the page has an element that this test does not know to be harmless: {name}"
            );
            for (attribute, value) in attributes {
                assert!(
                    !attribute.starts_with("on"),
                    "{name} has the handler {attribute}"
                );
                assert!(
                    !matches!(
                        attribute.as_str(),
                        "src"
                            | "srcset"
                            | "srcdoc"
                            | "style"
                            | "ping"
                            | "formaction"
                            | "background"
                            | "data"
                            | "poster"
                            | "xlink:href"
                            | "manifest"
                            | "http-equiv"
                    ),
                    "{name} has the attribute {attribute}"
                );
                if attribute == "href" || attribute == "action" {
                    let target = self.resolved(value);
                    assert!(
                        target.starts_with(&format!("/{key}/")),
                        "{name} leads out of the pages of the viewer: {}",
                        crate::viewer::masked(value)
                    );
                }
            }
        }
        let sheets: Vec<String> = self
            .tags("link")
            .iter()
            .map(|attributes| {
                assert_eq!(value(attributes, "rel"), Some("stylesheet"));
                self.resolved(value(attributes, "href").expect("a style sheet with an address"))
            })
            .collect();
        assert_eq!(sheets.len(), 1, "a page has one style sheet");
        assert_eq!(
            sheets[0],
            format!("/{key}/-/assets/viewer.css"),
            "the style sheet of the page is another one"
        );
    }
}

/// The elements that a page may have. None of them runs or loads anything; `link` is looked at beside this.
const KNOWN: [&str; 55] = [
    "html", "head", "meta", "title", "link", "body", "main", "header", "footer", "nav", "section",
    "article", "aside", "h1", "h2", "h3", "h4", "h5", "h6", "p", "div", "span", "a", "ul", "ol",
    "li", "dl", "dt", "dd", "table", "thead", "tbody", "tr", "th", "td", "caption", "pre", "code",
    "mark", "strong", "em", "b", "i", "small", "time", "details", "summary", "form", "input",
    "label", "button", "fieldset", "legend", "br", "bdi",
];

impl Form {
    /// The target that a browser asks for when the form is sent, with these fields changed. A field with an empty list
    /// is not sent; one with several values is sent with each.
    #[track_caller]
    pub fn target(&self, changes: &[(&str, &[&str])]) -> String {
        assert_eq!(
            self.method, "get",
            "a read-only viewer has a form that posts"
        );
        for (name, _) in changes {
            assert!(
                self.fields.iter().any(|field| field.name == *name),
                "the form has no field {name}"
            );
        }
        let mut pairs: Vec<(String, String)> = self
            .fields
            .iter()
            .filter(|field| field.is_sent)
            .filter(|field| !changes.iter().any(|(name, _)| *name == field.name))
            .map(|field| (field.name.clone(), field.value.clone()))
            .collect();
        for (name, values) in changes {
            pairs.extend(
                values
                    .iter()
                    .map(|value| (name.to_string(), value.to_string())),
            );
        }
        let query: Vec<String> = pairs
            .iter()
            .map(|(name, value)| {
                format!(
                    "{}={}",
                    crate::viewer::encoded(name),
                    // A browser writes a space of a form as `+`.
                    crate::viewer::encoded(value).replace("%20", "+")
                )
            })
            .collect();
        let path = self.action.split('?').next().unwrap_or_default();
        format!("{path}?{}", query.join("&"))
    }
}

/// The value of an attribute.
pub fn value<'a>(attributes: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attributes
        .iter()
        .find(|(other, _)| other == name)
        .map(|(_, value)| value.as_str())
}

/// The tag at the start of `text`, and the text after it.
#[track_caller]
fn tag(text: &str) -> (Piece, &str) {
    let shown: String = text.chars().take(80).collect();
    let shown = crate::viewer::masked(&shown);
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == ':';
    let (is_close, mut rest) = match text.strip_prefix("</") {
        Some(rest) => (true, rest),
        None => (false, &text[1..]),
    };
    let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
    assert!(end > 0, "a bare < in the page: {shown}");
    let name = rest[..end].to_ascii_lowercase();
    rest = &rest[end..];
    let mut attributes = Vec::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix("/>").or_else(|| rest.strip_prefix('>')) {
            let piece = match is_close {
                true => Piece::Close(name),
                false => Piece::Open(name, attributes),
            };
            return (piece, after);
        }
        let end = rest.find(|c| !is_name(c)).unwrap_or(rest.len());
        assert!(end > 0, "a tag that does not end: {shown}");
        let attribute = rest[..end].to_ascii_lowercase();
        rest = &rest[end..];
        let value = match rest.strip_prefix('=') {
            None => String::new(),
            Some(after) => {
                let quote = after.chars().next().expect("a value");
                assert!(
                    quote == '"' || quote == '\'',
                    "a value without quotes: {shown}"
                );
                let end = after[1..].find(quote).expect("the end of a value") + 1;
                rest = &after[end + 1..];
                decoded(&after[1..end])
            }
        };
        attributes.push((attribute, value));
    }
}

/// Text with its character references replaced. One that is not known here fails the test.
#[track_caller]
fn decoded(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(';').unwrap_or_else(|| {
            let shown: String = rest.chars().take(40).collect();
            panic!("a bare & in the page: {shown}")
        });
        let name = &rest[1..end];
        let c = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => '\u{a0}',
            "middot" => '\u{b7}',
            "hellip" => '\u{2026}',
            _ => {
                let code = match name.strip_prefix("#x").or(name.strip_prefix("#X")) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => name.strip_prefix('#').and_then(|n| n.parse().ok()),
                };
                code.and_then(char::from_u32)
                    .unwrap_or_else(|| panic!("an unknown character reference: &{name};"))
            }
        };
        out.push(c);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}
