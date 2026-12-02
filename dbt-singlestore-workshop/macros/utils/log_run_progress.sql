{#- Live rows in the run logbook `<env>_vdp_mgmt.dbt_run_results`, so a running build can be watched table by table.
    Two project-wide hooks (dbt_project.yml): log_model_started (pre-hook) writes a row with status `running` when a
    model starts, log_model_finished (post-hook) turns that row into `success` once the model is built. When the run
    ends, the on-run-end hook (log_dbt_results) replaces these rows with the complete ones under the same key
    (invocation_id, name) and adds the checks and the failed and skipped tables: those have no hooks of their own, and a
    failed model never reaches its post-hook, so its row stays `running` until the run ends. A run that is killed keeps
    its rows: the tables that were busy stay `running` under that invocation.
    The values are written exactly as parse_dbt_results writes them for the same model (same relation, same
    invocation_id and run_started_at, name without prefix), so the final row lands on the live row.
    Each hook runs its own statement and renders to nothing: an empty hook sends nothing to the database, so a run
    without live rows costs no extra round trip. -#}
{#- True when this run writes live rows. Opt-in with LOG_RUN_PROGRESS=TRUE (only `dbt_build` of dbt_daily_load sets
    it), and only where the final rows follow: the same switches as the on-run-end hook (LOG_RUN_RESULTS, target `run`)
    and a real build (should_execute(): no --empty, no compile, ls or parse). should_execute() is stricter than the
    should_log_results() of the on-run-end hook, so every run that writes live rows also ends by replacing them. -#}
{% macro should_log_progress() %}
    {{
        return(
            env_var("LOG_RUN_PROGRESS", "") == "TRUE"
            and env_var("LOG_RUN_RESULTS", "") == "TRUE"
            and target.name == "run"
            and should_execute()
        )
    }}
{% endmacro %}

{#- Pre-hook: the model has started. `replace`: a model that starts a second time in the same invocation gets a fresh
    row instead of failing on the primary key. started_at is UTC, like the times dbt reports at the end. -#}
{% macro log_model_started() %}
    {%- if should_log_progress() -%}
        {%- set table = api.Relation.create(
            database=env_var("DBT_DEPLOY_TARGET", "dev") ~ "_vdp_mgmt",
            identifier="dbt_run_results",
        ) -%}
        {%- set started_query -%}
            replace into {{ table }}
                (
                    invocation_id,
                    run_started_at,
                    unique_id,
                    file_path,
                    relation_name,
                    database_name,
                    name,
                    resource_type,
                    materialized,
                    status,
                    started_at
                )
            values
                (
                    '{{ invocation_id }}',
                    '{{ run_started_at }}',
                    '{{ model.unique_id }}',
                    '{{ model.original_file_path }}',
                    '{{ (model.relation_name or "").replace("`", "") }}',
                    '{{ model.database }}',
                    '{{ model.name }}',
                    '{{ model.resource_type }}',
                    '{{ model.unrendered_config.get("materialized") }}',
                    'running',
                    utc_timestamp(6)
                )
        {%- endset -%}
        {%- do run_query(started_query) -%}
    {%- endif -%}
{% endmacro %}

{#- Post-hook: the model is built. Only a row that is still `running` changes, so this can never overwrite a final row
    of log_dbt_results. rows_affected stays NULL: a hook does not know it, and NULL keeps the live row out of the
    averages of dbt_table_performance until the final row replaces it. -#}
{% macro log_model_finished() %}
    {%- if should_log_progress() -%}
        {%- set table = api.Relation.create(
            database=env_var("DBT_DEPLOY_TARGET", "dev") ~ "_vdp_mgmt",
            identifier="dbt_run_results",
        ) -%}
        {%- set finished_query -%}
            update {{ table }}
            set
                status = 'success',
                completed_at = utc_timestamp(6),
                execution_time
                = timestampdiff(microsecond, started_at, utc_timestamp(6)) / 1000000
            where
                invocation_id = '{{ invocation_id }}'
                and name = '{{ model.name }}'
                and status = 'running'
        {%- endset -%}
        {%- do run_query(finished_query) -%}
    {%- endif -%}
{% endmacro %}
