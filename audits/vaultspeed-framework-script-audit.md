# `vaultspeed-framework`: could this be a quick script?

Subject: `infrastructure/dbt-singlestore-dev-image/src/vaultspeed-framework` (the VaultSpeed deployer `vdp-vaultspeed`
and the VaultSpeed release model; eight crates, about 28,000 lines of Rust with tests, 304 packages in `Cargo.lock`).
The toolkit it builds on has its own audit: [vdp-rust-utils-script-audit.md](vdp-rust-utils-script-audit.md).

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

- The central claim for keeping the rebuild guard holds: the doc comment of `RebuildGuard` in
  `crates/vdp-vaultspeed/src/planner/guard.rs` records that a full DDL generation drops and re-creates raw-vault tables
  and that the earlier Python framework executed that on populated tables; `planner/tests.rs` has the rename and
  rebuild cases the report cites.
- The framework's own README states what is not covered by tests: the ledger, the catalog probe and the executor against
  a real SingleStore, and a comparison with the Python framework on real zips.

## Report

### 1. Verdict in four sentences
About 40% of the code (planner, rename-aware ledger, SQL normalise/classify/rewrite, executor error-classification and catalog probe, tree-sitter DAG alteration) does things a script would get wrong in cases the code and tests name, so it is KEEP. About half (SFTP upload, reports, config, CLI shell, release flows, branch clean-up, DAG upload) is what bash, git and GitLab do in 10 to 80 lines, so it is SCRIPT or SCRIPT+. About 11% (the DuckDB history, the help/config-table tests, parts of wiring) looks like framework-building: the history is a third record of what the ledger already holds. The strongest caveat is not size but evidence: it is a Rust port of an existing Python framework, there is no parity corpus (README.md:687), no live-SingleStore test (README.md:679 to 687), and it is not wired into the stack (README.md:604), so "trust it as a black box" rests on fakes and 235 unit tests.

### 2. Table
Verdict key: S = SCRIPT, S+ = SCRIPT+, K = KEEP, Q = QUESTIONABLE.

