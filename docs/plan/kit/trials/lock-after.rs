#![forbid(unsafe_code)]
use std::{
    env,
    fs::{File, TryLockError},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
fn main() {
    let work = env::args().nth(1).unwrap();
    let name = format!("{work}/lock-trial");
    let probe = File::create_new(&name).unwrap();
    let path = env::args().nth(2).unwrap();
    for binary in [path.as_str(), "true"] {
        let mut slow = 0;
        let mut worst = Duration::ZERO;
        let mut command = Command::new(binary);
        command
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        for _ in 0..12_000 {
            let held = File::open(&name).unwrap();
            held.try_lock().unwrap();
            let mut child = command.spawn().unwrap();
            drop(held);
            let start = Instant::now();
            let mut busy = false;
            loop {
                match probe.try_lock() {
                    Ok(()) => break,
                    Err(TryLockError::WouldBlock) => busy = true,
                    Err(err) => panic!("lock failure: {err:?}"),
                }
                assert!(start.elapsed() < Duration::from_secs(5));
            }
            if busy {
                slow += 1;
                worst = worst.max(start.elapsed());
            }
            probe.unlock().unwrap();
            assert!(child.wait().unwrap().success());
        }
        println!("{binary}: {slow} of 12,000 busy. Longest wait {worst:?}");
    }
    std::fs::remove_file(name).unwrap();
}
