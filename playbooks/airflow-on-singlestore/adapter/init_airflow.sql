-- Airflow's own databases (its metadata: DAG runs, task states, Variables, users), one per environment, and their owner.
-- Applied before the three Airflows start, by the compose service `workshop-airflow-db-init`, on every `make up`:
-- every statement can run again. Airflow creates its tables itself (`airflow db migrate` in its entrypoint, with the
-- table rules of infrastructure/airflow/config/singlestore_backend.py).
-- Two partitions: the smallest number this edition allows, and each partition preallocates its own log files.
CREATE DATABASE IF NOT EXISTS airflow_dev PARTITIONS 2;
CREATE DATABASE IF NOT EXISTS airflow_val PARTITIONS 2;
CREATE DATABASE IF NOT EXISTS airflow_prd PARTITIONS 2;

CREATE USER IF NOT EXISTS 'airflow'@'%' IDENTIFIED BY 'airflow_db_password';
GRANT ALL PRIVILEGES ON airflow_dev.* TO 'airflow'@'%';
GRANT ALL PRIVILEGES ON airflow_val.* TO 'airflow'@'%';
GRANT ALL PRIVILEGES ON airflow_prd.* TO 'airflow'@'%';

-- Airflow takes a named lock around its database migration (SELECT GET_LOCK(...), then RELEASE_LOCK(...)). SingleStore
-- has no such functions, so each Airflow database gets two stand-ins that always answer 1. They lock nothing: only the
-- entrypoint of an Airflow container migrates its database, once, before its services start.
DELIMITER //
USE airflow_dev //
CREATE OR REPLACE FUNCTION GET_LOCK(name TEXT, seconds INT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
CREATE OR REPLACE FUNCTION RELEASE_LOCK(name TEXT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
USE airflow_val //
CREATE OR REPLACE FUNCTION GET_LOCK(name TEXT, seconds INT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
CREATE OR REPLACE FUNCTION RELEASE_LOCK(name TEXT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
USE airflow_prd //
CREATE OR REPLACE FUNCTION GET_LOCK(name TEXT, seconds INT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
CREATE OR REPLACE FUNCTION RELEASE_LOCK(name TEXT) RETURNS INT AS
BEGIN
  RETURN 1;
END //
DELIMITER ;
