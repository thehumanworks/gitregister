//! `redact --check`: what redaction would replace in a file. It writes nothing and takes no lock.

use register_adapters::Limits as ReaderLimits;
use register_core::capture::{Limits, check};
use register_core::json::Json;
use register_core::redaction::Found;
use register_host::HostError;
use register_render::terminal::Safe;

use crate::config::{self, Config};
use crate::machine::Machine;
use crate::output::{Answer, Status, integer, object};
use crate::words::{digits, things};
use crate::{advice, source};

/// The answer of `gitregister redact --check`.
pub fn run(machine: &mut impl Machine, path: &str, program: &str) -> Answer {
    match search(machine, path, program) {
        Ok((found, config, is_in_repository)) => answer(&found, &config, is_in_repository),
        Err(problem) => Answer::failed(problem),
    }
}

fn search(
    machine: &mut impl Machine,
    path: &str,
    program: &str,
) -> Result<(Vec<Found>, Config, bool), String> {
    let is_in_repository = match machine.discover() {
        Ok(_) => true,
        Err(HostError::NotARepository { .. }) => false,
        // There is one, and it may name secrets that would be passed over in silence.
        Err(error) => return Err(advice::of_host(&error, program)),
    };
    let config = match is_in_repository {
        true => config::read(machine),
        false => config::without_repository(),
    };
    let config = config.map_err(|error| advice::of_config(&error, program))?;
    let bytes = source::read(machine, path, config.max_bytes)?;
    let limits = limits(&config);
    let found = check(&bytes, config.rules.custom(), limits);
    let found = found.map_err(|refusal| advice::of_refusal(&refusal))?;
    Ok((found, config, is_in_repository))
}

/// What a transcript may have.
pub fn limits(config: &Config) -> Limits {
    let reader = ReaderLimits::TRANSCRIPT;
    Limits {
        bytes: config.max_bytes,
        lines: reader.lines,
        line: reader.line,
    }
}

fn answer(found: &[Found], config: &Config, is_in_repository: bool) -> Answer {
    let mut lines: Vec<String> = found
        .iter()
        .map(|one| {
            let bytes = things(one.bytes, "byte");
            format!("line {:<8} {:<20} {bytes}", digits(one.line), one.kind)
        })
        .collect();
    lines.push(match found.len() {
        0 => "Nothing would be redacted.".to_string(),
        number => format!("{} would be redacted.", things(number as u64, "secret")),
    });
    if !is_in_repository {
        lines
            .push("This is not a Git repository, so only the built-in detectors were used.".into());
    }
    lines.extend(advice::of_skipped(&config.skipped_env));
    let findings = found.iter().map(|one| {
        object([
            ("kind", Json::String(one.kind.to_string())),
            ("line", integer(one.line)),
            ("bytes", integer(one.bytes)),
        ])
    });
    let skipped = config.skipped_env.iter().cloned().map(Json::String);
    let json = [
        ("findings", Json::Array(findings.collect())),
        ("isInRepository", Json::Bool(is_in_repository)),
        ("skippedEnv", Json::Array(skipped.collect())),
    ];
    Answer {
        lines: lines.iter().map(|line| Safe::escape(line)).collect(),
        json: json.map(|(name, value)| (name.to_string(), value)).into(),
        problem: None,
        status: match found.is_empty() {
            true => Status::Done,
            false => Status::No,
        },
        ..Answer::done(Vec::new())
    }
}
