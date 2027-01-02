//! A `git gc` that a person types in the store, stopped at a place of its work. It uses nothing of this crate but `support` and
//! `running`, so that the tests of another crate can include it with `#[path]`.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use register_kernel::names::LEDGER_REF;

use crate::running::Running;
use crate::support::{plain_env, put_program};

/// How the `git gc` works.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The real one with its own children. It can stop before and after each of them.
    Real,
    /// The same but for `git repack`, which is a script here, so that it can stop where the real one starts nobody. Like that of Git
    /// 2.34 it first lists the packs, also one without an index. It stops then, when a new pack has its name and not yet its
    /// index, when it has that, and when the old packs are gone.
    Halfway,
    /// The same but for `git pack-refs`, which stops where it has the lock file of the ledger's ref and has not yet deleted that.
    Refs,
}

/// A `git gc` of a person.
pub struct Gc {
    at: String,
    child: Running,
}

impl Gc {
    /// Starts it in this store with this Git, to stop at the place with this number.
    pub fn start(program: &Path, store: &str, kind: Kind, place: usize) -> Gc {
        let at = format!("{store}.gc-{kind:?}-{place}");
        let _ = fs::remove_dir_all(&at);
        let git = program.display();
        // The places are counted in a file, because each child is a process of its own.
        let script = format!(
            r#"#!/bin/sh
            place() {{
                n=$(($(cat '{at}/count') + 1)); echo $n > '{at}/count'
                [ $n -eq {place} ] || return 0
                echo "$*" > '{at}/waits'; n=0
                while [ -d '{at}' ] && [ ! -e '{at}/go' ]; do n=$((n + 1)); [ $n -gt 12000 ] && exit 99; sleep 0.01; done
            }}
            names() {{ ls '{store}/objects/pack' | sed -n "s/^\(pack-.*\)\.$1\$/\1/p"; }}
            case "{kind:?} $1" in
            'Real '*)
                place before "$@"; '{git}' "$@"; status=$?; place after "$@"; exit $status;;
            'Halfway repack')
                case "$*" in *=never*) is_kept=yes;; esac
                names pack > '{at}/old'; names idx > '{at}/indexed'
                place listed
                for word; do shift; [ "$word" = -d ] || set -- "$@" "$word"; done
                '{git}' "$@" || exit
                names idx | grep -vxF -f '{at}/old' > '{at}/new'
                # What nothing reaches is kept when the setting says so, else it is old here and goes. That is settled now, as in the
                # real one: what loses its last ref later goes with its pack. What is in a pack without an index is not seen.
                : > '{at}/ids'; : > '{at}/packed'
                while read -r pack; do '{git}' show-index < '{store}/objects/pack/'"$pack.idx" >> '{at}/packed'; done < '{at}/new'
                cut -d ' ' -f 2 '{at}/packed' > '{at}/there'
                [ -z "$is_kept" ] || while read -r pack; do
                    '{git}' show-index < '{store}/objects/pack/'"$pack.idx" | cut -d ' ' -f 2 | grep -vxF -f '{at}/there' >> '{at}/ids'
                done < '{at}/indexed'
                '{git}' pack-objects -q --stdout < '{at}/ids' > '{at}/kept.pack'
                while read -r pack; do mv '{store}/objects/pack/'"$pack.idx" '{at}/'; done < '{at}/new'
                place named
                while read -r pack; do mv '{at}/'"$pack.idx" '{store}/objects/pack/'; done < '{at}/new'
                place indexed
                while read -r pack; do
                    for end in pack idx rev mtimes; do rm -f '{store}/objects/pack/'"$pack.$end"; done
                done < '{at}/old'
                '{git}' unpack-objects -q < '{at}/kept.pack'
                place deleted;;
            'Refs pack-refs')
                '{git}' pack-refs --all --no-prune
                : > '{store}/{LEDGER_REF}.lock'
                place locked
                rm -f '{store}/{LEDGER_REF}' '{store}/{LEDGER_REF}.lock';;
            *) exec '{git}' "$@";;
            esac
            "#
        );
        put_program(format!("{at}/bin/git"), script, 0o755);
        fs::write(format!("{at}/count"), "0").unwrap();
        let mut command = Command::new(program);
        command.args(["-C", store, "gc", "--quiet"]).env_clear();
        command.envs(plain_env(Path::new("/dev/null")));
        // Where Git looks for the programs that it starts.
        command.env("GIT_EXEC_PATH", format!("{at}/bin"));
        let child = Running::start(&mut command);
        Gc { at, child }
    }

    /// Waits until it stops or has ended. Gives the name of the place where it stopped.
    pub fn stops(&mut self) -> Option<String> {
        let waits = format!("{}/waits", self.at);
        let place = || {
            let place = fs::read_to_string(&waits).ok()?;
            Some(place.strip_suffix('\n')?.to_string())
        };
        let start = Instant::now();
        while place().is_none() && self.child.try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(120), "the gc hangs");
            sleep(Duration::from_millis(5));
        }
        place()
    }

    /// Lets it do the rest.
    pub fn go_on(mut self) {
        fs::write(format!("{}/go", self.at), "").unwrap();
        self.child.wait().unwrap();
    }
}
