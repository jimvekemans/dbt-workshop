# HTTP API reference

The server is `http::HubServer` (tiny_http, plain HTTP, a thread per request); the routes are the match in `http::route`
(`crates/vdp-release-hub/src/http.rs`), which is a pure function of `(method, path, query, body, session)` and is what tests call.
Request and response bodies are in `api.rs` unless a type name says otherwise; the Rust and TypeScript names are the same.
Behaviour below was read from the code; the main routes were also tried by hand against a throwaway hub with `auth = "none"` on a local bare repository.

## Request handling

| Topic | Behaviour |
|---|---|
| Prefix | `/api/v1` (`http::API`). Everything else is a static file (GET/HEAD with a `ui_dir`) or a 404 `{"code":"not_found",...}`. A path such as `/api/v1x` is routed as an API path too (its remainder `x` is a 404). |
| `dbt` prefix | `/api/v1/dbt/<route>` is `/api/v1/<route>` (the first segment `dbt` is dropped). |
| Path | Percent-decoded, trailing `/` trimmed, split at `/`. `/api/v1/` (empty remainder) is a 404. |
| Query | `key=value&...`, keys and values percent-decoded, `+` is a space. A missing parameter is the empty string (`from`, `to`, `branch`, `path`) except where noted. |
| Body | JSON; an empty or whitespace body counts as `{}`; request types are `deny_unknown_fields` (400 `request body: unknown field ...`), except `GitIdentity` (`PUT /identity`) and `Resolution` (`POST /jobs/<id>/resolution`), which ignore unknown fields; more than 1 MiB is a 400 `request body too large`. Only read below `/api/v1`. |
| Session | The `vdp_session` cookie (any `Cookie` header, `;`-separated). Set by `POST /session` as `vdp_session=<48 hex>; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200`, cleared by `DELETE /session` (`Max-Age=0`). |
| `OPTIONS` | Any `OPTIONS` below `/api/v1` answers 204 at once, no sign-in needed. |
| CORS | With `--cors-origin`/`cors_origin`: `Access-Control-Allow-Origin: <origin>`, `-Allow-Methods: GET, POST, PUT, DELETE, OPTIONS`, `-Allow-Headers: Content-Type`, `-Allow-Credentials: true`, `Vary: Origin`, on every response including static files. Without it none of these. |
| Cross-site requests | Below `/api/v1`, a request that carries an `Origin` header (a browser sends one for every request from another site and for every write) is refused with 403 `this request comes from another site (<origin>)` unless the origin's host is the `Host` header (or one of `X-Forwarded-Host`, for a proxy that rewrites `Host`), or the origin is `cors_origin` (`*`: any). Checked in `http::handle` before the body is read and before `route`, so also for extensions; `OPTIONS` and requests without `Origin` (curl, scripts) pass. Without it any page in the release manager's browser could post to a hub that needs no session (`auth = "none"`, or the hub's own sign-in). It does not stop DNS rebinding (the attacker's name then is the `Host`). |
| Caching | API replies: `Cache-Control: no-store`. Static: `no-cache`; files under `_app/immutable/` `public, max-age=31536000, immutable`. |
| Static files | Only with `ui_dir`, only GET and HEAD, never outside the root (`..` and `%2e%2e` give 404). `/` is `index.html`; a path with a file that exists is that file; without an extension it tries `<path>.html`, then `index.html` (client-side routes); a missing path with an extension is a 404. |
| Order of checks | (1) a route that is not `GET /status` or any method on `/session` needs `hub.actor(session, Access::Read)`: with `auth = "gitlab"` a valid session (401 `sign in with your GitLab token`), with `auth = "none"` the clone's identity read (500 only if git cannot read its config); (2) a matching extension segment is dispatched; (3) the core `match`, where *rights* routes call `hub.actor(session, Access::Release)` (403 `you may not release: <reasons>`). |

## Routes

