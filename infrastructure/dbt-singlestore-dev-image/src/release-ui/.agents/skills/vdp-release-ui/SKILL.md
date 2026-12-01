---
name: vdp-release-ui
description: >-
  The release-ui Rust workspace (crates vdp-release-hub, vdp-notify, vdp-release-ui-cli, vdp-vaultspeed-hub; binary
  `vdp-release-ui`, also reached as `vdp release-ui`; vaultspeed-framework and its vdp-rust-utils as git submodules):
  `release serve`, the release hub, the HTTP API `/api/v1` behind the web application release managers use to analyse,
  cut, patch and promote dbt DROP releases, with GitLab token sign-in, one cloned repository, git jobs one at a time
  with conflict pauses, stored analyses, release announcements by SMTP, the hub extension interface (`HubExtension`),
  the VaultSpeed extension below /api/v1/vaultspeed (`[release_hub.vaultspeed]`) and the generated TypeScript bindings
  (ts-rs, `typescript_with`). Use it when touching crates/vdp-release-hub, vdp-notify, vdp-release-ui-cli or
  vdp-vaultspeed-hub, a `[release_hub]`, `[release_hub.vaultspeed]` or `[notify]` setting, a route, error or job of the
  hub API, the sign-in or rights rules, the submodules, or when asked how this standalone workspace fits the workshop
  stack, is built, tested or would be deployed.
---

# release-ui

Read `README.md` for the user-facing reference and `CLAUDE.md` for orientation; this file is the working guide. Depth
is in `references/`.

## When to use

Any change to the hub, its HTTP API, settings, sign-in, jobs, announcements or the `vdp-release-ui` command line; any
question about what the hub does. Not for the release *flows* (analysis, revert/patch/promote logic, git and Jira
adapters): those are `vdp-release`, `vdp-git`, `vdp-jira` in `vdp-rust-utils`
([skill](../../../../vdp-rust-utils/.agents/skills/vdp-rust-utils/SKILL.md)). Not for the VaultSpeed
release model and flows (`vdp-vaultspeed-release`,
[skill](../../../../vaultspeed-framework/.agents/skills/vdp-vaultspeed-framework/SKILL.md)). Not for the workshop's own release flow
(tags, Airflow `dbt_release`): that is `.agents/skills/dbt-release-flow/SKILL.md` at the repository root.

## Map

| Crate | Responsibility | Entry file |
|---|---|---|
| `vdp-release-hub` | the hub: clone, analyses, jobs, GitLab sign-in and rights, HTTP API, static frontend, extension interface, TypeScript export | `src/http.rs` (`route`), `src/hub/mod.rs` (`Hub`), `src/lib.rs` |
| `vdp-notify` | the VDP release announcement (subject, HTML, text; one mail per release with a section per technology, only dbt so far) and delivery (`Mailer`, `SmtpMailer`, `Delivery::PreviewOnly`) | `src/lib.rs`, `src/announcement.rs`, `src/mail.rs` |
| `vdp-vaultspeed-hub` | the VaultSpeed extension (segment `vaultspeed`): `VsHub`, `VaultspeedExtension`, `VaultspeedHubSettings`, routes, TypeScript of the whole frontend | `src/extension.rs`, `src/hub/mod.rs` |
| `vdp-release-ui-cli` | composition root, the `vdp-release-ui` binary: `args::{Cli, Command, ServeArgs}`, `hub::{serve, ExtensionFactory, ExtensionInputs}`, `vaultspeed::extensions`, `run_command` | `src/main.rs`, `src/hub.rs`, `src/vaultspeed.rs`, `src/args.rs` |

Hub modules: `api` (bodies), `auth` (GitLab, `Sessions`, `ServerLogin`), `clone_manager` (clone, sync, repair, health; also used by
extensions), `error` (`HubError`), `extension`, `http`, `hub/{analyses, releases, dag, announcements, host}`, `integrations`, `jobs`,
`settings`, `ts`. Stack: `tiny_http` (thread per request, bodies capped at 1 MiB), `ureq` (GitLab), `lettre` (SMTP),
`ts-rs` (feature `ts`); no async runtime.

