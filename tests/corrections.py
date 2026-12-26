"""A file moved. Can a later reader find the decision made on a reply?"""

import json
from pathlib import Path
import tempfile


SOURCE = "src/serializer.rs"
PREVIEW = "src/preview.rs"


def seed(home, run):
    project = run("project", "create", "corrected-use")["id"]
    destination = run("--project", project, "destination")["destination"]

    def cli(*args, **kwargs):
        return run("--project", project, "--expect-destination", destination, *args, **kwargs)

    path = home / "choice.json"
    revision = 0

    def review(key, receipt, source, text, scope, next_check, disposition="incorporated"):
        nonlocal revision
        draft = dict(
            project=project, base=revision, claim=dict(id=key, text=text, scope=scope),
            holds=text, reason="Checked the log against the intended use.",
            unknown="Later builds", next=next_check,
            inputs=[dict(receipt=receipt, disposition=disposition, reason=text)],
            evidence=[dict(source=source, revision="8", passage=text, sha256="auto")],
        )
        path.write_text(json.dumps(draft), encoding="utf-8")
        cli("publish", path, "--digest", cli("preview", path)["digest"])
        revision += 1

    def note(*args):
        return cli("note", *args)["receipt"]

    local = note("Build 8 reopened its own file.", "--source", SOURCE)
    review("cache", local, SOURCE, "Reuse same-build caches.", "build 8", "Discard on downgrade.")
    preview = note("Build 7 read build 8 files.", "--source", "old/save.rs")
    review("preview", preview, "old/save.rs", "Run 41 passed.", "preview", "Keep the test.")
    lookup = ["context", "--source", SOURCE, "--explain"]
    partial = cli(*lookup)
    via = cli("relate", preview, "This covers shipping rollback here.", "--source", SOURCE)["receipt"]
    linked = cli(*lookup)
    question = note("Which format did run 41 use?", "--challenges", via)
    disputed = cli(*lookup)
    answer = note("Preview only. Job archived.", "--corrects", question, "--source", PREVIEW)
    review("rollback", answer, "policy", "Build 7 must reopen build 8 shipping files.",
           "shipping", "Repeat on shipping.")
    review("archive", answer, "archive", "Retain job 41.", "retention", "Keep the log.", "no_change")
    assessed = cli(*lookup)
    # A later policy revision and a live dispute both matter to the next reader.
    policy = note("The downgrade guarantee still applies.", "--source", "policy")
    review("rollback", policy, "policy", "Build 7 must reopen build 8 shipping files.",
           "shipping", "Verify the reader and format before skipping the repeat.")
    dispute = note("The run summary says shipping. Check the original.", "--challenges", answer)
    note("Use run 41 for src/preview.rs only. Shipping remains open.",
         "--withdraws", via, "--source", "review/log")
    cli("relate", preview, "This is the format run 41 tested.", "--source", PREVIEW)
    cli("relate", question, "Resolve before cutover.", "--topic", "release")
    start = dict(home=str(home), project=project, destination=destination, source=SOURCE)
    return cli, start, (partial, linked, disputed, assessed), (via, answer, dispute)


