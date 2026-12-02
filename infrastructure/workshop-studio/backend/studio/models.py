"""Pydantic models: the scenario file contract, the group and glossary files, and the API request bodies.

Every model forbids unknown keys, so a typo in a content file is a load-time error rather than a silent no-op.
"""
from __future__ import annotations

import re
from datetime import date
from typing import Annotated, Any, Literal, Union

from pydantic import BaseModel, ConfigDict, Field, field_validator, model_validator

ENVIRONMENTS = ("dev", "val", "prd")
KEBAB = r"^[a-z][a-z0-9]*(-[a-z0-9]+)*$"
IDENT = r"^[a-z][a-z0-9_]*$"
VisualState = Literal["ok", "bad", "warn", "idle"]
Status = Literal["today", "next"]                             # "in place today" or "next step"
FEATURE_MAX = 50
WHY_MAX = 140          # `why`: what goes wrong as long as a feature is not there (one plain sentence)
TECH_ITEMS_MAX = 8     # `tech` of a scenario: how many technical keywords
TECH_ITEM_MAX = 40     # ... and how long one is
STEP_TECH_MAX = 60     # `tech` of a step: one short technical line
REALITY_MAX = 260      # `reality`: what really happened at the client, shown as "Bij ons gebeurd" (two short sentences)
# `vdp`: is this, as shown, in the client's real platform (vdp at VDAB) today? as_is: yes, the same behaviour (other tools
# are fine); partial: part of it, or a weaker form; missing: not there (at most a plan). `vdp_note` says what differs.
VdpState = Literal["as_is", "partial", "missing"]
VDP_NOTE_MAX = 160
QuizTone = Literal["good", "warn", "bad"]                    # how a choice of a quiz question turns out
NodeState = Literal["ok", "bad", "warn", "idle", "fix"]    # `fix`: the box that is the safeguard (flow only)
OUTCOME_MAX = 300
VALUE_PLACEHOLDER = re.compile(r"\{\{\s*value\s*\}\}")
SAMPLE_VALUE = "000000"                                       # what `{{ value }}` is counted as when lengths are checked


class Strict(BaseModel):
    model_config = ConfigDict(extra="forbid", populate_by_name=True)


# --- visuals (parts 1 and 2) -------------------------------------------------------------------------------------

class FlowNode(Strict):
    id: str = Field(pattern=IDENT)
    label: str = Field(min_length=1, max_length=30)
    state: NodeState = "idle"
    note: str | None = Field(default=None, max_length=80)


class Flow(Strict):
    type: Literal["flow"]
    nodes: list[FlowNode] = Field(min_length=3, max_length=6)
    links: list[tuple[str, str]]
    caption: str | None = Field(default=None, max_length=140)

    @model_validator(mode="after")
    def links_point_at_nodes(self) -> "Flow":
        ids = {n.id for n in self.nodes}
        unknown = {end for link in self.links for end in link} - ids
        if unknown:
            raise ValueError(f"links mention unknown nodes: {', '.join(sorted(unknown))}")
        if sum(n.state == "fix" for n in self.nodes) > 1:
            raise ValueError("at most one node may be the 'fix' box")
        return self


class TimelineDay(Strict):
    label: str = Field(min_length=1, max_length=20)
    state: VisualState = "idle"
    note: str | None = Field(default=None, max_length=80)


class Marker(Strict):
    after: int = Field(ge=0)
    label: str = Field(min_length=1, max_length=40)


class Timeline(Strict):
    type: Literal["timeline"]
    days: list[TimelineDay] = Field(min_length=5, max_length=8)
    marker: Marker | None = None
    caption: str | None = Field(default=None, max_length=140)

    @model_validator(mode="after")
    def marker_inside_days(self) -> "Timeline":
        if self.marker and self.marker.after >= len(self.days) - 1:
            raise ValueError("marker.after must be an index with a day after it")
        return self


class CompareSide(Strict):
    title: str = Field(min_length=1, max_length=40)
    items: list[str] = Field(min_length=1, max_length=5)
    state: VisualState = "idle"

    @field_validator("items")
    @classmethod
    def items_are_short(cls, items: list[str]) -> list[str]:
        if any(len(i) > 100 for i in items):
            raise ValueError("each item must be at most 100 characters")
        return items


