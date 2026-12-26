//! Append-only, project-scoped changes. A stored receipt is never rewritten.
use super::navigation::{Comparison, Kind, Link, Outcome};
use super::{Project, Receipt, Relation, Store, by_request};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{AnyConnection, Connection, Row, any::AnyRow, query, query_scalar};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

mod changes;
mod plan;
mod sets;
mod withdrawal;
pub use changes::{ChangesPage, ProjectEvent};
pub use plan::Plan;
pub use sets::{SetPreview, SetPublication};
pub use withdrawal::WithdrawalRead;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub id: String,
    pub text: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<String>,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub source: String,
    pub revision: String,
    pub passage: String,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, PartialEq, Copy, Clone)]
#[serde(rename_all = "snake_case")]
pub enum Disposition {
    Incorporated,
    NoChange,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub receipt: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub disposition: Disposition,
    pub reason: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub project: Uuid,
    pub base: i64,
    pub claim: Claim,
    pub inputs: Vec<Input>,
    pub evidence: Vec<Evidence>,
    pub reason: String,
    pub holds: String,
    pub unknown: String,
    pub next: String,
}

impl Change {
    /// Expand only explicit requests in a draft. Stored evidence always needs
    /// a concrete digest, even when a publication is read back for a retry.
    pub fn fill_evidence_digests(&mut self) {
        for evidence in &mut self.evidence {
            if evidence.sha256 == "auto" {
                evidence.sha256 = super::evidence::digest(evidence.passage.as_bytes());
            }
        }
    }

    fn verify_evidence(&self) -> Result<()> {
        ensure!(
            !self.evidence.is_empty()
                && self
                    .evidence
                    .iter()
                    .all(|e| [&e.source, &e.revision, &e.passage]
                        .iter()
                        .all(|v| !v.trim().is_empty())),
            "retain at least one nonempty passage with its source and revision"
        );
        for evidence in &self.evidence {
            ensure!(
                super::evidence::digest(evidence.passage.as_bytes()) == evidence.sha256,
                "evidence digest mismatch for {} at {}",
                evidence.source,
                evidence.revision
            );
        }
        Ok(())
    }

    fn selected(&self) -> impl Iterator<Item = Uuid> + '_ {
        self.inputs.iter().map(|input| input.receipt)
    }
}

#[derive(Serialize)]
pub struct Preview {
    pub digest: String,
    pub candidate: Change,
    pub inputs: Vec<Receipt>,
    pub challenges: Vec<Receipt>,
}

#[derive(Serialize)]
pub struct Publication {
    pub revision: i64,
    pub event: i64,
    pub reviewer: String,
    pub request: String,
    pub digest: String,
    pub change: Change,
}

#[derive(Serialize)]
pub struct HistoryPage {
    pub project: String,
    pub pin: String,
    pub through: i64,
    pub revision: i64,
    pub after_revision: i64,
    pub revisions: Vec<Publication>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize)]
pub struct Reading {
    pub last_reviewed: i64,
    pub carried_forward: bool,
    pub change: Change,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub challenges: Option<Vec<Receipt>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison_result: Option<Outcome>,
}

#[derive(Serialize)]
pub struct Account {
    pub revision: i64,
    pub pin: String,
    pub claims: BTreeMap<String, Reading>,
    pub considered: BTreeMap<String, Evaluation>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub considered_parts: BTreeMap<String, BTreeMap<String, Evaluation>>,
}

// For requested receipts only, remember each claim's last selection at
// this cutoff. Current claim inputs and the last evaluation across all
// claims both omit earlier selections that still attract challenges.
pub(super) type Selections = HashMap<String, BTreeMap<String, i64>>;

#[derive(Serialize)]
pub(super) struct EarlierInputs {
    revision: i64,
    inputs: Vec<Input>,
}

#[derive(Serialize)]
pub struct Evaluation {
    pub revision: i64,
    pub claim: String,
    pub disposition: Disposition,
    pub reason: String,
}

pub enum ReportFilter {
    All,
    Pending,
    One(Uuid),
}

#[derive(Serialize)]
pub struct ReportPage {
    pub project: String,
    pub through: i64,
    pub pin: String,
    pub reports: Vec<Report>,
    pub next_cursor: Option<String>,
}

