"""The audience screen takes at most 7 words per item (studio/wordcap.py)."""
from __future__ import annotations

from studio import wordcap


def test_words_are_counted_as_the_room_reads_them():
    assert wordcap.words("Een [[feed]] komt te laat binnen.") == 6
    assert wordcap.words("[[nachtelijke load|De nacht]] loopt door") == 4
    assert wordcap.words("{{ value }} kopieën blijven staan") == 4
    assert wordcap.words("Regels met een wachtwoord: {last}.") == 5
    assert wordcap.words("Voor → Na — klaar") == 3


def test_a_scenario_reports_every_long_item_with_where_it_is():
    sc = {"title": "Kort", "problem": {"headline": "Een heel lange kop met veel te veel woorden erin", "cost": "Kort.",
          "visual": {"type": "flow", "nodes": [{"id": "a", "label": "A", "note": "een twee drie vier vijf zes zeven acht"}]}},
          "idea": {"headline": "Kort idee", "points": ["Eén.", "Twee.", "Drie vier vijf zes zeven acht negen tien."]},
          "quiz": {"situation": "Het is nacht. De load stopt en niemand merkt het tot de ochtend.", "question": "Wat doe je?",
                   "options": [{"label": "A", "impact": "Ok."}]},
          "code": [{"title": "Blok", "notes": [{"line": "x", "says": "Kort."}]}],
          "demo": {"steps": [{"id": "s1", "title": "Stap", "outcome": {"check": "select 1", "good": "{{ value }} ok.", "not_quite": "Kort."},
                              "do": [{"action": "toolbox.run", "commands": [{"say": "Zonder guard werden {tables} gebuild in {time} seconden vandaag."}]}],
                              "show": [{"type": "table", "title": "Tabel", "caption": "Kijk naar de eerste rij."}]}]}}
    found = wordcap.too_long(wordcap.scenario_items(sc), "x.yaml")
    where = [f.split(" has ")[0] for f in found]
    assert where == ["x.yaml: quiz.situation (sentence 2)", "x.yaml: problem.headline", "x.yaml: problem.visual.nodes[a].note",
                     "x.yaml: idea.points[2]", "x.yaml: step 's1'.do[0].commands[0].say"]
    assert all("at most 7" in f for f in found)


def test_the_story_files_are_checked_too():
    assert wordcap.too_long(wordcap.groups_items([{"id": "team", "title": "Het team groeit", "why": [{"text": "a b c d e f g h"}]}]), "g")
    assert wordcap.too_long(wordcap.glossary_items({"feed": "Data die een ander team telkens opnieuw stuurt."}), "gl")
    assert not wordcap.too_long(wordcap.roadmap_items({"title": "Waar we staan", "intro": "Kort. Ook kort.", "extras": []}), "r")