class Compare(Strict):
    type: Literal["compare"]
    left: CompareSide
    right: CompareSide
    caption: str | None = Field(default=None, max_length=140)


Visual = Annotated[Union[Flow, Timeline, Compare], Field(discriminator="type")]


# --- scenario parts ----------------------------------------------------------------------------------------------

class Related(Strict):
    id: str
    why: str = Field(min_length=1, max_length=160)


class Problem(Strict):
    headline: str = Field(min_length=1, max_length=90)
    story: str
    cost: str = Field(min_length=1, max_length=200)
    visual: Visual

    @field_validator("story")
    @classmethod
    def story_length(cls, story: str) -> str:
        words = len(story.split())
        if not 40 <= words <= 90:
            raise ValueError(f"the story must have 40 to 90 words, it has {words}")
        return story.strip()


class Idea(Strict):
    headline: str = Field(min_length=1, max_length=90)
    points: list[Annotated[str, Field(min_length=1, max_length=160)]] = Field(min_length=3, max_length=3)
    visual: Visual


class Note(Strict):
    line: str = Field(min_length=1)       # text of a line inside the block
    says: str = Field(min_length=1, max_length=200)


class CodeBlock(Strict):
    title: str = Field(min_length=1, max_length=80)
    file: str                             # path inside the dbt project
    from_: str = Field(alias="from", min_length=1)
    to: str = Field(min_length=1)
    max_lines: int = Field(ge=1, le=80)
    file_label: str | None = Field(default=None, min_length=1, max_length=60)   # plain words shown instead of the path
    status: Status | None = None          # a badge on the block: in place today, or the next step
    notes: list[Note] = Field(min_length=1, max_length=4)


class Option(Strict):
    value: str
    label: str = Field(min_length=1, max_length=30)


class HelpOnOff(Strict):
    on: str = Field(min_length=1, max_length=160)
    off: str = Field(min_length=1, max_length=160)


class Mark(Strict):
    day: str = Field(min_length=1)                         # a day (templated), shown as a tick on the slider
    label: str = Field(min_length=1, max_length=40)


class Input(Strict):
    id: str = Field(pattern=IDENT)
    type: Literal["day", "number", "choice", "toggle"]
    label: str = Field(min_length=1, max_length=60)
    help: Annotated[str, Field(max_length=160)] | HelpOnOff | None = None
    mark: Mark | None = None
    default: Any
    min: Any = None
    max: Any = None
    step: float | None = None
    unit: str | None = Field(default=None, max_length=20)
    options: list[Option] | None = Field(default=None, min_length=2, max_length=4)

    @model_validator(mode="after")
    def fields_match_type(self) -> "Input":
        needs_range = self.type in ("day", "number")
        if needs_range and (self.min is None or self.max is None):
            raise ValueError(f"input '{self.id}' of type {self.type} needs min and max")
        if self.type == "choice" and not self.options:
            raise ValueError(f"input '{self.id}' of type choice needs options")
        if self.type != "choice" and self.options:
            raise ValueError(f"input '{self.id}' only a choice has options")
        if isinstance(self.help, HelpOnOff) and self.type != "toggle":
            raise ValueError(f"input '{self.id}': help with on and off belongs to a toggle")
        if self.mark and self.type != "day":
            raise ValueError(f"input '{self.id}': only a day can have a mark")
        return self

    def coerce(self, value: Any) -> Any:
        """The value as the right type, or ValueError with a plain sentence. Call on an input whose templates are
        already rendered (day ranges are dates then)."""
        try:
            if self.type == "toggle":
                return _as_bool(value)
            if self.type == "choice":
                return _as_option(self, value)
            if self.type == "number":
                number = float(value)
                low, high = float(self.min), float(self.max)
                if not low <= number <= high:
                    raise ValueError
                return int(number) if number == int(number) else number
            chosen = date.fromisoformat(str(value))
            if not date.fromisoformat(str(self.min)) <= chosen <= date.fromisoformat(str(self.max)):
                raise ValueError
            return chosen.isoformat()
        except (TypeError, ValueError):
            raise ValueError(f"'{self.label}' has a value that is not allowed here.") from None


def _as_bool(value: Any) -> bool:
    if isinstance(value, bool):
        return value
    raise ValueError


def _as_option(inp: Input, value: Any) -> str:
    if str(value) in {o.value for o in inp.options or []}:
        return str(value)
    raise ValueError