def exercise(home, run):
    cli, start, saved, (via, answer, dispute) = seed(home, run)
    partial, linked, disputed, assessed = saved
    assert set(partial["explanation"]["records"]) == {"cache"}
    assert set(linked["explanation"]["records"]) == {"cache", "preview"}
    assert disputed["matches"] == linked["matches"] and not disputed["withdrawn_matches"]
    assert disputed["notes"][-1]["arrival"]["finding"]["relation"] == {"challenges": via}
    assert assessed["notes"][-1]["whole_review"]["claim"] == "archive"
    why = assessed["explanation"]
    assert why["records"]["rollback"]["change"]["next"] == "Repeat on shipping."
    assert why["records"]["archive"]["change"]["inputs"][0]["disposition"] == "no_change"
    lookup = ["context", "--source", start["source"], "--explain"]
    fresh = cli(*lookup)
    hit, = fresh["withdrawn_matches"]
    assert hit["via"]["withdrawn"] and not hit["withdrawn"]
    why = fresh["explanation"]
    assert set(why["records"]) == {"cache", "archive", "rollback"}
    assert why["tracked_inputs"][answer] == dict(
        reply_under=via, withdrawn=False, selected_at={"archive": 4, "rollback": 3})
    rollback = why["records"]["rollback"]
    assert rollback["last_reviewed"] == 5
    assert rollback["change"]["claim"]["scope"] == "shipping"
    assert rollback["challenges"][0]["receipt"] == dispute
    assert why["records"]["cache"] == assessed["explanation"]["records"]["cache"]
    first = cli(*lookup, "--limit", "1")
    assert set(first["explanation"]["records"]) == {"cache"}
    last = cli(*lookup, "--at", first["pin"], "--after", str(first["next_after"]))
    assert last["matches"] == [] and last["next_after"] is None
    assert last["explanation"]["records"] == why["records"]
    # A sibling in the same thread sees the conversation, not the decision as its own.
    sibling = cli("context", "--source", "review/log", "--explain")
    assert any(n["arrival"]["receipt"] == answer for n in sibling["notes"])
    assert not sibling["explanation"]["records"]
    other = ["context", "--source", PREVIEW, "--explain"]
    corrected = cli(*other)
    assert corrected["explanation"]["records"]["rollback"] == rollback
    assert corrected["explanation"]["records"]["preview"]["change"]["claim"]["scope"] == "preview"
    assert "reply_under" not in corrected["explanation"]["tracked_inputs"][answer]
    # The reason and the new use arrive separately. Neither page is sufficient alone.
    reason = cli(*other, "--limit", "1")
    assert reason["matches"][0]["receipt"] == answer
    assert "preview" not in reason["explanation"]["records"]
    use = cli(*other, "--at", reason["pin"], "--after", str(reason["next_after"]))
    assert use["matches"][0]["receipt"] == hit["receipt"]
    assert set(use["explanation"]["records"]) == {"preview"}
    assert use["next_after"] is None
    # From the new suggestion alone, the report lookup also reaches the old use.
    original = use["matches"][0]["receipt"]
    reverse = cli("context", "--receipt", original, "--explain", "--at", use["pin"])
    assert reverse["withdrawn_matches"] == [hit]
    assert reverse["explanation"]["tracked_inputs"][answer]["reply_under"] == via
    assert reverse["explanation"]["records"]["rollback"] == rollback
    topic = cli("context", "--topic", "release", "--explain")
    assert topic["reviewed_ids"] == []
    assert topic["explanation"]["records"]["rollback"] == rollback
    question = topic["matches"][0]["receipt"]
    assert topic["explanation"]["tracked_inputs"][answer]["reply_under"] == question
    direct = cli("context", "--receipt", answer, "--explain")
    assert direct["explanation"]["routes"][0] == dict(selected_receipt=answer, input_ids=["archive"])
    assert direct["explanation"]["records"]["rollback"] == rollback
    pending = cli("reports", "--pending", "--at", fresh["pin"])
    assert len(pending["reports"]) == 6 and pending["next_cursor"] is None
    cli("relate", hit["receipt"], "Keep for diagnostics.", "--source", "support")
    for args, previous in [(lookup, fresh), (other, corrected)]:
        assert cli(*args)["explanation"] == previous["explanation"]
    cli("note", "Checking the job number.", "--withdraws", answer, "--part", "Job archived.")
    assert not cli(*lookup)["explanation"]["tracked_inputs"][answer]["withdrawn"]
    cli("note", "The archive used a different log.", "--withdraws", answer)
    assert cli(*lookup)["explanation"]["tracked_inputs"][answer]["withdrawn"]
    for page in (*saved, fresh):
        assert cli(*lookup, "--at", page["pin"]) == page


if __name__ == "__main__":
    from operations import binary, client

    folder = Path(tempfile.mkdtemp(prefix="commonbasis-correction-"))
    print(json.dumps(seed(folder, client(folder, binary("debug")))[1], indent=2))
