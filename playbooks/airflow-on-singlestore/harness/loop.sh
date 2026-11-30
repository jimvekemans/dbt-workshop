#!/bin/bash
# One round: a fresh database, all four Airflow components, the smoke DAGs, optionally the API crawl; then a summary
# of the runs and of every database error in the logs. Takes 3 to 5 minutes.
#   usage: [TABLES=sharded|reference] [CRAWL=1] [CRAWL_LINES=40] [WAIT=45] [N=25] ./loop.sh
#   WAIT  how many 4-second rounds to wait for the DAG runs;  N  lines of failing statements shown per component
cd "$(dirname "$0")" || exit 1
LOGS="${LOGS:-$PWD/logs}"; export LOGS
rm -rf "$LOGS"/*.log "$LOGS"/summary.txt "$LOGS"/task 2>/dev/null
RESET=1 ./mig.sh "CRAWL=$CRAWL CRAWL_LINES=$CRAWL_LINES WAIT=${WAIT:-45} bash /work/run_services.sh > /tmp/logs/summary.txt 2>&1; chmod -R a+rX /tmp/logs 2>/dev/null"
grep -A200 -e "--- runs" "$LOGS/summary.txt" | grep -v -e "warning" -e "You might" -e "pip install" -e FileType -e tzinfo | cut -c1-330
echo "=== first failing statements per component"
for f in cli dag-processor scheduler api-server triggerer; do
  awk '/^\[SQL/{f=1} f{print} /^\(Background/{f=0; print "--"}' "$LOGS/$f.log" 2>/dev/null | cut -c1-900 | awk '!seen[$0]++' | head -"${N:-25}"
done
echo "=== distinct database errors"
grep -hoE "\((MySQLdb|pymysql)\.[A-Za-z.]+\) \([0-9]{4}, .{0,330}" "$LOGS"/*.log | sort | uniq -c | sort -rn | head -12
echo "=== API answers with status 500: $(grep -c 'status_code=500' "$LOGS/api-server.log")  (their statements: ./mig.sh 'python /work/replay.py')"
