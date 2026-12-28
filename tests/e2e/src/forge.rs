//! Stand-ins for the programs that ask a forge: `gh`, `glab` and `curl`. They answer from files, reach no network, and write
//! down what they were given. Each ends as soon as its standard input does.
//!
//! What runs with [`Forge::path`] finds these and Git, and no other program of the machine. So no test can come to a real
//! one, or to the login that somebody has with it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::notes;
use crate::transport::script;
use crate::{Sandbox, text};

/// Which product a forge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Product {
    GitHub,
    GitLab,
}

impl Product {
    /// The forge's own program.
    pub fn program(self) -> &'static str {
        match self {
            Product::GitHub => "gh",
            Product::GitLab => "glab",
        }
    }

    pub fn host(self) -> &'static str {
        match self {
            Product::GitHub => "github.com",
            Product::GitLab => "gitlab.com",
        }
    }

    /// The project `group/project` in a question.
    pub fn project(self) -> &'static str {
        match self {
            Product::GitHub => "repos/group/project",
            Product::GitLab => "projects/group%2Fproject",
        }
    }

    /// Where the API of the public host is.
    pub fn api(self) -> &'static str {
        match self {
            Product::GitHub => "https://api.github.com",
            Product::GitLab => "https://gitlab.com/api/v4",
        }
    }

    /// The question for the first page of the requests of a commit.
    pub fn requests_of(self, commit: &str) -> String {
        let list = match self {
            Product::GitHub => format!("commits/{commit}/pulls"),
            Product::GitLab => format!("repository/commits/{commit}/merge_requests"),
        };
        format!("{}/{list}?per_page=100&page=1", self.project())
    }

    /// The question about a request.
    pub fn request(self, number: u64) -> String {
        let requests = match self {
            Product::GitHub => "pulls",
            Product::GitLab => "merge_requests",
        };
        format!("{}/{requests}/{number}", self.project())
    }

    /// The question for a page of the commits of a request. `any` stands for every page without an answer of its own.
    pub fn commits_of(self, number: u64, page: &str) -> String {
        format!("{}/commits?per_page=100&page={page}", self.request(number))
    }
}

/// A forge that answers from files.
pub struct Forge {
    pub product: Product,
    pub(crate) dir: PathBuf,
}

/// The first of these programs on the `PATH` of the test, as a word of the shell.
pub(crate) fn tool(name: &str) -> String {
    let path = std::env::var_os("PATH").expect("the test has a PATH");
    let found = std::env::split_paths(&path).map(|dir| dir.join(name));
    let found = found.into_iter().find(|file| file.is_file());
    let found = found.unwrap_or_else(|| panic!("there is no {name}"));
    quoted(&found)
}

pub(crate) fn quoted(path: &Path) -> String {
    format!("'{}'", text(path).replace('\'', r"'\''"))
}

impl Forge {
    /// Puts `programs` into a directory of their own in the sandbox, beside the Git of the sandbox.
    pub fn new(sandbox: &Sandbox, product: Product, name: &str, programs: &[&str]) -> Forge {
        let dir = sandbox.path(name);
        std::fs::create_dir_all(dir.join("answers")).expect("a directory");
        let forge = Forge { product, dir };
        // A test with another Git has it in the sandbox already.
        let own = sandbox.env.bin().join("git");
        let git = match own.is_file() {
            true => quoted(&own),
            false => tool("git"),
        };
        script(&forge.path().join("git"), &format!("exec {git} \"$@\"\n"));
        for program in programs {
            let body = match *program {
                "curl" => forge.curl(),
                own => forge.own_program(own),
            };
            script(&forge.path().join(program), &body);
        }
        forge
    }

    /// The directory with the programs: the whole `PATH` of a command that uses them.
    pub fn path(&self) -> PathBuf {
        self.dir.join("bin")
    }