class OutcomeCheck(Strict):
    """A closing sentence that depends on what the stack shows: `check` is one SELECT returning one number."""

    check: str = Field(min_length=1)
    good_when: Literal["zero", "positive"]
    good: str = Field(min_length=1)
    not_quite: str = Field(min_length=1)

    @model_validator(mode="after")
    def sentences_fit(self) -> "OutcomeCheck":
        for name in ("good", "not_quite"):
            text = VALUE_PLACEHOLDER.sub(SAMPLE_VALUE, getattr(self, name))
            if len(text) > OUTCOME_MAX:
                raise ValueError(f"'{name}' must be at most {OUTCOME_MAX} characters")
        return self

    def is_good(self, value: float) -> bool:
        return value == 0 if self.good_when == "zero" else value > 0


def _feature_and_status_together(owner: Any, what: str) -> None:
    if (owner.feature is None) != (owner.status is None):
        raise ValueError(f"{what}: 'feature' and 'status' come together: give both or neither")
    if owner.why is not None and owner.feature is None:
        raise ValueError(f"{what}: 'why' only goes with 'feature' and 'status': add both, or remove 'why'")


def _vdp_fits(owner: Any, what: str) -> None:
    """`vdp_note` needs `vdp`; `partial` needs a note (which part); and the mark agrees with `status`: what is in use
    today is not missing at the client, and a next step is not already there as shown."""
    if owner.vdp_note is not None and owner.vdp is None:
        raise ValueError(f"{what}: 'vdp_note' only goes with 'vdp' (as_is, partial or missing)")
    if owner.vdp == "partial" and owner.vdp_note is None:
        raise ValueError(f"{what}: 'vdp: partial' needs a 'vdp_note' that says which part is there and which is not")
    if owner.status == "today" and owner.vdp == "missing":
        raise ValueError(f"{what}: 'status: today' and 'vdp: missing' contradict each other: one of them is wrong")
    if owner.status == "next" and owner.vdp == "as_is":
        raise ValueError(f"{what}: 'status: next' and 'vdp: as_is' contradict each other: one of them is wrong")


def _check_tech_list(value: list[str] | None) -> list[str] | None:
    """A scenario's `tech`: 1 to 8 keywords of 1 to 40 characters, said in plain sentences."""
    if value is None:
        return value
    if not 1 <= len(value) <= TECH_ITEMS_MAX:
        raise ValueError(f"'tech' lists 1 to {TECH_ITEMS_MAX} keywords, this one has {len(value)}. Leave it out for none.")
    for item in value:
        if not isinstance(item, str) or not item.strip():
            raise ValueError("every keyword in 'tech' needs some text.")
        if len(item) > TECH_ITEM_MAX:
            raise ValueError(f"the keyword '{item}' in 'tech' is {len(item)} characters long; "
                             f"a keyword takes at most {TECH_ITEM_MAX}.")
    return value


def _check_tech_line(value: str | None) -> str | None:
    """A step's `tech`: one line of 1 to 60 characters, said in plain sentences."""
    if value is None:
        return value
    if not value.strip():
        raise ValueError("'tech' needs some text; leave it out for none.")
    if len(value) > STEP_TECH_MAX:
        raise ValueError(f"'tech' is {len(value)} characters long; a step's technical line takes at most {STEP_TECH_MAX}.")
    return value


class QuizOption(Strict):
    """One choice of a quiz question and what happens to whoever takes it."""
    label: str = Field(min_length=1, max_length=90)       # the choice, as the room would say it
    impact: str = Field(min_length=1, max_length=220)     # what happens after this choice (shown at the reveal)
    tone: QuizTone                                        # how that turns out: good, warn (it works, at a price) or bad
    platform: bool = False                                # the choice the scenario or stage stands for (what the demo shows)


