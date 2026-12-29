//! Run the user guide as one example, from a fresh clone through sharing and removal.
//! The excerpts name the same commands that a reader types. No line goes to a shell.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use e2e::reading::on_each_git;
use e2e::{Format, Repo, Started, text};

const PAGES: [&str; 9] = [
    "getting-started.md",
    "what-is-recorded.md",
    "reading-history.md",
    "sharing.md",
    "deleting.md",
    "agents.md",
    "compatibility.md",
    "troubleshooting.md",
    "reference.md",
];

/// Names come from the executable under test, including commands meant only for hooks.
fn commands(repo: &Repo) -> BTreeSet<String> {
    repo.git_register(&["help", "--all"])
        .ok()
        .out()
        .lines()
        .filter_map(|line| line.strip_prefix("  ")?.split_whitespace().next())
        .filter(|name| name.starts_with(|ch: char| ch.is_ascii_lowercase()))
        .map(String::from)
        .collect()
}

/// Only the simple output filters used in the guide. In particular a jq argument is only a field path.
fn filter(repo: &Repo, words: &str, output: &str) -> String {
    let parts: Vec<_> = words.split_whitespace().collect();
    let (program, args) = match parts.as_slice() {
        ["head", "-n", "1"] => ("head", vec!["-n", "1"]),
        ["cut", separator @ ("-d:" | "-d,"), "-f1"] => ("cut", vec![*separator, "-f1"]),
        ["jq", "-r", field] => {
            let field = field
                .strip_prefix('\'')
                .and_then(|s| s.strip_suffix('\''))
                .unwrap();
            assert!(
                field.starts_with('.')
                    && field
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ".[]".contains(ch)),
                "{words}"
            );
            ("jq", vec!["-r", field])
        }
        _ => panic!("unknown output filter {words}"),
    };
    let mut command = repo.env.command(program, &repo.dir);
    command.args(args);
    Started::new(command, output.as_bytes()).wait().ok().out()
}

fn console(repo: &Repo, page: &str, block: &str, seen: &mut BTreeSet<String>) {
    let mut lines = block.lines().peekable();
    assert!(lines.peek().is_some(), "{page}: empty example");
    while let Some(line) = lines.next() {
        let call = line
            .strip_prefix("$ git register ")
            .unwrap_or_else(|| panic!("{page}: {line}"));
        let mut pipeline = call.split(" | ");
        let args: Vec<_> = pipeline.next().unwrap().split_whitespace().collect();
        let name = args.first().unwrap();
        let result = repo.git_register(&args);
        let mut out = result.ok().out();
        for words in pipeline {
            out = filter(repo, words, &out);
        }
        let mut expected = String::new();
        while let Some(next) = lines.next_if(|next| !next.starts_with("$ ")) {
            expected.push_str(next);
            expected.push('\n');
        }
        if expected.contains("<id>") {
            expected = expected.replace("<id>", &repo.head());
        }
        if expected.contains("<path>") {
            expected = expected.replace("<path>", text(&repo.dir));
        }
        if expected.contains("<git-result>") {
            let version = repo.git(&["version"]);
            let mut parts = version.strip_prefix("git version ").unwrap().split('.');
            let major = parts.next().unwrap().parse::<u32>().unwrap();
            let minor = parts.next().unwrap().parse::<u32>().unwrap();
            assert!((major, minor) >= (2, 34), "unsupported {version}");
            let git_result = if (major, minor) < (2, 45) {
                "warn"
            } else {
                "ok"
            };
            expected = expected.replace("<git-result>", git_result);
        }
        assert_eq!(out, expected, "{page}: {line}\n{}", result.describe());
        seen.insert((*name).to_string());
    }
}

/// The JSON Lines blocks are the very files passed to import, including those for programs without an adapter.
fn page(repo: &Repo, name: &str, markdown: &str, seen: &mut BTreeSet<String>) -> usize {
    let mut lines = markdown.lines();
    let mut skipped = 0;
    while let Some(line) = lines.next() {
        let Some(language) = line.strip_prefix("```") else {
            continue;
        };
        let mut body = String::new();
        loop {
            let line = lines.next().unwrap_or_else(|| panic!("{name}: open fence"));
            if line == "```" {
                break;
            }
            body.push_str(line);
            body.push('\n');
        }
        match language {
            "console" => console(repo, name, &body, seen),
            "console,norun" => skipped += 1,
            "jsonl" => {
                let header = e2e::Json::parse(body.lines().next().unwrap()).unwrap();
                let filename = match header.at("provider").text() {
                    "my-agent" => "demo.jsonl",
                    "cursor" => "cursor.jsonl",
                    "opencode" => "opencode.jsonl",
                    other => panic!("{name}: unexpected example provider {other}"),
                };
                repo.write(filename, &body);
            }
            _ => assert!(
                !body.contains("$ git register "),
                "{name}: untested command"
            ),
        }
    }
    skipped
}

// REQ-SYNC-009, REQ-PRIV-002, REQ-PRIV-003, REQ-CAPTURE-004, REQ-INST-005
#[test]
fn user_guide_runs_every_command_under_git() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/user");
    let mut pages = BTreeMap::new();
    for entry in fs::read_dir(&root).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "md") {
            let name = path.file_name().unwrap().to_str().unwrap().to_string();
            pages.insert(name, fs::read_to_string(path).unwrap());
        }
    }
    for name in PAGES {
        assert!(pages.contains_key(name), "missing {name}");
    }
    on_each_git(|sandbox| {
        symlink(e2e::binary(), sandbox.env.bin().join("git-register")).unwrap();
        let remote = sandbox.bare("remote.git", Format::Sha1);
        let repo = sandbox.repo("code");
        repo.git(&["remote", "add", "origin", text(&remote.dir)]);
        repo.git(&["push", "-q", "origin", "main"]);
        let all = commands(&repo);
        assert!(all.contains("check") && all.contains("hook"));
        let mut seen = BTreeSet::new();
        let mut skipped = 0;
        let extra = pages
            .keys()
            .map(String::as_str)
            .filter(|name| !PAGES.contains(name));
        for name in PAGES.into_iter().chain(extra) {
            skipped += page(&repo, name, &pages[name], &mut seen);
        }
        assert!(skipped <= 10, "{skipped} untested blocks");
        assert_eq!(all, seen);
    });
}
