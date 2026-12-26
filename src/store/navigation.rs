//! Navigate supplied links and observations without inferring dependencies from text.
use super::review::{Account, Claim, Preview, Publication, Reading};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sqlx::{AnyConnection, query};
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Intent,
    Condition,
    Observation,
    Assessment,
    Work,
    Proof,
    Proposal,
    Decision,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    DependsOn,
    Implements,
    Supports,
    Checks,
    Mentions,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub kind: LinkKind,
    pub target: String,
    pub revision: i64,
    pub reason: String,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Present,
    Absent,
    Unavailable,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub revision: String,
    pub state: Presence,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub path: String,
    pub base: Snapshot,
    pub tip: Snapshot,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    MissingHistory,
    AbsentAtBoth,
    PresentAtBoth,
    Added,
    Deleted,
}

impl Comparison {
    pub fn outcome(&self) -> Outcome {
        use Presence::*;
        match (&self.base.state, &self.tip.state) {
            (Unavailable, _) | (_, Unavailable) => Outcome::MissingHistory,
            (Absent, Absent) => Outcome::AbsentAtBoth,
            (Present, Present) => Outcome::PresentAtBoth,
            (Absent, Present) => Outcome::Added,
            (Present, Absent) => Outcome::Deleted,
        }
    }
}

impl Claim {
    pub(super) async fn validate_links(
        &self,
        db: &mut AnyConnection,
        project: &str,
        base: i64,
        earlier: &[Preview],
    ) -> Result<()> {
        for text in [&self.owner, &self.wait].into_iter().flatten() {
            ensure!(!text.trim().is_empty(), "owner and wait cannot be blank");
        }
        if let Some(c) = &self.comparison {
            ensure!(
                [&c.path, &c.base.revision, &c.tip.revision]
                    .iter()
                    .all(|s| !s.trim().is_empty()),
                "supply the path and this proposal's own base and tip"
            );
            ensure!(
                c.base.revision != c.tip.revision || c.base.state == c.tip.state,
                "conflicting observations at the same revision"
            );
        }
        let mut seen = HashSet::new();
        for link in &self.links {
            ensure!(
                link.target != self.id
                    && !link.reason.trim().is_empty()
                    && seen.insert((&link.kind, &link.target, link.revision)),
                "expected distinct non-self links with reasons"
            );
            let target = if link.revision > base {
                let index = usize::try_from(link.revision - base - 1)
                    .context("unknown link revision in this project")?;
                &earlier
                    .get(index)
                    .context("unknown link revision in this project")?
                    .candidate
                    .claim
                    .id
            } else {
                let row =
                    query("SELECT * FROM simplex_revision WHERE project_id=$1 AND revision=$2")
                        .bind(project)
                        .bind(link.revision)
                        .fetch_optional(&mut *db)
                        .await?
                        .context("unknown link revision in this project")?;
                &Publication::read(row)?.change.claim.id
            };
            ensure!(
                *target == link.target,
                "link revision does not identify the target claim"
            );
        }
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Route<'a> {
    pub from: &'a str,
    pub link: &'a Link,
    pub target_last_reviewed: i64,
    pub target_changed: bool,
}

impl<'a> Route<'a> {
    pub(super) fn new(from: &'a str, link: &'a Link, target: &Reading) -> Self {
        Self {
            from,
            link,
            target_last_reviewed: target.last_reviewed,
            target_changed: target.last_reviewed != link.revision,
        }
    }
}

#[derive(Serialize)]
pub struct Trace<'a> {
    pub pin: &'a str,
    pub focus: &'a str,
    pub records: BTreeMap<&'a str, &'a Reading>,
    pub incoming: Vec<Route<'a>>,
    pub outgoing: Vec<Route<'a>>,
}

pub enum Search<'a> {
    Text(&'a str),
    Source(&'a str),
    Receipt(Uuid),
    ChangedTargets,
}

impl Account {
    pub fn trace<'a>(&'a self, focus: &'a str) -> Result<Trace<'a>> {
        let reading = self
            .claims
            .get(focus)
            .context("unknown claim at this pin")?;
        let mut trace = Trace {
            pin: &self.pin,
            focus,
            records: BTreeMap::from([(focus, reading)]),
            incoming: Vec::new(),
            outgoing: Vec::new(),
        };
        for (from, record) in &self.claims {
            for link in &record.change.claim.links {
                if from != focus && link.target != focus {
                    continue;
                }
                let target = self
                    .claims
                    .get(&link.target)
                    .context("missing link target at this pin")?;
                let route = Route::new(from, link, target);
                if from == focus {
                    trace.records.insert(&link.target, target);
                    trace.outgoing.push(route);
                } else {
                    trace.records.insert(from, record);
                    trace.incoming.push(route);
                }
            }
        }
        Ok(trace)
    }

    pub fn find(&self, search: Search<'_>) -> Result<Vec<&str>> {
        let needle = match search {
            Search::Text(text) => {
                ensure!(!text.trim().is_empty(), "empty search text");
                text.to_lowercase()
            }
            Search::Source(source) => {
                ensure!(!source.trim().is_empty(), "empty source");
                String::new()
            }
            Search::Receipt(_) | Search::ChangedTargets => String::new(),
        };
        let mut matches = Vec::new();
        for (id, record) in &self.claims {
            let change = &record.change;
            let found = match search {
                Search::Source(source) => change.evidence.iter().any(|e| e.source == source),
                Search::Receipt(receipt) => change.inputs.iter().any(|i| i.receipt == receipt),
                Search::ChangedTargets => {
                    let mut changed = false;
                    for link in &change.claim.links {
                        let target = self
                            .claims
                            .get(&link.target)
                            .context("missing link target at this pin")?;
                        changed |= Route::new(id, link, target).target_changed;
                    }
                    changed
                }
                Search::Text(_) => {
                    let mut strings = vec![
                        &change.claim.id,
                        &change.claim.text,
                        &change.claim.scope,
                        &change.reason,
                        &change.holds,
                        &change.unknown,
                        &change.next,
                    ];
                    strings.extend(&change.claim.alternatives);
                    strings.extend(change.inputs.iter().map(|input| &input.reason));
                    strings.extend(change.claim.owner.iter().chain(&change.claim.wait));
                    strings.extend(change.claim.links.iter().map(|link| &link.reason));
                    strings.extend(change.claim.comparison.iter().map(|c| &c.path));
                    strings.extend(change.evidence.iter().flat_map(|e| [&e.source, &e.passage]));
                    strings.iter().any(|s| s.to_lowercase().contains(&needle))
                }
            };
            if found {
                matches.push(id.as_str());
            }
        }
        Ok(matches)
    }
}
