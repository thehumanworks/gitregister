//! The writer: compact form, with the string escaping of a stored transcript line (FORMATS section 5).

use std::slice::Iter;

use super::Json;

/// What is still to be written of a container.
enum Unwritten<'a> {
    Items(Iter<'a, Json>),
    Members(Iter<'a, (String, Json)>),
}

/// `value` in compact form: no whitespace, members in order, numbers as written.
///
/// Values are made for depths of up to 64, the limit of a transcript line. This function has no limit of its
/// own: it does not recurse, so a deeper value costs memory and not stack.
pub fn write(value: &Json) -> String {
    let mut out = String::new();
    let mut open: Vec<Unwritten> = Vec::new();
    let mut value = value;
    loop {
        // True until something has been written into the innermost container.
        let mut first = false;
        match value {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Number(text) => out.push_str(text),
            Json::String(text) => write_string(text, &mut out),
            Json::Array(items) => {
                out.push('[');
                open.push(Unwritten::Items(items.iter()));
                first = true;
            }
            Json::Object(members) => {
                out.push('{');
                open.push(Unwritten::Members(members.iter()));
                first = true;
            }
        }
        // Close the containers that have nothing left, up to one that has.
        value = loop {
            let (next, end) = match open.last_mut() {
                None => return out,
                Some(Unwritten::Items(items)) => (items.next().map(|item| (None, item)), ']'),
                Some(Unwritten::Members(members)) => {
                    let next = members.next();
                    (next.map(|(key, member)| (Some(key), member)), '}')
                }
            };
            let Some((key, next)) = next else {
                out.push(end);
                open.pop();
                first = false;
                continue;
            };
            if !first {
                out.push(',');
            }
            if let Some(key) = key {
                write_string(key, &mut out);
                out.push(':');
            }
            break next;
        };
    }
}

/// Appends `text` as a JSON string, with its quotes, to `out`.
pub fn write_string(text: &str, out: &mut String) {
    out.push('"');
    // Runs of characters that stand for themselves are copied whole.
    for run in text.split_inclusive(must_escape) {
        let mut chars = run.chars();
        match chars.next_back() {
            Some(last) if must_escape(last) => {
                out.push_str(chars.as_str());
                escape(last, out);
            }
            _ => out.push_str(run),
        }
    }
    out.push('"');
}

fn must_escape(c: char) -> bool {
    c == '"' || c == '\\' || c < ' '
}

/// Appends the escape for a character that needs one: the short one if JSON has it.
fn escape(c: char, out: &mut String) {
    out.push('\\');
    let short = match c {
        '"' | '\\' => c,
        '\u{8}' => 'b',
        '\u{c}' => 'f',
        '\n' => 'n',
        '\r' => 'r',
        '\t' => 't',
        _ => {
            out.push_str("u00");
            let code = u32::from(c);
            out.extend(char::from_digit(code >> 4, 16));
            out.extend(char::from_digit(code & 0x0f, 16));
            return;
        }
    };
    out.push(short);
}
