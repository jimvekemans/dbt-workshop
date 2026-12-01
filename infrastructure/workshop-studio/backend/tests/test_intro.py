"""The introduction (`_intro.yaml`): what the presenter tells before the first scenario."""
from __future__ import annotations

from dataclasses import replace
from pathlib import Path
from typing import Any

import pytest
import yaml

from studio.catalog import CatalogError, load_catalog
from tests.conftest import TODAY, scenario, write_catalog

pytestmark = pytest.mark.usefixtures("fake_registry")

POINTS = {"id": "scope", "title": "What today is about",
          "points": [{"text": "Open source only.", "say": "No licence needed."}, {"text": "Everything runs locally."}]}
COMPARE = {"id": "compare", "title": "What you build yourself", "kind": "compare",
           "columns": ["In the paid version", "In a plain project", "Built here"],
           "rows": [{"topic": "A place per developer", "cells": ["A schema each.", "Nothing.", "A prefix each."],
                     "status": "today", "see": ["demo-one"], "say": "The macros do this."},
                    {"topic": "Not yet", "cells": ["A lot.", "Nothing.", "Next steps."], "status": "next"}]}
PICTURE = {"type": "flow", "nodes": [{"id": "a", "label": "Feeds", "state": "ok"}, {"id": "b", "label": "Tables", "state": "ok"},
                                     {"id": "c", "label": "Reports", "state": "ok"}], "links": [["a", "b"], ["b", "c"]]}
INTRO = {"kicker": "Workshop", "title": "Architecture and releases", "lead": "What a plain project lacks.",
         "sections": [POINTS, COMPARE]}


def loads(settings, tmp_path: Path, intro: Any = None):
    folder = write_catalog(tmp_path / "ok", [scenario("demo-one")])
    if intro is not None:
        (folder / "_intro.yaml").write_text(yaml.safe_dump(intro, sort_keys=False))
    return load_catalog(replace(settings, scenarios_dir=folder), lambda: TODAY)


def test_no_intro_file_means_no_intro(settings):
    catalog = load_catalog(settings, lambda: TODAY)
    assert catalog.intro is None and catalog.intro_payload() is None


def test_an_intro_is_loaded_and_served_as_written(settings, tmp_path):
    catalog = loads(settings, tmp_path, INTRO)
    payload = catalog.intro_payload()
    assert payload["kicker"] == "Workshop" and payload["title"] == "Architecture and releases"
    scope, compare = payload["sections"]
    assert scope["kind"] == "points" and scope["rows"] == [] and scope["columns"] == []
    assert scope["points"] == [{"text": "Open source only.", "say": "No licence needed."},
                               {"text": "Everything runs locally.", "say": None}]
    assert compare["kind"] == "compare" and compare["columns"] == COMPARE["columns"]
    assert compare["rows"][0] == {"topic": "A place per developer", "cells": ["A schema each.", "Nothing.", "A prefix each."],
                                  "status": "today", "see": ["demo-one"], "chapter": None, "say": "The macros do this."}
    assert compare["rows"][1]["see"] == [] and compare["rows"][1]["say"] is None
    # the intro file is not a scenario
    assert set(catalog.scenarios) == {"demo-one"}


def test_the_minimal_intro_is_valid(settings, tmp_path):
    payload = loads(settings, tmp_path, {"title": "T", "sections": [{"id": "a", "title": "A", "points": [{"text": "x"}]}]}).intro_payload()
    assert payload["kicker"] is None and payload["lead"] is None


def with_section(section: dict[str, Any]) -> dict[str, Any]:
    return {**INTRO, "sections": [section]}


