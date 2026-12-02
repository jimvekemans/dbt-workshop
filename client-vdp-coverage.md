# Is it at the client? The `vdp` mark of every scenario and stage

The Workshop Studio marks every ordinary scenario and every flow stage with a `feature` with `vdp: as_is | partial |
missing`: is its idea in the client's real platform (vdp at VDAB) today, as the scenario shows it, partly, or not yet.
The room sees it as "Bij VDAB: zo in gebruik / deels / nog niet". This file is the evidence behind every mark (made
2026-12-02). How to write and keep the marks: the skill `workshop-studio-scenarios`, section 4c'.

## Sources

| Part of the client | Source | Notes |
|---|---|---|
| CI/CD (Jenkins shared library), base and developer images, the Python and Rust toolkits, docs deployment (Helm values) | full export `vdp2.tar.xz` (files dated 2026-11-23/24), folders `jenkins-vdab-dbt/`, `dbt-singlestore-base-image/`, `release-ui/vaultspeed-framework/vdp-rust-utils/`, `vdp-dbt-docs/` | `main` and `release/2026_DROP26` of the dbt project call this library (`dbtPipeline()`); `dev` points at its branch `feature/pipeline-union` since 2026-11-26. |
| dbt project and its Airflow DAGs | git export with history `dbt-vdp-airgap-2026-11-26.tar.xz`: `main` (= production, release 25), `release/2026_DROP26` (the next release), `dev` | The copy of the dbt project inside the full export (`release-ui/dbt-vdp/`) is the unmerged branch `feat/v2` (only 28 files fewer, nothing else different), not what runs. |

`main`, `feat/v2` and the full export have the same Airflow DAGs (`dbt_vdp.py` = nightly load, `dbt_release.py`,
`ai_triggers.py`), `selectors.yml`, `dbt-bouncer.yml`, pre-commit, `.vscode` and `.devcontainer`. `main` adds the
documentation front page and the reload helper macros; `release/2026_DROP26` adds `should_full_refresh` and
`set_severity_error_except`; `dev` adds `airflow/utils` (used by its new `dbt_release.py`) and fixes the bouncer typo.

Paths below: `J/` = `jenkins-vdab-dbt/`, `B/` = `dbt-singlestore-base-image/`, `P/` = the dbt project (branch named
where it matters), `D/` = `P/airflow/dags/`.

## Labels changed because the evidence contradicted them

| Scenario / stage | Was | Now | Evidence |
|---|---|---|---|
| `rehearsing-a-change` / `failed` | next | today (`as_is`) | `J/vars/dbtVerifyFeature.groovy:40-45`: `try { dbt build } finally { drop_nodes }`, comment "also after a failed build". |
| `docs-match-version` | next | today (`as_is`) | `J/vars/dbtBuild.groovy:99` and `J/vars/dbtPromote.groovy:101` call `dbtDocsPin` after every deploy; it sets the environment's docs site to the deployed version and fails when that docs image is missing (`J/vars/dbtDocsPin.groovy`). The docs are generated in the version's own image build (`P/dev.Dockerfile`). The 2026-11-26 report called this "probably today, confirm first". |
| `watch-the-night-live` | today | next (`missing`) | `P/dbt_project.yml` (main): only `on-run-end` hooks, no project-wide pre/post-hook; nothing writes a `running` row. |

Texts that leaned on the old labels were changed with them: two quiz impacts that began "Zo gaat het vandaag:", the
outcome and the closing `say` of the rehearsal flow, the badge of its code block 5.

## The marks

### Team

