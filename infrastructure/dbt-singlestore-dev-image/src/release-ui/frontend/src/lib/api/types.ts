// Generated from the Rust API types (vdp-release-hub, feature `ts`). Do not edit:
// VDP_TS_OUT=<this file> cargo test -p vdp-release-hub --features ts export_bindings

export type AnalysisKind = "release" | "patch";

export type AnalysisRequest = { kind: AnalysisKind, 
/**
 * Where the changes come from (`origin/dev`).
 */
source: string, 
/**
 * What they are compared with: `origin/main` for a release, the release branch for a patch.
 */
compare: string, 
/**
 * The target DROP, e.g. `2026_DROP25`.
 */
fix_version: string, };

export type CommitInfo = { hash: string, short: string, author: string, 
/**
 * Committer time, seconds since the epoch.
 */
timestamp: number, subject: string, 
/**
 * Position on the source mainline since the merge-base (0 = oldest); `None` for commits elsewhere.
 */
position: number | null, };

export type JiraInfo = { summary: string, status: string, fix_versions: Array<string>, assignee: string | null, reporter: string | null, components: Array<string>, sprint: string | null, url: string, };

export type TicketKind = "jira" | "hotfix" | "bugfix" | "branch";

export type Classification = { "kind": "keep", "reason": string } | { "kind": "revert", "reason": string } | { "kind": "no_fix_version" };

export type TicketEntry = { id: string, kind: TicketKind, 
/**
 * Its merges on the source mainline since the merge-base, oldest first.
 */
merges: Array<CommitInfo>, 
/**
 * The revert that has it reverted on the compare branch now (its latest change there is a revert).
 */
reverted_on_compare: CommitInfo | null, 
/**
 * Re-enabled on the compare branch (a revert of its revert is its latest change there).
 */
reenabled_on_compare: CommitInfo | null, 
/**
 * On the compare branch too (merged, picked or re-enabled, and not reverted there).
 */
already_on_compare: boolean, 
/**
 * Other ticket ids its merges name, or the commits they bring (e.g. INTEL-27178 inside INTEL-27128).
 */
also_mentions: Array<string>, jira: JiraInfo | null, jira_error: string | null, classification: Classification, 
/**
 * Targets an emergency drop.
 */
emergency: boolean, 
/**
 * Whether it can be selected: a release reverts merges (so it needs some); a patch adds what the
 * release branch lacks.
 */
selectable: boolean, 
/**
 * In the default selection (reverted for a release, included for a patch).
 */
selected_by_default: boolean, };

export type CompareRevert = { commit: CommitInfo, tickets: Array<string>, };

export type Analysis = { request: AnalysisRequest, merge_base: string, source_head: string, compare_head: string, 
/**
 * In mainline order of their first merge; tickets only reverted on the compare branch come last.
 */
tickets: Array<TicketEntry>, 
/**
 * Direct commits on the source mainline without a ticket.
 */
uncoupled: Array<CommitInfo>, 
/**
 * Reverts on the compare branch that leave a ticket reverted there (the latest per ticket).
 */
compare_reverts: Array<CompareRevert>, 
/**
 * Reverts found on the source branch (it must have none).
 */
dev_violations: Array<DevViolation>, 
/**
 * Fixes the compare branch has that the source lacks: a new promotion would drop them from main (release),
 * or they live only on the release branch (patch). The developers bring them to the source themselves.
 */
release_only: Array<ReleaseOnly>, 
/**
 * Tickets without a DROP fix version stay in (`--keep-empty-fixversions`); otherwise they are reverted,
 * including an earlier release's revert of one, which is carried over.
 */
keep_empty: boolean, };

export type Step = { "action": "revert", ticket: string, commit: string, subject: string, } | { "action": "cherry_pick", tickets: Array<string>, commit: string, subject: string, } | { "action": "re_enable", ticket: string, commit: string, subject: string, } | { "action": "pick", ticket: string, commit: string, subject: string, };

export type StepOutcome = "applied" | "resolved" | "empty" | "skipped" | "planned";

