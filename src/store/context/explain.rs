//! Explain why a reviewed record surfaced at an exact match, at the page's cutoff.
use super::{ContextPage, ContextRead, Query};
use crate::store::{navigation::Route, review::Reading};
use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Serialize)]
pub struct ExplainedContext<'a> {
    #[serde(flatten)]
    page: &'a ContextPage,
    explanation: Explanation<'a>,
}

#[derive(Serialize)]
struct Explanation<'a> {
    routes: Vec<Lookup<'a>>,
    tracked_inputs: BTreeMap<&'a str, Tracked<'a>>,
    records: BTreeMap<&'a str, &'a Reading>,
    links: Vec<Route<'a>>,
    neighbors: BTreeSet<&'a str>,
    scope: &'static str,
}

#[derive(Serialize)]
struct Tracked<'a> {
    withdrawn: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_under: Option<&'a str>,
    selected_at: &'a BTreeMap<String, i64>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Lookup<'a> {
    Source {
        source: &'a str,
        evidence_ids: &'a [String],
    },
    Selection {
        selected_receipt: uuid::Uuid,
        input_ids: &'a [String],
    },
    Receipt {
        receipt: &'a str,
        input_ids: BTreeSet<&'a str>,
        #[serde(flatten)]
        suggestion: Option<Suggested<'a>>,
    },
}

#[derive(Serialize)]
struct Suggested<'a> {
    via: &'a str,
    via_input_ids: BTreeSet<&'a str>,
    source: Option<&'a str>,
    evidence_ids: BTreeSet<&'a str>,
}

impl ContextRead {
    pub fn explain_source(&self) -> Result<ExplainedContext<'_>> {
        if !matches!(self.page.selector, Query::Source(_)) {
            bail!("explanation requires a source");
        }
        self.explain()
    }

    pub fn explain(&self) -> Result<ExplainedContext<'_>> {
        let page = &self.page;
        let mut routes = Vec::new();
        match &page.selector {
            Query::Source(source) => routes.push(Lookup::Source {
                source,
                evidence_ids: &page.reviewed_ids,
            }),
            Query::Receipt(receipt) => routes.push(Lookup::Selection {
                selected_receipt: *receipt,
                input_ids: &page.reviewed_ids,
            }),
            Query::Topic(_) => (),
            Query::Text(_) => bail!("explanation requires a source, topic or receipt"),
        }
        let notes: HashMap<_, _> = page
            .notes
            .iter()
            .map(|n| (n.arrival.receipt.as_str(), &n.arrival.finding))
            .collect();

        // A withdrawn suggestion stops the path to the original. A
        // withdrawn report can still put a claim in question. Include
        // those claims through their selections, never as live hits.
        let claims = &self.account.claims;
        let mut tracked_inputs = BTreeMap::new();
        let mut roots: BTreeSet<_> = page.reviewed_ids.iter().map(String::as_str).collect();
        let mut reached = HashMap::new();
        for hit in page.matches.iter().chain(&page.withdrawn_matches) {
            if let Some(via) = &hit.via {
                reached.insert(via.receipt.as_str(), via.receipt.as_str());
                if via.withdrawn {
                    continue;
                }
            }
            reached.insert(hit.receipt.as_str(), hit.receipt.as_str());
        }

        // Parents precede replies. Follow descendants of a reached receipt,
        // including through unevaluated replies. The rest of its thread is
        // available for reading but doesn't introduce sibling claims.
        for note in &page.notes {
            let id = note.arrival.receipt.as_str();
            if !reached.contains_key(id)
                && let Some(parent) = &note.arrival.finding.relation
                && let Some(&anchor) = reached.get(parent.target().to_string().as_str())
            {
                reached.insert(id, anchor);
            }
            if let Some(&anchor) = reached.get(id)
                && let Some(selected_at) = self.selections.get(id).filter(|s| !s.is_empty())
            {
                roots.extend(selected_at.keys().map(String::as_str));
                tracked_inputs.insert(
                    id,
                    Tracked {
                        withdrawn: self.withdrawn.contains(id),
                        reply_under: (anchor != id).then_some(anchor),
                        selected_at,
                    },
                );
            }
        }
        let current = |receipt: &str| {
            self.selections[receipt]
                .iter()
                .filter(|(id, rev)| claims[*id].last_reviewed == **rev)
                .map(|(id, _)| id.as_str())
                .collect()
        };
        let mut sources = HashMap::<&str, BTreeSet<&str>>::new();
        for (id, record) in claims {
            for evidence in &record.change.evidence {
                sources.entry(&evidence.source).or_default().insert(id);
            }
        }
        for hit in &page.matches {
            let input_ids = current(&hit.receipt);
            let suggestion = if let Some(via) = &hit.via {
                let original = notes
                    .get(hit.receipt.as_str())
                    .context("missing context finding")?;
                let source = original.source.as_deref();
                let evidence_ids = source
                    .and_then(|s| sources.get(s))
                    .cloned()
                    .unwrap_or_default();
                let via_input_ids = current(&via.receipt);
                roots.extend(&evidence_ids);
                Some(Suggested {
                    via: &via.receipt,
                    via_input_ids,
                    source,
                    evidence_ids,
                })
            } else {
                None
            };
            routes.push(Lookup::Receipt {
                receipt: &hit.receipt,
                input_ids,
                suggestion,
            });
        }

        // Freeze the starting set. A neighbor never starts another hop.
        let mut links = Vec::new();
        let mut neighbors = BTreeSet::new();
        for (id, record) in claims {
            for link in &record.change.claim.links {
                let from = id.as_str();
                let to = link.target.as_str();
                if !roots.contains(from) && !roots.contains(to) {
                    continue;
                }
                let target = claims.get(to).context("missing link target at this pin")?;
                links.push(Route::new(from, link, target));
                neighbors.extend([from, to].into_iter().filter(|id| !roots.contains(id)));
            }
        }
        let records = roots
            .union(&neighbors)
            .map(|&id| (id, &claims[id]))
            .collect();
        Ok(ExplainedContext {
            page,
            explanation: Explanation {
                routes,
                tracked_inputs,
                records,
                links,
                neighbors,
                scope: "Exact lookup, one live suggestion per match, reviewed replies beneath reached receipts and one adjacent claim link in either direction. Check tracked_inputs for earlier selections. No inferred replacements or aliases. Check next_after and withdrawn_matches.",
            },
        })
    }
}
