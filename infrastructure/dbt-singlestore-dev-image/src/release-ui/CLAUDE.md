# release-ui: context for Claude

The backend of the release UI: a Cargo workspace (Rust 1.96, edition 2024) with the release hub, the announcement mailer, the
hub's VaultSpeed extension and the `vdp-release-ui` binary (the whole `vdp` command line plus `release serve`, which serves the
dbt releases and the VaultSpeed releases). A cleaned copy of client code. It builds on `vaultspeed-framework` and
`vdp-rust-utils`, both pinned as git submodules (below).

**It is not part of the workshop stack.** No compose service, stack Makefile target (`up`, `bootstrap`, `test`, ...), nginx route, overview entry, CI job or manager
step uses it, and no image contains it; the workshop's root Makefile only checks its own copy of the code (`make rust-check W=release-ui`, below). It is unrelated to the workshop's Airflow `dbt_release` DAG and tag-based release flow (root `.agents/skills/dbt-release-flow/`).
The frontend is `frontend/` (SvelteKit 5, static build, Dutch UI text): `release serve --ui-dir frontend/build` serves it next to
the API. Facts come from the code; `README.md` is the reference, the skill is the guide:
[`.agents/skills/vdp-release-ui/SKILL.md`](.agents/skills/vdp-release-ui/SKILL.md) (read it before changing anything; `.claude/skills/vdp-release-ui` is a link to it).

## Layout and dependencies

```
release-ui/                     this workspace (four crates)
  vaultspeed-framework/         submodule: the framework workspace (path deps vaultspeed-framework/crates/<name>)
    vdp-rust-utils/             its submodule: the vdp toolkit (path deps vaultspeed-framework/vdp-rust-utils/crates/<name>)
  dbt-vdp/                      submodule (branch dev): the dbt repository the release UI controls
```

Direction: `vdp-rust-utils <- vaultspeed-framework <- release-ui`. There is one copy of `vdp-rust-utils`, the one inside the
framework submodule. `Cargo.toml` excludes `vaultspeed-framework` and `dbt-vdp` from the workspace. First step after a clone:
`git submodule update --init --recursive` (or clone with `--recurse-submodules`).

## Where things are

| What | Where |
|---|---|
| HTTP routes, static frontend, CORS | `crates/vdp-release-hub/src/http.rs` (`route`, `HubServer`) |
| The frontend | `frontend/src/`: `lib/api/types.ts` (generated, never edited), `lib/api/client.ts` (the calls, and the typed views `Job`, `Status` of the open extension fields), `routes/{dbt,vaultspeed,announce,woordenlijst}/` |
| Visible text for a non-technical coordinator | `frontend/src/lib/labels.ts` (server enums as Dutch text), `lib/problems.ts` + `ProblemCard` (errors), `lib/paths.ts` + `Stepper` (the order of a release), `routes/woordenlijst/` (the word list); README "Who the pages are written for" |
| The hub: analyses, releases, announcements, status | `crates/vdp-release-hub/src/hub/` |
| DROP steps in the release DAG (new releases only) | `crates/vdp-release-hub/src/hub/dag.rs`, `frontend/src/lib/components/DagSteps.svelte` |
| Jobs (one at a time, step log, conflict pause) | `crates/vdp-release-hub/src/jobs.rs` |
| GitLab sign-in, rights, sessions, the hub's own sign-in (`GITLAB_PAT`) | `crates/vdp-release-hub/src/auth.rs`, `hub/host.rs` |
| Jira and SMTP accounts (saved from the UI, or the user's email for a server-side secret) | `crates/vdp-release-hub/src/integrations.rs`, `hub/mod.rs` (`adopt_user`) |
| Request and response bodies, errors, TypeScript | `src/api.rs`, `src/error.rs`, `src/ts.rs` |
| Extension interface (`HubExtension`) | `crates/vdp-release-hub/src/extension.rs` |
| The VaultSpeed extension (`/api/v1/vaultspeed/`, `[release_hub.vaultspeed]`) | `crates/vdp-vaultspeed-hub/src/` (`extension.rs`, `hub/`, `api.rs`, `settings.rs`, `ts.rs`) |
| Spring cleaning of the framework repository (delete zip and release branches that are done) | `crates/vdp-vaultspeed-hub/src/hub/jobs.rs` (`create_cleanup`), `frontend/src/routes/vaultspeed/cleanup/`; the reasons and the flow: `vaultspeed-framework/crates/vdp-vaultspeed-release/src/{cleanup.rs,flows/cleanup.rs}` |
| Settings | `vdp-release-hub/src/settings.rs`, `vdp-notify/src/settings.rs`, `vdp-vaultspeed-hub/src/settings.rs`; the rest in the submodules |
| The VDP release announcement (a section per technology; only dbt so far) and SMTP | `crates/vdp-notify/src/`; the page: `frontend/src/routes/announce/` (top level, on the home page) |
| Command line and `release serve` start-up | `crates/vdp-release-ui-cli/src/{args,help,hub,main}.rs` |
| The extension factory of `release serve` | `crates/vdp-release-ui-cli/src/vaultspeed.rs` (`vaultspeed::extensions`) |
| Release flows, git, Jira (not here) | `vaultspeed-framework/vdp-rust-utils/crates/{vdp-release,vdp-git,vdp-jira}` |
| VaultSpeed release model and flows (not here) | `vaultspeed-framework/crates/vdp-vaultspeed-release` |

## Commands

The workshop repository keeps its own copies of the three workspaces and checks them in Docker from its root, so the host
needs no Rust toolchain (pinned 1.96, version read from the dev image `Dockerfile`; no Python):

```
make rust-check W=release-ui                    # the whole gate: fmt, clippy (all features), tests, docs
make rust-test W=release-ui S="-p vdp-notify"   # only tests (S= goes to cargo test)
make rust-cargo W=release-ui S="build --release --locked -p vdp-release-ui-cli"   # any other cargo command
```

The registry and the build output live in Docker volumes (`make rust-clean` removes them), not in `target/`. With a host `cargo` (rustup installs the pinned
toolchain itself) the same checks run in this folder, once the submodules are there; `target/` (gitignored) grows large:

```
git submodule update --init --recursive                                       # vaultspeed-framework, its vdp-rust-utils, dbt-vdp
cargo build --release --locked -p vdp-release-ui-cli                         # target/release/vdp-release-ui
cargo fmt --check && cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked                               # test counts: README, "Testing"
RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps --locked
VDP_TS_OUT=/tmp/api.ts cargo test -p vdp-vaultspeed-hub --features ts export_bindings   # the frontend's complete types.ts
```

`make rust-check` runs the tests with the default features (89 tests, 5 doc tests); `--all-features` on the host adds the two `ts` export tests.

The frontend (`frontend/`, SvelteKit 5, static build; no Node on the host needed, Docker is enough):

```
cd frontend && npm run types        # types.ts from the Rust structs (runs cargo in the parent folder; host cargo)
docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp -v "$PWD/frontend":/app -w /app node:24-slim \
  sh -c "npm ci && npm run check && npm run build"   # svelte-check (no errors, no warnings), then frontend/build
vdp-release-ui release serve --ui-dir frontend/build   # the hub serves the UI next to /api/v1
```
The hub also runs in Docker, without host Rust or Node: `make setup` (build the image from `Dockerfile`, start it from `compose.yaml`),
`make clean` (remove the container), `make clean-all` (also the image and the data volumes; `PURGE=1` the config in `.run/docker/`).
`make deploy`/`teardown` are the local-process equivalents. `make help` lists both.

The dev image, compose file and the stack's Makefile targets do not know this workspace (a plan for wiring it in: `.agents/skills/vdp-release-ui/references/deployment.md`).

## Rules that are easy to break

- Credentials stay on the server. A person's GitLab token is POSTed to `/session` (12 h in memory); Jira and SMTP credentials
  may always be PUT to `/credentials/{jira,smtp}`, where they go before the server's secrets (only the token or password: the account is the git identity's email; kept in
  `state_dir/credentials.json`, mode 0600) and never come back in a reply.
  Never log tokens, cookies, bodies or credentials; credential types redact `Debug`.