## How it fits the stack

- **Standalone, not in the workshop stack.** No compose service, stack Makefile target (only the Rust checks, `make rust-check W=release-ui`, see
  Verify), nginx route, overview entry, CI job or manager step; no image contains it; `dbt-singlestore-workshop/vdp.toml` has no `[release_hub]` or `[notify]`.
  nginx here serves only the dbt docs sites (8081, 8082, 8086). It is unrelated to the Airflow `dbt_release` DAG: the
  hub drives git, Jira and GitLab for the client's DROP releases (`release/<DROP>`, `INTEL-n`, `changelog/<DROP>.md`),
  not Airflow or SingleStore. The frontend is `frontend/` (SvelteKit 5, static; README "Serving the frontend").
- **Build and run by hand:** `git submodule update --init --recursive`, then `cargo build --release --locked -p
  vdp-release-ui-cli` in this folder (Rust 1.96 from `rust-toolchain.toml`) gives `target/release/vdp-release-ui`. The
  framework crates bring tree-sitter (C). The dev image builds only `-p vdp-cli` from `vdp-rust-utils`. The workshop
  wiring is a plan: `references/deployment.md`.
- **Dependencies:** `vdp-rust-utils <- vaultspeed-framework <- release-ui`, as git submodules: `vaultspeed-framework/`
  (path deps `vaultspeed-framework/crates/{vdp-vaultspeed,vdp-vaultspeed-domain,vdp-vaultspeed-release}`) and, inside it,
  its own `vdp-rust-utils/` (path deps `vaultspeed-framework/vdp-rust-utils/crates/<name>`), the one copy both use;
  `dbt-vdp/` (branch `dev`) is the dbt repository the UI controls. `Cargo.toml` excludes both submodule folders.
  `vaultspeed-framework` never depends on this workspace and `vdp-rust-utils` on neither. `vdp-vaultspeed-hub` consumes
  the hub's public API (`CloneManager`, `Actor`, `GitLab`, `HubError`, `http::{API, Reply, route}`, `jobs`,
  `typescript_with`, ...) and the framework's release flows; `vaultspeed::extensions` registers it. A change upstream
  arrives by a submodule bump (`vdp-rust-utils` in the framework first, then the framework here).
- **Hand-off from `vdp`:** `vdp release-ui <args>` (HANDOFFS in `vdp-rust-utils/crates/vdp-cli/src/external.rs`) execs
  `vdp-release-ui <args>` with the word `release-ui` removed, found next to `vdp` or on `PATH`; exit 2 with a message
  if missing. This binary rejects `vdp`'s own hand-offs (`vaultspeed ...`) as unrecognised subcommands.
- **Config:** the same `vdp.toml` layering as `vdp`; `release serve` reads `[release_hub]`, `[notify]`, `[release]`,
  `[jira]` (`references/config.md`) and, for the VaultSpeed releases, `[release_hub.vaultspeed]`, `[vaultspeed_release]`,
  `[vaultspeed]` (`references/vaultspeed-extension.md`).

## Rules that are easy to break

1. **Credentials stay on the server.** Jira and SMTP secrets come from the secret chain, or from the UI, which is
   always an option and goes before the chain (`PUT /credentials/{jira,smtp}`: only the token or password, the account is always the git identity's email;
   kept in `state_dir/credentials.json` with mode 0600); either way they never
   reach a response or a log line (tokens and passwords are `vdp_secrets::SecretString` from the request body on: `SignIn`, `JiraCredentials`,
   `SmtpCredentials`, `Account`, `Session`, `ServerLogin`, `ServerCredentials::SecretOnly`; `Debug` prints `[REDACTED]`, the value needs
   `.expose_secret()`; never copy one into a `String` field) and the API reports readiness
   and source only. The UI can always save its own: they go before the server's secrets, and removing them returns to those. **One user:** git identity,
   Jira account and SMTP account are the same person, so a server-side token or password without its account
   (`ServerCredentials::SecretOnly`) is used with the user's email (`Hub::adopt_user`), and a GitLab token in the
   server's secrets (`[release_hub].token_secret`, `GITLAB_PAT`) makes the hub sign in by itself (`auth::ServerLogin`:
   requests without a session act as its owner; a hub of one's own, never a shared one). Do not add an account field
   to a request, and keep the token out of `Debug` and the status. **Present is not working:** credentials are tried
   on their server whenever they are put in place (`Hub::verify`: start, binding, saving, `POST
   /credentials/<service>/check`); a refused one is not saved and is not `ready`. A new way to set credentials calls it too. The GitLab token a person
   POSTs to `/session` is held in memory
   for 12 hours, used for that person's pushes and rights, never logged (`Debug` impls redact; `HttpRequest`'s `Debug`
   prints query keys only). Do not log bodies, cookies or tokens; do not put credentials in `repo_url` (`GET /status`
   shows the origin URL).
