"""The presenter asks, Claude points: "where do we talk about dynamic model excludes in the daily run?" becomes a
short list of scenarios and flow stages, each with the best way in (its question, its four parts, its demo, the code).

The whole catalog fits in one prompt, so there is no retrieval step: Claude reads an index of every scenario (also the
presenter-only fields: the story, `say`, `tech`, the code files) and answers with ids only. The ids are checked against
the catalog here; the frontend turns them into links. Without an API key, or when Claude cannot be reached, the same
question is answered by a keyword search over the same index, and the reply says so."""
from __future__ import annotations

import logging
import math
import re
from dataclasses import dataclass
from typing import Any, Callable, Literal

from pydantic import BaseModel

from .catalog import Catalog
from .config import Settings

log = logging.getLogger("studio.assistant")

MAX_SUGGESTIONS = 6
# How the mark of a scenario or stage at the client (`vdp`) is told to Claude: what is in the real platform today.
VDP_WORDS = {"as_is": "in use as shown", "partial": "partly in use", "missing": "not there yet"}
Start = Literal["question", "scenario", "demo", "tech"]
Kind = Literal["scenario", "stage", "chapter", "intro", "quiz", "roadmap"]


class Suggestion(BaseModel):
    kind: Kind
    id: str          # a scenario id (scenario, stage) or a chapter id (chapter); empty for intro, quiz and roadmap
    step: str        # the stage's step id (stage); empty otherwise
    why: str         # one short sentence for the presenter: why this fits the question
    start: Start     # the way in that fits the question best


class Reply(BaseModel):
    answer: str
    suggestions: list[Suggestion]


INSTRUCTIONS = """\
You help the presenter of a live workshop find their way in the Workshop Studio, the app the talk is given from. \
The workshop is about running dbt as a team of teams (dbt-core on SingleStore, Airflow, GitLab CI); the room is mostly \
non-technical, the presenter built the platform and thinks in its real names (macros, Variables, DAGs, flags). \
Mid-talk, usually after a question from the room, the presenter types a question or a few words. Your reply becomes a \
short list of buttons in the presenter's own window; the room never sees it.

Below is the index of everything the Studio can show: the introduction, the chapters, every scenario, and for a flow \
(a long scenario) each of its stages. Pick what is relevant to the question, most relevant first, at most 6 and \
usually 1 to 4. A presenter standing in front of a room wants the right place, not a complete list: leave out what is \
only loosely related.

Each suggestion:
- kind "scenario" with the scenario's id; or kind "stage" with the flow's id and the stage's step id, when one stage \
of a flow is the place to be (prefer this over the whole flow); or "chapter" with the chapter id; or "intro", "quiz" \
(the page that lists every question for the room) or "roadmap" (the closing overview) with an empty id. Leave step \
empty unless kind is "stage". Use only ids that appear in the index.
- start: the way in that fits what was asked. "question" opens the question for the room (only where the index shows \
a question; right for starting a discussion), "scenario" opens the story, "demo" opens the live demo (for a stage: at \
that stage), "tech" opens the real code with its real names (for "how does it actually work"). When the wording gives \
no hint, choose "question" where there is one, otherwise "scenario".
- why: one short sentence saying what this item shows about the question, naming the real mechanism when the index \
has it (a Variable, a macro, a flag). It is for the presenter only, so technical names are welcome.

answer: one or two sentences that answer the presenter directly: what the platform does about the topic and where the \
talk covers it. When two items cover the same topic in different ways, say how they differ, so the presenter can \
choose. When nothing in the index covers the question, say so plainly and return no suggestions; never stretch an \
unrelated item to fit.

Write answer and why in Dutch as spoken in Flanders (the language of the app), plain and short; keep technical names \
exactly as they are in the index. Statements about the platform come from the index only.
"""


# ------------------------------------------------------------------ the index
def _plain(text: str | None) -> str:
    """`[[term]]` markers and line breaks removed."""
    return re.sub(r"\s+", " ", re.sub(r"\[\[([^\]|]+)(?:\|[^\]]*)?\]\]", r"\1", text or "")).strip()


@dataclass(frozen=True)
class Doc:
    """One thing a suggestion can point at, with the text it is found by: `strong` holds the real names (weighs most in
    the keyword search), `title` what it is called, `body` the rest."""
    kind: Kind
    id: str
    step: str
    title: str
    strong: str
    body: str
    has_question: bool


def _quiz_text(quiz: Any) -> str:
    return f"{_plain(quiz.situation)} {_plain(quiz.question)} {' '.join(_plain(o.label) for o in quiz.options)}" if quiz else ""


