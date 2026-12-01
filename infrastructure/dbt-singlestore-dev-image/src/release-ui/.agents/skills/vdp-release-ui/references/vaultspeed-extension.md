# The VaultSpeed extension (`vdp-vaultspeed-hub`): settings, jobs, rights, routes, TypeScript

Code: `crates/vdp-vaultspeed-hub` (the extension) and `crates/vdp-release-ui-cli/src/vaultspeed.rs` (the factory that
registers it). The release model it serves (branch model, guards, the flows `build_release`, `merge_into_environment`,
`commit_files`, `reset_branch`, status, plan preview) is `vdp-vaultspeed-release` in the `vaultspeed-framework`
submodule and is documented there: `vaultspeed-framework/.agents/skills/vdp-vaultspeed-framework/references/release-model.md`.
**There is no command line for any of it**: release management for VaultSpeed exists only through this extension
(`vdp-release-ui release serve`; `vdp-vaultspeed` has no `release serve`).

## Wiring

`vaultspeed::extensions` is the `ExtensionFactory` `main` passes to `run_command`. It warns about every
`[release_hub.<key>]` table other than `vaultspeed`, reads `[release_hub.vaultspeed]` (`VaultspeedHubSettings`), returns no
extension when `enabled = false`, and otherwise builds a `VsConfig`:

| `VsConfig` field | From |
|---|---|
| `repo_dir`, `repo_url` | `[release_hub.vaultspeed]` (`repo_dir` joined to the current directory) |
| `gitlab` | only with sign-in on (`[release_hub].auth = "gitlab"`): `GitLab::resolve` over `[release_hub.vaultspeed]` `repo_url`, `gitlab_url` (else `[release_hub].gitlab_url`), `gitlab_project`, `push_url`; all three must resolve or the start fails (exit 2) |
| `release` | `[vaultspeed_release]` (`VsReleaseSettings`, in `vdp-vaultspeed-release`) |
| `vaultspeed` | `[vaultspeed]` (`VaultspeedSettings`, in `vdp-vaultspeed`; used by the offline plan preview) |
| `keep_jobs`, `git_timeout`, `conflict_timeout` | `[release_hub]` `keep_jobs`, `git_timeout_secs` (`0`: none), `conflict_timeout_secs` |
| `state_dir` | `<[release_hub].state_dir>/vaultspeed`; memory only when `state_dir` is empty |

The hub's Jira (`ExtensionInputs::jira`, a `JiraHandle`) is shared for ticket details: credentials saved in the UI reach the extension too.

## `[release_hub.vaultspeed]` and `[vaultspeed_release]`

`VaultspeedHubSettings` is `deny_unknown_fields` (the hub reads the table as opaque JSON; only this crate knows the keys).