#[derive(Serialize)]
pub struct Report {
    pub arrival: Receipt,
    #[serde(flatten)]
    review: ReportReview,
}

#[derive(Default, Serialize)]
struct ReportReview {
    coverage: Coverage,
    evaluations: Vec<Judgment>,
    open_challenges: Vec<String>,
}

impl ReportReview {
    fn pending(&self) -> bool {
        self.coverage != Coverage::Whole || !self.open_challenges.is_empty()
    }
}

#[derive(Default, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Coverage {
    #[default]
    None,
    Partial,
    Whole,
}

#[derive(Serialize)]
struct Judgment {
    revision: i64,
    claim: String,
    #[serde(flatten)]
    input: Input,
}

pub(super) async fn head(db: &mut AnyConnection, project: &str, through: i64) -> Result<i64> {
    // Publication events and revisions advance together. Seek to the last
    // one at this cutoff using the (project_id, event) index on either store.
    Ok(query_scalar(
        "SELECT revision FROM simplex_revision WHERE project_id=$1 AND event <= $2
         ORDER BY event DESC LIMIT 1",
    )
    .bind(project)
    .bind(through)
    .fetch_optional(db)
    .await?
    .unwrap_or(0))
}

async fn revision_event(
    db: &mut AnyConnection,
    project: &str,
    revision: i64,
    through: i64,
) -> Result<i64> {
    if revision == 0 {
        return Ok(0);
    }
    query_scalar(
        "SELECT event FROM simplex_revision WHERE project_id=$1 AND revision=$2 AND event <= $3",
    )
    .bind(project)
    .bind(revision)
    .bind(through)
    .fetch_optional(db)
    .await?
    .context("invalid revision pin")
}

async fn position(
    db: &mut AnyConnection,
    project: &Project,
    pin: &str,
    reviewed_only: bool,
) -> Result<(i64, i64)> {
    let (kind, rest) = pin.split_once(':').context("expected a Simplex pin")?;
    let (id, rest) = rest
        .split_once(':')
        .context("expected a project and revision")?;
    ensure!(id == project.id, "pin belongs to a different project");
    if kind == "rev" {
        ensure!(
            reviewed_only,
            "expected a view pin from 'simplex view'; a revision pin omits arrivals"
        );
        let revision = rest.parse::<i64>()?;
        let event = revision_event(db, id, revision, project.last_event).await?;
        return Ok((revision, event));
    }
    ensure!(kind == "at", "expected a view pin");
    let (revision, through) = rest
        .split_once(':')
        .context("expected at:project:revision:through")?;
    let through = through.parse::<i64>()?;
    let revision = revision.parse::<i64>()?;
    ensure!(
        (0..=project.last_event).contains(&through) && head(db, id, through).await? == revision,
        "invalid view pin"
    );
    Ok((revision, through))
}

pub(super) async fn cutoff(
    db: &mut AnyConnection,
    project: &Project,
    pin: &str,
    reviewed_only: bool,
) -> Result<i64> {
    Ok(position(db, project, pin, reviewed_only).await?.1)
}

impl Publication {
    fn check_position(&self, project: &Project, base: i64, previous: i64) -> Result<()> {
        ensure!(
            self.revision == base + 1
                && self.change.base == base
                && self.change.project.to_string() == project.id
                && self.event > previous,
            "inconsistent reviewed history at revision {}",
            base + 1
        );
        Ok(())
    }

    pub(super) fn read(row: AnyRow) -> Result<Self> {
        let change: Change = serde_json::from_str(row.try_get("change_json")?)?;
        change.verify_evidence()?;
        Ok(Self {
            revision: row.try_get("revision")?,
            event: row.try_get("event")?,
            reviewer: row.try_get("actor")?,
            request: row.try_get("request_id")?,
            digest: row.try_get("digest")?,
            change,
        })
    }
}

pub(super) async fn published(
    db: &mut AnyConnection,
    project: &str,
    actor: &str,
    key: Uuid,
) -> Result<Option<Publication>> {
    query("SELECT * FROM simplex_revision WHERE project_id=$1 AND actor=$2 AND request_id=$3")
        .bind(project)
        .bind(actor)
        .bind(key.to_string())
        .fetch_optional(db)
        .await?
        .map(Publication::read)
        .transpose()
}