| Item | Mark | Evidence | What differs |
|---|---|---|---|
| `same-toolbox` | as_is | `P/.devcontainer/devcontainer.json:5` pinned `dbt-singlestore-base`; `B/requirements.txt` pins every package; `P/dev.Dockerfile:1` builds the package on the same base. | No separate developer image on top: the devcontainer uses the base image. |
| `own-workbench` | partial | `P/macros/core/generate_alias_name.sql`, `P/profiles.yml` (schema = the user); `P/macros/db_admin/cleanup_user_models.sql` is a manual `run-operation`; no housekeeping DAG in `D/`. | Own copies yes; their clean-up is manual, no weekly orphan search (the orphan drop runs at deploy, see `lingering`). |
| `house-rules` | as_is | `P/.pre-commit-config.yaml` (sqlfmt, `dbt parse`, dbt-bouncer); nothing in `J/`; `.vscode/settings.json` allows `--no-verify`. | Laptop only, not checked centrally, and a developer can skip it. The `str_to_date` rule has a typo on `main` and in the next release (fixed on `dev`). |
| `developers-toolbox` / `guard` | as_is | `B/vdp-python-utils/src/dbt_manager.py:884-929` refuses `build`/`run` without `--select`; alias in `B/Dockerfile:57`. | The older Python tool, not the rebuilt Rust `vdp` (in no client image). |
| `developers-toolbox` / `settings` | as_is | `P/profiles.yml:3-14` `env_var('SINGLESTORE_USER')` / `SINGLESTORE_PASS`. | Values come from `.devcontainer/.env`. |
| `developers-toolbox` / `vault` | partial | `B/vdp-python-utils/src/keyvault_manager.py` (AppRole) for pipelines; `P/.devcontainer/post_create.sh` writes the developer's password to `.env`. | Robots use the vault; developers keep a plain-text password. |
| `developers-toolbox` / `feed` | as_is | `B/vdp-python-utils/scripts/add_source.py`; launch config "Add source". | Python script, not `vdp sources add`. |
| `developers-toolbox` / `update` | as_is | `B/vdp-python-utils/scripts/update_source_files.py`; launch config "Rewrite all sources". | Python script, not `vdp sources rewrite`. |
| `developers-toolbox` / `buttons` | as_is | `P/.vscode/tasks.json`: "Build modified", "List modified", "Replicate CI pipeline locally". | None. |
| `developers-toolbox` / `rule` | missing | No test of the bouncer rules anywhere. | Nothing proves a rule refuses. |

### Changes

