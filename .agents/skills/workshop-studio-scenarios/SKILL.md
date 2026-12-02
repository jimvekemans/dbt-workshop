---
name: workshop-studio-scenarios
description: >-
  How to add or change a scenario of the Workshop Studio (infrastructure/workshop-studio): choosing a scenario that
  fits (inside dbt or about the tooling around it: CI, releases, access, documentation, the developer toolbox), the
  four-part scenario file (also as a long "flow" with status labels and the closing page), the question for the room,
  the story around the scenarios (the introduction, the chapters of `_groups.yaml`, the comparison with dbt Cloud, what
  reaches the audience screen and what stays with the presenter, side trips and the technical deep-dive), the content
  rules for a non-technical audience, the demo building blocks (actions, evidence, inputs, honest outcomes, clean-up),
  patches, adding a backend action or evidence type, and the loop of validating, running live, recording, capturing and
  persona-reviewing. Use it whenever a scenario, demo step, question, chapter, introduction text, scenario text,
  glossary term, patch or studio action is added, changed, debugged or reviewed, or when someone asks what the studio
  can demonstrate or how the talk is built.
---

# Adding a scenario to the Workshop Studio

The studio (`infrastructure/workshop-studio/`, http://localhost:8085) presents short scenarios to people with **no data
background**. Its own README documents the engine, the data feeder and every option of the file format; read the
section "Add a scenario" there for field-level detail. This skill is the working method and the rules that are not
obvious from the code.

## 1. What a scenario is

One idea, told in four parts, in three to four minutes:

| Part | Field | Answers |
|---|---|---|
| 1 What goes wrong | `problem` | What happens **without** the idea, and what it costs whom |
| 2 The idea | `idea` | How it is prevented, in three sentences and one picture |
| 3 The code | `code` | The few real lines that make it work |
| 4 Live demo | `demo` | Proof on the real stack, in at most three steps |

Hard requirements:

- **Independent.** It starts from the home page, after any other scenario, in any order. The engine cleans up what
  the previous demo touched and checks the baseline before "Getting ready". A dependency on another scenario is only
  a `related` link with one plain sentence; the scenario itself stays understandable alone.
- **Short scope.** If the demo needs more than three steps or a step longer than about 30 seconds, the scenario is
  two scenarios, or the slow part belongs in `demo.setup` (getting ready, at most about a minute). The exception is a
  **flow** (`kind: flow`): one long walk through several stages of one route (3 to 8 demo steps, 1 to 8 code blocks, up to
  30 minutes), where every stage says whether it is in place today or a next step. Use a flow only when the stages belong
  together; an ordinary scenario stays short.
- **The demo proves the promise.** Every claim in the text must be visible in the evidence on screen. If the stack
  cannot show it, change the claim, not the wording around it.

### Choosing one

A good candidate has (a) a harm the audience recognises without explanation (a wrong number in a meeting, a late
report, a colleague blocked), (b) one mechanism in the stack that prevents it, and (c) evidence that changes visibly
when that mechanism is switched on or used.

Scenarios need not be about dbt models. The stack offers at least these subjects:

| Area | Where it lives | Existing scenarios |
|---|---|---|
| One subject from start to finish (kind `flow`, one per chapter where it fits) | several mechanisms of one route, every stage marked "in place today" or "next step" | `rehearsing-a-change`, `developers-toolbox`, `from-change-to-package`, `guards-inside-every-run`, `the-night-steered-from-airflow` |
| Feeds that change, arrive late or broken | feeder conditions, source freshness, Airflow variables | `switchover-date`, `late-delivery`, `skip-one-table`, `strict-where-it-matters` |
| Working on code safely | developer image, per-developer prefixes, pre-commit, CI verify | `same-toolbox`, `own-workbench`, `house-rules`, `checked-before-merge`, `only-what-changed` |
| Releasing | tags, packaged versions, release branch, manual production job, docs sites, drift audit, database roles | `numbered-versions`, `back-in-seconds`, `docs-match-version`, `docs-front-page`, `one-team-not-ready`, `production-waits`, `no-secret-fixes`, `right-keys-only` |
| The nightly run | failure mail, retry from failure, blue/green reload, run logbook (afterwards, and live while the load runs) | `one-clear-mail`, `redo-only-what-failed`, `rebuild-without-downtime`, `every-run-on-record`, `watch-the-night-live` |

Before writing, check that the mechanism really exists and behaves as you think: read the CI file, the DAG or the
macro, and run the thing once by hand through the studio API. Several first drafts claimed things the stack did not
do (a notification that was never sent, three developers where the demo had two).

## 2. Files

| What | Where |
|---|---|
| The scenario | `scenarios/<id>.yaml` (file name = id, lower case with dashes) |
| Its place in the story | `scenarios/_groups.yaml`: the groups are the chapters, in the order a project grows; add the id to one chapter's ordered `scenarios` list (section 4d) |
| Words that need explaining | `scenarios/_glossary.yaml`, used as `[[term]]` in body text |
| The question for the room | the `quiz` block in the scenario file (scenario or step), pages `#/quiz` and `#/quiz/<id>[/<step>]` |
| What really happened at the client | the `reality` line in the scenario file (scenario or step), shown as "Bij ons gebeurd"; facts in `client-history-report.md` |
| Whether the client has it today | `vdp` and `vdp_note` in the scenario file (ordinary scenario or step), shown as "Bij VDAB: ..."; evidence in `client-vdp-coverage.md` (section 4c') |
| The introduction (what the workshop is about, before the first scenario) | `scenarios/_intro.yaml` (optional), route `#/intro`; fields in the studio README, section "The introduction" |
| The closing page (what is in place today, what comes next) | `scenarios/_roadmap.yaml` (optional), route `#/roadmap` in the frontend |
| Code a demo commits to GitLab | `patches/<name>/_patch.yaml` (`title`, `message`, `ops` with `path` / `find` / `replace`, or full files) |
| What the demo showed last time | `recordings/<id>.json`, written by every successful live step |
| Actions, evidence, cleaners | `backend/studio/actions/*.py`, `backend/studio/evidence.py`, contract in `actions/base.py` |
| Plain words for technical names | `backend/studio/names.py` |

`scenarios/` and `patches/` are mounted read-only into the container and read at start-up: after an edit, restart
with `make up S=workshop-studio`. A file that does not validate stops the app from starting.

## 3. The file

Copy the closest existing scenario. Skeleton; its comments are the house rules (section 4), which for some fields are
tighter than the schema (`backend/studio/models.py`, see the list below the skeleton):

```yaml
id: only-what-changed            # = file name
kind: scenario                   # optional: scenario (default) | flow (a long scenario, see section 1)
group: changes                   # a group id from _groups.yaml
title: ...                       # <= 60 characters, no [[term]]
promise: ...                     # <= 110 characters: the benefit in one sentence
minutes: 3                       # scenario: at most 10, flow: at most 30
feature: ...                     # optional, with status: the plain name (<= 50 characters) of the one thing it is about
status: today                    # optional, with feature: today (in place today) | next (a next step)
why: ...                         # optional, only with feature + status: what goes wrong without it, <= 140 characters (closing page)
tech: [..., ...]                 # optional, for the presenter: 1 to 8 keywords (<= 40 characters each), the real names behind it
reality: ...                     # optional: what really happened at the client, one fact in <= 7 words ("Bij ons gebeurd", 4b)
vdp: partial                     # as_is | partial | missing: in the client's real platform today? (not on a flow, section 4c')
vdp_note: ...                    # what differs there, <= 7 words; required with partial
environment: dev                 # dev | val | prd: where the demo runs unless an action says otherwise
related:
  - {id: checked-before-merge, why: "One plain sentence, <= 160 characters."}

quiz:                            # optional: the question for the room before the scenario starts (section 4a)
  situation: ...                 # the possible issue in 2 to 4 sentences of <= 7 words, without giving the answer away
  question: ...                  # what the room decides, <= 7 words
  options:                       # 2 or 3
    - {label: ..., impact: ..., tone: bad}                   # label and impact <= 7 words each, tone: good | warn | bad
    - {label: ..., impact: ..., tone: good, platform: true}  # exactly one: the choice the scenario stands for
  takeaway: ...                  # optional, <= 7 words: what to remember
  minutes: 2                     # talking time, 1 to 5 (default 2)

problem:
  headline: ...                  # the harm, <= 7 words
  story: |                       # 40 to 90 words, a concrete little story
  cost: ...                      # who loses what, and how much
  visual: {type: timeline | flow | compare, ...}

idea:
  headline: ...                  # the idea, <= 7 words
  points: [..., ..., ...]        # exactly three short phrases, <= 7 words each
  visual: {type: flow, nodes: [...], links: [[a, b], ...]}   # exactly one node with state: fix

code:                            # one to three blocks (a flow: one to eight)
  - title: ...                   # plain words
    status: today                # optional badge: today | next
    file: models/.../x.sql       # in the dbt project, or one of the two other roots below
    file_label: ...              # plain words for what the file is
    from: "text of the first line"
    to: "text of the last line"
    max_lines: 12
    notes:
      - {line: "text inside the block", says: "What the line does, <= 7 words."}

demo:
  intro: ...                     # what will be shown; no instructions to the presenter, no URLs
  setup: [ {action: ...}, ... ]  # "Getting ready": slow preparation goes here
  steps:
    - id: first
      title: ...
      feature: ...               # optional, with status; in a flow every step has both, except the last one
      status: today              # today | next
      why: ...                   # optional, only with feature + status: what goes wrong without it, <= 140 characters
      tech: ...                  # optional, for the presenter: one line (<= 60 characters) with the real names behind this step
      reality: ...               # optional: what really happened at the client around this stage (section 4b)
      vdp: as_is                 # as above, per stage; the flow's own mark is taken from its stages
      vdp_note: ...
      quiz: {...}                # optional: the question for the room before this stage (same fields as above)
      say: ...                   # at most two short sentences, no duration (the app shows "Usually about N s")
      button: ...                # says what will happen
      inputs: []                 # day | number | choice | toggle, each with label, default and help
      do: [ {action: ...}, ... ]
      show: [ {type: ..., title: ..., caption: ...}, ... ]
      outcome: ...               # a sentence, or {check, good_when, good, not_quite}
```

Where the schema is wider than the house rule: a demo takes 2 to 4 steps (house: at most three; a flow 3 to 8); `max_lines` is 1 to 80
(house: 12); a block takes 1 to 4 notes of up to 200 characters (house: 2 to 4 notes of at most 7 words); a headline
may be up to 90 characters (house: 7 words, section 4 rule 0); `say` up to 300 characters (house: two short sentences); a flow may have
at most one `fix` node (house: exactly one). `tech` (a scenario: 1 to 8 keywords of 1 to 40 characters; a step: one line of 1 to 60 characters) is checked in plain
sentences too. Fill it from what the scenario really uses (its code blocks, actions, patches and the project files): the
exact names of macros, flags, selectors, jobs, Variables, DAGs and files, and nothing the code does not confirm.
Enforced as written: title, promise, the `related` sentence, the story's
40 to 90 words, exactly three points (each up to 160 characters), one to three code blocks (flow: one to eight), flow
label length, and for `feature` / `status` / `kind` the rules above (the pairing, `feature` up to 50 characters, a flow's
step limits; `--check` says each violation in a sentence).

The closing overview (the last page of the studio, `#/roadmap`) is `scenarios/_roadmap.yaml`: `title`, `intro`,
optional `closing`, and `extras: [{area, feature, status, note, why}]` for rows without a demo (an extra may always have
`why`; a step or scenario only with `feature` and `status`). The page shows a row's `why` as "Without it". Its rows come
from the `feature` and `status` of flow steps and ordinary scenarios, in the order of `_groups.yaml`; the extras are
grouped by `area`.
Write `feature` as a plain noun phrase ("Automatic data checks", never a tool name) and mark honestly: `today` only
when the demo itself shows it working.

A code block's `file` names one of three roots (`_block_path` in `backend/studio/catalog.py`); anything else fails
validation:

| Root | `file:` | Real example |
|---|---|---|
| The dbt project | a path inside it | `models/edw_dv_bdv/dummy_reload_hkey_mod.sql`, `.gitlab-ci.yml` |
| Database setup files | `../infrastructure/singlestore/<name>` (also `.sql.tmpl`) | `../infrastructure/singlestore/init_env.sql.tmpl` |
| Developer image recipe | `dev-image/<name>` | `dev-image/Dockerfile` |

The last two take a plain file name only (no sub-folder, no other `..`, nothing hidden) and have no GitLab link.

Visuals: `timeline` (5 to 8 `days` with `label`, `state`, `note`, optional `marker: {after, label}`), `flow` (3 to 6
`nodes` with `id`, `label` <= 30 characters, `state` ok/bad/warn/idle/fix, `note`; every box needs an arrow in and
out except the first and last; alternatives are a fork that joins again), `compare` (`left` / `right` with `title`,
`state`, `items`). Templating in any string: `{{ env }}`, `{{ db('im_dimensional') }}`, `{{ inputs.<id> }}`,
`{{ day(-4) }}` (today plus n days), `{{ value }}` inside an outcome.

## 4. Content rules

These came out of two rounds of review by people without a data background. They are not style preferences: each
one fixed something a reviewer could not follow.

0. **At most 7 words per item on the audience screen** (the owner's rule of 2026-12-02: "each item listed should be at
   most 7 words and that's already for exceptional cases where every word is crucial"). Aim for 3 to 5. It holds for
   every text that reaches the room: title, feature, headlines, cost, each point, each box label and note of a
   picture, captions, code titles, file labels and notes, step titles, evidence titles and captions, outcomes, the
   `say:` lines inside actions and the `because` of a wait, each sentence of a question's situation, the question,
   each choice and impact, the takeaway, `reality`, `vdp_note`, the introduction's titles, points, columns and cells,
   the chapters' titles, growth and why, the closing page's sentences and features, and every glossary explanation.
   The same short text serves the presenter: the presenter-only fields (`problem.story`, a step's `say`, `demo.intro`,
   `tech`, `why`, `related`) keep their room. Drop the practice webshop's departments and people ("de pakjesdienst",
   "de klantendienst", "het management") when the principle stands without them: the talk is about principles, how
   they solve problems and how they are built. `python -m studio.catalog --check` lists every item over the limit
   (`backend/studio/wordcap.py` says how words are counted) and fails on them.

1. **Only claim what the screen shows.** Every number, weekday, name and count in a sentence is on a card next to it
   and matches it. Never write a number the system can change (row counts, order counts): use the object `outcome`
   with `{{ value }}` or point at the card.
2. **Honest outcomes.** Where an input can lead to a result that does not match the plain sentence, use
   `outcome: {check: "<one-number read-only SQL>", good_when: zero|positive, good: ..., not_quite: ...}`.
3. **One word per thing**, the everyday one, across title, text, captions and legends: feed, table, report, check,
   rehearsal, nightly load, version, release, robot, proposal, package, toolbox. Environments are written
   development, validation, production (never dev, val, prd).
4. **No technical identifiers in visible text**: no tool, branch, job, file, account or database names. The backend
   moves them to "Technical details"; scenario text must not bring them back. The one exception is the field `tech`
   (scenario keywords and a step's line): it is for the presenter, drawn small and monospace, and can be switched off with
   "Technical names" in the top bar. It must never carry an explanation the audience needs; the plain text has to work
   without it. Words that cannot be avoided go into
   the glossary and appear as `[[term]]`, never in a title, promise or headline.
5. **Part 1** names the harm concretely: who, what they lose, how much. **Part 2** has exactly three short phrases that
   do not repeat the headline, and a flow with exactly one `fix` box.
6. **Code blocks** show real instructions (not comment prose), at most 12 lines, starting and ending at a statement
   boundary, with 2 to 4 notes of at most 7 words. Never say the code is simple.
7. **Step text** is for the audience: no "Say:", no stage directions, no durations, no URLs. Captions tell the
   viewer where to look ("Look at the Development row").
8. **Counts in sentences use the words of the list next to them** ("1 failed, 2 not run", not "three failed").
9. **Status labels are promises.** A stage or block marked "In place today" must be what the demo really shows; what is
   only planned is "Next step". The audience reads the two badges as "works now" and "does not work yet".

## 4a. The quiz

Every ordinary scenario has one question for the room (top level, before `problem:`) and every stage of a flow that has
a `feature` has one (in the step, before `say:`); a flow has none at the top level and its last, "everything on" stage
has none. The presenter shows the situation and the choices, counts raised hands, then reveals what each choice leads
to, and the demo proves it. The studio README, section "The quiz", says how the screens work. The rules:

1. **Only what the scenario supports.** Read `problem`, `idea`, the step's `say`, captions and `outcome` first. A number,
   name or cost comes from that text or is left out.
2. **The situation does not give the answer away.** It sets the scene (who, when, what is about to go wrong) and never
   names the mechanism. For a stage it is readable without the other stages.
3. **One concrete decision** as the question ("Wat doe je vannacht met de load?"), never "what is best?".
4. **Every choice earns its place.** A question is only worth asking when the room can disagree, or laugh. Each option
   other than the platform's is one of two things:
   - *tempting*: something a reasonable team would do, with a real advantage that its impact names before the price
     ("Niemand kan het nog vergeten. Maar ..."). Good sources: the cheaper manual habit, the other automatic design,
     the stricter or the looser rule, doing it later.
   - *openly funny*: absurd on purpose and told deadpan, in the same form as the serious options ("De afzender de
     kolomnamen laten voorlezen aan de telefoon"). Its impact still lands on the harm of the story.

   Never a dull wrong answer ("do nothing", "trust it", "wait until someone notices"): it makes the answer obvious and
   the question worthless. A question with one clear answer is allowed only when its other options are funny (the
   owner's rule of 2026-11-30); give it `minutes: 1` and keep such questions a minority (today 5 of 54, and 5 more have
   one funny option next to a tempting one). An option whose impact begins "Vandaag:" (rule 5) may be plain: it
   tells the room what the platform still lacks. Two questions never ask the same decision with the same choices.
   Labels of one question have the same form (infinitive phrases) and about the same length, so wording never betrays
   the answer. Two options when there are two routes; a third only when it is tempting or funny. Vary where the
   `platform: true` option stands.
5. **`platform: true`** is the choice the scenario or stage stands for (its `feature`, what the demo shows). For
   `status: next` that is the step the platform does not have yet; another option is then how it goes today and its
   impact may begin with "Vandaag:". Without a `status`, do not claim how it goes today.
6. **Honest impacts.** Say what happens to whom, also the price of the platform's own choice. `tone: good` works out,
   `warn` works at a real price or with a risk left, `bad` is the harm of the story. A defensible trade-off is `warn`.
7. **Language** as everywhere (section 4 and `references/vlaams.md`): no technical identifiers; `[[term]]` at most once,
   only in `situation`, `impact` or `takeaway`.

The quiz page adds up `minutes` plus the scenario's (or the stage's share of the flow's) time, so keep `minutes` honest:
1 for an obvious one, 3 for a real discussion.

## 4b. "Bij ons gebeurd": what really happened

The stories and the demos are about a practice webshop. The optional `reality` line (on a scenario, or on a stage of a
flow) says in one or two sentences what really happened on the client's own platform around the same idea. The app
shows it under the heading "Bij ons gebeurd": after the answer of the question is revealed (never before), in part 1
under "Wat het kost", and in the step card of a stage (once that stage's question was asked or skipped). The rules:

1. **Only what the history proves.** Every line comes from `client-history-report.md` (repository root; details in
   `client-history/`). No line without an occurrence there: leave the field out. When the report says "inferred" or
   "about", the line does not state it as a fact.
2. **Numbers, no dates.** Counts and durations are wanted ("15 van de 20 wijzigingen", "97 dagen"). No dates, release
   numbers, ticket numbers, table, tool or file names, and no person or team: the room must recognise the situation
   without anyone being pointed at. (The owner's choice of 2026-11-26.)
3. **It is not the practice story.** Rule 1 of section 4 (only claim what the screen shows) holds for everything
   else; this line is the one place that talks about something the demo does not show, and its heading says so. It
   never repeats or corrects the webshop story, and it never contradicts the status label next to it: a `next` stage
   does not get a line that says the thing exists.
4. **It adds to the question it follows**: the real price of the platform's own choice ("wat eruit gaat, moet er bij
   de volgende release opnieuw uit") is worth more than a confirmation that the idea is right.
5. **Language** as everywhere (`references/vlaams.md`): plain spoken Flemish, past tense for what happened, one fact in
   at most 7 words (section 4, rule 0).

After a new export of the client repository, redo the analysis before trusting these lines: several are about a
state that changes (what is in the newest release, how many checks can stop a load).

## 4c'. "Bij VDAB": is it in the client's platform today

Every ordinary scenario and every flow stage with a `feature` says whether its idea is in the client's real platform
today: `vdp: as_is` ("Bij VDAB: zo in gebruik"), `partial` ("Bij VDAB: deels") or `missing` ("Bij VDAB: nog niet"), with
a `vdp_note` of what differs there. The room sees it: as the last press of the scenario's slide in its chapter, and in
place of the status badge on cards and stages. The rules:

1. **Judge the behaviour the scenario claims**, not the tool. Jenkins instead of GitLab CI, Artifactory instead of
   GitLab packages, four environments instead of three: still `as_is` when the scenario's text, code notes and outcome
   hold there.
2. **Only code that runs counts.** A macro nobody calls, a DAG that is not deployed, a document or a plan is at most
   `partial` (with the part that exists named) or `missing`. What is merged but not yet in production (the release
   being prepared) counts, and the note says so.
3. **Read the right copy of the client.** The full export (`vdp2.tar.xz`, 2026-11-24) holds the CI library,
   the images, the toolkits and the docs deployment, but its dbt project is the unmerged `feat/v2` branch. For the dbt
   project and its DAGs use the git export with history (`dbt-vdp-airgap-2026-11-26.tar.xz`): `main` is
   production, `release/2026_DROP26` the next release, `dev` the shared work.
4. **The mark agrees with `status`** (the validator refuses `today` + `missing` and `next` + `as_is`). When the evidence
   contradicts a status, fix the status and everything that leans on it: a quiz impact that starts "Zo gaat het
   vandaag:", an outcome or `say` that calls it a next step, a code block's badge, the closing page.
5. **The note is for the room**: plain Flemish, no tool, job, file or account names (section 4), no dates, at most
   160 characters, and it never repeats the `reality` line. Leave it out when `as_is` needs no comment.
6. **Keep the evidence**: every mark has a line in `client-vdp-coverage.md` with the file and line that prove it. After
   a newer export, redo the marks before trusting them.

## 4c. What reaches the room: the audience screen

The presenter can show a scenario on a second window, the audience screen, which builds a page up one press at a time
(the studio README, section "The audience screen", says how it works). It changes what a text has to do:

1. **The room never sees** `problem.story`, `demo.intro`, a step's `say`, `tech`, inputs or their `help`. They are the
   presenter's guidance. Nothing the room needs may stand only there.
2. **The room sees, each on its own:** `headline`s, `cost`, each of the three `points`, the boxes of a picture with
   their `note` and the `caption`, a code block's title, `file_label` and each note, a step's `title`, `feature` and
   badge, every evidence `title` and `caption`, the `outcome`, `reality`, and of a question every sentence of the
   `situation`, the `question`, each `label`, each `impact` and the `takeaway`. Each must make sense when it is the
   only new thing on the wall.
3. **A picture is told in its order**: a flow first box by box (a box holds only its label; stage by stage from left
   to right), then the note under each box in the same order, a timeline per group of equal days, a
   comparison left then right. Write box notes so that each adds one step of the story.
4. **A situation is shown sentence by sentence.** Keep its sentences whole and in the order they are told; a sentence
   that only makes sense after the next one does not work.
5. **A code note is read alone**, large, next to dimmed code: it names what the line does in the story, never "this
   line" without saying what.

## 4d. The story: introduction, chapters, where a scenario belongs

The presentation is one thread that follows the growth of a project, and one clicker leads through it (the studio
README, section "The story", has the fields). `scenarios/_intro.yaml` paints the general picture first: what a data
project does, why it matters, the path of the chapters, what the workshop covers (dbt-core and the SingleStore adapter,
open source and local, no real data, not dbt Cloud) and the three questions asked at every step. `_groups.yaml` holds
the chapters: today the team grows (`team`), every change touches someone else (`changes`), it has to run every night
(`daily`), the outside world changes (`sources`), more environments and teams (`releases`), keeping the platform clean
and safe (`platform`). The rules:

0. **A scenario is one slide of the talk and a dive.** In its chapter it gets one slide: the `headline` of its
   `problem` ("Wat loopt er mis"), the `headline` of its `idea` ("Het idee") and the picture of the idea, piece by
   piece. So those two headlines and that picture must carry the scenario on their own, in about four minutes of
   talking. The question, the four parts and the demo are what the presenter opens from the story rail when the room
   asks for more; the talk never depends on them. A chapter's `minutes` are its share of the 140-minute talk.
   The room is mostly non-technical (the owner's choice of 2026-12-01): technical depth is a side trip on request
   ("Techniek" in the story rail), which shows part 3 with the real names. Before it, the audience screen explains up
   to three `[[terms]]` of the scenario ("Om te kunnen volgen"), taken from its idea and its code notes in that order:
   so mark the words a non-technical listener needs there, and keep each glossary explanation readable aloud. The
   `tech` keywords and the file path appear on the wall only in that side trip.
1. **A scenario belongs to the chapter whose growing pain it answers**, not to the tool it uses. Inside a chapter the
   order goes from the simple idea to the deep dive: the short scenarios first or the flow where it tells the story
   best. A new chapter is justified by a new moment of growth, not by a new tool.
2. **A chapter opens with the pain, never with the solution.** `growth` is the moment ("Er komt een tweede developer
   bij"), `why` is what goes wrong then, in sentences the room recognises without knowing the tools. The solution is
   what the scenarios show.
3. **The comparison is told where it belongs.** A row of the comparison (what dbt Cloud brings, what a plain dbt-core
   project has, what was built at the client) names its `chapter` and is told when that chapter opens; only a row that
   fits no chapter stays in the introduction.
4. **The introduction and the chapter openings are the one place that names the tools.** The difference between
   dbt-core and dbt Cloud is their subject, so rule 4 of section 4 does not hold there. Everything else of section 4
   does.
5. **A cell is read alone**, large, next to its column name: one sentence, no "see above".
6. **The third column is honest.** A row gets `status: today` or `next` only when all of it is; a mixed row has no
   badge and its `say` tells which part is a next step. It never claims more than the status labels of the scenarios
   in its `see` list.
7. **The paid product is the yardstick, not the subject**: say what it brings in a plain sentence, without praise or
   blame, and only what is certain. The cells about it were written from memory, not from its documentation: check
   them when the product changes.
8. **`say` is the presenter's**: it may name macros, flags and anecdotes; it never reaches the room.

## 5. Demo building blocks

Actions (`do:` and `setup:` items; each validates its parameters at load time):

| Action | Use |
|---|---|
| `feed.condition`, `feed.deliver` | make a feed late, paused, dirty, duplicated, or in another format; replay the last n days |
| `airflow.set_variable`, `airflow.delete_variable`, `airflow.run_dag`, `airflow.retry_failed` | operator settings and runs (`expect: success \| failed`). `run_dag` with `watch_logbook: true` reads the run logbook about once a second while the run runs and returns `data.reasons` for a `result` card: up to three moments while the scheduler still calls the run busy (tables klaar / bezig, no checks yet) and one line after the end; `report: <model>` adds where that table is. No moment with the run's own live rows fails the step; it touches what a plain run touches |
| `airflow.wait_for_dag` | wait until the scheduler has read a setting that is read when a job's file is parsed (`dbt_dataset_dependencies`, `dbt_emit_asset_events`): `schedule: assets\|clock`, `has_tasks`, `lacks_tasks` (up to about 30 s; put it in `demo.setup`) |
| `airflow.unpause_dag` | switch a job on (the notice and the on-demand job are created paused); the cleaner `dag` pauses it again |
| `airflow.report_feeds` | `feeds: [orders, orders, carrier]` report in one by one (an asset event each, posted through the scheduler's container); `data.reasons` say what the nightly load still waits for |
| `airflow.wait_for_run` | wait for a run that started by itself (`after: <id of unpause_dag or report_feeds>`), say who started it and after how long |
| `airflow.announcements` | what the newest nightly run announced: how many tables and whether the named `tables` were among them (read-only) |
| `dbt.run` | a dbt command as the environment's robot, the CI robot or a developer; `explain: true` adds a line "Built 30 tables and ran 36 checks." for a `result` card, and for a chunked rebuild by swap the parts, the checks before the swap and the swap |
| `sql.exec` | one statement as a named account; needs `undo` when it changes something; `expect: refused` for access demos |
| `gitlab.branch`, `gitlab.commit` (a patch), `gitlab.merge_request`, `gitlab.merge`, `gitlab.wait_pipeline`, `gitlab.play_job` | proposals, rehearsals, numbered versions, the manual production step. `merge_request` takes `touches: [models:<env>:<model>, ci:copies]` for what the rehearsal may change outside its private copy (say it on the proposal: the harm happens when the pipeline runs, also if the step is never played). `wait_pipeline` returns `rehearsed` (the round with data and checks) and, once the first round has finished, `structure` (the empty round); `report_rehearsed: true` puts both in the summary |
| `git.revert_on_release`, `git.promote_release` | the release flow |
| `deploy.set_version` | point an environment at another packaged version |
| `precommit.run` | the formatter and rule checker on a patch |
| `docs.read_description` | what the published documentation of each environment says |
| `docs.read_front_page` | the generated front page of each environment's documentation: the version it names, when, and the counts of tables, checks, feeds and teams; `expect: running` fails when it names another version than the one that runs |
| `image.versions` | tool versions inside the developer toolbox and the production package |
| `toolbox.run` | what a developer (`as: developer:pu_devN`) or the development robot (`as: service`) does in the toolbox, in a throwaway container: `commands` with `expect: success \| refused \| failed`, `say` lines with `{facts}`, `must_contain`, `changes`; `auth: password \| file \| vault` for how the password arrives; `use_repository` for project files that are not packaged yet. Development only; the cleaner `toolbox` drops a developer's own copies, a robot run needs a `sql.exec` with `undo` registered first |
| `storage.versions`, `storage.environment_copy`, `storage.description`, `storage.catalogue_names`, `package.open` | read-only views of what a numbered version leaves behind: the numbers and their changes (`show: numbers \| codes \| stored`), the environment's stored copy and its note, a report's stored description, table names in the stored catalogue file (`compare_with: developer:pu_devN`), the sealed packages (`versions: [baseline, latest]`) |
| `mail.clear`, `wait` | housekeeping |

Evidence (`show:` items): `bars`, `number` (with `compare_to`), `table`, `tasks`, `pipeline`, `run_history`,
`freshness`, `versions`, `result` (plain lines, also from an action's `reasons` via `from_action`), `mail`, `stack`
(up, starting or down per service of the stack, the data of the home page's status row; no scenario uses it and the
frontend draws no card for it). Any item
takes `title` and `caption`; `before_of: <step id>` shows the same item of an earlier step as the "Before" picture.
An action may take `id: <name>`: its result is kept under that name, so a step that runs one action several times
(`toolbox.run` as two developers, or with and without a guard) shows each run with `result` and
`from_action: <name>`; `airflow.wait_for_run` finds its `after:` action the same way.

Clean-up is automatic: each action reports what it touched (`variable:dev:...`, `dag:dev:...`, `feed:...`, `git`,
`version:prd`, `models:dev` or `models:dev:<table>`, `developer:...`, `toolbox:dev:<user>`, `ci` or `ci:copies`, `sql`,
`mail`, `landing:dev`), and the matching cleaner undoes it before the next
scenario. A scenario never contains clean-up steps. Only `sql.exec` needs its own `undo`.

Prefer reusing these. New backend code is justified when the proof needs data the stack has but no action or
evidence exposes; it is not justified to decorate.

## 6. When new backend code is needed

- An **action** is a function registered with `@action("area.name", ParamsModel, label)` in `backend/studio/actions/`.
  It takes `(ctx, params)`, waits for the real end state with `ctx.wait_until` (never a fixed sleep), honours
  `ctx.check_cancel()`, and returns `Result(summary, details, touched, data)`. `summary` is one plain sentence
  (run it through the `names.py` helpers); everything technical goes to `details`. Whatever it changes must be in
  `touched`, also when it fails (`StepFailed(..., touched=...)`), and a registered `@cleaner(prefix)` must undo it
  idempotently.
- Return lines for the audience as `data["reasons"]` and show them with a `result` item: that needs no frontend work.
  A new **evidence type** or a new field that must be drawn means frontend work in `frontend/src/components/` and
  `frontend/src/api/types.ts`, with every new field optional (old recordings lack it).
- Parameter models forbid unknown keys, so a scenario cannot use an option before the backend has it: the app would
  refuse to start.
- Add unit tests in `backend/tests/` (fakes in `conftest.py`); the studio README, section "Tests", has the command (a
  throwaway container, run from `infrastructure/workshop-studio/`, not from the repository root).

## 7. The loop

Run everything from the repository root; the stack must be up (`make up`).

1. **Validate**: `docker exec workshop-studio python -m studio.catalog --check` (reads the files on disk; prints
   every problem at once).
2. **Restart** to load scenario, patch or backend changes: `make up S=workshop-studio`, then wait until
   `baseline.status` is `ready` in `curl -s -H 'Host: localhost:8085' http://127.0.0.1:8085/api/state`.
3. **Run it live** with the bundled runner (host `python3`, standard library only):
   `python3 .agents/skills/workshop-studio-scenarios/scripts/run_scenario.py <id>`.
   It prints getting-ready time and, per step, seconds, status, summary, outcome and whether each evidence item has
   data. Use `--set <step>.<input>=<value>` to try the wrong choices too: the outcome must stay true for them.
4. **Read the real evidence** (the recording, or `GET /api/state` after a step) and make every sentence match it.
5. **Prove independence**: run it between scenarios of other groups, then clean up, for example
   `run_scenario.py back-in-seconds <id> one-clear-mail <id> --cleanup`. Afterwards nothing is left behind, GitLab
   holds only the baseline (tag `v1.0.0`, no demo branches, no open proposals) and every environment runs `v1.0.0`.
6. **Recording**: the live runs above wrote `recordings/<id>.json`; replay mode plays it. Re-run live after any
   change to a step's `show` list, otherwise that step counts as not recorded.
7. **Look at it**: open the scenario in the browser, or capture every screen and control without one:
   `BASE_URL=http://127.0.0.1:8085/ SCENARIOS=<id> OUT=<folder> infrastructure/workshop-studio/frontend/e2e/run.sh`
   (Docker only; switches the app to replay while it runs and back afterwards).
8. **Review as the audience** (section 9), fix, and repeat from step 1.

## 8. Pitfalls that cost time

- Right after a commit GitLab still reports the previous pipeline, and the proposal's own commit id lags too:
  `gitlab.wait_pipeline` compares with the branch's newest commit. Do not work around it with a wait.
- Two accepted proposals seconds apart make GitLab cancel the first one's numbering, so both changes end up under
  one version number. Wait for the first number (`for: "tag:^v1\\.1\\.0$"`) before the second accept.
- What the state-aware rehearsal counts as "changed" is not what intuition says: one `.sql` file gives that table
  and its dependants, a description in a `.yml` file gave nothing, a project-wide `meta` gave most of the tables and a
  project-wide post-hook all of them. Measure it with a real proposal before writing a number or a reason into the text.
- A proposal is rehearsed in two rounds: `verify_structure` (changed tables and their direct dependants, empty, no checks)
  and then `verify_feature_to_dev` (data and checks, `needs` the first). The rehearsal may build in shared tables or leave
  copies in the rehearsal database even when the step that waits for it is never played: declare that with `touches` on
  `gitlab.merge_request`.
- A job log holds several `Processed:` lines; the one after `Finished 'build'` is the build.
- The run logbook (`<env>_vdp_mgmt.dbt_run_results`) is only written by Airflow runs. Do not use it to decide
  whether an environment is built. While the nightly load runs it holds live rows (`running`, then `success`, without
  `rows_affected` and without checks) that its end replaces; evidence read during a step sees them (`run_history`
  says "Loopt nog"), so a query on the newest run means "so far" until the step is done.
- "Seeded" means the 90-day baseline is there, not "the table has rows": the background feeder adds today's rows to
  an emptied table within a minute.
- Code blocks can only read the dbt project, `infrastructure/singlestore/` and `infrastructure/dbt-singlestore-dev-image/`
  (the last two by plain file name, see section 3).
- Durations vary run to run; the app shows the median of the recorded runs. Do not write them into text.
- Production is part of the practice stack, but keep demos out of it unless production is the point
  (`right-keys-only`, `production-waits`); the `version:prd` cleaner puts it back.

## 9. Review before calling it done

Checklist (each line was a real finding at least once):

- Does the demo prove the promise, or only assert it? Name the card that shows it.
- Every number in a sentence: where is it on screen? Do counts add up (built + not run = total)?
- Does it still read true with every input value, and in replay?
- Would someone who has never seen a pipeline understand each word in the title, the buttons and the captions?
- Does it run after any other scenario and leave nothing behind?
- Is each step under about 30 seconds and getting ready under about a minute?
- Every "in place today" mark (stage, block or scenario): which step or card shows it working? Every "next step": is it
  really not there? Does the closing page still read true?
- The quiz: after a change to the story, a step or a status, does the question still fit? Does each impact still say
  what the demo shows, and does "Vandaag:" only stand next to a `status: next`?
- "Bij ons gebeurd": is every number in the line in `client-history-report.md`, without a date or a name, and does it
  still agree with the status label next to it?
- "Bij VDAB": does the scenario or every stage with a `feature` have a `vdp` mark, is it backed by a line in
  `client-vdp-coverage.md`, and does its note say only what that line proves?
- The audience screen: walk the scenario with the audience screen open (or `ONLY_STAGE=1 SCENARIOS=<id>` of the
  capture harness). Does every press add exactly one thing, and does each make sense without the story?

**Sitting through the talk.** For the presentation as a whole (not one scenario), let reviewers experience only what
the room gets: capture the audience screen on the real studio (`CPUS=6 STAGE_W=960 STAGE_H=540 ONLY_STAGE=1 NO_TAB=1
BASE_URL=http://127.0.0.1:8085/ SCENARIOS=<the side trips> OUT=<folder> infrastructure/workshop-studio/frontend/e2e/run.sh`;
it plays recordings, nothing changes), take from `stage-index.json` the last slide of every frame in the order of the
talk, add what the presenter says with each (the `say` lines, a topic's story and points), and give two personas that
folder and nothing else: a non-technical analyst and a practitioner. On 2026-12-01 they asked for opposite things
(plain words and a human opening; the real mechanism), which is why technical depth is a side trip with its own
bridge slides. Their shared findings were about pace: an opening that starts too slowly, questions with one obvious
answer, a side trip that is too long, a closing page that is a list.

For a real check, give the YAML, the recording and the captured screens to a reviewer with a persona (some
technical knowledge, no data background) who must not edit anything and must return findings as
`id | severity | scenario | field | what is wrong | REPLACE WITH: exact text`, plus a verdict per scenario and a
short KEEP list. A second reviewer with a different job (finance, customer service, product) finds different things.
Apply the findings with a separate pass, re-record, and capture again.
