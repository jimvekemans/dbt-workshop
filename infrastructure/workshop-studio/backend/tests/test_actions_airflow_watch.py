"""`airflow.run_dag` with `watch_logbook`: the run logbook read about once a second while the nightly load runs."""
from datetime import datetime, timedelta

import pydantic
import pytest

from studio.actions import airflow, clients
from studio.actions.base import Cancelled, StepFailed
from test_actions_support import make_ctx

MARK = datetime(2026, 12, 2, 9, 0, 0, 120000)
START = datetime(2026, 12, 2, 9, 8, 50)
REPORT = "mart_olist_management_kpi"
TASKS_RUNNING = [{"task_id": "dbt_build", "state": "running"}]
TASKS_OK = [{"task_id": "dbt_build", "state": "success"}]


def moment(rows=0, live=0, built=0, busy=0, failed=0, skipped=0, passed=0, checks_failed=0, warned=0,
           checks_skipped=0, names=None, report=None):
    """One row of the logbook query, in the order of its columns (no rows at all is `None`)."""
    return ("inv-1", START, rows, live, built, busy, failed, skipped, passed, checks_failed, warned, checks_skipped,
            names, report)


EMPTY = None
EARLY = moment(rows=12, live=12, built=9, busy=3, names="datum,stg_olist_orders,stg_web_events")
LATE = moment(rows=25, live=25, built=24, busy=1, names="datum")
FINAL = moment(rows=50, built=29, passed=21, report="success")


class Logbook:
    """`clients.read_rows` for the logbook: the mark first, then one answer per read of the watched run."""

    def __init__(self, answers, mark=MARK, fail_at=()):
        self.answers, self.mark, self.fail_at, self.queries = list(answers), mark, set(fail_at), []

    def __call__(self, settings, query, **kw):
        self.queries.append(query)
        if "GROUP BY invocation_id" not in query:
            return ["MAX(run_started_at)"], [(self.mark,)]
        if len(self.queries) - 1 in self.fail_at:
            raise RuntimeError("connection reset")
        answer = self.answers.pop(0)
        return ["x"], ([] if answer is None else [answer])


def watch(monkeypatch, tmp_path, answers, runs, clock=None, **params):
    """Run `run_dag` with `watch_logbook` on fakes: `answers` are the logbook reads in order, `runs` the run states the
    scheduler reports after each read (the last one ends the run)."""
    calls = []
    monkeypatch.setattr(clients, "airflow_cli", lambda ctx, env, *a, **k: calls.append(a) or clients.Proc(0, "", ""))
    book = Logbook(answers, **{k: params.pop(k) for k in ("mark", "fail_at") if k in params})
    monkeypatch.setattr(clients, "read_rows", book)
    states = iter(runs)
    monkeypatch.setattr(airflow, "latest_run", lambda *a: {"state": next(states), "clear_number": 0, "start_date": START})
    monkeypatch.setattr(airflow, "task_rows", lambda *a: TASKS_RUNNING)
    times = iter(clock or [START + timedelta(seconds=s) for s in (3, 5, 6, 7, 9, 10, 11)])
    monkeypatch.setattr(airflow, "utc_now", lambda: next(times).replace(tzinfo=airflow.timezone.utc))
    ctx = make_ctx(tmp_path)
    params = {"dag": "dbt_daily_load", "watch_logbook": True, "report": REPORT, **params}
    return ctx, calls, book, (lambda: airflow.run_dag(ctx, airflow.RunDagParams(**params)))


