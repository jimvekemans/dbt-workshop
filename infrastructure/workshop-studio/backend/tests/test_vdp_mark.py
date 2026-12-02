"""The mark at the client (`vdp`, `vdp_note`): is a scenario or stage in the client's real platform today, as shown,
partly, or not yet. A flow takes its mark from its stages."""
from __future__ import annotations

from typing import Any

import pytest

from studio.assistant import build_index
from studio.templating import TemplateContext
from tests.conftest import TODAY
from tests.test_flows_and_roadmap import flow, loads, made, problems

pytestmark = pytest.mark.usefixtures("fake_registry")


def marked_flow(*marks: str | None, **over: Any) -> dict[str, Any]:
    """A flow of six stages (every one `status: today`) whose stages carry these marks, in order (None: no mark)."""
    sc = flow(**over)
    for st, mark in zip(sc["demo"]["steps"], marks):
        if mark is not None:
            st["vdp"] = mark
            if mark == "partial":
                st["vdp_note"] = "Part of it is there."
    return sc


def test_a_scenario_carries_its_mark_and_note_into_both_payloads(settings, tmp_path):
    catalog = loads(settings, tmp_path, made(vdp="partial", vdp_note="Only on the laptop of the developer."))
    entry = catalog.groups_payload(lambda s: False)[0]["scenarios"][0]
    assert (entry["vdp"], entry["vdp_note"]) == ("partial", "Only on the laptop of the developer.")
    payload = catalog.scenario_payload("demo-one", TemplateContext("dev", {}, lambda: TODAY))
    assert (payload["vdp"], payload["vdp_note"]) == ("partial", "Only on the laptop of the developer.")


def test_without_a_mark_the_payloads_say_none(settings, tmp_path):
    catalog = loads(settings, tmp_path, made())
    entry = catalog.groups_payload(lambda s: False)[0]["scenarios"][0]
    assert entry["vdp"] is None and entry["vdp_note"] is None
    payload = catalog.scenario_payload("demo-one", TemplateContext("dev", {}, lambda: TODAY))
    assert payload["vdp"] is None
    assert "vdp" not in payload["demo"]["steps"][0]


def test_a_stage_carries_its_mark_and_the_flow_takes_one_from_its_stages(settings, tmp_path):
    catalog = loads(settings, tmp_path, marked_flow("as_is", "partial", None, "as_is", "as_is", "as_is"))
    entry = catalog.groups_payload(lambda s: False)[0]["scenarios"][0]
    assert [st["vdp"] for st in entry["steps"]] == ["as_is", "partial", None, "as_is", "as_is", "as_is"]
    assert entry["steps"][1]["vdp_note"] == "Part of it is there."
    assert entry["vdp"] == "partial"
    payload = catalog.scenario_payload(entry["id"], TemplateContext("dev", {}, lambda: TODAY))
    assert payload["vdp"] == "partial"
    assert payload["demo"]["steps"][1]["vdp"] == "partial" and "vdp" not in payload["demo"]["steps"][2]


@pytest.mark.parametrize("marks, expected", [
    (("as_is",) * 6, "as_is"),
    (("as_is", None, None, None, None, None), "as_is"),
    ((None,) * 6, None),
])
def test_a_flow_is_as_shown_only_when_every_marked_stage_is(settings, tmp_path, marks, expected):
    catalog = loads(settings, tmp_path, marked_flow(*marks))
    assert catalog.groups_payload(lambda s: False)[0]["scenarios"][0]["vdp"] == expected


def test_a_flow_of_only_missing_stages_is_missing(settings, tmp_path):
    sc = marked_flow()
    for st in sc["demo"]["steps"]:
        st["status"], st["vdp"] = "next", "missing"
    assert loads(settings, tmp_path, sc).groups_payload(lambda s: False)[0]["scenarios"][0]["vdp"] == "missing"


@pytest.mark.parametrize("over, says", [
    ({"vdp_note": "A note without a mark."}, "'vdp_note' only goes with 'vdp'"),
    ({"vdp": "partial"}, "needs a 'vdp_note'"),
    ({"vdp": "somewhat"}, "vdp"),
    ({"vdp": "as_is", "vdp_note": "x" * 161}, "vdp_note"),
    ({"feature": "A thing", "status": "today", "vdp": "missing"}, "contradict"),
    ({"feature": "A thing", "status": "next", "vdp": "as_is"}, "contradict"),
])
def test_a_wrong_mark_is_refused_with_a_reason(settings, tmp_path, over, says):
    assert any(says in p for p in problems(settings, tmp_path, made(**over)))


@pytest.mark.parametrize("status, mark", [("today", "as_is"), ("today", "partial"), ("next", "partial"), ("next", "missing")])
def test_a_mark_that_agrees_with_the_status_is_accepted(settings, tmp_path, status, mark):
    over = {"feature": "A thing", "status": status, "vdp": mark, **({"vdp_note": "Half of it."} if mark == "partial" else {})}
    assert problems(settings, tmp_path, made(**over)) == []


def test_a_stage_that_contradicts_its_status_is_refused(settings, tmp_path):
    sc = flow()
    sc["demo"]["steps"][0]["vdp"] = "missing"      # its status is today
    assert any("step 'stage_1'" in p and "contradict" in p for p in problems(settings, tmp_path, sc))


def test_a_flow_cannot_carry_a_mark_of_its_own(settings, tmp_path):
    assert any("A flow has no 'vdp'" in p for p in problems(settings, tmp_path, flow(vdp="as_is")))


def test_claude_is_told_the_mark_of_a_scenario_and_of_a_stage(settings, tmp_path):
    later = marked_flow() | {"id": "demo-two"}
    later["demo"]["steps"][0] |= {"status": "next", "vdp": "missing"}
    catalog = loads(settings, tmp_path, made(vdp="partial", vdp_note="Only on the laptop."), later)
    index = build_index(catalog)
    assert "at the client today: partly in use. Only on the laptop." in index
    assert "at the client today: not there yet" in index