| Key | Default | Meaning |
|---|---|---|
| `[release_hub.vaultspeed] enabled` | `true` | serve the VaultSpeed releases; `false` serves the dbt releases only |
| `repo_dir` | `"/opt/vaultspeed"` | the extension's own clone of the framework repository |
| `repo_url` | `"git@git.example.com:vdp/vaultspeed-automation-framework.git"` | its origin |
| `gitlab_url` | `""` | the GitLab for sign-in rights and pipelines; empty falls back to `[release_hub].gitlab_url`, then is derived from `repo_url` |
| `gitlab_project`, `push_url` | `""` | empty is derived from `repo_url` (`git@host:group/project.git` gives project `group/project` and push URL `https://host/group/project.git`) |
| `[vaultspeed_release] environments` | `["LDV", "ABT", "CBT", "PRD"]` | environment branches, lowest first |
| `auto_environments` | `["LDV"]` | environments CI feeds itself: every zip branch is merged automatically |
| `direct_merge_environments` | `["LDV", "ABT"]` | environments that may receive single zip branches (the others only release branches) |
| `main` | `"main"` | the neutral skeleton branch |
| `zip_prefix`, `release_prefix` | `"release/"`, `"feature/"` | zip branches (VaultSpeed's agent; never written by the tools) and release branches |
| `ticket_prefix` | `"INTEL"` | Jira project prefix read from the comment headers in zips |
| `staging_dir`, `pml_dir`, `archive_dir`, `logs_dir` | `"vaultspeed/staging/release"`, `"vaultspeed/staging/pre_model_input"`, `"vaultspeed/deployed/archive"`, `"vaultspeed/logs"` | the repository paths the flows and the status read |
| `skeleton_excluded` | `vaultspeed/staging/release/`, `.../pre_model_input/`, `vaultspeed/deployed/`, `vaultspeed/airflow/`, `vaultspeed/ledger/`, `vaultspeed/logs/`, `logs/` | path prefixes a commit on `main` may never touch |

`[vaultspeed_release]` is owned by the framework (its `config.md` is the reference for those keys); a new key of
`[release_hub.vaultspeed]` is a field, `Default` and test in `crates/vdp-vaultspeed-hub/src/settings.rs`, plus this file and
the README table.

## The extension

`VaultspeedExtension` implements `vdp_release_hub::HubExtension` with segment `vaultspeed` (`SEGMENT`). `VsHub` owns its
**own clone** of the framework repository (`repo_dir`), its own jobs and a status cache keyed by the refs. After every job
the clone returns to a detached HEAD at `origin/main` without local branches.

**Jobs.** Writes are jobs that run one at a time (a second one is refused as busy) with a step log. A conflict
pauses the job: `GET /jobs/{id}/conflict?path=` returns the three versions of a conflicting file and
`POST /jobs/{id}/resolution` answers with `{ action: continue | skip_step | abort, choices: { <path>: change | branch | delete } }`
(types of `vdp-release`); the wait ends after `[release_hub].conflict_timeout_secs`. A request's `run` object can set
`dry_run`, `on_conflict` (`pause` default, or `theirs`) and `strategy` (`theirs_hunks` default, or `strict`). Result
types in the job's `result`: `vs_release`, `vs_merge` (with the optional offline `plan`), `vs_commit`, `vs_reset`,
`vs_cleanup` (a `steps` list: per branch `deleted`, `planned`, `moved`, `gone` or `failed`).
What is checked **before** a job starts is an HTTP error: an invalid release name or a branch the guard refuses (400), no
clone yet or another job running (409), a missing right (403). Once the job exists (202) the flow's own failures (a branch
that moved since the preview, a refused source, an aborted conflict, a git error) end it as failed with the message in the
job, not as an HTTP status. `hub_error` (`VsError::Stale` to 409, `Refused` and `Invalid` to 400, `Git` as the core maps a
`GitError`: a refused argument 400, a file that is not UTF-8 text 409; the rest to 500) serves only the reads (`status`,
`changes/file`) and the release-name check of `POST /releases`. A comparison (`changes`, `changes/file`) or a `tree` or
`history` read at a revision the clone does not have is a 404 `revision <rev> in the clone: sync with origin, then try
again` (`vdp_release_hub::missing_revision`, asked after the read failed): since the framework's `changes::{file_change,
entry_change}` and `ZipCache::get` refuse an unknown revision instead of comparing a zip as empty, that is what a client sees
for a commit made after the last sync. A zip missing at a revision the clone has still compares as empty.

**Rights.** Reading needs a sign-in (when `[release_hub].auth = "gitlab"`). Each write needs the GitLab right on the branch
it changes, and pushes to the framework project as the signed-in person: `push` for releases, merges and commits,
`force` for resets and for `recreate`. A release branch uses the rights of the `feature/*` rule. Clone, re-clone, repair
and resolving a conflict need a push right on `main` or on any environment branch. The rights the UI shows are sampled
for `main`, each environment, `feature/*` and `release/*` and come from GitLab; a GitLab error refuses everything and says
why. The guard also refuses, before any job, a branch that is not `main`, an environment or a release branch. Per route
(`extension.rs`: which arms call `actor_for` or `maintainer`):

| Route | Right needed |
|---|---|
| every `GET` (status, pipeline, file, tree, history, changes, jobs, conflict) | sign-in only |
| `POST /repo/clone`, `/repo/reclone`, `/repo/repair`, `POST /jobs/{id}/resolution` | a push right on `main` or on any environment branch (`maintainer()`) |
| `POST /repo/sync` | none beyond the sign-in: the arm calls no `maintainer()` |
| `POST /releases` | push on the `feature/*` rule; force when `recreate` is set |
| `POST /merges` | push on the target environment |
| `POST /commits` | push on the branch being changed |
| `POST /resets` | force push on the branch being reset |
| `POST /cleanups` | force push on every rule that covers a chosen branch: `release/*` for zip branches, `feature/*` for release branches |

## Routes

`crates/vdp-vaultspeed-hub/src/extension.rs`, under `/api/v1/vaultspeed/`; bodies in `api.rs`:

| Route | Does |
|---|---|
| `GET /status[?jira=refresh]` | zips, environments, releases (`refresh` drops cached Jira answers); 409 until the repository is cloned. The hub's own status document carries the extension's summary under `vaultspeed` |
| `POST /repo/clone`, `/repo/reclone` | job: clone, or delete the clone and clone again (body `CloneRequest`; push right needed) |
| `POST /repo/sync` | job: fetch origin and forget cached tickets (no push right needed) |
| `POST /repo/repair` | job: repair the clone (push right needed) |
| `GET /pipeline?sha=` | the GitLab pipeline for a commit (follows CI after a merge); `null` without GitLab |
| `GET /file?branch=&path=` | a file as origin has it (branches shown: `main`, environments, `feature/*`, `release/*`); 404 a branch origin does not have; 409 a file that is not UTF-8 text (a zip: use the comparisons) |
| `GET /tree?branch=&dir=` | the files under a directory; 404 a branch origin (as last fetched) does not have |
| `GET /history?branch=&limit=` | recent history of a branch (default 30, 1 to 200, first parents), for the reset picker; 404 as `tree` |
| `GET /changes?from=&to=`, `GET /changes/file?from=&to=&path=[&entry=]` | changed files, one file's diff, one zip entry's diff; `from` and `to` are commit ids or `origin/<branch>`; 404 a revision the clone does not have (sync first) |
| `POST /releases` | job: build or extend `feature/<DROP>` (`VsReleaseCreate`: `request`, `expect`, `expect_sources`, `run`) |
| `POST /merges` | job: merge into an environment (`VsMergeCreate`: `request`, `expect`, `expect_sources`, `plan`, `run`) |
| `POST /commits` | job: direct fix (`VsCommitCreate`: `request`, `expect`, `dry_run`) |
| `POST /resets` | job: reset a branch (`VsResetCreate`: `request`, `expect`, `dry_run`) |
| `GET /cleanup` | spring cleaning: every zip and release branch on origin (as last fetched) with its facts (`merged_into`, `archived_in`, `behind`, `contained`) and the `reasons` it may go; 409 until the repository is cloned |
| `POST /cleanups` | job: delete zip and release branches on origin (`VsCleanupCreate`: `request` with `branches: [{ branch, expect }]` and `accept_losses`, `dry_run`) |
| `GET /jobs`, `GET /jobs/{id}[?after=]` | the jobs, one job with its steps after a number |
| `GET /jobs/{id}/conflict?path=`, `POST /jobs/{id}/resolution` | the conflict decision |

Status codes (`HubError::status` in `vdp-release-hub`): 200 reads, 202 for a started job, 400 refused or invalid before a
job starts (or a bad request body, or a clone URL that is empty or starts with `-`), 401 not signed in, 403 right missing,
404 unknown route or job, a branch or revision the clone does not have, 409 no clone yet, a busy hub, a job not waiting or a
file that is not text, 500 internal. A flow's failure inside a job is not a status code (see Jobs). Request bodies reject
unknown fields. Tests that pin the contract: `crates/vdp-vaultspeed-hub/tests/hub.rs` (and `tests/clone_lifecycle.rs` for
the clone on a local bare repository).

**Adding a route.** An arm in `extension.rs::handle`; request and response types in `api.rs` (requests with
`deny_unknown_fields`); logic on `VsHub` (`hub/mod.rs` reads, `hub/jobs.rs` writes as jobs); writes call `actor_for` with
`Need::Push` or `Need::Force`; reads and pre-job checks map errors through `hub_error`, while a flow's own failures end a job as
failed (no HTTP status); add the types to `ts.rs::declarations()`; pin status codes in `tests/hub.rs`; update the route table
here and in the README ("The VaultSpeed extension"). A change to a flow or a rule belongs in `vdp-vaultspeed-release` in
the framework repository and reaches this workspace by a submodule bump.

## Spring cleaning

The one place the hub deletes branches (the page: `frontend/src/routes/vaultspeed/cleanup/`). `GET /cleanup` is
`vdp_vaultspeed_release::cleanup::report` over the cached status; the reasons, per branch:

| Reason | Zip branch (`release/*`) | Release branch (`feature/*`) |
|---|---|---|
| `merged_everywhere` | its head is in every environment | its head is in every environment that is not in `auto_environments` |
| `archived_everywhere` | its zips are in every environment's `archive_dir` | never |
| `never_promoted` | not merged into, and its zips neither staged nor archived in, any environment above the lowest | merged into no environment |
| `outdated` | its zip number is `[vaultspeed_release].outdated_after` (200) or more below the newest generation's | never |

The newest generation is the highest zip number among the zips whose tickets carry the greatest regular fix version
(`<year>_DROP<n>`): a higher number without a ticket (a zip made by hand) or for an older fix version does not count, and
gets no `behind`. Without Jira there are no fix versions, so `newest` is `null` and nothing is `outdated`.

`POST /cleanups` runs `flows::delete_branches` as a job (`dry_run` previews). Before the job: an empty list or a branch
that is not a zip or release branch is a 400 (`VsRules::check_deletable`; the git layer checks again with
`WriteGuard::check_delete`). In the job, per branch: deleted only if origin still has it at `expect` (the head the overview
showed; otherwise `moved` or `gone`, and the others still go); a branch the remote refuses (GitLab does not let git delete
a protected branch) is `failed` and kept. Branches whose head is in neither `main` nor an environment (`contained: false`)
lose their commits: without `accept_losses` the job fails before anything is deleted. The job log names the commit each
deleted branch was at (`git push origin <commit>:refs/heads/<branch>` puts it back while the commit exists).

## TypeScript bindings

Behind the `ts` feature of `vdp-vaultspeed-hub` (chained through `vdp-release-hub/ts` and `vdp-vaultspeed-release/ts`);
`ts.rs` lists every type. The hub's own generator (`vdp_release_hub::typescript_with`) appends them to its types so the
frontend has one `types.ts`:

```
VDP_TS_OUT=<file> cargo test -p vdp-vaultspeed-hub --features ts export_bindings
```

The test asserts `VsSummary` and the hub's `Analysis` are present, and that no `bigint` appears. A new request or
response type needs its `#[cfg_attr(feature = "ts", derive(ts_rs::TS))]` and a line in `declarations()`; a type of
`vdp-vaultspeed-release` gets its derive in the framework repository.