export type Outcome = { branch: string, dry_run: boolean, 
/**
 * The branch on origin before this run (pass it back to execute exactly what was previewed).
 */
origin: OriginState | null, 
/**
 * Commits only the old branch has, which recreating it drops (fixes made there directly).
 */
losses: Array<ReleaseOnly>, 
/**
 * The changelog committed last (in a dry run: as it would be).
 */
changelog: ChangelogFile | null, steps: Array<[Step, StepOutcome]>, validated: boolean, pushed: boolean, };

export type PromotionKind = "new" | "patch";

export type Detection = { kind: PromotionKind, main_head: CommitInfo, 
/**
 * Why it is this kind.
 */
reason: string, 
/**
 * The branch is entirely on main already.
 */
nothing_to_promote: boolean, 
/**
 * A newer release main already has: promoting this one rolls main back to an older release.
 */
rollback_from: string | null, };

export type Promoted = { branch: string, kind: PromotionKind | null, dry_run: boolean, reason: string, nothing_to_promote: boolean, rollback_from: string | null, 
/**
 * main before (pass it back to execute exactly what was previewed).
 */
main_before: string, 
/**
 * The release head promoted (pass it back as [`PromoteOptions::expect_release`]).
 */
release_head: string, 
/**
 * For a new release: what main is reset to (the merge-base of main and the release).
 */
merge_base: string | null, 
/**
 * For a new release: commits main has that neither the release nor the source has; the reset drops them.
 */
losses: Array<ReleaseOnly>, main_head: string | null, pushed: boolean, };

export type ReleaseBranch = { name: string, 
/**
 * The suffix when it is a DROP fix version.
 */
fix_version: string | null, head: string, timestamp: number, subject: string, 
/**
 * Its head is contained in main.
 */
promoted: boolean, 
/**
 * Whether the release tools may change it (only the newest two).
 */
role: BranchRole, };

export type BranchRole = "newest" | "previous" | "read_only";

export type OriginState = { branch: string, 
/**
 * `None`: origin does not have the branch.
 */
head: string | null, };

export type ReleaseOnly = { commit: CommitInfo, tickets: Array<string>, };

export type ViolationVia = { "via": "direct" } | { "via": "revert_merge", merge: string, } | { "via": "back_merge", merge: string, from: string, };

export type DevViolation = { commit: CommitInfo, tickets: Array<string>, 
/**
 * A re-apply (revert of a revert) rather than a revert.
 */
reapply: boolean, via: ViolationVia, };

export type ChangelogFile = { path: string, content: string, };

export type ConflictFile = { path: string, 
/**
 * `content`, `change_deletes`, `branch_deleted`, `both_added` or `other`.
 */
kind: string, 
/**
 * Tickets whose merges on the source changed this file since the merge-base.
 */
touched_by: Array<string>, };

export type SuggestedAction = "also_revert" | "keep_instead" | "also_add";

export type Suggestion = { ticket: string, action: SuggestedAction, reason: string, };

export type ConflictReport = { 
/**
 * What stopped: a step's description, or the promotion merge.
 */
title: string, 
/**
 * The release or patch step (none for a promotion merge).
 */
step: Step | null, 
/**
 * `revert`, `cherry-pick` or `merge`.
 */
operation: string, files: Array<ConflictFile>, suggestions: Array<Suggestion>, };

export type FileChoice = "change" | "branch" | "delete";

export type ResolutionAction = "continue" | "skip_step" | "abort";

export type Resolution = { choices: { [key in string]: FileChoice }, action: ResolutionAction, };

export type OnConflictChoice = "pause" | "theirs";

export type StrategyChoice = "theirs_hunks" | "strict";

export type ChangedFile = { path: string, 
/**
 * The path before a rename or copy.
 */
old_path: string | null, 
/**
 * `added`, `modified`, `deleted`, `renamed`, `copied` or `type_changed`.
 */
status: string, 
/**
 * Lines added and removed; `None` for a binary file (a zip, an image).
 */
additions: number | null, deletions: number | null, binary: boolean, 
/**
 * Distinct authors of the commits that touched it, most commits first (with history only).
 */
authors: Array<string>, 
/**
 * Those commits, newest first (at most [`COMMITS_PER_FILE`]).
 */
commits: Array<CommitInfo>, };

