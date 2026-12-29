//! A Git that lives beyond the command that started it. Give it a real process number on this machine.
//! A second Git, of either supported version, must recognise its file without help from gitregister.

use super::*;
use crate::import::EXAMPLE;
use crate::processes::Counted;
use std::time::{Duration, Instant};

// REQ-STORE-007, D94. An import that starts after the collector must not leave even a single object.
// model: Store.RefsNameWhatIsThere
// model: Store.GcPidIsLeftToGit
// model: Store.NoTwoGcAtOnce
#[test]
fn a_git_held_at_the_prune_keeps_other_writers_out() {
    for program in gits() {
        let two = Two::with_session("all", program.clone());
        let one = &two.a;
        stays_open(&two, one, &["purge", SESSION]);
        one.put(EXAMPLE);
        let counted = Counted::new(one, &program);
        let pid = format!("{}/gc.pid", one.store());
        let wait = one.dir.at("working");
        let release = one.dir.at("released");
        let lock = format!("{}/refs/register/ledger.lock", one.store());
        let script = format!(
            r#"#!/bin/sh
for arg do
    if [ "$arg" = --prune=now ]; then
        printf '%s %s' "$$" "$(hostname)" >'{pid}' || exit 1
        : >'{wait}'
        i=0
        while [ ! -e '{release}' ] && [ "$i" -lt 1200 ]; do
            i=$((i+1))
            sleep 0.1
        done
        exit 137
    fi
done
exec '{}' "$@"
"#,
            program.display()
        );
        fs::write(one.dir.at("counted/git"), script).unwrap();
        std::thread::scope(|scope| {
            let running = scope.spawn(|| {
                let mut repair = Disturbed::on(counted.host());
                repair.without_locks = true;
                run_on(&ALONE, &mut repair)
            });
            let end = Instant::now() + crate::PATIENCE;
            while !fs::exists(&wait).unwrap() && !running.is_finished() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
            let entered = fs::exists(&wait).unwrap() && fs::exists(&lock).unwrap();
            let before = crate::everything(&one.store());
            let mut importer = Disturbed::new(&one.code);
            importer.without_locks = true;
            let ran = one.import_with(&mut importer);
            let mut other = Disturbed::new(&one.code);
            other.without_locks = true;
            let second = run_on(&ALONE, &mut other);
            let after = crate::everything(&one.store());
            fs::write(&release, b"").unwrap();
            let interrupted = running.join().unwrap();
            assert!(entered, "{interrupted:?}");
            assert_eq!(ran.status, 2, "{ran:?}");
            assert!(ran.err.contains(NEXT), "{ran:?}");
            assert_eq!(second.status, 2, "{second:?}");
            assert!(second.out.contains("gc.pid"), "{second:?}");
            assert_eq!(before, after);
            assert_eq!(interrupted.status, 2);
        });
        assert!(one.is_open_here());
        assert!(fs::exists(&pid).unwrap());
        let mut again = two.without_locks(one);
        let ran = run_on(&ALONE, &mut again);
        assert_eq!(ran.status, 0, "{ran:?}");
        let gcs: Vec<_> = again
            .git
            .iter()
            .filter(|git| git.contains(" gc "))
            .collect();
        assert!(
            gcs.first().is_some_and(|git| git.contains("--prune=never")),
            "{gcs:?}"
        );
        assert!(gcs.iter().any(|git| git.contains("--prune=now")));
        assert!(!fs::exists(pid).unwrap());
        assert!(!fs::exists(lock).unwrap());
        one.is_rid();
        assert_eq!(one.import_with(&mut two.without_locks(one)).status, 0);
        assert_eq!(one.transcripts(), [EXAMPLE]);
        git(one.store(), &["fsck", "--connectivity-only"]);
    }
}