*public*: no sign-in. *sign-in*: a session when `auth = "gitlab"` (a person's own, or the hub's own: "Sign-in and rights", rule 7), nothing when `auth = "none"`. *rights*: sign-in and `can_release`
(`auth = "none"`: nothing). A job answer is a `Job` with status 202 and the steps so far (usually none).

| Method, path | Needs | Request | Success | Errors besides 401/403 |
|---|---|---|---|---|
| `GET /status` | public | | 200 `Status` | |
| `POST /session` | public | `SignIn {token}` | 200 `SessionUser` + cookie | 400 sign-in is off / a token is required; 401 GitLab refused the token; 403 no access to the project (needs `read_api`, `write_repository`); 500 GitLab unreachable |
| `GET /session` | public | | 200 `SessionUser` | 401 `not signed in` |
| `DELETE /session` | public | | 204, cookie cleared | |
| `PUT /identity` | sign-in | `GitIdentity {name, email}` | 200 `GitIdentity` (trimmed) | 400 when `auth = "gitlab"`, or name/email blank or invalid; 409 no clone |
| `PUT /credentials/jira` | rights | `JiraCredentials {token}`; the account is the actor's git identity email | 200 `Readiness` (`credentials: saved`, `account`) | 400 the server refuses the credentials (nothing is saved), blank token, unknown fields (a `user` too), no `[jira].base_url`, or a hub without integrations; 409 no git identity; 500 `state_dir` not writable |
| `PUT /credentials/smtp` | rights | `SmtpCredentials {password}`; the account is the actor's git identity email | 200 `Readiness` | 400 the server refuses the credentials (nothing is saved), blank password or unknown fields; 409 no git identity; 500 `state_dir` not writable |
| `DELETE /credentials/<service>` | rights | | 200 `Readiness`, back to the server's secrets (tried again on their server), else to nothing | 404 a service other than `jira`/`smtp` |
| `POST /credentials/<service>/check` | sign-in | | 200 `Readiness` after trying the credentials in place on their server (`check`) | 404 a service other than `jira`/`smtp` |
| `POST /repo/clone` | rights | `CloneRequest {url?}` | 202 `Job` (kind `clone`) | 400 no URL, or one that starts with `-` (git would read it as an option); 409 already cloned (`sync it instead`) or the directory is not empty; 409 busy |
| `POST /repo/sync` | sign-in | | 202 `Job` (`sync`) | 409 no clone; 409 busy |
| `POST /repo/repair` | rights | | 202 `Job` (`repair`) | 409 no clone; 409 busy |
| `POST /repo/reclone` | rights | `CloneRequest` | 202 `Job` (`clone`, title `re-clone <url>`) | 400 no URL, or one that starts with `-` (checked before the job, so nothing is removed); 409 busy; 409 `<dir> is not a git clone, so nothing is removed` when the directory has files but no `.git` (an empty or missing directory is cloned into). URL: the body's, else the clone's `origin`, else `repo_url` |
| `GET /release-branches` | sign-in | | 200 `ReleaseBranch[]` (`vdp-release`; only DROP branches are ranked `newest`/`previous`, an EDROP branch is listed `read_only` after them) | 409 no clone; 500 git (also when whether a branch is on main cannot be read) |
| `GET /release-branches/<branch>/promotion` | sign-in | branch name with its slashes in the path | 200 `Detection` (`kind`, `reason`, `nothing_to_promote`, `rollback_from`, `main_head`) | 409 no clone; 400 not a release branch; 404 `branch ... on origin` |
| `GET /release-branches/<branch>/dag` | sign-in | branch name with its slashes in the path | 200 `ReleaseDag` (`branch`, `path`, `head`, `content` or null when the branch has no such file, `editable`, `reason`) | 404 no `[release_hub].release_dag`, or `branch ... on origin`; 409 no clone, or the file is not UTF-8 text (`<path> on <branch> is not UTF-8 text, so it cannot be edited here: ...`); 400 not a release branch |
| `PUT /release-branches/<branch>/dag` | rights | `ReleaseDagUpdate {content, expect, message?}` | 202 `Job` (`dag`) | as the `GET`; 400 blank content, content over 256 KiB, unknown fields; 409 no git identity, the branch is not at `expect` (`... moved since the DAG was loaded`), main has the release already or the branch is outside the newest two; 409 busy. In the job: the same checks after a fetch, then a failed commit or push |
| `GET /changes` | sign-in | `?from=&to=`: a 40-hex commit id or `origin/<branch>` | 200 `FileChanges` | 409 no clone; 400 not a commit id or `origin/<branch>`; 404 `revision <rev> in the clone: sync with origin, then try again` |
| `GET /changes/promotion` | sign-in | `?branch=` | 200 `FileChanges` (new release: main to branch head; patch: main to the merge result, with `conflicts`) | as `promotion` |
| `GET /changes/file` | sign-in | `?from=&to=&path=` | 200 `FileDiff` (cut at 256 KiB) | 400 path is required / bad ref; 409 no clone; 404 a revision the clone does not have (as `/changes`) |
| `GET /analyses` | sign-in | | 200 `AnalysisSummary[]`, newest first | |
| `POST /analyses` | sign-in | `AnalysisCreate` | 202 `Job` (`analysis`); result `{type: "analysis", analysis_id}` | 409 no clone; 400 see below; 409 busy |
| `GET /analyses/<id>` | sign-in | | 200 `AnalysisView` | 404 |
| `PUT /analyses/<id>/selection` | sign-in | `SelectionUpdate` | 200 `AnalysisView`, `version` bumped | 404; 409 the `version` is not current (`reload it`); 400 unknown or unselectable ticket |
| `GET /analyses/<id>/announcement` | sign-in | `?branch=` (default the analysis' branch) | 200 `Announcement` (the release of the analysis, the analysis as its dbt section) | 404 |
| `POST /releases` | rights | `ReleaseCreate` | 202 `Job` (`release`) | see "Executing" |
| `POST /patches` | rights | `PatchCreate` | 202 `Job` (`patch`) | see "Executing" |
| `POST /promotions` | rights | `PromotionCreate` | 202 `Job` (`promotion`) | 409 no clone / no git identity; 400 not a release branch; 404 not on origin; scope refusal; 409 busy. In the job (preview and run alike): `main ... moved since the preview` / `<branch> on origin moved since the preview` (`expect_main`, `expect_release`), `kind: new` for a release main already has part of (`... promote it as a patch`), a failed fetch |
| `POST /announcements` | sign-in | `AnnouncementSend` | 200 `AnnouncementSent` | 404 analysis; 400 `recipients` missing (`missing field`) or empty, or an invalid address when mail is really sent; 500 SMTP |
| `GET /jobs` | sign-in | | 200 `Job[]`, newest first, without `steps` | |
| `GET /jobs/<id>` | sign-in | `?after=<seq>` (not a number: 0) | 200 `Job` with the steps whose `seq` is greater | 404 |
| `POST /jobs/<id>/resolution` | rights | `Resolution` | 200 `Job` | 404; 409 not waiting / no git identity; 400 a path that is not in the conflict |
| `GET /jobs/<id>/conflict` | sign-in | `?path=` | 200 `ConflictVersionsView` | 400 path missing / not a conflicting file; 409 not waiting; 500 git |
| `/<segment>/...` | sign-in | | the extension's reply | the extension's |

`POST /analyses` 400s: a patch without `compare` (the release branch), a branch that is not `<branch_prefix>*` or is not one of the newest two (scope check),
a missing or invalid `fix_version` (`^\d{4}_E?DROP\d{1,2}$`; a patch defaults it to the branch suffix), a release for an emergency (EDROP) fix version
(`... is an emergency fix version; EDROP tickets go into a patch of an existing release ...`: an EDROP is a patch of a release branch). A failed `git fetch` fails the job (an analysis of stale refs would be
reviewed as if current); a missing Jira connection only logs a warning.

**Executing** (`POST /releases`, `/patches`): checks in this order: clone exists (409), the actor has a complete git identity (409
`set the git identity ... first`), the analysis exists (404), is of the right kind (400), is not stale (409 `stale analysis: <ref> or <ref> moved since analysis <id>; analyse again`),
the branch is a release branch and, for a release, not an EDROP one (400), the scope check allows it (the newest two only; the hub has no override), then a job starts (409 busy). Failures
of the flow itself end the job as `failed` with an `error`. A preview refuses what the run refuses, with the same error: a release branch that exists on origin without `force`
(`<branch> exists on origin: recreate it ... or patch it`), uncommitted changes in the clone, a fetch that fails. So the UI sends `force` with the preview of a recreate already
(`Execute.svelte`: the checkbox is set before the preview, the problem card's "Maak opnieuw aan…" previews again with it, and the run sends the `force` the preview was made with).
Only what the release manager accepts after seeing it (`losses`, `rollback_from`) stays non-fatal in a preview. Hub mapping of the flow options (`hub/releases.rs`): `dry_run` is
`RunMode`, `force` is `ExistingRelease::Recreate`, `accept_losses` is `Losses`; the hub never prompts (`Prompt::Never`), always starts from the analysed source head
(`LocalBranch::Recreate`) and always writes the changelog (`ChangelogCommit::Write`).

## Types

**`Status`** (`GET /status`): `version`; `auth` (`gitlab` | `none`); `user` (`SessionUser` | null: who the request acts as); `server_user` (true when `user` is the owner of the
server's GitLab token and nobody signed in here); `repo` (`RepoStatus`); `identity` (`GitIdentity` | null);
`server_sign_in` (why the hub's own GitLab sign-in last failed, else null);
`jira` and `smtp` (`Readiness {ready, detail, credentials, account, check}`: `credentials` is `server`, `saved` or `missing`; `account` is the user's e-mail for saved credentials and for a
server-side token or password that came without an account; `check` is `accepted`, `refused`, `unreachable` or `unchecked`: what the server said when the credentials were last tried on it.
`refused` makes `ready` false with the reason in `detail`; `unreachable` leaves `ready` and puts `not verified: ...` in `detail`); `active_job` (`Job` without steps | null);
`defaults` (`Defaults {repo_url, source, main, branch_prefix, ticket_prefix, recipients, release_dag}`; `release_dag` null: the hub offers no DAG step);
plus one key per extension, its `summary()`. Public: it reveals the clone's directory and `origin` URL.

**`RepoStatus`**: `dir`, `cloned`, `origin_url`, `head`, `dirty`, `last_fetch` (ms, from `.git/FETCH_HEAD`), `health: HealthProblem[]` (`{code, detail}`;
codes `broken`, `in_progress`, `index_lock`, `dirty`, `local_branches`; empty while a job runs).

**`SessionUser`**: `username`, `name`, `email`, `can_release`, `reasons[]`, and flattened per extension segment a `BranchRight[]`
(`{branch, push, force, reason}`; branch is a name or a pattern such as `feature/*`).

**`AnalysisCreate`**: `kind` (`release` | `patch`); optional `fix_version`, `source` (default `[release].from`), `compare` (release: default `[release].to`; patch:
the release branch, required), `keep_empty` (default false; keep tickets without a DROP fix version).

**`AnalysisView`**: `id`, `created` (ms), `branch` (proposed for a release, the patched branch for a patch), `analysis` (`vdp_release::Analysis`: `request`, `merge_base`, `source_head`,
`compare_head`, `tickets`, `uncoupled`, `compare_reverts`, `dev_violations`, `release_only`, `keep_empty`), `selection[]` (tickets to revert for a release, to add for a patch),
`stale` (source or compare moved), `version`. **`AnalysisSummary`**: `id`, `created`, `kind`, `fix_version`, `branch`, `tickets`, `selected`. **`SelectionUpdate`**: `selection[]`, optional `version` (the
board's version; a different one on the server is a 409).

**`ReleaseCreate`**: `analysis_id`; optional `branch` (default the analysis' branch), `dry_run`, `force` (recreate: push with a lease on what origin has; send it with the preview of a recreate too), `expect` (`OriginState {branch, head}` from the
preview's `outcome.origin`: refuse if origin moved), `accept_losses` (the preview's `losses` were shown and accepted), `on_conflict` (`pause` default | `theirs`), `strategy` (`theirs_hunks` default | `strict`).
**`PatchCreate`**: `analysis_id`; optional `dry_run`, `on_conflict`, `strategy`. **`PromotionCreate`**: `branch`; optional `kind` (`auto` default | `new` | `patch`), `dry_run`, `expect_main` (the preview's
`main_before`), `expect_release` (the preview's `release_head`: refused if the release branch on origin moved since), `accept_rollback`, `accept_losses`. **`AnnouncementSend`**: `analysis_id` and `recipients[]` (both required: a body without `recipients` is a 400 `missing field`), optional `branch`. **`AnnouncementSent`**: `delivery` (`{mode: "sent", recipients}` |
`{mode: "preview_only", reason}`) and `announcement`. **`Announcement`**: `{subject, html, text, release, sections[]}`: one mail per VDP release (`release` is the DROP; the subject is
`🚀 VDP Release Announcement: <DROP>`), with a section per technology. **`AnnouncementSection`**: `{technology, title, branch, included[], excluded[]}`; `technology` is a `Technology`
(`"dbt"` is the only one for now: the others are not designed yet), `branch` the release branch in that technology's repository; a row is
`{id, url, summary, fix_version, status, committed_by, reporter}`. The hub builds the dbt section from the stored analysis and its selection (`Announcement::for_analysis`); a new
technology adds a `Technology` variant, a constructor next to `AnnouncementSection::dbt`, its body in `vdp-notify/src/announcement.rs`, and whatever the request then needs to name its source.
The frontend page is `/announce` (top level, linked from the home page; `/dbt/announce` redirects).

**`Job`**: `id` (`j<n>`), `kind` (`clone`, `sync`, `analysis`, `release`, `patch`, `promotion`, `repair`, `dag`, or an extension's own string), `title`, `status`, `started` and `finished` (ms),
`steps[]` (`{seq, ts, level: info|warn|error, message}`), `last_seq`, `result`, `error`, `pending` (`ConflictReport` while `waiting`). `status`: `running`, `waiting` (a conflict awaits a decision),
`interrupted` (it was running when the hub restarted), `done`, `failed`. `result` is tagged by `type`: `repo` (`repo: RepoStatus`), `analysis` (`analysis_id`), `release` and `patch` (`outcome: Outcome`),
`promotion` (`promoted: Promoted`), `dag` (`edit: DagEdit {branch, path, origin_head, commit, pushed}`; `commit` null and `pushed` false when the file was already like that),
or an extension's document with its own `type`.

**`ReleaseDag`** and **`ReleaseDagUpdate`** (DROP steps in the release DAG, `hub/dag.rs`): the file is read at `origin/<branch>`; `head` is that commit and goes back as `expect`.
`editable` is false, with a `reason`, when `check_scope` refuses the branch (outside the newest two) or `detect` says patch (main has the release): the step is for a new release
only. The job commits the one file on the release branch as the acting person and pushes with `PushMode::Expect(head)`; the default message is `Release DAG steps <DROP>`
(no ticket id: the scans take ticket ids in commit messages for ticket changes). The edit keeps the file's line endings. The UI offers it after a new release is pushed
(`routes/dbt/release/new`, a yes or no question) and on the promote page while a new release is not promoted; never on the patch page.

**`Outcome`** (release, patch): `branch`, `dry_run`, `origin` (`OriginState`; pass it back as `expect`), `losses[]`, `changelog`, `steps[]`, `validated`, `pushed`. **`Promoted`**: `branch`, `kind`, `dry_run`, `reason`,
`nothing_to_promote`, `rollback_from`, `main_before` (pass it back as `expect_main`), `release_head` (the release head promoted or previewed; pass it back as `expect_release`),
`merge_base` (a new release: main is reset to the merge-base of main and the release head, so main gets exactly the release's tree, a rollback included), `losses[]`, `main_head`, `pushed`.

**`ConflictReport`**: `title`, `step`, `operation` (`revert` | `cherry-pick` | `merge`), `files[]` (`{path, kind, touched_by[]}`; kind `content`, `change_deletes`, `branch_deleted`, `both_added`, `other`), `suggestions[]`
(`{ticket, action, reason}`). **`Resolution`**: `choices` (`path` to `change` | `branch` | `delete`), `action` (`continue` | `skip_step` | `abort`). **`ConflictVersionsView`**: `path`, `base`, `branch`, `change`
(the file's contents, null when absent), `binary`, `truncated`.

Other types (`Analysis`, `TicketEntry`, `ReleaseBranch`, `Detection`, `FileChanges`, `FileDiff`, ...) are defined in `vdp-release` and `vdp-notify` (the list is `typescript_with` in `ts.rs`).

## Errors

`{"code": "<code>", "error": "<message>"}`, built by `Reply::error(&HubError)`. `HubError` (`error.rs`):

| Variant | Status | `code` | Message |
|---|---|---|---|
| `BadRequest` | 400 | `bad_request` | as given |
| `Unauthorized` | 401 | `unauthorized` | as given |
| `Forbidden` | 403 | `forbidden` | as given |
| `NotFound` | 404 | `not_found` | `not found: <what>` |
| `Conflict` | 409 | `conflict` | as given |
| `Busy` | 409 | `busy` | `busy: <job id> is still running (<title>)` |
| `Internal` | 500 | `internal` | as given; a 5xx is also logged at error level |

Conversions (`error.rs`): `ReleaseError::Invalid` is a 400; `ReleaseError::Stale` a 409 `stale analysis: ...`; `ReleaseError::Refused` a 409; `ReleaseError::Git` as its `GitError`.
`GitError::Guard` is a 400 `refused: ...` (an argument git is not given: an empty revision, branch or URL, one that starts with `-`, a branch name a write refuses such as `origin/x`
or `refs/x` or one with odd characters, a path through `.git` or a symbolic link; also a write the `WriteGuard` forbids); `GitError::NotText` is a 409 `<path> at <rev> is not UTF-8
text`. Every other `ReleaseError` and `GitError` is a 500 whose message is the cause chain (`vdp_core::display_chain`). An unknown revision is a `GitError::Command` like any failing
git call; where a request names revisions (`/changes`, `/changes/file`, the VaultSpeed comparisons, history and tree), `missing_revision` asks git whether the clone has them after the
call failed (`Vcs::blob_id`, which answers `Ok` for every revision the clone has, commits and trees alike) and turns the failure into a 404 that says to sync.
Inside a job none of this applies: a failure ends the job with the cause chain as its `error`. `NotifyError::NoRecipients` and `Address` are 400, other mail errors 500.

## Sign-in and rights

The rules, from `auth.rs` and `hub/host.rs`:

1. `POST /session {token}` trims the token and calls GitLab with it: `GET /user`, `GET /projects/<url-encoded path>` (access level = the larger of project and group access) and
   `GET /projects/<id>/protected_branches?per_page=100&page=<n>`, page after page until a page has fewer than 100 entries (at most 50 pages: a longer list is a 500).
2. Rights are evaluated for `main` (the local name of `[release].to`) and `release/*` (sample `<branch_prefix>2099_DROP99`). An unprotected branch takes push and force push from Developer (30) up.
   A protected one matches by name, else by `*` pattern; the person may push when a push level (or a named user) allows it, and force-push only when the rule has `allow_force_push`.
3. `can_release` is true when force push is allowed on both and the account has a commit e-mail (`commit_email`, else `email`, else `public_email`); otherwise `reasons` lists why. Not being allowed is
   not an error: the session is still created, so the person can read.
4. Each registered extension adds its own `BranchRight[]` to the user (`HubExtension::rights`), keyed by its segment.
5. The session (the person and the token) is kept in memory, 12 hours from creation, never renewed. Expired sessions are purged when a new session is created.
6. Jobs run as the person: commits carry their name and e-mail, pushes go to `push_url` with their token (git environment header `Authorization: Basic base64("oauth2:<token>")`); GitLab therefore enforces its
   own rules on the push. Clone, fetch and sync use the hub's own git credentials. With `auth = "none"`, commits use the clone's `user.name`/`user.email` and pushes go to `origin`.
7. The hub's own sign-in (`auth::ServerLogin`, `Hub::server_session`): when the secret `[release_hub].token_secret` (default `GITLAB_PAT`) has a value and `auth = "gitlab"`, the hub signs in
   with it by rules 1 to 4, at start and again when the session is 12 hours old (one thread at a time; a failure is tried again after a minute; an unreachable GitLab keeps the session,
   a refused token drops it). A request without a valid session cookie of its own acts as that person (`Hub::session`), so nobody types a token; `GET /status` says `server_user: true`.
   A person can still `POST /session` with their own token; `DELETE /session` returns to the hub's user. Everyone who reaches such a hub acts as the token's owner: it is for a hub of
   one's own on loopback, and the start logs a warning.
9. Credentials are tried when they are set (`Hub::verify`, `Hub::record`; Jira: `integrations::verify_jira`, `GET /rest/api/2/myself`; SMTP: `Mailer::verify`, lettre's connection test, which
   logs in): in `Hub::new` for whatever is in place, after `adopt_user` bound a server-side secret, before `PUT /credentials/<service>` saves (a refusal is a 400 and nothing is saved; an
   unreachable server does not stop the save), after `DELETE`, and on `POST /credentials/<service>/check`. A refused Jira token sets the `JiraHandle` to the reason (extensions see it too); the next
   check that is not a refusal builds the client again (`Hub::jira_client`). Neither the secret nor the server's answer body is logged or returned.
8. One user for Jira and SMTP (`Hub::adopt_user`): a server-side `JIRA_TOKEN` without `JIRA_USER`, or `SMTP_PASSWORD` without `SMTP_USER` (`ServerCredentials::SecretOnly`), is used with
   the user's e-mail as its account. The user is, in the order the hub learns it: without sign-in the clone's or the starting user's identity (at start); the hub's own sign-in; the first
   person with `can_release` who signs in. `PUT /identity` rebinds. Such credentials count as the server's (`credentials: "server"`).
10. The UI can always set credentials (`Hub::ui_integrations`): saved ones go before the server's secrets (`credential_source`, `jira_source`, `smtp_mailer`), also after a restart; `DELETE`
   returns to the server's (built again, with the user's e-mail for a lone secret) and tries those. A binding of a lone server-side secret that happens while saved credentials are in use only
   notes the account.

## Extension routes

`ExtensionRequest.segments` is the path below the segment, already decoded and split; `query` is the raw query string. An extension answers with a `Reply` (`Reply::json(status, &value)`, or `Reply::error(&HubError)` for the shared error shape).
The `host` offers `actor(session, &ActorRequest)` and `pipeline(session, sha, project)`. See the README, "Extensions", and `tests/extension.rs`.
The one extension `vdp-release-ui` serves is VaultSpeed (segment `vaultspeed`, crate `vdp-vaultspeed-hub`): its routes, rights, jobs and status codes are in `vaultspeed-extension.md`.
