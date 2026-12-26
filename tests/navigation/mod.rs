use super::{client, ok, rejected, result};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};
use tempfile::TempDir;
use uuid::Uuid;

pub fn exercise(writer: &Path, reader: &Path) {
    let project = ok(
        writer,
        &["project", "create", &format!("trace-{}", Uuid::new_v4())],
    );
    let id = project["id"].as_str().unwrap();
    let read = |args: &[&str]| {
        result(
            client(reader)
                .args(["--project", id])
                .args(args)
                .output()
                .unwrap(),
        )
    };
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("change.json");
    let path = file.to_str().unwrap();
    let save = |change: &Value| fs::write(&file, serde_json::to_vec(change).unwrap()).unwrap();
    let preview = |change: &Value| {
        save(change);
        ok(writer, &["--project", id, "preview", path])
    };
    let publish = |change: &Value| {
        let p = preview(change);
        ok(
            writer,
            &[
                "--project",
                id,
                "publish",
                path,
                "--digest",
                p["digest"].as_str().unwrap(),
            ],
        )
    };
    let change = |base: i64, receipt: &str, claim: Value, source: &str, passage: &str| {
        json!({"project":id,"base":base,"claim":claim,
            "inputs":[{"receipt":receipt,"disposition":"incorporated","reason":"Checked this scope"}],
            "evidence":[{"source":source,"revision":"sample","passage":passage,
                         "sha256":format!("{:x}",Sha256::digest(passage))}],
            "reason":"Read the specified source","holds":"Only the named case",
            "unknown":"Other environments","next":"Check the executable"})
    };

    let note = read(&["note", "The runner reused a binary; disable caching."]);
    let receipt = note["receipt"].as_str().unwrap();
    let mut observed = change(
        0,
        receipt,
        json!({"id":"run","kind":"observation","text":"Both runs passed.","scope":"warm and cold"}),
        "run.log",
        "warm passed; cold passed",
    );
    observed["inputs"][0]["part"] = "reused a binary".into();
    let observation = preview(&observed);
    let mut remedy = observed.clone();
    remedy["claim"] =
        json!({"id":"remedy","kind":"proposal","text":"Disable caching.","scope":"runner"});
    remedy["inputs"][0]["part"] = "disable caching".into();
    let proposal = preview(&remedy);
    rejected(
        reader,
        &[
            "--project",
            id,
            "note",
            "Withdraw",
            "--withdraws",
            receipt,
            "--part",
            "not in note",
        ],
        "not in the original",
    );
    let withdrawn = read(&[
        "note",
        "Keep the cache.",
        "--withdraws",
        receipt,
        "--part",
        "disable caching",
    ]);
    rejected(
        writer,
        &[
            "--project",
            id,
            "publish",
            path,
            "--digest",
            proposal["digest"].as_str().unwrap(),
        ],
        "withdrawn",
    );
    remedy["inputs"][0]["part"] = "caching".into();
    save(&remedy);
    rejected(writer, &["--project", id, "preview", path], "withdrawn");
    remedy["inputs"][0].as_object_mut().unwrap().remove("part");
    save(&remedy);
    rejected(writer, &["--project", id, "preview", path], "withdrawn");
    assert_eq!(preview(&observed), observation);
    publish(&observed);
    let scoped = read(&[]);
    assert!(scoped["considered"].get(receipt).is_none());
    assert_eq!(
        scoped["considered_parts"][receipt]["reused a binary"]["revision"],
        1
    );
    assert_eq!(
        read(&["view", receipt])["threads"][0]["replies"],
        json!([withdrawn])
    );
    assert_eq!(read(&[])["claims"]["run"]["challenges"], json!([]));
    // This claim selected another part of the same receipt.
    let disjoint = read(&[
        "trace",
        "--withdrawal",
        withdrawn["receipt"].as_str().unwrap(),
    ]);
    assert_eq!(disjoint["withdrawal"], withdrawn);
    assert_eq!(disjoint["report"], note);
    assert_eq!(disjoint["distance"], json!({}));
    assert_eq!(disjoint["records"], json!({}));

    let by_input = read(&["context", "--receipt", receipt]);
    assert_eq!(by_input["reviewed_ids"], json!(["run"]));
    assert_eq!(by_input["matches"][0]["withdrawn"], false);
    assert_eq!(by_input["notes"][0]["whole_review"], Value::Null);
    assert_eq!(
        by_input["notes"][0]["part_reviews"],
        scoped["considered_parts"][receipt]
    );
    assert_eq!(by_input["notes"][1]["arrival"], withdrawn);
    let by_evidence = read(&["context", "--source", "run.log"]);
    assert_eq!(by_evidence["reviewed_ids"], json!(["run"]));
    assert_eq!(by_evidence["matches"], json!([]));

    let independent = read(&["note", "Cold build ID matches."]);
    let cold = independent["receipt"].as_str().unwrap();
    let proof = change(
        1,
        cold,
        json!({"id":"cold-proof","kind":"proof","text":"Fresh executable.","scope":"cold"}),
        "cold.log",
        "build 8",
    );
    let before = preview(&proof);
    let link = read(&["relate", cold, "Check the package", "--topic", "release"]);
    assert_eq!(preview(&proof), before);
    publish(&proof);
    let release = read(&["context", "--topic", "release"]);
    assert_eq!(release["notes"][0]["whole_review"]["revision"], 2);
    assert_eq!(release["notes"][1]["arrival"], link);
    assert_eq!(release["notes"][1]["whole_review"], Value::Null);
    assert_eq!(release["reviewed_ids"], json!([]));
    let goal = read(&["note", "Verify the source before the demo."]);
    let intent = change(
        2,
        goal["receipt"].as_str().unwrap(),
        json!({"id":"intent","kind":"intent","text":"Verify this source.","scope":"demo"}),
        "plan",
        "test build 8",
    );
    publish(&intent);
    let mut work = change(
        3,
        cold,
        json!({"id":"warm","kind":"work","text":"Run warm demo.","scope":"warm","owner":"runner","wait":"Need a fresh warm run",
        "links":[{"kind":"depends_on","target":"run","revision":2,"reason":"Need a warm check"},
                 {"kind":"implements","target":"intent","revision":3,"reason":"Verify build 8"}]}),
        "demo",
        "check warm",
    );
    save(&work);
    rejected(
        writer,
        &["--project", id, "preview", path],
        "does not identify",
    );
    work["claim"]["links"][0]["revision"] = 1.into();
    publish(&work);
    work["base"] = 4.into();
    work["claim"] = json!({"id":"cold","kind":"work","text":"Cold demo.","scope":"cold",
        "links":[{"kind":"depends_on","target":"run","revision":1,"reason":"Cold run"},
                 {"kind":"depends_on","target":"cold-proof","revision":2,"reason":"Separate build check"}]});
    publish(&work);
    work["base"] = 5.into();
    work["claim"] =
        json!({"id":"separate","kind":"work","text":"Write documentation.","scope":"docs"});
    publish(&work);

    let old = read(&["trace", "run"]);
    let pin = old["pin"].as_str().unwrap();
    assert_eq!(old["incoming"][0]["target_changed"], false);
    let correction = read(&[
        "note",
        "Warm build ID is stale; cold passed.",
        "--corrects",
        receipt,
        "--part",
        "reused a binary",
    ]);
    let challenged = read(&["trace", "run"]);
    assert_eq!(
        challenged["records"]["run"]["challenges"],
        json!([correction])
    );
    // An incoming correction alone does not revise a reviewed target.
    let scan = |at: &str| read(&["find", "--changed-targets", "--at", at]);
    assert_eq!(scan(challenged["pin"].as_str().unwrap())["ids"], json!([]));
    let mut narrow = change(
        6,
        correction["receipt"].as_str().unwrap(),
        json!({"id":"run","kind":"assessment","text":"Only cold verified build 8.","scope":"cold"}),
        "run.log",
        "warm build 7; cold build 8",
    );
    narrow["next"] = "Rebuild and run warm.".into();
    narrow["inputs"][0]["part"] = "cold passed".into();
    narrow["inputs"][0]["reason"] = "Independent identity confirmed.".into();
    assert_eq!(preview(&narrow)["challenges"], json!([correction]));
    publish(&narrow);
    let current = read(&[]);
    assert_eq!(current["claims"]["run"]["challenges"], json!([correction]));
    let pending = read(&["reports", "--pending"]);
    assert_eq!(pending["reports"][0]["arrival"], note);
    assert_eq!(pending["reports"][0]["coverage"], "partial");
    assert_eq!(pending["reports"][1]["arrival"], withdrawn);
    // Reviewing the report did not settle the later suggestion about its use.
    assert_eq!(pending["reports"][2]["arrival"], link);
    assert_eq!(pending["reports"][2]["open_challenges"], json!([]));
    assert_eq!(pending["reports"][3]["arrival"], correction);
    assert_eq!(pending["reports"][3]["open_challenges"], json!(["run"]));
    assert_eq!(read(&["find", "identity confirmed"])["ids"], json!(["run"]));
    let now = current["pin"].as_str().unwrap();
    let from_source = read(&["find", "--source", "run.log", "--at", now]);
    assert_eq!(from_source["ids"], json!(["run"]));
    assert_eq!(
        read(&["find", "--receipt", correction["receipt"].as_str().unwrap()])["ids"],
        json!(["run"])
    );
    assert_eq!(
        read(&["find", "FRESH EXECUTABLE"])["ids"],
        json!(["cold-proof"])
    );
    let changed = scan(now);
    assert_eq!(changed["ids"], json!(["cold", "warm"]));
    assert_eq!(changed["pin"], now);
    assert_eq!(scan(pin)["ids"], json!([]));
    let trace = read(&["trace", "run", "--at", now]);
    let file = read(&["context", "--source", "run.log", "--explain", "--at", now]);
    let why = &file["explanation"];
    assert_eq!(why["records"], trace["records"]);
    assert_eq!(why["links"], trace["incoming"]);
    assert_eq!(why["neighbors"], json!(["cold", "warm"]));
    // The separate proof is one hop further from run. Follow it at the same pin.
    assert!(why["records"].get("cold-proof").is_none());
    assert_eq!(trace["incoming"].as_array().unwrap().len(), 2);
    assert!(
        trace["incoming"]
            .as_array()
            .unwrap()
            .iter()
            .all(|link| link["target_changed"] == true)
    );
    assert_eq!(
        trace["records"]["warm"]["change"]["claim"]["wait"],
        "Need a fresh warm run"
    );
    assert!(trace["records"].get("separate").is_none());
    let reverse = read(&["trace", "cold", "--at", now]);
    assert_eq!(reverse["outgoing"][1]["target_changed"], false);
    assert_eq!(
        reverse["records"]["cold-proof"]["change"]["evidence"][0]["passage"],
        "build 8"
    );
    assert_eq!(
        read(&["trace", "warm", "--at", now])["records"]["intent"]["last_reviewed"],
        3
    );
    assert_eq!(read(&["trace", "run", "--at", pin]), old);
    assert_eq!(
        read(&["trace", "run", "--at", challenged["pin"].as_str().unwrap()]),
        challenged
    );

    for (name, base, prior) in [
        ("older", 7, "absent"),
        ("removal", 8, "present"),
        ("missing", 9, "unavailable"),
    ] {
        let comparison = change(
            base,
            cold,
            json!({"id":name,"kind":"proposal","text":"APPEND path check","scope":"candidate",
            "comparison":{"path":"product/append.rs","base":{"revision":format!("{name}-base"),"state":prior},
                "tip":{"revision":format!("{name}-tip"),"state":"absent"}}}),
            "inventory",
            &format!("{name}: {prior} to absent"),
        );
        publish(&comparison);
    }
    let final_view = read(&[]);
    assert_eq!(
        final_view["claims"]["older"]["comparison_result"],
        "absent_at_both"
    );
    assert_eq!(
        final_view["claims"]["removal"]["comparison_result"],
        "deleted"
    );
    assert_eq!(
        final_view["claims"]["missing"]["comparison_result"],
        "missing_history"
    );
    assert_eq!(read(&["trace", "run", "--at", now]), trace);

    let suggestion = link["receipt"].as_str().unwrap();
    let proof_before = read(&["trace", "cold-proof"]);
    let early = read(&["note", "Different build", "--challenges", suggestion]);
    let withdrawal = read(&["note", "Wrong release", "--withdraws", suggestion]);
    let still_direct = read(&["context", "--receipt", cold]);
    assert_eq!(still_direct["matches"].as_array().unwrap().len(), 1);
    assert_eq!(still_direct["matches"][0]["receipt"], cold);
    assert_eq!(still_direct["matches"][0]["via"], Value::Null);
    assert_eq!(
        still_direct["withdrawn_matches"][0]["via"]["receipt"],
        suggestion
    );
    assert_eq!(
        read(&["context", "--topic", "release"])["matches"],
        json!([])
    );
    assert_eq!(
        read(&[
            "context",
            "--topic",
            "release",
            "--at",
            release["pin"].as_str().unwrap()
        ]),
        release
    );
    assert_eq!(
        read(&["trace", "cold-proof"])["records"],
        proof_before["records"]
    );

    // Whole review of the suggestion leaves its replies to be addressed
    // on the claim about relevance. Test both sides of publication.
    let mut relevance = change(
        10,
        suggestion,
        json!({"id":"release-scope","kind":"assessment","text":"The cold check covers a different build.","scope":"release"}),
        "manifest",
        "release build 9",
    );
    relevance["inputs"][0]["disposition"] = "no_change".into();
    relevance["inputs"][0]["reason"] =
        "The suggestion was withdrawn. Keep release coverage open.".into();
    publish(&relevance);
    let late = read(&["note", "The manifest is stale", "--challenges", suggestion]);
    let pending = read(&["reports", "--pending", "--limit", "500"]);
    let rows = pending["reports"].as_array().unwrap();
    assert!(pending["next_cursor"].is_null());
    assert!(!rows.iter().any(|r| r["arrival"] == link));
    for reply in [&early, &withdrawal, &late] {
        let report = rows.iter().find(|r| r["arrival"] == *reply).unwrap();
        assert_eq!(report["open_challenges"], json!(["release-scope"]));
    }
    let reviewed = read(&["context", "--topic", "release"]);
    assert_eq!(
        reviewed["notes"][1]["whole_review"]["claim"],
        "release-scope"
    );
    assert_eq!(reviewed["matches"], json!([]));
    let account = read(&[]);
    assert_eq!(
        account["claims"]["release-scope"]["challenges"],
        json!([early, withdrawal, late])
    );
    assert_eq!(account["claims"]["cold-proof"]["challenges"], json!([]));

    // Counterexample in this disposable project. Even no_change on the
    // underlying proof makes it follow objections to the selected suggestion.
    let other = read(&["relate", cold, "Use this at handoff", "--source", "handoff"]);
    let objection = read(&[
        "note",
        "Wrong platform",
        "--challenges",
        other["receipt"].as_str().unwrap(),
    ]);
    let mut misplaced = proof.clone();
    misplaced["base"] = 11.into();
    misplaced["inputs"] =
        json!([{"receipt":other["receipt"],"disposition":"no_change","reason":"Scope differs."}]);
    publish(&misplaced);
    let check = || read(&["context", "--source", "handoff", "--explain"]);
    let here = check();
    // Both of cold's prerequisites were reviewed again. Return cold just once.
    assert_eq!(
        scan(here["pin"].as_str().unwrap())["ids"],
        json!(["cold", "warm"])
    );
    let route = &here["explanation"]["routes"][1];
    assert_eq!(route["via_input_ids"], json!(["cold-proof"]));
    assert_eq!(
        route["input_ids"],
        read(&["find", "--receipt", cold])["ids"]
    );
    assert_eq!(route["input_ids"].as_array().unwrap().len(), 6);
    assert_eq!(route["source"], Value::Null);
    assert_eq!(route["evidence_ids"], json!([]));
    assert_eq!(
        here["explanation"]["records"]["cold-proof"]["challenges"],
        json!([objection])
    );
    assert_eq!(
        read(&[])["claims"]["cold-proof"]["challenges"],
        json!([objection])
    );
    let mut later = proof;
    later["base"] = 12.into();
    publish(&later);
    let again = check();
    assert_eq!(
        again["explanation"]["tracked_inputs"][other["receipt"].as_str().unwrap()]["selected_at"],
        json!({"cold-proof":12})
    );
    assert_eq!(
        again["explanation"]["routes"][1]["via_input_ids"],
        json!([])
    );
    assert_eq!(
        again["explanation"]["records"]["cold-proof"]["challenges"],
        json!([objection])
    );
    assert_eq!(
        read(&["reports", objection["receipt"].as_str().unwrap()])["reports"][0]["open_challenges"],
        json!(["cold-proof"])
    );

    // The latest proof omitted the suggestion selected in revision 12.
    // Its withdrawal still reaches that claim, even after evaluation.
    let w = read(&[
        "note",
        "Wrong target",
        "--withdraws",
        other["receipt"].as_str().unwrap(),
    ]);
    let id = w["receipt"].as_str().unwrap();
    let opened = read(&["trace", "--withdrawal", id]);
    assert_eq!(opened["open_challenges"], json!(["cold-proof"]));
    assert_eq!(opened["selected_at"], json!({}));
    assert_eq!(opened["records"]["cold-proof"]["last_reviewed"], 13);
    misplaced["base"] = 13.into();
    misplaced["inputs"][0]["receipt"] = w["receipt"].clone();
    publish(&misplaced);
    later["base"] = 14.into();
    publish(&later);
    let assessed = read(&["trace", "--withdrawal", id]);
    assert_eq!(assessed["open_challenges"], json!([]));
    assert_eq!(assessed["selected_at"], json!({"cold-proof":14}));
    assert_eq!(assessed["records"]["cold-proof"]["last_reviewed"], 15);
    let previous = assessed["earlier_inputs"]["cold-proof"].as_array().unwrap();
    assert_eq!(
        previous.last().unwrap(),
        &json!({"revision":14, "inputs":misplaced["inputs"]})
    );
    assert_eq!(
        previous.iter().find(|i| i["revision"] == 12).unwrap()["inputs"][0]["receipt"],
        other["receipt"]
    );
    assert_eq!(
        assessed["records"]["cold-proof"]["challenges"],
        json!([objection])
    );
    let followup = read(&["note", "Still disputed", "--challenges", id]);
    let disputed = read(&["trace", "--withdrawal", id]);
    assert_eq!(disputed["open_challenges"], json!([]));
    assert_eq!(
        disputed["records"]["cold-proof"]["challenges"],
        json!([objection, followup])
    );
    assert_eq!(
        read(&[
            "trace",
            "--withdrawal",
            id,
            "--at",
            opened["pin"].as_str().unwrap()
        ]),
        opened
    );
}

