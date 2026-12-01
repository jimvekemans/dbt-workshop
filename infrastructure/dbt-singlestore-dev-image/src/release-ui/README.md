# release-ui

The backend of the **release UI**: a Rust workspace that serves the HTTP API a web application uses to analyse, cut,
patch and promote dbt DROP releases (`release/<DROP>` branches, `INTEL-n` tickets, `changelog/<DROP>.md`), with GitLab
sign-in, Jira lookups and a release announcement by mail. The web application itself is `frontend/` (SvelteKit 5, a static
build that `release serve --ui-dir frontend/build` serves next to the API).

**Not part of the workshop stack.** No compose service, Makefile target, nginx route, overview entry, CI job or manager
step uses it, it is built into no image, and `dbt-singlestore-workshop/vdp.toml` has no `[release_hub]` or `[notify]`
section. It is also unrelated to the workshop's Airflow `dbt_release` DAG and its tag-based release flow
(`.agents/skills/dbt-release-flow/SKILL.md`): the hub drives git, Jira and GitLab, not Airflow or SingleStore. It is
client code; the workshop keeps its own copy next to `vdp-rust-utils` and `vaultspeed-framework`.
[`.agents/skills/vdp-release-ui/references/deployment.md`](.agents/skills/vdp-release-ui/references/deployment.md) is a plan for wiring it into the stack,
not something that exists.

```
vdp-rust-utils  <--  vaultspeed-framework  <--  release-ui        "a <-- b": b uses a (path dependencies into git submodules)

release-ui/                     this repository
  vaultspeed-framework/         submodule; brings its own submodule vdp-rust-utils/ (the one copy both use)
  dbt-vdp/                      submodule (branch dev): the dbt repository the release UI controls
```

- `vdp-rust-utils`: the `vdp` toolkit (`vdp-cli`, `vdp-release`, `vdp-git`, `vdp-jira`, `vdp-secrets`, ...); depends on neither.
- `vaultspeed-framework`: the VaultSpeed deployer, the VaultSpeed release model and flows (`vdp-vaultspeed-release`) and the
  `vdp-vaultspeed` binary; depends on `vdp-rust-utils` only, never on this repository.
- `release-ui` (this workspace): `vdp-release-hub`, `vdp-notify`, `vdp-release-ui-cli` and `vdp-vaultspeed-hub` (the hub's
  VaultSpeed extension).

The submodule URLs are relative (`../vaultspeed-framework.git`, `../dbt-vdp.git`; inside the framework
`../vdp-rust-utils.git`), so the repositories sit in one GitLab group (`git.example.com/vdp/...`). A change in
`vdp-rust-utils` reaches the others by bumping the submodule pointer (in `vaultspeed-framework`, then here); a change in
`vaultspeed-framework` reaches this repository by bumping its pointer.

One binary, `vdp-release-ui`: the whole `vdp` command line plus one command of its own, `release serve`, which starts the
**release hub** with the dbt releases and, unless switched off, the VaultSpeed releases. `vdp release-ui ...` hands over
to it. Working on the code: [`CLAUDE.md`](CLAUDE.md) and the skill
[`.agents/skills/vdp-release-ui/SKILL.md`](.agents/skills/vdp-release-ui/SKILL.md).

## Build, install, run

```
git clone --recurse-submodules <release-ui url>           # or, in an existing clone: git submodule update --init --recursive
cargo build --release --locked -p vdp-release-ui-cli      # target/release/vdp-release-ui
```

- Host `cargo` with `rustup`: `rust-toolchain.toml` pins channel 1.96 (rustfmt, clippy), edition 2024. The release profile is
  thin LTO, one codegen unit, stripped.
- The workspace imports `vdp-core`, `vdp-secrets`, `vdp-dbt`, `vdp-git`, `vdp-jira`, `vdp-release` and `vdp-cli` by path
  (`vaultspeed-framework/vdp-rust-utils/crates/<name>`), and `vdp-vaultspeed`, `vdp-vaultspeed-domain` and
  `vdp-vaultspeed-release` (`vaultspeed-framework/crates/<name>`): without the submodules nothing builds. The workspace
  `exclude`s `vaultspeed-framework` and `dbt-vdp`. `Cargo.lock` is committed; use `--locked`. The framework crates bring
  tree-sitter (C), so a C compiler is needed; DuckDB (`vdp-vaultspeed-history`) is not part of this build.
- At run time the hub needs `git` on `PATH`. Jira, GitLab and SMTP are only needed when configured; the dbt engine only with `--validate`.
- Install `vdp-release-ui` next to `vdp` or on `PATH`. `vdp release-ui <args>` then replaces the `vdp` process (exec) with
  `vdp-release-ui <args>`, dropping the word `release-ui` and keeping global options as written
  (`vdp --env prd release-ui release serve`). Without the binary, `vdp` says so and exits 2. The dev image builds only
  `vdp` (`-p vdp-cli`); this binary is built by hand.

```
vdp-release-ui release serve                                       # all settings from vdp.toml
vdp-release-ui release serve --repo-dir /opt/project --port 8765 --ui-dir frontend/build
vdp-release-ui release serve --cors-origin http://localhost:5173   # a frontend run with `npm run dev`
vdp-release-ui release serve --validate                            # run [release].validate (dbt) before a push
vdp release-ui release serve                                       # the same through the vdp binary
```

Once it listens, `release serve` prints one line on stderr (also under `-q`) and runs until it is killed:

```
release hub on http://<address>/api/v1 (repository <repo_dir>[, UI from <ui_dir>])
```

`--port 0` picks a free port; the line says which. Nothing is cloned, fetched or written at start: the clone is created by
a `POST /repo/clone` job (the clone action of the UI). There is no signal handling: Ctrl-C or SIGTERM ends the process at
once and a running job is cut off (see "Jobs" below for what the next start shows).

**Serving the frontend.** `--ui-dir <dir>` (else `[release_hub].ui_dir`) names the built frontend. The hub then answers
`GET`/`HEAD` outside `/api/v1` from that directory and falls back to `index.html` for paths without a file extension (a
single-page app). The directory must contain `index.html`, or the command exits with 2. Without it the hub is API only and
every path outside `/api/v1` is a 404 (`/api/v1` itself has no route: the API starts at `/api/v1/status`).

The frontend (`frontend/`, SvelteKit 5, static build; no Node on the host needed, Docker is enough):

```
cd frontend && npm run types        # types.ts from the Rust structs (runs cargo in the parent folder; host cargo)
docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp -v "$PWD/frontend":/app -w /app node:24-slim \
  sh -c "npm ci && npm run check && npm run build"   # svelte-check (no errors, no warnings), then frontend/build
vdp-release-ui release serve --ui-dir frontend/build   # the hub serves the UI next to /api/v1
```

