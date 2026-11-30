"""Run the statements the API server failed on again (dummy parameters) and print SingleStore's answer."""
import re, sys, MySQLdb
t = open("/tmp/logs/api-server.log").read()
conn = MySQLdb.connect(host="ms_s2", user="root", passwd="ThrowawayPwd1", db="airflow_test")
seen = set()
for m in re.finditer(r"Error with id \w+, statement: (.*?)\n\s+File \"", t, re.S):
    s = m.group(1).strip(); key = re.sub(r"\s+", " ", s)[:300]
    if key in seen: continue
    seen.add(key)
    q = re.sub(r"LIMIT %s, %s", "LIMIT 0, 1", s); q = re.sub(r"LIMIT %s", "LIMIT 1", q); q = re.sub(r"OFFSET %s", "OFFSET 0", q)
    q = q.replace("%s", "'x'").replace("%%", "%")
    cur = conn.cursor()
    try: cur.execute(q); print("OK NOW:", key[:120])
    except Exception as e: print("ERR", str(e)[:420], "\n   <-", key[:160], "\n")