// Walk down from the selected inputs only. Publishing holds the project write
// lock, so avoid loading every unrelated thread to find a new correction.
async fn related(
    db: &mut AnyConnection,
    project: &str,
    through: i64,
    selected: &[Uuid],
) -> Result<Related> {
    let mut records = HashMap::new();
    let mut children = HashMap::<Uuid, Vec<Uuid>>::new();
    for batch in selected.chunks(500) {
        let slots = (3..=batch.len() + 2)
            .map(|i| format!("${i}"))
            .collect::<Vec<_>>()
            .join(",");
        // CROSS JOIN keeps SQLite from scanning every event once per parent.
        let sql = format!(
            "WITH RECURSIVE linked(id) AS (
                 SELECT id FROM simplex_receipt
                 WHERE project_id=$1 AND event <= $2 AND id IN ({slots})
                 UNION
                 SELECT r.id FROM linked CROSS JOIN simplex_receipt r
                 WHERE r.project_id=$1 AND r.related_id=linked.id AND r.event <= $2
             )
             SELECT r.* FROM linked CROSS JOIN simplex_receipt r
             WHERE r.project_id=$1 AND r.id=linked.id"
        );
        let mut read = query(&sql).bind(project).bind(through);
        for id in batch {
            read = read.bind(id.to_string());
        }
        for row in read.fetch_all(&mut *db).await? {
            let id = Uuid::parse_str(row.try_get("id")?)?;
            if let std::collections::hash_map::Entry::Vacant(entry) = records.entry(id) {
                if let Some(parent) = row.try_get::<Option<&str>, _>("related_id")? {
                    children
                        .entry(Uuid::parse_str(parent)?)
                        .or_default()
                        .push(id);
                }
                entry.insert(Receipt::read(row)?);
            }
        }
    }
    Ok(Related { records, children })
}

struct Related {
    records: HashMap<Uuid, Receipt>,
    children: HashMap<Uuid, Vec<Uuid>>,
}

pub(super) fn span(text: &str, part: &str) -> Result<std::ops::Range<usize>> {
    let start = text
        .find(part)
        .context("part is not in the original receipt")?;
    ensure!(
        !part.trim().is_empty() && text.rfind(part) == Some(start),
        "part must be a unique nonempty excerpt"
    );
    Ok(start..start + part.len())
}

fn overlaps(text: &str, a: Option<&str>, b: Option<&str>) -> Result<bool> {
    let (Some(a), Some(b)) = (a, b) else {
        return Ok(true);
    };
    let (a, b) = (span(text, a)?, span(text, b)?);
    Ok(a.start < b.end && b.start < a.end)
}

type Scopes = HashMap<Uuid, Vec<Option<String>>>;

// A new evaluation can select just the correction. Keep watching prior inputs
// for that claim without representing them as freshly evaluated.
async fn claim_inputs(
    db: &mut AnyConnection,
    project: &str,
    revision: i64,
    claim: Option<&str>,
) -> Result<BTreeMap<String, Scopes>> {
    let mut inputs = BTreeMap::<String, Scopes>::new();
    let rows = query(
        "SELECT claim_id, receipt_id, CAST(NULL AS TEXT) AS part FROM simplex_claim_input
         WHERE project_id=$1 AND first_revision <= $2 AND (claim_id=$3 OR $3 IS NULL)
         UNION ALL SELECT claim_id, receipt_id, part FROM simplex_claim_part
         WHERE project_id=$1 AND revision <= $2 AND (claim_id=$3 OR $3 IS NULL)",
    )
    .bind(project)
    .bind(revision)
    .bind(claim)
    .fetch_all(db)
    .await?;
    for row in rows {
        inputs
            .entry(row.try_get("claim_id")?)
            .or_default()
            .entry(Uuid::parse_str(row.try_get("receipt_id")?)?)
            .or_default()
            .push(row.try_get("part")?);
    }
    Ok(inputs)
}