export type FileChanges = { from: string, to: string, files: Array<ChangedFile>, additions: number, deletions: number, 
/**
 * Whether `authors`/`commits` were filled in.
 */
with_history: boolean, 
/**
 * Paths the merge would leave conflicting (a patch promotion).
 */
conflicts: Array<string>, };

export type ArchiveEntry = { name: string, 
/**
 * `added`, `deleted`, `modified` or `unchanged`.
 */
status: string, old_size: number | null, new_size: number | null, };

export type FileDiff = { path: string, 
/**
 * A unified diff (empty for a binary file).
 */
diff: string, 
/**
 * The diff was cut at the size limit.
 */
truncated: boolean, binary: boolean, 
/**
 * For an archive: its entries compared (empty otherwise).
 */
entries: Array<ArchiveEntry>, };

export type AnnouncementRow = { 
/**
 * `INTEL-1234` or `hotfix/<slug>`.
 */
id: string, 
/**
 * The Jira page; empty for hotfix/bugfix branches.
 */
url: string, 
/**
 * The Jira summary, else the subject of its latest merge.
 */
summary: string, 
/**
 * The fix versions, comma-separated.
 */
fix_version: string, status: string, 
/**
 * Author of its latest merge.
 */
committed_by: string, reporter: string, };

export type Technology = "dbt";

export type AnnouncementSection = { technology: Technology, 
/**
 * The section's heading (the technology's name).
 */
title: string, 
/**
 * The release branch in this technology's repository.
 */
branch: string, included: Array<AnnouncementRow>, excluded: Array<AnnouncementRow>, };

export type Announcement = { subject: string, html: string, text: string, 
/**
 * The release announced (the DROP, `2026_DROP25`).
 */
release: string, 
/**
 * One section per technology, in the order of the mail.
 */
sections: Array<AnnouncementSection>, };

export type Delivery = { "mode": "sent", recipients: Array<string>, } | { "mode": "preview_only", reason: string, };

export type RepoStatus = { dir: string, cloned: boolean, origin_url: string | null, head: string | null, dirty: boolean, 
/**
 * When origin was last fetched (ms since the epoch).
 */
last_fetch: number | null, 
/**
 * What blocks or endangers the next job (empty: healthy). Not checked while a job runs.
 */
health: Array<HealthProblem>, };

export type HealthProblem = { 
/**
 * `in_progress`, `index_lock`, `dirty`, `local_branches` or `broken`.
 */
code: string, detail: string, };

export type BranchRight = { 
/**
 * `CBT`, `main`, `feature/*`.
 */
branch: string, push: boolean, force: boolean, 
/**
 * Why not (push, or force push), when not.
 */
reason: string | null, };

export type Pipeline = { id: number, status: string, branch: string, web_url: string, };

export type SessionUser = { username: string, name: string, email: string, 
/**
 * May force-push main and the release branches: may release, patch and promote.
 */
can_release: boolean, 
/**
 * Why not, when not.
 */
reasons: Array<string>, } & ({ [key in string]: Array<{ 
/**
 * `CBT`, `main`, `feature/*`.
 */
branch: string, push: boolean, force: boolean, 
/**
 * Why not (push, or force push), when not.
 */
reason: string | null, }> });

export type SignIn = { 
/**
 * A personal GitLab access token (scopes: read_api, write_repository).
 */
token: string, };

export type ConflictVersionsView = { path: string, 
/**
 * The common ancestor.
 */
base: string | null, 
/**
 * The release branch as it is.
 */
branch: string | null, 
/**
 * What the step would make of it (the revert's or the pick's version).
 */
change: string | null, binary: boolean, truncated: boolean, };

export type GitIdentity = { name: string, email: string, };

export type Readiness = { ready: boolean, detail: string | null, 
/**
 * Where the credentials in use come from. The UI can always save its own: they go before the server's.
 */
credentials: CredentialSource, 
/**
 * The account, when it is the user's email: of credentials saved from the UI (the git identity's email when
 * they were saved), or of a token or password in the server's secrets that came without an account.
 */
account: string | null, 
/**
 * What the integration's server said when the credentials were last tried on it. `refused` makes `ready`
 * false, with the reason in `detail`.
 */
check: CredentialCheck, };

