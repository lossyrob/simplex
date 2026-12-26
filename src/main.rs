mod config;
mod credentials;
mod install;
mod process;

use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use clap::{Args, Parser, Subcommand, ValueEnum};
use config::{Backend, Config};
use serde_json::{Value, json};
use simplex::store::context::{Query, Target};
use simplex::store::evidence::{Attachment, read_bytes};
use simplex::store::navigation::Search;
use simplex::store::review::{Change, ReportFilter};
use simplex::store::{Finding, Relation, SCHEMA, SchemaMode, Store};
use std::path::PathBuf;
use std::{env, fs::File};
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "commonbasis", version, about)]
struct Cli {
    #[arg(long, global = true, env = "SIMPLEX_BACKEND")]
    backend: Option<String>,
    #[arg(long, global = true, env = "SIMPLEX_PROJECT")]
    project: Option<String>,
    /// Require the fingerprint from a trusted `destination` read of this project.
    #[arg(long, global = true)]
    expect_destination: Option<String>,
    /// Require a macOS Keychain profile and read it without prompting (15s timeout).
    #[arg(long, global = true)]
    unattended_keychain: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Print the embedded agent guide without opening a store.
    Skill { audience: Option<Audience> },
    /// Print build identity and supported schema as JSON.
    Version,
    /// Install both CommonBasis commands in the existing per-user home.
    Install,
    /// Verify and select a trusted local build, without changing any store.
    Upgrade {
        #[arg(long)]
        from: PathBuf,
    },
    /// Switch to the previous verified build without rolling back data.
    Rollback,
    /// Register or select a local connection profile.
    Backend {
        #[command(subcommand)]
        action: Backend,
    },
    /// Initialize the selected database (maintainer only).
    Migrate,
    /// Create a project or check its identity.
    Project {
        #[command(subcommand)]
        action: ProjectAction,
    },
    /// Fingerprint the selected store and project without revealing connection details.
    Destination,
    /// Leave an unreviewed finding. No target or source required.
    Note(Note),
    /// Suggest where an existing contribution matters, with a reason.
    Relate {
        receipt: Uuid,
        reason: String,
        #[command(flatten)]
        target: TargetArgs,
        /// View used to make the connection.
        #[arg(long)]
        basis: Option<String>,
        /// Retry an identical submission with the original project UUID.
        #[arg(long)]
        request: Option<Uuid>,
        /// Contributor-supplied run label.
        #[arg(long, env = "SIMPLEX_RUN")]
        run: Option<String>,
    },
    /// Read contributions and reviewed matches. The output includes your exact selector.
    Context {
        #[command(flatten)]
        query: ContextArgs,
        /// Show how a source, topic or receipt leads to reviewed claims, replies and adjacent links.
        #[arg(long, conflicts_with = "text")]
        explain: bool,
        /// Full view pin including arrivals.
        #[arg(long)]
        at: Option<String>,
        /// Repeat the same query at its pin, after the last matching event.
        #[arg(long, requires = "at", value_parser = clap::value_parser!(i64).range(0..))]
        after: Option<i64>,
        /// Maximum matching events including withdrawals, with complete threads.
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(i64).range(1..=500))]
        limit: i64,
    },
    /// Follow a claim, compare a plan over time, or trace a withdrawal.
    Trace {
        #[arg(required_unless_present = "withdrawal")]
        id: Option<String>,
        /// Compare this claim's earlier actions and cited revisions with current targets and challenges.
        #[arg(long, conflicts_with = "withdrawal")]
        plan: bool,
        /// Receipt of the withdrawal itself, from changes or inbox.
        #[arg(long, conflicts_with = "id")]
        withdrawal: Option<Uuid>,
        /// --plan and --withdrawal require a full view pin if supplied.
        #[arg(long)]
        at: Option<String>,
    },
    /// Find reviewed claims by text, exact evidence locator, selected receipt or changed link targets.
    Find {
        #[command(flatten)]
        query: FindArgs,
        #[arg(long)]
        at: Option<String>,
    },
    /// Recover the exact bytes pinned by a finding.
    Evidence {
        id: Uuid,
        /// A trusted local JSON manifest mapping exact locators to archive files.
        #[arg(long)]
        archive: Option<PathBuf>,
        /// Require that the receipt was available at this view pin.
        #[arg(long)]
        at: Option<String>,
    },
    /// Show originals together with later replies, newest activity first.
    View {
        /// Focus on the thread containing this receipt.
        id: Option<Uuid>,
        #[arg(long, conflicts_with = "id")]
        cursor: Option<String>,
        /// Replay the returned pin rather than the current head.
        #[arg(long, conflicts_with = "cursor")]
        at: Option<String>,
        /// Omit incoming material and return only the reviewed account.
        #[arg(long, conflicts_with_all = ["cursor","id","limit"])]
        reviewed_only: bool,
        /// Number of whole threads to return.
        #[arg(long, default_value_t = 20, value_parser = clap::value_parser!(i64).range(1..=500))]
        limit: i64,
    },
    /// Read arrivals and publications together in project event order.
    Changes {
        /// Start strictly after this full view pin. Default to the beginning.
        #[arg(long)]
        after: Option<String>,
        /// Inclusive end view pin. Default to the current view on the first page.
        #[arg(long)]
        at: Option<String>,
        /// Continue after the last returned event at the original end pin.
        #[arg(long, conflicts_with_all = ["after", "at"])]
        cursor: Option<String>,
        /// Maximum combined events. A page can end inside a published set.
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(i64).range(1..=500))]
        limit: i64,
    },
    /// Show accepted changes and their inputs in revision order.
    History {
        /// Stop at a view pin. Unpaged history also accepts a revision pin.
        #[arg(long)]
        at: Option<String>,
        /// Page publications strictly after this reviewed revision (not an event).
        #[arg(long, value_parser = clap::value_parser!(i64).range(0..))]
        after_revision: Option<i64>,
        /// Continue a history page at the same pin.
        #[arg(long, conflicts_with_all = ["after_revision", "at"])]
        cursor: Option<String>,
        /// Opt into paging, with 1 to 500 publications per page (default 50).
        #[arg(long, value_parser = clap::value_parser!(i64).range(1..=500))]
        limit: Option<i64>,
    },
    /// Inspect a change without publishing. Use "sha256": "auto" to hash a passage.
    Preview { file: PathBuf },
    /// Inspect an ordered JSON array of changes. Requires --expect-destination.
    PreviewSet { file: PathBuf },
    /// Commit or recover the reviewed array. Requires --expect-destination and the preview-set digest.
    PublishSet {
        file: PathBuf,
        #[arg(long)]
        digest: String,
    },
    /// Atomically publish the exact change and inputs from a preview.
    Publish {
        file: PathBuf,
        #[arg(long)]
        digest: String,
        #[arg(long)]
        request: Option<Uuid>,
    },
    /// Read arrivals in event order, regardless of subsequent review.
    Inbox {
        /// Continue the previous page at the same project and event cutoff.
        #[arg(long, conflicts_with_all = ["after", "at"])]
        cursor: Option<String>,
        /// Read arrivals only through this view pin, e.g. from paged history.
        #[arg(long)]
        at: Option<String>,
        /// Start a new scan after this event.
        #[arg(long)]
        after: Option<i64>,
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(i64).range(1..=500))]
        limit: i64,
    },
    /// Inspect reports, their review reasons and open challenges in arrival order.
    Reports {
        /// Inspect just this receipt, not its thread.
        #[arg(conflicts_with_all = ["pending", "cursor", "limit"])]
        id: Option<Uuid>,
        /// Include only reports without a whole review or still challenging a claim.
        #[arg(long)]
        pending: bool,
        /// Replay a view pin, including the arrivals available then.
        #[arg(long, conflicts_with = "cursor")]
        at: Option<String>,
        /// Continue the previous report page at the same pin and filter.
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long, default_value_t = 50, value_parser = clap::value_parser!(i64).range(1..=500))]
        limit: i64,
    },
    /// Recover a receipt by ID or a previous submission's request key.
    Receipt(ReceiptArgs),
}