def test_the_lines_say_what_the_logbook_held_while_the_load_ran_and_after_the_end(tmp_path, monkeypatch):
    # before the build, two live reads (one repeated), the complete rows while the run still finishes, then the end
    ctx, calls, book, run = watch(monkeypatch, tmp_path, [EMPTY, EARLY, EARLY, LATE, FINAL, FINAL, FINAL],
                                  ["running"] * 5 + ["success"])
    result = run()
    assert result.data["reasons"] == [
        "Na 5 seconden: 9 tabellen klaar, 3 bezig. Het managementrapport is nog niet begonnen.",
        "Na 7 seconden: 24 tabellen klaar, 1 bezig. Het managementrapport is nog niet begonnen.",
        "Einde: 29 tabellen klaar, 21 checks geslaagd. "
        "Het managementrapport is klaar.",
    ]
    # which tables were busy at the moments on the card is only in the details
    assert "busy tables at the moments shown:\nNa 5 seconden: datum, stg_olist_orders, stg_web_events\n" \
           "Na 7 seconden: datum\n" in result.details
    assert not any("kalendertabel" in line or "datum" in line for line in result.data["reasons"])
    assert result.summary == ("De nachtelijke load is zonder problemen afgelopen in development. "
                              "Terwijl ze liep, is het logboek 5 keer gelezen.")
    assert result.touched == {"models:dev", "mail"}   # exactly what a plain run reports
    assert result.data["state"] == "success" and result.data["reads"] == 5 and result.data["live_reads"] == 3
    assert result.data["busy_seen"] is True and result.data["busy_after"] == 0 and result.data["checks_after"] == 21
    assert "Bezig met de nachtelijke load: Alle rapporten builden. In het logboek: 9 tabellen klaar, 3 bezig" in ctx.messages
    assert "logbook reads" in result.details and "busy_names=datum" in result.details
    # the mark is read before the run is started, and every later read only looks at rows of a later run
    assert ("dags", "trigger") in [a[:2] for a in calls] and "GROUP BY" not in book.queries[0]
    assert all("dev_vdp_mgmt.dbt_run_results WHERE run_started_at > '2026-12-02 09:00:00.120000'" in q
               for q in book.queries[1:])
    assert f"name = '{REPORT}'" in book.queries[1]


def test_no_live_row_while_the_run_ran_fails_the_step_and_still_reports_what_it_touched(tmp_path, monkeypatch):
    _, _, _, run = watch(monkeypatch, tmp_path, [EMPTY, EMPTY, FINAL, FINAL, FINAL], ["running"] * 3 + ["success"])
    with pytest.raises(StepFailed) as err:
        run()
    assert err.value.summary == ("De nachtelijke load is afgelopen, maar terwijl ze liep, stond er geen enkele tabel "
                                 "van deze run in het logboek van development.")
    assert err.value.touched == {"models:dev", "mail"} and "logbook reads" in err.value.details


def test_a_run_that_did_not_end_as_expected_fails_as_before(tmp_path, monkeypatch):
    _, _, _, run = watch(monkeypatch, tmp_path, [EARLY, FINAL, FINAL, FINAL], ["running", "running", "failed"])
    with pytest.raises(StepFailed) as err:
        run()
    assert err.value.summary.startswith("De nachtelijke load is mislukt in development")
    assert err.value.touched == {"models:dev", "mail"}


def test_a_missed_read_is_noted_and_the_watch_goes_on(tmp_path, monkeypatch):
    _, _, _, run = watch(monkeypatch, tmp_path, [LATE, FINAL, FINAL, FINAL], ["running"] * 3 + ["success"], fail_at={1})
    result = run()
    assert "read failed: RuntimeError" in result.details and result.data["live_reads"] == 1
    assert result.data["reasons"][0].startswith("Na 5 seconden: 24 tabellen klaar")


def test_the_logbook_that_cannot_be_read_before_the_start_stops_the_step_before_anything_runs(tmp_path, monkeypatch):
    calls = []
    monkeypatch.setattr(clients, "airflow_cli", lambda ctx, env, *a, **k: calls.append(a) or clients.Proc(0, "", ""))
    monkeypatch.setattr(clients, "read_rows", lambda *a, **k: (_ for _ in ()).throw(RuntimeError("no such table")))
    with pytest.raises(StepFailed) as err:
        airflow.run_dag(make_ctx(tmp_path), airflow.RunDagParams(dag="dbt_daily_load", watch_logbook=True))
    assert err.value.summary == "Het logboek van development kon niet gelezen worden." and not calls
    assert not err.value.touched