class Quiz(Strict):
    """A question for the room, asked before a scenario or a stage: a situation, two or three choices and what each
    one leads to. The presenter counts hands, then reveals the impact of every choice."""
    situation: str = Field(min_length=1, max_length=320)  # the possible issue, without giving the answer away
    question: str = Field(min_length=1, max_length=90)    # what the room decides
    options: list[QuizOption] = Field(min_length=2, max_length=3)
    takeaway: str | None = Field(default=None, min_length=1, max_length=180)   # one closing sentence after the reveal
    minutes: int = Field(default=2, ge=1, le=5)           # talking time for this question (the planner adds it up)

    @model_validator(mode="after")
    def one_choice_is_the_platforms(self) -> "Quiz":
        chosen = sum(o.platform for o in self.options)
        if chosen != 1:
            raise ValueError(f"a quiz marks exactly one option with 'platform: true' (the choice the demo shows), "
                             f"this one marks {chosen}")
        if len({o.label.strip().lower() for o in self.options}) != len(self.options):
            raise ValueError("the options of a quiz need different labels")
        return self


class Step(Strict):
    id: str = Field(pattern=IDENT)
    title: str = Field(min_length=1, max_length=60)
    feature: str | None = Field(default=None, min_length=1, max_length=FEATURE_MAX)   # the plain name of what this stage is about
    status: Status | None = None
    why: str | None = Field(default=None, min_length=1, max_length=WHY_MAX)   # what goes wrong without it (closing page)
    tech: str | None = None        # for the presenter only: the real names behind this step (1-60 characters)
    reality: str | None = Field(default=None, min_length=1, max_length=REALITY_MAX)   # what really happened ("Bij ons gebeurd")
    vdp: VdpState | None = None    # in the client's real platform today: as shown, partly, or not yet (see `_vdp_fits`)
    vdp_note: str | None = Field(default=None, min_length=1, max_length=VDP_NOTE_MAX)   # what is different there
    quiz: Quiz | None = None       # a question for the room before this step (see Quiz)
    say: str | None = Field(default=None, max_length=300)
    button: str = Field(min_length=1, max_length=40)
    inputs: list[Input] = []
    do: list[dict[str, Any]] = Field(min_length=1)
    show: list[dict[str, Any]] = []
    outcome: Annotated[str, Field(min_length=1, max_length=OUTCOME_MAX)] | OutcomeCheck

    @field_validator("tech")
    @classmethod
    def tech_is_one_short_line(cls, value: str | None) -> str | None:
        return _check_tech_line(value)

    @model_validator(mode="after")
    def feature_comes_with_status(self) -> "Step":
        _feature_and_status_together(self, f"step '{self.id}'")
        _vdp_fits(self, f"step '{self.id}'")
        return self


class Demo(Strict):
    intro: str = Field(min_length=1, max_length=300)
    setup: list[dict[str, Any]] = []
    steps: list[Step] = Field(min_length=2, max_length=8)   # 2-4 for a scenario, 3-8 for a flow (see Scenario)

    @model_validator(mode="after")
    def unique_ids(self) -> "Demo":
        step_ids = [s.id for s in self.steps]
        input_ids = [i.id for s in self.steps for i in s.inputs]
        for kind, ids in (("step", step_ids), ("input", input_ids)):
            if len(set(ids)) != len(ids):
                raise ValueError(f"{kind} ids must be unique within a scenario")
        return self


# what a scenario and a flow may hold: (demo steps, code blocks, minutes)
LIMITS = {"scenario": ((2, 4), (1, 3), 10), "flow": ((3, 8), (1, 8), 30)}


