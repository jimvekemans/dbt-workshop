# `vdp-rust-utils`: could this be a quick script?

Subject: `infrastructure/dbt-singlestore-dev-image/src/vdp-rust-utils` (the `vdp` toolkit and the `dbt` wrapper; twelve
crates, about 37,000 lines of Rust with tests, 244 packages in `Cargo.lock`).

Date: 2026-12-01. A read-only audit: nothing was built or run. The reviewer read the documentation and targeted parts
of the code, so line numbers are indicative and the line shares per verdict are estimates.

## The question

An outsider who has never seen this code asks of every functionality: why does this exist, and why can it not be a quick
script (bash, Python, a Makefile target, a CI job, an existing tool) instead of a framework that has to be trusted as a
black box? The reviewer was briefed to be neither defender nor prosecutor: a justification only counts when it points at
a specific case in the code or its tests.

Verdicts: `SCRIPT` (a quick script or existing tool fully replaces it), `SCRIPT+` (a script replaces it if a named safety
check is given up), `KEEP` (a script would be materially worse, for the cited reason), `QUESTIONABLE` (the functionality
itself may not need to exist).

## Checked afterwards

- The central claim for keeping the selection guard holds: the test `bypasses_the_python_guard_missed` in
  `crates/vdp-dbt/src/guard.rs` names the invocations the earlier Python guard let through (`dbt --debug build`,
  `dbt --target build build`, `dbt build -- --select x`).
- The workshop's CI and Airflow DAGs call plain `dbt`; `vdp` is called from the devcontainer tasks only.

## Report

### 1. Verdict in four sentences
Of the roughly 32,200 lines of non-test source (about 37,300 with the integration-test files), a small fraction is functionality a script could replace outright (`env show/doctor`, `sql export`, `qa orphan-tables`, `jira advance`, `release branches`, `dev grammar`, the config layering, `sql run` without the splitter). The code a script would get wrong is concentrated in four places: the dbt argv scan and guard, span-preserving source editing, the revert-graph release flow with its git write guard, and the SQL routine splitter. About 60% of the lines are these four plus their plumbing. The workshop stack uses only `dbt`, `env`, `sources`, `sql` and `qa`, through `.vscode/tasks.json:88-248`. Nothing in the workshop calls `vdp release`, `vdp jira`, `vaultspeed` or `release-ui`, and `release`/`jira` (vdp-git, vdp-jira, vdp-release, about 9,100 src lines) serve a client's Jira/GitLab flow this repo cannot exercise. Much of the framework shape (nine traits, per-module cargo features, 1,293-line `help.rs`, 244 locked packages) exists to serve two downstream workspaces, not the command line.

### 2. Table (functionality | outsider's question | script replacement | what the script loses | verdict)