export type CredentialSource = "server" | "saved" | "missing";

export type CredentialCheck = "accepted" | "refused" | "unreachable" | "unchecked";

export type JiraCredentials = { 
/**
 * The account's API token (Atlassian: Account settings, Security, API tokens).
 */
token: string, };

export type SmtpCredentials = { password: string, };

export type Defaults = { repo_url: string, source: string, main: string, branch_prefix: string, ticket_prefix: string, recipients: Array<string>, 
/**
 * The Airflow DAG a new release may get DROP-specific steps in (`[release_hub].release_dag`); `null`: the hub
 * offers no such step.
 */
release_dag: string | null, };

export type Status = { version: string, 
/**
 * `gitlab`: sign in with a GitLab token; `none`: no sign-in (local use).
 */
auth: string, 
/**
 * Who the request acts as (with `auth: gitlab`): the person who signed in, else the owner of the GitLab token
 * in the server's secrets.
 */
user: SessionUser | null, 
/**
 * `user` is the owner of the server's GitLab token (the hub signed in by itself); nobody signed in here.
 */
server_user: boolean, 
/**
 * Why the hub's own sign-in with the server's GitLab token last failed (`null`: there is no such token, or
 * it works): GitLab refused it, or cannot be reached.
 */
server_sign_in: string | null, repo: RepoStatus, 
/**
 * Who commits without sign-in: the clone's own identity, else the one the hub took over at start.
 */
identity: GitIdentity | null, 
/**
 * `identity` is the git identity of the user who started the hub (their git config), as the clone has none of
 * its own; `PUT /identity` sets one for the clone.
 */
identity_inherited: boolean, jira: Readiness, smtp: Readiness, active_job: Job | null, defaults: Defaults, } & ({ [key in string]: unknown });

export type CloneRequest = { 
/**
 * Default: `[release_hub].repo_url`.
 */
url?: string, };

export type AnalysisCreate = { kind: AnalysisKind, 
/**
 * The target DROP. For a patch it defaults to the release branch's suffix.
 */
fix_version?: string, 
/**
 * Default: `[release].from`.
 */
source?: string, 
/**
 * A release: default `[release].to`. A patch: the release branch (required).
 */
compare?: string, 
/**
 * Keep tickets without a DROP fix version by default (the CLI's `--keep-empty-fixversions`).
 */
keep_empty?: boolean, };

export type AnalysisView = { id: string, created: number, 
/**
 * The release branch it is for: proposed for a release, the patched branch for a patch.
 */
branch: string, analysis: Analysis, 
/**
 * Reverted (release) or added (patch).
 */
selection: Array<string>, 
/**
 * The source or compare branch moved since: execute is refused.
 */
stale: boolean, 
/**
 * Bumped by every selection change: send it back so two people do not overwrite each other's board.
 */
version: number, };

export type AnalysisSummary = { id: string, created: number, kind: AnalysisKind, fix_version: string, branch: string, tickets: number, selected: number, };

export type SelectionUpdate = { selection: Array<string>, 
/**
 * The `version` the board was loaded at; a newer one on the server is a 409.
 */
version?: number, };

export type ReleaseCreate = { analysis_id: string, 
/**
 * Default: the analysis' branch.
 */
branch?: string, dry_run?: boolean, 
/**
 * Recreate the branch and push with a lease on what origin has. A preview of a branch origin already has is
 * refused without it, as the run is: send it with the preview of a recreate too.
 */
force?: boolean, 
/**
 * The `origin` of the preview's outcome: executing refuses if origin moved since.
 */
expect?: OriginState, 
/**
 * The preview's `losses` (commits only the old branch has) were shown and accepted.
 */
accept_losses?: boolean, 
/**
 * Pause on a conflict (default) or resolve it for the reverted side automatically.
 */
on_conflict?: OnConflictChoice, strategy?: StrategyChoice, };

export type PatchCreate = { analysis_id: string, dry_run?: boolean, on_conflict?: OnConflictChoice, strategy?: StrategyChoice, };

export type PromotionChoice = "auto" | "new" | "patch";