impl Related {
    fn challenges(&self, watched: Scopes) -> Result<Vec<Receipt>> {
        // A selected excerpt is a starting point, not a disposition for the
        // entire reply if we also reach it through another selected input.
        let mut reached = HashSet::new();
        let mut queue: Vec<_> = watched.keys().copied().collect();
        let mut pending = vec![];
        while let Some(id) = queue.pop() {
            for &child in self.children.get(&id).into_iter().flatten() {
                let receipt = &self.records[&child];
                if !reached.contains(&id)
                    && let (Some(parts), Some(part)) =
                        (watched.get(&id), receipt.finding.part.as_deref())
                {
                    let mut relevant = false;
                    for selected in parts {
                        if overlaps(
                            &self.records[&id].finding.note,
                            selected.as_deref(),
                            Some(part),
                        )? {
                            relevant = true;
                            break;
                        }
                    }
                    if !relevant {
                        continue;
                    }
                }
                if reached.insert(child) {
                    queue.push(child);
                    let evaluated_whole = watched
                        .get(&child)
                        .is_some_and(|parts| parts.iter().any(Option::is_none));
                    if !evaluated_whole
                        && matches!(
                            &receipt.finding.relation,
                            Some(
                                Relation::Challenges(_)
                                    | Relation::Corrects(_)
                                    | Relation::Withdraws(_)
                            )
                        )
                    {
                        pending.push(receipt.clone());
                    }
                }
            }
        }
        pending.sort_by_key(|receipt| receipt.event);
        Ok(pending)
    }

    fn selected_receipt(&self, input: &Input) -> Result<Receipt> {
        let id = input.receipt;
        let receipt = self
            .records
            .get(&id)
            .with_context(|| format!("unknown input: {id}"))?;
        if let Some(part) = &input.part {
            span(&receipt.finding.note, part)?;
        }
        if input.disposition == Disposition::Incorporated {
            for child in self.children.get(&id).into_iter().flatten() {
                let reply = &self.records[child].finding;
                if matches!(reply.relation, Some(Relation::Withdraws(_))) {
                    ensure!(
                        !overlaps(
                            &receipt.finding.note,
                            input.part.as_deref(),
                            reply.part.as_deref()
                        )?,
                        "review_changed: selected input withdrawn; review the remaining part or record no_change"
                    );
                }
            }
        }
        Ok(receipt.clone())
    }
}

async fn prepare(
    db: &mut AnyConnection,
    project: &Project,
    candidate: Change,
    through: i64,
    earlier: &[Preview],
) -> Result<Preview> {
    ensure!(
        candidate.project.to_string() == project.id,
        "change belongs to a different project"
    );
    // A set starts at one committed head. Distinct claims may link to earlier
    // members, but no preview may consult publications after this cutoff.
    let base = match earlier.first() {
        None => head(db, &project.id, through).await?,
        Some(first) => first.candidate.base,
    };
    ensure!(
        base.checked_add(earlier.len() as i64) == Some(candidate.base),
        "stale_base: review the current revision"
    );
    let claim = &candidate.claim;
    for text in [
        &claim.id,
        &claim.text,
        &claim.scope,
        &candidate.reason,
        &candidate.holds,
        &candidate.unknown,
        &candidate.next,
    ] {
        ensure!(
            !text.trim().is_empty(),
            "claim, scope and review grounds must not be empty"
        );
    }
    ensure!(
        claim
            .alternatives
            .iter()
            .all(|text| !text.trim().is_empty()),
        "empty alternative"
    );
    candidate.verify_evidence()?;
    claim.validate_links(db, &project.id, base, earlier).await?;
    let selected: Vec<_> = candidate.selected().collect();
    ensure!(
        !selected.is_empty()
            && selected.iter().collect::<HashSet<_>>().len() == selected.len()
            && candidate
                .inputs
                .iter()
                .all(|input| !input.reason.trim().is_empty()),
        "select distinct input receipts and explain each disposition"
    );
    let mut prior = claim_inputs(db, &project.id, base, Some(&claim.id)).await?;
    let mut watched = prior.remove(&claim.id).unwrap_or_default();
    for input in &candidate.inputs {
        watched
            .entry(input.receipt)
            .or_default()
            .push(input.part.clone());
    }
    let roots: Vec<_> = watched.keys().copied().collect();
    let linked = related(db, &project.id, through, &roots).await?;
    let inputs = candidate
        .inputs
        .iter()
        .map(|input| linked.selected_receipt(input))
        .collect::<Result<Vec<_>>>()?;
    let challenges = linked.challenges(watched)?;
    let digest = format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(&(&candidate, &inputs, &challenges))?)
    );
    Ok(Preview {
        digest,
        candidate,
        inputs,
        challenges,
    })
}

