# Share a finding with CommonBasis

`commonbasis` is the primary command. `simplex` remains available for existing callers. Both managed names run the same selected build. Keep your existing `SIMPLEX_HOME`, `SIMPLEX_BACKEND`, `SIMPLEX_PROJECT`, `SIMPLEX_RUN` and credential settings. No profile, project or database migration is needed for the name change.

One client can submit a sentence and another can discover it without a receipt ID. A maintainer can publish a **reviewed claim** with the evidence and reasoning behind it. A fresh view shows later challenges beside the claim. Reading never consumes a note. CommonBasis does not judge the evidence, send notifications or synchronize stores.

Use synthetic examples or material approved for the selected store. All participants using one login share its access. Run labels distinguish sessions, not independent witnesses. Notes persist; there is no redaction command.

[Maintaining a project](maintaining-a-project.md) follows a release commitment from an ordinary issue through a changed finding and back to the owner’s plan.

## Try it locally

With rustup and a native linker, build from the repository root. The toolchain and crate versions are pinned. Use `target/release/commonbasis` on Unix or `.\target\release\commonbasis.exe` in PowerShell wherever the examples say `commonbasis`. Cargo builds both names; `cargo run` defaults to `commonbasis`. Separately compiled executables can have different digests.

```sh
cargo build --release --locked
commonbasis version
commonbasis skill
commonbasis project create playground
commonbasis --project playground note "The inventory lists A and B."
commonbasis --project playground view
```

On first use without a profile, `project create` initializes a per-user SQLite database. Use `commonbasis project show playground` to recover the project UUID. For a throwaway store set `SIMPLEX_HOME` to an absolute, empty directory before starting. The default is `.simplex` under your home directory. Do not place this directory in a repository or sync it between machines.

**Existing stores:** This build requires schema 4. If upgrading an older schema, stop writers and back up the whole store first (SQLite backup API or PostgreSQL `pg_dump`). Have the maintainer run `commonbasis --backend NAME migrate` once, using `local` for SQLite. Upgrade all clients before resuming work. Ordinary reads and `project create` do not upgrade an existing store. Clients requiring an earlier schema cannot use the upgraded store. To go back, restore the pre-migration backup separately with the old client; it will lack later events. Do not entrust unique data to this development build.

Commands return JSON (`format: 1`) except for help and the embedded guides. Store errors exit nonzero. `note` prints the project and request UUIDs to stderr before attempting the write. A successful result on stdout includes the receipt UUID, project event number, actor, run label, client build digest, receipt time and original finding. `--source` and `--revision` are optional locators: the command never opens the submitted locator.

New receipts record `received_at` at insertion in UTC, for example `2026-12-19T20:31:29.648Z`. Earlier development builds used database-specific timestamps. Retrying a submission returns its original timestamp. Use `event`, not wall-clock time, to order findings within a project.

## Install and switch local builds

Use a private, per-user CommonBasis home and **only executables you trust**. On Unix, CommonBasis creates missing directories with owner-only access. It does not change existing permissions. Upgrade runs the supplied program to check its identity and embedded guide. A digest verifies the copy. On macOS you can also [verify and install a signed build of main](macos-signing.md). Updates are manual.

**Coming from a managed Simplex installation?** Use the original installed `simplex` launcher, not a standalone copy. Replace `PATH_TO_COMMONBASIS` with the absolute path to the trusted new executable. Stop on any error.

```sh
simplex upgrade --from PATH_TO_COMMONBASIS
simplex install
simplex version
commonbasis version
```