| Item | Mark | Evidence | What differs |
|---|---|---|---|
| `checked-before-merge` | partial | `J/src/dbt/Commands.groovy:64-65` `--empty ... --exclude-resource-type test`; `J/vars/dbtPipeline.groovy:31` routes merge requests there. | Private copy yes; no data, no data checks. |
| `only-what-changed` | as_is | `J/src/dbt/Commands.groovy:64` `state:modified+,+state:modified state:modified+1 ... --state artifacts --defer`; the state is compiled from the merge base (`J/vars/dbtVerifyFeature.groovy:20-30`). | Selects the changed tables and their direct dependants (the workshop's first round). |
| `rehearsing-a-change` / `shared` | partial | `P/profiles.yml` target `ci` = database `vdp_ci`; credentials from the development environment (`J/src/dbt/PipelineSecrets.groovy:40-45`, flow uses `ldv`). | Own test database yes; no own CI account. |
| `rehearsing-a-change` / `everything` | as_is | as `only-what-changed`. | None. |
| `rehearsing-a-change` / `alldata` | as_is | `J/src/dbt/Commands.groovy:64` `--empty`, same selector as the workshop. | None. |
| `rehearsing-a-change` / `nocleanup` | as_is | `J/src/dbt/Commands.groovy:69` `run-operation drop_nodes --target=ci`. | None. |
| `rehearsing-a-change` / `failed` | as_is | see "Labels changed". | A `finally` block instead of `after_script`. |
| `rehearsing-a-change` / `wrong` | missing | One build stage only (`J/vars/dbtVerifyFeature.groovy:37-46`). | No second round with data and checks. |

### Every night

| Item | Mark | Evidence | What differs |
|---|---|---|---|
| `one-clear-mail` | partial | `D/dbt_vdp.py:47-70` `email_on_non_manual_failure` as `on_failure_callback` of every task: subject, run id, log URL; manual runs skipped. | One short mail per failed task; no list of what failed and what did not run. |
| `redo-only-what-failed` | as_is | `D/dbt_vdp.py:250,274` `dbt retry` when `try_number > 1`. | A person clears the task; no automatic retries. |
| `rebuild-without-downtime` | partial | `main`: `P/macros/db_admin/reload_helpers.sql` (`reload_atomic_swap`), target `reload` in `P/profiles.yml`, `__new_` alias in `generate_alias_name.sql`; `D/dbt_release.py:356` `trigger_dbt_reload` defined, never called; no `dbt_reload` DAG on `main` or `dev` (`dev` has reload commands in `airflow/utils/dbt_command_utils.py`). | Building blocks present; nothing runs the swap end to end. |
| `rebuild-without-downtime` / `native` | partial | `feat/v2` (the branch the full export holds): `full_refresh_strategy: swap` with `chunks: 8` or `16` in 12 model files, e.g. `P/models/edw_dv_bdv/satc/satc_burger_hb/satc_burger_hb.yml:13-14`, with `chunk_where(...)` in the models; `git grep full_refresh_strategy` finds nothing on `main`, `dev` or `release/2026_DROP26`. Added 2026-12-02. | The engine's own chunked swap is configured on a work branch only, not in use. |
| `every-run-on-record` | as_is | `P/dbt_project.yml` `on-run-end` `log_dbt_results(results)`; `D/dbt_vdp.py` sets `LOG_RUN_RESULTS`; model `dbt_active_test_failures`. | None. |
| `watch-the-night-live` | missing | see "Labels changed". | The logbook is written only when the night ends. |
| `the-night-steered-from-airflow` / `list` | as_is | `D/dbt_vdp.py:232` `build --selector daily_load`; `P/selectors.yml:41-61`. | None. |
| `.../leave_out` | as_is | `D/dbt_vdp.py:260-272` Variable `disabled_dbt_models` to `--exclude`. | None. |
| `.../request` | partial | `tags: ["on-demand"]` on 4 models, excluded by `daily_load`; no on-demand DAG; a manual run of `dbt_vdp` takes any command. | Started by hand with a custom command. |
| `.../landed` | as_is | `D/dbt_vdp.py:91-98` `schedule=` the assets in Variable `dbt_dataset_dependencies`. | None. |
| `.../told` | partial | `D/dbt_vdp.py:449-472` asset events for mapped tables; `D/ai_triggers.py` DAGs call other systems. | Signals to systems, no mail to readers. |
| `.../failed` | as_is | `D/dbt_vdp.py:366` events only for `status == "success"`. | A separate "ready" signal to a scheduler runs under `none_failed_min_one_success` (not checked further). |
| `.../silence` | missing | No deadline, SLA or watcher in `D/`. | None. |
| `.../retry` | partial | The outlet task runs `all_done` after the build (`D/dbt_vdp.py:444-449`); not checked what a real clear-and-retry does; `ai_triggers.py` skips a second run on one day. | No reader mail; a retry may re-send the system signal. |

### The outside world (sources)

| Item | Mark | Evidence | What differs |
|---|---|---|---|
| `switchover-date` | partial | Per-environment dates in `P/dbt_project.yml` vars (`LDV`/`ABT`/`CBT`/`PRD`), read with `env_var("DBT_DEPLOY_TARGET")` in the models; no Airflow setting carries a date. | The day is in code; moving it takes a release. |
| `late-delivery` | missing | No `freshness`, `loaded_at_field` or `warn_after` in the project or the DAGs. | None. |
| `skip-one-table` | as_is | `D/dbt_vdp.py:260-277` Variable `disabled_dbt_models`. | A list in Airflow instead of a `.dbtignore`; dependants must be listed too. |
| `strict-where-it-matters` | partial | `release/2026_DROP26`: `P/macros/model_helpers/set_severity_error_except.sql` (warn in named environments via `DBT_DEPLOY_TARGET`), used by `P/tests/generic/primary_key.sql`; elsewhere `+severity: warn` default and literal `severity: error`. | One kind of check, from the next release on. |

### More environments and teams (releases)

| Item | Mark | Evidence | What differs |
|---|---|---|---|
| `numbered-versions` | as_is | `J/vars/dbtBuild.groovy:57-60,84-91`, `J/src/dbt/Versioning.groovy:148-161` (semver + git tag per build), `J/src/dbt/Images.groovy:61-74` (image per version). | Airflow follows a moving environment tag; the version is an image label. |
| `back-in-seconds` | missing | `J/vars/dbtPromote.groovy` copies what the source environment runs; no target version. | A rollback is a revert plus a new version. |
| `docs-match-version` | as_is | see "Labels changed". | None. |
| `docs-front-page` | partial | `main`: `P/models/overview.md` (`__overview__`) filled by `P/dev.Dockerfile` with release, build time and commit. | No counts of tables, checks, feeds or teams. |
| `one-team-not-ready` | partial | `release-ui/vaultspeed-framework/vdp-rust-utils/crates/vdp-release/src/flow.rs` cuts the release branch and reverts tickets, validated by a local `dbt compile` (`settings.rs:26`); `J/src/dbt/Router.groovy:43-46` does not verify a release branch. | No rehearsal on the release branch. |
| `production-waits` | as_is | `J/vars/dbtPipeline.groovy:39-46` only `daily-abt-sync` has a cron; `deploy-to-prd` is started by hand and gets the package the last test environment runs (`J/vars/dbtPromote.groovy:43,87`). | The last test environment waits for a person too; no separate approval step. |
| `from-change-to-package` / `number` | as_is | as `numbered-versions`. | Two merges close together can share one version. |
| `.../package` | as_is | `J/src/dbt/Commands.groovy:195-209`, `J/src/dbt/Images.groovy:61-74`. | Two images (package and docs). |
| `.../description` | as_is | `P/dev.Dockerfile` `tar -czf target.tar.gz target`; `J/src/dbt/Artifacts.groovy:23-33` uploads `dbt-vdp-artifacts-<version>.tar.gz`. | Artifactory. |
| `.../catalogue` | as_is | `P/dev.Dockerfile` `compile --target collibra`; `P/macros/core/generate_alias_name.sql` plain names for that target. | What reads the file was not checked. |
| `.../copy` | partial | `J/src/dbt/Artifacts.groovy:23-33,43-66` `dbt-vdp-artifacts-<env>.tar.gz`, overwritten by a promote; no version note. | Overwritten in place, no note. |

### Keeping the platform clean and safe

| Item | Mark | Evidence | What differs |
|---|---|---|---|
| `right-keys-only` | as_is | `J/src/dbt/PipelineSecrets.groovy:40-45` host, user and password per environment from its own Vault path; `D/dbt_vdp.py` per-environment secret. | Separation by credentials per environment; roles and grants are not in the exports. |
| `no-secret-fixes` | missing | No drift audit anywhere; `P/macros/db_admin/perform_database_maintenance.sql` drops orphans after the fact. | None. |
| `guards-inside-every-run` / `names` | as_is | `P/macros/core/generate_database_name.sql`, `generate_schema_name.sql`, `generate_alias_name.sql`. | Environments are separate servers, not prefixed databases. |
| `.../practice` | as_is | `P/macros/core/should_execute.sql:17-28`, called in the PIT hooks (`P/macros/pit/`). | None. |
| `.../lingering` | as_is | `J/vars/dbtBuild.groovy:93`, `J/vars/dbtPromote.groovy:99` (`dbtMaintenance`), `D/dbt_release.py:441-446`, `P/dev.Dockerfile`. | At every deploy and during the package build, not per load. |
| `.../written` | as_is | `P/dbt_project.yml` `on-run-end`; `D/dbt_vdp.py:221-224` `LOG_RUN_RESULTS`. | None. |
| `.../logbook` | partial | Gate is `LOG_RUN_RESULTS == 'TRUE' and target.name == 'run'`; no `should_log_results`, no `flags.EMPTY` check. | Only the scheduler's runs write; no dry-run guard. |
| `.../refresh` | partial | `release/2026_DROP26`: `P/macros/incremental/should_full_refresh.sql` (var `full_refresh_models`); `main`: per-table `full_refresh_pit_*` vars and `check_full_refresh_*` macros. | The named list comes with the next release; a global full refresh still rebuilds everything. |