impl Store {
    pub async fn cutoff(
        &mut self,
        project: &Project,
        pin: &str,
        reviewed_only: bool,
    ) -> Result<i64> {
        cutoff(&mut self.db, project, pin, reviewed_only).await
    }

    pub async fn preview(&mut self, project: &Project, candidate: Change) -> Result<Preview> {
        prepare(&mut self.db, project, candidate, project.last_event, &[]).await
    }

    pub async fn publish(
        &mut self,
        project: &Project,
        change: Change,
        digest: &str,
        key: Uuid,
    ) -> Result<Publication> {
        let mut tx = self.db.begin_with(self.begin_statement(true)).await?;
        let event: i64 = query_scalar(
            "UPDATE simplex_project SET last_event=last_event+1
                                   WHERE id=$1 RETURNING last_event",
        )
        .bind(&project.id)
        .fetch_one(&mut *tx)
        .await?;
        if let Some(old) = published(&mut tx, &project.id, &self.actor, key).await? {
            tx.rollback().await?;
            ensure!(
                old.change == change && old.digest == digest,
                "request_conflict: different publication"
            );
            return Ok(old);
        }
        ensure!(
            by_request(&mut tx, &project.id, &self.actor, key)
                .await?
                .is_none(),
            "request_conflict: key used for submission"
        );
        let preview = prepare(&mut tx, project, change, event - 1, &[]).await?;
        ensure!(
            preview.digest == digest,
            "review_changed: candidate or inputs changed; preview again"
        );
        let result = Self::record(&mut tx, &self.actor, preview, event, key).await?;
        tx.commit().await?;
        Ok(result)
    }

    async fn record(
        db: &mut AnyConnection,
        actor: &str,
        preview: Preview,
        event: i64,
        key: Uuid,
    ) -> Result<Publication> {
        let project = preview.candidate.project.to_string();
        let row = query(
            "INSERT INTO simplex_revision
             (project_id, revision, event, actor, request_id, digest, change_json)
             VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING *",
        )
        .bind(&project)
        .bind(preview.candidate.base + 1)
        .bind(event)
        .bind(actor)
        .bind(key.to_string())
        .bind(&preview.digest)
        .bind(serde_json::to_string(&preview.candidate)?)
        .fetch_one(&mut *db)
        .await?;
        let result = Publication::read(row)?;
        for input in &result.change.inputs {
            if let Some(part) = &input.part {
                query("INSERT INTO simplex_claim_part (project_id,claim_id,receipt_id,revision,part) VALUES ($1,$2,$3,$4,$5)")
                    .bind(&project).bind(&result.change.claim.id).bind(input.receipt.to_string())
                    .bind(result.revision).bind(part).execute(&mut *db).await?;
                continue;
            }
            query(
                "INSERT INTO simplex_claim_input (project_id, claim_id, receipt_id, first_revision)
                 VALUES ($1,$2,$3,$4) ON CONFLICT (project_id, claim_id, receipt_id) DO NOTHING",
            )
            .bind(&project)
            .bind(&result.change.claim.id)
            .bind(input.receipt.to_string())
            .bind(result.revision)
            .execute(&mut *db)
            .await?;
        }
        Ok(result)
    }

    pub async fn history(&mut self, project: &Project, through: i64) -> Result<Vec<Publication>> {
        query(
            "SELECT * FROM simplex_revision WHERE project_id=$1 AND event <= $2 ORDER BY revision",
        )
        .bind(&project.id)
        .bind(through)
        .fetch_all(&mut self.db)
        .await?
        .into_iter()
        .map(Publication::read)
        .collect()
    }