def build_docs(catalog: Catalog) -> list[Doc]:
    docs: list[Doc] = []
    for group in catalog.groups:
        members = [catalog.scenarios[i] for i in group.scenarios if i in catalog.scenarios]
        if not members:
            continue
        docs.append(Doc("chapter", group.id, "", _plain(group.title), "",
                        " ".join([_plain(group.blurb), _plain(group.growth), *(_plain(p.text) for p in group.why)]), False))
        for sc in members:
            flow = sc.kind == "flow"
            code = " ".join(f"{_plain(b.title)} {b.file} {' '.join(_plain(n.says) for n in b.notes)}" for b in sc.code)
            steps = "" if flow else " ".join(
                f"{_plain(st.title)} {_plain(st.feature)} {_plain(st.say)} {st.tech or ''}" for st in sc.demo.steps)
            docs.append(Doc(
                "scenario", sc.id, "", _plain(sc.title),
                " ".join([*(sc.tech or []), *(st.tech or "" for st in sc.demo.steps if not flow)]),
                " ".join([_plain(sc.promise), _plain(sc.feature), _plain(group.title), _plain(sc.problem.headline),
                          _plain(sc.problem.story), _plain(sc.idea.headline), *(_plain(p) for p in sc.idea.points),
                          _quiz_text(sc.quiz), _plain(sc.reality), _plain(sc.vdp_note), code, steps]),
                sc.quiz is not None))
            if flow:
                for st in sc.demo.steps:
                    docs.append(Doc("stage", sc.id, st.id, _plain(st.feature) or _plain(st.title), st.tech or "",
                                    " ".join([_plain(st.title), _plain(st.say), _plain(st.why), _quiz_text(st.quiz),
                                              _plain(st.reality), _plain(st.vdp_note),
                                              st.outcome if isinstance(st.outcome, str) else ""]),
                                    st.quiz is not None))
    return docs


def build_index(catalog: Catalog) -> str:
    """The catalog as plain text for Claude: every id a suggestion may name, with what the presenter knows about it."""
    out: list[str] = []
    if catalog.intro:
        out.append("INTRODUCTION (kind intro): " + _plain(catalog.intro.title))
        for section in catalog.intro.sections:
            out.append(f"  section: {_plain(section.title)}")
            for row in section.rows:
                seen = f" (shown by: {', '.join(row.see)})" if row.see else ""
                out.append(f"    comparison row: {_plain(row.topic)}: {' | '.join(_plain(c) for c in row.cells)}{seen}")
    out.append("QUIZ PAGE (kind quiz): every question for the room, the route and the clock.")
    if catalog.roadmap:
        out.append("CLOSING OVERVIEW (kind roadmap): " + _plain(catalog.roadmap.title))
        for extra in catalog.roadmap.extras:
            out.append(f"  row without a demo: {_plain(extra.feature)} [{extra.status}] {_plain(extra.note)}")
    for group in catalog.groups:
        members = [catalog.scenarios[i] for i in group.scenarios if i in catalog.scenarios]
        if not members:
            continue
        out.append(f"\nCHAPTER id={group.id}: {_plain(group.title)}. {_plain(group.growth)} {_plain(group.blurb)}")
        for sc in members:
            flow = sc.kind == "flow"
            out.append(f"\n  {'FLOW' if flow else 'SCENARIO'} id={sc.id}: {_plain(sc.title)}")
            out.append(f"    promise: {_plain(sc.promise)}")
            if sc.feature:
                out.append(f"    feature: {_plain(sc.feature)} [{sc.status}]")
            if sc.tech:
                out.append(f"    real names: {', '.join(sc.tech)}")
            out.append(f"    what goes wrong: {_plain(sc.problem.headline)}. {_plain(sc.problem.story)}")
            out.append(f"    the idea: {_plain(sc.idea.headline)}. {' '.join(_plain(p) for p in sc.idea.points)}")
            if sc.quiz:
                out.append(f"    question for the room: {_plain(sc.quiz.situation)} {_plain(sc.quiz.question)}")
            if sc.reality:
                out.append(f"    happened at the client: {_plain(sc.reality)}")
            if sc.vdp_mark():
                out.append(f"    at the client today: {VDP_WORDS[sc.vdp_mark()]}"
                           + (f". {_plain(sc.vdp_note)}" if sc.vdp_note else ""))
            for block in sc.code:
                out.append(f"    code: {_plain(block.title)} ({block.file}): {' '.join(_plain(n.says) for n in block.notes)}")
            for st in sc.demo.steps:
                label = "STAGE step" if flow else "demo step"
                line = f"    {label}={st.id}: {_plain(st.title)}"
                if st.feature:
                    line += f". feature: {_plain(st.feature)} [{st.status}]"
                if st.tech:
                    line += f". real names: {st.tech}"
                if st.vdp:
                    line += f". at the client today: {VDP_WORDS[st.vdp]}" + (f" ({_plain(st.vdp_note)})" if st.vdp_note else "")
                if st.say:
                    line += f". {_plain(st.say)}"
                if flow and st.quiz:
                    line += f" question for the room: {_plain(st.quiz.situation)} {_plain(st.quiz.question)}"
                out.append(line)
    return "\n".join(out)


