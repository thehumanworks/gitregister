//! What `init` writes and `uninstall` removes, as functions of the bytes of a file. The tests that run the shell text
//! are in `crates/cli/tests/install`.

mod agent;
mod agent_properties;
mod antigravity;
mod call;
mod hook_file;
mod pi;
#[path = "../support/mod.rs"]
mod support;
mod text;
mod way;

use register_core::install::agent::Reason;
use register_core::install::{Program, Removal};

const PATH: &str = "/opt/it's/gitregister";

fn program() -> Program {
    Program::at(PATH).unwrap()
}

fn written(change: Result<impl Into<Removal>, Reason>) -> Vec<u8> {
    match change.map(Into::into) {
        Ok(Removal::Write(new)) => new,
        other => panic!("{other:?}"),
    }
}

fn change(change: Result<impl Into<Removal>, Reason>) -> String {
    String::from_utf8(written(change)).unwrap()
}
