//! Read relevance suggestions without turning them into evidence or into
//! replies that would change the review of the original finding.
use super::navigation::Search;
use super::review::{Account, Evaluation, Selections};
use super::{Finding, Project, Receipt, Relation, Store};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sqlx::{Row, query};
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

mod explain;
pub use explain::ExplainedContext;

// The source of a suggestion is the receipt-to-context connection itself.
// Keep it in an ordinary v4 locator. Older clients can read the reason and
// both endpoints and reproduce exactly the same input to review and retry.
const PREFIX: &str = "commonbasis:relevance:v1:";

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Source(String),
    Topic(String),
}

impl Target {
    pub fn locator(&self, receipt: Uuid) -> Result<String> {
        let (kind, value) = match self {
            Self::Source(value) => ("source", value),
            Self::Topic(value) => ("topic", value),
        };
        ensure!(!value.trim().is_empty(), "empty relevance target");
        Ok(format!("{PREFIX}{receipt}:{kind}:{value}"))
    }
}

pub(super) fn connection(finding: &Finding) -> Option<(Uuid, Target)> {
    if finding.relation.is_some() || finding.source_revision.is_some() {
        return None;
    }
    let body = finding.source.as_deref()?.strip_prefix(PREFIX)?;
    let (id, rest) = body.split_once(':')?;
    let (kind, value) = rest.split_once(':')?;
    if value.trim().is_empty() {
        return None;
    }
    let target = match kind {
        "source" => Target::Source(value.to_owned()),
        "topic" => Target::Topic(value.to_owned()),
        _ => return None,
    };
    Some((id.parse().ok()?, target))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Query {
    Text(String),
    Source(String),
    Topic(String),
    Receipt(Uuid),
}

#[derive(Serialize)]
pub struct ContextPage {
    pub project: String,
    pub selector: Query,
    pub pin: String,
    pub through: i64,
    pub after: i64,
    pub limit: i64,
    pub reviewed_ids: Vec<String>,
    pub matches: Vec<Hit>,
    pub withdrawn_matches: Vec<Hit>,
    pub notes: Vec<Note>,
    pub next_after: Option<i64>,
    pub scope: &'static str,
}

/// Retain the same reviewed snapshot for an optional explanation. The
/// page already contains the evaluations for its selected threads.
pub struct ContextRead {
    page: ContextPage,
    account: Account,
    selections: Selections,
    withdrawn: HashSet<String>,
}

impl ContextRead {
    pub fn into_page(self) -> ContextPage {
        self.page
    }
}

#[derive(Serialize)]
pub struct Hit {
    pub event: i64,
    pub receipt: String,
    pub withdrawn: bool,
    pub via: Option<Suggestion>,
}

#[derive(Serialize)]
pub struct Suggestion {
    pub receipt: String,
    pub withdrawn: bool,
    pub target: Target,
}

#[derive(Serialize)]
pub struct Note {
    pub arrival: Receipt,
    pub whole_review: Option<Evaluation>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub part_reviews: BTreeMap<String, Evaluation>,
}

impl Query {
    fn hit(
        &self,
        receipt: &str,
        event: i64,
        finding: &Finding,
        roots: &HashMap<String, i64>,
    ) -> Option<Hit> {
        // Legacy clients can write arbitrary locators. Only resolve a
        // suggestion to an earlier arrival in this project.
        let link = connection(finding).filter(|(id, _)| roots.contains_key(&id.to_string()));
        let matched = match self {
            Self::Source(source) => {
                finding.source.as_ref() == Some(source)
                    || matches!(&link, Some((_, Target::Source(value))) if source == value)
            }
            Self::Topic(topic) => {
                matches!(&link, Some((_, Target::Topic(value))) if topic == value)
            }
            Self::Receipt(id) => {
                receipt == id.to_string() || matches!(&link, Some((target, _)) if target == id)
            }
            Self::Text(text) => {
                // Search what the contributor supplied, not the encoding
                // shared by every suggestion or the embedded receipt ID.
                let locator = match &link {
                    Some((_, Target::Source(value) | Target::Topic(value))) => Some(value.as_str()),
                    None => finding.source.as_deref(),
                };
                finding.note.to_lowercase().contains(text)
                    || locator.is_some_and(|s| s.to_lowercase().contains(text))
            }
        };
        if !matched {
            return None;
        }
        Some(match link {
            Some((original, target)) => Hit {
                event,
                receipt: original.to_string(),
                withdrawn: false,
                via: Some(Suggestion {
                    receipt: receipt.to_owned(),
                    withdrawn: false,
                    target,
                }),
            },
            None => Hit {
                event,
                receipt: receipt.to_owned(),
                withdrawn: false,
                via: None,
            },
        })
    }
}

impl Store {
    pub async fn context(
        &mut self,
        project: &Project,
        selector: Query,
        through: i64,
        after: i64,
        limit: i64,
    ) -> Result<ContextPage> {
        Ok(self
            .read_page(project, selector, through, after, limit, false)
            .await?
            .page)
    }

    pub async fn context_read(
        &mut self,
        project: &Project,
        selector: Query,
        through: i64,
        after: i64,
        limit: i64,
    ) -> Result<ContextRead> {
        self.read_page(project, selector, through, after, limit, true)
            .await
    }

    async fn read_page(
        &mut self,
        project: &Project,
        selector: Query,
        through: i64,
        after: i64,
        limit: i64,
        track_inputs: bool,
    ) -> Result<ContextRead> {
        ensure!(
            (0..=project.last_event).contains(&through) && (0..=through).contains(&after),
            "invalid context range"
        );
        ensure!(
            (1..=500).contains(&limit),
            "expected a page size from 1 to 500"
        );
        // Keep the exact selector for replay, even for a miss. Never put
        // query text in the project or a continuation token.
        let mut search = selector.clone();
        match &mut search {
            Query::Text(s) => {
                ensure!(!s.trim().is_empty(), "empty search text");
                *s = s.to_lowercase();
            }
            Query::Source(s) => ensure!(!s.trim().is_empty(), "empty source"),
            Query::Receipt(_) => (),
            Query::Topic(t) => ensure!(!t.trim().is_empty(), "empty topic"),
        }

        // Only materialize full threads for selected hits. Finish the scan
        // even after filling the page: replies can arrive much later.
        let mut roots = HashMap::<String, i64>::new();
        let mut events = Vec::new();
        let mut selected = HashSet::new();
        let mut matches = Vec::new();
        let mut next_after = None;
        let mut start = 0;
        loop {
            let rows = query(
                "SELECT id, related_id, event, finding FROM simplex_receipt
                 WHERE project_id = $1 AND event > $2 AND event <= $3 ORDER BY event LIMIT 500",
            )
            .bind(&project.id)
            .bind(start)
            .bind(through)
            .fetch_all(&mut self.db)
            .await?;
            let done = rows.len() < 500;
            for row in rows {
                let event: i64 = row.try_get("event")?;
                start = event;
                let id: String = row.try_get("id")?;
                let root = match row.try_get::<Option<String>, _>("related_id")? {
                    Some(parent) => *roots.get(&parent).context("missing original for reply")?,
                    None => event,
                };
                events.push((event, root));
                if event > after && next_after.is_none() {
                    let finding: Finding = serde_json::from_str(row.try_get("finding")?)?;
                    if let Some(hit) = search.hit(&id, event, &finding, &roots) {
                        if matches.len() == limit as usize {
                            next_after = matches.last().map(|h: &Hit| h.event);
                        } else {
                            selected.insert(root);
                            if hit.via.is_some() {
                                selected.insert(roots[&hit.receipt]);
                            }
                            matches.push(hit);
                        }
                    }
                }
                roots.insert(id, root);
            }
            if done {
                break;
            }
        }
        let included: Vec<_> = events
            .into_iter()
            .filter_map(|(event, root)| selected.contains(&root).then_some(event))
            .collect();
        let mut arrivals = self.receipts_at(project, &included).await?;
        let mut selections = Selections::new();
        // A claim may have selected just a reply, even if another claim
        // has since reviewed it. Collect these in the same history pass.
        if track_inputs && !matches!(selector, Query::Text(_)) {
            for arrival in arrivals.values() {
                selections.entry(arrival.receipt.clone()).or_default();
            }
        }
        let (mut account, _) = self
            .account_tracking(project, through, true, &mut selections, None)
            .await?;
        let reviewed = match &search {
            Query::Text(s) => account.find(Search::Text(s))?,
            Query::Source(s) => account.find(Search::Source(s))?,
            Query::Receipt(id) => account.find(Search::Receipt(*id))?,
            Query::Topic(_) => vec![],
        };
        let reviewed_ids = reviewed.into_iter().map(String::from).collect();
        let mut notes = Vec::new();
        let mut withdrawn = HashSet::new();
        for event in included {
            let arrival = arrivals.remove(&event).context("missing context receipt")?;
            if arrival.finding.part.is_none()
                && let Some(Relation::Withdraws(id)) = &arrival.finding.relation
            {
                withdrawn.insert(id.to_string());
            }
            notes.push(Note {
                whole_review: account.considered.remove(&arrival.receipt),
                part_reviews: account
                    .considered_parts
                    .remove(&arrival.receipt)
                    .unwrap_or_default(),
                arrival,
            });
        }
        for hit in &mut matches {
            hit.withdrawn = withdrawn.contains(&hit.receipt);
            if let Some(via) = &mut hit.via {
                via.withdrawn = withdrawn.contains(&via.receipt);
            }
        }
        // Classify after reading complete threads. A later withdrawal
        // changes how we present the hit, never the page boundary.
        let (withdrawn_matches, matches) = matches
            .into_iter()
            .partition(|hit| hit.withdrawn || hit.via.as_ref().is_some_and(|via| via.withdrawn));
        let page = ContextPage {
            project: project.id.clone(),
            selector,
            pin: account.pin.clone(),
            through,
            after,
            limit,
            next_after,
            reviewed_ids,
            matches,
            withdrawn_matches,
            notes,
            scope: "Contributions and connections are leads. Only whole withdrawals are flagged. Check replies, excerpts and review scope. Missing matches do not establish absence.",
        };
        Ok(ContextRead {
            page,
            account,
            selections,
            withdrawn,
        })
    }
}