# ------------------------------------------------------------------ keyword search (no Claude)
STOPWORDS = frozenset("""
de het een en of in op van voor met bij naar uit aan om te dat die dit er is zijn wat waar hoe wie welke wanneer
waarom ik we wij je jij u ons onze kan kunnen moet moeten wordt worden heeft hebben niet ook nog als dan over iets
the and for with from that this what where when how why who which are was can could should does did our your about
into have has not any some show tell find give me you they them there here run runs
""".split())


def _tokens(question: str) -> list[str]:
    seen: list[str] = []
    for raw in re.findall(r"[a-z0-9_:+.\-]+", question.lower()):
        word = raw.strip(".-:+")
        if len(word) < 3 or word in STOPWORDS:
            continue
        # "excludes" also finds "--exclude", "modellen" also "model"
        stem = re.sub(r"(en|s|e)$", "", word)
        for form in (word, stem if len(stem) >= 5 else word):
            if form not in seen:
                seen.append(form)
    return seen


def keyword_search(docs: list[Doc], question: str) -> list[Suggestion]:
    """Every word of the question against every item. A word that few items have counts for more than one that is
    everywhere ("exclude" against "model"), and a hit in the real names or the title for more than one in the text.
    What scores far below the best hit is left out: the presenter wants the place, not a long list."""
    words = _tokens(question)
    texts = [(d.strong.lower(), d.title.lower(), d.body.lower()) for d in docs]
    rarity = {}
    for w in words:
        found = sum(1 for t in texts if any(w in part for part in t))
        rarity[w] = math.log(1 + len(docs) / found) if found else 0.0
    scored: list[tuple[float, int, Doc, list[str]]] = []
    for order, (doc, (strong, title, body)) in enumerate(zip(docs, texts)):
        score, hits = 0.0, []
        for w in words:
            points = 4 if w in strong else 3 if w in title else 1 if w in body else 0
            if points:
                score += points * rarity[w]
                # a word and its stem count once in the explanation
                if not any(h.startswith(w) or w.startswith(h) for h in hits):
                    hits.append(w)
        if score:
            scored.append((score, order, doc, hits))
    scored.sort(key=lambda t: (-t[0], t[1]))
    out = []
    for score, _, doc, hits in scored[:MAX_SUGGESTIONS]:
        if score < 0.35 * scored[0][0]:
            break
        # no hint in a keyword search about what the presenter wants: the question for the room starts a discussion
        start: Start = "question" if doc.has_question else "demo" if doc.kind == "stage" else "scenario"
        out.append(Suggestion(kind=doc.kind, id=doc.id, step=doc.step, start=start,
                              why="Gevonden op: " + ", ".join(hits)))
    return out


# ------------------------------------------------------------------ the assistant
ClientFactory = Callable[[Settings], Any]


def _anthropic_client(settings: Settings) -> Any:
    import anthropic   # imported late: the studio starts and the tests run without the package being used
    # one retry and a short timeout: the presenter is standing in front of a room, the keyword search is the way out
    return anthropic.Anthropic(api_key=settings.anthropic_api_key, timeout=settings.ask_timeout, max_retries=1)


def _failure_note(error: Exception) -> str:
    """Why Claude did not answer, as a sentence for the presenter."""
    try:
        import anthropic
    except ImportError:                                                    # pragma: no cover
        return "Claude is niet geïnstalleerd in de Studio."
    if isinstance(error, anthropic.AuthenticationError):
        return "Claude weigerde de sleutel (ANTHROPIC_API_KEY). Kijk de sleutel na en herstart de Studio."
    if isinstance(error, anthropic.PermissionDeniedError):
        return "De sleutel mag dit model niet gebruiken (STUDIO_ASK_MODEL)."
    if isinstance(error, anthropic.NotFoundError):
        return "Claude kent het ingestelde model niet (STUDIO_ASK_MODEL)."
    if isinstance(error, anthropic.RateLimitError):
        return "Claude heeft het nu te druk voor deze sleutel. Probeer het zo meteen opnieuw."
    if isinstance(error, anthropic.APITimeoutError):
        return "Claude antwoordde niet op tijd."
    if isinstance(error, anthropic.APIConnectionError):
        return "Claude is niet bereikbaar: de Studio heeft geen internet."
    if isinstance(error, anthropic.APIStatusError):
        return f"Claude gaf een fout terug ({error.status_code})."
    return "Claude gaf geen bruikbaar antwoord."