- One user: the git identity, the Jira account and the SMTP account are the same person. A server-side `JIRA_TOKEN` or `SMTP_PASSWORD`
  without its `*_USER` is used with that person's email, and a `GITLAB_PAT` in the server's secrets makes the hub sign in by itself (a hub
  of one's own: everyone who reaches it acts as that person). Never ask for an account that the hub can derive.
- A token that is set is tried: Jira tokens and SMTP passwords are verified on their server when they are put in place (start, binding to
  the user, saving from the UI, `POST /credentials/<service>/check`; `Hub::verify`). A refused one is not saved and not `ready`.
- DROP steps in the release DAG (`[release_hub].release_dag`, `hub/dag.rs`) are for a new release only: one commit on the release branch
  before the promotion, never for a patch, never on `dev`.
- `dev` is never written (`BranchRules` plus `GitCli`'s `WriteGuard`); only `release/*` and `main` (by promotion). One git job at a time.
- Branches are deleted in one place only: the VaultSpeed cleanup (`POST /api/v1/vaultspeed/cleanups`), which takes zip and release
  branches of the framework repository, each bound to the head the overview showed, never `main` or an environment
  (`WriteGuard::deletable`, empty everywhere else: the dbt side deletes nothing). Unmerged commits need `accept_losses`.
- Every leaf command needs `about`, `long_about`, `Examples:` and option help, within 100 columns (tests enforce it).
- An API change updates `ts.rs`, regenerates `frontend/src/lib/api/types.ts` (`npm run types`), keeps `npm run check` clean, and updates
  `.agents/skills/vdp-release-ui/references/api.md` (or `vaultspeed-extension.md`) and the README route table.
- The pages are written for a release coordinator who does not know git: a plain Dutch sentence before every button that changes
  something, the words of `/woordenlijst` (werkkopie, weglaten, voorbeeld, live zetten, ...), server enums through `lib/labels.ts`, errors
  through `ProblemCard`, and hashes, git steps, raw logs and raw server messages only inside a collapsed `details.tech` or `Melding`.
- Extensions live below their own segment. Dependency direction: release-ui depends on `vaultspeed-framework` and `vdp-rust-utils` only
  through the submodules (path deps into them, no copied code); `vaultspeed-framework` never depends on release-ui; `vdp-rust-utils` depends on neither.
- A change in `vdp-rust-utils` or `vaultspeed-framework` reaches this workspace by bumping a submodule pointer (`vdp-rust-utils` first in
  `vaultspeed-framework`, then `vaultspeed-framework` here): build and test this workspace after every bump.
- No organisation hostnames, e-mail addresses or personal paths in files here (placeholders: `git.example.com`, `person1@example.com`);
  the exceptions are the licence identifier in `Cargo.toml` (`LicenseRef-VDAB-internal`), which stays as the original licence statement,
  the house-style assets the frontend loads from the organisation's CDN (the fonts in `frontend/src/app.css`, the logo in `+layout.svelte`),
  and the organisation's Jira URL (`JIRA_URL` in the `Makefile`, written as `[jira].base_url` into the `hub.toml` files it generates; the
  owner confirmed on 2026-11-23 that it is the same for the whole organisation and may be in the codebase).