class Scenario(Strict):
    id: str = Field(pattern=KEBAB)
    kind: Literal["scenario", "flow"] = "scenario"
    group: str
    title: str = Field(min_length=1, max_length=60)
    promise: str = Field(min_length=1, max_length=110)
    feature: str | None = Field(default=None, min_length=1, max_length=FEATURE_MAX)   # what an ordinary scenario is about
    status: Status | None = None
    why: str | None = Field(default=None, min_length=1, max_length=WHY_MAX)   # what goes wrong without it (closing page)
    tech: list[str] | None = None  # for the presenter only: 1 to 8 keywords naming what the scenario really uses
    reality: str | None = Field(default=None, min_length=1, max_length=REALITY_MAX)   # what really happened ("Bij ons gebeurd")
    vdp: VdpState | None = None    # in the client's real platform today; a flow has none: its mark comes from its stages
    vdp_note: str | None = Field(default=None, min_length=1, max_length=VDP_NOTE_MAX)   # what is different there
    quiz: Quiz | None = None       # a question for the room before the scenario starts (see Quiz)
    minutes: int = Field(ge=1, le=30)
    environment: Literal["dev", "val", "prd"] = "dev"
    related: list[Related] = []
    problem: Problem
    idea: Idea
    code: list[CodeBlock] = Field(min_length=1, max_length=8)
    demo: Demo

    @field_validator("tech")
    @classmethod
    def tech_is_a_short_list(cls, value: list[str] | None) -> list[str] | None:
        return _check_tech_list(value)

    @model_validator(mode="after")
    def fits_its_kind(self) -> "Scenario":
        """A scenario is short (2-4 steps, 1-3 code blocks, 10 minutes); a flow is long (3-8, 1-8, 30)."""
        (low, high), (code_low, code_high), minutes = LIMITS[self.kind]
        name = "A flow" if self.kind == "flow" else "A scenario"
        hint = " Make it a flow (kind: flow) for more." if self.kind == "scenario" else ""
        _feature_and_status_together(self, "the scenario")
        _vdp_fits(self, "the scenario")
        if self.kind == "flow" and self.vdp is not None:
            raise ValueError("A flow has no 'vdp' of its own: its mark comes from the 'vdp' of its stages.")
        steps = len(self.demo.steps)
        if not low <= steps <= high:
            raise ValueError(f"{name} has {low} to {high} demo steps, this one has {steps}.{hint}")
        if not code_low <= len(self.code) <= code_high:
            raise ValueError(f"{name} has {code_low} to {code_high} code blocks, this one has {len(self.code)}.{hint}")
        if self.minutes > minutes:
            raise ValueError(f"{name} takes at most {minutes} minutes, this one says {self.minutes}.{hint}")
        if self.kind == "flow":
            for step in self.demo.steps[:-1]:
                if step.feature is None:
                    raise ValueError(f"In a flow every stage needs a 'feature' and a 'status', except the last one; "
                                     f"step '{step.id}' has none.")
        return self

    def vdp_mark(self) -> VdpState | None:
        """The mark at the client: a scenario's own; a flow's from its stages (all as shown, none, or partly)."""
        if self.kind != "flow":
            return self.vdp
        marks = [st.vdp for st in self.demo.steps if st.vdp]
        if not marks:
            return None
        if all(m == "as_is" for m in marks):
            return "as_is"
        if all(m == "missing" for m in marks):
            return "missing"
        return "partial"


class RoadmapExtra(Strict):
    """A row of the closing overview that has no demo of its own."""
    area: str = Field(min_length=1, max_length=40)
    feature: str = Field(min_length=1, max_length=60)
    status: Status
    note: str | None = Field(default=None, min_length=1, max_length=160)
    why: str | None = Field(default=None, min_length=1, max_length=WHY_MAX)   # what goes wrong without it


class RoadmapFile(Strict):
    """`_roadmap.yaml`: the text around the closing overview and the rows that have no scenario."""
    title: str = Field(min_length=1, max_length=60)
    intro: str = Field(min_length=1, max_length=300)
    closing: str | None = Field(default=None, min_length=1, max_length=300)
    extras: list[RoadmapExtra] = []


# --- the introduction ---------------------------------------------------------------------------------------------

class IntroPoint(Strict):
    """One sentence the room gets, alone. `say` is what the presenter tells with it; it never reaches the room."""
    text: str = Field(min_length=1, max_length=160)
    say: str | None = Field(default=None, min_length=1, max_length=400)


class IntroRow(Strict):
    """One row of a comparison: a topic and what each of the three columns says about it, shown one cell at a time."""
    topic: str = Field(min_length=1, max_length=60)
    cells: list[Annotated[str, Field(min_length=1, max_length=170)]] = Field(min_length=3, max_length=3)
    status: Status | None = None                                  # the badge on the last cell
    see: list[Annotated[str, Field(pattern=KEBAB)]] = Field(default=[], max_length=4)   # scenarios that show it
    # The chapter (group id) that tells this row: it is then shown when that chapter opens, not in the introduction.
    chapter: str | None = Field(default=None, pattern=IDENT)
    say: str | None = Field(default=None, min_length=1, max_length=400)


