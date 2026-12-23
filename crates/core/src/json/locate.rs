//! Where the values of a JSON text stand in it, for a caller that changes a part and leaves every other byte alone.

use super::parse::Reader;
use super::{Json, JsonError, Limits};

/// A value and its place: `start` is the offset of its first byte, `end` that of the first byte after it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub start: usize,
    pub end: usize,
    pub shape: Shape,
}

/// What a located value is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape {
    /// Any value that is not a container.
    Scalar(Json),
    Array(Vec<Located>),
    /// Members in input order; duplicate keys are kept.
    Object(Vec<Member>),
}

/// A member of an object. It ends where its value ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// The offset of the key's opening quote.
    pub start: usize,
    pub key: String,
    pub value: Located,
}

impl Located {
    /// The items of an array.
    pub fn as_array(&self) -> Option<&[Located]> {
        match &self.shape {
            Shape::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The members of an object, in input order.
    pub fn as_object(&self) -> Option<&[Member]> {
        match &self.shape {
            Shape::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The text of a string.
    pub fn as_str(&self) -> Option<&str> {
        match &self.shape {
            Shape::Scalar(value) => value.as_str(),
            _ => None,
        }
    }

    /// The value of the first member named `key`, if this is an object that has one.
    pub fn get(&self, key: &str) -> Option<&Located> {
        let member = self.as_object()?.iter().find(|member| member.key == key)?;
        Some(&member.value)
    }
}

/// A container whose end has not been read yet, with the offset of its opening bracket.
struct Open {
    start: usize,
    content: Content,
}

enum Content {
    Array(Vec<Located>),
    /// The members so far, and the offset and the key of the value that comes next.
    Object(Vec<Member>, usize, String),
}

/// The value that `text` holds, with the place of everything in it. It takes what `parse` takes and refuses the rest
/// with the same error.
pub fn locate(text: &[u8], limits: Limits) -> Result<Located, JsonError> {
    let (mut reader, max_depth) = Reader::new(text, limits)?;
    let mut open: Vec<Open> = Vec::new();
    // As in `Reader::document`: every turn of the outer loop reads at least one byte, and every turn of the inner one
    // closes a container.
    loop {
        reader.skip_whitespace();
        let start = reader.offset();
        if open.len() >= max_depth && !reader.is_at_end() {
            return Err(JsonError::TooDeep(start));
        }
        let shape = if reader.eat('[') {
            reader.skip_whitespace();
            if !reader.eat(']') {
                let content = Content::Array(Vec::new());
                open.push(Open { start, content });
                continue;
            }
            Shape::Array(Vec::new())
        } else if reader.eat('{') {
            reader.skip_whitespace();
            if !reader.eat('}') {
                let (at, key) = key(&mut reader)?;
                let content = Content::Object(Vec::new(), at, key);
                open.push(Open { start, content });
                continue;
            }
            Shape::Object(Vec::new())
        } else {
            Shape::Scalar(reader.scalar()?)
        };
        let end = reader.offset();
        let mut value = Located { start, end, shape };
        loop {
            reader.skip_whitespace();
            let Some(Open { start, content }) = open.pop() else {
                if reader.is_at_end() {
                    return Ok(value);
                }
                return Err(JsonError::TrailingData(reader.offset()));
            };
            let goes_on = reader.eat(',');
            let shape = match content {
                Content::Array(mut items) => {
                    items.push(value);
                    if goes_on {
                        let content = Content::Array(items);
                        open.push(Open { start, content });
                        break;
                    }
                    if !reader.eat(']') {
                        return Err(reader.missing(JsonError::ExpectedCommaOrEnd));
                    }
                    Shape::Array(items)
                }
                Content::Object(mut members, at, name) => {
                    members.push(Member {
                        start: at,
                        key: name,
                        value,
                    });
                    if goes_on {
                        let (at, key) = key(&mut reader)?;
                        let content = Content::Object(members, at, key);
                        open.push(Open { start, content });
                        break;
                    }
                    if !reader.eat('}') {
                        return Err(reader.missing(JsonError::ExpectedCommaOrEnd));
                    }
                    Shape::Object(members)
                }
            };
            let end = reader.offset();
            value = Located { start, end, shape };
        }
    }
}

/// Reads a key and the colon after it, and gives the offset of the key too.
fn key(reader: &mut Reader<'_>) -> Result<(usize, String), JsonError> {
    reader.skip_whitespace();
    let at = reader.offset();
    Ok((at, reader.key()?))
}
