use super::{ok, rejected};
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

mod commitment;

pub fn exercise(writer: &Path, reader: &Path) {
    commitment::exercise(writer, reader);

    let create = || {
        ok(
            writer,
            &["project", "create", &format!("ctx-{}", Uuid::new_v4())],
        )
    };
    let project = create();
    let id = project["id"].as_str().unwrap();
    let call = |home, args: &[&str]| ok(home, &[&["--project", id][..], args].concat());
    let read = |args: &[&str]| call(reader, args);
    let write = |args: &[&str]| call(writer, args);
    let reject =
        |args: &[&str], why| rejected(writer, &[&["--project", id][..], args].concat(), why);

    let path = "src/ci:retry";
    let topic = "Restart: après échec";
    let original = write(&[
        "note",
        "Cache reused",
        "--source",
        "review/7",
        "--revision",
        "v2",
    ]);
    let receipt = original["receipt"].as_str().unwrap();
    let miss = read(&["context", "--source", path]);
    assert!(miss.get("explanation").is_none());
    let mut explained = read(&["context", "--source", path, "--explain"]);
    let detail = explained
        .as_object_mut()
        .unwrap()
        .remove("explanation")
        .unwrap();
    assert_eq!(explained, miss);
    assert_eq!(detail["routes"], json!([{"source":path,"evidence_ids":[]}]));
    assert_eq!(detail["records"], json!({}));
    reject(&["context", "--explain", "Cache"], "cannot be used");
    assert_eq!(miss["selector"], json!({"source":path}));
    assert_eq!(miss["limit"], 20);
    let other_miss = read(&["context", "--topic", path]);
    assert_eq!(other_miss["pin"], miss["pin"]);
    assert_eq!(other_miss["selector"], json!({"topic":path}));
    assert_eq!(other_miss["matches"], json!([]));
    let topic_miss = read(&["context", "--topic", path, "--explain"]);
    assert_eq!(topic_miss["explanation"]["routes"], json!([]));
    let by_id = read(&["context", "--receipt", receipt, "--explain"]);
    assert_eq!(
        by_id["explanation"]["routes"],
        json!([
            {"selected_receipt":receipt, "input_ids":[]},
            {"receipt":receipt, "input_ids":[]}
        ])
    );
    assert_eq!(miss["matches"], json!([]));
    assert_eq!(miss["reviewed_ids"], json!([]));
    let basis = miss["pin"].as_str().unwrap();

    let other = create();
    rejected(
        writer,
        &[
            "--project",
            other["id"].as_str().unwrap(),
            "relate",
            receipt,
            "Foreign",
            "--topic",
            topic,
        ],
        "no such contribution in this project",
    );
    reject(
        &["relate", receipt, "No label", "--topic", " "],
        "empty relevance target",
    );
    reject(
        &["relate", receipt, " ", "--source", path],
        "nonempty sentence",
    );
    reject(
        &[
            "relate", receipt, "Both", "--source", path, "--topic", topic,
        ],
        "cannot be used",
    );
    reject(
        &["context", "--source", path, "--topic", topic],
        "cannot be used",
    );
    reject(&["context", "--topic", " "], "empty topic");
    reject(&["context", "--topic", topic, "--after", "1"], "--at");
    reject(
        &["context", "--topic", topic, "--at", basis, "--after", "2"],
        "invalid context range",
    );
    reject(
        &["context", "--topic", topic, "--at", &format!("rev:{id}:0")],
        "omits arrivals",
    );

    let key = Uuid::new_v4().to_string();
    let suggest = [
        "relate",
        receipt,
        "Check cache on retry",
        "--source",
        path,
        "--request",
        &key,
        "--basis",
        basis,
        "--run",
        "reviewer",
    ];
    let link = write(&suggest);
    let via = link["receipt"].as_str().unwrap();
    assert_eq!(link["event"], 2);
    assert_eq!(link["finding"]["basis"], basis);
    assert_eq!(write(&suggest), link);
    reject(
        &[
            "relate",
            receipt,
            "Check cache on retry",
            "--topic",
            topic,
            "--request",
            &key,
            "--basis",
            basis,
        ],
        "request_conflict",
    );
    let label = write(&["relate", receipt, "Warm restart", "--topic", topic]);
    let by_topic = read(&["context", "--topic", topic]);
    assert_eq!(by_topic["matches"][0]["via"]["receipt"], label["receipt"]);
    assert_eq!(by_topic["notes"][0]["arrival"], original);
    assert_eq!(by_topic["notes"][1]["arrival"], label);
    let text = read(&["context", "APRÈS"]);
    assert_eq!(text["matches"], by_topic["matches"]);
    assert_eq!(text["selector"], json!({"text":"APRÈS"}));
    for scheme_word in ["commonbasis", "relevance", "v1", "topic", "source", receipt] {
        assert_eq!(read(&["context", scheme_word])["matches"], json!([]));
    }
    for term in ["ci:retry", "check cache"] {
        assert_eq!(
            read(&["context", term])["matches"][0]["via"]["receipt"],
            via
        );
    }
    assert_eq!(
        read(&["context", "REVIEW/7"])["matches"][0]["receipt"],
        receipt
    );
    assert_eq!(
        read(&["context", "--topic", "Restart"])["matches"],
        json!([])
    );
    assert_eq!(read(&["context", "--source", path, "--at", basis]), miss);
    assert_eq!(read(&["view", receipt])["threads"][0]["replies"], json!([]));
    let related = read(&["context", "--receipt", receipt]);
    assert_eq!(related["selector"], json!({"receipt":receipt}));
    assert_eq!(related["matches"].as_array().unwrap().len(), 3);
    assert_eq!(related["notes"].as_array().unwrap().len(), 3);
    assert_eq!(related["matches"][0]["via"], Value::Null);

    let direct = write(&[
        "note",
        "No cache in CI",
        "--source",
        path,
        "--challenges",
        receipt,
    ]);
    let challenge = write(&["note", "Different code path", "--challenges", via]);
    let answer = write(&[
        "note",
        "Only applies locally",
        "--corrects",
        challenge["receipt"].as_str().unwrap(),
    ]);
    let page = read(&["context", "--source", path, "--limit", "1"]);
    assert_eq!(page["next_after"], link["event"]);
    assert_eq!(
        page["matches"],
        json!([{"event":2,"receipt":receipt,"withdrawn":false,
        "via":{"receipt":via,"withdrawn":false,"target":{"source":path}}}])
    );
    assert_eq!(
        page["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| &n["arrival"])
            .collect::<Vec<_>>(),
        [&original, &link, &direct, &challenge, &answer]
    );
    assert_eq!(read(&["context", "--receipt", via])["notes"], page["notes"]);

    write(&["note", "Wrong source", "--withdraws", via]);
    write(&["note", "Later run", "--source", path]);
    let pin = page["pin"].as_str().unwrap();
    assert_eq!(
        read(&["context", "--source", path, "--at", pin, "--limit", "1"]),
        page
    );
    let next = read(&[
        "context", "--source", path, "--limit", "1", "--after", "2", "--at", pin,
    ]);
    assert_eq!(next["matches"][0]["receipt"], direct["receipt"]);
    assert_eq!(next["matches"][0]["via"], Value::Null);
    assert_eq!(next["next_after"], Value::Null);
    assert_eq!(next["notes"].as_array().unwrap().len(), 2);
    let fresh = read(&["context", "--source", path]);
    assert_eq!(fresh["matches"].as_array().unwrap().len(), 2);
    assert_eq!(fresh["matches"][0]["receipt"], direct["receipt"]);
    assert_eq!(fresh["withdrawn_matches"][0]["withdrawn"], false);
    assert_eq!(fresh["withdrawn_matches"][0]["via"]["withdrawn"], true);
    let first = read(&["context", "--source", path, "--limit", "1"]);
    assert_eq!(first["matches"], json!([]));
    assert_eq!(first["withdrawn_matches"], fresh["withdrawn_matches"]);
    assert_eq!(first["next_after"], link["event"]);
    let partial = read(&["context", "--source", path, "--explain", "--limit", "1"]);
    assert_eq!(partial["explanation"], detail);
    assert_eq!(partial["next_after"], first["next_after"]);
    let rest = read(&[
        "context",
        "--source",
        path,
        "--explain",
        "--at",
        partial["pin"].as_str().unwrap(),
        "--after",
        &partial["next_after"].to_string(),
    ]);
    assert_eq!(
        rest["explanation"]["routes"][1],
        json!({"receipt":direct["receipt"],"input_ids":[]})
    );
    assert_eq!(rest["next_after"], Value::Null);
    assert_eq!(fresh["notes"].as_array().unwrap().len(), 7);
    write(&["note", "Stale report", "--withdraws", receipt]);
    let fresh = read(&["context", "--topic", topic]);
    assert_eq!(fresh["matches"], json!([]));
    assert_eq!(fresh["withdrawn_matches"][0]["withdrawn"], true);
    assert_eq!(fresh["withdrawn_matches"][0]["via"]["withdrawn"], false);
}