class IntroSection(Strict):
    """`points`: sentences, one press each. `compare`: three columns and rows told cell by cell (a row with a
    `chapter` is told when that chapter opens). `picture`: one visual, built up piece by piece. `path`: the chapters
    in order, each with the moment in a project's growth it is about (taken from `_groups.yaml`)."""
    id: str = Field(pattern=KEBAB)
    title: str = Field(min_length=1, max_length=70)
    kind: Literal["points", "compare", "picture", "path"] = "points"
    points: list[IntroPoint] = Field(default=[], max_length=6)
    columns: list[Annotated[str, Field(min_length=1, max_length=40)]] = []
    rows: list[IntroRow] = Field(default=[], max_length=12)
    visual: Visual | None = None
    build: bool = True              # a picture: False shows it whole in one press, True builds it piece by piece
    say: str | None = Field(default=None, min_length=1, max_length=400)   # with a picture or the path, for the presenter

    @model_validator(mode="after")
    def _shape(self) -> "IntroSection":
        if self.kind != "picture" and self.visual is not None:
            raise ValueError(f"A section of kind '{self.kind}' has no 'visual'.")
        if self.kind in ("picture", "path"):
            if self.kind == "picture" and self.visual is None:
                raise ValueError("A section of kind 'picture' needs a 'visual'.")
            if self.points or self.columns or self.rows:
                raise ValueError(f"A section of kind '{self.kind}' has no 'points', 'columns' or 'rows'.")
            return self
        if self.kind == "points":
            if not self.points:
                raise ValueError("A section of kind 'points' needs at least one point.")
            if self.columns or self.rows:
                raise ValueError("A section of kind 'points' has no 'columns' or 'rows'.")
        else:
            if len(self.columns) != 3:
                raise ValueError("A section of kind 'compare' needs exactly three 'columns'.")
            if not self.rows:
                raise ValueError("A section of kind 'compare' needs at least one row.")
            if self.points:
                raise ValueError("A section of kind 'compare' has no 'points'.")
        return self


class IntroFile(Strict):
    """`_intro.yaml`: what the presenter tells before the first scenario, in sections that build up one press at a
    time: plain points, and comparisons of three columns."""
    kicker: str | None = Field(default=None, min_length=1, max_length=60)
    title: str = Field(min_length=1, max_length=90)
    lead: str | None = Field(default=None, min_length=1, max_length=300)
    minutes: int | None = Field(default=None, ge=1, le=60)        # how long the introduction takes in the general talk
    sections: list[IntroSection] = Field(min_length=1, max_length=8)

    @model_validator(mode="after")
    def _unique(self) -> "IntroFile":
        ids = [s.id for s in self.sections]
        if len(ids) != len(set(ids)):
            raise ValueError("Two sections have the same id.")
        return self


# --- group and glossary files ------------------------------------------------------------------------------------

class Group(Strict):
    id: str = Field(pattern=IDENT)
    title: str = Field(min_length=1, max_length=60)
    blurb: str = Field(default="", max_length=200)
    scenarios: list[str] = Field(default_factory=list)   # the scenario ids of this group, in the order they are shown
    # A group is a chapter of the presentation. `growth`: the moment in a project's growth it is about; `why`: why
    # that hurts (what the room gets when the chapter opens, each with an optional `say` for the presenter).
    growth: str | None = Field(default=None, min_length=1, max_length=160)
    why: list[IntroPoint] = Field(default=[], max_length=4)
    # How long the chapter takes in the general talk (its opening and one slide per scenario), in minutes. The
    # scenarios themselves, with their questions and demos, are extra: the presenter dives in when there is reason to.
    minutes: int | None = Field(default=None, ge=1, le=90)


class GroupsFile(Strict):
    groups: list[Group] = Field(min_length=1)


class GlossaryFile(Strict):
    terms: dict[str, str]

    @field_validator("terms")
    @classmethod
    def explanations_are_short(cls, terms: dict[str, str]) -> dict[str, str]:
        too_long = [t for t, text in terms.items() if not text.strip() or len(text) > 400]
        if too_long:
            raise ValueError(f"explanations must be 1 to 400 characters: {', '.join(too_long)}")
        return terms


# --- API request bodies ------------------------------------------------------------------------------------------

class RunBody(Strict):
    inputs: dict[str, Any] = {}


class ModeBody(Strict):
    mode: Literal["live", "replay"]


class FeederBody(Strict):
    running: bool


class AskBody(Strict):
    question: str = Field(min_length=1, max_length=500)
    here: str | None = Field(default=None, max_length=80)   # the scenario the presenter is on, when there is one
