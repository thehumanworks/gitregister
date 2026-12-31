//! The key of a run, which tells the one who started the viewer from everybody else on the machine (ARCHITECTURE section
//! 5.12, DECISIONS D62 and D64).

use std::hint::black_box;

use register_core::http::{Refusal, Request, Route, route};

/// The secret of one run. It has no `Debug` and no `Display`, so that it is in no message by accident.
pub struct Key {
    /// 32 hexadecimal digits.
    digits: String,
}

impl Key {
    /// The key that these bytes write. They have to be from the random source of the system.
    pub fn new(bytes: [u8; 16]) -> Key {
        Key {
            digits: bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
        }
    }

    /// The address of the first page, when the viewer listens on `port`. Whoever has it can read everything.
    pub fn address(&self, port: u16) -> String {
        format!("http://127.0.0.1:{port}/{}/", self.digits)
    }

    /// The MCP endpoint and its separate bearer header, for the launcher alone.
    pub fn mcp_address(&self, port: u16) -> String {
        format!(
            "http://127.0.0.1:{port}/mcp Authorization: Bearer {}",
            self.digits
        )
    }

    /// Whether this is the key, in a time that says neither where the two differ nor how long the given one is: it looks at
    /// each digit of the own key and at nothing more.
    pub(super) fn is(&self, given: &str) -> bool {
        let (own, given) = (self.digits.as_bytes(), given.as_bytes());
        let of_length = own.len() ^ given.len();
        // The compiler is kept from ending the loop at the first difference.
        let difference = own.iter().enumerate().fold(of_length, |found, (at, own)| {
            let given = given.get(at).copied().unwrap_or_default();
            black_box(found | usize::from(own ^ given))
        });
        difference == 0
    }
}

/// What a request gets from the viewer that listens on `port`: its route, or why it gets nothing.
pub fn admitted(request: &Request<'_>, port: u16, key: &Key) -> Result<Route, Refusal> {
    route(request, port, |given| key.is(given))
}
