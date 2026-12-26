"""Exercise native builds and recover a synthetic project in a clean store."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from copy import deepcopy
from hashlib import sha256
import json
import os
from pathlib import Path
import shlex
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid

import corrections
import reconsider
import withdrawal


def binary(profile):
    metadata = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"])
    name = "simplex.exe" if os.name == "nt" else "simplex"
    return Path(json.loads(metadata)["target_directory"]) / profile / name


def client(home, exe, backend="local", password=None):
    env = dict(os.environ, SIMPLEX_HOME=str(home), SIMPLEX_BACKEND=backend)
    env.pop("SIMPLEX_PROJECT", None)
    env.pop("SIMPLEX_RUN", None)
    if password is not None:
        env["SIMPLEX_PG_PASSWORD"] = password

    def run(*args, error=None, measure=None):
        p = subprocess.run([exe, *args], env=env, cwd=home, capture_output=True, timeout=45)
        if password and password.encode() in p.stdout + p.stderr:
            raise AssertionError("synthetic PostgreSQL credential exposed")
        if error:
            assert p.returncode and not p.stdout and error.encode() in p.stderr, (args, p.stderr)
            return
        assert p.returncode == 0, (args, p.stderr)
        if measure is not None:
            measure(len(p.stdout))
        return json.loads(p.stdout)

    return run


def dual_commands(home, release, debug):
    primary = release.with_name("commonbasis" + release.suffix)
    new = client(home, primary)
    # An existing standalone executable at the requested path is not ours.
    folder = home / "simplex-install" / "bin"
    folder.mkdir(parents=True)
    alias = folder / primary.name
    alias.write_bytes(b"unrelated")
    new("install", error="unrecognized commonbasis launcher")
    assert alias.read_bytes() == b"unrelated" and not (folder.parent / "selection.json").exists()
    alias.unlink()
    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(lambda _: new("install"), range(2)))
    first, repeat = sorted(results, key=lambda r: r["changed"], reverse=True)
    assert first["changed"] and repeat == {**first, "changed": False}
    assert Path(first["bin"]).samefile(folder)
    legacy = client(home, folder / release.name)
    current = client(home, alias)
    assert legacy("version") == current("version")
    assert current("version")["install"] == first["selection"]
    assert not current("install")["changed"]
    project = current("project", "create", "cross-name")["id"]
    args = ["--project", project]
    receipt = current(*args, "note", "Keep the original locator.", "--source", "old/project")
    assert legacy(*args, "note", "Keep the original locator.", "--source", "old/project",
                  "--request", receipt["request"]) == receipt
    legacy(*args, "note", "Keep the original locator.", "--source", "new/project",
           "--request", receipt["request"], error="request_conflict")
    # Replace the entry rather than truncating a recently run Windows image.
    alias.rename(folder / "saved-launcher")
    alias.write_bytes(b"damaged")
    legacy("install", error="move it aside")
    assert alias.read_bytes() == b"damaged"
    alias.unlink()
    # As after interruption between checksum publication and launcher creation.
    repaired = legacy("install")
    assert repaired["changed"] and repaired["selection"] == first["selection"]
    assert Path(repaired["bin"]).samefile(folder)
    legacy("upgrade", "--from", debug)
    assert current("version") == legacy("version")
    later = current(*args, "note", "Check the rollback.")
    current("rollback")
    assert current("version")["build"] == first["selection"]["current"]
    for run in (legacy, current):
        assert run(*args, "receipt", receipt["receipt"]) == receipt
        assert run(*args, "receipt", "--request", later["request"]) == later


def interrupt_probe(home, launcher, selector):
    candidate = home / "stalled-probe"
    fixture = Path(__file__).parent / "fixtures" / "stalled_probe.rs"
    subprocess.run(["rustc", fixture, "-o", candidate], check=True, timeout=60)
    before = selector.read_bytes()
    for sig in (signal.SIGINT, signal.SIGTERM):
        marker = home / f"probe-{sig.name}"
        env = dict(os.environ, SIMPLEX_HOME=str(home), SIMPLEX_TEST_PROBE_PID=str(marker))
        switch = subprocess.Popen([launcher, "upgrade", "--from", candidate], cwd=home,
                                  env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            deadline = time.monotonic() + 10
            while not marker.exists() or not marker.stat().st_size:
                if switch.poll() is not None or time.monotonic() >= deadline:
                    raise AssertionError("probe did not start")
                time.sleep(0.025)
            pid = int(marker.read_text(encoding="ascii"))
            switch.send_signal(sig)
            out, err = switch.communicate(timeout=5)
            assert switch.returncode and not out and b"installation interrupted" in err, err
            assert selector.read_bytes() == before
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                continue
            raise AssertionError(f"probe {pid} survived {sig.name}")
        finally:
            if switch.poll() is None:
                switch.kill()
                switch.wait(timeout=5)


def interrupt_entra(home, exe):
    import fcntl

    tools = home / "fake tools"
    tools.mkdir()
    provider = tools / "az"
    provider.write_text(f"""#!/bin/sh
