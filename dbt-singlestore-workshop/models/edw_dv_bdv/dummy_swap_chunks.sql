{# Practice table for the engine's own chunked rebuild (full_refresh_strategy: swap, chunks: 4 in dummy_reload.yml):
   a full refresh loads it in 4 parts into a shadow table, runs its checks there and only then swaps it in. The same
   100,000 rows as dummy_reload_hkey_mod, which shows the Airflow route (dbt_reload). chunk_and() adds the filter of
   the current part on the key; an ordinary incremental run does not chunk and leaves it out. #}
{{ config(materialized="incremental") }}

with
    raw_data as (
        select
            seq :> integer as id,
            md5(concat('salt_', seq)) :> varchar(32) as hkey_record
        from {{ ref("ref_dummy_numbers") }}
        where seq <= 100000 {{ chunk_and("seq") }}
    )
select id, hkey_record
from raw_data