#[derive(ValueEnum, Clone)]
enum Audience {
    Maintainer,
}

#[derive(Subcommand)]
enum ProjectAction {
    Create { name: String },
    Show { selector: Option<String> },
}

#[derive(Args, Default)]
struct Note {
    text: String,
    /// The view pin used in the investigation, if known.
    #[arg(long)]
    basis: Option<String>,
    /// A locator, not a file to upload.
    #[arg(long)]
    source: Option<String>,
    #[arg(long, requires = "source")]
    revision: Option<String>,
    /// Store this file's bytes with the finding (up to 8 MiB).
    #[arg(long, requires = "revision")]
    retain: Option<PathBuf>,
    /// Pin a reference without uploading, or check the digest of --retain.
    #[arg(long, requires = "revision")]
    sha256: Option<String>,
    #[arg(long, group = "relation")]
    challenges: Option<Uuid>,
    #[arg(long, group = "relation")]
    corroborates: Option<Uuid>,
    #[arg(long, group = "relation")]
    corrects: Option<Uuid>,
    #[arg(long, group = "relation")]
    withdraws: Option<Uuid>,
    /// Limit a reply to one unique literal excerpt of the parent note.
    #[arg(long, requires = "relation")]
    part: Option<String>,
    /// Retry a submission. Use the same text, source, relation and --project UUID.
    #[arg(long)]
    request: Option<Uuid>,
    #[arg(long, env = "SIMPLEX_RUN")]
    run: Option<String>,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct ReceiptArgs {
    id: Option<Uuid>,
    #[arg(long)]
    request: Option<Uuid>,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct FindArgs {
    text: Option<String>,
    #[arg(long)]
    source: Option<String>,
    #[arg(long)]
    receipt: Option<Uuid>,
    /// Return claims citing an earlier review of another claim, including mentions.
    #[arg(long)]
    changed_targets: bool,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct TargetArgs {
    /// Exact locator where the finding could matter.
    #[arg(long)]
    source: Option<String>,
    /// Exact topic or scenario label.
    #[arg(long)]
    topic: Option<String>,
}

#[derive(Args)]
#[group(required = true, multiple = false)]
struct ContextArgs {
    /// Case-insensitive substring of a note, locator, topic or reviewed account.
    text: Option<String>,
    /// Exact source locator or suggested destination.
    #[arg(long)]
    source: Option<String>,
    /// Exact suggested topic or scenario label.
    #[arg(long)]
    topic: Option<String>,
    /// Original contribution or connection UUID.
    #[arg(long)]
    receipt: Option<Uuid>,
}

async fn reading(
    store: &mut Store,
    project: &simplex::store::Project,
    at: Option<&str>,
) -> Result<simplex::store::review::Account> {
    let through = match at {
        Some(pin) => store.cutoff(project, pin, true).await?,
        None => project.last_event,
    };
    store
        .account(
            project,
            through,
            !at.is_some_and(|pin| pin.starts_with("rev:")),
        )
        .await
}

fn build_id() -> Result<String> {
    install::digest(&env::current_exe()?)
}

fn page(cursor: &str, project: &str) -> Result<(i64, i64)> {
    let (id, events) = cursor.split_once(':').context("invalid cursor")?;
    ensure!(id == project, "cursor belongs to a different project");
    let (after, through) = events.split_once(':').context("invalid cursor")?;
    Ok((after.parse()?, through.parse()?))
}

fn pinned_cursor<'a>(cursor: &'a str, kind: &str) -> Result<(i64, &'a str)> {
    let (command, rest) = cursor.split_once(':').context("invalid cursor")?;
    ensure!(command == kind, "expected a {kind} cursor");
    let (after, pin) = rest.split_once(':').context("invalid cursor")?;
    let after = after.parse::<i64>()?;
    ensure!(after > 0 && pin.starts_with("at:"), "invalid {kind} cursor");
    Ok((after, pin))
}

async fn run(cli: Cli) -> Result<Value> {
    let command = cli.command.unwrap_or(Command::View {
        id: None,
        cursor: None,
        at: None,
        reviewed_only: false,
        limit: 20,
    });
    ensure!(
        cli.expect_destination.is_none()
            || !matches!(
                command,
                Command::Install
                    | Command::Upgrade { .. }
                    | Command::Rollback
                    | Command::Backend { .. }
                    | Command::Migrate
                    | Command::Project {
                        action: ProjectAction::Create { .. }
                    }
                    | Command::Version
            ),
        "--expect-destination requires an existing project command"
    );
    if matches!(command, Command::Version) {
        return Ok(json!({
            "version": env!("CARGO_PKG_VERSION"), "commit": env!("SIMPLEX_REVISION"),
            "tree": env!("SIMPLEX_TREE"), "target": env!("SIMPLEX_TARGET"),
            "build": build_id()?, "schema": SCHEMA, "install": install::status()?,
        }));
    }
    match command {
        Command::Install => return install::switch(install::Action::Install),
        Command::Upgrade { from } => return install::switch(install::Action::Upgrade(from)),
        Command::Rollback => return install::switch(install::Action::Rollback),
        _ => (),
    }
    let home = config::home()?;
    if let Command::Backend { action } = command {
        ensure!(
            !cli.unattended_keychain,
            "--unattended-keychain is for store connections, not profile management"
        );
        return Config::manage(&home, action);
    }
    let config = Config::load(&home)?;
    let mode = match command {
        Command::Migrate => SchemaMode::Migrate,
        Command::Project {
            action: ProjectAction::Create { .. },
        } => SchemaMode::CreateLocal,
        _ => SchemaMode::Check,
    };
    let url = config.connection(&home, cli.backend.as_deref(), mode, cli.unattended_keychain)?;
    let mut store = Store::open_with(&url, mode).await?;
    drop(url);
    let mut selector = cli.project;
    match command {
        Command::Migrate => return Ok(json!({"schema": SCHEMA})),
        Command::Project {
            action: ProjectAction::Create { ref name },
        } => {
            return Ok(json!(store.create(name).await?));
        }
        Command::Project {
            action: ProjectAction::Show { selector: ref name },
        } => {
            selector = name.clone().or(selector);
        }
        _ => (),
    }
    let selector = selector.context("use --project NAME_OR_UUID or SIMPLEX_PROJECT")?;
    let project = store.project(&selector).await?;
    if let Command::PreviewSet { file } | Command::PublishSet { file, .. } = &command {
        let expected = cli
            .expect_destination
            .as_deref()
            .context("change sets require --expect-destination")?;
        let mut changes: Vec<Change> =
            serde_json::from_reader(File::open(file).context("cannot read change set")?)
                .context("invalid change set")?;
        for change in &mut changes {
            change.fill_evidence_digests();
        }
        return if let Command::PublishSet { digest, .. } = &command {
            Ok(json!(
                store
                    .publish_set(&project, changes, expected, digest)
                    .await?
            ))
        } else {
            Ok(json!(store.preview_set(&project, changes, expected).await?))
        };
    }
    if cli.expect_destination.is_some() || matches!(command, Command::Destination) {
        let destination = match cli.expect_destination {
            Some(expected) => store.check_destination(&project, &expected).await?,
            None => store.destination(&project).await?,
        };
        if matches!(command, Command::Destination) {
            return Ok(json!({"project":project.id, "destination":destination}));
        }
    }
    // A connection is a separately reviewable note. Preserve the usual
    // destination, request, provenance and submission checks.
    let command = match command {
        Command::Relate {
            receipt,
            reason,
            target,
            basis,
            request,
            run,
        } => {
            let target = match (target.source, target.topic) {
                (Some(s), None) => Target::Source(s),
                (None, Some(t)) => Target::Topic(t),
                _ => unreachable!("clap requires one relevance target"),
            };
            Command::Note(Note {
                text: reason,
                source: Some(target.locator(receipt)?),
                basis,
                request,
                run,
                ..Note::default()
            })
        }
        other => other,
    };
    Ok(match command {
        Command::Project { .. } => json!(project),
        Command::Context {
            query,
            explain,
            at,
            after,
            limit,
        } => {
            let query = match (query.text, query.source, query.topic, query.receipt) {
                (Some(text), None, None, None) => Query::Text(text),
                (None, Some(s), None, None) => Query::Source(s),
                (None, None, Some(t), None) => Query::Topic(t),
                (None, None, None, Some(id)) => Query::Receipt(id),
                _ => unreachable!("clap requires one context selector"),
            };
            let through = match at {
                Some(pin) => store.cutoff(&project, &pin, false).await?,
                None => project.last_event,
            };
            let after = after.unwrap_or(0);
            if explain {
                let read = store
                    .context_read(&project, query, through, after, limit)
                    .await?;
                json!(read.explain()?)
            } else {
                json!(
                    store
                        .context(&project, query, through, after, limit)
                        .await?
                )
            }
        }
        Command::Trace {
            withdrawal: Some(id),
            at,
            ..
        } => {
            let through = match at {
                Some(pin) => store.cutoff(&project, &pin, false).await?,
                None => project.last_event,
            };
            let read = store.withdrawal_read(&project, id, through).await?;
            json!(read.trace()?)
        }
        Command::Trace {
            id: Some(id),
            plan: true,
            at,
            ..
        } => {
            let through = match at {
                Some(pin) => store.cutoff(&project, &pin, false).await?,
                None => project.last_event,
            };
            json!(store.plan(&project, &id, through).await?)
        }
        Command::Trace { id, at, .. } => {
            let account = reading(&mut store, &project, at.as_deref()).await?;
            json!(account.trace(&id.context("expected a claim or withdrawal")?)?)
        }
        Command::Find { query, at } => {
            let search = match (
                &query.text,
                &query.source,
                query.receipt,
                query.changed_targets,
            ) {
                (Some(text), None, None, false) => Search::Text(text),
                (None, Some(source), None, false) => Search::Source(source),
                (None, None, Some(id), false) => Search::Receipt(id),
                (None, None, None, true) => Search::ChangedTargets,
                _ => unreachable!("clap requires one search selector"),
            };
            let account = reading(&mut store, &project, at.as_deref()).await?;
            json!({"pin":account.pin, "ids":account.find(search)?})
        }
        Command::Changes {
            after,
            at,
            cursor,
            limit,
        } => {
            let page = store
                .changes_page(
                    &project,
                    after.as_deref(),
                    at.as_deref(),
                    cursor.as_deref(),
                    limit,
                )
                .await?;
            json!(page)
        }
        Command::History {
            at,
            after_revision: None,
            cursor: None,
            limit: None,
        } => {
            let through = match at {
                Some(pin) => store.cutoff(&project, &pin, true).await?,
                None => project.last_event,
            };
            json!({"project":project.id, "revisions":store.history(&project,through).await?})
        }
        Command::History {
            at,
            after_revision,
            cursor,
            limit,
        } => {
            let (after, pin) = match cursor.as_deref() {
                Some(token) => {
                    let (after, pin) = pinned_cursor(token, "history")?;
                    (after, Some(pin))
                }
                None => (after_revision.unwrap_or(0), at.as_deref()),
            };
            let page = store
                .history_page(&project, after, pin, limit.unwrap_or(50))
                .await?;
            ensure!(
                cursor.is_none() || !page.revisions.is_empty(),
                "invalid history cursor"
            );
            json!(page)
        }
        Command::Preview { file } => json!(store.preview(&project, read_change(&file)?).await?),
        Command::Publish {
            file,
            digest,
            request,
        } => {
            let change = read_change(&file)?;
            let key = request.unwrap_or_else(Uuid::new_v4);
            eprintln!("project={} request={key}", project.id);
            json!(store.publish(&project, change, &digest, key).await?)
        }
        Command::View {
            id,
            cursor,
            limit,
            at,
            reviewed_only,
        } => {
            let (offset, through) = match cursor {
                Some(token) => page(
                    token
                        .strip_prefix("view:")
                        .context("expected a view cursor")?,
                    &project.id,
                )?,
                None => (
                    0,
                    match at {
                        Some(pin) => store.cutoff(&project, &pin, reviewed_only).await?,
                        None => project.last_event,
                    },
                ),
            };
            if reviewed_only {
                return Ok(
                    json!({"project":project.id,"reviewed_only":true,"account":store.account(&project,through,false).await?}),
                );
            }
            json!(store.view(&project, id, offset, through, limit).await?)
        }
        Command::Evidence { id, archive, at } => {
            let through = match at {
                Some(pin) => store.cutoff(&project, &pin, false).await?,
                None => project.last_event,
            };
            let (finding, bytes) = store
                .evidence(&project, id, through, archive.as_deref())
                .await?;
            let (encoding, content) = match std::str::from_utf8(&bytes) {
                Ok(text) => ("utf-8", text.to_owned()),
                Err(_) => ("base64", STANDARD.encode(&bytes)),
            };
            json!({"project":project.id, "receipt":id, "source":finding.source,
                   "source_revision":finding.source_revision, "evidence":finding.evidence,
                   "bytes":bytes.len(), "encoding":encoding, "content":content})
        }
        Command::Note(n) => {
            ensure!(
                n.request.is_none() || Uuid::parse_str(&selector).is_ok(),
                "use the original project UUID with --request to avoid retrying against a different store"
            );
            let request = n.request.unwrap_or_else(Uuid::new_v4);
            let run = n.run.unwrap_or_else(|| Uuid::new_v4().to_string());
            ensure!(!run.trim().is_empty(), "empty run label");
            let content = n.retain.as_deref().map(read_bytes).transpose()?;
            let evidence = match n.sha256 {
                Some(sha256) => Some(Attachment {
                    sha256,
                    retained: content.is_some(),
                }),
                None => content.as_deref().map(Attachment::from_bytes),
            };
            let finding = Finding {
                note: n.text,
                basis: n.basis,
                part: n.part,
                evidence,
                source: n.source,
                source_revision: n.revision,
                relation: n
                    .challenges
                    .map(Relation::Challenges)
                    .or_else(|| n.corroborates.map(Relation::Corroborates))
                    .or_else(|| n.corrects.map(Relation::Corrects))
                    .or_else(|| n.withdraws.map(Relation::Withdraws)),
            };
            eprintln!("project={} request={request}", project.id);
            json!(
                store
                    .submit_with_content(
                        &project,
                        finding,
                        request,
                        &run,
                        &build_id()?,
                        content.as_deref()
                    )
                    .await?
            )
        }
        Command::Reports {
            id,
            pending,
            at,
            cursor,
            limit,
        } => {
            let (filter, after, through) = if let Some(token) = cursor {
                let (mode, rest) = token.split_once(':').context("expected a reports cursor")?;
                let filter = match mode {
                    "pending" => ReportFilter::Pending,
                    "reports" if !pending => ReportFilter::All,
                    "reports" => anyhow::bail!("cannot change the reports filter during a scan"),
                    _ => anyhow::bail!("expected a reports cursor"),
                };
                let (after, through) = page(rest, &project.id)?;
                (filter, after, through)
            } else {
                let filter = match id {
                    Some(id) => ReportFilter::One(id),
                    None if pending => ReportFilter::Pending,
                    None => ReportFilter::All,
                };
                let through = match at {
                    Some(pin) => store.cutoff(&project, &pin, false).await?,
                    None => project.last_event,
                };
                (filter, 0, through)
            };
            json!(
                store
                    .reports(&project, filter, after, through, limit)
                    .await?
            )
        }
        Command::Inbox {
            after,
            at,
            cursor,
            limit,
        } => {
            let (after, through, pin) = match cursor.as_deref() {
                Some(token) if token.starts_with("inbox:") => {
                    let (after, pin) = pinned_cursor(token, "inbox")?;
                    (after, store.cutoff(&project, pin, false).await?, Some(pin))
                }
                Some(cursor) => {
                    ensure!(
                        !cursor.starts_with("changes:"),
                        "expected an inbox cursor; use changes --cursor for a changes cursor"
                    );
                    ensure!(
                        !cursor.starts_with("history:"),
                        "expected an inbox cursor; use history --cursor for a history cursor"
                    );
                    ensure!(
                        !cursor.starts_with("view:"),
                        "expected an inbox cursor; use view --cursor for a view cursor"
                    );
                    ensure!(
                        !cursor.starts_with("reports:") && !cursor.starts_with("pending:"),
                        "expected an inbox cursor; use reports --cursor for a reports cursor"
                    );
                    let (after, through) = page(cursor, &project.id)?;
                    (after, through, None)
                }
                None => {
                    let through = match at.as_deref() {
                        Some(pin) => store.cutoff(&project, pin, false).await?,
                        None => project.last_event,
                    };
                    (after.unwrap_or(0), through, at.as_deref())
                }
            };
            let (receipts, next) = store.inbox_page(&project, after, through, limit).await?;
            if let Some(pin) = pin {
                ensure!(
                    cursor.is_none() || !receipts.is_empty(),
                    "invalid inbox cursor"
                );
                let next = receipts
                    .last()
                    .filter(|_| next.is_some())
                    .map(|last| format!("inbox:{}:{pin}", last.event));
                json!({"project":project.id,"through":through,"pin":pin,
                    "after":after,"receipts":receipts,"next_cursor":next})
            } else {
                json!({"project":project.id, "through":through, "next_cursor":next, "receipts":receipts})
            }
        }
        Command::Receipt(args) => match (args.id, args.request) {
            (Some(id), None) => json!(store.receipt(&project, id).await?),
            (None, Some(key)) => json!(store.request(&project, key).await?),
            _ => unreachable!("clap requires exactly one identifier"),
        },
        _ => unreachable!("handled before selecting a project"),
    })
}

fn read_change(file: &std::path::Path) -> Result<Change> {
    let mut change: Change =
        serde_json::from_reader(File::open(file).context("cannot read change file")?)
            .context("invalid change")?;
    change.fill_evidence_digests();
    Ok(change)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    if let Err(error) = install::dispatch() {
        eprintln!("{}", json!({"format":1, "error":format!("{error:#}")}));
        return std::process::ExitCode::FAILURE;
    }
    let cli = Cli::parse();
    if let Some(Command::Skill { audience }) = cli.command {
        let guide = include_str!("../SKILL.md");
        let (basic, _) = guide
            .split_once("## Maintainer")
            .expect("embedded maintainer section");
        print!("{}", if audience.is_some() { guide } else { basic });
        return std::process::ExitCode::SUCCESS;
    }
    match run(cli).await {
        Ok(mut data) => {
            data["format"] = json!(1);
            println!("{data}");
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{}", json!({"format":1, "error":format!("{error:#}")}));
            std::process::ExitCode::FAILURE
        }
    }
}
