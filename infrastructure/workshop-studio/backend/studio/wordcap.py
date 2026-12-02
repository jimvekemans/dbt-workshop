"""Every item the audience screen shows is at most 7 words (the owner's rule of 2026-12-02: "each item listed should be
at most 7 words and that's already for exceptional cases where every word is crucial"). This module lists the texts
that reach the room, field by field, and says which are longer.

A word is what is left between spaces after `[[term]]` / `[[term|label]]` is replaced by its words and `{{ ... }}` /
`{fact}` by one word; a lone dash, arrow or dot is not a word. The situation of a question is shown one sentence at a
time, so each of its sentences is an item.
"""
from __future__ import annotations

import re
from typing import Any, Iterator

MAX_WORDS = 7

TERM = re.compile(r"\[\[([^\]|]+)(?:\|([^\]]*))?\]\]")
PLACEHOLDER = re.compile(r"\{\{[^}]*\}\}|\{[a-z_]+\}")
NOT_A_WORD = re.compile(r"^[\W_]+$")
SENTENCE_END = re.compile(r"(?<=[.!?])\s+(?=[A-ZÀ-Ý0-9\"'(])")


def words(text: str) -> int:
    plain = TERM.sub(lambda m: m.group(2) or m.group(1), text)
    plain = PLACEHOLDER.sub("X", plain)
    return sum(1 for w in plain.split() if not NOT_A_WORD.match(w))


def sentences(text: str) -> list[str]:
    return [s for s in SENTENCE_END.split(text.strip()) if s.strip()]


def _visual(v: Any, at: str) -> Iterator[tuple[str, str]]:
    if not isinstance(v, dict):
        return
    if v.get("caption"):
        yield f"{at}.caption", v["caption"]
    for i, n in enumerate(v.get("nodes") or []):
        yield f"{at}.nodes[{n.get('id', i)}].label", n.get("label") or ""
        if n.get("note"):
            yield f"{at}.nodes[{n.get('id', i)}].note", n["note"]
    for i, d in enumerate(v.get("days") or []):
        yield f"{at}.days[{i}].label", d.get("label") or ""
        if d.get("note"):
            yield f"{at}.days[{i}].note", d["note"]
    if isinstance(v.get("marker"), dict) and v["marker"].get("label"):
        yield f"{at}.marker.label", v["marker"]["label"]
    for side in ("left", "right"):
        s = v.get(side)
        if isinstance(s, dict):
            if s.get("title"):
                yield f"{at}.{side}.title", s["title"]
            for i, item in enumerate(s.get("items") or []):
                yield f"{at}.{side}.items[{i}]", item


def _quiz(q: Any, at: str) -> Iterator[tuple[str, str]]:
    if not isinstance(q, dict):
        return
    for i, s in enumerate(sentences(q.get("situation") or "")):
        yield f"{at}.situation (sentence {i + 1})", s
    yield f"{at}.question", q.get("question") or ""
    for i, o in enumerate(q.get("options") or []):
        yield f"{at}.options[{i}].label", o.get("label") or ""
        yield f"{at}.options[{i}].impact", o.get("impact") or ""
    if q.get("takeaway"):
        yield f"{at}.takeaway", q["takeaway"]


def _says(x: Any, at: str) -> Iterator[tuple[str, str]]:
    """`say` lines inside a step's actions (toolbox.run): they become lines of a result card; and the `because` of a
    `wait`, which is a line of the running step."""
    if isinstance(x, dict):
        for k, v in x.items():
            if k in ("say", "because") and isinstance(v, str):
                yield f"{at}.{k}", v
            elif k == "say" and isinstance(v, list) and all(isinstance(s, str) for s in v):
                for i, s in enumerate(v):
                    yield f"{at}.say[{i}]", s
            else:
                yield from _says(v, f"{at}.{k}")
    elif isinstance(x, list):
        for i, v in enumerate(x):
            yield from _says(v, f"{at}[{i}]")


