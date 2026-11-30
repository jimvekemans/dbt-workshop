-- Small statements that show, one by one, what SingleStore answers to what MySQL accepts. Run them on the throwaway
-- SingleStore of ./start.sh:  docker exec -i ms_s2 singlestore -uroot -pThrowawayPwd1 --force < claims.sql
drop database if exists claims; create database claims partitions 2; use claims;
select '1 foreign key' t; create rowstore table p (id int primary key); create rowstore table c (id int primary key, p_id int, foreign key (p_id) references p (id) on delete cascade);
select '2 unique index afterwards' t; create rowstore table u (id int primary key, name varchar(20)); create unique index u_name on u (name);
select '2b unique index afterwards, with the shard key in it' t; create unique index u_id_name on u (id, name);
select '3 index on an expression' t; create index u_lower on u ((lower(name)));
select '4 plain index afterwards' t; create index u_name_plain on u (name); select 'plain index ok' r;
select '5 version' t; select @@version, @@memsql_version;
select '6 select for update skip locked' t; select * from u for update skip locked;
select '7 columnstore unique + update of unique column' t; create table cs (id int, name varchar(20), unique key (id) using hash, shard key (id), sort key ()); insert into cs values (1,'a'); update cs set id = 2 where id = 1;
drop database claims;
-- JSON: what Airflow sends for MySQL (found in the stack on `airflow tasks clear`, not fixed) and SingleStore's own form
create database if not exists claims partitions 2; use claims;
create rowstore table jt (id int primary key, j json); insert into jt values (1, '{"reference_type": "DagRunQueuedAtDeadline", "x": null}');
select '8 JSON_EXTRACT with a MySQL path' t; select JSON_EXTRACT(j, '$."reference_type"') from jt;
select '9 JSON_UNQUOTE' t; select JSON_UNQUOTE(j) from jt;
select '10 SingleStore: JSON_EXTRACT_STRING / ::$ (NULL for a JSON null and for a missing key)' t; select JSON_EXTRACT_STRING(j, 'reference_type'), j::$reference_type, JSON_EXTRACT_STRING(j, 'x') is null, JSON_EXTRACT_STRING(j, 'missing') is null from jt;
drop database claims;