    /// What both kinds do first and need later. What they say as errors holds the token, as a trace of a program can.
    fn start(&self, program: &str) -> String {
        format!(
            r#"dir={dir}
{{ printf '%s' {program}; for arg; do printf '\t%s' "$arg"; done; echo; }} >> "$dir/calls"
echo "trace: $GITHUB_TOKEN $GH_TOKEN $GH_ENTERPRISE_TOKEN $GITHUB_ENTERPRISE_TOKEN $GITLAB_TOKEN $CI_JOB_TOKEN" >&2
if [ -f "$dir/meanwhile" ]; then
    . "$dir/meanwhile" < /dev/null > /dev/null 2>&1 || echo "failed" >> "$dir/calls"
fi
find_answer() {{
    at="$dir/answers/$1"
    [ -d "$at" ] || at="$dir/answers/${{1%&page=*}}&page=any"
    status=404 link=
    [ ! -d "$at" ] || read -r status < "$at/status"
    [ ! -f "$at/link" ] || read -r link < "$at/link"
}}
say_headers() {{
    printf 'Server: stand-in\r\n'
    [ -z "$link" ] || printf 'Link: %s\r\n' "$link"
    printf '\r\n'
}}
say_body() {{
    if [ -d "$at" ]; then {cat} "$at/body"; else printf '{{"message":"Not Found"}}'; fi
}}
"#,
            dir = quoted(&self.dir),
            cat = tool("cat"),
        )
    }

    fn own_program(&self, program: &str) -> String {
        let cat = tool("cat");
        let rest = format!(
            r#"input=$({cat})
printf '%s' "$input" >> "$dir/input"
[ ! -f "$dir/unreachable" ] || exit 1
method=GET previous=
for arg; do
    [ "$previous" != --method ] || method=$arg
    previous=$arg question=$arg
done
if act "$method" "$question" "$input"; then
    [ "$way" != lost ] || exit 1
    if [ "$way" = words ]; then printf '%s' "$answer"; exit 0; fi
    printf 'HTTP/2.0 %s Words\r\n' "$status"
    say_headers
    printf '%s' "$answer"
    [ "$status" -lt 400 ]
    exit
fi
find_answer "$question"
if [ -f "$at/bare" ]; then say_body; exit 0; fi
[ -f "$dir/no-status-line" ] || printf 'HTTP/2.0 %s Words\r\n' "$status"
[ -f "$dir/no-headers" ] || say_headers
say_body
[ "$status" -lt 400 ]
"#
        );
        self.start(program) + &notes::act() + &rest
    }

