"""Exercise the two pipeline examples without credentials or a forge (REQ-FORGE-004)."""

from pathlib import Path
from subprocess import run
from tempfile import TemporaryDirectory

import yaml


def read(name):
    return yaml.load(Path("docs/ci", name).read_text(encoding="utf-8"), Loader=yaml.BaseLoader)


# Use shell builtins only. The Rust parser test checks the actual arguments.
# Here we check order, failures, the selected range and when we would post.
STAND_IN = r"""
git() {
  if [ "$1" != register ]; then exit 64; fi
  printf '%s\n' "$*"
  if [ "$2" = "$fail" ]; then return "$code"; fi
}
"""


def exercise(script, github):
    run(["shellcheck", "-s", "bash", "-S", "warning", "-"], input=script, text=True, check=True)
    for fails, code, calls in [
        ("", 0, 4),
        ("fetch", 2, 1),
        ("verify", 1, 2),
        ("verify", 2, 2),
        ("check", 1, 4),
        ("check", 2, 3),
        ("forge", 2, 4),
    ]:
        for variant in ("normal", "fork" if github else "merged"):
            expected = [
                "register fetch origin",
                "register verify",
                "register check --policy linked --policy transcripts --policy signed --fetch abc..def",
                "register forge comment",
            ][:calls]
            if variant == "fork":
                expected = expected[:3]
            env = {
                "PATH": "/nonexistent",
                "fail": fails,
                "code": str(code),
            }
            if github:
                env.update(BASE_SHA="abc", HEAD_SHA="def", SAME_REPO="false" if variant == "fork" else "true")
            else:
                env.update(CI_MERGE_REQUEST_DIFF_BASE_SHA="abc", CI_COMMIT_SHA="def")
                if variant == "merged":
                    env.update(CI_MERGE_REQUEST_SOURCE_BRANCH_SHA="def", CI_COMMIT_SHA="synthetic")
            with TemporaryDirectory() as temp:
                result = run(["bash", "--noprofile", "--norc", "-c", STAND_IN + script],
                             text=True, capture_output=True, cwd=temp, env=env,
                             executable=BASH, timeout=20)
            status = 0 if fails == "forge" and variant == "fork" else code
            if result.returncode != status or result.stdout.splitlines() != expected:
                raise RuntimeError((variant, fails, code, result, expected))


if __name__ == "__main__":
    from shutil import which

    BASH = which("bash")
    if BASH is None:
        raise RuntimeError("bash is missing")
    run(["actionlint", "-config-file", "scripts/qa/actionlint.yml", "docs/ci/github-actions.yml"], check=True)
    gh = read("github-actions.yml")
    job = gh["jobs"]["register"]
    assert set(gh["on"]) == {"pull_request"}
    assert gh["permissions"] == {"contents": "read", "pull-requests": "write"}
    assert job["concurrency"] == {"group": "gitregister-pr-${{ github.event.pull_request.number }}"}
    checkout, writer = job["steps"]
    assert checkout["with"]["fetch-depth"] == "0"
    assert writer["env"]["SAME_REPO"] == "${{ github.event.pull_request.head.repo.full_name == github.repository }}"
    exercise(writer["run"], True)
    gl = read("gitlab-ci.yml")["gitregister"]
    assert gl["resource_group"] == "gitregister-mr-$CI_MERGE_REQUEST_IID"
    assert gl["interruptible"] == "false" and gl["variables"]["GIT_DEPTH"] == "0"
    assert gl["rules"] == [{"if": '$CI_PIPELINE_SOURCE == "merge_request_event" && '
                            '$CI_PROJECT_ID == $CI_MERGE_REQUEST_PROJECT_ID && '
                            '$CI_MERGE_REQUEST_SOURCE_PROJECT_ID == $CI_PROJECT_ID'}]
    script, = gl["script"]
    exercise(script, False)
    print("Two pipeline definitions and 28 job outcomes checked.")
