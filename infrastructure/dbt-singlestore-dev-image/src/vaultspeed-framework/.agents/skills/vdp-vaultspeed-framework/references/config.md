# Configuration: the full key tree

Two sections of the `vdp.toml` family belong to this workspace. Keys and defaults are those of the settings structs
(`#[serde(deny_unknown_fields, default)]`): an empty section is valid, an unknown key is an error (exit 2, the key is
named). This file is written once; `README.md` section 4 carries the same tables.

| Section | Struct | File | Read by |
|---|---|---|---|
| `[vaultspeed]` | `VaultspeedSettings` | `crates/vdp-vaultspeed/src/config/model.rs` | every `vaultspeed` command, and the hub of `release-ui` (plan previews) |
| `[vaultspeed_release]` | `VsReleaseSettings` | `crates/vdp-vaultspeed-release/src/settings.rs` | the hub's VaultSpeed side (`vdp-release-ui release serve`) |

Everything else (`[core]`, `[secrets]`, `[environments.*]`, `[release]`, `[jira]`) belongs to `vdp-rust-utils`;
`[release_hub]`, `[release_hub.vaultspeed]` (the extension's clone, origin, GitLab project, `enabled`) and `[notify]` belong to
`release-ui` (its skill's `references/config.md` and `references/vaultspeed-extension.md`). Layers and where a file is
found: `commands.md`.

Several defaults are names from the original deployment this code was cleaned from, kept because they are the defaults: the
`INTEL` ticket prefix, the `S2_dv_pool` pool, the `edw_*` databases, the `root_intermediate_*` CA file names (and source
names such as `refkader` in examples). Change them per site; they are not workshop names.

Changing a key means three edits: the struct field, its `Default` impl, and the tests in the same file
(`empty_section_gives_python_parity_defaults`) plus the identical `config-tables` marker blocks in
this file and `README.md` (enforced by `crates/vdp-vaultspeed-cli/tests/config_reference.rs`).

<!-- config-tables:start -->
**`[vaultspeed]`** (`VaultspeedSettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `project_dir` | path | `"."` | The framework checkout, relative to the current directory; `--framework-dir` / `$VDP_VAULTSPEED_DIR` override it. |
| `secrets_precedence` | array of strings | `["vault:vdp/airflow", "dotenv", "vault:vdp/{env}/vaultspeed-automation-framework", "env"]` | Secret sources, highest first: `vault:<path>`, `dotenv`, `env`. `{env}` is the lower-case canonical environment (`ldv`), `{env_short}` its short name (`dev`). Separate from `[secrets].precedence`, which the dbt modules use. |

**`[vaultspeed.paths]`** (`PathSettings`; relative to the checkout)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `vaultspeed_dir` | path | `"vaultspeed"` | Directory holding staging, deployed, airflow, ledger and logs. |
| `fmc_sources_file` | path | `"config/vaultspeed.json"` | The Python framework's source list; only `FMC_SOURCES[].SOURCE_NAME` is read; a missing file means no sources. |
| `dotenv_file` | path | `".devcontainer/.env"` | Local secrets (values literal: no `$` expansion); ignored when absent, an error when it exists but cannot be read. |
| `assets_dir` | path | `"assets"` | CA certificates (Vault and SingleStore); a CA file name is looked up as given (absolute, or present under the checkout), else here. |

**`[vaultspeed.planning]`** (`PlanningSettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `excluded_job_substrings` | array of strings | `["DDL_SCHEMAS", "DDL_INI", "DDL_CDC"]` | Jobs whose name contains one are never executed (decision `excluded`). |
| `excluded_path_substrings` | array of strings | `["/MIGR/"]` | Files whose path, with a leading `/`, contains one are never executed. |
| `standalone_drops` | string | `"skip"` | `"skip"` or `"execute"`: a DDL `DROP` that no `CREATE` follows. Skipping is the Python behaviour; executing would drop views nothing recreates. |
| `rdv_order_numbers` | array of integers | `[5]` | DDL order numbers forming the raw-vault phase, which runs last. Must not be empty. |
| `protected_rebuild_order_numbers` | array of integers | `[5]` | DDL order numbers whose existing tables are never dropped and re-created with a different definition (the planner refuses). Empty allows rebuilds. |
| `allow_downgrades` | bool | `false` | Let an older generation overwrite what a newer one deployed (deliberate rollbacks); off adds the downgrade guard. |
| `etl_layer_priority` | array of strings | `["DELTA_FIREWALL_LAYER", "BUSINESS_VAULT_LAYER"]` | ETL layers that run before all other ETL, in this order. |
| `catalog_probe` | bool | `true` | Ask `information_schema` before running once-only DDL the ledger does not settle, and for `vanished` objects. |
| `classify_errors` | bool | `true` | Accept "already exists" style database errors as proof for the matching statement kinds. |

**`[vaultspeed.failure]`** (`FailureSettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `pml` | string | `"halt-run"` | What a failing group does: `"continue"`, `"halt-source"` (skip the rest of the source) or `"halt-run"` (stop the run). |
| `ddl` | string | `"continue"` | Failure policy for DDL; a `COMP` generation uses the stricter of `ddl` and `etl`, `FMC` always continues. |
| `etl` | string | `"continue"` | Failure policy for ETL; as above. |
| `skip_dependents` | bool | `true` | Skip groups touching an object whose CREATE failed earlier in the same source. |
| `archive_on_failure` | bool | `false` | Archive a zip even when part of it failed (the Python behaviour); off keeps it staged so the next run retries only what did not run. |

**`[vaultspeed.snapshot]`** (`SnapshotSettings`; the `deployed/` mirror)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `ddl` | string | `"append"` | `"append"`, `"overwrite"` or `"disabled"`: how `deployed/DDL/<dir>/<JOB>.sql` is kept; the mirror is documentation, never state. |
| `etl` | string | `"overwrite"` | `"append"`, `"overwrite"` or `"disabled"`: how `deployed/ETL/<dir>/<JOB>.sql` is kept. |
| `pml` | string | `"overwrite"` | `"append"`, `"overwrite"` or `"disabled"`: how `deployed/PML/<dir>/<JOB>.sql` is kept. |

**`[vaultspeed.ledger]`** (`LedgerSettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `backend` | string | `"database"` | `"database"`: `schema.table` on the SingleStore server is the source of truth; `"jsonl"`: the JSONL file only. |
| `schema` | string | `"edw_meta"` | Database/schema holding the ledger table; identifiers are `[A-Za-z0-9_]` only; not per environment (give environments sharing a server separate `--config` files). |
| `table` | string | `"vsaf_ledger"` | Table name in `schema`; identifiers are `[A-Za-z0-9_]` only; created automatically if missing. |
| `mirror_jsonl` | bool | `true` | Also append every entry to `vaultspeed/ledger/<ENV>.jsonl` (written, never read, with the database backend). |

**`[vaultspeed.history]`** (`HistorySettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `enabled` | bool | `true` | Record every statement of an applying run in the local DuckDB file. |
| `path` | path | `".vdp/vaultspeed-history.duckdb"` | Relative to the checkout; do not commit it. |

**`[vaultspeed.dags]`** (`DagSettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `default_args` | array of `{ key, value }` tables | `[{ key = "email", value = ["person1@example.com", "person2@example.com", "person3@example.com", "person4@example.com", "person5@example.com", "person6@example.com", "person7@example.com", "person8@example.com"] }, { key = "email_on_failure", value = true }, { key = "email_on_retry", value = false }, { key = "pool", value = "S2_dv_pool" }]` | Entries ensured in each DAG's `default_args` dictionary (`[[vaultspeed.dags.default_args]]`). Setting the key replaces the whole list. Values need a Python literal form; keys must not be empty. |
| `mapping_outlet_prefixes` | array of strings | `["hub", "lnk", "lnd", "sat", "lks", "lds", "ref"]` | Mapping names with one of these prefixes get a SingleStore dataset outlet. |
| `publish_comp_dags` | bool | `false` | Also publish DAGs found in `COMP` zips (the Python framework published only `FMC`). |
| `remote_dags_dir` | string | `"/opt/apache_airflow/dags"` | Remote upload directory for rendered DAG `.py` files on the Airflow host. |
| `remote_meta_dir` | string | `"/opt/apache_airflow/vaultspeed_mtd"` | Remote upload directory for DAG metadata files (uploaded before DAGs). |
| `ssh_user` | string | `"airflow"` | SSH user for SFTP uploads (non-empty, must not start with `-`; no secret overrides it). |
| `ssh_port` | integer | `22` | Default SSH port; `AIRFLOW_URL`/`AIRFLOW_HOST` may carry `:port`, which wins. |
| `known_hosts` | path | not set | `known_hosts` file for strict host-key checking; the user's default when unset. |

**`[vaultspeed.environments.<ENV>]`** (`EnvironmentSettings`; one table per environment)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `singlestore_ca_certificate` | string | `LDV`, `ABT` and custom: `"root_intermediate_nonprod.cert"`; `CBT` and `PRD`: `"root_intermediate_prod.cert"` | CA file (see `paths.assets_dir`); a value means TLS with chain and host name verified, empty means no TLS. |
| `database` | string | `"edw_dv_rdv"` | The environment's database: the connection database, the ledger's default database for unqualified names, and the dataset zone in DAG URIs. |
| `singlestore_port` | integer | `3306` | SingleStore connection port (a `SINGLESTORE_PORT` secret is ignored). |
| `dataset_env` | string | `""` | Token in `vdp://<token>/<database>/<source>` dataset URIs; empty derives it from the SingleStore host (`rel1...` up to the next dot). |

**`[vaultspeed_release]`** (`VsReleaseSettings`)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `environments` | array of strings | `["LDV", "ABT", "CBT", "PRD"]` | Environment branches, lowest first. |
| `auto_environments` | array of strings | `["LDV"]` | Environments CI feeds itself: every zip branch is merged automatically. |
| `direct_merge_environments` | array of strings | `["LDV", "ABT"]` | Environments that may receive single zip branches (others only release branches). |
| `main` | string | `"main"` | The neutral skeleton branch. |
| `zip_prefix` | string | `"release/"` | Branches VaultSpeed's agent creates, one per zip; never written by the tools. |
| `release_prefix` | string | `"feature/"` | Release branches (`feature/2026_DROP25.1`). |
| `ticket_prefix` | string | `"INTEL"` | Jira project prefix read from the comment headers in zips. |
| `staging_dir` | string | `"vaultspeed/staging/release"` | Repository path where zip branches and environments stage release zips. |
| `pml_dir` | string | `"vaultspeed/staging/pre_model_input"` | Repository path holding staged PML scripts. |
| `archive_dir` | string | `"vaultspeed/deployed/archive"` | Repository path where deployed zips are archived. |
| `logs_dir` | string | `"vaultspeed/logs"` | Repository path where per-source `deploy_errors_*.csv` files are checked. |
| `skeleton_excluded` | array of strings | `["vaultspeed/staging/release/", "vaultspeed/staging/pre_model_input/", "vaultspeed/deployed/", "vaultspeed/airflow/", "vaultspeed/ledger/", "vaultspeed/logs/", "logs/"]` | Path prefixes a commit on `main` may never touch (normalized before checking). |
| `outdated_after` | integer | `200` | Spring cleaning: a zip branch is outdated when its zip number is this much or more below the newest generation's. |
<!-- config-tables:end -->

Built-in environments (`LDV`, `ABT`, `CBT`, `PRD`) are always present with their own defaults; a partial section keeps
the rest of that environment's defaults (a `CBT` section that sets only `database` keeps `CBT`'s certificate). Names go
through the same resolution as everywhere: `dev`, `val`, `prd` are the aliases of `LDV`, `ABT`, `PRD`, several
spellings of one environment merge key by key, the canonical spelling first and any alias after it, so an alias wins a
conflict whatever its case. Any other valid name is a custom environment, ordered after the built-ins.

Model and rules: `release-model.md`.