| Functionality | Outsider's question | Script replacement | What the script loses | V |
|---|---|---|---|---|
| `vaultspeed plan` | why not `diff`? | none off the shelf (Flyway/sqitch have no "what would run") | needs ledger+catalog+rules pipeline; dry run is an `OverlayLedger` so later sources see earlier ones (`orchestrator.rs` test `preview_plans_later_sources_against_the_overlay`) | K |
| `deploy` | why not `unzip \| singlestore`? | ~15 lines bash | run-once by fingerprint, resume after interruption (ledger written per statement, `runner.rs:1080`), `halt-run` policy (`orchestrator.rs:1303`), partial-group handling | K |
| `deploy --preview/--offline/--explain/--sql-out` | why a mode? | `git diff` + a printed SQL list | nothing found beyond what the planner already gives; `--offline` is what the hub preview uses (`preview.rs:69`) | S+ |
| `--files` | why a filter? | `ls \| grep` in a loop | no-prefix-match, missing label is an error (`discovery.rs` test `requested_generations_must_exist_and_never_prefix_match`) | S |
| `ledger import` | why seed? | one-off script over `deployed/**.sql` | Latin-1 fallback, unqualified-key fix, re-run skips done (`import.rs` test `qualifies_unqualified_keys_decodes_latin1...`); one-time migration from the Python framework | S |
| `ledger stats` | why a command? | `SELECT outcome,count(*) ... GROUP BY` (1 line) | nothing found | S |
| `rules test` | why a command? | 20-line Python using the rule JSON | exactly the deploy pipeline (split, rewrite, classify), so what you test is what runs | S+ |
| `dags render` | why a command? | `diff` over a script's output | reuses the DAG pipeline unchanged; error per DAG, others still render | S+ |
| `history object / objects` | why not `duckdb -c`? | the SQL in README.md:526 to 540, 5 lines | nothing found; `--json` and golden output only (`process.rs:309`) | Q |
| Planner (policies, phasing) | why not Flyway checksum? | Flyway/sqitch run-once; no replaceable-by-definition | views/procedures re-run on changed definition; DROP+CREATE pairing; `stale` after rename-away/drop (`planner/tests.rs:200`, 14 tests) | K |
| Rebuild guard | why not a code review? | grep for `DROP TABLE` in rdv | refuses a rebuild that would destroy data, also via rename (`guard.rs:41`, test `planner/tests.rs:255`) | K |
| Downgrade guard | why? | compare generation numbers | `guard.rs:125`; only ordered real-run entries count | S+ |
| Executor | why not a loop? | 10 lines | USE-per-file, stop file on failed USE (`runner.rs:888`), dependants of a failed CREATE skipped | S+ |
| Error classifier (1060/1091/1050...) | why not `\|\| true`? | bash ignores all errors | codes count as "satisfied" only for the matching statement kind (`classifier.rs:31`) | K |
| Catalog probe | why look at information_schema? | one query | `vanished`, type-compatibility, `Contradicts` refuses (`probe.rs:211`) | K |
| SQL ledger table | why not `schema_migrations`? | Flyway history table | one table per server, no environment column (README.md:471 to 480): three environments on one server share it unless config differs. Sequence retry on 1062 (`sql.rs:324`) | S+ |
| JSONL ledger mirror | why a file too? | `git add` of a log | feeds offline preview from the branch; with DB backend it is written, never read (`engine.md` Ledger) | S+ |
| Fingerprints (`raw_fp`) | why not `sha256sum`? | `sha256sum` | comments/whitespace/quoting/case ignored, hint comments kept (`fingerprint.rs`, 5 tests); `raw_fp` stable when rules change (`pipeline.rs:171`) | K |
| Splitter/classifier | why not `;` split? | `split(';')` | routine bodies, `DELIMITER`/`SOURCE` rejected (`pipeline.rs:118`), rename keys, `USE` db resolution | K |
| Rewrite rules | why not `sed`? | `sed -E`, ~10 lines | Python-`re` translation, exclusions per match (`rule.rs:164`), `(?m)` | S+ |
| Zip/PML discovery, ordering | why not `ls \| sort -n`? | 5 lines | `113` before `1134`, equal ids by kind (`discovery.rs` tests) | S |
| Archive/lifecycle | why not `mv`? | `mv` | identical duplicate removed, conflicting archive errors (`lifecycle.rs:296`) | S |
| `deployed/` mirror | why a copy? | `cp` | documentation only, never state (README.md:222) | Q |
| DAG alteration (tree-sitter) | why not `sed`/libcst? | Python `libcst` ~60 lines | edits are idempotent, no regex on Python (`engine.md` DAGs); `ignores_indented_imports` (`import.rs:84`); unknown source fails (`outlets.rs`) | K |
| DAG naming/collision | why not `mv`? | bash | colliding target names publish nothing (`dag_stage.rs:172`) | S+ |
| DAG publish + `vdp-ssh` | why not `scp`/git-sync? | `rsync`/`scp` or Airflow git-sync, 5 lines | metadata before DAGs, temp+rename (`transport.rs:143`); strict host keys | S |
| Report sinks (console, JSON, CSV, JUnit, SQL) | why 5 formats? | `tee` + one JUnit template | `junit.rs`, `console.rs` (479 lines) wrap panels at 88 columns | S+ |
| DuckDB history | why next to ledger? | `jq` over JSONL | adds skipped/refused statements and lifespan across renames; ledger already computes lifespans (`domain/lifespan.rs:47`) | Q |
| Domain crate | why separate? | n/a | 109 uses by 5 crates, not a one-consumer crate; but `PhaseStrategy` has 1 impl, `CatalogProbe` 1 | S+ |
| `wiring.rs` | why one place? | n/a | CLI and hub preview plan identically (`engine.md`); 1104 lines for composition | S+ |
| `[vaultspeed]` settings | why 761 lines? | env file | unknown keys rejected, 3 edits per key | S+ |
| Secrets chain / Vault | why not env vars? | `.env` | AppRole per tier; Vault rarely used offline | S |
| Release: `build_release` | why not MR+merge? | `git checkout -b; git merge` loop, 15 lines | branch names regex, PML validation, `accept_losses` (`build.rs:220`), env-commit guard | S+ |
| Release: `merge_into_environment` | duplicates GitLab MR? | GitLab MR + protected branch | CI deploys on the message text (`settings.rs:257`); lowers-env warnings | S+ |
| `EnvironmentCommits` guard | why? | `git log main..ENV --first-parent` | `guard.rs:28`; enforces "nothing flows sideways" | S+ |
| `commit_files` / `reset_branch` | why not git? | `git commit` / `git push --force-with-lease` | skeleton-path guard on `main`; lists dropped commits | S |
| Leases on preview head | why? | `--force-with-lease` | `flows/mod.rs:116` `Stale` | S |
| Status / zips / Jira tickets | why? | script reading `Comment:` lines | `zips.rs` reads zip entries from git in memory | S+ |
| Cleanup overview / `delete_branches` | why? | `git branch -r --merged` + `git push --delete` | per-branch lease; main/env never deleted (`tests/cleanup.rs:404`) | S |
| Plan preview | needs hub | `plan --offline` | `preview.rs:69` | S+ |
| Exit codes, help tests | why test help? | none | `args.rs:555`, `config_reference.rs:239` pin docs to code | Q |