2. **`dev` is never written**, not even locally. `BranchRules` validates targets (`release_target`) and `GitCli`'s
   `WriteGuard` (from `rules.guard()`) allows only `release/*` and `main`; writes go through `hub.git_as(&actor)`,
   which keeps the guard. The clone keeps no local branches (`detach`, `tidy`). `main` changes only by promotion.
   Never add a path that checks out or pushes `dev`.
3. **One git job at a time** on one clone (`Jobs::start` returns `Busy`). Anything that changes the work tree is a
   job, not work done inside a request thread.
4. **Execute is bound to the preview**: stale analyses are refused, `expect`/`expect_main`/`expect_release` and the
   `accept_*` flags are required, only the newest two release branches can change, and the hub has no
   `--allow-old-release`. A preview refuses what the run refuses (an existing branch without `force` too), so the
   page chooses `force` before the preview and the run repeats the preview's choice.
5. **Writes need release rights** (`writer()` in `route`, `hub.actor(session, Access::Release)`): clone, repair, re-clone, releases, patches, promotions,
   resolutions. With `auth = "none"` nothing is checked; keep that for local use. **Browser requests from another site are refused** before
   `route` (`same_site` in `http::handle`: an `Origin` must be the `Host`, `X-Forwarded-Host` or `cors_origin`): that is what protects a hub
   without per-person sessions, so do not move a route around it. Re-clone removes a directory only when it is a git clone.
6. **Every leaf command needs `about`, `long_about` and an `Examples:` block** in `after_long_help`, and every option
   needs help; lines stay within 100 columns (`long_about` 96, option `long_help` 86). The tests
   `every_command_and_option_has_help_text` and `help_lines_stay_within_100_columns` enforce it, and
   `serve_help_names_every_release_hub_setting_and_secret` fails until a new `[release_hub]` key is in `SERVE_LONG_ABOUT`.
7. **An API change updates `ts.rs` and the generated TypeScript** (and `references/api.md` or
   `references/vaultspeed-extension.md`, the README route table, the frontend). A new `i64`/`u64` field needs `ts(type = "number")` (the export test refuses `bigint`).
8. **An extension lives below its own segment** and reaches the hub only through `HubExtension`, `ExtensionRequest`
   and `ExtensionHost`; the core knows nothing of what it does. A segment equal to a core first segment (`status`,
   `session`, `identity`, `repo`, `jobs`, ...) shadows that core route, because the extension is matched first. Do not
   name one `dbt`: that prefix is dropped before the lookup, so it would be reachable only as `/api/v1/dbt/dbt/...`.
9. **Dependencies go one way, through the submodules.** This workspace depends on `vaultspeed-framework` and
   `vdp-rust-utils` only through the submodule folders (path deps, no copied code, no second copy of `vdp-rust-utils`);
   `vaultspeed-framework` never depends on release-ui; `vdp-rust-utils` depends on neither. Code that needs the hub
   stays here (the VaultSpeed extension does). A change in `vdp-rust-utils` (`vdp-release`, `vdp-git`, `vdp-jira`,
   `vdp-cli`, `vdp-core`, `vdp-secrets`) or in the framework arrives by a submodule bump: build and test this workspace
   after every bump.
