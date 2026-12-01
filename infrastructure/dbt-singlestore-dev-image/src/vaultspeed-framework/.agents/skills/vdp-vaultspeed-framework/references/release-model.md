# VaultSpeed releases: branch model, guards, flows, status, previews

Code: `crates/vdp-vaultspeed-release` (the model and the flows). The hub extension that serves them is in `release-ui`
(last section). **There is no command line for any of this.** Release management exists only through the hub
(`vdp-release-ui release serve`). The crate docs of `vdp-vaultspeed-release` say "used by the CLI and the hub"; the CLI
crate does not use it in its code. Settings and defaults: `config.md`.

## Branch model (decisions the flows keep)

- **`main` is the neutral skeleton**: the framework without DAGs or SQL state; deploy state never lands there. A commit on
  `main` may not touch a path under `skeleton_excluded` (staged zips and PML, `deployed/`, `airflow/`, `ledger/`,
  `logs/`); the rewrite rules in `vaultspeed/staging/manual_changes` are skeleton.
- **Environment branches** `LDV`, `ABT`, `CBT`, `PRD` (lowest first) sit on top of `main` and carry their own deploys.
  Nothing flows back to `main` or sideways, and nothing is based on an environment branch: a merge source (a zip branch,
  a release branch, the branch being built) that contains an environment's own commits is **refused**
  (`EnvironmentCommits`: the first-parent history of each environment branch beyond `main`, i.e. merges into it, CI's
  deploy commits, direct fixes).