The frontend reads the API through `frontend/src/lib/api/client.ts`. `types.ts` is generated and never edited; where the hub
leaves a field open for its extensions (`Status` and `SessionUser` by segment, `JobResult`'s open variant), `client.ts`
defines the views this UI uses (`Job` with `VsJobResult`, `Status` with `vaultspeed: VsSummary`).

**Who the pages are written for.** A release coordinator who knows tickets, DROPs and environments but not git. The pages say
in plain Dutch what will happen before a button, and keep what a release engineer needs (hashes, git steps, the raw log, the
server's own message) one click away in a collapsed `Technische details` or `Melding`. The shared pieces:
`lib/labels.ts` (the server's enums as visible text: task kinds and states, step outcomes, Jira and mail readiness),
`lib/problems.ts` with `ProblemCard` (an error as what happened and what to do; every page shows errors through it),
`lib/paths.ts` with `Stepper` (the order of a dbt or VaultSpeed release, on every page of that path), `JobLog` (one status
line, the log collapsed), `Tabs`, and the word list at `/woordenlijst`. The words the UI uses for git terms (werkkopie,
weglaten, voorbeeld, overschrijven, live zetten, botsing, taak, aankondiging) are defined there; use the same ones in new text.

**In Docker.** `make setup` builds the image from `Dockerfile` (the frontend and the release binary are built inside it; the host
needs only Docker and the initialised submodules) and starts the container from `compose.yaml` on `127.0.0.1:8765` (`BIND`, `PORT`),
with the UI and the API on that one port. It is the same hub as `make deploy`, not the local process; the two exclude each other on a
port. What it uses, all below `.run/docker/` (gitignored, `DOCKER_DIR`):

| File | Purpose |
|---|---|
| `hub.toml` | written by the first `make setup`, never overwritten (delete it to get it written again): `[release_hub] repo_url` (dbt-vdp) and `[release_hub.vaultspeed] repo_url` (vaultspeed-automation-framework), both on the git host of this repository's own remote (the branch's remote, else `origin`; `GIT_REMOTE=`, `DBT_URL=` and `VAULTSPEED_URL=` override), and the clones and state in the volume `release_ui_data`; `[jira] base_url` is the organisation's Jira (`JIRA_URL` in the `Makefile`). Add `[notify]`, `auth` here |
| `secrets.env` | optional, `KEY=value` lines for the secrets the hub reads from its environment (the container runs with `--no-vault`). For a hub of your own three lines are enough: `GITLAB_PAT` (the hub signs in with it by itself), `JIRA_TOKEN` and `SMTP_PASSWORD`. The Jira and SMTP accounts are then the e-mail of the token's owner, the same person as the git identity ("One user" under Configuration); `JIRA_USER`/`SMTP_USER` are only needed for another account |
| `ssh.yaml` | written by every `make setup`: mounts `~/.ssh/id_rsa`, `~/.ssh/id_ed25519` and `~/.ssh/known_hosts` (those that exist) read-only into the container, so an ssh `repo_url` works with your own keys; nothing is copied and the rest of `~/.ssh` stays out (`SSH_HOME=`, `SSH_FILES=` change it). The container user has your uid, so ssh accepts the key's mode. Keys with a passphrase cannot be used (no ssh-agent in the container) |

After editing one of them, `make setup` again recreates the container. `make clean` stops and removes the container and keeps the image,
the volume and `.run/docker/`; `make clean-all` also removes the image and the volume (the clones, the stored analyses and
credentials saved from the UI), and with `PURGE=1` `.run/docker/` too. Logs: `docker compose logs -f`. `CARGO_BUILD_JOBS=<n>` limits the build.

**Try it without GitLab or Jira.** A throwaway origin with `main` and a `dev` that has three ticket merges (the default
`ticket_prefix` is `INTEL`; git needs a configured identity):

```
git init -q --bare origin.git && git clone -q origin.git seed && cd seed
git checkout -q -b main && echo base > README.md && git add . && git commit -qm initial && git push -q origin main
git checkout -q -b dev
for n in 1 2 3; do git checkout -q -b feature/t$n dev; echo $n > t$n.sql; git add .; git commit -qm "INTEL-$n add t$n"
  git checkout -q dev; git merge -q --no-ff -m "Merge INTEL-$n add t$n" feature/t$n; done
git push -q origin dev; cd ..
printf '[release_hub]\nauth = "none"\nrepo_url = "%s/origin.git"\nstate_dir = "%s/state"\n' $PWD $PWD > hub.toml
vdp-release-ui --no-vault --config hub.toml release serve --bind 127.0.0.1 --port 8765 --repo-dir $PWD/clone
```

On stderr, after two warnings (no Jira connection, sign-in off): `release hub on http://127.0.0.1:8765/api/v1 (repository <dir>/clone)`.
From another shell:

```
curl -s -X POST localhost:8765/api/v1/repo/clone                 # a job: poll GET /api/v1/jobs/j1
curl -s -X PUT localhost:8765/api/v1/identity -d '{"name":"Test","email":"test@example.com"}'
curl -s -X POST localhost:8765/api/v1/analyses -d '{"kind":"release","fix_version":"2026_DROP05"}'   # job j2
curl -s localhost:8765/api/v1/analyses
[{"id":"a1",...,"kind":"release","fix_version":"2026_DROP05","branch":"release/2026_DROP05","tickets":3,"selected":3}]
curl -s localhost:8765/api/v1/status                             # excerpt:
..."auth":"none","jira":{"ready":false,"detail":"jira: secret JIRA_USER not found in dotenv (none), process environment",
"credentials":"missing"},"smtp":{"ready":false,"detail":"SMTP credentials not configured (SMTP_USER / SMTP_PASSWORD)",
"credentials":"missing"}...
```

All three tickets are selected by default (for a release the selection is what gets reverted): without Jira data no ticket has a
DROP fix version (`classification: no_fix_version`). An announcement would only be previewed, as no SMTP account is set.

## Commands, options, exit codes

`vdp-release-ui` accepts every command of `vdp` with the same options and help (`vdp-release-ui <command> --help`):
`dbt`, `sources` (`add`, `rewrite`), `release` (`create`, `analyse`, `patch`, `promote`, `branches`), `jira` (`advance`),
`sql` (`run`, `export`), `qa` (`orphan-tables`, `view-candidates`), `env` (`show`, `doctor`), `dev` (`grammar`). They are
documented with `vdp-rust-utils`. What this binary adds is `release serve`. `vdp`'s own hand-offs (`vaultspeed ...`) are
not commands here: `vdp-release-ui vaultspeed plan` is an unrecognised subcommand, exit code 2 (the VaultSpeed deployer is
`vdp-vaultspeed`, built in `vaultspeed-framework`; it has no `release serve`).

`release serve`: every option defaults to its `[release_hub]` setting; an option wins over the setting.

| Option | Overrides | Default | Notes |
|---|---|---|---|
| `--repo-dir <DIR>` | `repo_dir` | `/opt/project` | relative paths are taken from the current directory |
| `--bind <ADDRESS>` | `bind` | `0.0.0.0` | `127.0.0.1` for local use; an IPv6 address works (`::1`) |
| `--port <PORT>` | `port` | `8765` | `0` picks a free port |
| `--ui-dir <DIR>` | `ui_dir` | empty: API only | needs `index.html`; relative paths from the current directory |
| `--cors-origin <ORIGIN>` | `cors_origin` | empty: same origin only | one origin |
| `--validate` | `validate` | off | runs `[release].validate` in the clone before a push; needs the dbt engine (`env doctor`); the flag can only switch it on |

Global options (before or after the command; all are shared with `vdp`):

| Option | Env var | Meaning |
|---|---|---|
| `--env <ENV>` | `DBT_DEPLOY_TARGET` | environment: `LDV`, `ABT`, `CBT`, `PRD` or an `[environments.<name>]`; `dev`, `val`, `prd` are aliases of LDV, ABT, PRD; else `[core].default_environment`; unknown name: exit 2 |
| `--project-dir <DIR>` | `VDP_PROJECT_DIR` | dbt project (has `dbt_project.yml`); default the nearest parent of the current directory; optional for `release serve` |
| `--config <FILE>` | `VDP_CONFIG` | extra TOML file layered over the other configuration files; must exist |
| `--target <TARGET>` | | dbt target the toolkit itself uses |
| `--profiles-dir <DIR>` | `DBT_PROFILES_DIR` (search order, see `--help`) | where `profiles.yml` is |
| `--no-vault` | `VDP_NO_VAULT` (`1`/`true`/`yes`/`on`) | do not log in to Vault; secrets from the dotenv file and the environment only |
| `-v`, `--verbose` | `VDP_LOG` (a tracing filter, overrides `-v`/`-q`) | debug logging on stderr |
| `-q`, `--quiet` | | warnings and errors only (the "release hub on ..." line is still printed) |
| `--log-json <FILE>` | `VDP_LOG_JSON` | also write the log as NDJSON (info and above, debug with `-v`) |
| `-h`, `-V` | | help, version |

Other variables: `VDP_TS_OUT=<file>` (TypeScript bindings, see "Extensions"). Secrets named in `[jira]` and `[notify]`
(`JIRA_USER`, `JIRA_TOKEN`, `SMTP_USER`, `SMTP_PASSWORD`, `SMTP_FROM` by default) may come from the process environment.
Jira and SMTP credentials can also be saved from the UI, where they go before the secrets ("Credentials from the UI").

Exit codes: `0` success; `1` the command ran but some of its work failed; `2` setup or usage error (bad arguments, invalid
or unreadable configuration, unknown environment, a refused operation). `release serve` runs until killed and exits with 2
when it cannot start: invalid configuration (for example `auth = "ldap"`), `--ui-dir` without `index.html`, secrets that cannot be resolved,
an address it cannot listen on.

## Configuration

The same `vdp.toml` as `vdp`, layered later-wins key by key: built-in defaults, `/etc/vdp/vdp.toml`, the dbt project's
`vdp.toml`, then `--config FILE`. `release serve` reads `[release_hub]`, `[notify]`, `[release]` and `[jira]`, plus the
shared `[core]` and `[secrets]` (and `[dbt]`, for `--validate`); for the VaultSpeed releases also `[release_hub.vaultspeed]`,
`[vaultspeed_release]` and `[vaultspeed]` (see "The VaultSpeed extension"). `vdp` itself knows `[release_hub]` and `[notify]` as module
sections and does not warn about them. `[git]` is also accepted as a section name but has no settings and nothing reads it.

**`[release_hub]`** (`HubSettings`; no `deny_unknown_fields`):

| Key | Default | Meaning |
|---|---|---|
| `repo_dir` | `/opt/project` | the clone the hub analyses and releases from (created and synced by jobs) |
| `repo_url` | `git@git.example.com:vdp/dbt-vdp.git` | what the clone action proposes; also where GitLab settings are derived from |
| `bind` | `0.0.0.0` | listen address |
| `port` | `8765` | listen port |
| `cors_origin` | `""` | `Access-Control-Allow-Origin` for a frontend on another origin; empty: same origin only. Browser requests from any other site get a 403 |
| `ui_dir` | `""` | built frontend to serve next to the API; empty: API only |
| `validate` | `false` | run `[release].validate` (dbt) in the clone before a release is pushed |
| `keep_jobs` | `50` | jobs kept (finished ones are dropped oldest first; at least 1) |
| `git_timeout_secs` | `600` | a git command running longer is killed; `0`: no limit |
| `conflict_timeout_secs` | `7200` | a conflict without a decision for this long aborts the run (nothing is pushed). Read from the code: `0` aborts at the first conflict |
| `state_dir` | `/var/lib/vdp-hub` | `analyses.json`, `jobs.json` and `credentials.json` (credentials saved in the UI, mode 0600) survive restarts here; empty: memory only |
| `auth` | `gitlab` | `gitlab`: sign in with a personal GitLab token, release rights from GitLab; `none`: no sign-in (local use); anything else: exit 2 |
| `gitlab_url` | `""` | GitLab address; empty: derived from `repo_url` |
| `gitlab_project` | `""` | project path (`group/project`); empty: derived from `repo_url` |
| `push_url` | `""` | where pushes go; empty: `https://<host>/<project>.git` |
| `token_secret` | `GITLAB_PAT` | the secret with a personal GitLab token of the person who runs the hub. When it has a value (and `auth = "gitlab"`), the hub signs in with it by itself: see "One user" |
| `release_dag` | `airflow/dags/dbt_release.py` | the Airflow DAG a new release may get DROP-specific steps in (`GET`/`PUT /release-branches/<branch>/dag`); empty: no such step |
| `[release_hub.<name>]` | | the settings of the extension served at `/api/v1/<name>/`, read by that extension (`vaultspeed`: below) |

GitLab derivation (`GitLab::from_repo_url`): `git@host:group/project.git`, `ssh://git@host[:port]/group/project.git` and
`https://host/group/project[.git]` give `https://host`, `group/project` and `https://host/group/project.git`; a path on disk gives
nothing. It always derives `https`, so a GitLab on plain `http` needs all three of `gitlab_url`, `gitlab_project` and
`push_url` set explicitly (an `http://` `repo_url` is not among the tested inputs; read from the code, it derives a wrong host).
A key that is not a `HubSettings` field is not an error: it is taken for an extension table, and the start warns
`[release_hub.<key>] is set, but this binary serves no such release extension` for every key other than `vaultspeed`.
Wrong value types are errors.

**`[notify]`** (`NotifySettings`; `deny_unknown_fields`, so a typo is an error):

| Key | Default | Meaning |
|---|---|---|
| `smtp_host` | `smtp.gmail.com` | SMTP server |
| `smtp_port` | `587` | |
| `security` | `starttls` | `starttls` (587), `tls` (465), `none` (unencrypted, for a local relay or a test server) |
| `from` | `""` | sender; empty: the secret named by `from_secret`, else the SMTP user |
| `user_secret` | `SMTP_USER` | secret holding the SMTP account |
| `password_secret` | `SMTP_PASSWORD` | secret holding its password |
| `from_secret` | `SMTP_FROM` | secret holding the sender |
| `default_recipients` | `[]` | recipients the UI proposes (`defaults.recipients` in the status) |
| `timeout_secs` | `15` | SMTP connection timeout |

The mailer is ready when `smtp_host` is set, a sender is known, and (unless `security = "none"`) user and password are set.
Not ready is not an error: `POST /announcements` then answers `delivery: {"mode": "preview_only", "reason": ...}` and
sends nothing; the reason is also in `GET /status` under `smtp`.

**Sections of the release flows** the hub shares with `vdp release ...` (both `deny_unknown_fields`):

| Key | Default | Meaning |
|---|---|---|
| `[release].ticket_prefix` | `INTEL` | Jira project key in commit messages |
| `[release].from` | `origin/dev` | source of releases; its local name (`dev`) is never written |
| `[release].to` | `origin/main` | where releases go; written by promotions only |
| `[release].branch_prefix` | `release/` | prefix of release branches |
| `[release].validate` | `["compile", "--no-partial-parse"]` | dbt arguments run in the clone before a push (with `--validate`) |
| `[jira].base_url` | `https://issuetracker.example.com` | Jira. The built-in default is a placeholder; the `hub.toml` files the `Makefile` writes (`make deploy`, `make setup`) set the organisation's Jira (`JIRA_URL`) |
| `[jira].user_secret` / `token_secret` | `JIRA_USER` / `JIRA_TOKEN` | secrets with the Jira account and API token |
| `[jira].excluded_fix_versions` | `["Nog in te plannen"]` | fix versions that take a ticket out of a release |
| `[jira].sprint_field` | `customfield_11221` | custom field with the sprints |
| `[jira].advance_transition` | `""` | used by `vdp jira advance` only |

Secrets come from the sources and order of `[secrets].precedence` (Vault paths, the dotenv file `[core].dotenv`, the
process environment; `--no-vault` skips Vault). A missing Jira connection is a warning at start, not an error.

**One user.** The git identity, the Jira account and the SMTP account are the same person, so the hub asks for that
person once and derives the rest:

- *Who.* With `auth = "gitlab"`: the person who signs in. When the server's secrets hold a personal GitLab token
  (`[release_hub].token_secret`, default `GITLAB_PAT`), the hub signs in with it by itself at start: nobody types a
  token, requests without a session of their own act as its owner (`GET /status`: `server_user: true`), and commits and
  pushes are theirs. That is a hub of your own: everyone who reaches it acts as that person (the start logs a warning),
  so keep it on loopback and leave the secret unset on a shared hub. Someone else can still sign in with their own
  token. With `auth = "none"`: the clone's identity, else the starting user's `git config --global`.
- *Jira and SMTP.* `JIRA_USER` + `JIRA_TOKEN` and `SMTP_USER` + `SMTP_PASSWORD` are used as they are. A `JIRA_TOKEN`
  without `JIRA_USER`, or an `SMTP_PASSWORD` without `SMTP_USER`, is used with the user's e-mail as its account: the
  hub builds the client as soon as it knows its user (its own sign-in, else the git identity without sign-in, else the
  first release manager who signs in; `PUT /identity` moves it along). `GET /status` then says `credentials: "server"`
  with that `account`; until the user is known, `ready: false` with the reason. With or without a secret the UI can save the
  token or password ("Credentials from the UI").
The same tables with more detail are in [`.agents/skills/vdp-release-ui/references/config.md`](.agents/skills/vdp-release-ui/references/config.md).

## The HTTP API

Everything is JSON under `/api/v1` (`http::API`); a leading `/dbt/` is accepted and ignored (`/api/v1/dbt/status` is
`/api/v1/status`). Paths are percent-decoded before routing; query strings decode `+` as a space. A trailing slash is
ignored in routes, but `/api/v1/` itself is a 404. API replies carry `Cache-Control: no-store`.

**Rights.** With `auth = "gitlab"`, every route except `GET /status` and `/session` needs a signed-in session (401
otherwise): a person's own, or the hub's own when the server's secrets hold a GitLab token ("One user"). Routes marked
*rights* also need `can_release` (403 otherwise). With `auth = "none"` nothing is checked and git
commits use the clone's identity (`PUT /identity`), else the git identity of the user who started the hub (`git config
--global user.name`/`user.email`, read at start; `GET /status` says `identity_inherited: true`). Unknown routes are 404 (`not found: GET /api/v1/nope`).

| Method and path | Needs | Body or query | Answer |
|---|---|---|---|
| `GET /status` | public | | `Status` |
| `POST /session` | public | `{"token"}` (`SignIn`) | `SessionUser`, sets the cookie; 400 when `auth = "none"` |
| `GET /session` | public | | `SessionUser`, or 401 `not signed in` |
| `DELETE /session` | public | | 204, cookie cleared |
| `PUT /identity` | sign-in | `GitIdentity` | `GitIdentity`; 400 when `auth = "gitlab"` (commits use the GitLab account) |
| `PUT /credentials/jira` | rights | `JiraCredentials {token}` (the account: the git identity's email) | `Readiness`; 409 when there is no git identity; 400 blank, no `[jira].base_url`, or Jira refuses the token (nothing is saved) |
| `PUT /credentials/smtp` | rights | `SmtpCredentials {password}` (the account: the git identity's email) | `Readiness`; 409 when there is no git identity; 400 blank, or the mail server refuses the login (nothing is saved) |
| `DELETE /credentials/<jira\|smtp>` | rights | | `Readiness`, back to the server's secrets (tried again), else to nothing; 404 other names |
| `POST /credentials/<jira\|smtp>/check` | sign-in | | `Readiness`: the credentials in place are tried on their server again; 404 other names |
| `POST /repo/clone` | rights | `{"url"?}` (`CloneRequest`) | `Job` (202); 400 no URL, or one that starts with `-` |
| `POST /repo/sync` | sign-in | | `Job` (202): fetch all branches and tags, pruned |
| `POST /repo/repair` | rights | | `Job` (202): abort what is in progress, remove a stale lock, reset, detach |
| `POST /repo/reclone` | rights | `{"url"?}` | `Job` (202): delete the clone, clone again (409 when the directory has files but is not a git clone, 400 when the URL is empty or starts with `-`: nothing is removed) |
| `GET /release-branches` | sign-in | | `ReleaseBranch[]` (newest first; EDROP branches are listed read-only, after the DROP branches) |
| `GET /release-branches/<branch>/promotion` | sign-in | branch has slashes: `/release-branches/release/2026_DROP05/promotion` | `Detection` |
| `GET /release-branches/<branch>/dag` | sign-in | | `ReleaseDag`: the release DAG as origin has it on the branch, its `head`, and `editable` (a new release only); 409 when the file is not UTF-8 text |
| `PUT /release-branches/<branch>/dag` | rights | `ReleaseDagUpdate {content, expect, message?}` | `Job` (202, result `dag`): one commit on the release branch, pushed; 409 when the branch moved since `expect`, main has the release already or the file is not UTF-8 text |
| `GET /changes` | sign-in | `?from=&to=` (commit id or `origin/<branch>`) | `FileChanges`; 404 a revision the clone does not have (sync first) |
| `GET /changes/promotion` | sign-in | `?branch=` | `FileChanges` |
| `GET /changes/file` | sign-in | `?from=&to=&path=` | `FileDiff` (cut at 256 KiB); 404 as `/changes` |
| `GET /analyses` | sign-in | | `AnalysisSummary[]` (newest first) |
| `POST /analyses` | sign-in | `AnalysisCreate` | `Job` (202); result `analysis_id`; 400 a release for an EDROP fix version (that is a patch) |
| `GET /analyses/<id>` | sign-in | | `AnalysisView` |
| `PUT /analyses/<id>/selection` | sign-in | `SelectionUpdate` | `AnalysisView`; 409 when `version` is old |
| `GET /analyses/<id>/announcement` | sign-in | `?branch=` | `Announcement`: the announcement of the analysis' release, with the analysis as its dbt section |
| `POST /releases` | rights | `ReleaseCreate` (`force` also with the preview of a recreate) | `Job` (202); 400 an EDROP release branch |
| `POST /patches` | rights | `PatchCreate` | `Job` (202) |
| `POST /promotions` | rights | `PromotionCreate` (`expect_main`, `expect_release` from the preview) | `Job` (202) |
| `POST /announcements` | sign-in | `AnnouncementSend` | `AnnouncementSent` (200) |
| `GET /jobs` | sign-in | | `Job[]` without steps, newest first |
| `GET /jobs/<id>` | sign-in | `?after=<seq>` | `Job` with the steps after `seq` |
| `POST /jobs/<id>/resolution` | rights | `Resolution` | the `Job` (200) |
| `GET /jobs/<id>/conflict` | sign-in | `?path=` | `ConflictVersionsView` |
| `<METHOD> /<segment>/...` | sign-in | | whatever the extension answers |

**Credentials from the UI.** Jira and SMTP credentials normally come from the server's secrets. The UI can save its own,
whether or not the secrets hold some: `PUT /credentials/jira` (`{token}`) and `PUT /credentials/smtp` (`{password}`). The account of both is
the email of the git identity commits are made with (the signed-in person's, else the clone's or the one taken over at
start; none yet is a 409): it cannot be chosen, so Jira and the mail go out as the same person who commits. The UI links
to Atlassian's API-token page (`id.atlassian.com/manage-profile/security/api-tokens`) for creating a token. The sender
is `[notify].from`, else the server's `SMTP_FROM`, else the account. The hub
builds a new Jira client or mailer with the same `[jira]` and `[notify]` settings and secret names as at start, swaps it in
(the VaultSpeed extension reads Jira through the same `JiraHandle`), and keeps them in `<state_dir>/credentials.json`
(mode 0600; in memory only without a `state_dir`), applied again at the next start. `DELETE /credentials/<jira|smtp>`
forgets them. They are never part of a reply or a log line: the reply and `GET /status` carry `Readiness`
(`ready`, `detail`, `credentials`: `server`, `saved` or `missing`; `account`: the account of saved ones, or of a server-side
token or password that came without one; `check`: what the server said when they were tried, "A token is tried when it is set"). The option to set a token in the UI
is always there: credentials saved from the UI go before what the server's secrets hold (a lone token or password included), at once
and at every later start, and `DELETE` returns to the server's. That is the way out when a secret of the server is refused and the
person at the UI cannot change the secrets. A Jira account needs `[jira].base_url` (400 otherwise). Saving needs release rights. The
same holds for GitLab: on a hub that signed in by itself, "Eigen token…" in the header opens the sign-in form for a token of one's own.

**A token is tried when it is set.** That a token or password is present says nothing about whether it works, so the
hub tries credentials on their server whenever they are put in place: at start (the account and secret of the server's
secrets, and credentials saved earlier), when a server-side secret gets the user's e-mail as its account, when the UI
saves them, and on `POST /credentials/<jira|smtp>/check` (the "Opnieuw controleren" action). Jira is asked who the
account is (`GET <base_url>/rest/api/2/myself`, basic authentication, as the lookups use); the mail server gets a
connection, the configured TLS and a login, and no mail. `Readiness.check` holds the answer:

| `check` | Meaning | Effect |
|---|---|---|
| `accepted` | the server took the credentials | |
| `refused` | the server answered and refused them (Jira 401/403, a permanent SMTP answer such as `535`) | `ready: false`, the reason in `detail`. From the UI: 400 and nothing is saved. A refused Jira token also takes the client away, so an analysis says why once instead of failing for every ticket; a later check that is accepted brings it back |
| `unreachable` | the server could not be asked (no connection, a timeout, another answer) | `ready` is unchanged, `detail` says `not verified: ...`; saving from the UI still works |
| `unchecked` | nothing to try | |

The hub's own GitLab token is tried by its sign-in; when that fails, `GET /status` carries the reason in
`server_sign_in` and the sign-in form shows it. A person's own token is tried by `POST /session` as before. The checks
make a start wait for Jira and the mail server (at most their timeouts, 15 seconds each by default).

**The release announcement.** One mail per VDP release, not per technology: the subject and the banner name the release
(`🚀 VDP Release Announcement: <DROP>`), and every technology has a section of its own (`Announcement.sections`, each an
`AnnouncementSection` with its `technology`, `title`, release `branch` and the `included` and `excluded` ticket rows). Only
dbt has a section for now: the tickets a stored analysis and its current selection include and exclude, in the ticket
tables the Python mail had. The sections of the other technologies are not designed yet; they add a `Technology`, a
constructor next to `AnnouncementSection::dbt` and their own body (`crates/vdp-notify/src/announcement.rs`). The routes
are unchanged: the analysis names the release and fills the dbt section. In the UI the announcement is a page of its own
(`/announce`), a third choice on the home page next to the dbt and the VaultSpeed hub; `/dbt/announce` redirects to it.

**DROP steps in the release DAG.** A new release may need steps of its own in the Airflow DAG that runs it
(`[release_hub].release_dag`, `airflow/dags/dbt_release.py`: for example its `RELEASE_STATEMENTS`). After a release
branch is cut and pushed, the UI asks whether this DROP needs such steps. On yes it shows the file as the release
branch has it (`GET /release-branches/<branch>/dag`) in an editor, shows the diff, and commits the edit
(`PUT .../dag`): a job that fetches, checks that the branch is still at `expect` (the `head` the editor loaded), commits
that one file as the acting person (default message `Release DAG steps <DROP>`) and pushes with a lease on that head.
So the steps are on the release branch before it is promoted, and reach main with the promotion; `dev` is not touched.
The step exists for a new release only: once main has the release (a patch) the file is still shown but `editable` is
false and a `PUT` is a 409, as for a branch outside the newest two. The promote page offers the same editor while a
new release is not promoted yet; the patch page does not. The commit is a release-only commit: the next new release
starts from `dev` again, and its promotion lists the commit among the losses to accept.

Request bodies refuse unknown fields (400 naming the field), except `GitIdentity` (`PUT /identity`) and `Resolution` (`POST /jobs/<id>/resolution`), which ignore them; an empty body counts as `{}`; a body over 1 MiB is a 400
`request body too large`. Job ids are `j<n>`, analysis ids `a<n>`. The types are in `crates/vdp-release-hub/src/api.rs` (bodies, status, analyses), `jobs.rs` (`Job`, `JobKind`, `JobStatus`,
`JobStep`, `Level`, `JobResult`) and `auth.rs` (`SessionUser`, `BranchRight`, `Pipeline`), or in `vdp-release` and `vdp-notify`
(the flows' types, `Announcement`); with the `ts` feature they are all in the generated TypeScript. Field-level detail:
[`.agents/skills/vdp-release-ui/references/api.md`](.agents/skills/vdp-release-ui/references/api.md).

**Errors** are `{"code": ..., "error": "<message>"}`:

| Status | `code` | Raised when |
|---|---|---|
| 400 | `bad_request` | invalid body or parameter, a refused ref (git refuses an empty or `-`-led revision, branch or URL, a branch name like `origin/x` to write, a path through `.git` or a link), an EDROP release, no recipients, sign-in is off |
| 401 | `unauthorized` | no or expired session, GitLab refused the token |
| 403 | `forbidden` | no release rights, a token without access to the project, no commit e-mail |
| 404 | `not_found` | unknown route, analysis, job, branch on origin, or a revision the clone does not have (sync first) |
| 409 | `conflict` | no clone yet, clone exists, a stale analysis or board version, no git identity, a job is not waiting, a file that is not UTF-8 text |
| 409 | `busy` | another job is running |
| 500 | `internal` | git failed, GitLab or SMTP unreachable, the job thread could not start |

Both 409 answers differ only in `code`: a client tells "another job is running, retry later" (`busy`) from "the request does not fit the state" (`conflict`) by that field.

**Sessions.** `POST /session` with a personal GitLab token (scopes `read_api`, `write_repository`) asks GitLab
(`{gitlab_url}/api/v4`, header `PRIVATE-TOKEN`) who the token belongs to and what that person may push to `main` and
`release/*` (project and group access level and the protected-branch rules). `can_release` is true when force push is
allowed on both and the account has a commit e-mail; the person's `reasons` say why not. The answer carries
`Set-Cookie: vdp_session=<48 hex>; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200`.

**The token is held in the server's memory for 12 hours** (`SESSION_HOURS`, absolute, not renewed; a restart signs everyone
out). The hub's own sign-in (a token in the server's secrets, "One user") is checked again every 12 hours and after a
failure every minute; when GitLab cannot be reached it goes on as who it was, when GitLab refuses the token it stands for nobody. Commits are made as that person, and pushes go to `push_url` with the token as an `Authorization` header in the git
child process's environment (never in its arguments or on disk), so GitLab enforces its own rules. Jira and SMTP credentials
never reach the browser; the only secret the browser sends is the person's own GitLab token, once, in this POST.

**CORS** headers (`Allow-Origin` with the configured origin, methods `GET, POST, PUT, DELETE, OPTIONS`, header
`Content-Type`, credentials `true`, `Vary: Origin`) are sent only when `--cors-origin` or `cors_origin` is set. Every `OPTIONS`
below `/api/v1` is answered 204 without further checks. **Cross-site requests:** a request below `/api/v1` whose `Origin` header is
not the address it was sent to (`Host`, or `X-Forwarded-Host` behind a proxy) nor `cors_origin` is answered 403, so a page of another site
cannot post to a hub that needs no session of its own. **Limits:** one request per thread; request bodies 1 MiB; diffs
and conflict versions 256 KiB; GitLab calls time out after 20 s; there is no TLS (plain HTTP).

**Jobs.** Git work runs as a job on its own thread; the hub runs one at a time (`409 busy`, naming the running job). A job has
a `status` (`running`, `waiting`, `interrupted`, `done`, `failed`), a step log read by cursor (`GET /jobs/<id>?after=<seq>`:
poll with the `last_seq` of the previous answer), and a typed `result` (`repo`, `analysis`, `release`, `patch`, `promotion`, `dag`,
or an extension's own document) or an `error`. After a job the clone goes back to a detached HEAD at the source branch on
origin (`origin/dev`) without local branches. If it is dirty or an operation is left in progress, the job says so and
`GET /status` lists `repo.health` problems (`in_progress`, `index_lock`, `dirty`, `local_branches`, `broken`) until
`POST /repo/repair` or `/repo/reclone` fixes them. With `state_dir` set, `analyses.json` and `jobs.json` are written
atomically (temp file, rename); after a restart a job that was running or waiting is `interrupted`.

**The conflict pause.** When applying a ticket (revert, re-enable, cherry-pick) conflicts and `on_conflict` is `pause` (the
default of releases and patches; `theirs` resolves for the change being applied; `strategy` is `theirs_hunks` or `strict`),
the job becomes `waiting` and its `pending` holds a `ConflictReport` (the files, the tickets that touched them, suggested
selection changes). The UI shows each file's versions with `GET /jobs/<id>/conflict?path=<file>` (`base`, `branch`,
`change`) and answers with `POST /jobs/<id>/resolution`:

```
{"choices": {"<path>": "change" | "branch" | "delete"}, "action": "continue" | "skip_step" | "abort"}
```

The job resumes (`running`). A path that is not in the conflict is a 400; a job that is not waiting is a 409; no decision
within `conflict_timeout_secs` aborts the run and nothing is pushed. Answering needs release rights and a git identity.
A promotion takes neither option and gets the same decision channel; whether and when it pauses is decided in
`vdp-release` (not verified here).

**Preview, then execute.** An analysis stores the heads it saw. `POST /releases`, `/patches` and `/promotions` refuse a
stale analysis (409 `stale analysis`), take `dry_run` for a preview, and bind the execution to what the preview showed:
`expect` (the branch head on origin) and `accept_losses` for releases, `expect_main`, `expect_release` (the preview's
`release_head`), `accept_rollback` and `accept_losses` for promotions. A preview refuses what the run refuses (a release branch
that exists on origin without `force`, uncommitted changes, a failed fetch), so `force` goes with the preview of a recreate
already; only what is accepted after seeing it (`losses`, `rollback_from`) stays a note in a preview. A new promotion resets
main to the merge-base of main and the release head (`merge_base`), so main gets exactly the release, a rollback included; a
`kind: new` for a release main already has part of is refused (`promote it as a patch`). Only the newest two release branches can be released, patched or promoted (the hub has no override), and
`dev` is never written.

## Extensions

A second repository can be steered from the same UI below its own URL segment, `/api/v1/<segment>/...`. The hub keeps what
must stay in one place (sessions, GitLab sign-in, the error shape, `GET /status`); the extension keeps its own clone, jobs
and settings. `vdp-vaultspeed-hub` (in this workspace) is the one real extension, segment `vaultspeed` (next section).

The interface (`vdp_release_hub::extension`):

| Item | Role |
|---|---|
| `HubExtension` (trait, `Send + Sync + Debug`) | `segment()`: the URL segment and the key in the status and in `SessionUser`; `summary()`: JSON for `GET /status` under that key; `rights(&GitLab, token)`: the person's `BranchRight`s on the extension's branches, asked once at sign-in; `handle(&ExtensionRequest)`: answers one request |
| `ExtensionRequest` | `method`, `segments` (decoded path below the segment), `query`, `body`, `session`, `host`; helpers `param`, `param_opt`, `json::<T>()`, `actor(&ActorRequest)` |
| `ExtensionHost` | what the hub offers: `actor(session, &ActorRequest)` (who a write acts as: the signed-in person who holds the right, or the clone identity without sign-in) and `pipeline(...)` (newest CI pipeline for a sha) |
| `ActorRequest` | `branch`, `rights_branch` (the rule that covers it, e.g. `feature/*`), `need: Need`, `push_to: Option<&GitLab>` |
| `Need` | `Push` or `Force` (resets and recreated releases) |

To write and mount one:

1. Implement `HubExtension` in your crate (depend on `vdp-release-hub`, not on `vdp-release-ui-cli`). Use
   `CloneManager`/`CloneConfig`, `Jobs`/`JobKind::Other("<name>")`/`JobResult::Extension(value)` for its own clone and jobs; do writes
   through `request.actor(...)` so rights and push targets match the hub's.
2. Read its settings with `HubSettings::extension::<T>("<segment>")` (`T: DeserializeOwned + Default`; the table is `[release_hub.<segment>]`).
3. Write a factory `Fn(&Context, &ExtensionInputs) -> anyhow::Result<Vec<Arc<dyn HubExtension>>>` (`ExtensionInputs`: the
   `[release_hub]` settings, whether sign-in is on, the Jira tracker) and run the command line with
   `vdp_release_ui_cli::run_command(&global, command, &factory)`. `hub::ExtensionFactory` is that seam;
   `vaultspeed::extensions` (`crates/vdp-release-ui-cli/src/vaultspeed.rs`) is the factory of `vdp-release-ui`.
4. TypeScript: export your types with `vdp_release_hub::declaration::<T>()` and append them with `typescript_with(&decls)`.

Extension requests need a sign-in like every other route (checked before `handle`); the rights check belongs to the extension.
An extension is matched on the first path segment, after a leading `dbt` segment has been dropped and before the core routes: a segment
equal to a core first segment (`status`, `session`, `jobs`, `repo`, ...) shadows that core route, and an extension named `dbt` is
reachable only as `/api/v1/dbt/dbt/...` (read from `route`; not tested). The VaultSpeed extension keeps its state under `<state_dir>/vaultspeed`.
`tests/extension.rs` shows the smallest working extension (a fake that echoes the request).

**TypeScript bindings** for the frontend come from the Rust types through ts-rs (feature `ts`, chained through
`vdp-release/ts` and `vdp-notify/ts`):

```
VDP_TS_OUT=/tmp/api.ts cargo test -p vdp-release-hub --features ts export_bindings
```

writes the whole module of the hub's types (declaration count: see "Testing") to `$VDP_TS_OUT`. The list of exported types is
`typescript_with` in `crates/vdp-release-hub/src/ts.rs`: a new API type must be added there. The frontend takes the
**complete** file from

```
VDP_TS_OUT=<file> cargo test -p vdp-vaultspeed-hub --features ts export_bindings
```

in this workspace: that test calls `typescript_with` with VaultSpeed's declarations (`crates/vdp-vaultspeed-hub/src/ts.rs`,
the `ts` feature chained through `vdp-vaultspeed-release/ts`) and writes the hub's types plus VaultSpeed's to `$VDP_TS_OUT`.

## The VaultSpeed extension

`vdp-vaultspeed-hub` steers the VaultSpeed Automation Framework repository from the same UI, below `/api/v1/vaultspeed/`:
the zip inventory per environment, DROP release branches (`feature/<DROP>`), merges into the environment branches, direct
fixes and resets. It owns its **own clone** (`[release_hub.vaultspeed].repo_dir`), its own jobs (one at a time, conflict
pause as in the core) and a status cache; the flows, rules and guards are `vdp-vaultspeed-release` in the framework
submodule (the branch model is documented there), and the merge plan preview runs the framework's engine offline.
`release serve` registers it through `vaultspeed::extensions` unless `[release_hub.vaultspeed] enabled = false`.

| Section | Struct | File |
|---|---|---|
| `[release_hub.vaultspeed]` | `VaultspeedHubSettings` (strict) | `crates/vdp-vaultspeed-hub/src/settings.rs` |
| `[vaultspeed_release]` | `VsReleaseSettings` (strict) | `vaultspeed-framework/crates/vdp-vaultspeed-release/src/settings.rs` |
| `[vaultspeed]` | `VaultspeedSettings` (strict; the plan preview) | `vaultspeed-framework/crates/vdp-vaultspeed/src/config/model.rs` |

| `[release_hub.vaultspeed]` key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | serve the VaultSpeed releases; `false` serves the dbt releases only |
| `repo_dir` | `/opt/vaultspeed` | the hub's own clone of the framework repository (relative: from the current directory) |
| `repo_url` | `git@git.example.com:vdp/vaultspeed-automation-framework.git` | its origin |
| `gitlab_url` | `""` | GitLab for sign-in rights and pipelines; empty falls back to `[release_hub].gitlab_url`, then is derived from `repo_url` |
| `gitlab_project`, `push_url` | `""` | empty: derived from `repo_url`, as for the dbt clone |

It also uses `[release_hub]` `auth`, `keep_jobs`, `git_timeout_secs`, `conflict_timeout_secs` and `state_dir`. Routes
(reads need a sign-in, each write the GitLab right on the branch it changes):

| Route | Does |
|---|---|
| `GET /status[?jira=refresh]` | zips, environments, releases; 409 until the repository is cloned |
| `POST /repo/clone`, `/repo/sync`, `/repo/repair`, `/repo/reclone` | jobs on the extension's own clone |
| `GET /pipeline?sha=` | the GitLab pipeline for a commit |
| `GET /file`, `/tree`, `/history`, `/changes`, `/changes/file` | what origin has: a file, a directory, a branch's history, changed files and diffs; 404 a branch or revision the clone does not have (sync first), 409 a file that is not UTF-8 text |
| `POST /releases`, `/merges`, `/commits`, `/resets` | jobs: build a release, merge into an environment, a direct fix, reset a branch (each with a dry run) |
| `GET /cleanup` | spring cleaning: every zip and release branch on origin with the reasons it may go (merged everywhere, archived everywhere, never promoted, outdated) |
| `POST /cleanups` | job: delete the chosen zip and release branches on origin, each bound to the head the overview showed (with a dry run); `main` and the environments are refused |
| `GET /jobs`, `/jobs/{id}`, `/jobs/{id}/conflict`; `POST /jobs/{id}/resolution` | the jobs, and the decision at a conflict |

Rights per route, job results, status codes and the design: [`.agents/skills/vdp-release-ui/references/vaultspeed-extension.md`](.agents/skills/vdp-release-ui/references/vaultspeed-extension.md).

## Crates and architecture

| Crate | Content | Entry |
|---|---|---|
| `vdp-release-hub` | the hub: clone, analyses, jobs, sign-in, HTTP API and static frontend, the extension interface | `src/lib.rs`, `src/http.rs` (`route`), `src/hub/mod.rs` (`Hub`) |
| `vdp-notify` | the VDP release announcement (subject, HTML, text; a section per technology, dbt for now) and its delivery by SMTP (`Mailer`, `SmtpMailer`, lettre) | `src/lib.rs`, `src/announcement.rs` |
| `vdp-vaultspeed-hub` | the VaultSpeed side of the hub: `VsHub`, `VaultspeedExtension` (segment `vaultspeed`), `VaultspeedHubSettings`; over the framework crates `vdp-vaultspeed`, `-domain`, `-release` | `src/extension.rs`, `src/hub/mod.rs` |
| `vdp-release-ui-cli` | the composition root and the `vdp-release-ui` binary; as a library `args`, `hub::serve`, `hub::ExtensionFactory`, `vaultspeed::extensions`, `run_command` | `src/main.rs`, `src/hub.rs`, `src/vaultspeed.rs` |

`vdp-release-hub` modules: `api` (request and response bodies), `auth` (GitLab client, `Sessions`, `BranchRight`), `clone_manager`
(clone, sync, repair, health; reused by extensions), `error` (`HubError` to status and code), `extension`, `http`
(`route`, `HubServer`), `hub` (`Hub` with `analyses`, `releases`, `announcements`, `host`), `jobs` (`Jobs`, `JobLog`, conflict wait),
`settings` (`HubSettings`), `ts`. The domain logic (analysis, the release, patch and promotion flows, conflicts, the changelog, the
git and Jira adapters) is **not here**: it is `vdp-release`, `vdp-git` and `vdp-jira` in `vdp-rust-utils`, shared with `vdp release ...`, so
the CLI and the UI decide the same way. Likewise the VaultSpeed release flows are `vdp-vaultspeed-release` in `vaultspeed-framework`.

```
browser --HTTP--> http::handle (thread per request, tiny_http) --> http::route (pure: method, path, query, body, session -> Reply)
                                                                         |-- extension.handle(...)           (first segment matches)
                                                                         '-- Hub methods --> Jobs (one at a time, own thread)
                                                                                              '--> vdp-release flows over GitCli (WriteGuard), Jira, Mailer
```

`vdp-release-ui-cli` embeds `vdp-cli` as a library. `args::Cli` is `vdp`'s `GlobalArgs` plus `args::Command`, which is `ReleaseServe`
or `Core(vdp's command)`. It is merged into clap by hand instead of `#[command(flatten)]`: `vdp`'s command enum ends in an external
subcommand, and a flattened enum would route every subcommand name into it. `main` rejects that external fallback
(`vdp`'s hand-offs are not commands here) and runs everything else through `run_command` with `vaultspeed::extensions` as the
factory; `hub::serve` wires the hub to the services of `vdp_cli::bootstrap::context` (Jira, the secret chain, the dbt engine for
`--validate`, SMTP) and to the extensions the factory builds. There is no async
runtime: `tiny_http` serves, `ureq` calls GitLab, `lettre` sends the mail.

Decisions the code encodes (user decisions recorded with the original code; confirm before changing):

- Conflicts pause the job and the release manager decides per file.
- `dev` is never written, not even locally: `BranchRules` validates targets, `GitCli`'s `WriteGuard` allows only `release/*` and `main`, and the
  hub's clone keeps no local branches. `main` changes only by promotion.
- Only people who may force-push `main` and `release/*` in GitLab can release; they push as themselves.
- Every release branch ends with `changelog/<DROP>.md`, rewritten at the tip by a patch (the hub always writes it).
- Only the newest two release branches can change; the hub passes no `--allow-old-release`.
- Commits that only `main` or a release branch has (`release_only` in the analysis) reach `dev` through the developers' own merge request; a
  new promotion that would drop them needs `accept_losses`.
- A promotion pushes `main` with a lease bound to the head the preview saw (`expect_main`).
- DROP steps in the release DAG are one commit on the release branch, after the changelog, for a new release only. It never
  goes to `dev`: the next release starts from `dev`'s DAG again (a later patch keeps the commit and rewrites the changelog on top).
- The git identity, the Jira account and the SMTP account are one person: a token or password without its account is used with
  that person's e-mail, and a GitLab token in the server's secrets makes the hub that person's own.

## Differences from the Python release UI

| Python release UI | This backend | Where |
|---|---|---|
| Jira and SMTP credentials partly sent by the browser | only on the server (secret chain); the API reports readiness (`jira`, `smtp` in `GET /status`) | `vdp-release-hub` `api.rs` |
| SMTP server fixed (`smtp.gmail.com:587`, STARTTLS) | `[notify]`: host, port and `security`, with those defaults | `vdp-notify` `settings.rs` |
| The mail is the dbt "Release Candidate Overview" | one "VDP Release Announcement" per release with a section per technology; the dbt section keeps the Python mail's ticket tables | `vdp-notify` `announcement.rs` |

The flows themselves are those of `vdp release ...`; their differences from the Python tools are described with `vdp-rust-utils`.

## Pointing it at the workshop

**Untested recipe.** The workshop stack has a GitLab with the project `workshop/dbt-vdp` (default branch `dev`, protected `dev`
and `main`, force push allowed on `main`, created public by `bootstrap_stack.py`) and a Mailpit. Nothing in the stack runs the hub; this
runs it next to the stack:

```toml
# hub.toml
[release_hub]
repo_url       = "http://gitlab.local/workshop/dbt-vdp.git"
gitlab_url     = "http://gitlab.local"            # explicit, because repo_url is http: the derivation always yields https
gitlab_project = "workshop/dbt-vdp"
push_url       = "http://gitlab.local/workshop/dbt-vdp.git"
state_dir      = "/tmp/vdp-hub-state"

[release_hub.vaultspeed]
enabled        = false                            # the workshop has no VaultSpeed framework repository

[notify]
smtp_host = "mailpit"
smtp_port = 1025
security  = "none"
from      = "release-ui@example.com"              # a sender is required even without credentials
```

```
vdp-release-ui --no-vault --config hub.toml release serve --bind 127.0.0.1 --port 8765 --repo-dir /tmp/vdp-hub-clone
```

- Nothing in the stack uses port 8765.
- Sign in with `POST /api/v1/session {"token": "<personal access token>"}` of a workshop maintainer (scopes `read_api`,
  `write_repository`); the account needs a commit e-mail. Only maintainers and above can push `main`.
- Clone and fetch run with the hub's own git credentials (here anonymous HTTPS to a public project); only pushes carry the signed-in person's token.
- Mailpit shows the announcement at `http://localhost:8025`. **From the host `mailpit` does not resolve** and compose publishes only
  Mailpit's web port (8025), not SMTP (1025): either run the hub on `workshop_net` (see `.agents/skills/vdp-release-ui/references/deployment.md`) or publish 1025 (a compose change, not made).
- The workshop's release flow is tag-based (`dbt-release-flow` skill), not DROP-based: its commits carry no `INTEL-n` tickets and there is no Jira,
  so analyses will list nothing useful. What this recipe can show is sign-in, the clone, repo health, `GET /changes`, and the announcement preview.

## Testing

`cargo test --workspace --locked` runs 89 tests and 5 doc tests (all pass; `--all-features` adds the two `ts` export tests, of
`vdp-release-hub` and `vdp-vaultspeed-hub`: 91 and 5). The frontend: `npm run check` (svelte-check) reports no errors and no
warnings, `npm run build` writes `frontend/build`.
The TypeScript export writes 76 `export type` declarations. These counts are kept here only: update them when a route, type or test is added.
Gates that pass on 1.96: `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
`RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps`. The rule is also to run them with `cargo +stable` (not run in this round).

With a host `cargo`, in this folder after `git submodule update --init --recursive`, the same gates run as listed in
[`CLAUDE.md`](CLAUDE.md) ("Commands"). After bumping a submodule pointer (a new `vaultspeed-framework`, or a `vdp-rust-utils`
that came with it), build and test this workspace before committing the bump.

**In Docker, without a Rust toolchain on the host.** The workshop repository keeps its own copies of the three workspaces
under `infrastructure/dbt-singlestore-dev-image/src/`; from its root:

```
make rust-check W=release-ui                    # fmt, clippy (all features), tests (default features), docs
make rust-test W=release-ui S="-p vdp-notify"   # only tests; S= goes to cargo test
make rust-check                                 # all three workspaces
```

The toolchain image is `workshop-rust-check` (`infrastructure/rust-check/`, `rust:1.96-trixie`, the version read from `ARG RUST_VERSION` of the dev image
`Dockerfile`); it runs as the host user and mounts the whole `src/` folder. The cargo
registry and the build output live in Docker volumes (`make rust-clean` removes them), not in `target/`. `CARGO_BUILD_JOBS=<n>` limits the
parallelism; `make rust-cargo W=release-ui S="<cargo arguments>"` runs any other cargo command. The TypeScript export writes a file you
choose (`VDP_TS_OUT`): run that one with a host `cargo`.

| Crate | Unit | Integration | Doc | What they cover |
|---|---|---|---|---|
| `vdp-notify` | 6 | | 1 | the announcement: the subject names the release, a section per technology with its branch and ticket counts, the plain text, HTML escaping, an announcement without sections; verifying an SMTP account against a stand-in mail server (accepted, a refused login, nobody listening, nothing to verify); the preview-only delivery without an SMTP account (doc test) |
| `vdp-release-hub` | 27 (28 with `ts`) | `tests/clone_lifecycle.rs` 2, `tests/credential_checks.rs` 4, `tests/credentials.rs` 9, `tests/extension.rs` 4, `tests/gitlab_rights.rs` 1, `tests/release_dag.rs` 4, `tests/server_sign_in.rs` 3 | 2 | GitLab URL derivation, settings resolution and force-push rule evaluation; percent decoding, static files stay inside the root, a request from another site is told apart from the hub's own pages (`Origin` against `Host`, `X-Forwarded-Host` and `cors_origin`), secrets stay out of `Debug`; one job at a time with a cursor, failures and panics end a job, a job whose thread cannot start leaves no trace and the next one runs; protected branches are read page after page (the paging loop, and over HTTP against a stand-in GitLab: a rule on page 2 counts); commit identity injection; tidy; re-clone refuses a directory that is not a clone and removes nothing; a commit id from a client is shortened without a panic; a running clone job counts as not cloned (a status read mid-clone is a 409, not a 500); the clone against a local bare repository (identity, protected branch, repair, sync, re-clone); git's refusals of an argument are a 400 and text that is not UTF-8 a 409; a clone URL that starts with `-` is a 400 before any job (a re-clone removes nothing), a release analysis for an EDROP fix version is a 400, a revision the clone does not have is a 404 that says to sync; a fake extension: routing below its segment, status keyed by segment, rights and job results under their own names; credentials saved from the UI (the account is the git identity's email and cannot be chosen, none without an identity, status sources, the 0600 file, a restart, removal, server credentials refused, nothing echoed) and the taken-over identity; a server-side token or password without an account (used with the user's e-mail, waiting until the user is known, not replaceable from the UI); the hub's own sign-in against a stand-in GitLab (requests without a session act as the token's owner, one sign-in for many requests, a personal session on top, a refused token, retry and expiry rules); credentials tried on their server (a refused token or password is not saved, an accepted one says so, an unreachable server does not stop the save, a refused server-side secret is not ready and loses its Jira client until a check accepts it, the account and token of the server's secrets are tried at start, the base64 of basic authentication); the release DAG against a local bare repository (read, the edit as one pushed commit by the release manager, the lease on the loaded head, line endings kept, refused once main has the release, off without the setting, a file that is not UTF-8 text is a 409 with the reason and starts no job); TypeScript export |
| `vdp-vaultspeed-hub` | 0 (1 with `ts`) | `tests/hub.rs` 3, `tests/clone_lifecycle.rs` 3 | 1 | route status codes, the status summary under `vaultspeed`, result type names, the clone lifecycle on a local bare repository, spring cleaning, a zip compared at a revision the clone lacks (404, not compared as empty), a branch origin lacks (404); TypeScript export (hub plus VaultSpeed types) |
| `vdp-release-ui-cli` | 12 | `tests/process.rs` 5 | 1 | everything after `dbt` reaches dbt as typed (`parse_faithful`) while every other command parses as with plain clap; the command tree (valid, every command has `about`, `long_about`, an `Examples:` block and help for every option, help lines within 100 columns, `serve` only below `release`), the `release serve` help names every `[release_hub]` key and secret, the VaultSpeed extension factory (GitLab URL override and hub fallback), the `--ui-dir` help names no workshop web server; the binary as a process: the banner under `-q`, help, an unknown command is exit 2 |

Not covered here: GitLab sign-in beyond `GitLab::rights` and the hub's own sign-in (tested against a stand-in GitLab; not `pipeline`, the 403 mapping or the HTTPS push path), Jira, SMTP
delivery (`SmtpMailer::send`), the Jira check over HTTP (`verify_jira` beyond its missing base URL), the release, patch and promotion jobs and the conflict pause end to end (`JobLog::wait_for`, `resolve`),
analysis and job persistence across a restart, the core routes through `route` (only `/status` and extension routing are tested), CORS headers, the body
limit, serving files over a socket, the announcement's full HTML, and the generated TypeScript beyond "contains `Analysis`, no `bigint`".
Routes and replies were also checked by hand against a throwaway hub on a local bare repository with `auth = "none"`; that is not an automated test.

## Known gaps

- The frontend is type-checked (`npm run check`) and built, but has no automated tests; every page was last loaded in a headless
  browser against a running hub by hand (no page or console errors, every API call 2xx). It loads its fonts and logo from the
  organisation's CDN.
- Plain HTTP only, no TLS and no rate limiting: keep the hub on loopback or behind a TLS-terminating proxy. The session cookie has no `Secure` flag.
- Requests a browser sends from another site are refused (the `Origin` must be the hub's own address or `cors_origin`), so a proxy in front must
  pass `Host` or set `X-Forwarded-Host`. DNS rebinding is not covered: there is no list of host names the hub answers to.
- Sign-in needs `/dev/urandom` for the session id: off Unix it fails with a 500 rather than hand out a guessable id.
- `GET /status` is public and shows the clone directory, the clone's `origin` URL (do not put credentials in `repo_url`), the Jira and SMTP readiness
  reasons and the default recipients.
- The hub has one clone and one job at a time for everyone: a sync or an analysis blocks a release, and `409 busy` is the answer.
- No signal handling: stopping the process cuts a running job off mid-git; the next start marks it `interrupted` and `repo.health` shows what is left.
  The exception is a release validation (`--validate`): while its dbt runs, `vdp-dbt` passes SIGINT, SIGTERM, SIGHUP and SIGQUIT on to dbt
  instead of stopping the hub, so dbt stops (the job fails its validation) and the hub keeps running; a second signal stops the hub.
- The session expires after a fixed 12 hours.
- The release flows (`vdp-release`) come from a cleaned copy of `vdp-rust-utils` that has no `tests/` folder for them (about twenty unit tests at the time of writing), and this
  workspace has no whole-story test over HTTP. The release, patch and promotion paths therefore have no automated test in this copy.