10. **The release DAG is edited for a new release only** (`hub/dag.rs`, `[release_hub].release_dag`): one commit on the
    release branch, bound to the head the editor loaded, refused once main has the release (`detect` says patch) or
    outside the newest two. The UI asks after cutting a release and offers it before promoting a new one; the patch page
    never does. It is a job (rule 3) and needs release rights (rule 5).
11. **Do not change decisions silently** (README "Decisions the code encodes"): conflicts pause for the release
    manager, force-push rights on `main` and `release/*` decide who releases, every release ends with
    `changelog/<DROP>.md`, release-only fixes reach `dev` by the developers' own merge request.

## Playbooks

**Add a route.**

1. `http.rs`: a match arm in `route` before the `_` arm (mind arm order for paths with slashes); status 202 for a job,
   `writer()` for writes.
2. `hub/*.rs`: a `Hub` method returning `Result<_, HubError>`, with an errors section in its doc (clippy warns
   otherwise); a job via `self.jobs.start(JobKind::..., title, |log| ...)` returning a `JobResult`.
3. Types: request and response types derive `Serialize`/`Deserialize` and, under
   `#[cfg_attr(feature = "ts", derive(ts_rs::TS))]`, `TS`. They live in `api.rs` (bodies, status, analyses), `jobs.rs`
   (`Job`, `JobKind`, `JobStatus`, `JobStep`, `Level`, `JobResult`) and `auth.rs` (`SessionUser`, `BranchRight`,
   `Pipeline`); the flows' types come from `vdp-release` and `vdp-notify`. A request type gets
   `#[serde(deny_unknown_fields)]` (as all but `GitIdentity` and `Resolution` have), optional fields
   `#[serde(default)]` plus `#[cfg_attr(feature = "ts", ts(optional))]`.
4. `ts.rs`: add the new types to `typescript_with`.
5. A test that calls `route(&hub, HttpRequest { .. })` in `crates/vdp-release-hub/tests/` (`extension.rs` shows how to
   build a `Hub`).
6. The README route table and `references/api.md`. The README's counts (tests, TypeScript declarations; "Testing")
   change when a route or a test is added: update them there, and only there.

**Add a hub setting.** Field plus doc comment in `HubSettings` (`settings.rs`) and its `Default`; wire it into
`HubConfig` in `hub::serve` (`vdp-release-ui-cli/src/hub.rs`); for an option add it to `ServeArgs` (`args.rs`) with a
`long_help` constant in `help.rs`; name the key in `SERVE_LONG_ABOUT` (a test insists); update `references/config.md` and the README table. `[notify]` keys go to
`NotifySettings` (strict: `deny_unknown_fields`).

**Add an extension.** Follow README "Extensions": implement `HubExtension` in a crate that depends on
`vdp-release-hub` (not on `vdp-release-ui-cli`); read `[release_hub.<segment>]` with `HubSettings::extension::<T>`; build
it in the `ExtensionFactory` (`vaultspeed::extensions` today: extend it, or compose a factory that returns both, and stop
it warning about the new segment) and run the command line with `vdp_release_ui_cli::run_command(&global, command,
&factory)`; export TypeScript with `declaration::<T>()` and `typescript_with`. Model:
`crates/vdp-vaultspeed-hub/src/extension.rs` and `crates/vdp-release-ui-cli/src/vaultspeed.rs`; test it like
`tests/extension.rs`.

**Change the VaultSpeed extension.** Routes, rights, jobs and settings: `references/vaultspeed-extension.md`. The flows and
rules it calls are `vdp-vaultspeed-release` in the framework: change them there, then bump the submodule here.

**Add a command.** A command of `vdp` belongs in `vdp-rust-utils` and appears here through `CoreCommand` by itself. A
command that only this binary has: add a `Command` variant in `args.rs` (the hand-written `FromArgMatches` and
`Subcommand` impls: `release serve` is hung below `release` in `augment_subcommands`), run it in `run_command`, write
its help in `help.rs`, and extend `ROOT_AFTER_LONG_HELP` ("What this binary adds"). The help tests of
`vdp-release-ui-cli` (`cargo test -p vdp-release-ui-cli`) tell what is missing.