def test_a_cancel_while_watching_still_reports_what_the_started_run_changes(tmp_path, monkeypatch):
    ctx, _, _, run = watch(monkeypatch, tmp_path, [EARLY, EARLY], ["running", "running"])
    ctx.sleep = lambda seconds: (_ for _ in ()).throw(Cancelled())
    with pytest.raises(Cancelled) as err:
        run()
    assert err.value.touched == {"models:dev", "mail"}


def test_without_watching_the_logbook_is_not_read(tmp_path, monkeypatch):
    monkeypatch.setattr(clients, "airflow_cli", lambda ctx, env, *a, **k: clients.Proc(0, "", ""))
    monkeypatch.setattr(clients, "read_rows", lambda *a, **k: pytest.fail("the logbook was read"))
    monkeypatch.setattr(airflow, "latest_run", lambda *a: {"state": "success", "clear_number": 0})
    monkeypatch.setattr(airflow, "task_rows", lambda *a: TASKS_OK)
    result = airflow.run_dag(make_ctx(tmp_path), airflow.RunDagParams(dag="dbt_daily_load"))
    assert "reasons" not in result.data and result.touched == {"models:dev", "mail"}


def test_at_most_three_moments_differ_from_each_other_first_and_last_kept():
    made = [airflow.Moment(built=n, busy=1, live=1, during=True) for n in (1, 1, 2, 3, 4, 5, 6, 7)]
    picked = airflow.pick_moments(made)
    assert [m.built for m in picked] == [1, 4, 7]
    assert [m.built for m in airflow.pick_moments(made[:3])] == [1, 2]
    # another busy table with the same counts reads the same on the card, so it is not a new moment
    same = [airflow.Moment(built=24, busy=1, busy_names=(name,)) for name in ("datum", "fct_olist_orders")]
    assert len(airflow.pick_moments(same)) == 1


def test_the_line_after_the_end_counts_failures_and_tables_left_busy():
    stopped = airflow.Moment(rows=30, built=26, failed=1, skipped=2, busy=1, passed=20, checks_failed=1,
                             report="running")
    assert airflow.after_line(stopped, REPORT) == (
        "Einde: 26 tabellen klaar, 1 mislukt, 2 niet gerund, 20 checks geslaagd, 1 check mislukt, "
        "1 tabel nog bezig. Het managementrapport staat nog op bezig.")
    assert airflow.after_line(airflow.Moment(), None) == "Einde: geen rij van deze run in het logboek."
    assert airflow.after_line(airflow.Moment(rows=3, built=3), None) == (
        "Einde: 3 tabellen klaar, geen enkele check.")
    assert airflow.after_line(airflow.Moment(rows=31, built=1, passed=1, busy=2), None) == (
        "Einde: 1 tabel klaar, 1 check geslaagd, 2 tabellen nog bezig.")
    two = airflow.Moment(built=1, busy=2, seconds=1.2, busy_names=("datum", "fct_olist_orders"))
    assert airflow.during_line(two, None) == "Na 1 seconde: 1 tabel klaar, 2 bezig."
    first = airflow.Moment(built=0, busy=3, seconds=1.7, busy_names=("datum", "dbt_models", "ref_dummy_numbers"))
    assert airflow.during_line(first, None) == "Na 2 seconden: geen enkele tabel klaar, 3 bezig."
    between = airflow.Moment(built=24, busy=0, seconds=8)
    assert airflow.during_line(between, REPORT) == (
        "Na 8 seconden: 24 tabellen klaar, niets bezig. Het managementrapport is nog niet begonnen.")
    busy_report = airflow.Moment(built=1, busy=1, seconds=4, busy_names=("some_helper",), report="running")
    assert airflow.during_line(busy_report, REPORT) == "Na 4 seconden: 1 tabel klaar, 1 bezig. Het managementrapport is bezig."


def test_the_followed_table_needs_watching_and_a_plain_name():
    with pytest.raises(pydantic.ValidationError):
        airflow.RunDagParams(dag="dbt_daily_load", report=REPORT)
    with pytest.raises(pydantic.ValidationError):
        airflow.RunDagParams(dag="dbt_daily_load", watch_logbook=True, report="x'; drop table y")
    assert airflow.RunDagParams(dag="dbt_daily_load", watch_logbook=True, report=REPORT).report == REPORT
