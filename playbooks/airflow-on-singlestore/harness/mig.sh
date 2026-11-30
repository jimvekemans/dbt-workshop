#!/bin/sh
# Run one shell command in the Airflow image against the throwaway SingleStore (./start.sh), with the adapter of
# ../adapter mounted where Airflow looks for it. The image itself does not have to contain the adapter.
#   usage: [RESET=1] [TABLES=sharded|reference|off] ./mig.sh '<command>'
#   RESET=1   drop and re-create the database airflow_test first (with the two lock stand-ins)
#   TABLES    how the adapter makes the tables (AIRFLOW_SINGLESTORE_TABLES)
D="$(cd "$(dirname "$0")" && pwd)"
LOGS="${LOGS:-$D/logs}"
IMAGE="${AIRFLOW_IMAGE:-workshop-airflow:latest}"
mkdir -p "$LOGS" && chmod 777 "$LOGS" 2>/dev/null
if [ "${RESET:-0}" = 1 ]; then
  docker exec ms_s2 singlestore -uroot -pThrowawayPwd1 \
    -e "drop database if exists airflow_test; create database airflow_test partitions 2" 2>/dev/null
  docker exec -i ms_s2 singlestore -uroot -pThrowawayPwd1 < "$D/lock.sql" 2>/dev/null
fi
docker run --rm --network ms_test_net --entrypoint bash \
  -v "$D/../adapter:/opt/airflow/config:ro" -v "$D:/work:ro" -v "$LOGS:/tmp/logs" \
  -e AIRFLOW__CORE__LOAD_EXAMPLES=false -e AIRFLOW_SINGLESTORE_TABLES="${TABLES:-sharded}" \
  -e AIRFLOW__CORE__AUTH_MANAGER=airflow.providers.fab.auth_manager.fab_auth_manager.FabAuthManager \
  -e AIRFLOW__CORE__FERNET_KEY="cejtyZZF5JHUBwJP9mcWsBojOAz45Tz6VVX965dYBj0=" \
  -e "AIRFLOW__DATABASE__SQL_ALCHEMY_CONN=mysql+mysqldb://root:ThrowawayPwd1@ms_s2:3306/airflow_test?charset=utf8mb4" \
  "$IMAGE" -c "$1"
