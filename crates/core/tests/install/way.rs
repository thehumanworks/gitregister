//! Which way applies: every combination of what was found and what was asked for.

use register_core::install::git::Holds::{Nothing, OnlyOurs, Other};
use register_core::install::git::{Asked, Found, Mechanism, Refusal, Way, choose};

// REQ-INST-001
#[test]
fn the_first_way_that_applies_is_taken() {
    use Mechanism::{Configuration, Files};
    const SHARED: Result<Way, Refusal> = Err(Refusal::SharedDirectory);
    const NOT_RUN: Result<Way, Refusal> = Err(Refusal::ConfigurationNotRun);
    const OWN: Result<Way, Refusal> = Ok(Way::OwnFiles);
    const KEYS: Result<Way, Refusal> = Ok(Way::Configuration);
    const LINES: Result<Way, Refusal> = Ok(Way::Lines);

    let free = [
        [Nothing; 4],
        [OnlyOurs; 4],
        [Nothing, OnlyOurs, Nothing, OnlyOurs],
    ];
    let taken = [
        [Other; 4],
        [Other, Nothing, Nothing, Nothing],
        [OnlyOurs, OnlyOurs, OnlyOurs, Other],
    ];
    // Is `core.hooksPath` set, are the hooks free, does Git run configured hooks; then the answers without `--hooks`,
    // with `--hooks files` and with `--hooks config`, and the first two again with `--shared-hooks`.
    let table = [
        (false, true, false, [OWN, OWN, NOT_RUN, OWN, OWN]),
        (false, true, true, [OWN, OWN, KEYS, OWN, OWN]),
        (false, false, false, [LINES, LINES, NOT_RUN, LINES, LINES]),
        (false, false, true, [KEYS, LINES, KEYS, KEYS, LINES]),
        (true, true, false, [SHARED, SHARED, NOT_RUN, LINES, LINES]),
        (true, true, true, [KEYS, SHARED, KEYS, KEYS, LINES]),
        (true, false, false, [SHARED, SHARED, NOT_RUN, LINES, LINES]),
        (true, false, true, [KEYS, SHARED, KEYS, KEYS, LINES]),
    ];
    for (hooks_path_is_set, is_free, git_runs_configured_hooks, expected) in table {
        for hooks in if is_free { free } else { taken } {
            let found = Found {
                hooks_path_is_set,
                hooks,
                git_runs_configured_hooks,
            };
            let ask = |mechanism, shared_hooks| {
                let asked = Asked {
                    mechanism,
                    shared_hooks,
                };
                choose(&found, &asked)
            };
            let answers = [
                ask(None, false),
                ask(Some(Files), false),
                ask(Some(Configuration), false),
                ask(None, true),
                ask(Some(Files), true),
            ];
            assert_eq!(answers, expected, "{found:?}");
            assert_eq!(ask(Some(Configuration), true), expected[2]);
        }
    }
}

#[test]
fn a_refusal_names_the_option_that_helps() {
    let shared = Refusal::SharedDirectory.to_string();
    assert!(shared.contains("--shared-hooks"));
    let not_run = Refusal::ConfigurationNotRun.to_string();
    assert!(not_run.contains("--hooks files"));
}