@pytest.mark.parametrize("intro, expected", [
    ({**INTRO, "title": ""}, "title"),
    ({**INTRO, "title": "x" * 91}, "title"),
    ({**INTRO, "lead": "x" * 301}, "lead"),
    ({**INTRO, "surprise": 1}, "surprise"),
    ({**INTRO, "sections": []}, "sections"),
    ({**INTRO, "sections": [POINTS, POINTS]}, "same id"),
    (with_section({**POINTS, "id": "Not Kebab"}), "id"),
    (with_section({**POINTS, "points": []}), "needs at least one point"),
    (with_section({**POINTS, "points": [{"text": "x" * 161}]}), "text"),
    (with_section({**POINTS, "points": [{"text": "x", "say": "y" * 401}]}), "say"),
    (with_section({**POINTS, "columns": ["a", "b", "c"]}), "has no 'columns' or 'rows'"),
    (with_section({**COMPARE, "columns": ["a", "b"]}), "exactly three 'columns'"),
    (with_section({**COMPARE, "rows": []}), "needs at least one row"),
    (with_section({**COMPARE, "points": [{"text": "x"}]}), "has no 'points'"),
    (with_section({**COMPARE, "rows": [{"topic": "T", "cells": ["a", "b"]}]}), "cells"),
    (with_section({**COMPARE, "rows": [{"topic": "T", "cells": ["a", "b", "x" * 171]}]}), "cells"),
    (with_section({**COMPARE, "rows": [{"topic": "T", "cells": ["a", "b", "c"], "status": "someday"}]}), "status"),
    (with_section({**COMPARE, "rows": [{"topic": "T", "cells": ["a", "b", "c"], "see": ["no-such-one"]}]}), "there is no scenario 'no-such-one'"),
    (with_section({**POINTS, "points": [{"text": "About [[unknown term]]."}]}), "glossary term [[unknown term]]"),
    (with_section({**COMPARE, "rows": [{"topic": "T", "cells": ["a", "b", "c"], "chapter": "nowhere"}]}), "there is no chapter (group) 'nowhere'"),
    (with_section({"id": "pic", "title": "P", "kind": "picture"}), "needs a 'visual'"),
    (with_section({"id": "pic", "title": "P", "kind": "picture", "visual": PICTURE, "points": [{"text": "x"}]}), "has no 'points'"),
    (with_section({"id": "path", "title": "P", "kind": "path", "rows": COMPARE["rows"]}), "has no 'points'"),
    (with_section({**POINTS, "visual": PICTURE}), "has no 'visual'"),
])
def test_intro_problems_are_reported_in_plain_sentences(settings, tmp_path, intro, expected):
    folder = write_catalog(tmp_path / "bad", [scenario("demo-one")])
    (folder / "_intro.yaml").write_text(yaml.safe_dump(intro, sort_keys=False))
    with pytest.raises(CatalogError) as e:
        load_catalog(replace(settings, scenarios_dir=folder), lambda: TODAY)
    assert any(p.startswith("_intro.yaml:") and expected in p for p in e.value.problems), e.value.problems


def test_the_catalog_endpoint_carries_the_intro(settings, tmp_path, stack):
    from fastapi.testclient import TestClient

    from studio.main import create_app
    from tests.conftest import FakeFeeder

    folder = write_catalog(tmp_path / "api", [scenario("demo-one")])
    (folder / "_intro.yaml").write_text(yaml.safe_dump(INTRO, sort_keys=False))
    app = create_app(replace(settings, scenarios_dir=folder), registry=False, feeder_factory=lambda: FakeFeeder(stack))
    with TestClient(app, base_url="http://localhost:8085") as client:
        body = client.get("/api/catalog").json()
    assert body["intro"]["sections"][1]["rows"][0]["topic"] == "A place per developer"


def test_a_picture_the_path_and_a_row_for_a_chapter(settings, tmp_path):
    folder = write_catalog(tmp_path / "story", [scenario("demo-one")])
    groups = yaml.safe_load((folder / "_groups.yaml").read_text())
    groups = groups["groups"] if isinstance(groups, dict) and "groups" in groups else groups
    chapter = groups[0]["id"]
    groups[0].update({"growth": "A second developer joins.", "minutes": 18, "why": [{"text": "Two people, one table.", "say": "It always happens."}]})
    (folder / "_groups.yaml").write_text(yaml.safe_dump({"groups": groups}, sort_keys=False))
    intro = {**INTRO, "sections": [
        {"id": "pic", "title": "What a data project does", "kind": "picture", "visual": PICTURE, "say": "Start here."},
        {"id": "path", "title": "A project grows", "kind": "path"},
        {**COMPARE, "rows": [{**COMPARE["rows"][0], "chapter": chapter}, COMPARE["rows"][1]]},
    ]}
    (folder / "_intro.yaml").write_text(yaml.safe_dump(intro, sort_keys=False))
    catalog = load_catalog(replace(settings, scenarios_dir=folder), lambda: TODAY)
    pic, path, compare = catalog.intro_payload()["sections"]
    assert pic["kind"] == "picture" and pic["visual"]["type"] == "flow" and pic["say"] == "Start here." and pic["build"] is True
    assert path["kind"] == "path" and path["visual"] is None
    assert compare["rows"][0]["chapter"] == chapter and compare["rows"][1]["chapter"] is None
    group = catalog.groups_payload(lambda sc: False)[0]
    assert group["growth"] == "A second developer joins."
    assert group["minutes"] == 18 and catalog.intro_payload()["minutes"] is None
    assert group["why"] == [{"text": "Two people, one table.", "say": "It always happens."}]


def test_a_group_without_the_chapter_fields_is_as_before(settings):
    group = load_catalog(settings, lambda: TODAY).groups_payload(lambda sc: False)[0]
    assert group["growth"] is None and group["why"] == [] and group["minutes"] is None