class Assistant:
    def __init__(self, settings: Settings, catalog: Catalog, client_factory: ClientFactory = _anthropic_client) -> None:
        self.settings, self.catalog = settings, catalog
        self.docs = build_docs(catalog)
        self.index = build_index(catalog)
        self._known = {(d.kind, d.id, d.step): d for d in self.docs}
        self._factory, self._client = client_factory, None

    @property
    def has_claude(self) -> bool:
        return bool(self.settings.anthropic_api_key)

    def info(self) -> dict[str, Any]:
        """For the catalog payload: whether the ask box is answered by Claude or by the keyword search."""
        return {"claude": self.has_claude, "model": self.settings.ask_model if self.has_claude else None}

    def ask(self, question: str, here: str | None = None) -> dict[str, Any]:
        question = question.strip()
        if not self.has_claude:
            return self._by_keywords(question, "Claude is niet ingesteld (ANTHROPIC_API_KEY), dus dit is zoeken op trefwoord.")
        try:
            reply = self._ask_claude(question, here)
        except Exception as e:  # noqa: BLE001 - whatever goes wrong, the presenter still gets the keyword results
            log.warning("ask: Claude failed (%s: %s)", type(e).__name__, e)
            return self._by_keywords(question, f"{_failure_note(e)} Dit is zoeken op trefwoord.")
        if reply is None:
            return self._by_keywords(question, "Claude gaf geen bruikbaar antwoord. Dit is zoeken op trefwoord.")
        return {"source": "claude", "answer": reply.answer.strip(), "note": None,
                "suggestions": [s.model_dump() for s in self._checked(reply.suggestions)]}

    def _by_keywords(self, question: str, note: str) -> dict[str, Any]:
        return {"source": "keywords", "answer": "", "note": note,
                "suggestions": [s.model_dump() for s in keyword_search(self.docs, question)]}

    def _ask_claude(self, question: str, here: str | None) -> Reply | None:
        if self._client is None:
            self._client = self._factory(self.settings)
        where = self.catalog.scenarios.get(here or "")
        context = f"\n\n(The presenter is now on scenario id={where.id}: {_plain(where.title)}.)" if where else ""
        response = self._client.beta.messages.parse(
            model=self.settings.ask_model,
            max_tokens=4000,
            # a lookup, with a room waiting: little thinking is enough
            output_config={"effort": self.settings.ask_effort},
            # the index is the same for every question: cached, so only the question is new
            system=[{"type": "text", "text": INSTRUCTIONS},
                    {"type": "text", "text": "THE INDEX\n\n" + self.index, "cache_control": {"type": "ephemeral"}}],
            messages=[{"role": "user", "content": question + context}],
            output_format=Reply,
            # if a safety classifier declines the request, the API reruns it on its fallback model in the same call
            betas=["server-side-fallback-2026-07-01"],
            fallbacks="default",
        )
        if response.stop_reason in ("refusal", "max_tokens"):
            log.warning("ask: Claude stopped with %s", response.stop_reason)
            return None
        return response.parsed_output

    def _checked(self, suggestions: list[Suggestion]) -> list[Suggestion]:
        """Only what exists, once, at most six; a way in that the item does not have becomes one it has."""
        out: list[Suggestion] = []
        seen: set[tuple[str, str, str]] = set()
        for s in suggestions:
            ident = s.id if s.kind in ("scenario", "stage", "chapter") else ""
            key = (s.kind, ident, s.step if s.kind == "stage" else "")
            doc = self._known.get(key)
            if key in seen or (doc is None and s.kind in ("scenario", "stage", "chapter")):
                continue
            seen.add(key)
            start = s.start
            if start == "question" and doc is not None and not doc.has_question:
                start = "demo" if s.kind == "stage" else "scenario"
            out.append(Suggestion(kind=s.kind, id=key[1], step=key[2], why=_plain(s.why), start=start))
            if len(out) == MAX_SUGGESTIONS:
                break
        return out
