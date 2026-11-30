# Playbook: Airflow's own database on SingleStore

What was tried on 2026-11-30 to run the metadata database of the workshop's three Airflows in the SingleStore that is
already part of the stack, instead of in a separate MySQL container; how far it got, every difference found, and how to
pick it up again. The stack was put back on MySQL the same day: nothing of this is wired in. Everything needed to wire
it in again is in this folder.

**Where it stood when it stopped**

- Airflow 3.4.0 ran on SingleStore in the real stack: `airflow db migrate`, the API server, scheduler, DAG processor and
  triggerer, `make bootstrap` (CI deploy and the Workshop Studio's baseline), and 8 of the 10 Studio scenarios that
  drive Airflow.
- One thing was broken and not fixed: a retry of the failed part of a run (`airflow tasks clear`), see section 7.
- Not tested at all: signing in to Airflow through GitLab, anything that writes through the API or the UI (only `GET`
  endpoints were crawled), an Airflow upgrade on existing tables, the `reference` table kind inside the stack.
- It is not a combination Airflow supports. Airflow supports PostgreSQL, MySQL and SQLite; SingleStore speaks the
  MySQL protocol but is not MySQL. Each of the 15 differences below is something a future Airflow release can add to.

| In this folder | What it is |
|---|---|
| `PLAYBOOK.md` | this file |
| `adapter/singlestore_backend.py` | the adapter: table rules and statement rewrites, registered with SQLAlchemy |
| `adapter/airflow_local_settings.py` | the two lines that load it into every Airflow process |
| `adapter/test_singlestore_backend.py` | 19 tests of the adapter (standard `unittest`, run in the Airflow image) |
| `adapter/init_airflow.sql` | the databases `airflow_dev/val/prd`, the user `airflow`, the two lock stand-ins |
| `stack.patch` | the changes to the stack that wire it in (compose, image, Studio, overview, Makefile, bootstrap, docs) |
| `harness/` | a throwaway SingleStore, smoke DAGs, an API crawler and a replay script: the loop that found the differences |

## 1. Versions

| Part | Version |
|---|---|
| Airflow | 3.4.0 (`apache/airflow:slim-3.4.0-python3.14`), FAB auth manager provider 3.11.1 |
| SQLAlchemy / Alembic / driver | 2.0.55 / 1.20.1 / mysqlclient 2.3.2 (`mysql+mysqldb://`) |
| SingleStore | `ghcr.io/singlestore-labs/singlestoredb-dev:0.2.92`: engine 10.10.0, one aggregator and one leaf, reports itself as MySQL `5.7.32` |
| Edition limits met | at most 2 partitions per database, and 1 is refused ("not an allowed value") |

Every statement below was observed with these versions. Check the list again after any upgrade of either side.

## 2. How the adapter works

Airflow imports a module named `airflow_local_settings` when it starts, from `$AIRFLOW_HOME/config` (on its path by
default). That is the hook: `adapter/airflow_local_settings.py` imports `singlestore_backend`, in every process (the
CLI, the four services, each task's supervisor).

`singlestore_backend.py` changes what SQLAlchemy writes for the dialect `mysql`, in two ways:

- `@compiles(<construct>, "mysql")` for `CreateTable`, `CreateIndex`, `AddConstraint`, `DropConstraint`,
  `PrimaryKeyConstraint`, `UniqueConstraint`, `ForeignKeyConstraint`, `CheckConstraint`, `Delete`, `BinaryExpression`,
  `Exists`, `ReleaseSavepointClause`;
- one replaced method, `MySQLCompiler.for_update_clause`.

Why at this level and not by editing SQL text when it is sent: the compiled statement is cached and has the right
parameters, the async engine of the API server goes through the same compiler, and a construct can be recognised by
what it is (an `EXISTS` on a certain table) and not by how its text happens to look. What cannot be reached this way are
statements Airflow writes as plain text (`text("select GET_LOCK(...)")`): those were solved in the database
(`init_airflow.sql`). A `before_cursor_execute` listener on `Engine` with `retval=True` is the fallback for any future
plain-text statement.

The switch is the environment variable `AIRFLOW_SINGLESTORE_TABLES`: `sharded` (default), `reference`, or `off` (the
adapter is not loaded: for a real MySQL). It only matters when the tables are created.

## 3. The differences, one by one

The number is SingleStore's error code. `harness/claims.sql` reproduces most of them in isolation.

| # | Airflow sends | SingleStore answers | What the adapter does | What is given up |
|---|---|---|---|---|
| 1 | a table with a primary key `id` and other unique keys | 1744 / 1895: a unique key must contain all columns of the shard key | the shard key becomes columns the unique keys share (section 4) | on 28 of the 70 tables `id` is an index, not a unique key; on 5 tables one unique key is an index |
| 2 | `FOREIGN KEY ... ON DELETE CASCADE` or `SET NULL` | 1706: not supported | foreign keys are left out | the database deletes nothing "on cascade": deleting a DAG run can leave rows of its tasks behind |
| 3 | `CHECK (...)` | 1706: check constraints not supported | left out | the database does not check those values |
| 4 | `DEFAULT (UNHEX('00..'))` | 1064: syntax | written as the constant `0x00..` | nothing |
| 5 | `CREATE UNIQUE INDEX` after the table exists | 1749: cannot be done online | unique indexes are written inside `CREATE TABLE`, the later `CREATE INDEX` becomes `SELECT 1` | nothing |
| 6 | an index on `lower(username)` | 1064: syntax | left out | user names that differ only in capitals are two users |
| 7 | `DELETE FROM a USING a, b WHERE ...` | 1064: syntax | `DELETE a FROM a, b WHERE ...` | nothing |
| 8 | `(a, b) IN (SELECT x, y ...)` | 1064: syntax | `EXISTS (SELECT 1 FROM (...) t WHERE t.x = a AND t.y = b)` | `NOT IN` becomes `NOT EXISTS`: differs when a value is NULL |
| 9 | `SAVEPOINT`, `ROLLBACK TO SAVEPOINT`, `RELEASE SAVEPOINT` | the first two are accepted and do nothing; the third fails with 1305 ("does not exist") | `RELEASE SAVEPOINT` becomes `SELECT 1` | a nested transaction (`session.begin_nested()`) is not rolled back on its own; what it wrote stays in the surrounding transaction |
| 10 | `SELECT ... JOIN ... FOR UPDATE` | 1706: distributed joins running with FOR UPDATE | the row lock is dropped when the SELECT has more than one table | those rows are not locked while Airflow works on them |
| 11 | `UPDATE task_instance SET region_index = ...` | 2294: a shard key column cannot be updated | columns Airflow updates stay out of the shard key (`VOLATILE`) | renaming a pool, a Variable or a connection fails: its name is the shard key (not tested, follows from the rule) |
| 12 | a subquery on `dynamic_region` that depends on the row: the map index of a task | 1713 in `ORDER BY` ("correlated subselect in ORDER BY") and inside another subquery ("unsupported nested scalar subselects"); 1749 where the two tables are sharded differently | the `EXISTS` becomes "the row has a region" (`region_id != <no region>`) | mapped task groups and loops (new in 3.4) get wrong map indexes; `.expand()` on a task is right |
| 13 | `SELECT GET_LOCK(...)` and `RELEASE_LOCK(...)` around a migration | 1128: function not defined | two functions in each Airflow database that answer 1 (`init_airflow.sql`) | no lock: only the entrypoint migrates, once |
| 14 | `SELECT ... FOR UPDATE SKIP LOCKED` (scheduler) | 1064: syntax | nothing to do: SQLAlchemy sees server version 5.7 and Airflow's `with_row_locks` then leaves row locks out | run one scheduler per database |
| 15 | `JSON_UNQUOTE(JSON_EXTRACT(column, '$."key"'))` | 1706 (`JSON_EXTRACT` not supported, "use JSON_EXTRACT_JSON") and 1128 (`JSON_UNQUOTE` not defined) | **nothing yet** (section 7) | `airflow tasks clear` fails, so a retry does not work |

Notes on single rows:

- **1, 5.** The first error of a plain `airflow db migrate` is 1744 on `connection_test_request`. Fixing only that
  leads to the next table; all rows 1 to 6 are needed before the 73 tables exist.
- **9.** This is the quietest difference: `ROLLBACK TO SAVEPOINT` returns success and rolls nothing back. Airflow
  uses `begin_nested()` in several places (the CLI's `dags trigger` is where it showed). A statement that fails by
  itself leaves nothing behind, so the common "try the insert, on a duplicate carry on" pattern still works.
- **12.** The expression comes from `airflow/models/task_coordinates.py` (`mapped_region_expression`,
  `public_map_index_expression`) and `airflow/models/dynamic_region.py` (`public_region_filter`, `_filter_producers`,
  `select_loop_producer_ids`). It is in the path of every XCom read and of the task-instance lists of the UI, so it
  cannot be left alone. A task expanded with `.expand()` gets one row in `dynamic_region` and its task instances carry
  that region id, which is why "has a region" is the right answer for it.
- **13.** It only shows on the *second* start of a container: the first `airflow db migrate` on an empty database
  takes another path (create everything from the models, stamp the version) and never asks for the lock. Always
  test a restart.
- **14.** Not verified beyond reading `airflow/utils/sqlalchemy.py` (`with_row_locks` returns the query unchanged when
  the dialect has no `supports_for_update_of`).

Seen and avoided rather than worked around:

- **Reference tables next to sharded tables.** A `SELECT` that reads a reference table on a leaf inside a
  multi-statement transaction is refused (1749), and so is a `DELETE` from a reference table with a subquery on a
  sharded table ("Multi-table UPDATE/DELETE with a reference table as target table", 1706). The first version of the
  adapter made reference tables only of the five tables with unrelated unique keys; the DAG processor failed at once
  on `asset_active`. Use one kind for all tables.
- **Columnstore** (the default table type): no row locks, and a column of a unique key cannot be updated. All tables
  are created as `ROWSTORE`.

## 4. The shard key rule

The owner's instruction was: every unique key of every Airflow table must contain the shard key. `Plan` in the adapter
decides per table, from the table's own keys, with no list of table names:

1. The shard key is made of columns that the unique keys of the table have in common. 41 of the 70 tables have only a
   primary key, or keys that overlap: nothing changes for them.
2. Where `id` shares no column with the other unique keys (`dag_run`: `id`, `(dag_id, run_id)`,
   `(dag_id, logical_date)`), the other keys decide (shard key `dag_id`) and `id` becomes a plain index. It stays unique
   by how it is made: an auto-increment number or a generated UUID. 28 tables.
3. Where the other keys share no column either, the first one stays unique and the rest become plain indexes. "First"
   is fixed: keys without empty-able columns before the others, then by the position of their first column in the
   table. 5 tables: `ab_user` and `ab_register_user` (the e-mail address is no longer unique), `asset_active` (the
   URI), `connection_test_request` (the active connection) and `dynamic_region` (the slot key).
4. A column Airflow updates is never part of the shard key (`VOLATILE`: `region_index`, `region_id`, `map_index`,
   `try_number`, `working_set`), and a column that cannot be empty is preferred. The shard key only has to be *part*
   of what the unique keys share. `task_instance` ends up on `(task_id, dag_id, run_id)`.

`AirflowSchemaTests` in the test file holds the rule against every table and pins the list of the five keys given up,
so an Airflow upgrade that adds a table with unrelated unique keys fails a test instead of passing silently.

**The alternative, `reference`.** Every table as a reference table has no shard key at all: every primary key and
unique key stays as Airflow defines it, rows 1 and 11 of the table do not apply, and every statement runs on the
aggregator alone. It passed the same smoke DAGs and API crawl as `sharded`. It was not run in the stack. It is the
safer choice for whoever cares more about Airflow's own guarantees than about the shard key rule.

## 5. Wiring it into the stack

`stack.patch` holds all of it and applied cleanly to the tree it was made from (`git apply --check` passed on
2026-11-30). On a later tree, apply by hand what it shows:

1. Copy `adapter/airflow_local_settings.py` and `adapter/singlestore_backend.py` to `infrastructure/airflow/config/`,
   `adapter/test_singlestore_backend.py` to `infrastructure/airflow/tests/`, `adapter/init_airflow.sql` to
   `infrastructure/singlestore/`. Delete `infrastructure/airflow/mysql/`.
2. `infrastructure/airflow/Dockerfile`: one `COPY` of the two config files to `/opt/airflow/config/`.
3. `infrastructure/compose/docker-compose.yml`: remove the service `mysql` and the volume `mysql_data`; add the one-shot
   `workshop-airflow-db-init` (the SingleStore image with `entrypoint: ["/bin/sh", "-c"]`, running its client on
   `/init_airflow.sql`, after `singlestore` is healthy); let the three Airflows wait for it
   (`service_completed_successfully`) and connect to
   `mysql+mysqldb://airflow:airflow_db_password@singlestore:3306/airflow_<env>?charset=utf8mb4`; add
   `AIRFLOW_SINGLESTORE_TABLES` to the shared Airflow environment; remove `MYSQL_HOST` from the Studio.
4. Workshop Studio: `clients.airflow_query` connects to `settings.s2_host` as `airflow`, with the password it already
   parses from the `CREATE USER` statements in `infrastructure/singlestore/` (`config.py` loses `mysql_host`).
5. Overview: remove the MySQL entry from `services.json`.
6. `Makefile`, target `test`: run the adapter's tests in the Airflow image when it exists.
7. `infrastructure/manager/bootstrap_stack.py`, `restart_airflow_and_docs`: add `--no-build` (section 8).
8. Start: `make up`, then `make bootstrap`. The Airflows start empty: no run history, no Variables, no users. The
   bootstrap's pipeline sets `dbt_image_tag` in development and the Studio's reset does it for validation and
   production. Stop and keep the old `workshop-mysql` container until the result is accepted.

Each Airflow start logs one line per table it creates (`SingleStore: dag_run as shard key (dag_id), id as index`).

## 6. How the differences were found: the loop

Nothing in `harness/` touches the workshop stack. It needs Docker and the image `workshop-airflow:latest` (the image
does not have to contain the adapter: `mig.sh` mounts `../adapter` over `/opt/airflow/config`).

```bash
cd playbooks/airflow-on-singlestore/harness
./start.sh                                   # throwaway SingleStore `ms_s2` on its own network, no published port
./loop.sh                                    # fresh database, 4 Airflow components, the smoke DAGs, a summary
CRAWL=1 ./loop.sh                            # the same, then every GET endpoint of the API
TABLES=reference CRAWL=1 ./loop.sh           # the other table kind
./mig.sh 'python /work/replay.py'            # SingleStore's answer to each statement the API server failed on
docker exec -i ms_s2 singlestore -uroot -pThrowawayPwd1 --force < claims.sql    # the differences in isolation
./stop.sh
```

The adapter's own tests need no database (from the repository root):

```bash
docker run --rm --entrypoint python -v "$PWD/playbooks/airflow-on-singlestore/adapter:/w:ro" -w /tmp -e PYTHONPATH=/w -e PYTHONDONTWRITEBYTECODE=1 -e AIRFLOW__LOGGING__LOGGING_LEVEL=WARNING -e AIRFLOW__CORE__AUTH_MANAGER=airflow.providers.fab.auth_manager.fab_auth_manager.FabAuthManager workshop-airflow:latest -W ignore -m unittest discover -s /w
```

One round of `loop.sh` takes 3 to 5 minutes. What each part is for:

- `dags/s2_smoke.py`: a producer DAG (mapped tasks, a task that fails once and is retried, a deferred sensor, a
  Variable, an asset event with `extra`), a consumer DAG started by that asset, a DAG whose task fails and is followed
  by a `one_failed` task, and a DAG whose run ends as failed. Expected end: `success`, `success`, `success`, `failed`.
- `run_services.sh` (inside the container): `airflow db migrate` twice, the four components, the DAG runs, a
  `tasks clear` of the failed run, the crawl, then counts of database errors per log.
- `crawl.py`: reads `/openapi.json`, calls every `GET` path of the public and UI API with ids of the smoke DAGs, lists
  the 5xx. 90 calls; 404 is normal (most ids are made up).
- `replay.py`: the API server answers a database error with "statement hidden" and logs the statement but **not**
  SingleStore's message. This script takes the statements from the log, puts dummy values in and runs them again to
  get the message.
- `loop.sh`: the summary. Zero distinct database errors, zero 500s and the four expected run states is the pass mark.
- `claims.sql`, `shapes.sql`: the small statements used to learn what SingleStore accepts.

The order that worked: make `airflow db migrate` pass; run the components and read the first failing statement of
each log; fix one construct; run again. Then the crawl; then the real stack; then the Studio scenarios.

In the real stack the check was `make bootstrap` and then
`python3 .agents/skills/workshop-studio-scenarios/scripts/run_scenario.py one-clear-mail redo-only-what-failed
skip-one-table every-run-on-record no-secret-fixes strict-where-it-matters late-delivery switchover-date
rebuild-without-downtime the-night-steered-from-airflow --cleanup` (the ten scenarios with an `airflow.*` action).
Result: every step good except the two `retry` steps (`redo-only-what-failed`, `the-night-steered-from-airflow`).
Database errors in a running Airflow: `docker logs workshop-airflow-dev 2>&1 | grep -E
"OperationalError|ProgrammingError|is not supported|status_code=500"`.

## 7. What is left, in the order to do it

1. **JSON access (row 15), the one known failure.** `airflow tasks clear` runs a query on `deadline` joined to
   `deadline_alert` with `DeadlineAlertModel.reference["reference_type"].as_string()`
   (`airflow/models/taskinstance.py`, near line 287; `Deadline.prune_deadlines` in `airflow/models/deadline.py`).
   SQLAlchemy's MySQL compiler writes that as
   `CASE JSON_EXTRACT(col, '$."key"') WHEN 'null' THEN NULL ELSE JSON_UNQUOTE(JSON_EXTRACT(col, '$."key"')) END`.
   SingleStore's own form is `JSON_EXTRACT_STRING(col, 'key')` or `col::$key`; both give NULL for a JSON null and for
   a missing key (checked, `claims.sql` 8 to 10). Sketch, **not written or tested**: replace
   `MySQLCompiler.visit_json_getitem_op_binary` and `visit_json_path_getitem_op_binary` so that they write
   `JSON_EXTRACT_STRING` / `JSON_EXTRACT_DOUBLE` / `JSON_EXTRACT_JSON` by the type asked for, with the key taken from
   `binary.right.value` (a path of several keys becomes several arguments). The smoke DAGs do **not** reproduce it
   (their `tasks clear` passes); the stack does:
   `docker exec workshop-airflow-dev airflow tasks clear dbt_daily_load -f -y -s <today> -e <today>`. Find out first
   which runs make Airflow send that query and add such a run to `s2_smoke.py`. Then search Airflow for other JSON
   reads (`grep -rn "as_string()\|as_integer()\|\.op('->" airflow/`).
2. **Sign in through GitLab.** Never tried. It inserts into `ab_user` and `ab_user_role`; the role and permission
   tables were filled without errors at start.
3. **Writes through the API.** The crawl only reads. Add `POST`, `PATCH` and `DELETE` calls: trigger and delete a DAG
   run, clear and mark task instances, set and delete a Variable, pause a DAG, create and rename a pool and a
   connection (row 11 predicts the renames fail).
4. **No cascades (row 2).** Decide what deletes rows of children: list the foreign keys with `ON DELETE CASCADE` (the
   models have about 60 foreign keys), and either delete children explicitly in a `before_flush` listener or run a
   periodic clean-up. Check `airflow db clean` and deleting a DAG.
5. **Upgrades.** Only the path "empty database, create everything from the models" was run. An Airflow upgrade runs
   Alembic migrations (`ALTER TABLE`, new unique keys, batch operations) through none of these rules except
   `AddConstraint`, `DropConstraint` and `CreateIndex`. Expect row 5 again. Simplest policy: drop the three databases
   on an Airflow upgrade and let them be created new (history is lost).
6. **Savepoints and locks (rows 9, 10, 14).** Fine for one scheduler and one API server per database. Before more
   than one of either: find every `begin_nested()` and every `with_for_update()` and decide per place.
7. **Mapped task groups and loops (row 12).** To support them the lookup has to become a join in the statement that
   contains it, or the answer has to be stored on `task_instance`. Neither was tried. What was tried and does not
   help: rewriting the `EXISTS` as an `IN` on one concatenated column (still 1713 in `ORDER BY`), ordering by the
   alias of the select-list expression (still 1713), a database with one partition (refused by this edition).
8. **`reference` in the stack**, and a decision between the two kinds.
9. **Settings that differed between the tests and the stack.** The stack sets `data_conversion_compatibility_level =
   '6.0'` and memory limits globally (`init_global.sql`); the throwaway used the image's defaults (`8.0`). The stack
   ran fine with `6.0`. The table default collation was `utf8mb4_bin` (MySQL was created with `utf8mb4_unicode_ci`):
   comparisons are case-sensitive, as on PostgreSQL.
10. **Load.** Rowstore tables live in memory. Nobody measured them; the workshop's data is small.

## 8. Things that cost time

- **zsh does not split `$VAR` into words.** `C="docker compose ..."; $C build` runs nothing useful. Write the
  command out, or use `$=VAR`.
- **`chmod` on a mounted log folder fails** for the container's user; make the folder world-writable on the host.
- **The crawl must skip sign-out.** Calling it revokes the token (table `revoked_token`) and every later call is 403.
- **SQLAlchemy objects.** Columns of ORM models carry annotated copies of their table: compare tables by name, not
  with `is`. `select.get_final_froms()` of a correlated subquery still lists the outer table; what the subquery
  *selects* tells which table it reads. A compiler hook that should produce nothing returns `None` inside
  `CREATE TABLE` and `SELECT 1` as a statement of its own.
- **The first `airflow db migrate` proves little** (row 13). Start twice.
- **The bootstrap rebuilt the Airflow image inside the manager**, three times at once with the classic builder, and
  failed with "image already exists" as soon as the Airflow Dockerfile had changed. `--no-build` in
  `restart_airflow_and_docs` fixes it and is right on its own; it was taken out again with the rest of the rollback.
- **The built-in browser cannot finish the GitLab sign-in**: the page is on `gitlab.local`, not on localhost.
- **A personal SingleStore container named `singlestore` runs on this machine.** The harness uses `ms_s2` on its own
  network and never the name `singlestore` as a container.

## 9. The rollback of 2026-11-30

Done on the owner's request, after the playbook was written:

- the stack files went back to their state before the attempt (the versions bumped earlier that day stayed);
  `infrastructure/airflow/config/`, `tests/`, `README.md` and `infrastructure/singlestore/init_airflow.sql` moved here;
- the ten recordings the live runs had rewritten were restored from git;
- the three Airflows were started again on the kept `workshop-mysql` container and its volume, so their history,
  Variables and users are those from before the attempt;
- the databases `airflow_dev`, `airflow_val`, `airflow_prd` and the user `airflow` were dropped from
  `workshop-singlestore`, and the container `workshop-airflow-db-init` and the throwaway `ms_s2` were removed.
