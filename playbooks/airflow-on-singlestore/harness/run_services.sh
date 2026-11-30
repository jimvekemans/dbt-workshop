#!/bin/bash
# Runs inside the Airflow image (started by loop.sh through mig.sh): all four components, the smoke DAGs of dags/,
# optionally the API crawl (CRAWL=1); prints the run states and the database errors found in the logs.
export AIRFLOW__CORE__EXECUTION_API_SERVER_URL=http://localhost:8080/execution/
export AIRFLOW__CORE__EXECUTOR=LocalExecutor AIRFLOW__SCHEDULER__MIN_FILE_PROCESS_INTERVAL=10
export AIRFLOW__API_AUTH__JWT_SECRET="CAjI8VsdQiTXWYbPOM5Bz3d1vtdnZ2TDVuujXUew-bo="
export AIRFLOW__CORE__DAGS_FOLDER=/work/dags AIRFLOW__DAG_PROCESSOR__REFRESH_INTERVAL=10
mkdir -p /tmp/logs
airflow db migrate > /tmp/logs/migrate.log 2>&1 || { tail -30 /tmp/logs/migrate.log; exit 1; }
# a second time, as on every restart of a container: this path takes Airflow's migration lock (GET_LOCK)
airflow db migrate > /tmp/logs/migrate-again.log 2>&1 || { echo "the second 'airflow db migrate' failed:"; tail -5 /tmp/logs/migrate-again.log; }
if [ -n "$CRAWL" ]; then   # the same API, signed in as admin without a login page
  AIRFLOW__CORE__AUTH_MANAGER=airflow.api_fastapi.auth.managers.simple.simple_auth_manager.SimpleAuthManager \
  AIRFLOW__CORE__SIMPLE_AUTH_MANAGER_ALL_ADMINS=True airflow api-server --port 8080 > /tmp/logs/api-server.log 2>&1 &
else
  airflow api-server --port 8080 > /tmp/logs/api-server.log 2>&1 &
fi
for c in scheduler dag-processor triggerer; do
  airflow $c > "/tmp/logs/$c.log" 2>&1 &
done
for i in $(seq 1 40); do airflow dags list 2>/dev/null | grep -q smoke_consumer && break; sleep 3; done
airflow dags list 2>/dev/null | grep smoke | cut -c1-60
for d in smoke_producer smoke_consumer smoke_failing smoke_failed_run; do airflow dags unpause $d >> /tmp/logs/cli.log 2>&1; done
for d in smoke_producer smoke_failing smoke_failed_run; do airflow dags trigger $d >> /tmp/logs/cli.log 2>&1; done
for i in $(seq 1 ${WAIT:-50}); do
  s=$(airflow dags list-runs smoke_consumer -o plain 2>/dev/null | grep -c success)
  f=$(airflow dags list-runs smoke_failed_run -o plain 2>/dev/null | grep -c failed)
  g=$(airflow dags list-runs smoke_failing -o plain 2>/dev/null | grep -c success)
  [ "$s" -ge 1 ] && [ "$f" -ge 1 ] && [ "$g" -ge 1 ] && break; sleep 4
done
echo "--- runs"; for d in smoke_producer smoke_consumer smoke_failing smoke_failed_run; do airflow dags list-runs $d -o plain 2>/dev/null | tail -n +2 | awk '{print $1, $2, $3}'; done
echo "--- task states"; airflow tasks states-for-dag-run smoke_producer "$(airflow dags list-runs smoke_producer -o plain 2>/dev/null | tail -1 | awk '{print $2}')" -o plain 2>/dev/null | awk '{print $3, $4, $NF}' | sort | uniq -c
echo "--- variable: $(airflow variables get smoke_total 2>/dev/null | tail -1)"
# what a retry of the failed part does (the Studio's `airflow.retry_failed`): clear the tasks of today's runs
today=$(date -u +%F)
if airflow tasks clear smoke_failed_run -f -y -s "$today" -e "$today" >> /tmp/logs/cli.log 2>&1; then echo "--- tasks clear of the failed run: ok"; else echo "--- tasks clear of the failed run: FAILED (see cli.log)"; fi
[ -n "$CRAWL" ] && { echo "--- API crawl"; python /work/crawl.py -v 2>&1 | tail -${CRAWL_LINES:-40}; }
echo "--- distinct database errors per component"
for f in /tmp/logs/*.log; do
  n=$(grep -cE "OperationalError|ProgrammingError|NotSupportedError|IntegrityError|is not supported by SingleStore|InternalError" "$f")
  echo "$(basename $f): $n"
  grep -ohE "\((MySQLdb|pymysql)[^)]*\) \([0-9]+, [\"'][^\"']{0,230}" "$f" | sort | uniq -c | sort -rn | head -8
done
[ -n "$SHOWSQL" ] && grep -hE -A14 "^\[SQL" /tmp/logs/*.log | head -${SHOWSQL}
cp -r /opt/airflow/logs /tmp/logs/task 2>/dev/null; chmod -R a+rX /tmp/logs/task 2>/dev/null; exit 0