    pub async fn history_page(
        &mut self,
        project: &Project,
        after: i64,
        at: Option<&str>,
        limit: i64,
    ) -> Result<HistoryPage> {
        ensure!(
            (1..=500).contains(&limit),
            "expected a page size from 1 to 500"
        );
        let (revision, through) = match at {
            Some(pin) => position(&mut self.db, project, pin, false).await?,
            None => (
                head(&mut self.db, &project.id, project.last_event).await?,
                project.last_event,
            ),
        };
        ensure!(
            (0..=revision).contains(&after),
            "expected 0 <= after-revision <= {revision}"
        );
        // Revisions are contiguous even when receipt events are interleaved.
        // Bound the primary-key range before loading any publication bodies.
        let end = after + limit.min(revision - after);
        let rows = query(
            "SELECT * FROM simplex_revision WHERE project_id=$1 AND revision > $2
             AND revision <= $3 AND event <= $4 ORDER BY revision",
        )
        .bind(&project.id)
        .bind(after)
        .bind(end)
        .bind(through)
        .fetch_all(&mut self.db)
        .await?;
        ensure!(
            rows.len() as i64 == end - after,
            "incomplete reviewed history"
        );
        let mut revisions = Vec::with_capacity(rows.len());
        let mut previous = revision_event(&mut self.db, &project.id, after, through)
            .await
            .context("missing history at after-revision")?;
        for (row, base) in rows.into_iter().zip(after..end) {
            let publication = Publication::read(row)?;
            publication.check_position(project, base, previous)?;
            previous = publication.event;
            revisions.push(publication);
        }
        let pin = format!("at:{}:{revision}:{through}", project.id);
        Ok(HistoryPage {
            project: project.id.clone(),
            through,
            revision,
            after_revision: after,
            revisions,
            next_cursor: (end < revision).then(|| format!("history:{end}:{pin}")),
            pin,
        })
    }

    async fn claim_challenges(
        &mut self,
        project: &Project,
        revision: i64,
        through: i64,
    ) -> Result<(BTreeMap<String, Vec<Receipt>>, HashMap<Uuid, Receipt>)> {
        let watched = claim_inputs(&mut self.db, &project.id, revision, None).await?;
        let selected: Vec<_> = watched
            .values()
            .flat_map(|scopes| scopes.keys().copied())
            .collect();
        let linked = related(&mut self.db, &project.id, through, &selected).await?;
        let challenges = watched
            .into_iter()
            .map(|(id, prior)| Ok((id, linked.challenges(prior)?)))
            .collect::<Result<_>>()?;
        Ok((challenges, linked.records))
    }

    async fn pending_page(
        &mut self,
        project: &Project,
        reviews: &HashMap<String, ReportReview>,
        after: i64,
        through: i64,
        limit: i64,
    ) -> Result<(Vec<Receipt>, Option<String>)> {
        // Count matching reports, not arrivals. Only load the bodies on this page.
        let rows = query(
            "SELECT id, event FROM simplex_receipt
             WHERE project_id=$1 AND event > $2 AND event <= $3 ORDER BY event",
        )
        .bind(&project.id)
        .bind(after)
        .bind(through)
        .fetch_all(&mut self.db)
        .await?;
        let mut events = Vec::new();
        for row in rows {
            let id: &str = row.try_get("id")?;
            if reviews.get(id).is_none_or(ReportReview::pending) {
                events.push(row.try_get("event")?);
                if events.len() > limit as usize {
                    break;
                }
            }
        }
        let more = events.len() > limit as usize;
        events.truncate(limit as usize);
        let next = events
            .last()
            .filter(|_| more)
            .map(|event| format!("pending:{}:{event}:{through}", project.id));
        let mut receipts = self.receipts_at(project, &events).await?;
        let page = events
            .into_iter()
            .map(|event| {
                receipts
                    .remove(&event)
                    .context("missing receipt in reports")
            })
            .collect::<Result<_>>()?;
        Ok((page, next))
    }

