"""Rehearse a deferral and its revision. Only use disposable test projects."""

import json


def exercise(home, run):
    project = run("project", "create", "reconsider")["id"]
    destination = run("--project", project, "destination")["destination"]

    def cli(*args, **kwargs):
        return run("--project", project, "--expect-destination", destination, *args, **kwargs)

    path = home / "plan.json"
    source = "tests/operations.py"
    scan = ["find", "--changed-targets"]

    def observe(text, head):
        return cli("note", text, "--source", source, "--revision", head)["receipt"]

    def publish(base, key, kind, text, inputs, next_check, locator="rehearsal", **details):
        draft = dict(
            project=project, base=base, claim=dict(
                id=key, kind=kind, text=text, scope="Windows cancellation", **details),
            holds="An interrupted launcher must leave no writer able to commit.",
            reason=text, unknown="Whether the CI failures share a cause.", next=next_check,
            inputs=[dict(receipt=r, disposition="incorporated", reason=text) for r in inputs],
            evidence=[dict(source=locator, revision=str(base + 1), passage=text, sha256="auto")])
        path.write_text(json.dumps(draft), encoding="utf-8")
        cli("publish", path, "--digest", cli("preview", path)["digest"])

    def link(revision, kind="depends_on"):
        return dict(target="check", revision=revision, kind=kind, reason="What the retry established.")

    first = observe("#115 could not find the process. Retry passed.", "33df4e3")
    publish(0, "check", "assessment", "One stop failure. No demonstrated false pass.",
            [first], "Revisit on recurrence.")
    publish(1, "repair", "work", "Bundle with launcher work.", [first], "Compare the next failure.",
            owner="test maintainer", wait="Next stop failure or launcher change", links=[link(1)])
    publish(2, "log", "observation", "Recorded the first retry.", [first], "Keep both attempts.",
            links=[link(1, "mentions")])
    # The file is known, but nobody linked this plan to the assessment.
    planned = observe("Use this check on the next launcher change.", "33df4e3")
    publish(3, "launcher-plan", "work", "Rely on a green cancellation check.", [planned],
            "Verify the next build.", owner="launcher maintainer")
    old = cli(*scan)
    assert not old["ids"]

    repeat = observe("#185 timed out waiting for PowerShell. Retry passed.", "723edf9")
    control = observe("A writer that expired without a stop passed the check.", "367bca0")
    assert not cli(*scan)["ids"]  # New reports still need review.
    publish(4, "check", "assessment", "A green result can miss cancellation.",
            [repeat, control], "Require a distinct stop and reject a surviving child.")
    found = cli(*scan)
    at = ["--at", found["pin"]]
    assert not cli("reports", "--pending", *at)["reports"]
    assert found["ids"] == ["log", "repair"]
    assert cli("trace", "log", *at)["outgoing"][0]["link"]["kind"] == "mentions"
    trace = cli("trace", "repair", *at)
    assert trace["records"]["repair"]["change"]["claim"]["owner"] == "test maintainer"
    route, = trace["outgoing"]
    assert route["target_changed"] and route["link"] == link(1) and route["target_last_reviewed"] == 5
    file = cli("context", "--source", source, "--explain", *at)
    assert file["explanation"]["records"]["check"] == trace["records"]["check"]
    brief = ["trace", "repair", "--plan"]
    deferred = cli(*brief, *at)
    assert deferred["pin"] == found["pin"] and deferred["focus"] == "repair"
    assert deferred["plan"]["current"]["claim"]["wait"] == "Next stop failure or launcher change"
    assessment = deferred["targets"]["check"]
    cited, = assessment["earlier"]
    assert cited["revision"] == 1 and cited["next"] == "Revisit on recurrence."
    assert assessment["current"]["revision"] == 5
    assert assessment["current"]["inputs"][1]["source_revision"] == "367bca0"
    assert not assessment["challenges"]
    log = cli("trace", "log", "--plan", *at)
    assert log["plan"]["current"]["claim"]["links"] == [link(1, "mentions")]
    assert not cli("trace", "launcher-plan", "--plan", *at)["targets"]

    plan = file["explanation"]["records"]["launcher-plan"]["change"]["claim"]
    assert plan["owner"] == "launcher maintainer" and not plan.get("links")

    # The owner replied elsewhere. The decision cites the file, but none
    # of the file's matching reports supplied the decision.
    choice = cli("note", "Take the test repair now.", "--source", "owner/reply")["receipt"]
    publish(5, "choice", "decision", "Repair the test now.", [choice],
            "Verify integration.", locator=source, owner="test maintainer")
    decided = cli("context", "--source", source, "--explain")
    assert decided["matches"] == file["matches"] and "choice" not in file["explanation"]["records"]
    assert "choice" in decided["reviewed_ids"]
    record = decided["explanation"]["records"]["choice"]["change"]
    cited = record["inputs"][0]["receipt"]
    assert cited == choice and all(m["receipt"] != cited for m in decided["matches"])
    report, = cli("reports", cited, "--at", decided["pin"])["reports"]
    assert report["arrival"]["finding"]["source"] == "owner/reply"
    assert record["next"] == "Verify integration."
    assert cli(*scan)["ids"] == found["ids"]  # The plan still cites revision 1.
    # Same deferral, different next action. Check the file at the new pin
    # before asking the owner. The owner decision has no link to the plan.
    chosen = cli(*brief)
    assert chosen == {**deferred, "pin": decided["pin"]}
    assert "missing links" in chosen["scope"]
    decision = ["trace", "choice", "--plan"]
    agreed = cli(*decision, "--at", chosen["pin"])
    owner = agreed["plan"]["current"]
    assert owner["next"] == "Verify integration." and owner["sources"][0]["source"] == source
    assert owner["inputs"][0]["source"] == "owner/reply"
    assert owner["inputs"][0]["event"] == report["arrival"]["event"]

    publish(6, "repair", "work", "Repair the cancellation test now.", [choice],
            "Investigate the launcher if a writer survives confirmed cancellation.",
            owner="test maintainer", links=[link(5)], alternatives=["Wait for another failure."])
    assert cli(*scan)["ids"] == ["log"]  # A deliberate historical reference remains.
    assert cli(*scan, *at) == found
    assert cli(*scan, "--at", old["pin"]) == old
    assert cli("trace", "repair", *at) == trace
    cli(*scan, "--source", source, error="cannot be used")

    integrated = cli("note", "Merged and verified.", "--source", "main/run")["receipt"]
    publish(7, "choice", "decision", "Repair delivered.", [choice, integrated],
            "Save diagnostics at the next interruption or cancellation-test edit.",
            locator=source, owner="test maintainer")
    delivered = cli(*decision)
    assert delivered["plan"]["earlier"] == [owner]
    assert [i["receipt"] for i in delivered["plan"]["current"]["inputs"]] == [choice, integrated]

    # The latest summaries drop the choice and the link. Keep both older
    # selections and distinguish a new objection from a review.
    publish(8, "choice", "decision", "Integrated.", [integrated], "Check future changes.")
    publish(9, "repair", "work", "Handed off.", [integrated], "Watch for recurrence.")
    publish(10, "check", "assessment", "Intervening review.", [integrated], "Check coverage.")
    publish(11, "check", "assessment", "Require a real stop.", [integrated], "Repeat on change.")
    objection = cli("note", "Was this the approved scope?", "--challenges", choice)
    correction = cli("note", "The stop may have been skipped.", "--corrects", control)
    summary = cli(*decision)
    timeline = summary["plan"]
    assert timeline["earlier"] == [owner, delivered["plan"]["current"]]
    assert "owner" not in timeline["current"]["claim"]
    assert [c["receipt"] for c in timeline["challenges"]] == [objection["receipt"]]
    returned = cli(*brief, "--at", summary["pin"])
    assert not returned["plan"]["current"]["claim"].get("links")
    assert [r["revision"] for r in returned["plan"]["earlier"]] == [2, 7]
    assert returned["plan"]["earlier"][1]["claim"]["alternatives"] == ["Wait for another failure."]
    target = returned["targets"]["check"]
    assert [r["revision"] for r in target["earlier"]] == [1, 5]
    assert target["current"]["revision"] == 12
    assert [c["receipt"] for c in target["challenges"]] == [correction["receipt"]]
    # A reader who didn't save the ID can now miss this decision by file.
    lookup = cli("context", "--source", source, "--explain", "--at", summary["pin"])
    assert "choice" not in lookup["explanation"]["records"]
    assert cli(*brief, *at) == deferred
    assert cli(*decision, "--at", agreed["pin"]) == agreed
    assert cli(*decision, "--at", delivered["pin"]) == delivered
    cli(*decision, *at, error="unknown claim")
    cli(*brief, "--at", f"rev:{project}:5", error="omits arrivals")
    cli(*brief, "--at", f"at:{project}:2:1", error="invalid view pin")
    cli("trace", "--plan", "--withdrawal", choice, error="cannot be used")
    return project, destination, [r["pin"] for r in (deferred, chosen, delivered, summary)]