- **`release/<n>_<TYPE>`** (`zip_prefix`): one branch per VaultSpeed zip, created by VaultSpeed's agent. **Never
  written by the tools** (not in `VsRules::guard()`'s writable list). CI merges each into the auto environment (`LDV`)
  and deploys.
- **`feature/<DROP>`** (`release_prefix`) is a release: built from `main`, collecting zip branches and PML scripts. The
  name must match `^(\d{4}_E?DROP\d{1,2})(\.\d{1,3})?$` (`2026_DROP25`, `2026_DROP25.1`, `2026_EDROP3`); the `.n` numbers
  VaultSpeed releases within one DROP; the Jira fix version is the part before the dot.
- **Merges into environments** use GitLab's merge message `Merge branch '<source>' into '<ENV>'`, because the
  framework's CI deploys on a message that starts with `Merge branch` or `Auto-merge`. Only `direct_merge_environments`
  (`LDV`, `ABT`) take single zip branches; the others take release branches only. A **direct fix** must not start with
  those words (CI would deploy on it).
- A **reset** is a force push of a branch back to an earlier commit of its own, with the dropped commits listed.

## Flows (`vdp-vaultspeed-release/src/flows`)

Each flow takes a `FlowContext` (the `Vcs`, the rules, `expect`, a `RunControl`) and runs as a preview (`dry_run`: same
steps, nothing pushed) or for real. A real run is a **lease on exactly what the preview saw**: `expect` is the origin head
of the target the preview reported, and a moved branch is `VsError::Stale` ("preview again"; through the hub this ends the
job as failed). Pushes use `PushMode::Expect`. Conflicts pause and ask the release manager (through the `RunControl`; the
hub's job answers).

| Flow | Does | Refuses / fails when |
|---|---|---|
| `build_release` | `feature/<DROP>` from `main` (or extends the branch on origin; `recreate` starts again from `main`), merges the zip branches in order, commits PML scripts (`PmlChange`: add, replace, or remove by file name), pushes | a zip is not a `release/` branch, listed twice or missing on origin; a zip or the branch holds environment commits; `recreate` drops commits and `accept_losses` is not set; bad PML name (letters, digits, `_ - .`, ends in `.sql`) |
| `merge_into_environment` | merges sources (release branches, or zip branches where allowed) into an environment, last merge's message is what CI sees; reports incoming zips and PML, `LowerWarning`s (zips not yet deployed on the environment below; not blocking), whether the push triggers a deploy | target is not an environment, nothing to merge, environment missing on origin; a source not allowed there or holding environment commits |
| `commit_files` | a direct fix on an environment, a release branch or `main` (skeleton paths only) | other branches; empty message or one that looks like a merge; no files; a skeleton violation on `main` |
| `delete_branches` | spring cleaning: deletes zip branches and release branches on origin, each only if origin still has it at the head the overview showed (`BranchDelete.expect`); a branch that moved, is gone or that the remote refuses is reported (`moved`, `gone`, `failed`) and the others still go | no branch given; a branch that is not a zip or release branch (`main`, an environment, anything else: nothing is deleted); branches whose head is in neither `main` nor an environment while `accept_losses` is not set |
| `reset_branch` | back to an earlier commit of the branch (force push) | a branch the guard does not list (zip branches, anything else); target not an earlier commit of the branch; `accept_losses` missing. The guard lists `main`, the environments and `feature/*`, so the guard itself does not stop a reset of `main` (GitLab's force-push right does) |

A merge step ends as `merged`, `resolved` (after a conflict decision), `already` (nothing new), `skipped` (left out at a
conflict) or `planned` (preview). Errors: `VsError::{Git, Refused, Stale, Invalid, Aborted, Zip, Plan}`. Inside a hub job
every one of them ends the job as failed with the message; how the hub maps them to HTTP for reads is documented with the
extension in `release-ui`.

## Status and previews

- `cleanup::report` (from the same refs and the status): every zip and release branch with the environments that contain its
  head (`merged_into`), the environments whose archive has its zips (`archived_in`), how many generations its zip is `behind`
  the newest one, whether its head is `contained` in `main` or an environment, and the reasons it may go:
  `merged_everywhere` (every environment for a zip branch, every one outside `auto_environments` for a release branch),
  `archived_everywhere`, `never_promoted` (nothing of it above the lowest environment; a release branch: in no environment)
  and `outdated` (`behind >= outdated_after`). `cleanup::newest_zip` is the highest zip number among the zips whose tickets
  carry the greatest regular fix version (`<year>_DROP<n>`): a zip made by hand (no ticket) or generated for an older fix
  version is never the newest, whatever its number, and has no `behind`. Without fix versions (no Jira) nothing is outdated.

- `status::status` (from the remote-tracking refs): environments (head, auto/direct flags, zips and PML staged), release
  branches (zips, PML, environments whose branch contains the head), and every zip newest first with its branch, tickets,
  VaultSpeed release, and per environment whether it is staged, **deployed** (the environment's own commit that archived
  it under `archive_dir`, unless a later one removed it; zips `main` carries do not count) and which `deploy_errors_*.csv`
  files its deploy left under `logs_dir`.
- `zips::inspect` reads a zip from git in memory: tickets come from `Comment:` lines of its entries (case-insensitive,
  `ticket_prefix`), the VaultSpeed release from the `DV_NAME` line. Results are cached per blob id. Jira details come
  from the shared tracker; failures are carried as an `error` string per ticket and not cached.
- `preview::plan_preview`: after a merge, the engine planned **offline** on the merged work tree for that environment,
  against the ledger the branch carries (`vaultspeed/ledger/<ENV>.jsonl`, else the legacy `deployed/` state imported in
  memory). No database, no Vault, nothing written. It returns per source how many groups would run or skip, and the
  problems (refusals, halts, errors, grouped with counts), plus the console text `plan` would print.
- `changes`: file and zip-entry diffs between two states (a preview's origin head and its result stay in the object
  database, so they can be compared after a dry run); diffs are limited to 256 KiB.

## The hub extension (in `release-ui`)

The extension that serves these flows, `vdp-vaultspeed-hub` (`VaultspeedExtension`, segment `vaultspeed`, routes below
`/api/v1/vaultspeed/`), is not in this workspace: it lives in `release-ui` and is registered by `vdp-release-ui release
serve` unless `[release_hub.vaultspeed] enabled = false`. Its own clone, jobs (one at a time, the conflict pause), rights per
route, status codes, `[release_hub.vaultspeed]` settings and the TypeScript export are documented there
(`release-ui/.agents/skills/vdp-release-ui/references/vaultspeed-extension.md`; in a release-ui checkout this repository is
the submodule `vaultspeed-framework/`). What this workspace owes it: the flows, rules, guards, status and plan preview
above, `VsReleaseSettings`, and the `ts` feature of `vdp-vaultspeed-release` (`#[cfg_attr(feature = "ts",
derive(ts_rs::TS))]` on every type the hub serialises). A change here reaches the hub by bumping this repository's
submodule pointer in `release-ui`; build and test it there afterwards.
