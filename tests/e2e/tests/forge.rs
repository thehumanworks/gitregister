//! `forge sync`: REQ-FORGE-005 and REQ-LINEAGE-004 (ARCHITECTURE §5.11, FORMATS §8, DECISIONS D53, D67, D68). Stand-ins answer for the
//! forges, and no token here is one.

use e2e::fake::letters;
use e2e::forge::{Forge, Product, Request};
use e2e::transport::with_each_git;
use e2e::{Agent, Format, Json, Repo, Run, Sandbox, link_record, next_second, text, void_record};

const RUN_1: &str = "my-agent:run_1";
const RUN_2: &str = "my-agent:run_2";
const CODEX: &str = "codex:s-3";
/// What a forge says of the project, as far as it is read.
const PROJECT: &str = r#"{"id":4711,"name":"project"}"#;
const EVIDENCE: &str = r#""kind":"agent","evidence":["tool-commit"]"#;
const AT: u64 = 1_766_440_000;

/// How a forge is reached: with its own program, or with `curl` and the token of this variable.
type Way = (Product, Option<&'static str>);

const WAYS: [Way; 5] = [
    (Product::GitHub, None),
    (Product::GitHub, Some("GITHUB_TOKEN")),
    (Product::GitHub, Some("GH_TOKEN")),
    (Product::GitLab, None),
    (Product::GitLab, Some("GITLAB_TOKEN")),
];

fn token() -> String {
    letters(59, 40)
}

fn short(id: &str) -> &str {
    &id[..12]
}

/// The way in which one test asks a forge.
struct Asking {
    forge: Forge,
    variable: Option<&'static str>,
    /// More of the environment, such as that of a pipeline.
    more: Vec<(&'static str, String)>,
}

impl Asking {
    fn new(sandbox: &Sandbox, (product, variable): Way) -> Asking {
        let program = match variable {
            Some(_) => "curl",
            None => product.program(),
        };
        let forge = Forge::new(sandbox, product, "forge", &[program]);
        let more = Vec::new();
        Asking {
            forge,
            variable,
            more,
        }
    }

    fn run(&self, repo: &Repo, args: &[&str]) -> Run {
        let (path, token) = (self.forge.path(), token());
        let mut variables = vec![("PATH", text(&path))];
        variables.extend(self.variable.map(|name| (name, token.as_str())));
        let more = self.more.iter();
        variables.extend(more.map(|(name, value)| (*name, value.as_str())));
        let before = repo.picture();
        let run = repo.env.register_with(&repo.dir, args, &variables);
        before.assert_same(&repo.picture());
        run.is_safe_for_a_terminal().hides("TITLE-OF-THE-FORGE");
        self.holds_no_token(repo, &run);
        run
    }

    /// No argument has the token, `curl` gets it once with each question, and nothing of gitregister has it.
    fn holds_no_token(&self, repo: &Repo, run: &Run) {
        let token = token();
        assert!(!self.forge.calls().contains(&token), "an argument has it");
        if self.variable.is_some() {
            for input in self.forge.inputs() {
                assert_eq!(input.matches(&token).count(), 1, "{input}");
                assert!(!input.contains("location"), "{input}");
            }
        }
        run.hides(&token);
        if repo.store().exists() {
            assert_eq!(repo.store().find(&token), [""; 0]);
        }
    }
}

/// `<evidence> <session> <origin>[: <reason>]` for each item of a list.
fn items(commit: &Json, list: &str) -> Vec<String> {
    let items = commit.at(list).items().iter().map(|item| {
        let session = item.get("session").map_or("-", |one| one.at("key").text());
        let (evidence, origin) = (item.at("evidence").text(), item.at("origin").text());
        let reason = item.get("reason").map(|reason| reason.text());
        let reason = reason.map_or(String::new(), |reason| format!(": {reason}"));
        format!("{evidence} {session} {}{reason}", short(origin))
    });
    items.collect()
}

/// What the document says of a commit: the request, what is written, what is left out, and the notes.
type Line = (Option<u64>, Vec<String>, Vec<String>, Vec<String>);

fn line(json: &Json, commit: &str) -> Line {
    let mut commits = json.at("commits").items().iter();
    let one = commits.find(|one| one.at("id").text() == commit);
    let one = one.unwrap_or_else(|| panic!("{commit} is not in {}", json.canonical()));
    let notes = one.at("notes").strings();
    let notes = notes.iter().map(|note| note.to_string());
    (
        one.get("request").map(Json::number),
        items(one, "written"),
        items(one, "leftOut"),
        notes.collect(),
    )
}

/// A repository whose `main` has a commit of every kind, and a forge that knows how each came to be.
struct History {
    repo: Repo,
    before: String,
    /// Two commits became one.
    squash: String,
    squashed: [String; 2],
    /// Two commits and the merge of them.
    merge: String,
    merged: [String; 2],
    /// Three commits and their copies.
    originals: Vec<String>,
    copies: Vec<String>,
    /// A squash whose request has more commits than the forge lists. The one that it lists is not in this clone.
    cut: String,
    listed: String,
    /// A squash whose request has no list any more.
    gone: String,
    /// A merge from which a person withdrew the session.
    withdrawn: String,
    refused: String,
    /// A commit without a request.
    alone: String,
}

fn ids(repo: &Repo, range: &str) -> Vec<String> {
    let listed = repo.git(&["rev-list", "--reverse", "--first-parent", range]);
    listed.lines().map(str::to_string).collect()
}

impl History {
    fn new(sandbox: &Sandbox, product: Product, format: Format) -> History {
        let repo = sandbox.repo_with("code", format);
        let url = format!(
            "https://someone:hunter2@{}/group/project.git",
            product.host()
        );
        repo.git(&["remote", "add", "origin", &url]);
        let before = repo.head();
        // Makes one commit for each name on a branch, and goes back to `main`.
        let branch = |name: &str, files: &[&str]| -> Vec<String> {
            repo.git(&["checkout", "-q", "-b", name]);
            for file in files {
                repo.write(&format!("{file}.txt"), &format!("{file}\n"));
                repo.commit(&format!("Add {file}"));
            }
            let made = ids(&repo, &format!("main..{name}"));
            repo.git(&["checkout", "-q", "main"]);
            made
        };
        let squash = |name: &str| {
            repo.git(&["merge", "-q", "--squash", name]);
            repo.commit(&format!("Squash of {name}"))
        };
        let merge = |name: &str| {
            repo.git(&["merge", "-q", "--no-ff", "--no-edit", name]);
            repo.head()
        };
        let of_a = branch("a", &["a1", "a2"]);
        let squash_of_a = squash("a");
        let of_b = branch("b", &["b1", "b2"]);
        let merge_of_b = merge("b");
        let originals = branch("c", &["c1", "c2", "c3"]);
        repo.write("between.txt", "between\n");
        let alone = repo.commit("Between");
        repo.git(&["checkout", "-q", "-b", "c-copy", "c"]);
        repo.git(&["rebase", "-q", "main"]);
        repo.git(&["checkout", "-q", "main"]);
        repo.git(&["merge", "-q", "--ff-only", "c-copy"]);
        let copies = ids(&repo, &format!("{alone}..main"));
        branch("d", &["d1", "d2"]);
        let cut = squash("d");
        branch("e", &["e1", "e2"]);
        let gone = squash("e");
        let of_f = branch("f", &["f1"]);
        let withdrawn = merge("f");
        assert_eq!((originals.len(), copies.len()), (3, 3));
        let listed = "5".repeat(before.len());
        History {
            repo,
            before,
            squash: squash_of_a,
            squashed: of_a.try_into().unwrap(),
            merge: merge_of_b,
            merged: of_b.try_into().unwrap(),
            originals,
            copies,
            cut,
            listed,
            gone,
            withdrawn,
            refused: of_f[0].clone(),
            alone,
        }
    }

    /// What the hooks recorded on the branches, and what a person withdrew.
    fn record(&self) {
        self.repo.register(&["init"]).ok();
        let links = [
            (&self.squashed[0], RUN_1),
            (&self.squashed[0], CODEX),
            (&self.squashed[1], RUN_1),
            (&self.merged[0], RUN_2),
            (&self.originals[0], RUN_1),
            (&self.originals[2], CODEX),
            (&self.listed, RUN_2),
            (&self.refused, RUN_1),
        ];
        let mut records = Vec::from_iter(
            links
                .iter()
                .map(|(commit, session)| link_record(commit, session, AT, EVIDENCE)),
        );
        records.push(void_record(&self.withdrawn, RUN_1, AT));
        self.repo.store().add_records(&records);
    }

    /// Tells the forge how the commits came to be.
    fn tell(&self, forge: &Forge) {
        let request = |number, made: &str, is_squash, head: &str, commits| Request {
            number,
            is_merged: true,
            made: made.to_string(),
            is_squash,
            head: head.to_string(),
            commits,
        };
        let nothing: [&Request; 0] = [];
        forge.requests_of(&self.before, &nothing);
        forge.requests_of(&self.alone, &nothing);

        let [a1, a2] = &self.squashed;
        let of_a = request(11, &self.squash, true, a2, 2);
        forge.requests_of(&self.squash, &[&of_a]);
        forge.commits_of(&of_a, &[a1, a2]);

        let [b1, b2] = &self.merged;
        let of_b = request(12, &self.merge, false, b2, 2);
        // One that was never merged has the commit too.
        let open = Request {
            number: 3,
            is_merged: false,
            ..of_b.clone()
        };
        forge.requests_of(&self.merge, &[&of_b, &open]);
        forge.requests_of(b2, &[&open, &of_b]);
        forge.commits_of(&of_b, &[b1, b2]);

        let of_c = request(13, &self.copies[2], false, &self.originals[2], 3);
        for copy in &self.copies {
            forge.requests_of(copy, &[&of_c]);
        }
        let originals = Vec::from_iter(self.originals.iter().map(String::as_str));
        forge.commits_of(&of_c, &originals);

        let head = "6".repeat(self.cut.len());
        let of_d = request(14, &self.cut, true, &head, 300);
        forge.requests_of(&self.cut, &[&of_d]);
        forge.commits_of(&of_d, &[&self.listed]);

        let of_e = request(15, &self.gone, true, &head, 2);
        forge.requests_of(&self.gone, &[&of_e]);

        let of_f = request(16, &self.withdrawn, false, &self.refused, 1);
        forge.requests_of(&self.withdrawn, &[&of_f]);
        forge.commits_of(&of_f, &[&self.refused]);
    }

    fn range(&self) -> String {
        format!("{}..main", self.before)
    }

    /// What the document has to say of every commit that was asked about.
    fn check(&self, json: &Json, product: Product) {
        let forge = match product {
            Product::GitHub => "github",
            Product::GitLab => "gitlab",
        };
        assert_eq!(json.at("forge").text(), forge);
        assert_eq!(json.at("project").text(), "group/project");
        assert_eq!(json.at("queueNotRead").canonical(), "false");
        let by = |number: u64| format!("forge:{forge}:{number}");
        let words = |text: String| vec![text];
        let none = Vec::new;
        let [a1, a2] = &self.squashed;
        let expected = [
            (
                &self.squash,
                Some(11),
                vec![
                    format!("{} {CODEX} {}", by(11), short(a1)),
                    format!("{} {RUN_1} {}", by(11), short(a1)),
                    format!("{} {RUN_1} {}", by(11), short(a2)),
                ],
                none(),
                none(),
            ),
            (
                &self.merge,
                Some(12),
                words(format!("{} {RUN_2} {}", by(12), short(&self.merged[0]))),
                words(format!(
                    "{} - {}: no link for the origin",
                    by(12),
                    short(&self.merged[1])
                )),
                none(),
            ),
            // One of the commits of a merged request, which no request made.
            (&self.merged[1], None, none(), none(), none()),
            (&self.copies[0], None, none(), none(), none()),
            (&self.copies[1], None, none(), none(), none()),
            (
                &self.copies[2],
                Some(13),
                words(format!("{} {CODEX} {}", by(13), short(&self.originals[2]))),
                none(),
                words("merged by rebase".to_string()),
            ),
            (
                &self.cut,
                Some(14),
                words(format!("{} {RUN_2} {}", by(14), short(&self.listed))),
                none(),
                words("commit list was cut".to_string()),
            ),
            (
                &self.gone,
                Some(15),
                none(),
                none(),
                words("commit list is gone".to_string()),
            ),
            (
                &self.withdrawn,
                Some(16),
                none(),
                words(format!(
                    "{} {RUN_1} {}: withdrawn",
                    by(16),
                    short(&self.refused)
                )),
                none(),
            ),
            (&self.alone, None, none(), none(), none()),
        ];
        for (commit, request, written, left_out, notes) in &expected {
            let expected = (*request, written.clone(), left_out.clone(), notes.clone());
            assert_eq!(line(json, commit), expected);
        }
        assert_eq!(json.at("commits").items().len(), expected.len());
        // The two first copies of the rebase and the last commit of the merged branch; two commits have links of their own.
        assert_eq!(counts(json), [0, 2, 3]);
        assert_eq!(json.at("rangeIsCut").canonical(), "false");
        assert_eq!(json.at("mayBeIncomplete").canonical(), "false");
    }
}

/// How many commits the forge does not have, had a link already, and are left to `resolve`.
fn counts(json: &Json) -> [u64; 3] {
    ["notOnForge", "alreadyLinked", "leftToResolve"].map(|name| json.at(name).number())
}

fn count(repo: &Repo) -> u64 {
    let head = repo.store().ledger_head().expect("there is a ledger");
    let count = repo.store().git(&["rev-list", "--count", &head]);
    count.parse().unwrap()
}

/// A dry run, a run and a second run on a history of every kind of request.
fn follow(sandbox: &Sandbox, way: Way, format: Format) {
    let history = History::new(sandbox, way.0, format);
    history.record();
    let asking = Asking::new(sandbox, way);
    history.tell(&asking.forge);
    let (repo, range) = (&history.repo, history.range());
    let before = count(repo);
    let picture = repo.store().whole_picture();

    let dry = asking.run(repo, &["forge", "sync", "--dry-run", "--json", &range]);
    let json = dry.ok().json();
    assert_eq!(json.at("isDryRun").canonical(), "true");
    history.check(&json, way.0);
    picture.assert_same(&repo.store().whole_picture());
    let questions = asking.forge.take_questions();
    if way.0 == Product::GitLab {
        // A list that does not end is asked for up to its hundredth page.
        let list = format!("{}/commits?", way.0.request(14));
        let pages = questions.iter().filter(|one| one.starts_with(&list));
        assert_eq!(pages.count(), 100);
    }
    assert!(questions.contains(&way.0.requests_of(&history.squash)));

    let run = asking.run(repo, &["forge", "sync", "--json", &range]);
    let json = run.ok().json();
    assert_eq!(json.at("isDryRun").canonical(), "false");
    history.check(&json, way.0);
    assert_eq!(asking.forge.take_questions(), questions);
    assert_eq!(count(repo), before + 1, "one commit for the run");
    repo.register(&["verify"]).ok();
    repo.store().assert_sound();
    let shown = repo.register(&["show", "--json", &history.squash]);
    let shown = shown.ok().json();
    let sessions = shown.at("commits.0.sessions").items().iter();
    let keys = Vec::from_iter(sessions.map(|one| one.at("key").text()));
    assert_eq!(keys, [CODEX, RUN_1]);

    // What has a link now is not asked about again.
    let json = asking.run(repo, &["forge", "sync", "--json", &range]);
    let json = json.ok().json();
    let asked = json.at("commits").items().iter();
    let asked = Vec::from_iter(asked.map(|one| one.at("id").text()));
    assert_eq!(asked.len(), 6);
    assert!(!asked.contains(&history.squash.as_str()));
    let second = asking.forge.take_questions();
    assert!(!second.contains(&way.0.requests_of(&history.squash)));
    assert_eq!(count(repo), before + 1, "a repeat writes nothing");
}

// REQ-LINEAGE-004, REQ-FORGE-005, REQ-NFR-006, REQ-PRIV-001, DECISIONS D53: through the program of each forge, and through
// `curl` with each token, a squash and a merge get the sessions of their commits, a rebase those of the last one, and the rest
// is named and not guessed.
#[test]
fn the_commits_of_merged_requests_get_their_sessions_from_github() {
    for way in WAYS.into_iter().filter(|way| way.0 == Product::GitHub) {
        eprintln!("-- {way:?}");
        follow(&Sandbox::new(), way, Format::Sha1);
    }
}

// The same.
// REQ-LINEAGE-004, REQ-FORGE-005, REQ-NFR-006, REQ-PRIV-001
#[test]
fn the_commits_of_merged_requests_get_their_sessions_from_gitlab() {
    for way in WAYS.into_iter().filter(|way| way.0 == Product::GitLab) {
        eprintln!("-- {way:?}");
        follow(&Sandbox::new(), way, Format::Sha1);
    }
}

// REQ-STORE-007, REQ-LINEAGE-004: the oldest Git, and object names of the other length.
#[test]
fn the_same_with_each_git_and_sha_256() {
    with_each_git(|git| {
        follow(&Sandbox::plain(git), WAYS[3], Format::Sha256);
    });
}

/// A repository with a squash commit of request 7 at the head of `main`, whose two commits have a session each.
struct Squashed {
    sandbox: Sandbox,
    request: Request,
    repo: Repo,
    asking: Asking,
    squash: String,
    branch: [String; 2],
}

impl Squashed {
    fn new(way: Way) -> Squashed {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("code");
        let url = format!("git@{}:group/project.git", way.0.host());
        repo.git(&["remote", "add", "origin", &url]);
        repo.write("a.txt", "a\n");
        let squash = repo.commit("Both");
        let branch = ["1", "2"].map(|digit| digit.repeat(40));
        repo.register(&["init"]).ok();
        repo.store().add_records(&[
            link_record(&branch[0], RUN_1, AT, EVIDENCE),
            link_record(&branch[1], CODEX, AT, EVIDENCE),
        ]);
        let asking = Asking::new(&sandbox, way);
        let request = Request {
            number: 7,
            is_merged: true,
            made: squash.clone(),
            is_squash: true,
            head: branch[1].clone(),
            commits: 2,
        };
        asking.forge.requests_of(&squash, &[&request]);
        let parent = repo.git(&["rev-parse", "HEAD~1"]);
        asking.forge.requests_of(&parent, &[]);
        asking.forge.commits_of(&request, &[&branch[0], &branch[1]]);
        Squashed {
            sandbox,
            request,
            repo,
            asking,
            squash,
            branch,
        }
    }

    /// Checks that every question went to this host, and that there was one.
    #[track_caller]
    fn is_asked_at(&self, host: &str) {
        let (asked, start) = match self.asking.variable {
            Some(_) => {
                let inputs = self.asking.forge.inputs().concat();
                let urls = inputs.lines().filter(|line| line.starts_with("url = "));
                let urls = urls.map(str::to_string).collect::<Vec<_>>();
                (urls, format!("url = \"https://{host}/"))
            }
            None => {
                let calls = self.asking.forge.calls();
                let hosts = calls
                    .lines()
                    .filter_map(|call| call.split_once("--hostname"));
                let hosts = hosts.map(|(_, host)| host.to_string()).collect();
                (hosts, format!("\t{host}\t"))
            }
        };
        assert!(!asked.is_empty());
        assert!(asked.iter().all(|one| one.starts_with(&start)), "{asked:?}");
    }

    /// Runs `forge sync` with more arguments, which has to stop with status 2 and leave the store as it is.
    #[track_caller]
    fn refused(&self, args: &[&str], says: &[&str]) -> Run {
        let before = self.repo.store().whole_picture();
        let args = [&["forge", "sync"], args].concat();
        let run = self.asking.run(&self.repo, &args);
        run.refused(2);
        for words in says {
            run.says(words);
        }
        before.assert_same(&self.repo.store().whole_picture());
        // The document has the same sentence.
        let json = self
            .asking
            .run(&self.repo, &[&args[..], &["--json"]].concat());
        assert_eq!(json.status, Some(2));
        let json = json.json();
        assert_eq!(json.keys(), ["error"]);
        assert!(run.err().contains(json.at("error").text()));
        before.assert_same(&self.repo.store().whole_picture());
        run
    }
}

// REQ-LINEAGE-004, REQ-INST-005: what a person reads.
#[test]
fn the_text_says_what_was_recorded() {
    let one = Squashed::new(WAYS[0]);
    let (id, squash) = (short(&one.squash), &one.squash);
    let [first, second] = one.branch.each_ref().map(|id| short(id));
    let expected = |new: &str, end: &str| {
        format!(
            "{id}  Both\n  pull request 7 of GitHub github.com/group/project\n  {RUN_1}  from {first}: {new}\n  {CODEX}  from {second}: {new}\n\nGitHub was asked about 2 commits: a merged request made 1.\n{end}"
        )
    };
    let run = one
        .asking
        .run(&one.repo, &["forge", "sync", "HEAD~2..", "--dry-run"]);
    let end = "None of these links was recorded. The same command without --dry-run records what is new.\n";
    assert_eq!(run.ok().out(), expected("not recorded yet", end));
    let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD~2.."]);
    assert_eq!(run.ok().out(), expected("recorded", ""));
    let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD~2.."]);
    assert_eq!(
        run.ok().out(),
        "GitHub was asked about 1 commit: a merged request made 0.\n1 commit has a link already and stays as it is.\n"
    );
    // One commit is a range too.
    let run = one.asking.run(&one.repo, &["forge", "sync", squash]);
    run.ok().says("asked about 0 commits");
}

// REQ-FORGE-005, REQ-NFR-006: which forge it is, and what to do when that is not known.
#[test]
fn a_host_that_is_not_known_is_not_asked() {
    let one = Squashed::new(WAYS[1]);
    let config = |args: &[&str]| one.repo.git(&[&["config"], args].concat());
    let url = "https://someone:hunter2@code.example.com/group/project.git";
    config(&["remote.origin.url", url]);
    let run = one.refused(&["HEAD"], &["code.example.com", "register.forge"]);
    run.hides("hunter2");
    config(&["register.forge", "none"]);
    one.refused(
        &["HEAD"],
        &["register.forge is 'none', so no forge is asked"],
    );
    config(&["register.forge", "forgejo"]);
    one.refused(&["HEAD"], &["register.forge is none of github"]);
    config(&["--unset", "register.forge"]);
    config(&["remote.origin.url", "/srv/git/project.git"]);
    one.refused(&["HEAD"], &["'origin' is on no forge"]);
    config(&["remote.origin.url", "https://github.com/project.git"]);
    one.refused(&["HEAD"], &["names no project"]);
    one.repo.git(&["remote", "remove", "origin"]);
    one.refused(&["HEAD"], &["no remote"]);
    one.refused(&["--remote", url, "HEAD"], &["there is no remote"])
        .hides("hunter2");
    assert_eq!(one.asking.forge.calls(), "", "somebody was asked");

    // Of several remotes one is named, and the setting says what its host is. Git rewrites the address first.
    one.repo
        .git(&["remote", "add", "work", "short:group/project"]);
    one.repo.git(&["remote", "add", "else", "/srv/git/x.git"]);
    one.refused(&["HEAD"], &["--remote <name>"]);
    config(&["url.git@github.com:.insteadOf", "short:"]);
    let args = ["forge", "sync", "--remote", "work", "HEAD"];
    let run = one.asking.run(&one.repo, &args);
    run.ok()
        .says("pull request 7 of GitHub github.com/group/project");
}

// REQ-FORGE-005: a host of one's own, through the setting.
#[test]
fn a_forge_of_ones_own_is_asked_at_its_host() {
    let one = Squashed::new(WAYS[3]);
    let url = "https://code.example.com:8443/group/project.git";
    one.repo.git(&["remote", "set-url", "origin", url]);
    one.repo.git(&["config", "register.forge", "gitlab"]);
    let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
    run.ok()
        .says("merge request 7 of GitLab code.example.com:8443/group/project");
    let host = "glab\tapi\t--hostname\tcode.example.com:8443\t";
    let calls = one.asking.forge.calls();
    assert!(calls.lines().all(|call| call.starts_with(host)), "{calls}");
}

// REQ-FORGE-005: neither a program nor a token.
#[test]
fn it_says_what_to_provide() {
    for (product, program, variable) in [
        (Product::GitHub, "'gh'", "GH_TOKEN"),
        (Product::GitLab, "'glab'", "GITLAB_TOKEN"),
    ] {
        let mut one = Squashed::new((product, None));
        // `curl` alone is no way.
        one.asking.forge = Forge::new(&one.sandbox, product, "nobody", &["curl"]);
        one.refused(&["HEAD"], &[program, variable, "auth login"]);
        assert_eq!(one.asking.forge.calls(), "");
        one.asking.forge = Forge::new(&one.sandbox, product, "nothing", &[]);
        one.asking.variable = Some(variable);
        one.refused(&["HEAD"], &["Install 'curl'"]);
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: a name proves nothing. Whoever is behind it gets no request, neither from the
// forge's own program nor from `curl`, whatever tokens there are and whatever server a pipeline has.
#[test]
fn a_host_that_is_only_called_like_a_forge_is_not_asked() {
    let urls = [
        (
            "https://github.evil.example/group/project.git",
            "github.evil.example",
        ),
        (
            "git@gitlab.evil.example:group/project.git",
            "gitlab.evil.example",
        ),
        (
            "https://github.com.evil.example/group/project.git",
            "github.com.evil.example",
        ),
        (
            "https://github.com@gitlab.evil.example/group/project.git",
            "gitlab.evil.example",
        ),
        // Names that an ssh configuration gives, and another port, are other hosts as well.
        ("git@github:group/project.git", "github"),
        ("git@github.com-work:group/project.git", "github.com-work"),
        (
            "https://github.com:8443/group/project.git",
            "github.com:8443",
        ),
        (
            "https://gitlab.com:8443/group/project.git",
            "gitlab.com:8443",
        ),
        (
            "http://github.com:8080/group/project.git",
            "github.com:8080",
        ),
    ];
    for way in WAYS {
        let mut one = Squashed::new(way);
        one.asking.more = vec![
            ("CI_SERVER_HOST", "gitlab.example.com".into()),
            ("GITHUB_SERVER_URL", "https://github.example.com".into()),
        ];
        for (url, host) in urls {
            one.repo.git(&["remote", "set-url", "origin", url]);
            one.refused(
                &["HEAD"],
                &[&format!("which forge {host} is"), "register.forge"],
            );
        }
        assert_eq!(one.asking.forge.calls(), "", "somebody was asked");
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: a public host is what it is, whatever the setting says, so the token of one
// forge never goes to the other. A value of the user's own configuration would hold in every clone, so it says nothing of
// another host. `none` counts from everywhere.
#[test]
fn the_setting_counts_only_where_it_sends_no_token_astray() {
    let config = |one: &Squashed, args: &[&str]| one.repo.git(&[&["config"], args].concat());
    let made_up = || "made-up-of-the-other".to_string();
    for (way, other, variable) in [
        (WAYS[4], "github", "GITHUB_TOKEN"),
        (WAYS[1], "gitlab", "GITLAB_TOKEN"),
    ] {
        let mut one = Squashed::new(way);
        config(&one, &["register.forge", other]);
        one.asking.more = vec![(variable, made_up())];
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(": recorded\n");
        let inputs = one.asking.forge.inputs().concat();
        assert!(inputs.contains(way.0.host()) && !inputs.contains(&made_up()));
    }

    for way in [WAYS[3], WAYS[4]] {
        let mut one = Squashed::new(way);
        let global = one.sandbox.file("global", "[register]\n\tforge = gitlab\n");
        one.asking.more = vec![("GIT_CONFIG_GLOBAL", global)];
        let url = "https://code.example.com/group/project.git";
        one.repo.git(&["remote", "set-url", "origin", url]);
        one.refused(
            &["HEAD"],
            &["code.example.com", "git config --local register.forge"],
        );
        assert_eq!(one.asking.forge.calls(), "", "somebody was asked");
        // That of one worktree is of the repository too.
        config(&one, &["extensions.worktreeConfig", "true"]);
        config(&one, &["--worktree", "register.forge", "gitlab"]);
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(": recorded\n");

        let one = Squashed::new(way);
        let global = one.sandbox.file("global", "[register]\n\tforge = none\n");
        let mut asking = one.asking;
        asking.more = vec![("GIT_CONFIG_GLOBAL", global)];
        let run = asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.refused(2).says("register.forge is 'none'");
        run.says("git config --local register.forge");
        assert_eq!(asking.forge.calls(), "", "somebody was asked");
    }

    // What the user says of a forge does not take back that the system asks none. What the repository says does.
    for way in [WAYS[0], WAYS[1]] {
        let mut one = Squashed::new(way);
        let system = one.sandbox.file("system", "[register]\n\tforge = none\n");
        let global = one.sandbox.file("global", "[register]\n\tforge = github\n");
        one.asking.more = vec![
            ("GIT_CONFIG_NOSYSTEM", "0".into()),
            ("GIT_CONFIG_SYSTEM", system),
            ("GIT_CONFIG_GLOBAL", global),
        ];
        one.refused(&["HEAD"], &["register.forge is 'none'"]);
        assert_eq!(one.asking.forge.calls(), "", "somebody was asked");
        config(&one, &["register.forge", "github"]);
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(": recorded\n");
    }
}

/// The ways to ask a forge of one's own, with the word of the settings for it.
const OWN_WAYS: [(Way, &str); 4] = [
    ((Product::GitHub, None), "github"),
    ((Product::GitHub, Some("GH_ENTERPRISE_TOKEN")), "github"),
    ((Product::GitLab, None), "gitlab"),
    ((Product::GitLab, Some("GITLAB_TOKEN")), "gitlab"),
];

impl Squashed {
    fn config(&self, args: &[&str]) {
        self.repo.git(&[&["config"], args].concat());
    }

    /// Runs `forge sync` for a remote. It has to work, and every question has to go to this host.
    #[track_caller]
    fn asks_only(&self, remote: &str, host: &str) {
        let args = ["forge", "sync", "--dry-run", "--remote", remote, "HEAD"];
        self.asking.run(&self.repo, &args).ok();
        let (calls, inputs) = (self.asking.forge.calls(), self.asking.forge.inputs());
        assert!(!calls.is_empty(), "nobody was asked");
        if self.asking.variable.is_some() {
            let start = format!("url = \"https://{host}/api/");
            assert!(inputs.iter().all(|input| input.contains(&start)));
        } else {
            let words = format!("\t--hostname\t{host}\t");
            assert!(calls.lines().all(|call| call.contains(&words)), "{calls}");
        }
        self.asking.forge.forget();
    }

    /// Runs both commands for a remote. Each has to stop with status 2 before anybody is asked, and to say these words.
    #[track_caller]
    fn asks_nobody(&self, remote: &str, says: &[&str]) {
        self.refused(&["--remote", remote, "HEAD"], says);
        let args = ["forge", "comment", "--remote", remote, "7"];
        let run = self.asking.run(&self.repo, &args);
        run.refused(2);
        for words in says {
            run.says(words);
        }
        assert_eq!(self.asking.forge.calls(), "", "somebody was asked");
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D100 point 4: `register.forge` names no host. So it holds only while the remotes, as Git
// resolves them, name one that is not public, and else nobody is given a token before the setting of the remote says it.
#[test]
fn one_setting_does_not_hold_for_two_hosts() {
    let code = "https://code.example.com/group/project.git";
    let other = "https://else.example.com/group/project.git";
    // What makes a second host: keys and values that are added.
    let seconds: [(&str, &[(&str, &str)]); 7] = [
        ("else.example.com", &[("remote.other.url", other)]),
        (
            "else.example.com",
            &[("remote.other.url", "git@else.example.com:group/project")],
        ),
        // The address of the user, after the setting was made.
        (
            "else.example.com",
            &[
                (
                    "remote.other.url",
                    "https://code.example.com/mirror/project",
                ),
                (
                    "url.https://else.example.com/group/.insteadOf",
                    "https://code.example.com/mirror/",
                ),
            ],
        ),
        // Another port is another server.
        (
            "code.example.com:8443",
            &[(
                "remote.other.url",
                "https://code.example.com:8443/group/project",
            )],
        ),
        // A name that gitregister does not take for a remote, and a second address.
        ("else.example.com", &[("remote.a/b.url", other)]),
        ("else.example.com", &[("remote.origin.url", other)]),
        (
            "github.com-work",
            &[("remote.other.url", "git@github.com-work:group/project")],
        ),
    ];
    for (way, word) in OWN_WAYS {
        for (host, entries) in seconds {
            let one = Squashed::new(way);
            one.config(&["remote.origin.url", code]);
            one.config(&["register.forge", word]);
            one.asks_only("origin", "code.example.com");
            for (key, value) in entries {
                one.config(&["--add", key, value]);
            }
            let command =
                |remote: &str| format!("git config --local register.{remote}.forge {word}");
            let says = |remote| [host.to_string(), "code.example.com".into(), command(remote)];
            for remote in ["origin", "other"] {
                if remote == "other" && !entries[0].0.starts_with("remote.other.") {
                    continue;
                }
                one.asks_nobody(remote, &says(remote).each_ref().map(String::as_str));
            }
            // What it says to do is enough for this remote, and says nothing of the other.
            one.config(&["register.origin.forge", word]);
            one.asks_only("origin", "code.example.com");
            if entries[0].0.starts_with("remote.other.") {
                one.asks_nobody("other", &[host, &command("other")]);
                one.config(&["register.other.forge", word]);
                one.asks_only("other", host);
            }
        }
    }
}

// REQ-FORGE-005, DECISIONS D100 point 4: a path, a public host and the same host once more are no second host.
#[test]
fn one_setting_holds_while_there_is_one_host_of_ones_own() {
    for (way, word) in OWN_WAYS {
        let one = Squashed::new(way);
        one.config(&["remote.origin.url", "git@code.example.com:group/project"]);
        one.config(&["register.forge", word]);
        for (name, url) in [
            ("path", "/srv/git/project.git"),
            ("file", "file://else.example.com/srv/git/project.git"),
            ("hub", "https://github.com/group/project"),
            ("lab", "git@gitlab.com:group/project"),
            ("same", "https://Code.Example.com:443/fork/project"),
            ("helper", "ext::ssh else.example.com group/project"),
        ] {
            one.config(&[&format!("remote.{name}.url"), url]);
        }
        one.asks_only("origin", "code.example.com");
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67, D100 point 4: the setting of a remote counts from where the other one does, and
// comes before it.
#[test]
fn the_setting_of_a_remote_comes_first() {
    for (way, word) in OWN_WAYS {
        let mut one = Squashed::new(way);
        let code = "https://code.example.com/group/project.git";
        one.config(&["remote.origin.url", code]);
        let of_user = |value: &str| {
            let text = format!("[register \"origin\"]\n\tforge = {value}\n");
            one.sandbox.file("global", &text)
        };
        one.asking.more = vec![("GIT_CONFIG_GLOBAL", of_user(word))];
        one.asks_nobody("origin", &["which forge code.example.com is"]);
        // It takes nothing away either.
        one.config(&["register.forge", word]);
        one.asks_only("origin", "code.example.com");
        let _ = of_user("none");
        let off = "register.origin.forge is 'none', so no forge is asked";
        one.asks_nobody("origin", &[off, "--get-all register.origin.forge"]);
        one.config(&["register.origin.forge", word]);
        one.asks_only("origin", "code.example.com");
        one.config(&["register.forge", "none"]);
        one.asks_only("origin", "code.example.com");
        // What is wrong with the other does not matter then, and that of another remote never does.
        one.config(&["register.forge", "forgejo"]);
        one.config(&["register.other.forge", "forgejo"]);
        one.asks_only("origin", "code.example.com");
        one.config(&["register.origin.forge", "forgejo"]);
        let says = "register.origin.forge is none of github, gitlab and none";
        let look = "git config --show-origin --get-all register.origin.forge";
        one.asks_nobody("origin", &[says, look]);
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D100 point 4: a public host and the server of the pipeline are what they are, whatever
// the settings say, and also where `register.forge` would be refused.
#[test]
fn no_setting_changes_a_host_that_is_known() {
    for ((way, _), wrong, server) in [
        (
            OWN_WAYS[1],
            "gitlab",
            ("GITHUB_SERVER_URL", "https://code.example.com"),
        ),
        (
            OWN_WAYS[3],
            "github",
            ("CI_SERVER_HOST", "code.example.com"),
        ),
    ] {
        let code = "https://code.example.com/group/project.git";
        for key in ["register.forge", "register.origin.forge"] {
            let mut one = Squashed::new(way);
            one.config(&["remote.origin.url", code]);
            one.config(&["remote.other.url", "https://else.example.com/g/p"]);
            one.asking.more = vec![(server.0, server.1.into())];
            one.config(&[key, wrong]);
            one.asks_only("origin", "code.example.com");
        }
    }
    for (way, wrong) in [(WAYS[2], "gitlab"), (WAYS[4], "github")] {
        let one = Squashed::new(way);
        one.config(&["remote.a.url", "https://code.example.com/g/p"]);
        one.config(&["remote.b.url", "https://else.example.com/g/p"]);
        for key in ["register.forge", "register.origin.forge"] {
            one.config(&[key, wrong]);
            let args = ["forge", "sync", "--dry-run", "HEAD"];
            one.asking.run(&one.repo, &args).ok();
            let inputs = one.asking.forge.inputs();
            let start = format!("url = \"{}/", way.0.api());
            assert!(inputs.iter().all(|input| input.contains(&start)));
        }
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: in a pipeline `GITHUB_TOKEN` is the token of its server, so in that of another
// server it does not go to github.com. `GH_TOKEN` is for github.com everywhere.
#[test]
fn the_token_of_another_server_does_not_go_to_the_public_host() {
    let server = |url: &str| vec![("GITHUB_SERVER_URL", url.to_string())];
    // The last ones name no server, so not github.com either.
    for url in [
        "https://code.example.com",
        "https://github.com:8443",
        "git@github.com:x",
        "github.com",
    ] {
        let mut one = Squashed::new(WAYS[1]);
        one.asking.more = server(url);
        let run = one.refused(&["HEAD"], &["set GH_TOKEN in"]);
        run.hides("GITHUB_TOKEN");
        assert_eq!(one.asking.forge.calls(), "", "somebody was asked");
        one.asking.variable = Some("GH_TOKEN");
        one.asking
            .more
            .push(("GITHUB_TOKEN", "made-up-of-the-server".into()));
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(": recorded\n");
        let inputs = one.asking.forge.inputs().concat();
        assert!(!inputs.contains("made-up-of-the-server"));
    }
    // Empty is as if it were not set.
    for url in ["https://github.com", "https://GitHub.com:443/", ""] {
        let mut one = Squashed::new(WAYS[1]);
        one.asking.more = server(url);
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(": recorded\n");
    }
}

// REQ-FORGE-005, DECISIONS D67: the variable holds an address of the web. An address of ssh names no server.
#[test]
fn a_server_is_named_by_an_address_of_the_web() {
    for url in [
        "code.example.com:8443",
        "git@code.example.com:x",
        "ssh://code.example.com",
    ] {
        let mut one = Squashed::new(WAYS[1]);
        let remote = "git@code.example.com:group/project.git";
        one.repo.git(&["remote", "set-url", "origin", remote]);
        one.asking.more = vec![("GITHUB_SERVER_URL", url.into())];
        one.refused(&["HEAD"], &["which forge code.example.com is"]);
        // Nor does its token go there.
        one.repo.git(&["config", "register.forge", "github"]);
        one.refused(&["HEAD"], &["GH_ENTERPRISE_TOKEN"]);
        assert_eq!(one.asking.forge.calls(), "", "somebody was asked");
    }
}

// REQ-FORGE-005, REQ-NFR-008: that a commit is not on the forge is said only when the forge has shown the project.
#[test]
fn an_answer_that_is_no_project_shows_none() {
    for way in WAYS {
        let one = Squashed::new(way);
        let forge = &one.asking.forge;
        forge.answer(&way.0.requests_of(&one.squash), 404, "{}");
        let question = way.0.project();
        for body in [r#"{"message":"404 Not Found"}"#, "[]", "<html>", ""] {
            match way.1 {
                None => forge.answer_without_a_status(question, body),
                Some(_) => forge.answer(question, 200, body),
            }
            let run = one.refused(&["HEAD"], &["does not understand"]);
            run.hides("is not on");
        }
        match way.1 {
            None => forge.answer_without_a_status(question, PROJECT),
            Some(_) => forge.answer(question, 200, PROJECT),
        }
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says("1 commit is not on");
    }
}

// REQ-FORGE-005: a name that only the ssh configuration knows leads nowhere, and that is said.
#[test]
fn a_name_of_the_ssh_configuration_cannot_be_asked() {
    for way in [WAYS[0], WAYS[1]] {
        let mut one = Squashed::new(way);
        let url = "git@github.com-work:group/project.git";
        one.repo.git(&["remote", "set-url", "origin", url]);
        one.repo.git(&["config", "register.forge", "github"]);
        one.asking.variable = one.asking.variable.map(|_| "GH_ENTERPRISE_TOKEN");
        one.asking.forge.go_away();
        let says = ["github.com-work gave no answer", "ssh configuration"];
        one.refused(&["HEAD"], &says);
    }
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67: the environment that brings the token says whose it is.
#[test]
fn the_server_of_the_pipeline_is_asked_without_a_setting() {
    let url = "https://code.example.com/group/project.git";
    let of_hub = ("GITHUB_SERVER_URL", "https://code.example.com");
    let of_lab = ("CI_SERVER_HOST", "code.example.com");
    for (way, server, api) in [
        (WAYS[0], of_hub, ""),
        (WAYS[1], of_hub, "https://code.example.com/api/v3/"),
        (WAYS[3], of_lab, ""),
        (WAYS[4], of_lab, "https://code.example.com/api/v4/"),
    ] {
        let mut one = Squashed::new(way);
        one.repo.git(&["remote", "set-url", "origin", url]);
        one.refused(&["HEAD"], &["code.example.com", "register.forge"]);
        assert_eq!(one.asking.forge.calls(), "");
        one.asking.more = vec![(server.0, server.1.into())];
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(": recorded\n");
        for input in one.asking.forge.inputs() {
            assert!(input.contains(&format!("url = \"{api}")), "{input}");
        }
    }
    // The setting says which forge a host is, and not that a token of github.com is for it.
    let mut one = Squashed::new(WAYS[1]);
    one.repo.git(&["remote", "set-url", "origin", url]);
    one.repo.git(&["config", "register.forge", "github"]);
    one.refused(&["HEAD"], &["GH_ENTERPRISE_TOKEN"]);
    one.asking.variable = Some("GH_TOKEN");
    one.refused(&["HEAD"], &["GH_ENTERPRISE_TOKEN"]);
    assert_eq!(one.asking.forge.calls(), "");
    one.asking.variable = Some("GH_ENTERPRISE_TOKEN");
    let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
    run.ok().says(": recorded\n");
}

// REQ-FORGE-005, REQ-NFR-006, DECISIONS D67, D100 point 4: an address of ssh has no port of the web, so the forge is asked at
// that of the pipeline whose server it is. A public host is asked where it always is.
#[test]
fn a_remote_with_ssh_is_asked_at_the_port_of_the_pipeline() {
    for way in [WAYS[3], WAYS[4]] {
        for (url, server, port, host) in [
            (
                "ssh://git@code.example.com:2222/group/project.git",
                "code.example.com",
                "8443",
                "code.example.com:8443",
            ),
            (
                "git@code.example.com:group/project.git",
                "code.example.com",
                "443",
                "code.example.com",
            ),
            (
                "git@gitlab.com:group/project.git",
                "gitlab.com",
                "8443",
                "gitlab.com",
            ),
        ] {
            let mut one = Squashed::new(way);
            one.repo.git(&["remote", "set-url", "origin", url]);
            one.asking.more = vec![
                ("CI_SERVER_HOST", server.into()),
                ("CI_SERVER_PORT", port.into()),
            ];
            let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
            run.ok()
                .says(&format!("merge request 7 of GitLab {host}/group/project"));
            one.is_asked_at(host);
        }
    }
}

// REQ-FORGE-005: `curl`, and so Git, takes an address of the web with one slash too many for the one without it, and refuses one
// with two too many.
#[test]
fn an_address_with_a_slash_too_many_is_read_as_git_reads_it() {
    for way in [WAYS[0], WAYS[1], WAYS[3], WAYS[4]] {
        let one = Squashed::new(way);
        let host = way.0.host();
        let url = format!("https:////{host}/group/project.git");
        one.repo.git(&["remote", "set-url", "origin", &url]);
        one.refused(&["HEAD"], &["has no host"]);
        assert_eq!(one.asking.forge.calls(), "");
        let url = format!("https:///{host}/group/project.git");
        one.repo.git(&["remote", "set-url", "origin", &url]);
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok().says(&format!(" {host}/group/project"));
        one.is_asked_at(match way.1 {
            Some(_) if way.0 == Product::GitHub => "api.github.com",
            _ => host,
        });
    }
}

// REQ-FORGE-005, DECISIONS D68: a job token cannot read what is needed, so it is not sent, and what to set is said.
#[test]
fn a_job_token_is_not_used() {
    let mut one = Squashed::new(WAYS[4]);
    one.asking.variable = Some("CI_JOB_TOKEN");
    let says = ["job token", "GITLAB_TOKEN", "project access token"];
    one.refused(&["HEAD"], &says);
    assert_eq!(one.asking.forge.calls(), "");
    // Beside a token that can, it is of no matter.
    one.asking.variable = Some("GITLAB_TOKEN");
    one.asking.more = vec![("CI_JOB_TOKEN", "made-up-job-token".into())];
    let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
    run.ok().says(": recorded\n");
    let inputs = one.asking.forge.inputs().concat();
    assert!(!inputs.contains("made-up-job-token"), "{inputs}");
}

// REQ-LINEAGE-004, DECISIONS D53 point 11: a squash and a rebase of three commits, by what GitHub says of the parent. Where
// it does not have the parent nothing is guessed. That no request made the parent is what it says of a squash.
#[test]
fn what_github_cannot_say_of_a_merge_is_not_guessed() {
    let sandbox = Sandbox::new();
    let history = History::new(&sandbox, Product::GitHub, Format::Sha1);
    history.record();
    let asking = Asking::new(&sandbox, WAYS[0]);
    history.tell(&asking.forge);
    let (repo, forge) = (&history.repo, &asking.forge);
    forge.answer(Product::GitHub.project(), 200, PROJECT);
    let originals = Vec::from_iter(history.originals.iter().map(String::as_str));
    let last = history.copies[2].clone();
    // The same three commits in one, on a parent of its own.
    repo.git(&["checkout", "-q", "-b", "three", &history.before]);
    repo.git(&["merge", "-q", "--squash", "c"]);
    let squash = repo.commit("Three in one");
    repo.settle();
    let request = Request {
        number: 17,
        is_merged: true,
        made: squash.clone(),
        is_squash: true,
        head: originals[2].to_string(),
        commits: 3,
    };
    forge.requests_of(&squash, &[&request]);
    forge.commits_of(&request, &originals);

    let store = repo.store().whole_picture();
    for (commit, parent, number) in [
        (&last, &history.copies[1], 13),
        (&squash, &history.before, 17),
    ] {
        let question = Product::GitHub.requests_of(parent);
        let by = format!("forge:github:{number}");
        for status in [404, 409, 422] {
            forge.answer(&question, status, r#"{"message":"No commit found"}"#);
            let args = ["forge", "sync", commit, "--json"];
            let json = asking.run(repo, &args).ok().json();
            let notes = vec!["way of merging is not known".to_string()];
            let expected = (Some(number), Vec::new(), Vec::new(), notes);
            assert_eq!(line(&json, commit), expected);
            let run = asking.run(repo, &args[..3]);
            run.ok().says("way of merging is not known: ");
            run.hides("rebase:").hides(": recorded");
        }
        store.assert_same(&repo.store().whole_picture());
        // The commits before the last one have a session each, and so has the last one.
        forge.answer(&question, 200, "[]");
        let args = ["forge", "sync", commit, "--json", "--dry-run"];
        let json = asking.run(repo, &args).ok().json();
        let written = vec![
            format!("{by} {RUN_1} {}", short(originals[0])),
            format!("{by} {CODEX} {}", short(originals[2])),
        ];
        let without = format!("{by} - {}: no link for the origin", short(originals[1]));
        let expected = (Some(number), written, vec![without], Vec::new());
        assert_eq!(line(&json, commit), expected);
    }
}

// REQ-LINEAGE-004: the branch was fast-forwarded, and the forge names a commit of the request as the one that was made. No
// merge made it, so it has nothing from the others.
#[test]
fn a_commit_of_the_request_itself_gets_nothing_from_the_others() {
    for way in [WAYS[0], WAYS[3]] {
        let one = Squashed::new(way);
        let request = Request {
            is_squash: false,
            head: one.squash.clone(),
            ..one.request.clone()
        };
        let forge = &one.asking.forge;
        forge.requests_of(&one.squash, &[&request]);
        let own = format!("- {}: is the commit itself", short(&one.squash));
        let forge_name = if way.0 == Product::GitHub {
            "github"
        } else {
            "gitlab"
        };
        let itself = vec![format!("forge:{forge_name}:7 {own}")];
        // The second time the list ends before the commit, which is then known as the last one.
        for listed in [
            [&one.branch[0], &one.squash],
            [&one.branch[0], &one.branch[1]],
        ] {
            forge.commits_of(&request, &listed.map(String::as_str));
            let args = ["forge", "sync", "HEAD", "--json"];
            let json = one.asking.run(&one.repo, &args).ok().json();
            let expected = (Some(7), Vec::new(), itself.clone(), Vec::new());
            assert_eq!(line(&json, &one.squash), expected);
        }
    }
}

// REQ-LINEAGE-004: two requests can name one commit, and then it is of both.
#[test]
fn every_request_that_names_the_commit_counts() {
    for way in [WAYS[0], WAYS[3]] {
        let one = Squashed::new(way);
        let forge = &one.asking.forge;
        let second = Request {
            number: 9,
            commits: 1,
            ..one.request.clone()
        };
        forge.requests_of(&one.squash, &[&second, &one.request]);
        forge.commits_of(&second, &[&one.branch[1]]);
        let before = count(&one.repo);
        let args = ["forge", "sync", "HEAD", "--json"];
        let json = one.asking.run(&one.repo, &args).ok().json();
        let by = if way.0 == Product::GitHub {
            "github"
        } else {
            "gitlab"
        };
        let of = Vec::from_iter(json.at("commits").items().iter().map(|commit| {
            assert_eq!(commit.at("id").text(), one.squash);
            (commit.at("request").number(), items(commit, "written"))
        }));
        let [first, last] = one.branch.each_ref().map(|id| short(id));
        let expected = [
            (
                7,
                vec![
                    format!("forge:{by}:7 {RUN_1} {first}"),
                    format!("forge:{by}:7 {CODEX} {last}"),
                ],
            ),
            (9, vec![format!("forge:{by}:9 {CODEX} {last}")]),
        ];
        assert_eq!(of, expected);
        assert_eq!(count(&one.repo), before + 1);
        one.repo.register(&["verify"]).ok();
        // It is one commit, whatever has to do with it.
        let one = Squashed::new(way);
        one.asking
            .forge
            .requests_of(&one.squash, &[&second, &one.request]);
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
        run.ok()
            .says("asked about 1 commit: a merged request made 1.");
    }
}

// REQ-LINEAGE-004, DECISIONS D53 point 11: the first commit of a rebased request stands on the old end of the base branch, so
// the requests of its parent say nothing of the rebase. It is not the commit that the forge names, and gets nothing.
#[test]
fn the_first_commit_of_a_rebased_request_gets_nothing() {
    for way in [WAYS[0], WAYS[3]] {
        let sandbox = Sandbox::new();
        let history = History::new(&sandbox, way.0, Format::Sha1);
        history.record();
        let asking = Asking::new(&sandbox, way);
        history.tell(&asking.forge);
        let picture = history.repo.store().picture();
        let args = ["forge", "sync", &history.copies[0]];
        let json = [&args[..], &["--json"]].concat();
        let json = asking.run(&history.repo, &json).ok().json();
        let nothing = (None, Vec::new(), Vec::new(), Vec::new());
        assert_eq!(line(&json, &history.copies[0]), nothing);
        assert_eq!(counts(&json), [0, 0, 1]);
        let run = asking.run(&history.repo, &args);
        run.ok().says("1 commit belongs to a merged request");
        run.says("--accept-candidates");
        picture.assert_same(&history.repo.store().picture());
    }
}

// REQ-LINEAGE-004, REQ-NFR-008: a program that prints no line with the status. What it calls a success is read by its shape;
// a failure is never taken for "the forge does not have it".
#[test]
fn a_program_that_prints_no_status_is_understood_or_refused() {
    for way in [WAYS[0], WAYS[3]] {
        for headers in [true, false] {
            let one = Squashed::new(way);
            let forge = &one.asking.forge;
            forge.leave_the_status_out(headers);
            forge.answer(way.0.project(), 200, PROJECT);
            let question = way.0.requests_of(&one.squash);
            let missing = r#"{"message":"404 Commit Not Found"}"#;
            forge.answer(&question, 404, missing);
            one.refused(&["HEAD"], &["No link of a request was recorded."]);
            // The same words with a success are no list.
            forge.answer(&question, 200, missing);
            one.refused(&["HEAD"], &["does not understand"]);
            forge.requests_of(&one.squash, &[&one.request]);
            let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
            run.ok().says(": recorded\n");
        }
    }
}

// REQ-LINEAGE-004, REQ-NFR-006, REQ-NFR-008, ARCHITECTURE §7.2: an answer that is of no use, or that somebody made up, writes
// nothing, also when another one was good, and none of its text is shown.
#[test]
fn a_bad_answer_writes_nothing() {
    for way in [WAYS[0], WAYS[4]] {
        eprintln!("-- {way:?}");
        let one = Squashed::new(way);
        let (forge, product) = (&one.asking.forge, way.0);
        // A second commit, so that the squash was found when the answer about this one comes.
        let parent = one.repo.git(&["rev-parse", "HEAD~1"]);
        let question = product.requests_of(&parent);
        let odd = "does not understand";
        let request = |made: &str| Request {
            number: 8,
            is_merged: true,
            made: made.to_string(),
            is_squash: true,
            head: parent.clone(),
            commits: 2,
        };
        let good = format!("[{}]", request(&parent).json(product));
        // What the list has of a request, and on GitHub what is said of the request itself.
        let made = |made: &str| match product {
            Product::GitHub => request(made).json(product),
            Product::GitLab => format!("[{}]", request(made).json(product)),
        };
        let about = match product {
            Product::GitHub => product.request(8),
            Product::GitLab => question.clone(),
        };
        let large = [&b"[]"[..], &vec![b' '; 17 * 1024 * 1024]].concat();
        let cases: [(u16, Vec<u8>, &str); 10] = [
            (200, b"<html>\x1b[31mSign in</html>".to_vec(), odd),
            (200, b"".to_vec(), odd),
            (200, b"{\"message\":\"\xff\"}".to_vec(), odd),
            (200, good.replace(":8,", ":-8,").into(), odd),
            (200, good.replace(":8,", ":0,").into(), odd),
            (200, large, "larger than 16 MiB"),
            (302, b"[]".to_vec(), "redirect (status 302)"),
            (401, b"{\"message\":\"\x1b[31mno\"}".to_vec(), "status 401"),
            (429, b"{}".to_vec(), "too often"),
            (500, b"[]".to_vec(), "status 500"),
        ];
        for (status, body, says) in cases {
            forge.answer(&question, status, body);
            one.refused(&["HEAD~2.."], &[says, "No link of a request was recorded."]);
        }
        forge.answer(&question, 200, &good);
        for id in ["HEAD".to_string(), "g".repeat(40), "a".repeat(64)] {
            forge.answer(&about, 200, made(&id));
            one.refused(&["HEAD~2.."], &[odd, "No link of a request was recorded."]);
        }
        // The same of the commits of a request.
        forge.answer(&question, 200, "[]");
        let list = product.commits_of(7, "1");
        for body in [
            r#"[{"id":"--output=x","sha":"--output=x"}]"#,
            r#"[{"id":null,"sha":null}]"#,
            r#"{"id":"1"}"#,
        ] {
            forge.answer(&list, 200, body);
            one.refused(&["HEAD~2.."], &[odd]);
        }
        forge.answer(&list, 500, "");
        one.refused(&["HEAD~2.."], &["status 500"]);
        // And all is well when they are.
        forge.commits_of(&one.request, &[&one.branch[0], &one.branch[1]]);
        one.asking
            .run(&one.repo, &["forge", "sync", "HEAD~2.."])
            .ok()
            .says(": recorded\n");
    }
}

// REQ-LINEAGE-004: a commit that was not pushed is nothing wrong, and a project that is not shown is.
#[test]
fn a_commit_that_the_forge_does_not_have_is_named() {
    for (way, status) in [
        (WAYS[0], 404),
        (WAYS[0], 409),
        (WAYS[1], 422),
        (WAYS[4], 404),
    ] {
        let one = Squashed::new(way);
        one.repo.write("b.txt", "b\n");
        let new = one.repo.commit("Not pushed");
        one.repo.settle();
        let words = r#"{"message":"No commit found for SHA"}"#;
        let question = way.0.requests_of(&new);
        one.asking.forge.answer(&question, status, words);
        one.refused(
            &["HEAD~1..", "--dry-run"],
            &["shows no project group/project"],
        );
        one.asking.forge.answer(way.0.project(), 200, PROJECT);
        let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD~2.."]);
        run.ok()
            .says(&format!("1 commit is not on {}. Push first", way.0.host()));
        run.says(": recorded\n");
        let run = one
            .asking
            .run(&one.repo, &["forge", "sync", "--json", "HEAD~2.."]);
        assert_eq!(counts(&run.ok().json()), [1, 1, 0]);
    }
}

// REQ-LINEAGE-004, REQ-INST-005: arguments that it does not take, and a commit that is not here.
#[test]
fn it_says_what_it_takes() {
    let one = Squashed::new(WAYS[0]);
    for (args, says) in [
        (&["forge", "synch", "HEAD"][..], "it knows 'sync'"),
        (&["forge", "sync"], "range"),
        (&["forge", "sync", "nope"], "'nope' names no commit"),
        (
            &["forge", "sync", "7777777777777777777777777777777777777777"],
            "is not in this clone",
        ),
    ] {
        one.asking.run(&one.repo, args).refused(2).says(says);
    }
    assert_eq!(one.asking.forge.calls(), "");
    let bare = one.sandbox.repo("other");
    let run = one.asking.run(&bare, &["forge", "sync", "HEAD"]);
    run.refused(2).says("no register yet");
    assert!(!bare.register_dir().exists());
}

// REQ-LINEAGE-004, REQ-STORE-007: the store is free while the forge is asked, and what somebody writes there in the meantime
// counts: the decision is made again under the lock.
#[test]
fn what_is_withdrawn_while_the_forge_is_asked_stays_so() {
    let one = Squashed::new(WAYS[0]);
    let withdraw = format!("'{}' unlink {} {RUN_1}", text(&e2e::binary()), one.squash);
    one.asking.forge.meanwhile(&withdraw);
    let before = count(&one.repo);
    let args = ["forge", "sync", "--json", "HEAD~1.."];
    let json = one.asking.run(&one.repo, &args).ok().json();
    let [first, second] = one.branch.each_ref().map(|id| short(id));
    let expected = (
        Some(7),
        vec![format!("forge:github:7 {CODEX} {second}")],
        vec![format!("forge:github:7 {RUN_1} {first}: withdrawn")],
        Vec::new(),
    );
    assert_eq!(line(&json, &one.squash), expected);
    assert_eq!(count(&one.repo), before + 2);
    one.repo.register(&["verify"]).ok();
}

// REQ-LINEAGE-004, REQ-STORE-007: a hook or a person linked the commit while the forge was asked. Whether a commit is without a
// link is decided under the lock, like the rest.
#[test]
fn a_commit_that_is_linked_while_the_forge_is_asked_is_left_as_it_is() {
    let one = Squashed::new(WAYS[0]);
    let link = format!("'{}' link {} {RUN_1}", text(&e2e::binary()), one.squash);
    one.asking.forge.meanwhile(&link);
    let before = count(&one.repo);
    let args = ["forge", "sync", "--json", "HEAD~1.."];
    let json = one.asking.run(&one.repo, &args).ok().json();
    assert_eq!(json.at("commits").items().len(), 0);
    assert_eq!(counts(&json), [0, 1, 0]);
    assert_eq!(count(&one.repo), before + 1, "the link alone");
    assert_eq!(one.repo.links(&one.squash).len(), 1);
}

// REQ-NFR-008: a list of requests that does not end is refused after a hundred pages.
#[test]
fn a_commit_with_too_many_requests_is_refused() {
    let one = Squashed::new(WAYS[0]);
    one.repo.write("b.txt", "b\n");
    let new = one.repo.commit("New");
    one.repo.settle();
    let any = Product::GitHub
        .requests_of(&new)
        .replace("&page=1", "&page=any");
    let page = Vec::from_iter((0..100).map(|_| r#"{"number":1}"#)).join(",");
    one.asking.forge.answer(&any, 200, format!("[{page}]"));
    let before = one.repo.store().whole_picture();
    let run = one.asking.run(&one.repo, &["forge", "sync", "HEAD"]);
    run.refused(2).says("more than 10,000 requests");
    assert_eq!(one.asking.forge.take_questions().len(), 100);
    before.assert_same(&one.repo.store().whole_picture());
}

// REQ-LINEAGE-004, REQ-NFR-007: what the answer can be without is said, in the text and in the document.
#[test]
fn it_says_what_it_may_lack() {
    let one = Squashed::new(WAYS[0]);
    let args = ["forge", "sync", "--dry-run", "HEAD~1.."];
    let json = [&args[..], &["--json"]].concat();
    let flags = |repo: &Repo| {
        let json = one.asking.run(repo, &json).ok().json();
        ["rangeIsCut", "mayBeIncomplete"].map(|name| json.at(name).canonical())
    };
    assert_eq!(flags(&one.repo), ["false", "false"]);

    let clone = one.sandbox.clone_of(&one.repo, "clone", &["--depth=2"]);
    let url = "git@github.com:group/project.git";
    clone.git(&["remote", "set-url", "origin", url]);
    clone.register(&["init"]).ok();
    assert_eq!(flags(&clone), ["true", "false"]);
    let run = one.asking.run(&clone, &args);
    run.ok().says("This clone is shallow");

    let record = format!("{{\"commit\":\"{}\",\"t\":\"link\",\"v\":2}}", one.squash);
    let id = e2e::sha256::hex(record.as_bytes());
    let path = format!("links/{}/{}/{id}", &one.squash[..2], one.squash);
    one.repo.store().add_records(&[(path, record.into_bytes())]);
    assert_eq!(flags(&one.repo), ["false", "true"]);
    let run = one.asking.run(&one.repo, &args);
    run.ok().says("newer gitregister").hides("shallow");
}

// REQ-LINEAGE-004, REQ-CAPTURE-008: what the hooks left waiting is handled before the answer, as before every command that
// reads the register, also with `--dry-run` and by `resolve` without `--write`. So neither says that nothing was written.
#[test]
fn a_dry_run_handles_what_the_hooks_left_waiting() {
    for of_forge in [true, false] {
        let sandbox = Sandbox::with_agents();
        let repo = sandbox.repo("code");
        repo.git(&[
            "remote",
            "add",
            "origin",
            "git@github.com:group/project.git",
        ]);
        repo.register(&["init"]).ok();
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(repo.register_dir().join("lock"))
            .unwrap();
        lock.lock().unwrap();
        let mut agent = Agent::claude(&sandbox, &repo.dir, 1);
        agent.event("SessionStart");
        agent.prompt("Work");
        agent.edit(&repo.dir.join("readme.txt"), "by the session\n");
        repo.git(&["add", "readme.txt"]);
        let by_agent = agent.commit(&repo, "By the agent");
        agent.end();
        next_second();
        repo.write("a.txt", "a\n");
        repo.git(&["add", "a.txt"]);
        let squash = repo.commit("Squash");
        // Nothing in the background takes the events after the lock is free.
        repo.register(&["pause"]).ok();
        repo.register(&["resume"]).ok();
        drop(lock);
        assert!(repo.waiting() > 0);

        let asking = Asking::new(&sandbox, WAYS[0]);
        let request = Request {
            number: 7,
            is_merged: true,
            made: squash.clone(),
            is_squash: true,
            head: by_agent.clone(),
            commits: 1,
        };
        asking.forge.requests_of(&squash, &[&request]);
        asking.forge.commits_of(&request, &[&by_agent]);
        // Only the command under test may process the events. A reader that
        // explicitly reported a busy queue has made no claim about them.
        let args: &[&str] = if of_forge {
            &["forge", "sync", "--dry-run", "HEAD"]
        } else {
            &["resolve", "HEAD"]
        };
        let run = e2e::eventually(
            "the answer included the queue",
            || {
                let run = asking.run(&repo, args);
                run.ok();
                (!run
                    .err()
                    .contains("the events that wait could not be handled now"))
                .then_some(run)
            },
            || repo.state_of_the_register(),
        );
        if of_forge {
            let key = agent.key();
            run.ok().says(&format!(
                "{key}  from {}: not recorded yet",
                short(&by_agent)
            ));
            run.says("None of these links was recorded.");
            run.hides("Nothing was recorded");
        }
        assert_eq!(repo.waiting(), 0, "the events were handled");
        assert_eq!(repo.links(&by_agent).len(), 1);
        assert_eq!(repo.links(&squash).len(), 0);
    }
}
