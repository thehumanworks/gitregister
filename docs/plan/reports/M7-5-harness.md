# M7-5 · Isolate Git configuration and bound remote test programs

## Item 140

The end-to-end harness assigned both Git configuration paths to `/dev/null`.
Git replaces a configuration file by rename. With sufficient permissions a test
could therefore replace a shared device. `git_configuration_writes_stay_in_one_sandbox`
failed at the path assertion before it attempted any write. It passed with a
separate new global file and system file in each fixture, including the actual
`git config --global` write, the unchanged system file and a second sandbox.

## Items 116 and 125

The post-receive hook in `sync::answers` and the stand-in Git in
`sync::meanwhile` both looped forever after the fixture disappeared. Running
their two wait loops against a missing directory reproduced both cases. Each
was stopped and reaped by the test driver after two seconds. There is no
retained process tree for the original four stranded pushes, so attribution
to those specific tests is uncertain.

The shared fixture now stops a hook when its directory is gone. If a test
dies without removing the directory, a maximum of 6,000 sleeps of 50 ms
still bounds the wait. The Rust workers use the existing two-minute bounded
wait helper. The old purge test hooks use this same shell loop. The shell
check of an absent directory, abandoned fixture and ready marker returned
1, 1 and 0 respectively. The regression test replaces sleep with a counter.

These changes leave product time limits and the expected outcomes of
the race tests unchanged. See the integration checklist for suite results.