export type PromotionCreate = { branch: string, kind?: PromotionChoice, dry_run?: boolean, 
/**
 * The preview's `main_before`: executing refuses if main moved since.
 */
expect_main?: string, 
/**
 * The preview's `release_head`: executing refuses if the release branch on origin moved since.
 */
expect_release?: string, 
/**
 * Promoting an older release than main has (a rollback) was shown and accepted.
 */
accept_rollback?: boolean, 
/**
 * The commits a new promotion drops from main were shown and accepted.
 */
accept_losses?: boolean, };

export type ReleaseDag = { branch: string, 
/**
 * The file, relative to the repository.
 */
path: string, 
/**
 * The branch head the content was read at: send it back as `expect`.
 */
head: string, 
/**
 * `None`: the branch has no such file (saving creates it).
 */
content: string | null, 
/**
 * Whether it may be changed here: only on a new release, not once main has it (a patch).
 */
editable: boolean, 
/**
 * Why not, when not.
 */
reason: string | null, };

export type ReleaseDagUpdate = { 
/**
 * The whole file.
 */
content: string, 
/**
 * The `head` the editor loaded the file at: refused if the branch moved since.
 */
expect: string, 
/**
 * The commit message. Default: `Release DAG steps <DROP>`.
 */
message?: string, };

export type DagEdit = { branch: string, path: string, 
/**
 * The branch head before the edit.
 */
origin_head: string, 
/**
 * The new commit; `None`: the file was already like that, nothing was committed.
 */
commit: string | null, pushed: boolean, };

export type AnnouncementSend = { analysis_id: string, branch?: string, recipients: Array<string>, };

export type AnnouncementSent = { delivery: Delivery, announcement: Announcement, };

export type ApiError = { code: string, error: string, };

export type JobKind = "clone" | "sync" | "analysis" | "release" | "patch" | "promotion" | "repair" | "dag" | string;

export type JobStatus = "running" | "waiting" | "interrupted" | "done" | "failed";

export type Level = "info" | "warn" | "error";

export type JobStep = { 
/**
 * 1, 2, ...: poll with `?after=<seq>` for the lines after it.
 */
seq: number, ts: number, level: Level, message: string, };

export type JobResult = { "type": "repo", repo: RepoStatus, } | { "type": "analysis", analysis_id: string, } | { "type": "release", outcome: Outcome, } | { "type": "patch", outcome: Outcome, } | { "type": "promotion", promoted: Promoted, } | { "type": "dag", edit: DagEdit, } | { type: string } & { [key: string]: unknown };

export type Job = { id: string, kind: JobKind, title: string, status: JobStatus, started: number, finished: number | null, 
/**
 * The steps after the requested cursor (all of them without one).
 */
steps: Array<JobStep>, 
/**
 * The highest `seq` so far: the next cursor.
 */
last_seq: number, result: JobResult | null, error: string | null, 
/**
 * The conflict waiting for a decision.
 */
pending: ConflictReport | null, };

export type ZipInfo = { 
/**
 * `1182_FMC`
 */
name: string, number: number, 
/**
 * `FMC`, `DDL`, `GENERATE_ETL`, `COMP`
 */
kind: string, 
/**
 * Jira tickets named in VaultSpeed's comment headers (`Comment: INTEL-21250 ...`).
 */
tickets: Array<string>, 
/**
 * VaultSpeed's own release (`Release_181a(181)`).
 */
vs_release: string | null, files: number, };

export type CommitRef = { hash: string, short: string, subject: string, author: string, timestamp: number, };

export type EnvironmentState = { name: string, head: CommitRef, 
/**
 * CI merges every zip branch into it itself.
 */
automatic: boolean, 
/**
 * May receive single zip branches (others only release branches).
 */
direct_zips: boolean, 
/**
 * Zips merged but not (yet) deployed: waiting for CI, or kept staged after a failure.
 */
staged: Array<string>, 
/**
 * PML scripts waiting for the next deploy.
 */
pml: Array<string>, };

export type ZipEnvironment = { 
/**
 * The environment's own commit that archived the zip (zips `main` carries do not count).
 */
deployed: CommitRef | null, staged: boolean, 
/**
 * `deploy_errors_*.csv` files the deploy left.
 */
errors: Array<string>, };

