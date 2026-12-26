"""Choose the Simplex native matrix from the GitHub event and local Git history."""

import json
import os
from pathlib import Path
import re
import subprocess


LINUX = "ubuntu-latest"
WINDOWS = "windows-latest"
MACOS = "macos-latest"
AUTOMATIC = [LINUX, WINDOWS]
ALL = [*AUTOMATIC, MACOS]
LABELS = {"ci:windows": {WINDOWS}, "ci:macos": {MACOS}, "ci:full": set(ALL)}

# SKILL.md is compiled into the CLI. Unknown paths also get native coverage.
RESEARCH = {
    "docs/", "experiments/", "feedback/", "observer/",
    "AGENTS.md", "LICENSE", "NEXT.md", "README.md", "REVIEW.md",
    "project.json", "work.json", "check_reader.py", "loop.py", "observe.py",
    "project.py", "test_loop.py", "test_observe.py", "test_project.py",
}
CROSS_PLATFORM = {
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "build.rs",
    "src/config.rs", "src/install.rs", "tests/operations.py",
}


def diff(revisions, *options):
    return subprocess.check_output([
        "git", "diff", "--no-renames", "--no-ext-diff", "--no-color", *options,
        revisions, "--", ".", *(f":(top,exclude){path}" for path in sorted(RESEARCH)),
    ])


def needs_windows(patch):
    # Include removals but not context, hunk headers or filenames.
    for line in patch.splitlines():
        if not line.startswith((b"+", b"-")) or line.startswith((b"+++ ", b"--- ")):
            continue
        if re.search(rb"\b(windows|win32|win64|windows_sys|msvcrt|winreg)\b", line, re.I):
            return True
        # A Darwin-only platform test needn't add Windows either.
        if not re.search(rb"\b(macos|darwin)\b", line, re.I) and re.search(
            rb"\b(unix|std::os::|os\.name|sys\.platform|platform\.system)\b", line
        ):
            return True
    return False


def platforms(event, payload):
    selected = set()
    if event == "workflow_dispatch":
        return ALL
    if event == "push":
        if payload["forced"] or payload["created"]:
            return AUTOMATIC
        revisions = f'{payload["before"]}..{payload["after"]}'
    elif event == "merge_group":
        group = payload["merge_group"]
        revisions = f'{group["base_sha"]}..{group["head_sha"]}'
    elif event == "pull_request":
        pr = payload["pull_request"]
        revisions = f'{pr["base"]["sha"]}...{pr["head"]["sha"]}'
        for label in pr["labels"]:
            selected.update(LABELS.get(label["name"].lower(), ()))
    else:
        raise ValueError(f"Unsupported CI event: {event}")

    names = diff(revisions, "--name-only", "-z").decode(errors="surrogateescape")
    paths = names.split("\0")[:-1]
    # Only a label or an explicit manual run selects a hosted Mac.
    if paths:
        selected.add(LINUX)
        if event != "pull_request" or any(
            path in CROSS_PLATFORM or path.startswith((".github/", ".cargo/")) for path in paths
        ) or needs_windows(diff(revisions, "--unified=0")):
            selected.add(WINDOWS)
    if selected:
        selected.add(LINUX)
    return [runner for runner in ALL if runner in selected]


if __name__ == "__main__":
    payload = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    matrix = platforms(os.environ["GITHUB_EVENT_NAME"], payload)
    print("Native platforms:", ", ".join(matrix) or "none (research checkpoint only)")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print(f"native={str(bool(matrix)).lower()}", file=output)
        print(f"platforms={json.dumps(matrix)}", file=output)