    pub async fn reports(
        &mut self,
        project: &Project,
        filter: ReportFilter,
        after: i64,
        through: i64,
        limit: i64,
    ) -> Result<ReportPage> {
        ensure!(
            0 <= after && after <= through && through <= project.last_event,
            "invalid report cutoff or offset"
        );
        ensure!(
            (1..=500).contains(&limit),
            "expected a page size from 1 to 500"
        );
        let history = self.history(project, through).await?;
        let revision = history.last().map_or(0, |r| r.revision);
        let mut reviews = HashMap::<String, ReportReview>::new();
        for item in history {
            for input in item.change.inputs {
                let review = reviews.entry(input.receipt.to_string()).or_default();
                if input.part.is_none() {
                    review.coverage = Coverage::Whole;
                } else if review.coverage == Coverage::None {
                    review.coverage = Coverage::Partial;
                }
                review.evaluations.push(Judgment {
                    revision: item.revision,
                    claim: item.change.claim.id.clone(),
                    input,
                });
            }
        }
        let (by_claim, _) = self.claim_challenges(project, revision, through).await?;
        for (claim, challenges) in by_claim {
            for challenge in challenges {
                reviews
                    .entry(challenge.receipt)
                    .or_default()
                    .open_challenges
                    .push(claim.clone());
            }
        }
        let (arrivals, next_cursor) = match filter {
            ReportFilter::One(id) => {
                let receipt = self.receipt(project, id).await?;
                ensure!(
                    receipt.event <= through,
                    "receipt not available at this pin"
                );
                (vec![receipt], None)
            }
            ReportFilter::All => {
                let (page, next) = self.inbox_page(project, after, through, limit).await?;
                (page, next.map(|cursor| format!("reports:{cursor}")))
            }
            ReportFilter::Pending => {
                self.pending_page(project, &reviews, after, through, limit)
                    .await?
            }
        };
        let reports = arrivals
            .into_iter()
            .map(|arrival| Report {
                review: reviews.remove(&arrival.receipt).unwrap_or_default(),
                arrival,
            })
            .collect();
        Ok(ReportPage {
            project: project.id.clone(),
            through,
            pin: format!("at:{}:{revision}:{through}", project.id),
            reports,
            next_cursor,
        })
    }

    pub async fn account(
        &mut self,
        project: &Project,
        through: i64,
        pending: bool,
    ) -> Result<Account> {
        let (account, _) = self
            .account_tracking(project, through, pending, &mut Selections::new(), None)
            .await?;
        Ok(account)
    }

    pub(super) async fn account_tracking(
        &mut self,
        project: &Project,
        through: i64,
        pending: bool,
        selections: &mut Selections,
        mut earlier: Option<&mut BTreeMap<String, Vec<EarlierInputs>>>,
    ) -> Result<(Account, HashMap<Uuid, Receipt>)> {
        let history = self.history(project, through).await?;
        let revision = history.last().map_or(0, |r| r.revision);
        let mut claims = BTreeMap::new();
        let mut considered = BTreeMap::new();
        let mut considered_parts = BTreeMap::<String, BTreeMap<String, Evaluation>>::new();
        for item in history {
            for input in &item.change.inputs {
                let evaluation = Evaluation {
                    revision: item.revision,
                    claim: item.change.claim.id.clone(),
                    disposition: input.disposition,
                    reason: input.reason.clone(),
                };
                let receipt = input.receipt.to_string();
                if let Some(claims) = selections.get_mut(&receipt) {
                    claims.insert(item.change.claim.id.clone(), item.revision);
                }
                if let Some(part) = &input.part {
                    considered_parts
                        .entry(receipt)
                        .or_default()
                        .insert(part.clone(), evaluation);
                } else {
                    considered.insert(receipt, evaluation);
                }
            }
            let previous = claims.insert(
                item.change.claim.id.clone(),
                Reading {
                    last_reviewed: item.revision,
                    carried_forward: item.revision != revision,
                    comparison_result: item
                        .change
                        .claim
                        .comparison
                        .as_ref()
                        .map(Comparison::outcome),
                    change: item.change,
                    challenges: None,
                },
            );
            // A replacement only lists the inputs evaluated in that review.
            // Preserve prior choices for withdrawal reads, including repeated
            // selections with different excerpts or dispositions.
            if let (Some(history), Some(old)) = (earlier.as_deref_mut(), previous) {
                history
                    .entry(old.change.claim.id)
                    .or_default()
                    .push(EarlierInputs {
                        revision: old.last_reviewed,
                        inputs: old.change.inputs,
                    });
            }
        }
        // The challenge walk already reads the original input receipts.
        // A withdrawal trace can show them without a query per input.
        let mut inputs = HashMap::new();
        if pending && !claims.is_empty() {
            let (mut challenges, receipts) =
                self.claim_challenges(project, revision, through).await?;
            inputs = receipts;
            for (id, claim) in &mut claims {
                claim.challenges = Some(challenges.remove(id).context("missing claim inputs")?);
            }
        }
        let account = Account {
            revision,
            pin: if pending {
                format!("at:{}:{revision}:{through}", project.id)
            } else {
                format!("rev:{}:{revision}", project.id)
            },
            claims,
            considered,
            considered_parts,
        };
        Ok((account, inputs))
    }
}