pub fn reports(writer: &Path, reader: &Path) {
    let project = ok(
        writer,
        &["project", "create", &format!("reports-{}", Uuid::new_v4())],
    );
    let id = project["id"].as_str().unwrap();
    let read = |args: &[&str]| {
        result(
            client(reader)
                .args(["--project", id])
                .args(args)
                .output()
                .unwrap(),
        )
    };
    let dir = TempDir::new().unwrap();
    let file = dir.path().join("review.json");
    let path = file.to_str().unwrap();
    let publish = |change: &Value| {
        fs::write(&file, serde_json::to_vec(change).unwrap()).unwrap();
        let preview = ok(writer, &["--project", id, "preview", path]);
        ok(
            writer,
            &[
                "--project",
                id,
                "publish",
                path,
                "--digest",
                preview["digest"].as_str().unwrap(),
            ],
        )
    };
    // Start a new reading with no receipt IDs. A reply is not a review of its parent.
    let original = read(&["note", "East replayed a recording. Check the log."]);
    let lead = original["receipt"].as_str().unwrap();
    let reply = read(&["note", "Replay confirmed.", "--corroborates", lead]);
    let followup = read(&["note", "Check the timestamp.", "--challenges", lead]);
    let unrelated = read(&["note", "West completed a live run."]);
    let mut review = json!({
        "project":id, "base":0,
        "claim":{"id":"restore","text":"Only west ran live.","scope":"build 8"},
        "inputs":[
            {"receipt":reply["receipt"],"disposition":"no_change","reason":"The log already records replay."},
            {"receipt":unrelated["receipt"],"disposition":"incorporated","reason":"Verified west"}
        ],
        "evidence":[{"source":"run.log","revision":"8","passage":"east replay; west live",
                     "sha256":format!("{:x}",Sha256::digest("east replay; west live"))}],
        "reason":"Checked the log","holds":"West ran live",
        "unknown":"Timestamp","next":"Check the clock"
    });
    publish(&review);
    let short = read(&["view", "--limit", "1"]);
    assert_eq!(short["unlinked_pending"], 0);
    assert_eq!(short["threads"][0]["original"], unrelated);
    let page = read(&["reports", "--pending", "--limit", "1"]);
    let cutoff = page["pin"].as_str().unwrap();
    let cursor = page["next_cursor"].as_str().unwrap();
    assert_eq!(short["pin"], cutoff);
    assert_eq!(page["reports"][0]["arrival"], original);
    assert_eq!(page["reports"][0]["coverage"], "none");
    assert_eq!(page["reports"][0]["evaluations"], json!([]));
    let inspected = read(&[
        "reports",
        reply["receipt"].as_str().unwrap(),
        "--at",
        cutoff,
    ]);
    assert_eq!(inspected["reports"][0]["coverage"], "whole");
    assert_eq!(
        inspected["reports"][0]["evaluations"][0]["reason"],
        review["inputs"][0]["reason"]
    );
    assert_eq!(inspected["reports"][0]["arrival"], reply);
    assert!(
        read(&["inbox", "--after", &page["through"].to_string()])["receipts"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    review["base"] = 1.into();
    review["inputs"] = json!([{"receipt":lead,"part":"East replayed a recording.",
                               "disposition":"incorporated","reason":"Matches run.log"}]);
    publish(&review);
    let partial = read(&["reports", lead]);
    assert_eq!(partial["reports"][0]["coverage"], "partial");
    assert_eq!(
        partial["reports"][0]["evaluations"][0]["part"],
        "East replayed a recording."
    );
    assert_eq!(
        read(&["reports", "--pending"])["reports"][0],
        partial["reports"][0]
    );
    review["base"] = 2.into();
    review["inputs"][0].as_object_mut().unwrap().remove("part");
    publish(&review);
    let later = read(&["note", "Archive copied."]);
    let whole = read(&["reports", lead]);
    assert_eq!(whole["reports"][0]["coverage"], "whole");
    assert_eq!(whole["reports"][0]["evaluations"][0]["revision"], 2);
    assert_eq!(whole["reports"][0]["evaluations"][1]["revision"], 3);
    assert_eq!(whole["reports"][0]["arrival"], original);
    assert_eq!(read(&["receipt", lead]), original);
    assert_eq!(
        read(&[
            "note",
            original["finding"]["note"].as_str().unwrap(),
            "--request",
            original["request"].as_str().unwrap()
        ]),
        original
    );
    assert_eq!(
        read(&["reports", "--pending"])["reports"][0]["arrival"],
        followup
    );
    assert_eq!(
        read(&["reports", "--pending", "--at", cutoff, "--limit", "1"]),
        page
    );
    let rest = read(&["reports", "--cursor", cursor]);
    assert_eq!(rest["pin"], cutoff);
    assert!(rest["next_cursor"].is_null());
    assert_eq!(rest["reports"].as_array().unwrap().len(), 1);
    assert_eq!(rest["reports"][0]["arrival"], followup);
    assert_eq!(rest["reports"][0]["open_challenges"], json!([]));
    assert_eq!(
        read(&["reports", "--pending"])["reports"][0]["open_challenges"],
        json!(["restore"])
    );
    rejected(
        reader,
        &[
            "--project",
            id,
            "reports",
            later["receipt"].as_str().unwrap(),
            "--at",
            cutoff,
        ],
        "not available",
    );
    let all = read(&["reports", "--at", cutoff, "--limit", "1"]);
    let next = all["next_cursor"].as_str().unwrap();
    assert_eq!(read(&["reports", "--cursor", next])["pin"], cutoff);
    rejected(
        reader,
        &["--project", id, "reports", "--pending", "--cursor", next],
        "filter",
    );
    for token in [cursor, next] {
        rejected(
            reader,
            &["--project", id, "inbox", "--cursor", token],
            "use reports --cursor",
        );
    }
    let reviewed = read(&["view", "--reviewed-only"]);
    let revision = reviewed["account"]["pin"].as_str().unwrap();
    rejected(
        reader,
        &["--project", id, "reports", "--at", revision],
        "expected a view pin from 'simplex view'",
    );
}
