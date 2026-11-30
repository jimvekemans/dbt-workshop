"""Smoke DAGs for the SingleStore metadata test: tasks, XCom, mapped tasks, retries, assets, a deferred sensor, Variables,
a task that runs after a failure, and a run that ends as failed (run_services.sh clears it, as a retry would)."""
from __future__ import annotations

from datetime import timedelta

from airflow.sdk import DAG, Asset, Variable, task
from airflow.providers.standard.sensors.time_delta import TimeDeltaSensor

ASSET = Asset("s2://smoke/table")

with DAG("smoke_producer", schedule=None, catchup=False, tags=["smoke"]) as producer:
    @task
    def numbers() -> list[int]:
        return [1, 2, 3]

    @task
    def double(n: int) -> int:
        return n * 2

    @task(retries=1, retry_delay=timedelta(seconds=2))
    def flaky(values: list[int], ti=None) -> int:
        if ti.try_number == 1:
            raise RuntimeError("first try fails on purpose")
        Variable.set("smoke_total", str(sum(values)))
        return sum(values)

    wait = TimeDeltaSensor(task_id="wait", delta=timedelta(seconds=3), deferrable=True)

    @task(outlets=[ASSET])
    def publish(total: int, outlet_events=None) -> None:
        outlet_events[ASSET].extra = {"total": total}

    total = flaky(double.expand(n=numbers()))
    wait >> publish(total)

with DAG("smoke_consumer", schedule=[ASSET], catchup=False, tags=["smoke"]) as consumer:
    @task
    def read(inlet_events=None, triggering_asset_events=None) -> str:
        assert Variable.get("smoke_total") == "12"
        events = [e for evs in (triggering_asset_events or {}).values() for e in evs]
        assert events and events[0].extra["total"] == 12, events
        return "ok"

    read()

with DAG("smoke_failing", schedule=None, catchup=False, tags=["smoke"]) as failing:
    @task
    def boom():
        raise ValueError("this task always fails")

    @task(trigger_rule="one_failed")
    def after_failure():
        return "ran after the failure"

    boom() >> after_failure()

with DAG("smoke_failed_run", schedule=None, catchup=False, tags=["smoke"]) as failed_run:
    @task
    def always_fails():
        raise ValueError("this run ends as failed, so that it can be cleared (a retry)")

    always_fails()