    fn curl(&self) -> String {
        let (cat, sed, api) = (tool("cat"), tool("sed"), self.product.api());
        // The API of another host than the public one.
        let other = match self.product {
            Product::GitHub => "https://*/api/v3/",
            Product::GitLab => "https://*/api/v4/",
        };
        let rest = format!(
            r#"input=$({cat})
printf '%s\n--\n' "$input" >> "$dir/input"
url= method=GET sent= include=
while IFS= read -r line; do
    case $line in
        include) include=1 ;;
        'url = "'*) url=${{line#url = \"}}; url=${{url%\"}} ;;
        'request = "'*) method=${{line#request = \"}}; method=${{method%\"}} ;;
        'data-raw = "'*) sent=${{line#data-raw = \"}}; sent=${{sent%\"}} ;;
    esac
done <<END
$input
END
say_head() {{
    [ -z "$include" ] || {{ printf 'HTTP/2 %s \r\n' "$status"; say_headers; }}
}}
case $url in
    '{api}/'*) question=${{url#'{api}/'}} ;;
    {other}*) question=${{url#{other}}} ;;
    *) printf '\n000'; exit 6 ;;
esac
[ ! -f "$dir/unreachable" ] || {{ printf '\n000'; exit 6; }}
# A backslash stands before a sign that means something in the configuration.
sent=$(printf '%s' "$sent" | {sed} 's/\\\(.\)/\1/g')
if act "$method" "$question" "$sent"; then
    [ "$way" != lost ] || {{ printf '\n000'; exit 28; }}
    say_head
    printf '%s\n%s' "$answer" "$status"
    exit 0
fi
find_answer "$question"
say_head
say_body
printf '\n%s' "$status"
"#
        );
        self.start("curl") + &notes::act() + &rest
    }

    /// A line of the shell that runs whenever somebody asks, before the answer.
    pub fn meanwhile(&self, line: &str) {
        std::fs::write(self.dir.join("meanwhile"), format!("{line}\n")).expect("a file");
    }

    /// From now on the forge's own program prints no line with the status, and with `headers` false no header either.
    pub fn leave_the_status_out(&self, headers: bool) {
        std::fs::write(self.dir.join("no-status-line"), "").expect("a file");
        if !headers {
            std::fs::write(self.dir.join("no-headers"), "").expect("a file");
        }
    }

    /// From now on no host is found under the name that is asked.
    pub fn go_away(&self) {
        std::fs::write(self.dir.join("unreachable"), "").expect("a file");
    }

    /// Says what a question is answered with.
    pub fn answer(&self, question: &str, status: u16, body: impl AsRef<[u8]>) {
        let at = self.dir.join("answers").join(question);
        std::fs::create_dir_all(&at).expect("a directory");
        std::fs::write(at.join("status"), format!("{status}\n")).expect("a file");
        std::fs::write(at.join("body"), body).expect("a file");
    }

    /// Says in the headers of an answer whether the list has a next page. The address leads nowhere.
    pub fn say_of_pages(&self, question: &str, has_next: bool) {
        let relation = if has_next { "next" } else { "first" };
        let link = format!(
            "<https://pages.invalid/{relation}>; rel=\"{relation}\", <https://pages.invalid/last>; rel=\"last\"\n"
        );
        let at = self.dir.join("answers").join(question).join("link");
        std::fs::write(at, link).expect("a file");
    }

    /// Puts what the first page of a list has on a second one. The first has nothing that the login may read, and names the
    /// next.
    pub fn leave_the_first_page_empty(&self, first: &str) {
        let second = first.replace("&page=1", "&page=2");
        let answers = self.dir.join("answers");
        std::fs::rename(answers.join(first), answers.join(&second)).expect("an answer");
        self.answer(first, 200, "[]");
        self.say_of_pages(first, true);
        self.say_of_pages(&second, false);
    }

    /// Says what the forge's own program prints for a question before it ends well, without a status and headers.
    pub fn answer_without_a_status(&self, question: &str, body: impl AsRef<[u8]>) {
        self.answer(question, 200, body);
        let bare = self.dir.join("answers").join(question).join("bare");
        std::fs::write(bare, "").expect("a file");
    }

    /// The questions that were asked since the last look, in their order.
    pub fn take_questions(&self) -> Vec<String> {
        let calls = self.take("calls");
        let input = self.take("input");
        if !calls.contains("curl\t") {
            let last = calls.lines().map(|line| line.rsplit('\t').next());
            return last.flatten().map(str::to_string).collect();
        }
        let start = format!("url = \"{}/", self.product.api());
        let urls = input.lines().filter_map(|line| line.strip_prefix(&start));
        urls.map(|url| url.trim_end_matches('"').to_string())
            .collect()
    }

    /// Every call since the last look: a line with the program and its arguments, with tabs between.
    pub fn calls(&self) -> String {
        std::fs::read_to_string(self.dir.join("calls")).unwrap_or_default()
    }

    /// What each call of `curl` was given on its standard input.
    pub fn inputs(&self) -> Vec<String> {
        let input = std::fs::read_to_string(self.dir.join("input")).unwrap_or_default();
        let inputs = input.split_terminator("--\n");
        inputs.map(str::to_string).collect()
    }

    /// Forgets every call, so that the next look is at the later ones alone.
    pub fn forget(&self) {
        self.take("calls");
        self.take("input");
    }

    fn take(&self, name: &str) -> String {
        crate::transport::take_log(&self.dir.join(name))
    }

    /// Answers what the requests of a commit are, and on GitHub also what each of them is.
    pub fn requests_of(&self, commit: &str, requests: &[&Request]) {
        if self.product == Product::GitHub {
            for one in requests {
                let question = self.product.request(one.number);
                self.answer(&question, 200, one.json(self.product));
            }
        }
        let items = requests.iter().map(|one| match self.product {
            Product::GitHub => one.in_list_of_github(),
            Product::GitLab => one.json(self.product),
        });
        let body = format!("[{}]", Vec::from_iter(items).join(","));
        self.answer(&self.product.requests_of(commit), 200, body);
    }

    /// Answers what the commits of a request are: `listed`, which can be fewer than it has.
    pub fn commits_of(&self, request: &Request, listed: &[&str]) {
        let mut items = String::new();
        for commit in listed {
            let key = match self.product {
                Product::GitHub => "sha",
                Product::GitLab => "id",
            };
            let comma = if items.is_empty() { "" } else { "," };
            write!(items, r#"{comma}{{"{key}":"{commit}","title":"{TITLE}"}}"#).expect("text");
        }
        let page = match (self.product, request.commits > listed.len()) {
            // Nothing says that a list of GitLab is cut but that its pages do not end.
            (Product::GitLab, true) => {
                items = vec![items; 100].join(",");
                "any"
            }
            _ => "1",
        };
        let question = self.product.commits_of(request.number, page);
        self.answer(&question, 200, format!("[{items}]"));
    }
}

/// The title of every request and commit of a forge, as JSON has it. No output of gitregister may show any of it.
pub const TITLE: &str = r"\u001b[31mTITLE-OF-THE-FORGE\u0007";

/// A pull or merge request, as a forge says it.
#[derive(Clone, Debug)]
pub struct Request {
    pub number: u64,
    pub is_merged: bool,
    /// The commit that the merge made.
    pub made: String,
    /// Whether the commits were squashed. GitLab says so, and GitHub does not.
    pub is_squash: bool,
    /// The last of its own commits.
    pub head: String,
    /// How many commits of its own it has.
    pub commits: usize,
}

impl Request {
    /// As GitHub's list of the requests of a commit has it: without the commit that was made, which its documentation does
    /// not name there.
    fn in_list_of_github(&self) -> String {
        let (number, head) = (self.number, &self.head);
        format!(r#"{{"id":987654,"number":{number},"title":"{TITLE}","head":{{"sha":"{head}"}}}}"#)
    }

    /// As GitHub gives one request, and as GitLab has it in a list.
    pub fn json(&self, product: Product) -> String {
        let Request {
            number,
            is_merged,
            made,
            is_squash,
            head,
            commits,
        } = self;
        match product {
            Product::GitHub => {
                let time = if *is_merged {
                    "\"2026-12-01T10:00:00Z\""
                } else {
                    "null"
                };
                format!(
                    r#"{{"id":987654,"number":{number},"title":"{TITLE}","merged":{is_merged},"commits":{commits},"merged_at":{time},"merge_commit_sha":"{made}","head":{{"ref":"topic","sha":"{head}"}}}}"#
                )
            }
            Product::GitLab => {
                let state = if *is_merged { "merged" } else { "opened" };
                let (merge, squash) = match is_squash {
                    true => ("null".to_string(), format!("\"{made}\"")),
                    false => (format!("\"{made}\""), "null".to_string()),
                };
                format!(
                    r#"{{"id":987654,"iid":{number},"title":"{TITLE}","state":"{state}","merge_commit_sha":{merge},"squash_commit_sha":{squash},"sha":"{head}"}}"#
                )
            }
        }
    }
}
