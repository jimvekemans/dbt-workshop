{#- On-run-end hook: one row per result of the run in the run logbook. `replace into` with the key (invocation_id, name):
    the live rows the model hooks wrote during the run (log_run_progress.sql, status `running` or `success`) become the
    complete rows in the same statement, so a reader sees either the live or the final rows of a run, never a gap. -#}
{% macro log_dbt_results(results) %}

    {%- if execute -%}

        {%- set table_identifier = api.Relation.create(
            database=env_var("DBT_DEPLOY_TARGET", "dev") ~ "_vdp_mgmt",
            identifier="dbt_run_results",
        ) %}

        {%- set parsed_results = parse_dbt_results(results) -%}

        {#- Two results with the same name (a singular test named like a model) would overwrite each other without a
            word under `replace`, where the old `insert` failed on the primary key. Fail just as loudly, before anything
            is written, so the live rows of the run stay as they are. -#}
        {%- set seen_names = [] -%}
        {%- set double_names = [] -%}
        {%- for parsed_result_dict in parsed_results -%}
            {%- if parsed_result_dict.get("name") in seen_names -%}
                {%- do double_names.append(parsed_result_dict.get("name")) -%}
            {%- else -%} {%- do seen_names.append(parsed_result_dict.get("name")) -%}
            {%- endif -%}
        {%- endfor -%}
        {%- if double_names | length > 0 -%}
            {{
                exceptions.raise_compiler_error(
                    "log_dbt_results: more than one result of this run is named "
                    ~ double_names
                    | join(", ")
                    ~ ". The run logbook keys its rows on (invocation_id, name), so nothing was written."
                    ~ " Give the test or model another name."
                )
            }}
        {%- endif -%}

        {%- if parsed_results | length > 0 -%}
            {% set insert_dbt_results_query -%}
                replace into {{ table_identifier }}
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
                        failures,
                        execution_time,
                        started_at,
                        completed_at,
                        rows_affected,
                        pre_hook,
                        post_hook,
                        compiled_code
                ) values
                    {%- for parsed_result_dict in parsed_results -%}
                        (
                            '{{ parsed_result_dict.get('invocation_id') }}',
                            '{{ parsed_result_dict.get('run_started_at') }}',
                            '{{ parsed_result_dict.get('unique_id') }}',
                            '{{ parsed_result_dict.get('file_path') }}',
                            '{{ parsed_result_dict.get('relation_name') }}',
                            '{{ parsed_result_dict.get('database_name') }}',
                            '{{ parsed_result_dict.get('name') }}',
                            '{{ parsed_result_dict.get('resource_type') }}',
                            '{{ parsed_result_dict.get('materialized') }}',
                            '{{ parsed_result_dict.get('status') }}',
                            '{{ parsed_result_dict.get('failures') }}',
                            '{{ parsed_result_dict.get('execution_time') }}',
                            '{{ parsed_result_dict.get('started_at') }}',
                            '{{ parsed_result_dict.get('completed_at') }}',
                            '{{ parsed_result_dict.get('rows_affected') }}',
                            '{{ parsed_result_dict.get('pre_hook') }}',
                            '{{ parsed_result_dict.get('post_hook') }}',
                            '{{ parsed_result_dict.get('compiled_code') }}'
                        ) {{- "," if not loop.last else "" -}}
                    {%- endfor -%}
            {%- endset -%}
            {%- do run_query(insert_dbt_results_query) -%}
        {%- endif -%}
    {%- endif -%}

    {{ return("") }}
{% endmacro %}