def scenario_items(sc: dict[str, Any]) -> Iterator[tuple[str, str]]:
    """The texts of one scenario file that reach the room (the audience screen), with where they are."""
    yield "title", sc.get("title") or ""
    for key in ("feature", "vdp_note", "reality"):
        if sc.get(key):
            yield key, sc[key]
    yield from _quiz(sc.get("quiz"), "quiz")
    problem, idea = sc.get("problem") or {}, sc.get("idea") or {}
    yield "problem.headline", problem.get("headline") or ""
    if problem.get("cost"):
        yield "problem.cost", problem["cost"]
    yield from _visual(problem.get("visual"), "problem.visual")
    yield "idea.headline", idea.get("headline") or ""
    for i, p in enumerate(idea.get("points") or []):
        yield f"idea.points[{i}]", p
    yield from _visual(idea.get("visual"), "idea.visual")
    for i, b in enumerate(sc.get("code") or []):
        yield f"code[{i}].title", b.get("title") or ""
        if b.get("file_label"):
            yield f"code[{i}].file_label", b["file_label"]
        for j, n in enumerate(b.get("notes") or []):
            yield f"code[{i}].notes[{j}].says", n.get("says") or ""
    for st in (sc.get("demo") or {}).get("steps") or []:
        at = f"step '{st.get('id')}'"
        yield f"{at}.title", st.get("title") or ""
        for key in ("feature", "vdp_note", "reality"):
            if st.get(key):
                yield f"{at}.{key}", st[key]
        yield from _quiz(st.get("quiz"), f"{at}.quiz")
        for i, inp in enumerate(st.get("inputs") or []):
            if inp.get("label"):
                yield f"{at}.inputs[{i}].label", inp["label"]
        for i, item in enumerate(st.get("show") or []):
            for key in ("title", "caption"):
                if item.get(key):
                    yield f"{at}.show[{i}].{key}", item[key]
        out = st.get("outcome")
        if isinstance(out, str):
            yield f"{at}.outcome", out
        elif isinstance(out, dict):
            for key in ("good", "not_quite"):
                if out.get(key):
                    yield f"{at}.outcome.{key}", out[key]
        yield from _says(st.get("do"), f"{at}.do")


def intro_items(intro: dict[str, Any]) -> Iterator[tuple[str, str]]:
    yield "title", intro.get("title") or ""
    for s in intro.get("sections") or []:
        at = f"section '{s.get('id')}'"
        yield f"{at}.title", s.get("title") or ""
        for i, p in enumerate(s.get("points") or []):
            yield f"{at}.points[{i}]", p.get("text") or ""
        for i, c in enumerate(s.get("columns") or []):
            yield f"{at}.columns[{i}]", c
        for i, r in enumerate(s.get("rows") or []):
            yield f"{at}.rows[{i}].topic", r.get("topic") or ""
            for j, c in enumerate(r.get("cells") or []):
                yield f"{at}.rows[{i}].cells[{j}]", c
        yield from _visual(s.get("visual"), f"{at}.visual")


def groups_items(groups: list[dict[str, Any]]) -> Iterator[tuple[str, str]]:
    for g in groups:
        at = f"chapter '{g.get('id')}'"
        yield f"{at}.title", g.get("title") or ""
        if g.get("growth"):
            yield f"{at}.growth", g["growth"]
        for i, p in enumerate(g.get("why") or []):
            yield f"{at}.why[{i}]", p.get("text") if isinstance(p, dict) else p


def roadmap_items(roadmap: dict[str, Any]) -> Iterator[tuple[str, str]]:
    yield "title", roadmap.get("title") or ""
    for key in ("intro", "closing"):
        if roadmap.get(key):
            for i, s in enumerate(sentences(roadmap[key])):
                yield f"{key} (sentence {i + 1})", s
    for i, x in enumerate(roadmap.get("extras") or []):
        yield f"extras[{i}].feature", x.get("feature") or ""


def glossary_items(terms: dict[str, str]) -> Iterator[tuple[str, str]]:
    for term, says in terms.items():
        yield f"[[{term}]]", says


def too_long(items: Iterator[tuple[str, str]], where: str) -> list[str]:
    """One problem per item over the limit, saying where it is, how long it is and what it says."""
    out = []
    for at, text in items:
        n = words(text or "")
        if n > MAX_WORDS:
            out.append(f"{where}: {at} has {n} words, the audience screen takes at most {MAX_WORDS}: \"{text.strip()}\"")
    return out
