use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{AnyConnection, Connection, Row, any::AnyRow, query, query_scalar};
use std::collections::HashMap;
use uuid::Uuid;

pub mod context;
pub mod evidence;
pub mod navigation;
pub mod review;
pub const SCHEMA: i64 = 4;
const INTAKE: &str = include_str!("../migrations/001-intake.sql");
const REVIEW: &str = include_str!("../migrations/002-review.sql");
const EVIDENCE: &str = include_str!("../migrations/003-evidence.sql");
const PARTS: &str = include_str!("../migrations/004-parts.sql");

#[derive(Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub last_event: i64,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Challenges(Uuid),
    Corroborates(Uuid),
    Corrects(Uuid),
    Withdraws(Uuid),
}

impl Relation {
    fn target(&self) -> Uuid {
        match self {
            Self::Challenges(id)
            | Self::Corroborates(id)
            | Self::Corrects(id)
            | Self::Withdraws(id) => *id,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Finding {
    pub note: String,
    pub source: Option<String>,
    pub source_revision: Option<String>,
    pub relation: Option<Relation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence: Option<evidence::Attachment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Receipt {
    pub project: String,
    pub receipt: String,
    pub event: i64,
    pub actor: String,
    pub request: String,
    pub run: String,
    pub client_build: String,
    pub received_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_under: Option<i64>,
    pub state: &'static str,
    pub finding: Finding,
}

#[derive(Serialize)]
pub struct Thread {
    pub original: Receipt,
    pub replies: Vec<Receipt>,
}

#[derive(Serialize)]
pub struct View {
    pub project: String,
    pub through: i64,
    pub unlinked_pending: i64,
    pub threads: Vec<Thread>,
    pub next_cursor: Option<String>,
    #[serde(flatten)]
    pub account: review::Account,
}

impl Receipt {
    fn read(row: AnyRow) -> Result<Self> {
        Ok(Self {
            project: row.try_get("project_id")?,
            receipt: row.try_get("id")?,
            event: row.try_get("event")?,
            actor: row.try_get("actor")?,
            request: row.try_get("request_id")?,
            run: row.try_get("run_id")?,
            client_build: row.try_get("client_build")?,
            received_at: row.try_get("received_at")?,
            received_under: row.try_get("received_under")?,
            state: "pending",
            finding: serde_json::from_str(row.try_get("finding")?)?,
        })
    }
}

pub struct Store {
    db: AnyConnection,
    actor: String,
    postgres_endpoint: Option<(String, u16)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SchemaMode {
    Check,
    CreateLocal,
    Migrate,
}

impl Store {
    pub async fn open(url: &str, initialize: bool) -> Result<Self> {
        let mode = if initialize {
            SchemaMode::Migrate
        } else {
            SchemaMode::Check
        };
        Self::open_with(url, mode).await
    }

    pub async fn open_with(url: &str, mode: SchemaMode) -> Result<Self> {
        sqlx::any::install_default_drivers();
        // PostgreSQL driver errors can include connection details. Do not
        // propagate them through the CLI's full error-chain formatter.
        let mut db = AnyConnection::connect(url).await.map_err(|err| {
            if url.starts_with("sqlite:") {
                anyhow::Error::new(err).context("cannot connect to the selected store")
            } else {
                let reason = match &err {
                    sqlx::Error::Tls(_) => "TLS verification failed",
                    sqlx::Error::Configuration(_) => "invalid connection settings",
                    sqlx::Error::Io(_) => "connection or TLS failure",
                    sqlx::Error::Database(db) => match db.code().as_deref() {
                        Some("28P01" | "28000") => "authentication failed",
                        Some("3D000") => "database not found",
                        _ => "server rejected the connection",
                    },
                    _ => "check connection settings and TLS",
                };
                anyhow::anyhow!("cannot connect to the selected PostgreSQL store: {reason}")
            }
        })?;
        let (actor, postgres_endpoint) = if db.backend_name() == "PostgreSQL" {
            let actor = query_scalar("SELECT CAST(session_user AS TEXT)")
                .fetch_one(&mut db)
                .await?;
            // Use the driver's port defaults, including PGPORT. Never keep
            // userinfo, credentials or connection parameters in the fingerprint.
            let options = url
                .parse::<sqlx::postgres::PgConnectOptions>()
                .map_err(|_| anyhow::anyhow!("invalid PostgreSQL endpoint"))?;
            (
                actor,
                Some((options.get_host().to_owned(), options.get_port())),
            )
        } else {
            (
                whoami::fallible::username().context("cannot identify the local user")?,
                None,
            )
        };
        let mut store = Self {
            db,
            actor,
            postgres_endpoint,
        };
        store.check_schema(mode).await?;
        Ok(store)
    }

    fn begin_statement(&self, write: bool) -> &'static str {
        // After a lock wait, the next query must see the previous writer's commit.
        match (self.postgres_endpoint.is_some(), write) {
            (true, _) => "BEGIN ISOLATION LEVEL READ COMMITTED",
            (false, true) => "BEGIN IMMEDIATE",
            (false, false) => "BEGIN",
        }
    }

    async fn check_schema(&mut self, mode: SchemaMode) -> Result<()> {
        let postgres = self.postgres_endpoint.is_some();
        let initialize =
            mode == SchemaMode::Migrate || (!postgres && mode == SchemaMode::CreateLocal);
        let migrations = [INTAKE, REVIEW, EVIDENCE, PARTS];
        let checksums =
            migrations.map(|sql| format!("{:x}", Sha256::digest(sql.replace("\r\n", "\n"))));
        let mut tx = self.db.begin_with(self.begin_statement(initialize)).await?;
        if postgres && initialize {
            query("SELECT pg_advisory_xact_lock(hashtext('simplex_schema'))")
                .execute(&mut *tx)
                .await?;
        }
        let exists = if postgres {
            "SELECT count(*) FROM information_schema.tables
             WHERE table_schema = current_schema() AND table_name = 'simplex_schema'"
        } else {
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'simplex_schema'"
        };
        let fresh = query_scalar::<_, i64>(exists).fetch_one(&mut *tx).await? == 0;
        if fresh {
            ensure!(
                initialize,
                "store not initialized; ask the maintainer to initialize it"
            );
            sqlx::raw_sql(INTAKE).execute(&mut *tx).await?;
            query("INSERT INTO simplex_schema (version, checksum) VALUES ($1, $2)")
                .bind(1_i64)
                .bind(&checksums[0])
                .execute(&mut *tx)
                .await?;
        }
        let rows = query("SELECT version, checksum FROM simplex_schema ORDER BY version")
            .fetch_all(&mut *tx)
            .await?;
        let version: i64 = rows
            .last()
            .context("missing store schema version")?
            .try_get("version")?;
        ensure!(
            version <= SCHEMA && rows.len() <= checksums.len(),
            "incompatible store schema: found {version}; this client requires version {SCHEMA}; contact the maintainer"
        );
        for (i, row) in rows.iter().enumerate() {
            ensure!(
                row.try_get::<i64, _>("version")? == i as i64 + 1
                    && row.try_get::<String, _>("checksum")? == checksums[i],
                "store migration checksum or version mismatch"
            );
        }
        for i in rows.len()..migrations.len() {
            ensure!(
                fresh || mode == SchemaMode::Migrate,
                "store schema {}; this client requires version {SCHEMA}; contact the maintainer",
                rows.len()
            );
            sqlx::raw_sql(migrations[i]).execute(&mut *tx).await?;
            query("INSERT INTO simplex_schema (version, checksum) VALUES ($1, $2)")
                .bind(i as i64 + 1)
                .bind(&checksums[i])
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    pub async fn create(&mut self, name: &str) -> Result<Project> {
        ensure!(
            !name.trim().is_empty() && name.trim() == name && Uuid::parse_str(name).is_err(),
            "choose a nonempty project name, not a UUID or a name with surrounding whitespace"
        );
        let id = Uuid::new_v4().to_string();
        let result = query(
            "INSERT INTO simplex_project (id, name) VALUES ($1, $2)
             ON CONFLICT (name) DO NOTHING",
        )
        .bind(&id)
        .bind(name)
        .execute(&mut self.db)
        .await?;
        ensure!(
            result.rows_affected() == 1,
            "project already exists: {name}"
        );
        Ok(Project {
            id,
            name: name.to_owned(),
            last_event: 0,
        })
    }

    pub async fn project(&mut self, selector: &str) -> Result<Project> {
        let selector = Uuid::parse_str(selector)
            .map(|id| id.to_string())
            .unwrap_or_else(|_| selector.to_owned());
        let row =
            query("SELECT id, name, last_event FROM simplex_project WHERE name = $1 OR id = $1")
                .bind(&selector)
                .fetch_optional(&mut self.db)
                .await?
                .with_context(|| format!("unknown project: {selector}"))?;
        Ok(Project {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            last_event: row.try_get("last_event")?,
        })
    }

    /// Recheck the connected location, not a profile name or a UUID that a
    /// backup also contains. This is a route guard, not proof of provenance.
    pub async fn destination(&mut self, project: &Project) -> Result<String> {
        let identity = if let Some(endpoint) = &self.postgres_endpoint {
            let row = query(
                "SELECT current_database()::text, current_schema()::text,
                        'simplex_project'::regclass::oid::bigint",
            )
            .fetch_one(&mut self.db)
            .await?;
            let database: String = row.try_get(0)?;
            let schema: String = row.try_get(1)?;
            let table: i64 = row.try_get(2)?;
            serde_json::to_vec(&("postgres", endpoint, database, schema, table, &project.id))?
        } else {
            let file: String =
                query_scalar("SELECT file FROM pragma_database_list WHERE name='main'")
                    .fetch_one(&mut self.db)
                    .await?;
            ensure!(!file.is_empty(), "expected a file-backed SQLite store");
            let path = std::fs::canonicalize(file).context("cannot identify SQLite store")?;
            serde_json::to_vec(&("sqlite", path, &project.id))?
        };
        Ok(format!("v1:{}", evidence::digest(&identity)))
    }

    pub async fn check_destination(&mut self, project: &Project, expected: &str) -> Result<String> {
        let destination = self.destination(project).await?;
        ensure!(
            expected == destination,
            "destination_mismatch: check the approved store and project before continuing"
        );
        Ok(destination)
    }

    pub async fn submit(
        &mut self,
        project: &Project,
        finding: Finding,
        request: Uuid,
        run: &str,
        build: &str,
    ) -> Result<Receipt> {
        self.submit_with_content(project, finding, request, run, build, None)
            .await
    }

    pub async fn submit_with_content(
        &mut self,
        project: &Project,
        finding: Finding,
        request: Uuid,
        run: &str,
        build: &str,
        content: Option<&[u8]>,
    ) -> Result<Receipt> {
        ensure!(
            !finding.note.trim().is_empty(),
            "a finding needs a nonempty sentence"
        );
        evidence::validate(&finding, content)?;
        let mut tx = self.db.begin_with(self.begin_statement(true)).await?;
        // Rolling back a retry also returns the unused event number.
        let event: i64 = query_scalar(
            "UPDATE simplex_project SET last_event = last_event + 1
             WHERE id = $1 RETURNING last_event",
        )
        .bind(&project.id)
        .fetch_one(&mut *tx)
        .await?;
        if let Some(previous) = by_request(&mut tx, &project.id, &self.actor, request).await? {
            tx.rollback().await?;
            ensure!(
                previous.finding == finding,
                "request_conflict: same key, different finding"
            );
            return Ok(previous);
        }
        ensure!(
            review::published(&mut tx, &project.id, &self.actor, request)
                .await?
                .is_none(),
            "request_conflict: key used for publication"
        );
        let received_under = review::head(&mut tx, &project.id, event - 1).await?;
        if let Some((id, _)) = context::connection(&finding) {
            let original = query("SELECT id FROM simplex_receipt WHERE project_id=$1 AND id=$2")
                .bind(&project.id)
                .bind(id.to_string())
                .fetch_optional(&mut *tx)
                .await?;
            ensure!(
                original.is_some(),
                "no such contribution in this project: {id}"
            );
        }
        if let Some(pin) = &finding.basis {
            review::cutoff(&mut tx, project, pin, true).await?;
        }
        let related = finding.relation.as_ref().map(|r| r.target().to_string());
        ensure!(
            finding.part.is_none() || related.is_some(),
            "a part needs a related receipt"
        );
        if let Some(id) = &related {
            let found = query(
                "SELECT actor, finding FROM simplex_receipt WHERE project_id = $1 AND id = $2",
            )
            .bind(&project.id)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            let row = found
                .with_context(|| format!("related receipt not found in this project: {id}"))?;
            if matches!(finding.relation, Some(Relation::Withdraws(_))) {
                ensure!(
                    row.try_get::<&str, _>("actor")? == self.actor,
                    "only the original actor can withdraw a finding; use --challenges instead"
                );
            }
            if let Some(part) = &finding.part {
                let parent: Finding = serde_json::from_str(row.try_get("finding")?)?;
                review::span(&parent.note, part)?;
            }
        }
        if let (Some(attachment), Some(bytes)) = (&finding.evidence, content) {
            evidence::retain(&mut tx, &project.id, attachment, bytes).await?;
        }
        // Override the v1 default without changing the migration checksum.
        // PostgreSQL's CURRENT_TIMESTAMP is fixed before waiting for the lock.
        let received_at = if self.postgres_endpoint.is_some() {
            r#"to_char(clock_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"')"#
        } else {
            "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')"
        };
        let insert = format!(
            "INSERT INTO simplex_receipt
             (project_id, id, event, actor, request_id, run_id, client_build, finding, related_id, received_under, received_at)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,{received_at}) RETURNING *"
        );
        let row = query(&insert)
            .bind(&project.id)
            .bind(Uuid::new_v4().to_string())
            .bind(event)
            .bind(&self.actor)
            .bind(request.to_string())
            .bind(run)
            .bind(build)
            .bind(serde_json::to_string(&finding)?)
            .bind(related)
            .bind(received_under)
            .fetch_one(&mut *tx)
            .await?;
        let receipt = Receipt::read(row)?;
        tx.commit().await?;
        Ok(receipt)
    }

    pub async fn receipt(&mut self, project: &Project, id: Uuid) -> Result<Receipt> {
        let row = query("SELECT * FROM simplex_receipt WHERE project_id = $1 AND id = $2")
            .bind(&project.id)
            .bind(id.to_string())
            .fetch_optional(&mut self.db)
            .await?
            .context("receipt not found in this project")?;
        Receipt::read(row)
    }

    pub async fn request(&mut self, project: &Project, request: Uuid) -> Result<Receipt> {
        by_request(&mut self.db, &project.id, &self.actor, request)
            .await?
            .context("request not found for this actor and project")
    }

    pub async fn view(
        &mut self,
        project: &Project,
        focus: Option<Uuid>,
        offset: i64,
        through: i64,
        limit: i64,
    ) -> Result<View> {
        ensure!(
            0 <= offset && offset <= through && through <= project.last_event,
            "invalid view cutoff or offset"
        );
        ensure!(
            (1..=500).contains(&limit),
            "expected a page size from 1 to 500"
        );
        // Parents always precede replies. Assign even deeply nested replies in
        // one metadata scan rather than recursively rescanning the project.
        let rows = query(
            "SELECT id, related_id, event FROM simplex_receipt
             WHERE project_id = $1 AND event <= $2 ORDER BY event",
        )
        .bind(&project.id)
        .bind(through)
        .fetch_all(&mut self.db)
        .await?;
        let mut roots = HashMap::<String, usize>::new();
        let mut groups = Vec::<Vec<i64>>::new();
        for row in rows {
            let group = match row.try_get::<Option<String>, _>("related_id")? {
                Some(parent) => *roots.get(&parent).context("missing original for reply")?,
                None => {
                    groups.push(Vec::new());
                    groups.len() - 1
                }
            };
            roots.insert(row.try_get("id")?, group);
            groups[group].push(row.try_get("event")?);
        }
        let account = self.account(project, through, true).await?;
        let unlinked_pending = roots
            .iter()
            .filter(|(id, index)| {
                groups[**index].len() == 1 && !account.considered.contains_key(id.as_str())
            })
            .count() as i64;
        let total = groups.len() as i64;
        let selected = if let Some(id) = focus {
            let group = roots
                .get(&id.to_string())
                .context("receipt not found in this project")?;
            vec![groups.swap_remove(*group)]
        } else {
            groups.sort_unstable_by_key(|group| std::cmp::Reverse(group.last().copied()));
            groups
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect()
        };
        let events: Vec<_> = selected.iter().flatten().copied().collect();
        let mut receipts = self.receipts_at(project, &events).await?;
        let mut threads = Vec::new();
        for group in selected {
            let mut items = group
                .into_iter()
                .map(|event| receipts.remove(&event).context("missing receipt in view"));
            let original = items.next().context("empty thread")??;
            threads.push(Thread {
                original,
                replies: items.collect::<Result<_>>()?,
            });
        }
        let next = offset + threads.len() as i64;
        Ok(View {
            account,
            project: project.id.clone(),
            through,
            unlinked_pending,
            threads,
            next_cursor: (focus.is_none() && next < total)
                .then(|| format!("view:{}:{next}:{through}", project.id)),
        })
    }

    async fn receipts_at(
        &mut self,
        project: &Project,
        events: &[i64],
    ) -> Result<HashMap<i64, Receipt>> {
        // Numbered placeholders work with both drivers. Bound the batch even
        // when one thread spans thousands of events.
        let mut receipts = HashMap::new();
        for batch in events.chunks(500) {
            let slots = (2..=batch.len() + 1)
                .map(|i| format!("${i}"))
                .collect::<Vec<_>>()
                .join(",");
            let sql = format!(
                "SELECT * FROM simplex_receipt WHERE project_id = $1 AND event IN ({slots})"
            );
            let mut read = query(&sql).bind(&project.id);
            for event in batch {
                read = read.bind(*event);
            }
            for row in read.fetch_all(&mut self.db).await? {
                let receipt = Receipt::read(row)?;
                receipts.insert(receipt.event, receipt);
            }
        }
        Ok(receipts)
    }

    pub async fn inbox_page(
        &mut self,
        project: &Project,
        after: i64,
        through: i64,
        limit: i64,
    ) -> Result<(Vec<Receipt>, Option<String>)> {
        ensure!(
            0 <= after && after <= through && through <= project.last_event,
            "expected 0 <= after <= through <= {}",
            project.last_event
        );
        ensure!(
            (1..=500).contains(&limit),
            "expected a page size from 1 to 500"
        );
        let mut rows = query(
            "SELECT * FROM simplex_receipt WHERE project_id = $1
             AND event > $2 AND event <= $3 ORDER BY event LIMIT $4",
        )
        .bind(&project.id)
        .bind(after)
        .bind(through)
        .bind(limit + 1)
        .fetch_all(&mut self.db)
        .await?;
        let more = rows.len() > limit as usize;
        rows.truncate(limit as usize);
        let receipts = rows
            .into_iter()
            .map(Receipt::read)
            .collect::<Result<Vec<_>>>()?;
        let next = receipts
            .last()
            .filter(|_| more)
            .map(|last| format!("{}:{}:{through}", project.id, last.event));
        Ok((receipts, next))
    }

    pub async fn inbox(
        &mut self,
        project: &Project,
        after: i64,
        through: i64,
        limit: i64,
    ) -> Result<Vec<Receipt>> {
        Ok(self.inbox_page(project, after, through, limit).await?.0)
    }
}

async fn by_request(
    db: &mut AnyConnection,
    project: &str,
    actor: &str,
    request: Uuid,
) -> Result<Option<Receipt>> {
    query("SELECT * FROM simplex_receipt WHERE project_id = $1 AND actor = $2 AND request_id = $3")
        .bind(project)
        .bind(actor)
        .bind(request.to_string())
        .fetch_optional(db)
        .await?
        .map(Receipt::read)
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_different_actor_can_challenge_but_not_withdraw() -> Result<()> {
        let mut store = Store::open("sqlite::memory:", true).await?;
        let project = store.create("actors").await?;
        let mut report: Finding = serde_json::from_str(r#"{"note":"Keep the cache."}"#)?;
        let receipt = store
            .submit(&project, report.clone(), Uuid::new_v4(), "one", "test")
            .await?;
        let id = receipt.receipt.parse()?;
        store.actor.push_str("-peer");
        report.note = "Recheck the cache.".into();
        report.relation = Some(Relation::Withdraws(id));
        let result = store
            .submit(&project, report.clone(), Uuid::new_v4(), "two", "test")
            .await;
        assert!(result.is_err_and(|e| e.to_string().contains("original actor")));
        report.relation = Some(Relation::Challenges(id));
        assert_eq!(
            store
                .submit(&project, report, Uuid::new_v4(), "two", "test")
                .await?
                .event,
            2
        );
        Ok(())
    }

    #[tokio::test]
    async fn receipt_failure_rolls_back_retained_bytes_and_allows_retry() -> Result<()> {
        let mut store = Store::open("sqlite::memory:", true).await?;
        let project = store.create("interrupted").await?;
        let key = Uuid::new_v4();
        let bytes = b"two passed";
        let finding = Finding {
            note: "Check the run".into(),
            source: Some("run.log".into()),
            source_revision: Some("8".into()),
            relation: None,
            basis: None,
            evidence: Some(evidence::Attachment::from_bytes(bytes)),
            part: None,
        };
        query(
            "CREATE TRIGGER interrupt AFTER INSERT ON simplex_receipt
             WHEN EXISTS (SELECT 1 FROM simplex_evidence WHERE project_id=NEW.project_id)
             BEGIN SELECT RAISE(ABORT, 'interrupted after retention'); END",
        )
        .execute(&mut store.db)
        .await?;
        let error = store
            .submit_with_content(&project, finding.clone(), key, "run", "test", Some(bytes))
            .await
            .err()
            .expect("the trigger must see retained bytes in the receipt transaction");
        assert!(error.to_string().contains("interrupted after retention"));
        for sql in [
            "SELECT count(*) FROM simplex_evidence",
            "SELECT count(*) FROM simplex_receipt",
        ] {
            assert_eq!(
                query_scalar::<_, i64>(sql).fetch_one(&mut store.db).await?,
                0
            );
        }
        assert_eq!(store.project(&project.id).await?.last_event, 0);

        query("DROP TRIGGER interrupt")
            .execute(&mut store.db)
            .await?;
        let retry = store
            .submit_with_content(&project, finding, key, "retry", "test", Some(bytes))
            .await?;
        assert_eq!(retry.event, 1);
        assert_eq!(store.request(&project, key).await?.receipt, retry.receipt);
        let current = store.project(&project.id).await?;
        let (_, recovered) = store
            .evidence(&current, retry.receipt.parse()?, current.last_event, None)
            .await?;
        assert_eq!(recovered, bytes);
        Ok(())
    }

    #[tokio::test]
    async fn migrating_a_legacy_store_preserves_the_receipt_without_guessing_basis() -> Result<()> {
        let mut store = Store::open("sqlite::memory:", true).await?;
        let p = store.create("legacy").await?;
        sqlx::raw_sql(
            "DROP TABLE simplex_claim_part; DROP TABLE simplex_evidence; DROP TABLE simplex_claim_input; DROP TABLE simplex_revision; DROP INDEX simplex_related;
                       ALTER TABLE simplex_receipt DROP COLUMN received_under;
                       DELETE FROM simplex_schema WHERE version>1;",
        )
        .execute(&mut store.db)
        .await?;
        let key = Uuid::new_v4();
        let id = Uuid::new_v4();
        let note = r#"{"note":"old","source":null,"source_revision":null,"relation":null}"#;
        query("INSERT INTO simplex_receipt(project_id,id,event,actor,request_id,run_id,client_build,finding)
               VALUES($1,$2,1,$3,$4,'legacy','test',$5)")
            .bind(&p.id).bind(id.to_string()).bind(&store.actor).bind(key.to_string()).bind(note)
            .execute(&mut store.db).await?;
        query("UPDATE simplex_project SET last_event=1")
            .execute(&mut store.db)
            .await?;
        assert!(store.check_schema(SchemaMode::Check).await.is_err());
        assert!(store.check_schema(SchemaMode::CreateLocal).await.is_err());
        store.check_schema(SchemaMode::Migrate).await?;
        store.check_schema(SchemaMode::Migrate).await?;
        let original = store.receipt(&p, id).await?;
        assert!(original.received_under.is_none());
        assert!(original.finding.basis.is_none());
        let migrated = store.project(&p.id).await?;
        let page = store.changes_page(&migrated, None, None, None, 1).await?;
        assert_eq!(page.read_through, 1);
        assert!(
            matches!(page.events.as_slice(), [review::ProjectEvent::Receipt(r)]
            if r.receipt == original.receipt && r.received_under.is_none())
        );
        let retry = store
            .submit(&p, serde_json::from_str(note)?, key, "new", "test")
            .await?;
        assert_eq!(
            serde_json::to_value(original)?,
            serde_json::to_value(retry)?
        );
        Ok(())
    }

    #[tokio::test]
    async fn one_deep_thread_survives_multiple_fetch_batches() -> Result<()> {
        let mut store = Store::open("sqlite::memory:", true).await?;
        let project = store.create("nested").await?;
        let mut parent = None;
        for i in 0..502 {
            let finding = Finding {
                note: i.to_string(),
                source: None,
                source_revision: None,
                relation: parent.map(Relation::Corrects),
                basis: None,
                evidence: None,
                part: None,
            };
            let receipt = store
                .submit(&project, finding, Uuid::new_v4(), "test", "test")
                .await?;
            parent = Some(receipt.receipt.parse()?);
        }
        let project = store.project("nested").await?;
        let view = store
            .view(&project, parent, 0, project.last_event, 1)
            .await?;
        assert_eq!(view.threads.len(), 1);
        let thread = &view.threads[0];
        assert_eq!(thread.original.event, 1);
        assert_eq!(thread.replies.len(), 501);
        for (i, reply) in thread.replies.iter().enumerate() {
            assert_eq!(reply.event, i as i64 + 2);
        }
        Ok(())
    }
}
