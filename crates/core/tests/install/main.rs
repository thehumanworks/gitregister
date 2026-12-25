//! What `init` writes and `uninstall` removes, as functions of the bytes of a file. The tests that run the shell text
//! are in `crates/cli/tests/install`.

mod agent;
mod agent_properties;
mod antigravity;
mod call;
mod hook_file;
#[path = "../support/mod.rs"]
mod support;
mod text;
mod way;

use register_core::install::Program;

const PATH: &str = "/opt/it's/gitregister";

fn program() -> Program {
    Program::at(PATH).unwrap()
}
