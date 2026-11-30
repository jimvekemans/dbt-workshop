"""Call every GET endpoint of the Airflow API once (public and UI), with values of the smoke DAGs, and list the 5xx.

Runs inside the Airflow container next to an API server that signs everybody in as admin (run_services.sh, CRAWL=1).
The sign-in and sign-out endpoints are skipped: calling sign-out revokes the token and every later call answers 403.
It only reads: POST, PATCH and DELETE endpoints are not covered.
"""
import json, re, sys, urllib.request, urllib.error, urllib.parse
BASE = "http://localhost:8080"
def call(path, token=None, method="GET"):
    req = urllib.request.Request(BASE + path, method=method, headers={"Authorization": f"Bearer {token}"} if token else {})
    try:
        with urllib.request.urlopen(req, timeout=60) as r: return r.status, r.read()
    except urllib.error.HTTPError as e: return e.code, e.read()
    except Exception as e: return 599, str(e).encode()
status, body = call("/auth/token")
token = json.loads(body)["access_token"]
spec = json.loads(call("/openapi.json")[1])
_, runs = call("/api/v2/dags/smoke_producer/dagRuns", token)
run_id = json.loads(runs)["dag_runs"][0]["dag_run_id"]
_, assets = call("/api/v2/assets", token); assets = json.loads(assets).get("assets", [])
values = {"dag_id": "smoke_producer", "dag_run_id": run_id, "run_id": run_id, "task_id": "double", "map_index": "0",
          "xcom_key": "return_value", "asset_id": str(assets[0]["id"]) if assets else "1", "variable_key": "smoke_total",
          "pool_name": "default_pool", "task_group_id": "double", "try_number": "1", "task_instance_try_number": "1",
          "region_id": "00000000-0000-0000-0000-000000000000", "region_index": "0", "event_log_id": "1", "connection_id": "x",
          "import_error_id": "1", "backfill_id": "1", "dag_display_name": "smoke", "name": "s2://smoke/table", "uri": "s2://smoke/table"}
results = {}
for path, ops in sorted(spec["paths"].items()):
    if "get" not in ops or path.startswith("/execution") or "/auth/" in path or "logout" in path: continue
    names = re.findall(r"{(\w+)}", path)
    url = path
    for n in names: url = url.replace("{%s}" % n, urllib.parse.quote(values.get(n, "1"), safe=""))
    query = {}
    for p in ops["get"].get("parameters", []):
        if p.get("in") == "query" and p.get("required"):
            query[p["name"]] = values.get(p["name"], "1")
    if query: url += "?" + urllib.parse.urlencode(query)
    for variant in ([url, url.replace("/double", "/numbers").replace("map_index=0", "map_index=-1")] if "double" in url else [url]):
        code, body = call(variant, token)
        results.setdefault(code // 100, []).append((code, variant, body[:300].decode("utf8", "replace")))
if "-v" in sys.argv:   # 404 is normal here: most ids are made up
    for code, url, body in results.get(4, []):
        if code not in (403, 404, 422): print("  4xx", code, url, "|", body[:100].replace("\n", " "))
for code, url, body in results.get(5, []): print("  5xx", code, url, "|", body[:160].replace("\n", " "))
print("endpoints called:", sum(len(v) for v in results.values()), {f"{k}xx": len(v) for k, v in sorted(results.items())})
