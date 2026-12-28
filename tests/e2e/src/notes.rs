//! The comments of a request on a stand-in forge. They change as they do on a real one, and stay between two calls.
//!
//! The answers are those that a real GitLab gave (`docs/plan/reviews/M5-9-real-gitlab-trial.md`): 201 with the comment for a new
//! one, 200 for a changed one, 204 without a body for a deleted one, and 404 for one that is not there.

use std::path::PathBuf;

use crate::forge::{Forge, Product, quoted, tool};
use crate::json::{Json, quote};

/// The account that the login or the token is of.
pub const ACCOUNT: u64 = 41;

/// The ID of the first comment. All have as many digits, so their names sort as their numbers do.
const FIRST: usize = 10_001;

/// A comment on the forge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub id: u64,
    pub author: u64,
    pub body: String,
}

/// How the forge takes a write from now on. `Refused(404)` is also what a forge says where a right is missing.
#[derive(Clone, Copy, Debug)]
pub enum Writes {
    /// It refuses it with this status, as each program tells it.
    Refused(u16),
    /// It refuses it, and the program ends well and says nothing of a status.
    RefusedInWords,
    /// It does it, and the answer is lost.
    Lost,
}

/// What a stand-in runs for a question about comments. `act <method> <question> <body>` is false for any other question; else it
/// has done what was asked, and `status` and `answer` are what to say. `way` is how the writes are taken.
pub(crate) fn act() -> String {
    let [mkdir, rmdir, sleep, sed, rm] = ["mkdir", "rmdir", "sleep", "sed", "rm"].map(tool);
    format!(
        r#"
listings() {{
    count=0
    if [ -f "$dir/listings" ]; then
        while read -r _; do count=$((count + 1)); done < "$dir/listings"
    fi
}}
item() {{
    IFS= read -r author < "$1/author"
    IFS= read -r system < "$1/system"
    IFS= read -r raw < "$1/body"
    if [ -f "$dir/carriage" ]; then raw=$(printf '%s' "$raw" | {sed} 's/\\n/\\r\\n/g'); fi
    if [ -f "$dir/is-gitlab" ]; then
        one='{{"id":'${{1##*/}}',"author":{{"id":'$author'}},"system":'$system',"body":"'$raw'"}}'
    else
        one='{{"id":'${{1##*/}}',"user":{{"id":'$author'}},"body":"'$raw'"}}'
    fi
}}
act() {{
    method=$1 question=$2 sent=$3
    path=${{question%%\?*}}
    case $path in
        */comments | */notes) id= ;;
        */comments/* | */notes/*) id=${{path##*/}} ;;
        *) return 1 ;;
    esac
    way=
    if [ "$method" != GET ]; then
        echo "$method${{id:+ $id}}" >> "$dir/writes"
        if [ -f "$dir/way" ]; then read -r way < "$dir/way"; fi
    fi
    link=
    case $way in
        words) status=200 answer='{{"message":"Resource not accessible by integration"}}'; return 0 ;;
        [0-9]*) status=$way answer='{{"message":"Forbidden"}}'; return 0 ;;
    esac
    tries=0
    if [ "$method" = POST ] && [ -f "$dir/hold" ]; then
        read -r wanted < "$dir/hold"
        listings
        while [ "$count" -lt "$wanted" ] && [ "$tries" -lt 1200 ]; do
            {sleep} 0.05
            tries=$((tries + 1))
            listings
        done
    fi
    # One request at a time, as a database does it.
    until {mkdir} "$dir/busy" 2> /dev/null || [ "$tries" -ge 2400 ]; do
        {sleep} 0.02
        tries=$((tries + 1))
    done
    perform
    {rmdir} "$dir/busy"
    return 0
}}
perform() {{
    at="$dir/notes/$id"
    raw=${{sent#'{{"body":"'}}
    raw=${{raw%'"}}'}}
    if [ "$method" = GET ]; then
        case $question in
            *'&sort=asc&order_by=created_at') ;;
            *) [ ! -f "$dir/is-gitlab" ] || {{ status=400 answer='{{"message":"the newest come first"}}'; return; }} ;;
        esac
        page=${{question##*&page=}}
        page=${{page%%&*}}
        items= place=0 more=
        for note in "$dir/notes"/*; do
            [ -d "$note" ] || continue
            place=$((place + 1))
            [ "$place" -gt $(((page - 1) * 100)) ] || continue
            [ "$place" -le $((page * 100)) ] || {{ more=1; break; }}
            # What the login may not read has its place on the page, and is not on it.
            [ ! -f "$note/hidden" ] || continue
            item "$note"
            items="$items${{items:+,}}$one"
        done
        [ "$page" != 1 ] || echo listed >> "$dir/listings"
        : > "$dir/listed-page-$page"
        status=200 answer="[$items]"
        # GitHub sends no such header for a list of one page, and GitLab always does.
        if [ -f "$dir/no-link" ]; then
            return
        elif [ -n "$more" ]; then
            link='<https://pages.invalid/1>; rel="next", <https://pages.invalid/2>; rel="last"'
        elif [ "$page" != 1 ] || [ -f "$dir/is-gitlab" ]; then
            link='<https://pages.invalid/1>; rel="first", <https://pages.invalid/2>; rel="last"'
        fi
    elif [ "$method" = POST ]; then
        read -r id < "$dir/next"
        echo $((id + 1)) > "$dir/next"
        at="$dir/notes/$id"
        {mkdir} "$at"
        echo {ACCOUNT} > "$at/author"
        echo false > "$at/system"
        printf '%s\n' "$raw" > "$at/body"
        item "$at"
        status=201 answer=$one
    elif [ ! -d "$at" ]; then
        status=404 answer='{{"message":"404 Not found"}}'
    elif IFS= read -r author < "$at/author"; [ "$author" != {ACCOUNT} ]; then
        status=403 answer='{{"message":"403 Forbidden"}}'
    elif [ "$method" = DELETE ]; then
        {rm} -r "$at"
        status=204 answer=
    else
        printf '%s\n' "$raw" > "$at/body"
        item "$at"
        status=200 answer=$one
    fi
}}
"#
    )
}

impl Forge {
    fn notes_dir(&self) -> PathBuf {
        self.dir.join("notes")
    }

    /// Opens a request with these commits, each with its message, and says whose the login is. Again it is a push, and the comments
    /// stay.
    pub fn open_request(&self, number: u64, commits: &[(&str, &str)]) {
        let project = self.product.project();
        std::fs::create_dir_all(self.notes_dir()).expect("a directory");
        let next = self.dir.join("next");
        if !next.exists() {
            std::fs::write(next, format!("{FIRST}\n")).expect("a file");
        }
        self.answer("user", 200, format!(r#"{{"id":{ACCOUNT}}}"#));
        let items = commits.iter().map(|(id, message)| {
            let message = quote(message);
            match self.product {
                Product::GitHub => format!(r#"{{"sha":"{id}","commit":{{"message":{message}}}}}"#),
                Product::GitLab => format!(r#"{{"id":"{id}","message":{message}}}"#),
            }
        });
        let items = Vec::from_iter(items);
        let request = match self.product {
            Product::GitHub => format!("{project}/pulls/{number}"),
            Product::GitLab => {
                std::fs::write(self.dir.join("is-gitlab"), "").expect("a file");
                format!("{project}/merge_requests/{number}")
            }
        };
        let count = format!(r#"{{"number":{number},"commits":{}}}"#, commits.len());
        self.answer(&request, 200, count);
        let question = self.product.commits_of(number, "1");
        self.answer(&question, 200, format!("[{}]", items.join(",")));
    }

    /// Adds a comment that somebody wrote, and gives its ID.
    pub fn post(&self, author: u64, is_system: bool, body: &str) -> u64 {
        let next = std::fs::read_to_string(self.dir.join("next")).expect("a number");
        let id: u64 = next.trim().parse().expect("a number");
        std::fs::write(self.dir.join("next"), format!("{}\n", id + 1)).expect("a file");
        let at = self.notes_dir().join(id.to_string());
        std::fs::create_dir(&at).expect("a directory");
        std::fs::write(at.join("author"), format!("{author}\n")).expect("a file");
        std::fs::write(at.join("system"), format!("{is_system}\n")).expect("a file");
        let raw = quote(body);
        std::fs::write(at.join("body"), format!("{}\n", &raw[1..raw.len() - 1])).expect("a file");
        id
    }

    /// The comments that are there, the oldest first.
    pub fn notes(&self) -> Vec<Note> {
        let there = std::fs::read_dir(self.notes_dir()).expect("a directory");
        let mut notes = Vec::from_iter(there.map(|entry| {
            let at = entry.expect("an entry").path();
            let read = |name| std::fs::read_to_string(at.join(name)).expect("a file");
            let name = at.file_name().and_then(|name| name.to_str());
            let body = Json::parse(&format!("\"{}\"", read("body").trim_end()));
            Note {
                id: name.and_then(|name| name.parse().ok()).expect("an ID"),
                author: read("author").trim().parse().expect("a number"),
                body: body.expect("a string").text().to_string(),
            }
        }));
        notes.sort_by_key(|note| note.id);
        notes
    }

    /// The writes since the last look: `POST`, or the method and the ID.
    pub fn take_writes(&self) -> Vec<String> {
        let writes = crate::transport::take_log(&self.dir.join("writes"));
        writes.lines().map(str::to_string).collect()
    }

    /// Says how each write is taken from now on, or that it is done and answered again.
    pub fn take_writes_as(&self, way: Option<Writes>) {
        let file = self.dir.join("way");
        let way = match way {
            Some(Writes::Refused(status)) => status.to_string(),
            Some(Writes::RefusedInWords) => "words".to_string(),
            Some(Writes::Lost) => "lost".to_string(),
            None => {
                return std::fs::remove_file(file).expect("a file");
            }
        };
        std::fs::write(file, format!("{way}\n")).expect("a file");
    }

    /// From now on a new comment waits until the comments were listed so many times, by whomever.
    pub fn hold_new_comments(&self, listings: usize) {
        std::fs::write(self.dir.join("hold"), format!("{listings}\n")).expect("a file");
    }

    /// Adds a comment that the login may not read. It takes a place on its page, and is not listed.
    pub fn post_hidden(&self) -> u64 {
        let id = self.post(ACCOUNT + 1, false, "not for everybody");
        let at = self.notes_dir().join(id.to_string()).join("hidden");
        std::fs::write(at, "").expect("a file");
        id
    }

    /// From now on the lists of comments say nothing of pages.
    pub fn say_nothing_of_pages(&self) {
        std::fs::write(self.dir.join("no-link"), "").expect("a file");
    }

    /// From now on the comments come back with other line ends.
    pub fn answer_with_carriage_returns(&self) {
        std::fs::write(self.dir.join("carriage"), "").expect("a file");
    }

    /// Somebody deletes a comment.
    pub fn delete(&self, id: u64) {
        std::fs::remove_dir_all(self.notes_dir().join(id.to_string())).expect("a directory");
    }

    /// Somebody deletes a comment as soon as this page of the list was read.
    pub fn delete_after_page(&self, page: usize, id: u64) {
        self.meanwhile(&format!(
            "[ ! -f \"$dir/listed-page-{page}\" ] || {} -rf {}",
            tool("rm"),
            quoted(&self.notes_dir().join(id.to_string()))
        ));
    }
}
