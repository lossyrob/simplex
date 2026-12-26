//! Return to a single reviewed claim. Keep superseded choices distinct from
//! current ones, including when a later summary drops an input or link.
use super::{Claim, Input, Project, Publication, Receipt, Store};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use uuid::Uuid;

#[derive(Serialize)]
pub struct Plan {
    pin: String,
    focus: String,
    plan: Timeline,
    targets: BTreeMap<String, Timeline>,
    scope: &'static str,
}

#[derive(Serialize)]
struct Timeline {
    current: Step,
    earlier: Vec<Step>,
    challenges: Vec<Receipt>,
}

#[derive(Serialize)]
struct Step {
    revision: i64,
    event: i64,
    claim: Claim,
    reason: String,
    holds: String,
    unknown: String,
    next: String,
    inputs: Vec<Selection>,
    sources: Vec<Source>,
}

#[derive(Serialize)]
struct Source {
    source: String,
    revision: String,
}

#[derive(Serialize)]
struct Selection {
    #[serde(flatten)]
    input: Input,
    event: i64,
    source: Option<String>,
    source_revision: Option<String>,
}

impl Step {
    fn read(row: Publication, receipts: &HashMap<Uuid, Receipt>) -> Result<Self> {
        let change = row.change;
        let mut inputs = Vec::new();
        for input in change.inputs {
            let receipt = receipts
                .get(&input.receipt)
                .context("missing input at this pin")?;
            inputs.push(Selection {
                input,
                event: receipt.event,
                source: receipt.finding.source.clone(),
                source_revision: receipt.finding.source_revision.clone(),
            });
        }
        Ok(Self {
            revision: row.revision,
            event: row.event,
            claim: change.claim,
            reason: change.reason,
            holds: change.holds,
            unknown: change.unknown,
            next: change.next,
            inputs,
            sources: change
                .evidence
                .into_iter()
                .map(|e| Source {
                    source: e.source,
                    revision: e.revision,
                })
                .collect(),
        })
    }
}

impl Store {
    pub async fn plan(&mut self, project: &Project, focus: &str, through: i64) -> Result<Plan> {
        let history = self.history(project, through).await?;
        let revision = history.last().map_or(0, |r| r.revision);
        let mut by_claim = BTreeMap::<String, Vec<Publication>>::new();
        let mut cited = BTreeMap::<String, BTreeSet<i64>>::new();
        let mut previous = 0;
        for (base, row) in (0..).zip(history) {
            row.check_position(project, base, previous)?;
            previous = row.event;
            let claim = &row.change.claim;
            if claim.id == focus {
                for link in &claim.links {
                    cited
                        .entry(link.target.clone())
                        .or_default()
                        .insert(link.revision);
                }
            }
            by_claim.entry(claim.id.clone()).or_default().push(row);
        }
        ensure!(by_claim.contains_key(focus), "unknown claim at this pin");
        let (mut challenges, receipts) = self.claim_challenges(project, revision, through).await?;

        // Keep every revision of the focus. For each direct target retain
        // the revisions actually cited, even across a gap, plus the latest.
        let mut timeline = |id: &str, mut wanted: Option<BTreeSet<i64>>| -> Result<Timeline> {
            let mut rows = by_claim.remove(id).context("missing claim at this pin")?;
            let current = rows.pop().context("missing current revision")?;
            if let Some(wanted) = &mut wanted {
                wanted.remove(&current.revision);
                rows.retain(|r| wanted.remove(&r.revision));
                ensure!(wanted.is_empty(), "missing cited revision at this pin");
            }
            Ok(Timeline {
                current: Step::read(current, &receipts)?,
                earlier: rows
                    .into_iter()
                    .map(|r| Step::read(r, &receipts))
                    .collect::<Result<_>>()?,
                challenges: challenges.remove(id).context("missing claim inputs")?,
            })
        };
        let plan = timeline(focus, None)?;
        let mut targets = BTreeMap::new();
        for (id, revisions) in cited {
            targets.insert(id.clone(), timeline(&id, Some(revisions))?);
        }
        Ok(Plan {
            pin: format!("at:{}:{revision}:{through}", project.id),
            focus: focus.to_owned(),
            plan,
            targets,
            scope: "All focus reviews and their direct targets at cited and latest revisions. Check pending reports and missing links. An owner may have answered elsewhere. Check the file at this pin and the current work record before asking.",
        })
    }
}
