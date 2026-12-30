//! A real upload-pack advertises its ledger, reads the want, and then never sends the pack.
//! No server or network connection is needed.

use super::*;
use crate::drain::{CLAUDE, CLAUDE_ID, claude, name};
use crate::processes::{Counted, gits};
use std::time::{Duration, Instant};

const NOT_READ: &str = "gitregister: the events that wait could not be handled now, so what they tell of is not in this answer. Run 'gitregister status' to see what waits.\n";

// REQ-STORE-007, REQ-CAPTURE-008, REQ-INST-005. Neither the hook's drain nor a foreground
// reader can take the store lock during a fetch, but the event survives and the wait is bounded.
#[test]
fn a_stalled_pack_releases_the_lock_and_the_next_reader_takes_the_event() {
    for git_program in gits() {
        let pair = Pair::new("sha1");
        let offered = pair.share(None, &[link(1, 1, 0)]);
        let one = &pair.here;
        crate::real(&one.code).ensure_store().unwrap();
        let head = one.id("HEAD");
        let answer = format!(
            "{}  two\n  no sessions linked\n  'gitregister resolve {head}' looks for commits with an equal patch\n",
            &head[..12]
        );
        let event = format!("{}/events/{}", one.register(), name(1));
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
            let queued = fs::read(&event).unwrap();
            let mut drain = Disturbed::on(counted.host());
            drain.contends = true;
            one.drain_with(&mut drain);
            assert_eq!((drain.pauses, drain.said.text().as_str()), (199, ""));
            drop(drain);
            let mut show = Disturbed::on(counted.host());
            show.contends = true;
            show.drains = true;
            let ran = run_on(&["show", "HEAD"], &mut show);
            // A reader waits for the lock, then answers from the existing store (ARCHITECTURE §5.1).
            assert_eq!(
                (show.pauses, show.said.text().as_str()),
                (199, crate::WAITS)
            );
            assert_eq!((ran.status, ran.err.as_str()), (0, NOT_READ), "{ran:?}");
            assert_eq!(ran.out, answer);
            assert_eq!(one.queued(), [name(1)]);
            assert_eq!(fs::read(&event).unwrap(), queued);
            drop(show);
            let ran = running.join().unwrap();
            assert!(waiting.elapsed() < Duration::from_secs(20), "{ran:?}");
            assert_eq!(ran.status, 2, "{ran:?}");
            assert_eq!(ran.out, "origin  incomplete\n");
            assert_eq!(
                ran.err,
                "gitregister: origin: git fetch timed out. Check the connection to the remote, then run the command again.\n"
            );
            assert!(!ran.err.contains(&stall));
            assert_eq!(fs::read(&event).unwrap(), queued);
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
        assert_eq!(pair.kept(), None);
        assert!(one.stored(&session).is_empty());
        let recovered = run_on(&["show", "HEAD"], counted.host());
        assert_eq!((recovered.status, recovered.err.as_str()), (0, ""));
        assert_eq!(recovered.out, answer);
        assert!(one.queued().is_empty());
        assert_eq!(one.stored(&session), [CLAUDE]);
        let ran = run_on(&["fetch", "origin"], counted.host());
        assert_eq!((ran.status, ran.err.as_str()), (0, ""), "{ran:?}");
        assert_eq!(pair.kept(), Some(offered));
        git(one.store(), &["fsck", "--connectivity-only"]);
    }
}
