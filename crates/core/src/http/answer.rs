//! The head of an answer.

/// The methods of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Methods {
    /// Those of every path but one.
    Read,
    /// POST alone, for the viewer's lookup or the MCP endpoint.
    Lookup,
}

/// The status of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Accepted,
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    /// With the methods that the path has, which the answer has to say (RFC 9110, section 15.5.6).
    MethodNotAllowed(Methods),
    RequestTimeout,
    ContentTooLarge,
    UnsupportedMediaType,
    HeaderFieldsTooLarge,
    ServiceUnavailable,
}

impl Status {
    /// The number of the status.
    pub fn code(self) -> u16 {
        self.words().0
    }

    fn words(self) -> (u16, &'static str) {
        match self {
            Status::Ok => (200, "OK"),
            Status::Accepted => (202, "Accepted"),
            Status::BadRequest => (400, "Bad Request"),
            Status::Unauthorized => (401, "Unauthorized"),
            Status::Forbidden => (403, "Forbidden"),
            Status::NotFound => (404, "Not Found"),
            Status::MethodNotAllowed(_) => (405, "Method Not Allowed"),
            Status::RequestTimeout => (408, "Request Timeout"),
            Status::ContentTooLarge => (413, "Content Too Large"),
            Status::UnsupportedMediaType => (415, "Unsupported Media Type"),
            Status::HeaderFieldsTooLarge => (431, "Request Header Fields Too Large"),
            Status::ServiceUnavailable => (503, "Service Unavailable"),
        }
    }

    /// The header that this status alone has, if there is one.
    fn header(self) -> &'static str {
        match self {
            // How to ask instead (RFC 9110, section 15.5.2).
            Status::Unauthorized => "WWW-Authenticate: Bearer\r\n",
            Status::MethodNotAllowed(Methods::Read) => "Allow: GET, HEAD\r\n",
            Status::MethodNotAllowed(Methods::Lookup) => "Allow: POST\r\n",
            _ => "",
        }
    }
}

/// What the body of an answer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentType {
    Html,
    Css,
    Json,
    Text,
}

impl ContentType {
    fn as_str(self) -> &'static str {
        match self {
            ContentType::Html => "text/html; charset=utf-8",
            ContentType::Css => "text/css; charset=utf-8",
            ContentType::Json => "application/json",
            ContentType::Text => "text/plain; charset=utf-8",
        }
    }
}

/// The headers that every answer has beside those about its body. The policy lets no script run and nothing load but the style sheet of the viewer.
const FIXED: &str = "Content-Security-Policy: default-src 'none'; style-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'\r\n\
    X-Content-Type-Options: nosniff\r\n\
    Referrer-Policy: no-referrer\r\n\
    Cross-Origin-Resource-Policy: same-origin\r\n\
    Cache-Control: no-store\r\n\
    Connection: close\r\n\
    \r\n";

/// The status line and the headers of an answer, with the empty line after them. `length` is that of the body in bytes.
pub fn response_head(status: Status, content_type: ContentType, length: u64) -> Vec<u8> {
    let (code, reason) = status.words();
    let (content_type, header) = (content_type.as_str(), status.header());
    format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\n{header}{FIXED}"
    )
    .into_bytes()
}

/// The whole answer that refuses with a sentence. One to `HEAD` is the same without the body.
pub fn refusing_answer(status: Status, sentence: &str, has_body: bool) -> Vec<u8> {
    let body = format!("{sentence}\n");
    let length = u64::try_from(body.len()).unwrap_or(u64::MAX);
    let mut answer = response_head(status, ContentType::Text, length);
    if has_body {
        answer.extend(body.into_bytes());
    }
    answer
}