export type TicketSummary = { key: string, summary: string, status: string, fix_versions: Array<string>, 
/**
 * Why Jira could not tell (the other fields are then empty).
 */
error: string | null, };

export type ZipRow = { name: string, number: number, kind: string, 
/**
 * `release/<name>` when VaultSpeed's branch still exists.
 */
branch: string | null, branch_head: CommitRef | null, tickets: Array<TicketSummary>, vs_release: string | null, 
/**
 * Per environment name.
 */
environments: { [key in string]: ZipEnvironment }, 
/**
 * Release branches that contain it.
 */
releases: Array<string>, };

export type ReleaseState = { branch: string, head: CommitRef, zips: Array<string>, pml: Array<string>, 
/**
 * Environments whose branch contains its head.
 */
merged_into: Array<string>, };

export type VsStatus = { main: CommitRef, environments: Array<EnvironmentState>, releases: Array<ReleaseState>, 
/**
 * Newest first.
 */
zips: Array<ZipRow>, };

export type MergeStepOutcome = "merged" | "resolved" | "already" | "skipped" | "planned";

export type MergeStep = { source: string, outcome: MergeStepOutcome, message: string, files: Array<string>, };

export type PmlChange = { name: string, content?: string, };

export type BuildRequest = { 
/**
 * `2026_DROP25.1`
 */
drop: string, 
/**
 * Zip branches to merge in (`release/1182_FMC`), oldest first is best.
 */
zips: Array<string>, pml: Array<PmlChange>, 
/**
 * Start again from `main` although the branch exists (a force push; what it drops is listed).
 */
recreate: boolean, accept_losses: boolean, };

export type BuildOutcome = { branch: string, 
/**
 * Where origin had the branch when this ran (`None`: it did not exist): the next run's lease.
 */
origin_head: string | null, 
/**
 * Where origin had each source zip branch (`branch -> head`) when this ran.
 */
source_heads: { [key in string]: string }, base: string, steps: Array<MergeStep>, pml_commit: string | null, 
/**
 * Zips and PML scripts on the branch afterwards.
 */
zips: Array<string>, pml: Array<string>, 
/**
 * Commits only the old branch had (recreate).
 */
losses: Array<CommitRef>, head: string, pushed: boolean, };

export type MergeRequest = { environment: string, 
/**
 * In order; the last merge's message is what CI sees.
 */
sources: Array<string>, };

export type LowerWarning = { zip: string, lower: string, detail: string, };

export type MergeOutcome = { environment: string, 
/**
 * Where origin had the environment when this ran: the next run's lease.
 */
origin_head: string, 
/**
 * Where origin had each source branch (`branch -> head`) when this ran.
 */
source_heads: { [key in string]: string }, steps: Array<MergeStep>, 
/**
 * Zips and PML scripts the merges stage (what CI will deploy).
 */
incoming_zips: Array<string>, incoming_pml: Array<string>, 
/**
 * Not blocking: zips not yet deployed on the environment below.
 */
warnings: Array<LowerWarning>, 
/**
 * Whether the last commit's message makes CI deploy.
 */
triggers_deploy: boolean, head: string, pushed: boolean, };

export type FileEdit = { path: string, content?: string, };

export type CommitRequest = { branch: string, edits: Array<FileEdit>, message: string, };

export type CommitOutcome = { branch: string, origin_head: string, commit: string | null, files: Array<string>, pushed: boolean, };

export type ResetRequest = { branch: string, 
/**
 * The commit the branch goes back to (an ancestor of its head).
 */
target: string, accept_losses: boolean, };

export type ResetOutcome = { branch: string, origin_head: string, target: CommitRef, 
/**
 * The commits the reset drops, oldest first.
 */
losses: Array<CommitRef>, 
/**
 * Whether resetting an environment branch to this commit leaves a merge commit at HEAD that
 * would re-trigger a CI deploy on push.
 */
triggers_deploy: boolean, pushed: boolean, };

export type BranchDelete = { branch: string, 
/**
 * The full commit id origin had the branch at when it was chosen.
 */
expect: string, };

export type CleanupRequest = { branches: Array<BranchDelete>, 
/**
 * Also delete branches whose head is in neither `main` nor an environment: their commits are lost.
 */
accept_losses: boolean, };