| # | Functionality | Question | Replacement | Loses | Verdict |
|---|---|---|---|---|---|
| 1 | `dbt` wrapper: forward argv unchanged, exit code through | "Why not a bash `exec` wrapper?" | `exec /usr/local/libexec/dbt/dbt "$@"`, 5 lines | Non-UTF-8 args, 128+n exit on signal (README s.6) | SCRIPT |
| 2 | Selection guard (`build`/`run` without selector refused unless service user) | "bash `case`?" | ~20 lines bash scanning for `-s/--select/--selector` | Flags before the command: `dbt --debug build`, `--target build build`, `--` terminator, `-mx`, `--models=`. Tests `bypasses_the_python_guard_missed`, `models_and_m_select`, `crates/vdp-dbt/src/guard.rs:66,90`. The old Python guard read only argv[0] | KEEP |
| 3 | argv scan with dbt's derived grammar (527 KB `dbt.json`) | "Why a 527 KB grammar?" | Hand list of value-taking flags, ~40 lines, drifts per dbt release | Which flags take 1 or several values (`--select a b build`), hidden aliases; `crates/vdp-dbt/grammar/dbt.json`, `flags/generate.rs` 432 lines. Embedded grammar is unchecked against the engine: drift test removed (README s.8) | SCRIPT+ |
| 4 | `--vars`/`--args` repair | "Fix the quoting in the caller" | `sed` on the argument, ~10 lines, or just quote correctly | dbt silently reads `run-operation --args '{days:7}'` as `{"days:7": null}`; the wrapper re-parses with `dbt-yaml` and checks the round trip (`vdp-dbt/src/argv/yaml_arg.rs:1-60`). Real dbt v2 trap | SCRIPT+ (a script loses the round-trip check) |
| 5 | Signal forwarding while dbt runs | "`exec` makes this moot" | `exec dbt`: nothing to forward | Only needed because the wrapper stays alive for hint/secrets. Distinguishes kernel Ctrl-C (`SI_KERNEL`) from `kill -INT` (`vdp-dbt/src/signals.rs:1-18`). With `exec` the problem vanishes, but then no post-run hint | SCRIPT+ |
| 6 | dbt1048 hint after failed run | "grep the log" | `grep 'not found' logs/dbt.log \| sed`, 5 lines | Reads only the new part of `dbt.log`, honours `--log-path`/`$DBT_LOG_PATH` (README s.6) | SCRIPT |
| 7 | Env for dbt (`DBT_ALLOW_EXPERIMENTAL_ADAPTERS`, `VDP_ENV`, `VDP_SSL_CA`) | "export in the Dockerfile" | 3 `ENV` lines; the dev Dockerfile already sets `DBT_ALLOW_EXPERIMENTAL_ADAPTERS` | Nothing found | SCRIPT |
| 8 | Layered `vdp.toml` config (defaults, files, `--config`, env aliases dev/val/prd to LDV/ABT/PRD) | "env vars or one YAML" | `source .env`, ~10 lines | Error names the layer that broke a section (`vdp-core/src/config.rs:420-430`); drift test of README vs structs (`tests/config_reference.rs`). `core` is 3,251 lines incl. Outcome/BatchReport. The alias machinery is itself the cost (README `vdp env show` prints LDV for `dev`) | QUESTIONABLE |
| 9 | Secret chain (env, dotenv, Vault) | "direnv + `vault kv get`" | `direnv` + `vault kv get -field` 3 lines (shell). dotenv: `set -a; . .env` | Secrets never enter `os.environ` (only the child's env): `vdp-secrets/src/lib.rs:1-10`. dotenv `$` is literal, not expanded (`dotenv::parser::tests`); `source` would expand `Abc$xyz9!`. `${` warns | SCRIPT+ |
| 10 | Vault AppRole login + KV v2 | "`vault` CLI exists" | `vault write auth/approle/login` + `vault kv get`, 6 lines, needs the `vault` binary in the image | Revokes token on drop, plain-http warning (`vault.rs:326`), bounded timeouts, CA verified (old Python `verify=False`). 1,140 lines for an API with 2 calls. Workshop uses only plain HTTP dev Vault | SCRIPT+ |
| 11 | Profile resolution (`profiles.yml`, minijinja `env_var`, TLS settings) | "ask dbt for its target" | `dbt debug`/read env | Needed because modules connect themselves with the same settings as dbt (`vdp-dbt/src/profile.rs:1-50`, 733 lines). Exists only because #14 exists | follows #14 |
| 12 | Manifest reader | "jq" | `jq` over `target/manifest.json` | Hand-written serde subset (`artifacts.rs:1-6`), same info | SCRIPT |
| 13 | ADBC SQL session (`SqlSession`) | "why not `singlestore` CLI/mysql?" | `mysql -e`/Python `singlestoredb`, ~10 lines | Uses the same ADBC driver dbt v2 uses and same TLS mapping (`vdp-db/src/adbc_session.rs`); preview session writes SQL files instead. Real reason: one driver, same trust settings | SCRIPT+ |
| 14 | SQL statement splitter (routine-aware) | "split on `;`" | `awk`/`sqlparse.split`, 10 lines | `CREATE PROCEDURE ... BEGIN ... END IF ... END;` and SingleStore `AS DECLARE ...; BEGIN ... END;` stay one statement (`vdp-sql-script/src/split.rs:30-50`). Serves VaultSpeed output, not the workshop | KEEP (but unused by workshop's own SQL) |
| 15 | `sql run FILE` | "mysql < file" | `mysql < file`, 1 line | Last result set with columns shown, CSV per set, `--limit`, `--dry-run` preview to `.sql` (`vdp-cli/tests/dry_run.rs:11`). README says file sent "whole" but code splits (`adbc_session.rs:276-290`): doc/code mismatch | SCRIPT |
| 16 | `sql export TABLE` | "`SELECT ... INTO OUTFILE`/mysql CSV" | `mysql -B -e` + `tr`, 3 lines | Name validated/quoted (`vdp-sql/src/lib.rs:17-25`) vs old formatted `SELECT * FROM {name}` | SCRIPT |
| 17 | `sources add TABLE` | "dbt-codegen" | `dbt run-operation generate_source` (dbt-codegen) + paste | codegen prints YAML, does not insert into hand-written files | SCRIPT+ |
| 18 | Span-preserving YAML insertion into hand-written source files | "yq" | `yq -i` | yq re-serialises (loses anchors/comments/quoting); here insertion is text after the last table with that file's indent, re-parsed and must equal old plus one table (`vdp-sources/src/editor.rs:1-5`, 377 lines + `tree.rs` 186) | KEEP |
| 19 | `sources add --missing` (dbt1048 events, `information_schema` lookup with bound params, close matches) | "codegen for the undefined ones" | `dbt parse --log-format json \| jq`, loop `generate_source`, ~25 lines | Atomic temp-file rename; refuse and name a file that is not source-shaped; confirm parse again (README s.6). Workshop task `tasks.json:148` calls it | SCRIPT+ |
| 20 | `sources rewrite` (regenerate `sources_<db>.yml`, keep descriptions/tests/meta, trim to referenced) | "codegen overwrite" | codegen redirect to file | Old Python dropped descriptions/tests/meta; keeping them needs merge (`generated.rs` 449 lines, test `generated::tests`). Trim to referenced tables needs manifest | SCRIPT+ |
| 21 | `[sources.database_prefix]` physical vs jinja | "sed `dev_` to the jinja expression" | `sed`, 1 line | Hand-written sources using the expression are recognised for `--missing` (README s.6) | SCRIPT |
| 22 | `release create` (revert-graph: branch from dev, revert merges of tickets with later fix versions, push after validation, changelog) | "`git revert -m 1` loop + `jq` on Jira" | ~40-60 lines bash + curl to Jira | Revert graph counts `Revert "Revert ..."` correctly; GitLab "Revert" MRs and ticketless merges; whole feature via `-m 1` (`vdp-release/src/scan/graph.rs`, README s.7 table); pushed only after `dbt compile` validation. Hard cases; real incidents listed per row in README s.7. No fixtures kept (scenario tests removed), so the claims are not re-verifiable here | KEEP |
| 23 | `release analyse` | "a dry run of 22" | same bash with `echo` | JSON output, per-ticket Jira failure marked (`analysis.rs` 569 lines) | SCRIPT+ |
| 24 | `release patch` | cherry-pick the merge | `git cherry-pick -m 1` | Re-enable by reverting the revert; only newest two release branches writable (README s.7) | KEEP |
| 25 | `release promote` (reset main to merge-base, `--no-ff`, `--force-with-lease`) | "a manual merge" | 10 lines bash | Lease bound to the head the preview saw (README s.7), ancestry-based kind detection, rollback needs `--accept-rollback`. Cost of a mistake is a force-push to `main` | KEEP |
| 26 | `release branches` | "`git branch -r`" | `git branch -r --sort`, 1 line | Numeric fix-version sort (`DROP5` < `DROP10`) | SCRIPT |
| 27 | Git write guard (`dev` never written; `release/*` and `main` only) | "branch protection in GitLab" | GitLab protected branches | Guards a local commit too, not only the push (`vdp-git/src/lib.rs:292-335`). If GitLab protects `dev`, this is duplicate | SCRIPT+ |
| 28 | Branch/ticket rules (`BranchRules`, `ReleasePolicy`, numeric fix versions, EDROP) | "regex in bash" | ~20 lines | EDROP always kept; excluded versions; numeric compare (`policy.rs:60-95`, `fix_version::tests`). README gap: `--help` text contradicts `classify` (README s.9) | SCRIPT+ |
| 29 | Conflict resolution (`-X theirs` semantics, names files) | "`git merge -X theirs`" | 1 flag | Reports which files and which tickets touched them (`vdp-release/src/conflicts.rs:206-330`); CLI-only choice; hub UI is the consumer | SCRIPT+ |
| 30 | Changelog file on branch (`changelog/<DROP>.md`, JSON front matter) | "release notes from git log" | `git log` to md, 8 lines | Branch's last commit, patch rewrites at tip, machine-readable for the hub (`changelog.rs` 355 lines) | QUESTIONABLE |
| 31 | `GitCli` timeout for hung git | "`timeout 60 git`" | `timeout` | Nothing found beyond `PushRejection` classification | SCRIPT |
| 32 | `PushRejection` classification | "show git's text" | none | Classifies non-fast-forward / stale lease / protected / hook / auth / network, then verifies by fetch (README s.7). Value is for the UI | QUESTIONABLE |
| 33 | `jira advance` | "`jira-cli`" | `jira issue move KEY State`, 1 line | Transition by name, not index; failed ticket reported, batch continues (`vdp-jira/src/advance.rs`) | SCRIPT |
| 34 | Jira port (`IssueTracker`) + client | "curl" | `curl .../rest/api/2/issue/KEY` | 1,222 src lines; one real implementation `JiraClient` (`client.rs:276`) plus 3 test fakes | SCRIPT+ |
| 35 | `qa orphan-tables` | "`dbt ls` + jq" | `jq` on `child_map`, ~8 lines | Tests are not readers (`orphans_ignore_tests`) | SCRIPT |
| 36 | `qa view-candidates` | "SQL query + jq" | 25 lines | Ranking by downstream build time, CSV with a selector each | SCRIPT+ |
| 37 | `env show` | "`env \| grep`" | `env`, 5 lines | Shows each secret's source layer without values (`env.rs`; the README claim "never values") | SCRIPT |
| 38 | `env doctor` | "a `test -f` script" | ~15 lines | Checks CA file, driver, profile, engine, Vault (`env.rs:64-162`); ok/FAIL lines, exit 1 | SCRIPT |
| 39 | `dev grammar` | "dev-only" | `dbt completions fish` + `--help` | Only refreshes #3; cites a dev-machine path (README s.9) | SCRIPT |
| 40 | Hand-offs `vdp vaultspeed`, `vdp release-ui` | "just call them" | `exec` / a PATH entry, 3 lines | Binaries are not in this workspace (external.rs 331 lines + `tests/external.rs`) | SCRIPT |
| 41 | Multicall binary (`dbt` symlink) | "a wrapper script on PATH" | symlink to `vdp` plus `main.rs:48` check, or a bash `dbt` | Nothing found | SCRIPT |
| 42 | Outcome/BatchReport, dry-run preview files, `--log-json` NDJSON | "echo and exit codes" | `tee` | NDJSON log (`tests/log_json.rs` 533 lines); the `BatchReport` is shared with the VaultSpeed deployer; no `vdp-cli` command needs it besides Jira advance and sources | QUESTIONABLE |
| 43 | `help.rs` (1,293 lines) + help-text rules tested in `args.rs` | "is `--help` worth 1,293 lines?" | none | Documentation, inspectable by non-Rust readers | QUESTIONABLE |
| 44 | Per-module cargo features, 9 traits | "single use" | none | Production traits with one real implementation: `Vcs` (`GitCli`), `IssueTracker` (`JiraClient`), `DbtEngine`, `Catalog`, `SourceFiles`, `StatementSplitter` (plus Fakes). `SqlSession` has 3 | QUESTIONABLE |

### 3. Tally (rows; lines are my approximation of src behind each group)
- **SCRIPT: 19 rows (1, 6, 7, 12, 15, 16, 21, 26, 31, 33, 35, 37, 38, 39, 40, 41; 20 and 11 follow others).** About 6-7k lines (~20%).
- **SCRIPT+: ~13 rows.** About 8k lines (~25%): sources add/rewrite/--missing, secrets chain, Vault, profile, signals, release analyse, jira port, guard grammar.
- **KEEP: 6 rows (2, 14, 18, 22, 24, 25).** About 10k lines (~30%): guard + scan, splitter, YAML editor, release create/patch/promote + scan graph.
- **QUESTIONABLE: 6 rows (8, 30, 32, 42, 43, 44).** About 7-8k lines (~25%): config alias machinery, changelog, PushRejection, BatchReport/logging, help.rs, trait layers.

### 4. Black box and cost of ownership
- **Inspectable without Rust:** `--help` at every level (1,293 lines of help text), `env show` (secret sources, no values), `env doctor` (ok/FAIL lines, exit 1), `--dry-run` writing preview `.sql` (`vdp-cli/tests/dry_run.rs:11`), `--json` on analyse, `--log-json` NDJSON, exit codes 0/1/2 (README s.3). A script gives: edit-in-place, `bash -x`, no build step. The binary gives: unit-tested edge cases and typed errors naming the layer. It cannot be patched on the spot.
- **Numbers:** 37,306 lines total, 32,188 src, 244 locked packages, 12 crates; toolchain pinned to 1.96 (`rust-toolchain.toml`). The dev image Dockerfile builds `cargo build --release --locked -p vdp-cli` unless a prebuilt `./vdp` exists (`Dockerfile:14-33`). I did not find a build-time figure in the docs (grep for minutes/MB: none).
- **Tests:** 446 (README s.8: 308 unit, 116 integration, 22 doc). Inline `#[test]` counts: cli 47, core 46, dbt 45, secrets 30, sources 26, git 25, db 22, release 22, jira 18, sql 10 (README), sql-script 12, qa 7. Crates with no `tests/` folder (db, dbt, qa, secrets, sql, sql-script) have only inline tests. Missing in this copy: wrapper process tests, differential suite vs real dbt, grammar drift test, release scenario tests, live suites (README s.8-9: "`vdp-release` has no scenario tests"). So the riskiest code (release flows, 5,921 lines; argv handling) lacks its original tests.
- **"Cleaned copy, tests removed"** (`CLAUDE.md`, SKILL.md:19): the claims in README s.7 marked † cannot be re-run here.
- **Who can change it:** workshop has 101 `.py`, 217 `.sql`, 104 yaml/yml files (excluding the two `src/` trees) and Rust only here and in two standalone workspaces. The team that wrote the Python predecessor is moving to Rust (README intro). Changes need a Rust toolchain in a container (`make rust-check`).

### 5. Strongest arguments
- **For scripts:** the workshop stack, its CI and its Airflow DAGs use plain `dbt` (no `vdp` in `.gitlab-ci.yml`, DAGs or `vdp.toml` release/jira sections); of 15 `tasks.json` commands only 8 call `vdp`. About 9,100 lines of release/Jira/git code are unreachable here, and their scenario tests were removed.
- **Against:** the dbt wrapper guard (#2, #3, #4) is the one place where a script is dangerous: the Python predecessor's guard was bypassable by `dbt --debug build` (`guard.rs:66`), and the `--args` trap is a silent wrong-data failure that only parsing with dbt's own YAML reader catches (`yaml_arg.rs:1-60`).
- **What breaks first without it:** (1) the whole-project build guard; (2) `promote` (force-with-lease to `main`) and the `dev` write guard; (3) source maintenance into hand-written YAML.
- **Nobody would miss:** `dev grammar`, the hand-offs, `help.rs` as a 1,293-line file, `BatchReport`, `PushRejection` and changelog (hub-only), the three-state environment alias layer, and the per-crate trait layers.

### 6. What I could not verify
- Any Vault, Jira, GitLab or database behaviour: nothing was run (read-only, and README s.8 says it is never exercised in this tree).
- Build time and binary size: no figure in the docs; not measured.
- That the † incident tests passed originally; they are in `../../local/`, not read.
- Whether `release`/`jira` have callers at the client: only the workshop and this repo were searched. Line shares in section 3 are estimates by crate and module, not a per-function count.
- README s.3 says `sql run` sends each file "whole"; `adbc_session.rs:276-290` splits routine-aware. I did not check which the CLI path takes.
