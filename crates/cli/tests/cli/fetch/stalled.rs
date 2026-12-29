//! A real upload-pack advertises its ledger, reads the want, and then never sends the pack.
//! No server or network connection is needed.

use super::*;
use crate::drain::{CLAUDE, CLAUDE_ID, claude};
use crate::processes::{Counted, gits};
use std::time::{Duration, Instant};

// REQ-STORE-007, REQ-CAPTURE-008, REQ-INST-005. Neither the hook's drain nor a foreground
// reader can take the store lock during a fetch, but the event survives and the wait is bounded.
#[test]
fn a_stalled_pack_releases_the_lock_and_the_next_reader_takes_the_event() {
    for git_program in gits() {
        let pair = Pair::new("sha1");
        pair.share(None, &[link(1, 1, 0)]);
        let one = &pair.here;
        crate::real(&one.code).ensure_store().unwrap();
        let transcript = one.place("p/session.jsonl", CLAUDE);
        let session = claude(CLAUDE_ID);
        let marker = one.dir.at("asleep");
        let release = one.dir.at("release");
        let stall = words::script(
            &pair,
            "stall",
            &format!(
                "trap '' TERM\necho $$ > '{marker}'\n{}\nexit 128\n",
                crate::processes::hook_waits(&release)
            ),
        );
        let serve = words::script(
            &pair,
            "serve",
            &format!(
                "exec git -c uploadpack.packObjectsHook='{stall}' upload-pack '{}'\n",
                pair.remote
            ),
        );
        one.configure("remote.origin.uploadpack", &serve);
        let counted = Counted::new(one, &git_program);
        let wait = Duration::from_secs(5);
        let begin = Instant::now();
        std::thread::scope(|scope| {
            let running = scope.spawn(|| {
                let mut fetch = Disturbed::on(counted.host().with_time_to_fetch(wait));
                fetch.contends = true;
                run_on(&["fetch", "origin"], &mut fetch)
            });
            while !fs::exists(&marker).unwrap()
                && !running.is_finished()
                && begin.elapsed() < crate::PATIENCE
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(fs::exists(&marker).unwrap(), "no pack was asked for");
            let waiting = Instant::now();
            one.stop(1, &session, &transcript);
            let mut drain = Disturbed::new(&one.code);
            drain.contends = true;
            one.drain_with(&mut drain);
            assert!(drain.pauses > 0);
            drop(drain);
            let mut show = Disturbed::new(&one.code);
            show.contends = true;
            show.drains = true;
            let ran = run_on(&["show", "HEAD"], &mut show);
            assert_eq!(
                (ran.status, ran.err.as_str()),
                (2, crate::REFUSED),
                "{ran:?}"
            );
            assert_eq!(one.queued().len(), 1);
            drop(show);
            let ran = running.join().unwrap();
            assert!(waiting.elapsed() < Duration::from_secs(20), "{ran:?}");
            assert_eq!(ran.status, 2, "{ran:?}");
            assert!(ran.err.contains("git fetch timed out"), "{ran:?}");
            assert!(!ran.err.contains(&stall));
        });
        let pid = fs::read_to_string(&marker).unwrap().trim().parse().unwrap();
        // With a controlling terminal the helper shares our foreground group. Only Git
        // was signalled. In a batch run no helper can have kept the lock either.
        if fs::File::open("/dev/tty").is_ok() {
            fs::write(&release, b"").unwrap();
        }
        let end = Instant::now() + Duration::from_secs(3);
        while !register_host::pushing::gone(pid) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(register_host::pushing::gone(pid));
        git(
            &one.code,
            &["config", "--unset", "remote.origin.uploadpack"],
        );
        one.ok(&["show", "HEAD"]);
        assert!(one.queued().is_empty());
        assert_eq!(one.stored(&session), [CLAUDE]);
        let ran = run_on(&["fetch", "origin"], counted.host());
        assert_eq!(ran.status, 0, "{ran:?}");
        git(one.store(), &["fsck", "--connectivity-only"]);
    }
}