export type DeleteStepOutcome = "deleted" | "planned" | "moved" | "gone" | "failed";

export type DeleteStep = { branch: string, 
/**
 * The commit the branch was at (to put it back: `git push origin <head>:refs/heads/<branch>`); empty when
 * origin no longer had it.
 */
head: string, outcome: DeleteStepOutcome, detail: string, 
/**
 * Its head is in `main` or an environment: no commit is lost.
 */
contained: boolean, };

export type CleanupOutcome = { steps: Array<DeleteStep>, };

export type CleanupReason = "merged_everywhere" | "archived_everywhere" | "never_promoted" | "outdated";

export type BranchKind = "zip" | "release";

export type CleanupBranch = { name: string, kind: BranchKind, head: CommitRef, 
/**
 * The zips it stages.
 */
zips: Array<string>, 
/**
 * The fix versions of the tickets of its zips (a zip branch).
 */
fix_versions: Array<string>, 
/**
 * Environments whose branch contains its head.
 */
merged_into: Array<string>, 
/**
 * Environments whose archive has every zip of a zip branch.
 */
archived_in: Array<string>, 
/**
 * How many generations its zip is behind the newest one. `None`: not known (no newest zip, or the branch stages
 * no zip), or its number is above the newest one's (a zip made by hand, or one for an older fix version).
 */
behind: number | null, 
/**
 * Its head is in `main` or in an environment: deleting the branch loses no commit.
 */
contained: boolean, 
/**
 * Why it may go; empty: no reason found.
 */
reasons: Array<CleanupReason>, };

export type NewestZip = { zip: string, number: number, fix_version: string, };

export type CleanupReport = { 
/**
 * `None` when no zip has a ticket with a regular fix version (Jira could not tell): nothing is outdated then.
 */
newest: NewestZip | null, 
/**
 * `[vaultspeed_release].outdated_after`.
 */
outdated_after: number, 
/**
 * The environments on origin, lowest first.
 */
environments: Array<string>, branches: Array<CleanupBranch>, };

export type SourcePreview = { source: string, 
/**
 * Groups that would run.
 */
execute: number, 
/**
 * Groups already in effect, excluded or duplicates.
 */
skip: number, dags: number, 
/**
 * Refusals, halts and errors: the deploy would fail on these.
 */
problems: Array<string>, };

export type PlanPreview = { environment: string, 
/**
 * `jsonl` (the ledger mirror) or `legacy` (imported from `vaultspeed/deployed`).
 */
ledger: string, sources: Array<SourcePreview>, 
/**
 * What `vdp vaultspeed plan` prints.
 */
text: string, };

export type VsSummary = { repo: RepoStatus, repo_url: string, active_job: Job | null, 
/**
 * Environment branches, lowest first.
 */
environments: Array<string>, direct_merge_environments: Array<string>, main: string, zip_prefix: string, release_prefix: string, pml_dir: string, };

export type VsRun = { dry_run?: boolean, on_conflict?: OnConflictChoice, strategy?: StrategyChoice, };

export type VsReleaseCreate = { request: BuildRequest, expect?: string, expect_sources?: { [key in string]: string }, run?: VsRun, };

export type VsMergeCreate = { request: MergeRequest, expect?: string, expect_sources?: { [key in string]: string }, plan?: boolean, run?: VsRun, };

export type VsCommitCreate = { request: CommitRequest, expect?: string, dry_run?: boolean, };

export type VsResetCreate = { request: ResetRequest, expect?: string, dry_run?: boolean, };

export type VsCleanupCreate = { request: CleanupRequest, dry_run?: boolean, };

export type VsFile = { branch: string, path: string, 
/**
 * `None`: the branch has no such file.
 */
content: string | null, head: string, };

export type VsJobResult = { "type": "vs_release", outcome: BuildOutcome, } | { "type": "vs_merge", outcome: MergeOutcome, plan: PlanPreview | null, } | { "type": "vs_commit", outcome: CommitOutcome, } | { "type": "vs_reset", outcome: ResetOutcome, } | { "type": "vs_cleanup", outcome: CleanupOutcome, };