exec {shlex.quote(sys.executable)} -c '
import fcntl, os, time
if os.fork() == 0:
    with open("helper.lock", "w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        with open("ready", "w") as marker:
            marker.write(str(os.getppid()))
        time.sleep(30)
else:
    os.wait()
'
""", encoding="utf-8")
    provider.chmod(0o700)
    env = dict(PATH=str(tools), SIMPLEX_HOME=str(home), AZURE_CONFIG_DIR=str(home / "unused"))
    subprocess.run([exe, "backend", "add", "test", "--postgres", "postgresql://user@localhost/db",
                    "--entra"], env=env, cwd=home, check=True, stdout=subprocess.DEVNULL, timeout=10)
    marker = home / "ready"
    for sig in (signal.SIGINT, signal.SIGTERM):
        marker.unlink(missing_ok=True)
        client = subprocess.Popen([exe, "--backend", "test", "project", "show", "example"],
                                  env=env, cwd=home, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            deadline = time.monotonic() + 10
            while not marker.exists() or not marker.stat().st_size:
                if client.poll() is not None or time.monotonic() >= deadline:
                    raise AssertionError("synthetic Azure CLI did not start")
                time.sleep(0.025)
            pid = int(marker.read_text(encoding="ascii"))
            client.send_signal(sig)
            out, err = client.communicate(timeout=5)
            assert client.returncode and not out and b"Azure CLI request interrupted" in err
            with (home / "helper.lock").open() as lock:
                deadline = time.monotonic() + 2
                while True:
                    try:
                        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        break
                    except BlockingIOError:
                        if time.monotonic() >= deadline:
                            raise AssertionError(f"Azure CLI helper survived {sig.name}")
                        time.sleep(0.025)
            try:
                os.kill(pid, 0)
            except ProcessLookupError:
                continue
            raise AssertionError(f"Azure CLI survived {sig.name}")
        finally:
            if client.poll() is None:
                client.kill()
                client.wait(timeout=5)


def installation(home, release, debug):
    if os.name != "nt":
        original_mode = home.stat().st_mode
        private = home / "fresh"
        env = dict(os.environ, SIMPLEX_HOME=str(private))
        subprocess.run([release, "install"], cwd=home, env=env, check=True,
                       stdout=subprocess.DEVNULL, timeout=45, umask=0o022)
        assert home.stat().st_mode == original_mode
        for path in [private, *private.rglob("*")]:
            if path.is_dir():
                assert path.stat().st_mode & 0o777 == 0o700, path
    run = client(home, release)
    first = run("install")
    launcher = Path(first["bin"]) / release.name
    assert Path(shutil.which("simplex", path=first["bin"])).samefile(launcher)
    installed = client(home, launcher)
    primary = launcher.with_name("commonbasis" + release.suffix)
    alternate = client(home, primary)
    assert Path(shutil.which("commonbasis", path=first["bin"])).samefile(primary)
    assert alternate("version") == installed("version")
    a, b = [sha256(path.read_bytes()).hexdigest() for path in (release, debug)]
    assert a != b and installed("version")["build"] == a

    def require_keychain(invoke):
        # Reject the local store before creation. Do not open a real Keychain.
        invoke("--unattended-keychain", "project", "create", "wrong-store",
               error="requires a macOS Keychain profile")
        invoke("backend", "forget-credential", "lab", "--unattended-keychain",
               error="for store connections")

    require_keychain(run)
    require_keychain(installed)
    assert not run("install")["changed"]
    # Simulate interruption after staging the launcher but before selection.
    (launcher.parent.parent / "selection.json").unlink()
    installed("version", error="missing installation selection")
    if os.name != "nt":
        launcher.chmod(0o600)
        run("install", error="move it aside")
        launcher.chmod(0o700)
    assert run("install")["selection"] == first["selection"]
    installed("rollback", error="no previous build")
    only = launcher.parent.parent / "versions" / a / release.name
    only.unlink()
    assert run("install")["changed"] and installed("version")["build"] == a
    only.write_bytes(b"damaged")
    assert run("install")["changed"] and installed("version")["build"] == a
    if os.name != "nt":
        only.chmod(0o600)
        run("upgrade", "--from", debug, error="matching trusted standalone")
        assert run("install")["changed"] and installed("version")["build"] == a
        only.unlink()
        only.symlink_to(home / "missing-target")
        assert run("install")["changed"] and not only.is_symlink()
        assert installed("version")["build"] == a
    invalid = home / "invalid"
    invalid.write_bytes(b"not a program")
    selector = launcher.parent.parent / "selection.json"
    if os.name != "nt":
        interrupt_probe(home, launcher, selector)
        with tempfile.TemporaryDirectory(prefix="simplex-interrupt-") as tmp:
            interrupt_entra(Path(tmp), launcher)
    before = selector.read_bytes()
    installed("upgrade", "--from", invalid, error="cannot run staged")
    assert selector.read_bytes() == before
    assert not (launcher.parent.parent / "versions" / sha256(invalid.read_bytes()).hexdigest()).exists()
    assert installed("version")["build"] == a
    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(lambda _: installed("upgrade", "--from", debug), range(2)))
    assert sorted(r["changed"] for r in results) == [False, True]
    info = installed("version")
    assert info["build"] == info["install"]["current"] == b
    assert info["install"]["previous"] == a
    assert alternate("version") == info
    # Model an existing single-launcher home after the old client upgraded.
    primary.rename(home / "original-commonbasis")
    (launcher.parent.parent / "commonbasis-launcher.sha256").unlink()
    selection = selector.read_bytes()
    assert installed("install")["changed"]
    assert selector.read_bytes() == selection
    assert alternate("version") == info
    assert not installed("install")["changed"]
    require_keychain(installed)
    standalone = launcher.with_name("simplex-debug" + release.suffix)
    shutil.copy2(release, standalone)
    standalone_info = client(home, standalone)("version")
    assert standalone_info["build"] == a and standalone_info["install"] is None
    launcher.write_bytes(b"damaged")
    run("install", error="move any damaged launcher aside")
    assert launcher.read_bytes() == b"damaged"
    launcher.unlink()
    assert run("install")["selection"] == info["install"]
    assert installed("version") == info
    if os.name == "nt":
        for spelling in (launcher.with_name("SIMPLEX.EXE"), home / "Simplex-Install" / "BIN" / "Simplex.exe"):
            assert client(home, spelling)("version")["build"] == b
    else:
        alias = home / "shortcut"
        alias.symlink_to(launcher)
        assert client(home, alias)("version") == info
    assert sha256(launcher.read_bytes()).hexdigest() == a
    assert not (home / "simplex.sqlite").exists()
    alternate("rollback")
    assert installed("version")["build"] == a
    assert alternate("version") == installed("version")
    installed("upgrade", "--from", debug)
    selected = launcher.parent.parent / "versions" / b / release.name
    selected.unlink()
    launcher.unlink()
    run("install", error="launcher restored but selected build unavailable")
    installed("version", error="selected build unavailable")
    alternate("--backend", "local", "rollback")
    assert installed("version")["build"] == a
    installed("upgrade", "--from", debug)
    selected.write_bytes(b"damaged")
    installed("version", error="selected build unavailable")
    installed("rollback")
    installed("upgrade", "--from", debug)
    assert installed("version")["build"] == b
    installed("rollback")
    require_keychain(installed)
    assert not (home / "simplex.sqlite").exists()
    return launcher


def seed(run, home, claims=2):
    """A proof and its consumer, then a late challenge hidden by a newer thread."""
    assert claims >= 2
    project = run("project", "create", "restore-case")["id"]
    args = ["--project", project]
    change = home / "review.json"

    receipts = []

    def submit(*fields):
        result = run(*args, "note", *fields)
        # The CLI adds format to the outer response only. Nested receipts omit it.
        version = result.pop("format")
        assert version == 1
        receipts.append(result)
        return result["receipt"]

    def publish(base, claim, receipt, source, revision, passage):
        candidate = {
            "project": project, "base": base, "claim": claim,
            "inputs": [{"receipt": receipt, "disposition": "incorporated", "reason": "Matches record"}],
            "evidence": [{"source": source, "revision": revision, "passage": passage,
                          "sha256": sha256(passage.encode()).hexdigest()}],
            "reason": "Read the record", "holds": claim["text"],
            "unknown": "Fresh binary?", "next": "Verify the executable",
        }
        change.write_text(json.dumps(candidate), encoding="utf-8")
        preview = run(*args, "preview", change)
        assert preview["candidate"] == candidate and not preview["challenges"]
        result = run(*args, "publish", change, "--digest", preview["digest"])
        assert result["revision"] == base + 1

    source = home / "results.txt"
    data = b"warm passed\r\ncold passed"
    source.write_bytes(data)
    note = submit("Two checks passed.", "--source", "results", "--revision", "8", "--retain", source)
    source.unlink()
    publish(0, {"id": "run", "text": "Two checks passed.", "scope": "build 8", "kind": "proof"},
            note, "results", "8", data.decode())

    work = "Use both build 8 results for the handoff."
    plan = submit(work, "--source", "plan", "--revision", "2")
    publish(1, {"id": "handoff", "text": work, "scope": "build 8", "kind": "work", "owner": "release",
                "links": [{"kind": "depends_on", "target": "run", "revision": 1,
                           "reason": "The handoff relies on both checks."}]},
            plan, "plan", "2", work)
    for i in range(2, claims):
        text = f"Archive {i} checked."
        other = submit(text, "--source", "archive", "--revision", str(i))
        publish(i, {"id": f"archive-{i}", "text": text, "scope": "inventory"},
                other, "archive", str(i), text)
    change.unlink()

    before = run(*args, "view", "--limit", "1")
    submit("Warm build was cached.", "--challenges", note, "--basis", before["pin"])
    submit("Printer queue is empty.")
    return project, before, receipts


def snapshot(run, project, before, receipts):
    """Check semantics as well as equality across migration and recovery."""
    def read(*args):
        return run("--project", project, *args)

    receipt = receipts[0]["receipt"]
    challenge, separate = receipts[-2:]
    old = read("view", "--at", before["pin"], "--limit", "1")
    assert old == before and not old["claims"]["run"]["challenges"]
    page = read("view", "--limit", "1")
    assert page["revision"] == old["revision"] and page["pin"] != old["pin"]
    assert page["threads"] == [{"original": separate, "replies": []}]
    assert page["unlinked_pending"] == 1 and page["next_cursor"]
    assert page["claims"]["run"]["challenges"] == [challenge]
    assert not page["claims"]["handoff"]["challenges"]
    older = read("view", "--cursor", page["next_cursor"])
    assert older["pin"] == page["pin"]
    assert older["threads"][0]["original"]["receipt"] == receipt
    assert older["threads"][0]["replies"] == [challenge]
    assert read("inbox", "--after", str(old["through"]))["receipts"] == [challenge, separate]
    assert not read("find", "Printer", "--at", page["pin"])["ids"]
    # An old, changed receipt can fall outside both displayed thread pages.
    batch = read("inbox", "--limit", "2")
    index = 0
    while True:
        assert batch["through"] == page["through"]
        records = batch["receipts"]
        assert records and records == receipts[index:index + len(records)], f"receipt mismatch at {index}"
        index += len(records)
        if not batch["next_cursor"]:
            break
        batch = read("inbox", "--cursor", batch["next_cursor"])
    assert index == len(receipts)
    match = read("find", "--source", "results", "--at", page["pin"])
    assert match["ids"] == ["run"]
    trace = read("trace", "run", "--at", match["pin"])
    assert trace["records"]["run"]["challenges"] == [challenge]
    assert trace["incoming"][0]["from"] == "handoff"
    assert not trace["incoming"][0]["target_changed"]
    evidence = read("evidence", receipt, "--at", old["pin"])
    assert evidence["content"] == "warm passed\r\ncold passed"
    return {"project": run("project", "show", project), "view": page, "prior": old,
            "continued": older, "trace": trace, "history": read("history"), "evidence": evidence}


def cancel_blocked_writer(home, launcher, project, *, start=subprocess.Popen, stop=os.kill):
    env = dict(os.environ, SIMPLEX_HOME=str(home), SIMPLEX_BACKEND="local")
    log = home / "blocked-writer.log"
    with closing(sqlite3.connect(home / "simplex.sqlite")) as db, log.open("wb") as stderr:
        db.execute("BEGIN IMMEDIATE")
        request = str(uuid.uuid4())
        announcement = f"project={project} request={request}".encode()
        writer = start([launcher, "--project", project, "note", "Blocked write", "--request", request],
                       env=env, stdout=subprocess.PIPE, stderr=stderr)
        with closing(writer.stdout):
            try:
                deadline = time.monotonic() + 20
                while not log.read_bytes().endswith(b"\n"):
                    if writer.poll() is not None or time.monotonic() >= deadline:
                        raise AssertionError(f"Missing request announcement: {log.read_bytes()!r}")
                    time.sleep(0.025)
                assert log.read_bytes().splitlines() == [announcement], log.read_bytes()
                assert writer.poll() is None, "writer exited before cancellation"
                # On Windows os.kill sets the exit code. Use a distinctive value
                # because Popen.terminate() and a SQLite error both give 1.
                expected = 73 if os.name == "nt" else -signal.SIGTERM
                stop(writer.pid, abs(expected))
                status = writer.wait(timeout=10)
            finally:
                if writer.poll() is None:
                    writer.kill()
                    writer.wait(timeout=10)
            db.rollback()
            output, _ = writer.communicate(timeout=10)
            assert not output, "a writer survived cancellation of the launcher"
            assert status == expected, f"expected cancellation {expected}, got {status}: {log.read_bytes()!r}"
            assert log.read_bytes().splitlines() == [announcement], log.read_bytes()


def check_destination(home, original, restored, keys, expected):
    """A restore has the same UUID, history, inputs and valid preview digest."""
    project = keys[0]
    args = ["--project", project]
    trusted = original(*args, "destination")
    guard = ["--expect-destination", trusted["destination"]]
    copy = restored(*args, "destination")
    assert copy["project"] == trusted["project"] == project
    assert copy["destination"] != trusted["destination"]
    assert original(*args, *guard, "project", "show") == expected["project"]
    for command, options in [("changes", ["--limit", "1"]),
                             ("history", ["--limit", "1"]),
                             ("inbox", ["--at", expected["view"]["pin"], "--limit", "1"])]:
        cursor = original(*args, *guard, command, *options)["next_cursor"]
        restored(*args, *guard, command, "--cursor", cursor, error="destination_mismatch")
    change = expected["history"]["revisions"][0]["change"].copy()
    change["base"] = expected["view"]["revision"]
    path = home / "guard.json"
    path.write_text(json.dumps(change), encoding="utf-8")
    digest = original(*args, *guard, "preview", path)["digest"]
    assert restored(*args, "preview", path)["digest"] == digest
    for command in (["note", "Wrong copy"], ["preview", path], ["publish", path, "--digest", digest]):
        restored(*args, *guard, *command, error="destination_mismatch")
    assert snapshot(restored, *keys) == expected
    other = original("project", "create", "different-project")["id"]
    original("--project", other, *guard, "note", "Wrong project", error="destination_mismatch")
    assert original("project", "show", other)["last_event"] == 0


def reviewed_set(home, run, restored, keys, expected, interrupt):
    """Review a proof and its consumer. Each invocation starts a fresh client."""
    project = keys[0]
    args = ["--project", project]
    token = run(*args, "destination")["destination"]
    guard = [*args, "--expect-destination", token]
    copy = [*args, "--expect-destination", restored(*args, "destination")["destination"]]
    path = home / "set.json"
    changes = [deepcopy(r["change"]) for r in expected["history"]["revisions"]]
    proof, work = changes
    proof["base"], work["base"] = 2, 3
    proof["inputs"] = [{"receipt": keys[2][2]["receipt"], "disposition": "incorporated",
                        "reason": "Only a cold run proves the new build."}]
    proof["claim"]["text"] = "Only the cold result is current."
    proof["evidence"][0].update(passage="cold passed", sha256="auto")
    work["claim"]["links"][0]["revision"] = 3
    work["claim"]["text"] = "Rebuild before reporting the warm result."
    work["inputs"][0]["part"] = "build 8"

    def save(items):
        path.write_text(json.dumps(items), encoding="utf-8")

    save(changes)
    run(*args, "preview-set", path, error="require --expect-destination")
    preview = run(*guard, "preview-set", path)
    assert run(*guard, "view", "--limit", "1") == expected["view"]
    assert preview["changes"][0]["candidate"]["evidence"][0]["sha256"] == sha256(b"cold passed").hexdigest()
    assert preview["changes"][1]["candidate"] == work
    publish = ["publish-set", path, "--digest", preview["digest"]]
    run(*args, *publish, error="require --expect-destination")
    restored(*guard, *publish, error="destination_mismatch")
    restored(*copy, *publish, error="review_changed")
    assert restored(*copy, "view", "--limit", "1") == expected["view"]

    # A member key used outside the set must never look like a completed set.
    other = restored(*copy, "preview-set", path)
    single = home / "single.json"
    single.write_text(json.dumps(proof), encoding="utf-8")
    restored(*copy, "publish", single, "--digest", other["changes"][0]["digest"],
             "--request", other["requests"][0])
    restored(*copy, "publish-set", path, "--digest", other["digest"], error="request_conflict")
    assert restored(*copy, "view")["revision"] == 3

    save([])
    run(*guard, "preview-set", path, error="1 to 64")
    save([proof, proof])
    run(*guard, "preview-set", path, error="only once")
    save([work, proof])
    run(*guard, "preview-set", path, error="stale_base")
    altered = deepcopy(changes)
    altered[1]["claim"]["links"][0]["target"] = "not-run"
    save(altered)
    run(*guard, "preview-set", path, error="does not identify")
    altered[1]["claim"]["links"][0]["revision"] = 4
    save(altered)
    run(*guard, "preview-set", path, error="unknown link revision")
    altered = deepcopy(changes)
    altered[0]["evidence"][0]["passage"] += " edited"
    save(altered)
    run(*guard, *publish, error="review_changed")
    save(changes)
    late = run(*guard, "note", "Check the new plan.", "--corrects", work["inputs"][0]["receipt"])
    run(*guard, *publish, error="review_changed")
    assert run(*guard, "history") == expected["history"]
    reviewed = run(*guard, "preview-set", path)
    assert reviewed["changes"][1]["challenges"][0]["receipt"] == late["receipt"]
    publish[-1] = reviewed["digest"]
    separate = run(*guard, "note", "Unrelated delivery.")
    before = run(*guard, "view")
    assert run(*guard, "preview-set", path)["digest"] == reviewed["digest"]
    interrupt(True)
    try:
        run(*guard, *publish, error="interrupted second revision")
    finally:
        interrupt(False)
    assert run(*guard, "view") == before
    assert run(*guard, "history") == expected["history"]

    with ThreadPoolExecutor(2) as pool:
        result, retry = pool.map(lambda _: run(*guard, *publish), range(2))
    assert result == retry and result["destination"] == token and result["digest"] == reviewed["digest"]
    revisions = result["revisions"]
    assert [r["request"] for r in revisions] == reviewed["requests"]
    assert [r["revision"] for r in revisions] == [3, 4]
    assert [r["event"] for r in revisions] == [separate["event"] + 1, separate["event"] + 2]
    assert [r["change"] for r in revisions] == [p["candidate"] for p in reviewed["changes"]]
    assert run(*guard, "history", "--at", result["pin"])["revisions"] == expected["history"]["revisions"] + revisions
    assert run(*guard, "view", "--at", before["pin"]) == before
    assert not run(*guard, "trace", "handoff", "--at", result["pin"])["outgoing"][0]["target_changed"]
    assert run(*guard, "reports", separate["receipt"])["reports"][0]["coverage"] == "none"
    assert run(*guard, "reports", late["receipt"])["reports"][0]["open_challenges"] == ["handoff"]

    # Lose the response, advance the project and reconstruct the original result.
    proof["base"] = 4
    single.write_text(json.dumps(proof), encoding="utf-8")
    competing = home / "competing.json"
    competing.write_text(json.dumps([proof]), encoding="utf-8")
    prior = run(*guard, "preview-set", competing)
    new = run(*guard, "preview", single)
    run(*guard, "publish", single, "--digest", new["digest"])
    run(*guard, "publish-set", competing, "--digest", prior["digest"], error="stale_base")
    run(*guard, "note", "Later challenge.", "--challenges", work["inputs"][0]["receipt"])
    current = run(*guard, "view")
    assert run(*guard, *publish) == result
    save(altered)
    run(*guard, *publish, error="request_conflict")
    save([reviewed["changes"][0]["candidate"]])
    run(*guard, *publish, error="request_conflict")
    assert run(*guard, "view") == current


def return_after_gap(home, run):
    """Only the last assessed position survives. Every read uses a fresh process."""
    project = run("project", "create", "return")["id"]
    token = run("--project", project, "destination")["destination"]

    def cli(*args, **kwargs):
        return run("--project", project, "--expect-destination", token, *args, **kwargs)

    empty = cli("history", "--limit", "1")
    assert empty["pin"] == cli("view")["pin"] and not empty["revisions"] and not empty["next_cursor"]
    initial = cli("changes")
    assert initial["pin"] == empty["pin"] and initial["read_through"] == initial["through"] == 0
    assert initial["events"] == [] and initial["next_cursor"] is None
    pending = cli("note", "Older question still open.")["receipt"]
    plan = cli("note", "Plan a rollout.")["receipt"]
    proof = cli("note", "Only the old build passed.")["receipt"]
    arrivals_only = cli("history", "--after-revision", "0")
    assert not arrivals_only["revisions"] and arrivals_only["through"] == 3
    assert len(cli("inbox", "--at", arrivals_only["pin"])["receipts"]) == 3
    path = home / "changes.json"

    def change(base, name, text, receipt, target=None):
        claim = {"id": name, "text": text, "scope": "rollout"}
        if target:
            claim["links"] = [{"kind": "depends_on", "target": target, "revision": base,
                               "reason": "Check the tested version."}]
        return dict(project=project, base=base, claim=claim, holds=text, reason="Read source",
                    unknown="Later builds", next="Compare versions",
                    inputs=[dict(receipt=receipt, disposition="incorporated", reason="Checked")],
                    evidence=[dict(source=name, revision=str(base + 1), passage=text, sha256="auto")])

    def publish(item):
        path.write_text(json.dumps(item), encoding="utf-8")
        result = cli("publish", path, "--digest", cli("preview", path)["digest"])
        assert result.pop("format") == 1  # Only top-level responses carry the format.
        return result

    publish(change(0, "plan", "Ship build 7.", plan))
    assessed = cli("view")
    current = change(2, "plan", "Ship build 8.", plan, "proof")
    path.write_text(json.dumps([change(1, "proof", "Tested build 7.", proof, "plan"), current]), encoding="utf-8")
    pair = cli("publish-set", path, "--digest", cli("preview-set", path)["digest"])

    first = cli("history", "--after-revision", str(assessed["revision"]), "--limit", "1")
    pin = first["pin"]
    assert pin == pair["pin"] and first["revision"] == 3 and first["through"] == 6
    assert first["after_revision"] == 1 and first["revisions"] == pair["revisions"][:1]
    inbox = cli("inbox", "--at", pin, "--limit", "1")
    assert inbox["receipts"][0]["receipt"] == pending
    history_cursor, inbox_cursor = first["next_cursor"], inbox["next_cursor"]
    assert history_cursor and inbox_cursor

    # Both an arrival and a reversal occur while the first pages are in hand.
    later = cli("note", "Another check.")
    pause = publish(change(3, "plan", "Pause rollout.", plan))
    current["base"] = 4
    resume = publish(current)
    second = cli("history", "--cursor", history_cursor)
    assert second["pin"] == pin and second["after_revision"] == 2 and not second["next_cursor"]
    assert second["revisions"] == pair["revisions"][1:]
    assert second == cli("history", "--cursor", history_cursor)
    assert cli("history", "--at", pin, "--limit", "3")["next_cursor"] is None
    assert first == cli("history", "--at", pin, "--after-revision", "1", "--limit", "1")
    rest = cli("inbox", "--cursor", inbox_cursor)
    assert rest["pin"] == pin and rest["after"] == 1 and not rest["next_cursor"]
    assert [r["receipt"] for r in rest["receipts"]] == [plan, proof]
    quiet = cli("inbox", "--at", pin, "--after", str(assessed["through"]))
    assert not quiet["receipts"] and quiet["through"] == 6 and quiet["pin"] == pin
    assert [r["event"] for r in first["revisions"] + second["revisions"]] == [5, 6]
    delta = cli("history", "--after-revision", "3")
    assert delta["revisions"] == [pause, resume] and not delta["next_cursor"]
    arrivals = cli("inbox", "--at", delta["pin"], "--after", "6")
    assert [r["receipt"] for r in arrivals["receipts"]] == [later["receipt"]]
    assert [r["event"] for r in arrivals["receipts"] + delta["revisions"]] == [7, 8, 9]

    # A quiet inbox can span an entire publication set. A reversal must
    # survive even when the plan ends with its original wording.
    reviews = cli("changes", "--after", assessed["pin"], "--at", pin)
    assert reviews["events"] == [dict(p, kind="publication") for p in pair["revisions"]]
    assert reviews["read_through"] == 6 and reviews["next_cursor"] is None
    mixed = cli("changes", "--after", pin)
    assert mixed["pin"] == delta["pin"]
    assert mixed["events"] == [dict(arrivals["receipts"][0], kind="receipt"),
                               dict(pause, kind="publication"), dict(resume, kind="publication")]
    assert cli("changes", "--after", mixed["pin"])["events"] == []

    # A quiet return still needs plan@3 -> proof@2 -> plan@1, not just the latest plan.
    assert not cli("history", "--at", pin, "--after-revision", "3")["revisions"]
    link = cli("trace", "plan", "--at", pin)["outgoing"][0]["link"]
    for name, revision in [("proof", 2), ("plan", 1)]:
        assert (link["target"], link["revision"]) == (name, revision)
        item = cli("history", "--at", pin, "--after-revision", str(revision - 1), "--limit", "1")
        cited = item["revisions"][0]["change"]["claim"]
        assert cited["id"] == name and "build 7" in cited["text"]
        if name == "proof":
            link = cited["links"][0]
    assert cli("reports", "--pending", "--at", pin)["reports"][0]["arrival"]["receipt"] == pending

    rev = f"rev:{project}:3"
    assert cli("history", "--at", rev) == cli("history", "--at", pin)
    assert set(cli("history")) == {"format", "project", "revisions"}
    cli("history", "--at", pin, "--after-revision", "4", error="after-revision")
    cli("inbox", "--at", pin, "--after", "7", error="after")
    cli("history", "--limit", "1", "--at", rev, error="expected a view pin")
    cli("inbox", "--at", rev, error="expected a view pin")
    cli("history", "--cursor", inbox_cursor, error="history cursor")
    cli("inbox", "--cursor", history_cursor, error="inbox cursor")
    cli("history", "--cursor", history_cursor, "--after-revision", "1", error="cannot be used")
    cli("inbox", "--cursor", inbox_cursor, "--at", pin, error="cannot be used")
    other = run("project", "create", "other-return")["id"]
    for command, cursor in [("history", history_cursor), ("inbox", inbox_cursor)]:
        run("--project", other, command, "--cursor", cursor, error="different project")
        cli(command, "--cursor", cursor + ":extra", error="invalid")
        cli(command, "--at", f"at:{project}:2:6", "--limit", "1", error="invalid view pin")
        cli(command, "--limit", "501", error="invalid value")

    # From a saved view, interleave a suggestion and a two-member publication.
    # Resume at both kinds of event, including inside the committed set.
    start = mixed["pin"]
    suggestion = cli("relate", proof, "Check rollout", "--topic", "release")
    assert suggestion.pop("format") == 1
    path.write_text(json.dumps([change(5, "proof", "Retest build 8.", proof, "plan"),
                                change(6, "plan", "Ship build 8.", plan, "proof")]), encoding="utf-8")
    published = cli("publish-set", path, "--digest", cli("preview-set", path)["digest"])
    end = published["pin"]
    first = cli("changes", "--after", start, "--limit", "1")
    assert first["events"] == [dict(suggestion, kind="receipt")]
    reply = cli("note", "Only for a cold rollout.", "--challenges", suggestion["receipt"])
    assert reply.pop("format") == 1
    cursor = first["next_cursor"]
    second = cli("changes", "--cursor", cursor, "--limit", "1")
    third = cli("changes", "--cursor", second["next_cursor"], "--limit", "1")
    for page, progress, base in [(first, 10, 5), (second, 11, 5), (third, 12, 6)]:
        assert page["pin"] == end and page["revision"] == 7 and page["through"] == 12
        assert page["after"] == progress - 1 and page["after_revision"] == base
        assert page["read_through"] == progress and page["events"][0]["event"] == progress
    assert second["events"] + third["events"] == [dict(p, kind="publication") for p in published["revisions"]]
    assert third["next_cursor"] is None
    assert cli("changes", "--after", start, "--at", end, "--limit", "1") == first
    assert cli("changes", "--cursor", cursor, "--limit", "1") == second
    assert cli("changes", "--cursor", cursor)["events"] == second["events"] + third["events"]
    fresh = cli("changes", "--after", end)
    assert fresh["events"] == [dict(reply, kind="receipt")] and fresh["revision"] == 7
    assert fresh["pin"] == cli("view")["pin"]
    assert cli("reports", "--pending", "--at", end)["reports"][0]["arrival"]["receipt"] == pending
    run("--project", other, "changes", "--cursor", cursor, error="different project")
    run("--project", other, "changes", "--after", end, error="different project")
    cli("changes", "--cursor", history_cursor, error="changes cursor")
    cli("inbox", "--cursor", cursor, error="inbox cursor")
    cli("changes", "--cursor", cursor + ":extra", error="invalid")
    cli("changes", "--cursor", f"changes:7:12:{end}", error="invalid changes cursor")
    cli("changes", "--cursor", f"changes:6:10:{end}", error="invalid view pin")
    cli("changes", "--after", end, "--at", start, error="inconsistent changes range")
    for option in ("--after", "--at"):
        cli("changes", option, rev, error="expected a view pin")
        cli("changes", option, f"at:{project}:2:6", error="invalid view pin")
        cli("changes", option, end, "--cursor", cursor, error="cannot be used")
    for limit in ("0", "501"):
        cli("changes", "--limit", limit, error="invalid value")


def standalone_maintainer(home, exe, run):
    """Exercise the actual guide, without a checkout, external hash tool or existing reading."""
    guide = subprocess.check_output([exe, "skill", "maintainer"], cwd=home,
                                    env=dict(os.environ, SIMPLEX_HOME=str(home)), timeout=30)
    draft = json.loads(guide.decode().split("```json", 1)[1].split("```", 1)[0])
    project = run("project", "create", "practice")["id"]
    token = run("--project", project, "destination")["destination"]
    args = ["--project", project, "--expect-destination", token]
    note = run(*args, "note", "Retry returned the same order.", "--source", "ci/retry", "--revision", "41")
    before = run(*args, "view")
    draft["project"] = project
    draft["inputs"][0]["receipt"] = note["receipt"]
    assert draft["base"] == before["revision"]
    path = home / "change.json"
    path.write_text(json.dumps(draft), encoding="utf-8")
    sample = run(*args, "preview", path)["candidate"]
    assert sample["evidence"][0]["sha256"] == sha256(b"create: 17\nretry: 17").hexdigest()
    extra = {"source": "worker.log", "revision": "41", "passage": "r\u00e9try\r\n", "sha256": "auto"}
    draft["evidence"].append(extra)
    original = json.dumps(draft)
    path.write_text(original, encoding="utf-8")
    preview = run(*args, "preview", path)
    candidate = preview["candidate"]
    for entry in candidate["evidence"]:
        assert entry["sha256"] == sha256(entry["passage"].encode()).hexdigest()
    assert json.loads(path.read_bytes()) == draft
    publish = [*args, "publish", path, "--digest", preview["digest"], "--request", str(uuid.uuid4())]
    extra["passage"] += "changed"
    path.write_text(json.dumps(draft), encoding="utf-8")
    run(*publish, error="review_changed")
    extra["sha256"] = candidate["evidence"][1]["sha256"]
    path.write_text(json.dumps(draft), encoding="utf-8")
    run(*args, "preview", path, error="evidence digest mismatch")
    assert run(*args, "view") == before
    path.write_text(json.dumps(candidate), encoding="utf-8")
    assert run(*args, "preview", path) == preview
    path.write_text(original, encoding="utf-8")
    published = run(*publish)
    assert published["change"] == candidate and published["revision"] == 1
    assert run(*publish) == published
    assert published.pop("format") == 1
    assert run(*args, "history")["revisions"] == [published]
    assert run(*args, "reports", note["receipt"])["reports"][0]["coverage"] == "whole"
    assert run(*args, "view", "--at", before["pin"]) == before


def local_recovery(home, launcher):
    run = client(home, launcher)
    for command in (["project", "create", "wrong"], ["migrate"]):
        run("--expect-destination", "unverified", *command, error="requires an existing project")
    assert not (home / "simplex.sqlite").exists()
    keys = seed(run, home)
    expected = snapshot(run, *keys)
    cancel_blocked_writer(home, launcher, keys[0])
    assert snapshot(run, *keys) == expected
    path = home / "simplex.sqlite"
    # This disposable seed uses no excerpt inputs, so it also fits schema 3.
    with closing(sqlite3.connect(path)) as db:
        db.executescript("""
            DROP TABLE simplex_claim_part;
            DELETE FROM simplex_schema WHERE version=4;
            CREATE TRIGGER interrupt AFTER INSERT ON simplex_schema WHEN NEW.version=4
            BEGIN SELECT RAISE(ABORT, 'interrupted migration'); END;
        """)
        run("project", "show", keys[0], error="store schema 3")
        run("migrate", error="interrupted migration")
        assert db.execute("SELECT max(version) FROM simplex_schema").fetchone() == (3,)
        assert not db.execute("SELECT 1 FROM sqlite_master WHERE name='simplex_claim_part'").fetchone()
        db.execute("DROP TRIGGER interrupt")
    run("migrate")
    run("migrate")
    assert snapshot(run, *keys) == expected
    restored = home / "restored"
    restored.mkdir()
    with closing(sqlite3.connect(path)) as db, closing(sqlite3.connect(restored / "simplex.sqlite")) as copy:
        db.backup(copy)
    other = client(restored, launcher)
    assert snapshot(other, *keys) == expected
    check_destination(home, run, other, keys, expected)

    def interrupt(enable):
        with closing(sqlite3.connect(path)) as db:
            db.executescript("""
                CREATE TRIGGER interrupt_set AFTER INSERT ON simplex_revision WHEN NEW.revision=4
                BEGIN SELECT RAISE(ABORT, 'interrupted second revision'); END;
            """ if enable else "DROP TRIGGER interrupt_set")

    reviewed_set(home, run, other, keys, expected, interrupt)
    return_after_gap(home, run)
    withdrawal.exercise(home, run)
    corrections.exercise(home, run)
    reconsider.exercise(home, run)
    standalone_maintainer(home, launcher, run)
    with closing(sqlite3.connect(restored / "simplex.sqlite")) as db:
        # Corrupt only the disposable restore. A page must not decode the whole prefix.
        changes = ["--project", keys[0], "changes"]
        valid = other(*changes)
        # reviewed_set published a single member on this copy after the restore.
        assert [e["event"] for e in valid["events"]] == list(range(1, 8))
        # One hole and one cross-stream duplicate preserve the row count.
        db.execute("UPDATE simplex_receipt SET event=4 WHERE event=3")
        db.commit()
        other(*changes, error="inconsistent event sequence")
        db.execute("UPDATE simplex_receipt SET event=3 WHERE event=4")
        # Once a publication exists, even a missing arrival revision is inconsistent.
        for invalid in (0, None):
            db.execute("UPDATE simplex_receipt SET received_under=? WHERE event=3", (invalid,))
            db.commit()
            other(*changes, error="inconsistent receipt revision")
        db.execute("UPDATE simplex_receipt SET received_under=1 WHERE event=3")
        db.execute("UPDATE simplex_receipt SET event=8 WHERE event=6")
        db.commit()
        earlier = expected["view"]["pin"]
        other(*changes, "--after", earlier, "--at", earlier, error="boundary event")
        db.execute("UPDATE simplex_receipt SET event=6 WHERE event=8")
        raw = db.execute("SELECT change_json FROM simplex_revision WHERE revision=2").fetchone()[0]
        bad = dict(json.loads(raw), base=0)
        db.execute("UPDATE simplex_revision SET change_json=? WHERE revision=2", (json.dumps(bad),))
        db.commit()
        other(*changes, error="inconsistent publication")
        db.execute("UPDATE simplex_revision SET change_json=? WHERE revision=2", (raw,))
        db.execute("UPDATE simplex_revision SET change_json='{}' WHERE revision=1")
        db.commit()
        assert other(*changes, "--limit", "1")["events"] == valid["events"][:1]
        assert other(*changes, "--after", f"at:{keys[0]}:1:2")["events"] == valid["events"][2:]
        other(*changes, "--limit", "2", error="missing field")
        args = ["--project", keys[0], "history"]
        assert other(*args, "--after-revision", "1")["revisions"][0]["revision"] == 2
        other(*args, "--limit", "1", error="missing field")
        db.execute("DELETE FROM simplex_revision WHERE revision=2")
        db.commit()
        other(*changes, "--after", f"at:{keys[0]}:1:2", error="missing or duplicate project event")
        other(*args, "--after-revision", "1", error="incomplete reviewed history")
        other(*args, "--after-revision", "2", error="missing history")
        db.execute("INSERT INTO simplex_schema VALUES(5,'future')")
        db.commit()
    other("project", "show", keys[0], error="found 5")
    assert other("version")["schema"] == 4
    print("Verified native switches, migration recovery and SQLite restore")


def postgres_recovery(container, url, ca, password):
    exe = binary("debug")
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        setup = client(home, exe)
        setup("backend", "add", "original", "--postgres", url, "--ca-cert", ca)
        setup("backend", "add", "restored", "--postgres", url.rsplit("/", 1)[0] + "/restored", "--ca-cert", ca)
        original = client(home, exe, "original", password)
        restored = client(home, exe, "restored", password)
        keys = seed(original, home)
        expected = snapshot(original, *keys)
        subprocess.run(["docker", "exec", container, "sh", "-ec", """
            pg_dump -U postgres -Fc -f /tmp/project.dump postgres
            createdb -U postgres restored
            pg_restore --exit-on-error -U postgres -d restored /tmp/project.dump
        """], check=True)
        assert snapshot(restored, *keys) == expected
        check_destination(home, original, restored, keys, expected)
        setup("backend", "add", "alias", "--postgres", url, "--ca-cert", ca)
        alias = client(home, exe, "alias", password)
        args = ["--project", keys[0], "destination"]
        assert original(*args) == alias(*args)

        def interrupt(enable):
            sql = """
                CREATE FUNCTION interrupt_set() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN RAISE EXCEPTION 'interrupted second revision'; END $$;
                CREATE TRIGGER interrupt_set AFTER INSERT ON simplex_revision
                FOR EACH ROW WHEN (NEW.revision=4) EXECUTE FUNCTION interrupt_set();
            """ if enable else "DROP TRIGGER interrupt_set ON simplex_revision; DROP FUNCTION interrupt_set()"
            subprocess.run(["docker", "exec", container, "psql", "-U", "postgres", "-v", "ON_ERROR_STOP=1",
                            "-c", sql], check=True, stdout=subprocess.DEVNULL)

        reviewed_set(home, original, restored, keys, expected, interrupt)
        return_after_gap(home, original)
        withdrawal.exercise(home, original)
        corrections.exercise(home, original)
        reconsider.exercise(home, original)
        standalone_maintainer(home, exe, original)
    print("Verified PostgreSQL restore over TLS")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="simplex test ") as temp:
        root = Path(temp)
        release, debug = binary("release"), binary("debug")
        dual_commands(root / "primary", release, debug)
        installed = installation(root, release, debug)
        local_recovery(root, installed)