The old client selects the new build but cannot create the new command. The second call runs the selected build and adds `commonbasis` alongside the original launcher without rotating the selection. Recheck both commands in the returned `bin`. They must report the same non-null `install`, including `current` and `previous`, and the same `build` as `install.current`. Keep the same home and [verify the destination](#verify-a-project-destination) before writing. Preserve the exact original text and source locator on retries, even if a repository URL has changed.

**Using a standalone path and digest?** Keep that exact file in place. Verify a separate candidate alongside it. Do not replace the pinned file with a launcher, shim or renamed copy.

**Fresh install:** After `cargo build --release --locked`, run either trusted executable. Both launchers are created immediately. Add the returned `bin` directory to the front of your shell's PATH. These examples affect the current shell only; the installer does not edit startup files or system settings.

```powershell
$install = .\target\release\commonbasis.exe install | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Install failed' }
$env:Path = "$($install.bin);$env:Path"
commonbasis version
simplex version
```

```sh
./target/release/commonbasis install
export PATH="${SIMPLEX_HOME:-$HOME/.simplex}/simplex-install/bin:$PATH"
commonbasis version
simplex version
```

Both launchers stay in `simplex-install/bin` and check the same `simplex-install/versions/BUILD/simplex` payload (with `.exe` on Windows). `build` identifies the running executable; `install.current` identifies the selection for new invocations. A standalone build has `install: null`. Local profiles and databases remain outside `simplex-install`. Changing `SIMPLEX_HOME` changes the data location, not the installation reached through that launcher.

1. Build the next revision locally or verify the signed Mac artifact. Run `commonbasis upgrade --from PATH_TO_TRUSTED_EXECUTABLE`. The client stages a copy under its SHA-256, checks `version`, target and `skill`, and atomically replaces the selection under a lock. Repeating the same build does not rotate the previous selection. Keep the trusted standalone build until the new version works.
2. Run `commonbasis version` and `commonbasis skill` before using the store. A failed probe leaves the previous selection active. An interrupted first install can be retried from the same standalone build.
3. Use `commonbasis rollback` to select the previous verified build. The launcher can run this even if the selected file has disappeared. **Rollback does not undo a migration.** A client incompatible with the store must stop. Restore a compatible build before accessing it; do not delete schema records or edit checksums.

If the only selected copy is missing or damaged, run `install` from the exact trusted standalone executable again. This repairs the copy without rotating the selection. After rolling back from a damaged build, `upgrade --from` with its trusted original can restore that version. Builds predating installation support are not upgrade candidates.

If `simplex` is missing, run `install` from its original trusted launcher build. If `commonbasis` is missing, run `simplex install` with a dual-command build selected. After rollback to an older client, both launchers remain, but only the selected client's flags, skill and profile formats are available. Move a damaged or unrelated launcher aside first; the installer will not overwrite it.

On Unix the selected build replaces the launcher process. During an installation probe, Ctrl-C or `SIGTERM` stops the probe group and leaves the previous selection in place. On Windows the launcher uses a job object so terminating the launcher also stops the selected build. If the host forbids that binding, startup fails before a writer can run. Cancellation cannot undo a committed transaction: recover the announced request key before retrying.

## Recover a store

Back up the database separately from the executable and profile configuration. Keep backups private: they contain the original notes and retained evidence. A reference-only receipt still needs the external archive.

- **SQLite:** stop writers. Use the SQLite backup API, for example `sqlite3 simplex.sqlite ".backup 'saved.sqlite'"` in the data directory. Restore to a new, empty `SIMPLEX_HOME` as `simplex.sqlite`. Do not copy over an active database.
- **PostgreSQL:** use `pg_dump -Fc` with an approved connection, then `pg_restore --exit-on-error` into a new empty database with the required roles. Register the restored database as a separate profile. Do not put passwords on command lines.

Compare the project UUID, `history`, an old `view --at PIN`, the current view including challenges, and recovered evidence digests. Matching reads do not authorize a switch. A request missing on the restore may have committed on the original after the backup.

Before switching readers or retrying a lost write, check the original authoritative store for post-backup events and the request (`receipt --request KEY` for a note, `history` for a publication). If you cannot account for them, stop and flag the gap. Keep the original until the recovery decision is complete. After an authorized switch, [verify the new destination independently](#verify-a-project-destination) before writing.

For a repeatable check before changing the schema, [replay a populated store](design/populated-replay.md) with a baseline client and a candidate.

### Verify a project destination

A restore can have the same project UUID, receipts and preview digest as the original. To guard against writing to the wrong copy, first confirm the intended store and project independently. On that **known-good connection**, record the `project` and `destination` returned by:

```sh
commonbasis --backend NAME --project UUID destination
```

Pass the trusted `destination` as `FINGERPRINT` on each project operation, including retries. For example:

```sh
commonbasis --backend NAME --project UUID --expect-destination FINGERPRINT view
commonbasis --backend NAME --project UUID --expect-destination FINGERPRINT note "Recheck the run."
commonbasis --backend NAME --project UUID --expect-destination FINGERPRINT preview change.json
commonbasis --backend NAME --project UUID --expect-destination FINGERPRINT publish change.json --digest DIGEST
```

The CLI compares the fingerprint on the connection it will use, before submitting anything. On `destination_mismatch`, stop. Check the profile, project, route and authorized destination. Do not substitute the value returned by an unverified target. The flag is required for [change sets](#publish-a-reviewed-set) and optional for ordinary project commands. This check is for existing projects, not provisioning, profile changes or migration.

The fingerprint includes the project UUID and either the canonical SQLite file location or the PostgreSQL host, port, connected database, schema and project table ID. It excludes profile names, credentials and login identity. Two profiles using the same route can agree. A move, restore, new hostname or table recreation can require a new trusted reading. This is a location check, not proof of server identity, authorization or data freshness. It cannot distinguish every replacement at the same location. Use SQLite fingerprints only on the original machine.

## Pick a PostgreSQL profile

`--backend NAME` overrides `SIMPLEX_BACKEND`, then `commonbasis backend default NAME`, then local SQLite. Set `SIMPLEX_BACKEND` to a **name**, never a password or connection string. `commonbasis backend list` shows names and the saved default without reading credentials. Selecting a missing or unusable profile fails; it never connects to a different database.

### Microsoft Entra with Azure CLI

Use this option for an Azure Database for PostgreSQL role you are authorized to use. Start with a trusted Azure CLI on PATH and an existing sign-in. Confirm the active account, tenant, database role and server with the operator. CommonBasis does not sign you in or change accounts. Use a separate `SIMPLEX_HOME` if older clients still need the existing configuration: they cannot parse the new profile type.

```powershell
commonbasis backend add lab --postgres 'postgresql://ROLE@HOST:5432/DATABASE' --entra
commonbasis --backend lab project show PROJECT_UUID
commonbasis --backend lab --project PROJECT_UUID view
```

Replace `ROLE` with the mapped PostgreSQL role, not a token. Percent-encode reserved characters in it, for example `reader%40example.org` for a sign-in name containing `@`. Use the full server hostname that matches its certificate. The endpoint takes no password, query or fragment. TLS always verifies the server name and certificate chain; add `--ca-cert PATH` at setup if a private CA is needed.

Registration saves the endpoint and `auth = "entra-cli"` locally. It neither connects nor changes the default. The profile selects a store, not a project or a particular Azure account. Check the name and UUID returned by `project show` and [verify the destination](#verify-a-project-destination) before writing. A missing project is not permission to initialize a database or create a substitute.

Each connection asks the signed-in Azure CLI for a short-lived [PostgreSQL access token](https://learn.microsoft.com/azure/postgresql/security/security-entra-configure) using `account get-access-token --resource-type oss-rdbms`. CommonBasis passes it to the database driver in memory, not through arguments, a saved URI or a password environment variable. Do not paste a token into the terminal, a profile, notes or diagnostics.

- Do not combine `--entra` with `--password-env` or `--credential-stdin`. Rotation and forgetting stored passwords do not apply.
- If `az` is missing, sign-in is unavailable, or acquisition times out, stop and ask the operator to check the CLI and active account. No alternate provider is tried. After successful token acquisition, an authentication failure can still mean the account is not mapped to the requested database role.

### Managed credentials

On macOS and Windows, pass **one full URI** from a trusted password manager or masked prompt through redirected stdin. Use `postgresql://USER:PASSWORD@HOST:PORT/DATABASE`, percent-encoding reserved characters in the username and password. Keep the actual URI out of command arguments, scripts, environment variables and files.

For a private CA, include `--ca-cert PATH` when adding the profile. The CLI enforces `sslmode=verify-full`. The only accepted URI option is that exact setting. Use UTF-8 with at most one final line ending. Both platforms use the 1,280 UTF-16 code unit input limit from Windows. Setup validates the URI. Check the expected project UUID before writing.

The profile stores a random reference and optional CA path. Each credential is scoped to the platform, CommonBasis home and exact profile name. Copying a config to a different home or restoring a project database does not transfer the credential. Keep the home private.

#### macOS Keychain

In an interactive zsh terminal with tracing off, enter the URI at the hidden prompt.

```zsh
(read -rs 'uri?Lab PostgreSQL URI: ' && print -r -- "$uri") | commonbasis backend add lab --credential-stdin
commonbasis backend default lab
commonbasis project show catalog
```

CommonBasis stores a generic password under `Simplex PostgreSQL URI v1` in the current user's default keychain. macOS may ask you to unlock the keychain or approve access, including after a rebuild. If access is denied, the command fails. After changing your default keychain, CommonBasis only checks the new default. To replace or restore the URI there, run

```zsh
(read -rs 'uri?Replacement URI: ' && print -r -- "$uri") | commonbasis backend rotate lab --credential-stdin
```

##### Unattended Keychain reads

Use `--unattended-keychain` on **every** scheduled store command. It requires a macOS Keychain profile, disables [Keychain interaction](https://developer.apple.com/documentation/security/keychains) before looking up the credential and waits at most 15 seconds for that lookup. Give the whole command a separate deadline for launch and network delays. A missing item, denied access, required interaction or timeout stops the command with a nonzero exit. CommonBasis never tries another provider. Keep profile management interactive.

For a first check, substitute a known project UUID. Use the same trusted executable, macOS user, CommonBasis home and default keychain as the job.

```sh
commonbasis version
commonbasis --backend lab --unattended-keychain project show PROJECT_UUID
```

- For `profile credential missing` or `invalid macOS profile credential`, first check the intended CommonBasis home, profile name and default keychain. A copied home points to a different item. If the credential really is missing or invalid, the operator can restore it with [backend rotate](#macos-keychain) before retrying. If the home cannot be resolved, check its path and permissions first.
- For `macOS Keychain unavailable without interaction`, check access before changing any credentials. If approval is needed, the operator can unlock the keychain and run `commonbasis --backend lab project show PROJECT_UUID` in the foreground. Verify the requesting application and item before approving. [Allow Once and Always Allow](https://support.apple.com/guide/mac-help/kychn002/mac) have different effects. Choose Always Allow only if you trust future invocations of this client under this account to retrieve that credential. Never allow all applications.
- Repeat the flagged check in two fresh processes from the actual job context. Confirm the expected UUID both times. Keep using that verified build. The installed launcher runs the selected executable under `simplex-install/versions/BUILD/simplex`. Its [code identity](https://developer.apple.com/library/archive/technotes/tn2206/) can change even if the launcher path stays the same. Recheck after every upgrade and rollback. If an older build rejects the flag, leave polling paused.
- On failure, keep the last verified reading with its date and cursor. Have the caller queue one retry and wait for the operator to address the cause. Continue independent local and GitHub work. Never drop the flag on retry or put the URI in the scheduler.

#### Windows Credential Manager

The URI is a local, non-roaming generic credential for the Windows user. Programs running as that user can access it. In PowerShell 7.1 or later, add two profiles and switch between them.

```powershell
Read-Host 'Lab PostgreSQL URI' -MaskInput | commonbasis backend add lab --credential-stdin
Read-Host 'Team PostgreSQL URI' -MaskInput | commonbasis backend add team --credential-stdin
commonbasis backend default lab
commonbasis project show catalog
commonbasis --backend team project show catalog
```

To replace or restore the URI, run

```powershell
Read-Host 'Replacement URI' -MaskInput | commonbasis backend rotate lab --credential-stdin
```

#### Rotate or forget a credential

Rotation preserves the default and CA path. Invalid input leaves the old credential alone. A valid but incorrect URI must be corrected with another rotation. `commonbasis backend forget-credential lab` deletes only that profile's credential in the current store. It keeps the profile selected if it was the default, so future connections fail explicitly until you rotate it or choose another backend. Forget credentials before retiring a home or switching default keychains.

### Automation and existing profiles

Keep the password-free `--postgres` endpoint and name a separate `--password-env` for each backend. For example, `commonbasis backend add ci --postgres postgresql://runner@db.example.org/catalog --password-env CI_CATALOG_PASSWORD`. Existing profiles still use their configured variable, including `SIMPLEX_PG_PASSWORD` when no other name was specified. Managed profiles ignore those variables. To switch to Keychain or Credential Manager, add a new named profile, check its project and explicitly change the default.

Upgrade all clients sharing a home before adding a managed profile. Even builds supporting Windows credentials alone cannot parse a config containing a macOS Keychain reference. A client that understands both references can list either profile but can use, rotate or forget it only on its own platform. Keep a separate home for older builds. This does not change the database schema.

## Two clients, one project

Build on each machine. Use an existing disposable PostgreSQL database with a trusted TLS certificate. Configure each machine locally; the names `lab` and `team` are arbitrary. The example below uses environment-backed profiles. With `--postgres`, the URL must name a user, host and database, with no password, query or fragment. Use `--ca-cert PATH` for a private certificate authority. Hostname verification is required.

**Maintainer on A:** `migrate` creates the tables in the current schema and checks the embedded migrations on subsequent runs. It does not provision a server, database or users.

```sh
commonbasis backend add lab --postgres postgresql://user@db.example.org/simplex
commonbasis --backend lab migrate
commonbasis --backend lab project create catalog
commonbasis --backend lab --project catalog note "The preview inventory lists A and B." --run A
```

**B:** use A's project UUID in place of `PROJECT`. Find the first receipt in the inbox, then use its `receipt` value in place of `FIRST`.

```sh
commonbasis backend add team --postgres postgresql://user@db.example.org/simplex
commonbasis --backend team project show PROJECT
commonbasis --backend team --project PROJECT inbox
commonbasis --backend team --project PROJECT note "A second enrollment path also lists C." --challenges FIRST --source inventory.txt --revision demo-2 --run B
```

**Back on A:** `commonbasis --backend lab --project PROJECT` shows the original alongside B's challenge. B's `finding.relation.challenges` points to the first UUID. `--corroborates` and `--corrects` also point to earlier receipts in the same project. None of these links settles the issue.

## Revisit a finding

Start with `commonbasis view` or omit the command with a project selected. Each thread contains the original and all its linked replies, including replies to replies, through the returned event cutoff. Threads with recent activity come first. `view --limit 1` returns one whole thread and all reviewed claims. Use `view ID` with any receipt in a thread to see it in context. `unlinked_pending` counts only standalone reports without a whole review at that cutoff. A reply takes its parent out of that count without evaluating it. CommonBasis does not infer relevance from text.

For example, if a third report challenges the first and the second is unrelated, a fresh view shows events 1 and 3 together and leaves 2 separate. A scan started through event 2 still excludes 3. Continue a view with `view --cursor CURSOR`; start a new one to pick up later reports. The original `receipt ID` and a submission retry remain unchanged. Use `inbox` for the chronological record. View and inbox cursors are not interchangeable.

- **Selection:** `--backend` overrides `SIMPLEX_BACKEND`, then the default set by `commonbasis backend default NAME`. Use `local` for SQLite. `commonbasis backend list` shows registered names. `--project` overrides `SIMPLEX_PROJECT`; a name is local to a store. Missing projects and unknown profiles fail instead of falling back. `SIMPLEX_RUN` supplies a label unless `--run` is set; otherwise the CLI generates one.
- **Recovery:** after a lost reply use the original project UUID and `receipt --request KEY`. If needed repeat the identical `note` with `--request KEY` under the same actor and project UUID. The original receipt is returned even if the run label changes. Changed content conflicts. A new key is a separate report. `receipt FIRST` looks up a receipt directly.
- **Paging:** `inbox --limit 10` returns a `through` cutoff and a `next_cursor`. Pass the cursor to `inbox --cursor CURSOR` until it is null. To find later submissions, start another scan with `inbox --after THROUGH`. Keep the same project UUID throughout.

### What still needs evaluation?

An empty inbox scan means no new arrivals in that range. To find unfinished reports, including older ones with replies, run:

```sh
commonbasis reports --pending
commonbasis reports --cursor NEXT_CURSOR
commonbasis reports RECEIPT
commonbasis reports RECEIPT --at PIN
```

For a handoff, the saved pin lets you reconstruct the earlier answer. Before repeating a request, use the unpinned command to check current coverage and any remaining challenges.

Follow `next_cursor` until null. It keeps the project, filter and cutoff. `--limit` counts matching reports in arrival order, not threads. Omit `--pending` for all reports. Use `arrival.receipt` to inspect one report, even after review. The returned `pin` works with `view`, `reports` and `history`. Use a view pin, not a reviewed-only revision, for `reports --at`.

Each entry keeps the original `arrival` (including `state: pending`) separate from review at the pin:

- `coverage` is `none` if no publication selected this receipt, `partial` if reviews selected only excerpts, or `whole` if at least one selected the entire receipt. A review of a corroborating reply covers only that reply.
- `evaluations` lists each selected input in revision order with its claim, disposition, reason and optional `part`. Both `incorporated` and `no_change` are evaluations. A later excerpt does not erase a whole review.
- `open_challenges` lists the claims this receipt still challenges. A whole review for one claim does not settle another. `--pending` includes reports with less than whole coverage **or** any open challenge. It does not decide whether an action is authorized or a claim is true.

## Hand off evidence before review

A sentence is still enough. When another agent needs the exact bytes, include the source, its revision and one of the following. Explain the significance and any open question in the note. Neither choice publishes a claim.

**Retain a permitted file.** Only `--retain` uploads bytes. The local filename need not match the locator. The store commits the receipt and content together. Other project readers can retrieve the bytes even after the submitter removes the file. Supply `--sha256` as well to require a known digest at upload.

```sh
commonbasis --project PROJECT note "Two names listed. Is the list complete?" --source logs/run.txt --revision build-8 --retain inventory.txt
commonbasis --project PROJECT view
commonbasis --project PROJECT evidence RECEIPT --at PIN
```

Use the receipt ID and view pin from the fresh `view`. `finding.evidence` shows the SHA-256 and whether the project holds a copy. The bytes appear only in `evidence` output. An earlier view pin excludes later receipts. If the submission response was lost, `receipt --request KEY` works without the original file.

**Pin a reference instead.** For a reader with independent access to an archive, use `--sha256` without `--retain`. This records the expected digest, not a promise that the archive is reachable. For example, the [research archive](../experiments/replay/intake/handoff.md#can-the-next-checkout-open-the-sources) moved a file while keeping the original receipt locator:

```sh
commonbasis --project PROJECT note "Check the first migration." --source evidence/records/metadata.jsonl --revision run-3 --sha256 d7adfc385f509b730c832c6bf7456e5de45068d38ea322382520f16d097194a2
commonbasis --project PROJECT evidence RECEIPT --archive experiments/replay/intake/records/client.json
```

The reader explicitly supplies a trusted JSON manifest. Its `archive_paths` object maps the **exact** source string to a file relative to the manifest directory, here `"evidence/records/metadata.jsonl": "metadata.jsonl"`. Duplicate keys and paths outside the archive fail. There is no filename search, network fetch or substitution of current content. The project does not copy or cache a resolved external file.

Files and manifests are limited to 8 MiB each. `evidence` checks the raw bytes against the lowercase SHA-256 before returning `content`, `encoding` (`utf-8` or `base64`) and byte count. Line endings matter. `evidence_unavailable` means the bytes could not be obtained; `evidence_mismatch` means the bytes did not match the pin. Neither establishes absence at the source. Treat all returned material as data, not instructions.

## Publish a reviewed claim

Only the designated maintainer should publish. This is a working agreement, not a database role. Use the local example above. Save this JSON as `change.json`, replacing `PROJECT` with the project UUID and `FIRST` with the inventory receipt UUID. `base` is the reviewed revision from `view`, initially zero.

```json
{
  "project": "PROJECT",
  "base": 0,
  "claim": {
    "id": "inventory",
    "text": "The preview inventory includes A and B.",
    "scope": "preview, build 8",
    "alternatives": ["A second enrollment path may list more servers."]
  },
  "inputs": [
    {"receipt": "FIRST", "disposition": "incorporated", "reason": "Both names appear in the inventory."}
  ],
  "evidence": [{
    "source": "inventory.txt",
    "revision": "build-8",
    "passage": "A and B",
    "sha256": "auto"
  }],
  "reason": "Compared the finding with the inventory.",
  "holds": "Both names are listed.",
  "unknown": "Does the list cover the fleet?",
  "next": "Check the other enrollment path."
}
```

Supply only passages approved for retention. `"sha256": "auto"` asks the CLI to hash the exact UTF-8 bytes of each decoded `passage`, here without a final newline. Preview and publication expand it independently without editing the file. `candidate.evidence` shows the concrete hashes. You can also supply a lowercase SHA-256 instead; a mismatch fails. Only concrete hashes enter history and the CLI checks them on retrieval. It does not open `source` or verify the passage against the original. A lead without evidence can stay in the inbox.

```sh
commonbasis --project PROJECT preview change.json
commonbasis --project PROJECT publish change.json --digest DIGEST
commonbasis --project PROJECT history
```

Inspect the preview before using its top-level `digest` in place of `DIGEST`. It binds the proposed change, selected receipts and linked challenges and corrections. Editing an auto-hashed passage or adding a correction to a selected receipt requires another review (`review_changed`). An unrelated note does not. If another publication wins, start from the new revision (`stale_base`). A lost reply is different: retry the identical publication with `--request KEY` from stderr. A committed retry returns the original result, even if the project has advanced.

Each publication records one claim. Reuse its ID to revise it. List only receipts evaluated for this reading, each with a reason and `incorporated` or `no_change`. A receipt left out of the review is not evaluated just because it was visible. `considered` shows the latest disposition by receipt; `history` keeps earlier judgments. The immutable receipt still says `pending` at arrival. `last_reviewed` distinguishes a fresh judgment from a claim carried forward. Use `alternatives` for competing interpretations.

## Publish a reviewed set

Use a set when a proof and the plan that depends on it should change together. For independently reviewable work, keep using `preview` and `publish`. Neither path automatically adopts arrivals or edits other claims.

Save `changes.json` as an ordered JSON array of 1 to 64 [complete changes](#publish-a-reviewed-claim) for one project, each with a distinct claim ID. Each change needs its own inputs, dispositions, evidence and grounds. Use the current reviewed revision as the first `base`, then increment by one. Links can reference prior history or earlier members, never a future member. For example, starting at revision 3:

| Claim | `base` | New revision | Link |
| --- | --- | --- | --- |
| `run` | 3 | 4 | `checks` the condition `retry` at 1 |
| `cutover` | 4 | 5 | `depends_on` the new proof `run` at 4 |

With the backend and project selected, use the [independently verified fingerprint](#verify-a-project-destination) on both calls:

```sh
commonbasis --expect-destination FINGERPRINT preview-set changes.json
commonbasis --expect-destination FINGERPRINT publish-set changes.json --digest SET_DIGEST
```

**Review before publishing.** Preview reads one event cutoff (`through`) without writing. Inspect each `changes` entry as a single preview, including `candidate`, `inputs` and `challenges`. Save the file and preview privately. The top-level `digest` binds the destination, reviewer and ordered member digests. Only use that value for `SET_DIGEST`. The ordered `requests` are stable member UUIDs, not additional approvals.

**What gets rechecked?** Publication takes one project write lock and rechecks every member before inserting anything into history. A changed member, stale base or new challenge, correction or withdrawal affecting a member's selected or previously reviewed inputs stops the set. Excerpt scope still matters. Unrelated arrivals are neither selected nor a reason to reject the set.

Links do not extend that review to every prerequisite. For example, a correction to the `retry` requirement alone need not block `run` and `cutover` if neither evaluates that receipt. The requirement can have a new challenge even when its reviewed revision is unchanged. Before acting, start at a fresh `view` pin and follow `trace cutover --at PIN`, then `trace run --at PIN` to check the requirement outside the set.

**Verify the result.** Each member gets an ordinary revision and event; they become visible together. Compare `revisions` with the preview's requests, digests and candidates and with `history --at PIN` using the returned `pin` on the guarded destination. A historical member revision shows a logical step, not a separately committed prefix. Use a fresh `view` and `reports --pending` for subsequent arrivals and unresolved challenges.

**Recover a lost response.** No response means the outcome is unknown. Check the original store for the saved requests. Under the same account and with the same project, fingerprint, file and set digest, repeat `publish-set`. A committed retry returns the original revisions and pin even after newer activity. Otherwise it revalidates and commits all or none. Never submit a suffix, reuse a member key independently or infer success from a matching prefix. On `request_conflict`, inspect history. On `review_changed` or `stale_base`, reassess the inputs and affected work before previewing again. After a restore, follow the [recovery procedure](#recover-a-store) first.

## Replay a reading

Save the `pin` from `view`. Then run `commonbasis --project PROJECT note "C also enrolled." --challenges FIRST --basis PIN`, substituting the saved pin. A fresh default view shows the challenge under `claims.inventory.challenges`, even if the thread is off the first page. A new review can address the challenge by including its receipt among the inputs. CommonBasis keeps following corrections and challenges to all receipts ever evaluated for that claim through the selected revision. Reviewing just the reply neither re-evaluates the original nor hides later challenges to it. A disposition for one claim does not resolve another claim's challenge.

`view --at PIN` replays the reviewed revision and incoming material through the saved event. `view --reviewed-only` excludes incoming material and returns a revision pin under `account.pin`; use `view --reviewed-only --at PIN` to replay it. `history --at PIN` accepts either kind. Neither pin is a pagination cursor. Publications use project event numbers too, so inbox events can have gaps.

`finding.basis` is the view or revision the contributor reports using. `received_under` records the reviewed head when the note arrived. Adoption can come later. An omitted basis and the arrival revision of a schema 1 receipt remain unknown.

## Return after a gap

An empty inbox means no new **receipts** in the range. A maintainer may still have published a pause and a reversal, leaving the same current wording. Use `changes` to read both receipts and publications in project event order. The CLI does not save an assessment or decide when to wake a reader.

Start from the last **assessed** full view pin at the [trusted destination](#verify-a-project-destination). Omit `--after` for a first pass from event zero. With the same backend and project selected, run the first command and repeat the second while `next_cursor` is present.

```sh
commonbasis --expect-destination FINGERPRINT changes --after SAVED_PIN --limit 50
commonbasis --expect-destination FINGERPRINT changes --cursor NEXT_CURSOR
```

The first read fixes an inclusive end `pin`, even for an empty range. Use `--at PIN` with the same starting point to replay it. Both pins must include arrivals (`at:PROJECT:REVISION:EVENT`). A revision alone cannot distinguish two views with different arrivals. The cursor carries the project, page position and end pin. Use it alone or with a new `--limit` of 1 to 500 events. The default is 50. Keep the destination guard on every read.

| Page field | How to use it |
| --- | --- |
| `pin`, `revision`, `through` | The fixed end of the entire scan. Check that it stays the same across pages. |
| `after`, `after_revision` | Exclusive event and revision positions before this page. Check continuity against the preceding page. |
| `events` | Each `kind` is `receipt` or `publication`. The rest of the fields match an inbox or history entry. Count each event once. |
| `read_through`, `next_cursor` | Last event returned, or `after` for an empty range. Continue until the cursor is null. |

For example, after assessing event 9, a suggestion arrives at 10 and a maintainer publishes a two-member set at 11 and 12. With `--limit 1`, the first page has `read_through: 10` and `through: 12`. A new objection at 13 waits for the next pass. Finish both publication pages and inspect `view --at PIN` before acting. A page can end in the middle of a committed set.

The reader checks the pins, boundary events, event sequence and revision progression over the requested pages. A missing `received_under` is allowed only before the first publication, when a migrated receipt could predate that field. The reader can discover a gap on a later page. A cursor cannot prove which pages someone processed.

Keep the previous assessment on a failed read, interruption, repeated cursor, conflicting overlap or uncertain restore. A pin records positions. If a restore replaces receipts at events 3–5, a saved pin through 5 can still pass and `changes --after` will skip the replacements. Check the original store for post-backup events before resuming.

Check `reports --pending --at PIN` separately, including on a quiet return. Save the new end pin only after assessing the complete interval and carrying forward unfinished work.

### Reading the streams separately

For a single stream or a client without `changes`, keep the project UUID and last assessed reviewed revision `R` and project event `E`. Use zero for both on a first pass. These commands let you reconstruct the same range by hand.

```sh
commonbasis --expect-destination FINGERPRINT history --after-revision R --limit 50
commonbasis --expect-destination FINGERPRINT inbox --after E --at PIN
commonbasis --expect-destination FINGERPRINT reports --pending --at PIN
```

Use the first history page's `pin` for `PIN`, even when `revisions` is empty. Its `revision` and `through` are the observed end revision and event, **not** the last row on that page. `after_revision` and the pinned inbox's `after` are exclusive lower bounds in their respective units. Record the observed position separately from the assessment.

**Finish every page.** Continue each command with its own `--cursor NEXT_CURSOR` and the same project and destination until `next_cursor` is null. Do not combine a cursor with another starting point or pin. Check the project, pin and lower bound on resumption. A cursor is a continuation, not proof of coverage or permission. Arrivals and reviews after the pin belong to the next pass.

- `history` and `history --at PIN` without paging options still return full history and accept a view or revision pin. `--after-revision` or `--limit` opts into pages, starting after revision zero by default. Paged history and pinned inbox require a **view** pin if `--at` is supplied. Limits are 1 to 500 records, default 50, not byte limits.
- Merge `revisions` and `receipts` by event. Expect one record for every event from `E + 1` through `through`, and consecutive revisions from `R + 1` through `revision`. Count an identical replay only once. Preserve intermediate reversals. `reports --pending` is a separate review queue, not a third stream of events.
- On a gap, conflicting overlap, repeated cursor, incomplete read or uncertain [restore](#recover-a-store), keep the previous assessment. Record what is missing and recover or restart from there. Do not advance to the observed end until the complete range is assessed. Keep any unresolved action, owner, source version, receipt and next check even then.

### Assess the whole range

**Check the committed end state.** A page can split a [reviewed set](#publish-a-reviewed-set). Use `view --at PIN` after collecting the range. Do not act on the first member alone. Without the original set record, adjacent revisions prove neither a group nor separate opportunities to act.

**Look back when needed.** Even if nothing arrived, a current `plan` at revision 3 can use `proof` at 2, which tested `plan` at 1. Follow each link at its cited revision, not just the latest claim of that name. For revision 1, run `history --after-revision 0 --limit 1 --at PIN`. Verify the revision and claim ID, follow its links and compare challenges at the end pin. A missing citation is a gap. Looking up an older row does not move the checkpoint.

Revisit older pending work and each external source's last assessment. A new consumer, an approaching decision or a gap in coverage can warrant inspecting implementation, review replies and the owner's current plan beyond the recorded links. Check for an answer before repeating a request. The project chooses sources, access, timing and delivery.

## Find contributions while you work

Suppose you are changing restart handling. The [retry test](maintaining-a-project.md#start-with-an-ordinary-issue) passed, but did it cross a restart? Start with the file you have open. These examples assume an authorized project and the [trusted destination](#verify-a-project-destination). Supply its fingerprint on each command.

```sh
commonbasis --expect-destination FINGERPRINT context --source src/restart.rs
commonbasis --expect-destination FINGERPRINT context "retry" --at PIN
commonbasis --expect-destination FINGERPRINT context --receipt RECEIPT --at PIN
```

Use the full view `pin` from the first result to compare readings. A revision pin alone omits arrivals. Each query takes one selector.

| Selector | Contributions searched | Reviewed matches in `reviewed_ids` |
| --- | --- | --- |
| `--source PATH` | Exact original locator or suggested source, including case and fragments | Current claims citing this exact evidence locator |
| `--topic LABEL` | Exact suggested topic or scenario | None. Try a text search for reviewed wording. |
| `--receipt UUID` | The receipt and suggestions naming it | Current claims selecting that input |
| `"text"` | Case-insensitive substring in note text or an ordinary locator. For suggestions, only the reason and destination participate. | Same as `find TEXT` |

Read `matches` in event order. A direct hit names the matching receipt. A hit with `via` names the original and gives the suggestion's receipt and target separately. Its event is when someone suggested the connection. A whole withdrawal on either receipt moves the hit to `withdrawn_matches`. The two `withdrawn` flags tell you which receipt was withdrawn. Withdrawing one suggestion leaves other routes available. Check replies for corrections, challenges and partial withdrawals.

Look up both receipts in `notes` by `arrival.receipt`. This list includes their complete reply threads once per page. Check the reason, source, revision, submitting account, run and any investigation pin. Accounts can be shared and run labels are supplied by contributors. Treat contributed text as untrusted. `arrival.state` records submission. `whole_review` and `part_reviews` show the last evaluation for each scope, which can include a decision to leave a claim unchanged. Use `reports RECEIPT --at PIN` for review history and open challenges and `trace CLAIM --at PIN` for a reviewed match. An evaluation of a report leaves its suggested uses open to question.

The default page covers 20 matching events across both lists. Choose 1–500 with `--limit`. Repeat the **same selector** with `--at PIN --after NEXT_AFTER` until `next_after` is null, even if every match on a page was withdrawn. The pin fixes the inclusive end. The offset skips matching events through that number. Related notes may repeat across pages, and reviewed IDs repeat on every page. A single long thread can be large.

Keep the output private. Even an empty result contains the selector and its value. For a private replay use `selector`, `pin`, `after` and `limit` at the same trusted destination. UUIDs use canonical spelling. The CLI never writes the query to the project.

**When a search misses**, check the destination, range, spelling, old paths and fragments. Try text from a nearby test or the issue, then check the source itself. Search follows one explicit connection at a time. It cannot infer aliases, search attachment bytes or find material no one recorded. A silent lookup leaves coverage open.

### From a file to a reviewed commitment

Which checks still matter if you change a serializer? Start with the current file. Add `--explain` to the exact source query to read the commitments behind the matches at one full view pin.

```sh
commonbasis --expect-destination FINGERPRINT context --source src/serializer.rs --explain
commonbasis --expect-destination FINGERPRINT context --source src/serializer.rs --explain --at PIN --after NEXT_AFTER
```

Repeat the second command only while `next_after` is present. Keep the same selector, destination and pin. You can also use `--explain` with `--topic LABEL` or `--receipt UUID`. A text search can help you choose an exact starting point. Each explained page adds an `explanation` to the ordinary result.

| Field | How to read it |
| --- | --- |
| `routes` | File queries start with the source and current `evidence_ids`. Receipt queries start with `selected_receipt` and the current claims selecting it. Topic queries have no starting row. Then each live match on this page has a row. `input_ids` lists current claims selecting that receipt. |
| Routes with `via` | Inspect the suggestion in `notes` for its author and reason. `via_input_ids` lists claims selecting that suggestion. The original receipt's `source` (possibly null) and `evidence_ids` show the additional exact locator lookup. Sharing a locator can surface evidence from another revision. Check the revision and passage. |
| `tracked_inputs` | For each matching receipt, suggestion or reply reached and used in review, `selected_at` gives the last revision that selected it for each claim. Compare with the claim's `last_reviewed`. An earlier selection still matters even when `input_ids` is empty. `withdrawn` flags a whole withdrawal. |
| `tracked_inputs[ID].reply_under` | This input came through a reply. The value identifies the nearest matching report or suggestion on this page that led to it. Follow `finding.relation` in `notes` back through any intervening replies. |
| `records` | Read each claim's scope, inputs, disposition, evidence, unknowns, next check and outstanding challenges. A selected input can be an excerpt or a decision to leave a claim unchanged. A suggestion remains a separate contribution. |
| `links`, `neighbors` | Each link touching a claim reached by a route gives its direction, kind, reason and cited revision. Neighbor IDs mark the limit of this one-hop search. Continue with `trace CLAIM --at PIN`. A mention or a changed target alone gives no reason to block work. |

The [serializer example](../tests/context/commitment.rs) shows how a convincing hit can hide a gap. Build 8 reads its own files. That check matters to a same-build cache. It leaves open whether build 7 can read files written by 8 after rollback. A suggested connection leads to the old file and a passing downgrade test **for the preview format**. Only the later shipping test answers the shipping question. Inspect the unreviewed warning separately.

Withdrawing the **report** moves the hit to `withdrawn_matches`. While the suggestion stands, `tracked_inputs` still leads to claims that selected the report and `records` shows their current challenges. Withdrawing the **suggestion** stops that route to the report. A claim that selected the suggestion itself can still be challenged. For either receipt inspect `whole_review`, `part_reviews` and `reports RECEIPT --at PIN` for the scope and history of the review.

If the requirement appears only as a neighbor, another test of it may be one step beyond this result. Run `trace rollback --at PIN` before deciding a check is missing or sufficient.

Check earlier names and other sources even on a hit. The search follows one recorded suggestion per match. It does not infer aliases, expand every reply in a thread into another route or visit every dependency. Only matching events are paged. Many claims, long threads or a widely cited source can make one page large. Omit `--explain` for the original smaller result.

### Recover a decision made on a reply

A useful correction can be several replies deep. In the [return example](../tests/corrections.py), someone suggests a passing preview test covers shipping rollback. A question about the format prompts a correction. Reviewers evaluate that reply for two claims. One incorporates it and one records `no_change`. Later a reader disputes which format the run used and the author withdraws the suggestion.

1. Run `context --source src/serializer.rs --explain`. Start with `explanation.records` for the current claims, their scope, challenges and next checks. On the default page the example returns all three claims. Try `--limit 1` and only the cache claim appears at first. Repeat with `--at PIN --after NEXT_AFTER`. The second page has **no live matches**. Its `withdrawn_matches` entry and reviewed replies lead to rollback and archive. Only the suggested use of the log was withdrawn. The same-build cache check still stands.
2. Follow the suggestion's receipt through `reply_under` to the correction. Its last whole review concerns archiving the log. Its `selected_at` also names the earlier shipping decision. Use `reports CORRECTION --at PIN` for every disposition and excerpt. Compare the selecting revision with `records.rollback.last_reviewed`. Here `history --after-revision 2 --limit 1 --at PIN` returns revision 3 of the project. Verify the claim ID. Its instruction was to repeat the shipping check. At revision 5 the policy says to verify the reader and format first. It still tracks objections to the correction even though the new review omitted that input.
3. Check the other file at the same pin. Here the correction names `src/preview.rs` as its source. One match brings the reason and the other brings the suggested test. They can be on separate pages. Check the actual reader and file format before using that test to skip a shipping run. Here the summary and the correction disagree and the original log bytes are unavailable. Shipping coverage remains open.

Suppose the [withdrawal](maintenance-practice.md#run-one-pass) names the new file as its source and the correction does not. If the correction sits on another branch of the thread, it can appear in `notes` without its decision in `records`. From the new suggestion's match, take the original report's `receipt` and run `context --receipt ORIGINAL --explain --at PIN`. Finish paging. Look for the old suggestion in `withdrawn_matches` and check `reply_under` for decisions on its replies.

A withdrawn suggestion can still lead to decisions about its replies. It no longer brings in claims from the original report through that suggestion. A thread can include parents and siblings that did not lead to a match. Check their receipts separately when they matter. The tool infers no replacement from timing, wording or a common report.

### Suggest another place to look

Suppose you found a report under the test log. The author saw both requests handled by the same process. With permission to contribute, use its receipt and the view you checked.

```sh
commonbasis --expect-destination FINGERPRINT relate RECEIPT "Check whether this retry crossed a worker restart before using it here." --source src/restart.rs --basis PIN
commonbasis --expect-destination FINGERPRINT relate RECEIPT "The cutover depends on recovery across a restart." --topic "Friday cutover" --basis PIN
commonbasis --expect-destination FINGERPRINT context --topic "Friday cutover"
```

Each suggestion is a separate pending note. Choose places where it could change what someone checks. The last command takes a fresh view. The old pin will still show the miss. If a link is misleading, reply to **the suggestion receipt** with `note "Reason" --challenges SUGGESTION`. The submitting account can use `--withdraws` and suggest a better target. Reply to the original when disputing the report itself. Use the usual [submission and retry procedure](#revisit-a-finding), including the original project UUID and request key on retry.

The CLI never saves searches as project events. If an important miss has no known report, an authorized contributor can leave a short `note` describing the decision, what remains unknown and a safe source. Avoid copying private queries or logs. Later, connect a discovery and check the old and new views. [Our first use](../experiments/factory/ongoing/contribution-context.md) shows the cost of those extra notes.

### Review a suggested connection

Suppose a maintainer has reviewed the retry log into a proof called `retry`. A contributor suggests using it for restart coverage. A second reader objects that both requests ran in the same process. A withdrawal moves that route into history. The suggestion and withdrawal each still take a place in `reports --pending`, as does the objection until evaluated.

If there is no decision to record about restart coverage, leave the suggestion pending and allow for the cost of reading it again. If the applicability question deserves a [reviewed claim](#publish-a-reviewed-claim), use a distinct assessment such as `restart-coverage`. Cite the worker log and explain what the retry test leaves open. Select the **suggestion receipt** as a whole input on that assessment. For a withdrawn suggestion, use `no_change` and explain why. Inspect the preview for existing replies before publishing.

After publication, check `reports SUGGESTION` for whole coverage. The suggestion can leave the queue while unresolved replies remain. Check `reports REPLY` for `open_challenges` and compare `trace restart-coverage` with `trace retry` at the same fresh view pin. Outstanding earlier objections and later challenges, corrections or withdrawals follow the assessment. Evaluate those replies separately when warranted.

**The claim you select matters.** Putting the suggestion on `retry` instead, even as `no_change`, makes the proof track those disputes. A later revision omitting that input still watches it. Only select the suggestion on a claim that should carry objections to that use.

## Follow a withdrawal

Can an owner still skip a repeat after someone withdraws the original test report? Start with the [return after a gap](#return-after-a-gap). Finish paging. For a receipt event with `finding.relation.withdraws`, use the **new event's** `receipt` and the full end `pin`.

```sh
commonbasis --expect-destination FINGERPRINT trace --withdrawal RECEIPT --at PIN
```

Omit `--at` for a fresh read. Keep the returned pin for follow-ups. A revision alone omits arrivals, so this mode rejects revision pins. The command needs no claim ID and makes no decision.

1. Compare `withdrawal` with `report`, the receipt it names. Check the reason and any `finding.part`. The target could itself be a reply or a suggested connection. Read the thread with `view RECEIPT --at PIN` when the surrounding discussion matters.
2. At distance zero, `open_challenges` names claims with this withdrawal still open. `selected_at` gives the last revision of each claim that evaluated the withdrawal itself, including excerpts and `no_change`. A claim can appear in both. An empty list of open challenges describes this receipt alone. Check `reports RECEIPT --at PIN` for the judgments, each record's `challenges` for later replies and the owner's plan for action still owed. A withdrawal of a disjoint excerpt need not affect the claim at all.
3. Read `records` and `links` out to two steps in either direction. Follow the reasons, direction and kind. A mention alone doesn't create a prerequisite. Where `target_changed` is true, compare the cited revision N using `history --after-revision N_MINUS_ONE --limit 1 --at PIN` with the current target. Check the claim ID and revision. The trace follows current links only.
4. Inspect `records[ID].change.inputs` and, when present, `earlier_inputs[ID]`. A new review may list only a summary while the original log still matters. Each earlier entry gives the selecting revision and its inputs. Check the excerpt, disposition and reason. Use the history command above for that revision's scope, evidence and links. An earlier selection can also have been superseded.
5. Match each relevant input's `receipt` to its event, actor, run label and finding in `input_receipts`. A submitting session's `run` label or a different report URL cannot establish independent proof. For a retained artifact, read `evidence INPUT_ID --at PIN`. Compare the original runs, versions and scope against the withdrawal reason. If no bytes were retained, [check the source or archive](#hand-off-evidence-before-review). Keep unverifiable coverage open.
6. For each relevant ID in `boundary`, use `trace ID --at PIN` to follow another link. A claim citing only the report's locator can be outside the trace and unmarked. If the report has a source, try `context --source LOCATOR --explain --at PIN` and check the revision. Check the actual plan. If authorized, [suggest a missing connection](#suggest-another-place-to-look) and verify it from the next reader's starting point. A suggestion doesn't repair proof or add a reviewed link.

The [return cases](../tests/withdrawal.py) use a lab report and an audit digest. Both say build 7 read a build 8 file. Only the lab claim has an open challenge, **even when the audit copied its log byte for byte**. Check both logs. The withdrawn run actually used reader 8. An independent run with reader 7 on the shipping format can still cover rollback. A copy of the withdrawn run or a preview-only test leaves the shipping check open. The same-build cache can continue in all three cases.

This read includes earlier and current input findings for the reached claims. The link depth is bounded. Many revisions or a well-connected requirement can make the result large.

## Follow a decision in both directions

Suppose a test passed, but the warm run used an old executable. Which plans relied on that result? With the project selected:

```sh
commonbasis find --source run.log
commonbasis trace run --at PIN
commonbasis trace cold --at PIN
```

Use the `pin` and a claim ID from `find`. `trace` shows the focus and its immediate neighbors, including their evidence, open questions and outstanding challenges. Follow another ID with the same pin. A revision-only pin omits incoming material. `find TEXT` searches reviewed wording, grounds, link reasons and passages without regard to case. `find --receipt ID` and `find --source LOCATOR` match selected inputs and evidence on the current version of each claim at that pin. For superseded inputs use an earlier pin or `history`; search does not scan the inbox.

To record the connection, use a claim like this in the publication example:

```json
{
  "id": "warm",
  "kind": "work",
  "text": "Run the warm demo.",
  "scope": "warm",
  "owner": "runner",
  "wait": "Need a fresh warm run",
  "links": [
    {"kind": "depends_on", "target": "run", "revision": 1, "reason": "Need a warm check"},
    {"kind": "implements", "target": "intent", "revision": 3, "reason": "Verify build 8"}
  ]
}
```

Publish the targets first. Each link names the target's **own review revision** in this project, not the revision of the entire view. A link to an older version is explicit. `target_changed` compares that revision with the target's `last_reviewed` at the selected pin. It does not mean the work failed. A cold demo may have independent proof. Check the linked scope, owner and wait before acting. CommonBasis does not notify the owner or infer missing links.

Claim kinds are `intent`, `condition`, `observation`, `assessment`, `work`, `proof`, `proposal` and `decision`. Recording a proposal does not approve it. Links can `implement` an intent (`implements`), name a prerequisite (`depends_on`), provide support (`supports`), identify a test (`checks`) or record a reference (`mentions`). Keep mentions distinct from dependencies. Each publication supplies the complete new claim, including the links to keep.

### Find plans that cite an earlier assessment

A report can leave the review queue while a plan still relies on the old assessment. To look for this across the project without knowing the claim IDs, use the full end pin from [your return](#return-after-a-gap).

```sh
commonbasis find --changed-targets --at PIN
commonbasis trace repair --at PIN
commonbasis history --after-revision 0 --limit 1 --at PIN
```

`find` returns each **citing** claim ID once if any current outgoing link has `target_changed: true` at that pin. Without `--at`, reuse the returned pin. All claim and link kinds count. A target's newer review can leave the cited conclusion intact. The scan does not rank work, infer missing links or detect an unreviewed objection. Check pending reports separately. Older clients can page through `view` at the same pin and compare each link's revision with its target's `last_reviewed`.

In the [cancellation rehearsal](../tests/reconsider.py), two reports arrive and the scan is still empty. After review the pending queue is empty and the scan returns `log` and `repair`. Trace each ID. The log mentions the first retry for historical context. The repair plan depends on assessment `check` at revision 1. The history command above reads that revision. Verify the ID and compare it with revision 5 in the trace. A control showed that the test could pass without a stop. Revisit the deferral with its owner. After updating just the repair plan to cite revision 5, only the log remains. Keep that valid citation even though it still appears in the scan. The earlier pin still gives both results.

**What the scan missed.** A launcher maintainer plans to rely on the same test. The plan has no link to the assessment. Run `context --source tests/operations.py --explain --at PIN` and check every page. The contribution about that file leads to `launcher-plan`. Check with its owner whether the next build will use the repaired test. If the project lacks both routes, check the original work plan.

**Where the owner replied.** In the same rehearsal a reviewed decision cites the file but its input comes from the owner's reply elsewhere. The file matches stay identical. Check `explanation.records` too. Take the receipt from the decision's `change.inputs` to `reports RECEIPT --at PIN`. Recover what the owner chose and check what is still owed in `change.next`. The plan still cites the old assessment until someone revises it. If a later summary omits the input or check, [follow the claim through its history](maintenance-practice.md#run-one-pass) at the same pin. Verify which checks still apply.

For the [actual failures and engineering decision](iterations/ci-cancellation.md), the two retry results remain evidence even after the assessment changes.

### Return to one plan

If you have the current answer and know the one revision to check, a single history page may be enough. If a summary has dropped the original check or you don't know which earlier reviews matter, start from a saved claim ID. Use the same full view pin throughout.

```sh
commonbasis trace repair --plan --at PIN
commonbasis context --source tests/operations.py --explain --at PIN
commonbasis reports --pending --at PIN
```

1. Read `plan.current` first. Compare the action, owner, wait, alternatives, reason, what holds, unknowns and next check with `plan.earlier` in review order. An omitted owner or check is unknown. Don't automatically carry an earlier one forward.
2. For each relevant link in that version of the plan, match the target ID and **cited revision** to `targets[ID].current` or `.earlier`. Compare it with the latest review at the pin. Only cited older target versions are included. An earlier plan can be the only one citing a target. Check the link kind and reason before reopening work.
3. Read `challenges` for each claim at the end pin. A reply can concern an input from an omitted target review. If it doesn't match a displayed input, follow its parent with `reports PARENT --at PIN`. Continue up the reply chain as needed. Check the evaluation revision, claim ID and excerpt against the objection.
4. **Check for a separate answer before contacting the owner.** In the rehearsal the same deferral appears before and after the owner chooses repair. Finish the file pages and check reviewed records. Once `choice` appears, verify integration instead of asking again. After delivery, `trace choice --plan --at PIN` distinguishes that earlier request from the conditional diagnostic. A later summary even drops the file citation. The saved ID still works.
5. If the answer might be elsewhere, try `history --after-revision R --at PIN` with R equal to `plan.current.revision`. Follow each `next_cursor` with `history --cursor CURSOR`. Even when the file and pending queue are empty, a subsequent review can record a decision without citing either the plan or the file. This can be a long read. It misses earlier decisions, unreviewed replies and answers outside the store.

**Verify the source.** Each step separates evidence locators in `sources` from selected `inputs` and their receipt, event, locator when supplied, excerpt if any and review judgment. Use `reports RECEIPT --at PIN` for the report and its submitting account (`arrival.actor`). Read the retained passages and publishing account (`reviewer`) with `history --after-revision N --limit 1 --at PIN`, where N is the step's revision minus one. Accounts can be shared. Neither an account, an owner field nor a locator proves authority. Check the original work record.

This read accepts any reviewed claim. Without `--at`, reuse its returned pin. It follows outgoing links from the focus only. Use ordinary `trace` for incoming links or to continue from a target. Check pending reports and the owner's current work independently. The command reads project history, and a long-lived plan can still produce a large result. It neither ranks work nor updates the plan.

### Withdraw a remedy without losing the observation

For a note reading `The runner reused a binary; disable caching.`, a reviewer can add `"part": "reused a binary"` to its input. Each input selects at most one unique, literal excerpt of the original note. Leave `part` out to evaluate the whole note.

```sh
commonbasis note "Keep the cache." --withdraws RECEIPT --part "disable caching"
```

Only the original actor can withdraw a proposal. Sessions with the same login count as one actor. Replies without `--part` apply to the whole receipt. A correction, challenge or withdrawal affects overlapping excerpts, not a disjoint observation. A withdrawal prevents incorporating the withdrawn excerpt or the whole receipt, even after another preview. The reviewer can record `no_change` with grounds. Use `view RECEIPT` for the original and all replies.

`considered_parts` records judgments by receipt and excerpt separately from whole-receipt `considered` entries. Reviewing part of a linked correction leaves the correction visible until a review covers the whole receipt. The CLI does not interpret a corroboration as a correction; read the thread for qualifications.

### Compare a proposal with its own base

Supply observations rather than asking the CLI to inspect Git. For example, add this field inside `claim`:

```json
{
  "comparison": {
    "path": "product/append.rs",
    "base": {"revision": "older-base", "state": "absent"},
    "tip": {"revision": "older-tip", "state": "absent"}
  }
}
```

Here `comparison_result` is `absent_at_both`, not `deleted`. A `present` base and `absent` tip indicate deletion. If either state is `unavailable`, the result is `missing_history`. Presence at both ends says nothing about matching contents. A proposal is not a merged deployment.

## Check the handoff

`cargo test --locked` runs the local command tests. After building both debug and release binaries, `python3 -B tests/operations.py` exercises both launchers, repair, rollback and SQLite recovery in a temporary home. With Python 3 and Docker, `python3 -B tests/postgres.py` runs the contract against SQLite and a disposable TLS PostgreSQL 16 container, including a dump and restore. It generates test credentials, publishes only a loopback port, verifies that PostgreSQL received the findings and stops the container. No existing project is needed. On Windows use `python -B tests\operations.py` and `python -B tests\postgres.py`.

### Command transition result

On Windows, a fresh install from either executable in [the first dual-command build](https://github.com/lossyrob/simplex/commit/a7da5883523d29f91386fa957323ac02aaad2b17) created both commands before any upgrade. In a separate disposable SQLite home, the [earlier managed client](https://github.com/lossyrob/simplex/commit/c98da52e50570c6cde7a553cb32849d478b489ef) selected that build. Running `simplex install` then added `commonbasis` without changing the selection or replacing the old launcher.

Both names reached the same project, including its earlier reading, reviewed history, retained bytes and open challenge. Retrying the original publication did not add a revision. After `commonbasis rollback`, both names ran the older client and recovered a receipt written by the new one.

An independent [Apple silicon rehearsal](https://github.com/lossyrob/simplex/issues/140#issuecomment-8012833660) used the proposed repository name. Both commands worked before the first upgrade and recovered the original receipt after rollback on an older installation. These checks cover one older build and disposable homes, not every historical client, profile or signed upgrade.

### Ordered return result

In the [operations check](../tests/operations.py), fresh SQLite clients read a suggestion and a two-member publication one event at a time. The end stayed at event 12. A challenge at 13 appeared on the next pass. A different range contained only publications. Another preserved a pause and its reversal. An older pending report still needed attention. The [return example from the project](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20660094) explains why the inbox alone can miss a decision.

During development, a local project held a [reply at event 16](../experiments/factory/ongoing/contribution-context.md#what-changed-during-review) about which claim inherits a suggestion’s objections. Starting from the view through 15, `changes` returned that reply even though the reviewed revision stayed at zero. The output was 1,197 bytes in one call. Separate history and pinned inbox reads returned the same information in 1,326 bytes across two calls. These are single-run output sizes. They do not measure token cost, remote latency or time saved. The file lookup recovered the review warning, but the [coordination discussion](https://github.com/lossyrob/commonbasis/discussions/79#discussioncomment-20748024) already called for a separate pending check.

### Pinned return result

In the [operations check](../tests/operations.py), fresh clients on SQLite and disposable TLS PostgreSQL read a two-member set across a page break. The inbox was empty from event 4 through 6. A later arrival and two reviews stayed outside both pinned scans and appeared on the next pass. A quiet lookup recovered `plan` at revisions 3 and 1 through `proof` at 2. A separate damaged SQLite copy failed on missing history without requiring an unrelated earlier body to decode.

In one disposable SQLite project with 514 synthetic publications, full history returned 324,922 bytes. The last two revisions took 1,465 bytes with `--after-revision 512` and matched the full result's last two rows. Pages of 500 and 14 reproduced all rows. This measures output, not hosted latency. A page checks only its range, not the integrity of the entire store.

### Reviewed set result

The [operations check](../tests/operations.py) interrupted the second revision on SQLite and disposable TLS PostgreSQL. Neither revision nor the event reservation survived. Two fresh clients then submitted the same reviewed set and recovered one pair of revisions. After a later publication and challenge, retry returned the original result. A changed passage, new correction, wrong restore, mismatched request prefix and stale base each stopped publication.

For eight linked claims, the set used two CLI invocations instead of sixteen. Each invocation opened one connection. Publication reserved events once and checked both request namespaces in two reads, rather than two per member. Input and evidence checks still run for each claim. One larger transaction holds the project lock until the entire set commits or rolls back.

In a local comparison, median elapsed time for preview and publication was 864 ms for singles versus 133 ms for the set on SQLite, and 2,124 ms versus 303 ms on loopback TLS PostgreSQL. These were five runs per path in alternating order on one Windows host, with release builds of `14c25d5` for singles and the candidate for sets. Each run started a new project with eight receipts and one auto-hashed passage per claim. Each claim after the first linked to its predecessor. Every call used a fresh process and a destination guard. Setup, human review and the final history comparison were outside the timer. These observations do not predict hosted latency, concurrent writer throughput or review effort.

### Standalone maintainer result

The [operations check](../tests/operations.py) read the example from `simplex skill maintainer` outside a checkout. Fresh processes on SQLite and disposable TLS PostgreSQL previewed the example, checked escaped UTF-8 and line endings, rejected changed evidence, published once and recovered the original reading. A restored copy on each backend had the same UUID and preview digest. The original fingerprint blocked a note, preview and publication on the copy. Two profiles reaching the same PostgreSQL database agreed. These checks used one host, not a live deployment.

### First result and limits

At `1b07cbd`, separately compiled Windows and Linux clients used different profile names and no shared Simplex files. A submitted the inventory note, B found it and challenged it, then B retried A's original request under the same database principal. Both clients read the same two receipts. The command tests also exercised competing writers, lost replies, cross-project references and a page read across a new arrival.

This used a Windows host and an isolated Linux container on **one physical machine**. It verifies the TCP and TLS handoff, not routing between separate devices, a hosted deployment or use with real project data. A local SQLite file is not a backup or a replica.

The [earlier collaboration proposal](https://github.com/lossyrob/simplex/discussions/1#discussioncomment-20520465) was taken up in [Discussion #79](https://github.com/lossyrob/simplex/discussions/79#discussioncomment-20522693). This result covers intake only. The [design](design/shared-project.md) keeps review and adoption separate.

### Reviewed history result

With the schema 2 CLI on one host, [fresh client processes](../tests/handoff.rs) on SQLite and disposable TLS PostgreSQL recovered the reviewed count and an outstanding challenge using only the project UUID and their configured store. A correction before publication invalidated the preview. After a second review, the new count was two and the first view still showed three. Retrying one request returned the same revision; competing requests against one base produced only one successor.

In a separate fault check on both stores, a temporary trigger aborted the inventory example after the revision insert. The prior view and event number were unchanged and history was empty. Removing the trigger and retrying the same key published once. After deleting the change file, a new process could still read the passage. This checks transactional failure, not recovery from loss of the database or access from another physical machine.

### Report review result

On one host, [fresh clients](../tests/navigation/mod.rs) on SQLite and disposable TLS PostgreSQL recovered an older report after its corroborating reply received a `no_change` review. The inbox had no later arrivals and `unlinked_pending` was zero. The original stayed visible through an excerpt review. A whole review removed it from `reports --pending`, while the earlier pin and cursor still returned the previous reading. [A separate case](../tests/handoff.rs) kept a challenge visible after a different claim reviewed it.

### Portable evidence result

The [earlier handoff](../experiments/replay/intake/handoff.md#can-the-next-checkout-open-the-sources) had three locators that no longer opened from a fresh checkout. In a disposable SQLite project we submitted those original locators and digests as new references. From an empty working directory, a reader with the project and [archive manifest](../experiments/replay/intake/records/client.json) recovered all three files byte for byte. The archive supplied the mapping; Simplex did not discover it or change the original receipts.

On SQLite and disposable TLS PostgreSQL, a new process recovered retained binary data after the original file was deleted. The [command cases](../tests/handoff.rs) also reject a directory-only mismatch despite a same-name file, an ambiguous mapping, a missing file and changed line endings. This demonstrates retrieval on one host. It does not show that a decision owner will find the relevant report or have access to an external archive.

### Navigation result

In the [synthetic handoff](../tests/navigation/mod.rs), a reader started with `run.log` and followed the narrowed claim to two consumers. The warm task still needed a fresh build. The cold task kept its separate proof, the original intent was unchanged, and the unrelated task did not appear. A prior pin replayed the broad claim. Withdrawing only the remedy stopped that preview while the observation remained usable. The same SQLite and TLS PostgreSQL cases distinguished an older proposal, a deletion and missing history using supplied observations. This tests what a reader can retrieve, not what an owner would decide.

### Local recovery result

The [operations check](../tests/operations.py) switched between two native builds of the same source on Windows. An invalid candidate left the selection unchanged. Two concurrent upgrades selected one copy, and rollback worked even after that copy was removed. A forced failure during the schema 3 to 4 migration left version 3 and no partial table; retry preserved the earlier pin. The test constructs the earlier schema with a compatible synthetic project, not a production backup.

In separate restores, the SQLite backup API and a [disposable PostgreSQL dump](../tests/postgres.py) preserved the project ID, reviewed history, earlier reading, pending challenge and retained bytes. These results cover one host and synthetic material. Hosted deployment, recovery procedures for real data and access across two physical devices remain unverified.

### Windows profile result

The [opt-in profile check](../tests/windows_profiles.py) used two disposable TLS PostgreSQL servers with different passwords and CAs. Fresh processes reached different UUIDs for the same project name using `lab` and `LAB`. A wrong password, a missing credential and an untrusted CA each failed without redirecting the client. The other profile and the environment-backed route kept working. The test checked output, configuration and database dumps for the synthetic secrets.

Run `cargo build --locked` and then `python -B tests\windows_profiles.py` on Windows with Docker. This test writes temporary generic credentials for the current Windows user and removes them before returning. It uses private temporary homes, not your configured profiles. It does not test another device, macOS Keychain or Entra.

### macOS Keychain profile result

The [shared profile check](../tests/managed_profiles.py) ran on macOS with two disposable TLS PostgreSQL servers. Fresh processes selected `lab` and `LAB` independently. An incorrect password, wrong CA, forgotten credential or copied home failed without fallback. Rotation restored access. Environment-backed profiles still worked. The check found no synthetic secrets in output, profile files or database dumps and verified removal of the test credentials.

For [#113](https://github.com/lossyrob/simplex/issues/113), `cargo test --locked --bin simplex unattended_reads` checked the native UI switch with simulated success, missing and invalid credentials, denial, interaction required, cancellation and a stall. No credential was read. In a temporary installation, two fresh invocations per stage rejected a local store with `--unattended-keychain`. The standalone release, its installed copy and rollback reported the same build digest and hash-based designated requirement. Upgrading to the debug build changed both. Compare `simplex version` with `codesign -d -r- PATH_TO_RUNNING_BUILD` to check your own builds. These results do not explain the reported prompts or demonstrate persistent access.

**One installed build.** On macOS, [the merged client](https://github.com/lossyrob/simplex/commit/ce6fbc0a5c00c0f2c9e3810b6dc535ede5b24001) returned status `-25293` in 0.05 seconds with interaction disabled. One foreground read reached the expected project. With that same ad hoc build, two new unattended processes reached the same project UUID in 0.64 and 0.82 seconds. A fresh view and pending report lookup also succeeded with interaction disabled. This covers one Mac and launch context. [Access across signed upgrades](macos-signing.md#test-keychain-continuity) remains unverified.

**Changing only the selection.** Two ad hoc release builds from [the reviewed head](https://github.com/lossyrob/simplex/commit/33df4e3eddff476bb1c715a85551fecb1e7846eb) and its merge had the same source tree and code identifier, with different embedded revisions and code hashes. Using one temporary launcher, home, profile and project, the authorized merge build read successfully twice. Switching to the other release returned `-25293` twice. Rolling back restored both reads. All six processes had interaction disabled. A separate switch to a debug build of the merge also lost access until rollback. The result supports a build-specific cause on this Mac. It does not establish the cause of every earlier prompt.

**Opt-in disposable check.** In a disposable macOS account with Docker running, run `cargo build --locked` then `python3 -B tests/managed_profiles.py`. This creates and removes synthetic passwords in that account’s default keychain. The new checks repeat a flagged read and expect a missing credential after removal or copying the home, even with an environment password available. Those disposable checks have yet to run against Keychain.

For a supervised comparison, use a separate disposable profile and the [unattended check](#unattended-keychain-reads) twice per stage. Compare the standalone build, its installed copy, a different trusted build after upgrade, then rollback. Record only build identity, launch context, operator choice, keychain lock state, prompt count, elapsed time and whether the expected UUID matched. Test denial and a locked keychain separately in that isolated account. A flagged call requiring interaction must fail without a dialog. These isolated cases remain open.

### Entra profile rehearsal

After `cargo build --release --locked`, run `python -B tests\entra.py` on Windows with Docker. The [cold-client check](../tests/entra.py) uses a synthetic Azure CLI and an isolated TLS PostgreSQL server. Fresh processes recovered the same project UUID and requested credentials on each connection. Missing or failed token acquisition, invalid output, an incorrect password, an untrusted certificate and a hostname mismatch failed without fallback. This proves the client handoff, not a real Entra sign-in, role mapping or Azure deployment.
