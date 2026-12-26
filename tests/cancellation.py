"""Negative controls for the installed launcher test. Run after a release build."""

from pathlib import Path
import subprocess
import sys
import tempfile

from operations import binary, cancel_blocked_writer, client


def exercise(home):
    release = binary("release")
    launcher = Path(client(home, release)("install")["bin"]) / release.name
    run = client(home, launcher)
    project = run("project", "create", "cancellation")["id"]

    def check(expected_failure=None, **control):
        try:
            cancel_blocked_writer(home, launcher, project, **control)
        except AssertionError as error:
            if not expected_failure or expected_failure not in str(error):
                raise
        else:
            assert not expected_failure, f"missed {expected_failure}"

    check()
    # Keep the lock and deliberately omit the stop. A failed write also
    # leaves stdout empty and the store unchanged.
    check("expected cancellation", stop=lambda pid, code: None)
    assert b"database is locked" in (home / "blocked-writer.log").read_bytes()
    assert not run("--project", project, "inbox")["receipts"]

    # Terminate a stand-in launcher which does not bind its child's lifetime.
    def unbound(command, **options):
        wrapper = "import subprocess, sys; sys.exit(subprocess.call(sys.argv[1:]))"
        return subprocess.Popen([sys.executable, "-c", wrapper, *command], **options)

    check("a writer survived cancellation", start=unbound)
    assert len(run("--project", project, "inbox")["receipts"]) == 1


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as temp:
        exercise(Path(temp))
    print("Rejected an expired writer and a surviving writer")