### 3. Tally (approximate, lines including tests, 27,816 total)
- KEEP: 12 rows, ~11,000 lines (~40%): planner, executor, ledger core, sql, domain, DAG transforms.
- SCRIPT+: 16 rows, ~8,000 lines (~29%): engine glue, config, wiring, CLI, reports, release core.
- SCRIPT: 9 rows, ~5,500 lines (~20%): ssh/publish, lifecycle, release git operations, clean-up.
- QUESTIONABLE: 4 rows, ~3,000 lines (~11%): history 1,185, mirrors, help and config-table tests (~820).

### 4. Black box and cost of ownership
- Inspectable without Rust: `plan --offline --explain`, `rules test`, `dags render` need no service; reports are JSON/CSV/JUnit; ledger is plain SQL (`CREATE ROWSTORE TABLE`, `sql.rs`) and JSONL; history opens in `duckdb`; exit codes 0/1/2 documented.
- A script can be patched on the spot; this cannot. The reverse: this refuses (guards, exit 1), a script would proceed.
- Lines per crate: vdp-vaultspeed 12,714 (103 tests), release 4,394 (20), cli 3,108 (28), domain 2,536 (31), sql 1,800 (27), dags 1,394 (8), history 1,185 (11), ssh 685 (7). Total 235 `#[test]`, about 8.5 per 1,000 lines. README says 184 (stale).
- Doc drift: README.md:686/695 says the release flows have no tests, but `tests/flows.rs` has 6 and `tests/cleanup.rs` 3.
- Cargo.lock: 304 packages, including `duckdb` (bundled C++), `tree-sitter`, and 8 sibling `vdp-rust-utils` crates (37,306 lines, not reviewed). `target/` 13 GB, debug binary 1.1 GB (README.md:55).
- Release management has no CLI; only the hub in another workspace (`CLAUDE.md`), so a script user cannot call the flows.
- Maintainers: rest of stack is Python/SQL/YAML; this needs Rust 1.96 plus a C++ toolchain.
- No live-DB, Vault, Airflow or GitLab test; no fixture zips; no golden comparison with the Python framework.

### 5. Arguments, failure modes
- For a rewrite: most of the 235 tests use fakes, never SingleStore, and it is unproven against real zips. A script has no worse evidence and is readable.
- Against: rename-aware staleness plus rebuild guard (`planner/tests.rs:200, 255`) is logic a script would not have written.
- Break first: (1) run-once across renames and the data-destroying rebuild guard; (2) DAG outlets injection into Python; (3) idempotency via error-code classification.
- Nobody would miss: DuckDB history, `deployed/` mirror, five report formats, help-text tests, trait seams with one implementation.

### 6. Not verified
- Not run: nothing was built or executed.
- Not read in depth: `orchestrator.rs`, `runner.rs`, `report/console.rs`, `status.rs`.
- Not seen: how much of the vdp-rust-utils (ADBC session, vdp-git) the logic leans on.
- Not checked: whether the Python original had the same bugs the Rust rules fix.
- Line shares are estimates.