**Regenerate the TypeScript bindings.**

```
VDP_TS_OUT=<file> cargo test -p vdp-release-hub --features ts export_bindings
```

writes the hub's module alone (declaration count: README "Testing"). The frontend keeps the **complete** file at
`frontend/src/lib/api/types.ts` (generated, never edited; `npm run types` in `frontend/`), written by

```
VDP_TS_OUT=<file> cargo test -p vdp-vaultspeed-hub --features ts export_bindings
```

in this workspace: the hub's types plus VaultSpeed's (it calls `typescript_with`). Regenerate it after an API change of
either.

**When `vdp-release` (or `vdp-git`, `vdp-jira`, `vdp-cli`) changes.** This workspace calls `Analyser`, `ReleaseFlow`,
`PatchFlow`, `Promotion`, `BranchRules`, `check_scope`, `detect`, `release_branches`, `changes::*` and
`Resolution`/`ConflictReport`, and exposes their serde types in the API and the TypeScript. After a change there:
bump the submodule and build and test this workspace; if a serialised type changed (field, rename, enum value) it is an API
change (previous playbook, `references/api.md`); if the `vdp` command tree changed, `args.rs` tests (`serve` only
below `release`, help rules) may fail first.

## Verify

In the workshop repository (its own copies of the three workspaces under `infrastructure/dbt-singlestore-dev-image/src/`),
prefer the Docker targets of its root `Makefile`: the host needs no Rust toolchain, and the registry and build output live
in Docker volumes, not in `target/`. From that root:

```
make rust-check W=release-ui                   # fmt, clippy (all features), tests (default features), docs
make rust-test W=release-ui S="-p vdp-notify"  # a quick loop: only tests (S= goes to cargo test)
make rust-check                                # all three workspaces
```

`make rust-cargo W=release-ui S="<cargo arguments>"` runs any other cargo command in the same container (`make rust-clean` removes its volumes).
The TypeScript export writes a file you choose (`VDP_TS_OUT`): run that one with a host `cargo`.

With a host `cargo`, run in this folder on the pinned toolchain (all pass at the time of writing; counts: README "Testing"):

```
git submodule update --init --recursive
cargo fmt --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-features --locked
RUSTDOCFLAGS=-Dwarnings cargo doc --workspace --no-deps --locked
```

The rule from the old README is to run the same with `cargo +stable` too (not run in this round). Nothing depends on
this workspace. Before committing a submodule bump, also run the framework's own tests in its folder:

```
cd vaultspeed-framework && cargo test --workspace --locked
```

The first build there is slow because of DuckDB (bundled): about 80 s cold with `make rust-check W=vaultspeed-framework`. Use `CARGO_BUILD_JOBS=4` on
a busy host. Hand check: start `release serve` on a throwaway local bare
repository with `auth = "none"` and `curl` the routes (README "Try it without GitLab or Jira").

## Known gaps

No TLS, no signal handling, one clone and one job for everyone, public `GET /status`, no automated frontend tests (only `npm run check`), and the tests do
not cover GitLab sign-in over HTTP beyond `GitLab::rights`, the release/patch/promotion jobs, the conflict pause end to
end or SMTP delivery (README "Testing", "Known gaps").

## References

- [references/api.md](references/api.md): read when adding or changing a route, a request or response type, an error,
  the session or rights rules, or when a client gets an unexpected status.
- [references/config.md](references/config.md): read when adding or changing a `[release_hub]`, `[notify]`,
  `[release]` or `[jira]` key, a secret, or when the hub will not start.
- [references/vaultspeed-extension.md](references/vaultspeed-extension.md): read when touching `vdp-vaultspeed-hub`,
  `vaultspeed.rs`, a `/api/v1/vaultspeed/` route, its rights or jobs, or `[release_hub.vaultspeed]`.
- [references/deployment.md](references/deployment.md): read when someone decides to run the hub in the workshop stack
  (plan, not implemented).
