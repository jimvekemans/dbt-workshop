# Workshop Studio

The presenter's app for the workshop. It walks a non-technical audience through small scenarios (four parts each:
what goes wrong, the idea, the code, a live demo; there are 27 today in six chapters that follow the growth of a
project, see `scenarios/` and `_groups.yaml`; five of them are longer "flows") and ends with a closing overview of what is in place today and what comes
next. The live demo drives the real stack: it feeds data, triggers
Airflow, commits to GitLab, changes settings and shows what happens. Every scenario can be started alone, in any
order; whatever an earlier demo left behind is cleaned up first. A quiz goes with it: every scenario and every stage of
a flow has a question for the room (a situation, two or three choices, what each choice leads to), see "The quiz".

## Start it

It is part of the default stack (`make up`, service `workshop-studio`) and is published on
`http://127.0.0.1:8085` only (override with `WORKSHOP_STUDIO_PORT`). It holds the Docker socket, the GitLab root
token and the database root password, so never expose it. Requests need the header `X-Studio: 1` and a local `Host`.

At startup it checks the baseline (landing data, a deployed version, built tables in dev, val and prd) and repairs
what is missing; progress is in `GET /api/state` (`baseline`). It waits first until every environment's landing tables
exist (at most five minutes). On the very first start it is up long before bootstrap has created the tables and built
`dbt-vdp:v1.0.0`, so that first check cannot succeed: `make bootstrap` therefore ends by resetting the studio (see
"After `make reset`") and waiting until its baseline is ready. Getting ready (`prepare`) does that full check
(data, version and tables of every environment; the version read goes through the Airflow CLI and takes seconds)
only after start-up or a reset, after a failed or cancelled job, for an environment where a `version:` or `variable:`
leftover was just put back, and when the last full check is older than 10 minutes. Otherwise it runs a quick check:
one read-only SQL statement per environment, at the same time (every landing table holds rows older than 30 days, so the 90-day baseline and not just today's rows; the
working and report tables exist), well
under a second; an environment that fails it gets the full check and repair. A background feeder delivers one simulated day to every
environment each `STUDIO_FEED_SECONDS` (default 60) while no job runs.

The two "A" buttons in the top bar make all text smaller or larger. There are five sizes, labelled in Flemish: Extra
klein (scale 0.45), Klein (0.55), Normaal (0.65, the start), Groot (0.75) and Extra groot (0.85). The choice is kept in
the browser (`localStorage`, key `studio-text-size-v2`; the older key `studio-text-size` belonged to a different table of
sizes and is no longer read), so set it once on the machine and screen you present from. The base size also grows with
the width of the window (`html` in `frontend/src/styles/base.css`, whose fallback is the default 0.65); the sizes are in
`frontend/src/lib/textSize.ts` and repeated in `frontend/index.html`.

Next to them sits the switch "Technical names" (on at the start; `localStorage`, key `studio-tech-names`). It shows or
hides the small technical lines that the presenter, who owns the platform, can read at a glance: the real names of macros,
flags, jobs and files behind a scenario (see `tech` under "Add a scenario"). The scenario search matches those keywords
whether or not the lines are shown.

## Ask Claude ("Vraag het aan Claude")

Mid-talk, usually after a question from the room, the presenter types what it is about ("dynamic model excludes in the
daily run") and gets the places in the studio that deal with it. The button is in the top bar, the key is `?`, and the
scenario search offers it when it finds nothing. It lives in the presenter's window only: the audience screen never
shows it.

- **The answer**: one or two sentences (what the platform does about it, and how the items differ), then at most six
  items, most relevant first: a scenario, one stage of a flow, a chapter, or the introduction, the quiz page or the
  closing overview. Each item says where it sits in the talk, why it fits (with the real names: the Variable, the macro,
  the flag) and has the ways in as buttons: **Vraag** (the question for the room), **Scenario**, **Demo** (for a stage:
  **Live**, the demo at that stage) and **Techniek** (the code with its real names). The way in that fits the question
  best is filled in. A press goes there and closes the box; the last answer stays until the next question, so the
  question can be opened first and the demo afterwards.
- **Claude** reads an index of the whole catalog in one request (about 24,000 tokens, cached between questions): every
  scenario with its story, idea, question, "Bij ons gebeurd", code blocks, steps and the presenter-only `tech` and
  `say`, the chapters, the rows of the comparison and the closing overview. It answers with ids only; the backend drops
  an id that does not exist and a "Vraag" on an item without a question (`backend/studio/assistant.py`).
- **Setting it up**: put `ANTHROPIC_API_KEY=...` in `infrastructure/compose/.env` (not in git) or export it, then
  `make up S=workshop-studio`. The container needs internet during the talk. `STUDIO_ASK_MODEL` chooses the model
  (default `claude-opus-5-5`, asked at low effort: a lookup with a room waiting); `STUDIO_ASK_EFFORT` and
  `STUDIO_ASK_TIMEOUT` (seconds, default 40) exist too. If a safety classifier declines a question, the API reruns it
  on its fallback model in the same call.
- **Without a key, or when Claude does not answer** (no internet, a refused key, a timeout), the same box answers with
  a keyword search over the same index and says so in one line: a word that few items have counts for more than one
  that is everywhere, a hit in the real names or a title for more than one in the text. It works in English only where
  the real names are English, so use a word from a title or a technical name. It never fails the box.
- **The API**: `POST /api/ask {"question": "...", "here": "<scenario id, optional>"}` returns `{source: claude|keywords,
  answer, note, suggestions: [{kind, id, step, why, start}]}`; `ask` in `GET /api/catalog` says whether Claude is set
  up. The frontend turns ids into buttons in `frontend/src/lib/ask.ts`.

## The quiz

A question for the room belongs to a scenario (asked before it starts) or to one step of a demo (a stage of a flow). It
is the `quiz` block of the scenario file (see "Add a scenario"); today all 22 ordinary scenarios have one and so has
every stage of the five flows that has a `feature` (54 questions).

- **The question** (`#/quiz/<scenario>` or `#/quiz/<scenario>/<step>`) shows the situation, the question and the
  choices A, B (and C). People raise a hand; the presenter taps a choice once per hand, or presses A, B or C (Shift +
  the letter, or the minus button, takes one off). "Toon de impact van elke keuze" (or Enter) reveals what every choice
  leads to, with a mark (works out, has a price, goes wrong), which choice the room took, and the badge "In place
  today" or "Next step" with the feature's name on the choice the scenario stands for. Before the reveal nothing on the
  page names the scenario or the feature. Then "Bekijk het scenario" opens part 1, or "Bekijk het live" opens the demo
  at that step (`#/s/<id>/demo?step=<step>`); "Volgende vraag" goes to the next question of the route. Under the
  question a line for the presenter says whether the scenario's demo is ready and can get it ready while the room
  thinks (the same "getting ready" as the demo part).
- **"Bij ons gebeurd"** (the `reality` line of a scenario or a stage, see "Add a scenario"): what really happened at
  the client, next to the practice story of the webshop. It appears under the choices once the answer is revealed,
  never before, and also in part 1 of the scenario (under "Wat het kost") and in the step card of a stage (there it
  waits until the question of that step was asked or skipped, unless questions are switched off). Today 20
  ordinary scenarios and 20 flow stages have one; the facts come from `client-history-report.md` in the repository
  root.
- **"Bij VDAB"** (the `vdp` mark of a scenario or a stage, see "Add a scenario"): whether the idea is in the client's
  real platform today as shown ("Bij VDAB: zo in gebruik", green tick), partly ("Bij VDAB: deels", amber half circle) or
  not yet ("Bij VDAB: nog niet", grey empty circle), with a short note of what differs there. Where a scenario or stage
  has one, the mark takes the place of the "Vandaag al in gebruik" / "Volgende stap" badge (home card, step card, the
  stage's demo slide), and it also appears under the title of every part of the scenario, in the story rail (the
  scenario of the slide with its note, the others with the badge and the note as a tooltip) and as the last press of
  the scenario's slide in its chapter on the audience screen. A flow has no mark of its own: it is "zo in gebruik" when
  every marked stage is, "nog niet" when none is, otherwise "deels", and its note counts its stages ("4 van 7 stappen
  zo in gebruik, 2 deels, 1 nog niet."). On the closing page a row that is only partly there says so. Every scenario and
  every stage with a `feature` has one today; the evidence per mark is in `client-vdp-coverage.md` in the repository
  root.
- **Opening a scenario** that has a question, at part 1, shows that question first, until it was asked or skipped
  ("Overslaan"). "Direct naar de demo", a related link and the other parts open as before. Part 1 and each step card
  keep the question as one line: a button to ask it, or what the room chose. The switch for this is on the quiz page.
- **The quiz page** (`#/quiz`, linked from the top bar and from a card on the home page) lists every question per
  scenario with its minutes ("2 + 4 min": the question plus the demo; a stage gets an even share of its flow's time).
  Tick questions to make a route; the page adds the route up against the time of the session (120 minutes unless
  changed) and, once "Klok starten" is pressed, against what is left. The steps of a demo run in order, so a question
  about step 5 also counts the demo of steps 1 to 4. It also says how many questions were played and how often the room
  clearly chose what the platform does; the closing page repeats that sentence.
- **Where it is kept:** the route, the hands, the switch and the clock live in the browser only (`localStorage`, key
  `studio-quiz-v1`), like the text size. The backend serves the questions (in `GET /api/catalog` as `quiz` on a scenario
  and on its `steps`, and in `GET /api/scenarios/<id>`) and never the answers. "Nieuwe sessie: antwoorden en klok
  wissen" on the quiz page clears a rehearsal before the real session; the route stays.

## The story: introduction, chapters, closing

The presentation is one general talk that follows how a project grows, planned at about 140 minutes. "Next" on the
audience screen's clicker leads through it: the introduction, chapter after chapter, the closing overview. The
scenarios are folded into that talk: every scenario gets **one slide in its chapter** (what goes wrong, the idea, its
picture piece by piece). Its question for the room, its four parts and its live demo are **dives**: the presenter takes
one when the room asks or when a topic deserves more, and comes back to the slide the talk was on.

**The story rail** is the column on the right of the presenter's window (on the introduction, a chapter, a scenario
and a question; never on the audience screen; the arrow hides it, the choice is kept in `localStorage`,
`studio-story-rail`; there is none on a window narrower than 1100 px). It shows:

- "Volgens plan: minuut 46 van 140", and once the clock runs ("Klok starten", the same clock as the quiz page) how long
  the session is going and whether that is ahead of or behind the plan;
- the chapter, and "Bij dit onderwerp": the scenario of the slide the audience screen is on (or the scenarios a row of
  the comparison points at), each with **Vraag**, **Scenario** and **Demo** (a flow also lists the question and "Live"
  of each stage); under it the other scenarios of the chapter, with the same three ways in. A question that was asked
  carries a tick and what the room chose;
- on a scenario or a question: "Terug naar het verhaal", which opens the chapter on the slide it was left at.

"Scenario" opens part 1 without the question first (the question has its own button). The Back / Next bar at the end
of a scenario also leads back to its chapter.

**Side trips are told to the room.** The room is mostly non-technical, so the talk never depends on a side trip, and
a side trip never leaves the room behind:

- Leaving the talk (any of the buttons) first shows a slide "Even dieper": the title of the topic and "Waar het over
  gaat" (its idea in one plain sentence), and that the talk goes on afterwards. The first press then starts the trip.
- **Techniek** is the fourth button, for a listener who asks how it really works: the code of the topic (part 3: the
  real lines dimmed, one note lit at a time), and only then also the real names on the wall (the file's path and the
  scenario's `tech` keywords). Its leaving slide says "voor wie het technisch wil" and adds "Om te kunnen volgen": up
  to three words of the scenario that have a glossary explanation, so the rest of the room can follow the detour.
- Coming back shows "Terug naar het verhaal": the chapter, and "Waar we waren" with the topic and its idea. The next
  press shows the slide the talk was left on.

**The plan in minutes**: `minutes` of `_intro.yaml` (default 10), `minutes` of each group in `_groups.yaml` (default: 3
for the opening plus 4 per scenario) and 10 for the closing overview. Today: 10 + 18 + 15 + 24 + 18 + 30 + 15 + 10 =
140. The home page shows each chapter's share. Dives are extra: the plan is the talk without them.

**Chapters** are the groups of `scenarios/_groups.yaml`, in file order. Besides `id`, `title`, `blurb` and `scenarios`
a group may say (both optional; without them the group is a plain list as before):

- `growth` (up to 160 characters): the moment in a project's growth the chapter is about ("Er komt een tweede developer
  bij"), shown on the home page, on the path of the introduction and first when the chapter opens;
- `why` (up to 4 points, each `text` up to 160 and optional `say` up to 400 for the presenter): why that moment hurts.
- `minutes` (1 to 90): the time the chapter takes in the talk (see above).

Every chapter has a page, `#/c/<group id>` ("Open het hoofdstuk" on the home page). On the audience screen: a title
slide, the moment, the reasons one by one, its rows of the comparison cell by cell, the titles of what the chapter
shows, and then one slide per scenario (the headline of its part 1 as "Wat loopt er mis", the headline of its part 2 as
"Het idee", and the picture of part 2 piece by piece). Next at the end goes to the next chapter, after the last one to
the closing overview. On the page every scenario is a card with the same three ways in as the rail.

**The introduction** is `#/intro` ("Open de inleiding" on the home page, which also takes its kicker and title from
it). The content is `scenarios/_intro.yaml` (optional; without it there is no page and no card, and the home page keeps
its built-in title):

- `kicker` (up to 60 characters), `title` (up to 90), `lead` (up to 300; shown on the home card and on the page, not on
  the audience screen), and `sections` (1 to 8, each with an `id` in kebab case, a `title` of up to 70 and a `kind`).
- `kind: points` (the default): 1 to 6 `points`, each `text` (up to 160, what the room gets) and optional `say` (up to
  400: what the presenter tells with it, shown on the page only).
- `kind: picture`: one `visual` (the same three types as in a scenario: `flow`, `timeline`, `compare`), built up piece
  by piece, or whole in one press with `build: false` (for a picture the room knows at a glance), and an optional `say`.
- `kind: path`: no content of its own: the chapters in order, each with its `growth`, one per press; optional `say`.
- `kind: compare`: exactly three `columns` (labels of up to 40) and 1 to 12 `rows`: `topic` (up to 60), `cells`
  (exactly three, each up to 170, in the order of the columns), optional `status: today|next` (the badge on the last
  cell), `see` (up to 4 scenario ids that show it: links on the page), `say`, and `chapter` (a group id). A row with a
  `chapter` is told when that chapter opens; a row without one is told in the introduction, after the slide that names
  the three columns. That is how the difference with the paid product is made clear bit by bit, where it belongs.
- It is checked like the other `_*.yaml` files (`python -m studio.catalog --check`: unknown keys, lengths, a `see` or a
  `chapter` that does not exist, a `[[term]]` that is not in the glossary) and served as `intro` in `GET /api/catalog`
  (null without the file); a group's `growth` and `why` are in `groups`.

This is the one place where visible text names the tools (dbt-core, dbt Cloud, the adapter): the difference between
them is its subject. The scenarios keep their plain words.

## The audience screen (presenter mode)

**At most 7 words per item.** Every text the audience screen shows is at most 7 words, most 3 to 5 (the owner's rule
of 2026-12-02); the same short text is on the presenter's page. `python -m studio.catalog --check` lists every scenario,
introduction, chapter, closing-page and glossary text over the limit and fails on them; `backend/studio/wordcap.py`
says which fields count and how words are counted. Text the backend writes itself (the name of each action of a running
step, the lines of a result card) is kept as short; the audience screen leaves out each action's summary. A replayed
step says its outcome in the scenario's current words: the recording keeps the number its check read.

A page shows everything at once, and a room that reads ahead does not listen. So the presenter can open a second
window, the audience screen (`#/stage`, "Publieksscherm" in the top bar), drag it to the projector and press F for full
screen. It shows only what the presenter is talking about and builds up one press at a time; the presenter's own window
keeps the full pages (they are the guidance text). Nothing changes while it is not opened.

- **One press, one beat.** Every screen starts with a neutral title slide. Then:

  | Presenter is on | The room gets, in this order |
  |---|---|
  | a question | the situation, sentence by sentence; the question; choice A, B (, C) with the hands counted live; then the impact of each choice, the platform's choice with its badge, "Bij ons gebeurd", what the room chose and the takeaway |
  | part 1 | the headline; the picture piece by piece (a flow: its boxes stage by stage, then the note under each box in the same order; a timeline per group of days; a comparison left then right); its caption; "Wat het kost"; "Bij ons gebeurd" |
  | part 2 | the headline; the three points one by one; the picture piece by piece; its caption |
  | part 3 | per block: the title over the dimmed code; then one note at a time, with its line lit |
  | part 4 | per step: the title; while it runs the progress lines and the values chosen; every evidence card alone and large (a "Voor / Na" pair in two presses, side by side); the outcome; "Bij ons gebeurd" |
  | the introduction | per section its title, then each point, each piece of a picture or each chapter of the path; for a comparison its column names, then one slide per row that no chapter tells, cell by cell |
  | a chapter | the moment of growth; why it hurts, point by point; its rows of the comparison, cell by cell; the titles of its scenarios; then per scenario one slide: what goes wrong, the idea, its picture piece by piece |
  | the closing page | the intro; one slide per chapter (and one per area of rows without a demo) with what is in place today beside the next steps; the closing line |
  | leaving for a side trip, coming back | "Even dieper" with what the trip is about (a technical one also explains up to three words); "Terug naar het verhaal" with where the talk was |

  Never on the audience screen: the story of part 1, the demo's intro, a step's "Wat er gebeurt", inputs and buttons,
  technical names and details, the top bar, the clock and the line for the presenter. So `headline`, `cost`, `points`,
  the notes of a picture and of a code block, captions and `outcome` have to stand without the story.
- **The dock** (a row under the top bar while this window drives): "Op het scherm" (what the room sees), "Hierna" (what
  the next press shows, or why it waits), Vorige / Volgende, "Scherm zwart", the text size of the audience screen and
  "Stoppen". Each block of the page carries a small tag (on the audience screen now, shown, not yet); a click on a tag
  puts that block on the audience screen.
- **Keys** (in either window): PageDown / PageUp (a presentation clicker) and the right / left arrow move one beat;
  Space too, unless a button has the focus; `.` blanks the audience screen. Shift + arrow changes the part. A, B, C and
  Enter keep their meaning on a question. Next at the end of a page goes on (question, then the scenario or the step;
  part 1 to 4).
- **A mail** is shown at reading size and cut off where the slide ends (its top, where the answer is), never whole and
  small; the button to open it at full size is only on the presenter's page.
- **"Next" keeps a demo going.** When the next beat waits on a demo step, a press sets the demo up ("Demo
  klaarzetten", the audience screen says "De demo wordt klaargezet") or starts the step with the values chosen on the
  page, exactly like its own button; the dock's "Hierna" says which ("Demo klaarzetten", "Starten: <step>"). The
  room is taken to the running step the moment it starts; the evidence can be shown as soon as it runs, the outcome
  when it is done. A press only waits while something runs ("Wacht tot de stap klaar is") or when a step cannot start
  (an earlier step to finish, no recording). So the presenter never has to leave the audience window for a button.
- **It cannot show too much.** The impacts, the feature's name and "Bij ons gebeurd" stay closed until the answer is
  revealed, the outcome until the step is done. "Opnieuw vragen" or starting a demo again takes them off the audience
  screen too.
- **Where it is kept:** in the browser only (`localStorage`: `studio-stage-v1` the position, `studio-stage-alive` the
  audience window's sign of life, `studio-stage-intent` a key pressed there, `studio-stage-mirror` and
  `studio-stage-inputs` what the presenter's window knows of the running demo, `studio-stage-prefs` the text size). The
  backend knows nothing about it. Both windows must be in the same browser on the same address: open the audience screen
  with the button, not by typing another host name (`localhost` and `127.0.0.1` do not see each other). One window
  drives at a time: the one whose button was pressed last.
- With one screen only (a mirrored projector) there is no place for the presenter's window; that case is not built yet.

## The data

The studio is the only thing that fills the landing tables (`<env>_landing.raw_*`). There is no simulated calendar:
"today" is the real date, `{{ day(n) }}` in a scenario means today plus n days, and no row is ever stamped after the
current time. So the dbt checks that compare with the real clock (freshness, "not in the future") mean what they say.

- **Baseline (`seed`)**: the 90 full days before today plus today up to now. It is generated per calendar day from a
  fixed seed: the same day, conditions and seed always give the same rows and ids.
- **`feed.condition`** sets how a feed behaves from now on: `paused` (nothing arrives), `late_days: k` (each day's rows
  arrive k days later), `duplicate_pct`, `dirty_pct`, `bad_rows`, `bots`, and for the carrier `format` / `format_from`
  (the payload shape is chosen per day by the day the scan arrives).
- **`feed.deliver days=n`** means "the last n days (today counts as day 1) happen again under the conditions set now":
  the rows of those feeds that arrived on or after the start of that window are deleted and the window is generated
  again. Calling it twice gives the same table. A paused feed has nothing in the window, so its newest row is at least
  n-1 days old and the feed is late; rows that would arrive after now (late feeds) are not there yet.
- **Background**: every `STUDIO_FEED_SECONDS` the rows of today whose arrival time lies between the previous round and
  now are added under the current conditions. They are the same rows a later reseed would produce for that time span.
- **Clean-up**: `landing:<env>` reseeds the baseline, `feed:<env>:<feed>` resets that feed's conditions.
- `GET /api/state` shows today's date as `feeder.simulated_day` (the frontend shows it); the newest arrival per feed is
  in the feeder status.

## Where things live

| What | Where | Notes |
|---|---|---|
| Scenarios, groups, glossary, introduction, closing overview | `scenarios/*.yaml`, `_groups.yaml`, `_glossary.yaml`, `_intro.yaml`, `_roadmap.yaml` | bind-mounted read-only: edit, then restart the service. `_groups.yaml` lists each group's `scenarios` in the order they are shown (home page, "Scenario N of M", previous/next); every scenario file must be listed once, under its own group. `_roadmap.yaml` is optional (see "Add a scenario", step 5) |
| Code changes a demo commits | `patches/<name>/` (`_patch.yaml` plus full files) | bind-mounted read-only |
| Recordings | `recordings/<scenario>.json` | bind-mounted read-write; written after every successful live step |
| Touched set, feeder state, git baseline | volume `workshop_studio_state` at `/data` | |
| Backend | `backend/studio/` (`actions/`, `feeder/`, `engine.py`, `catalog.py`, `assistant.py`) | tests in `backend/tests/` |
| Frontend | `frontend/` | built into the image by the Dockerfile |

Code blocks are read from the dbt project (`/workshop/dbt-singlestore-workshop`), for the database setup files from
`../infrastructure/singlestore/<file>` and for the developer image's recipe from `dev-image/<file>` (`file:
dev-image/Dockerfile`; the folder `infrastructure/dbt-singlestore-dev-image` is mounted read-only at
`/workshop/dev-image`, setting `DEV_IMAGE_DIR`). The last two take a plain file name only (no sub-folder, no `..`,
nothing hidden) and have no GitLab link. A block is shown dedented (the whitespace all its lines share is removed; the
line numbers stay the file's) and `` ``double backticks`` `` of comment and docstring lines are stripped; a scenario's
`line:` still matches the text as it is in the file.

## After `make reset`

`make reset` drops and re-creates the environment databases and rebuilds `dbt-vdp:v1.0.0` from the project in the repo,
and then runs `docker exec workshop-studio python -m studio.reset` itself (the Makefile does; it only prints a warning
when the studio is not running or a demo is busy). Without that call the studio notices by itself: when every environment has lost its data, it forgets its saved state (what demos
left behind, the saved code baseline) the next time it checks the baseline, and an environment that had to be reseeded
also gets the baseline version deployed again, even when its `dbt_image_tag` setting is still there. To do it on
purpose, or when the studio keeps talking about something that is gone, forget the saved state and start a new check:

```bash
docker exec workshop-studio python -m studio.reset
```

It forgets what demos left behind, the feeder state and the saved code baseline, then the app checks data, version and
tables of every environment again (progress in `GET /api/state`, `baseline`; about 70 seconds when everything has to be
rebuilt, a few seconds when it is intact). A baseline check that is still running (the one from a cold start) is stopped and replaced by a new one. It
refuses with a plain sentence while any other job runs (a demo step, getting ready for a scenario, clean-up); wait or
press Cancel, then run it again. `docker exec workshop-studio python -m studio.reset --wait 600` also waits until the
baseline is ready and exits 1 when it fails or the time is up (that is what bootstrap runs). No file has to be deleted by hand and
the service does not need a restart. It uses `POST /api/reset` (with the `X-Studio: 1` header).

A request to open a scenario or to clean up that arrives while the baseline check runs waits for it (at most five
minutes, `waiting` in `GET /api/state` says so) instead of being refused.

Recordings in `recordings/` stay valid as long as a step's `show` types are unchanged; run each scenario once in live
mode to refresh them.

## Add a scenario

The method (choosing a scenario, the content rules, the run / record / capture / review loop, pitfalls) and a runner
script are in the skill `.agents/skills/workshop-studio-scenarios/`. The field-level reference:

1. Copy the closest `scenarios/<id>.yaml`; the file name is the id; pick a group from `_groups.yaml` and add the id
   to that group's `scenarios` list, at the place where it should appear.
2. Fill the four parts. Use only actions and evidence types that exist (`feed.*`, `airflow.*`, `dbt.run`, `sql.exec`,
   `gitlab.*`, `git.*`, `deploy.set_version`, `precommit.run`, `mail.clear`, `wait`, `docs.read_description`,
   `docs.read_front_page`, `image.versions`, `toolbox.run`, `storage.*`, `package.open`; evidence `table`, `bars`,
   `number`, `tasks`, `pipeline`, `mail`, `versions`, `result`, `freshness`, `run_history`, `stack`). `stack` is the
   check behind the status row of the home page (`stack` in `GET /api/state`, read every 10 seconds in Live mode, empty
   in Replay): per service (code storage, database, one scheduler per environment, mailbox, data delivery) a `status`
   `up`, `starting` or `down` and a plain `detail`; a service that cannot be reached is `down`, never an error. No
   scenario uses it and the frontend has no card for it. Cleanup is derived from what the actions touched; only
   `sql.exec` needs an `undo`. The touched kinds are undone in this order: `dag` (a job that was switched on is paused
   again), `variable`, `feed`, `sql`, `mail`, `git`, `version`, `developer`, `toolbox`, `ci`, `landing`, `models`
   (`models:<env>` rebuilds every table of the environment, `models:<env>:<model>` only that one; `ci:copies` drops what a
   rehearsal left in the rehearsal database). The cleaners of `git` and `version` also drop the stored packages of numbers
   that no longer exist and put the environment's stored copy back to what the original version stored.
3. Write for people who do not know the terms; technical words go in the glossary and appear as `[[term]]`.
   Optional fields (all of them may be left out):
   - `outcome` of a step is a sentence (`{{ value }}` is shown with thousands separators when it is a whole number: 3,432), or an object that is honest about the result:
     `{check: "select count(*) ...", good_when: zero|positive, good: "...", not_quite: "... {{ value }} ..."}`. The
     engine runs the one-number `check` (read-only, as root, 5 seconds) after the actions succeed and shows `good` or
     `not_quite`. A check that cannot run leaves the step done with "its result could not be checked".
   - an input's `help` is a sentence or, for a toggle, `{on: ..., off: ...}`; a `day` input may have
     `mark: {day: "{{ day(-4) }}", label: "..."}` (a tick on the slider, label up to 40 characters).
   - `bars` and `number` return `unit` (plural noun, or null): the item's own `unit:` or, failing that, a guess from the
     tables the query reads ("parcel scans", "orders", ...).
   - every sentence the UI shows has database accounts and databases in plain words (`studio/names.py`:
     `svc_dev_dbt` is "the development robot", `prd_edw_dv_bdv` is "the working tables of production"); the technical
     sentence goes to the details.
   - a `table` may have `footer: <line>` (returned as `footer`) and `unit:` on a column (returned in `columns`); it shows the technical name of a dbt check (`source_not_null_raw_olist_raw_olist_orders_order_id`) in
     plain words ("Orders feed: the order number is never empty", `studio/names.py`); the row keeps the technical
     name in its `details`.
   - `bars` return the bars oldest first, today last: `bars: [{key, label, today}]` next to `labels`/`series`; `run_history`
     returns per run `tables_built`, `tables_total` (tables in that run), `tables_not_run`, `tables_failed`,
     `tables_left_out` (project tables minus `tables_total`; the project's size is the largest model count of development's
     `target` and `target_drift_audit` manifests, the same source as the `rehearsed` total; 0 when unknown or for a retry), `checks_passed`, `checks_failed`, `checks_warned`, `checks_not_run`, `retry` (a small run that redid what the
     run before it left undone), `state` (`good|warn|bad`) and a `summary` ("30 of 30 tables built, 21 checks passed",
     "26 of 30 tables built, 4 tables and 2 checks not run, 1 check failed", "27 of 30 tables built, 3 left out on
     purpose, 14 checks passed", "Retry: 4 tables built, 3 checks passed"); built + failed + not run = `tables_total`. A
     nightly load that still runs (its live rows say `running`) also has `tables_busy`, counts those in `tables_total`,
     leaves nothing out and says "Loopt nog: 9 tabellen gebuild, 3 bezig"; the
     `pipeline` card lists jobs in the order they run and, when a verify job failed on a data check, `failures:
     [{kind: check|table, text, rows, details}]` read from the job log; `tasks` collapse bookkeeping steps into one row with a `count`, mark a skipped clean-up or failure-mail step of a run
     without any failed step `not_needed: true`, number repeated "Loading one part of the new copy" rows (`part`,
     `parts`) and say "Not run" for a step that never ran after a failed one;
     code blocks hide the literal after `IDENTIFIED BY` / `PASSWORD` / `password:` (`'••••••'`).
   - a `show` item may have `before_of: <earlier step id>`: the item at the same position and of the same type in
     that step is shown as the "Before" picture.
   - `gitlab.wait_pipeline` always returns `rehearsed: {tables, checks, tables_total, seconds, names}` in its result
     `data` when the proposal's pipeline has a finished `verify_feature_to_dev` job: `tables` and `checks` are read from
     dbt's closing line of that job (`Processed: 1 hook | 4 models | 3 tests`), `seconds` is dbt's own build time from
     the closing line of the build (`Finished 'build' ... [1.9s]`, a number, null when absent), `names` are the plain
     names of the rehearsed tables via `names.model_title` (at most 6, then one entry "and N more"), and
     `tables_total` is the number of models in the manifests of development (the larger of the last run's and the
     drift audit's; without them, the `Processed:` line after `Finished 'compile'` in the job's own log). `report_rehearsed: true` adds "It rehearsed <n> of <total> tables and <n> data checks in <s> seconds." to the
     summary; `pipeline` evidence with `rehearsed: true` carries the same object as `rehearsed` (null until the job
     has finished). Both are opt-in, so older scenarios keep their sentences. The raw log tail stays in `details`.
   - A proposal's pipeline has two jobs in stage `verify`: `verify_structure` (the empty first round: the changed
     tables and their direct dependants, no rows, no checks) and then `verify_feature_to_dev` (real data and every check on
     the changed tables and what is built on them; it `needs` the first, so a failed first round leaves it "Not run").
     When the first job has finished, `gitlab.wait_pipeline` also returns `structure: {tables, tables_total, seconds,
     names}` read from its log in the same way, and with `report_rehearsed: true` the summary says "The first round built
     <n> of <total> tables." (or, when there is no job with data, "It rehearsed <n> of <total> tables, without any data
     check."). Both are optional: on a baseline with only one job nothing changes.
   - `gitlab.merge_request` takes `touches: [...]`: what the rehearsal that starts with the proposal may change outside its
     private copy, so the clean-up puts it back: `models:<env>:<model>` (a shared table the rehearsal was allowed to build:
     the cleaner rebuilds just that table with the deployed version) and `ci:copies` (tables a rehearsal left behind in the
     rehearsal database: the cleaner drops every table there). Say it on the proposal, not on the wait, because the harm is
     done as soon as the pipeline runs, also when the step is never played.
   - `gitlab.play_job` returns `reasons` (two plain lines: "Approved by <name>", "Approved on 15 November, 18:06",
     local time without "(UTC)") for a `result` item; the job name is only in `details`.
   - `docs.read_description` reads the description of one report from the published documentation page of each
     environment (parquet files over HTTP from `workshop-dbt-docs`, so `pyarrow` is a dependency) together with the
     version the environment runs; `reasons` has two lines per environment ("Development: version v1.0.1, documentation
     page written 15 November, 18:07", then the sentence). Whether the sentence equals the one in that version's package
     is in `details` (and a third line only when it is not). `expect: same|different` fails the step when the first two
     pages do not behave that way.
   - `image.versions` opens a throwaway container of the developer toolbox and lists a fixed, named set of tools
     (`probes`: "Report builder", "Database connector", "Layout robot", "Rule checker", "Helper tool", "Pre-save
     checks"). `compare_with: toolbox` opens a second fresh toolbox and compares the two; `compare_with: production`
     compares with the package production runs; `expect_same` names probes that must match, otherwise the step fails.
     Result `data.reasons` is a list of objects: `{label, left}` for a single listing, `{label, left, right, same}` for a
     comparison (`left`/`right` are the visible texts such as "version 2.0.11", "installed" or "the same build"; `right`
     is null for a tool missing on that side); `data.left_title` / `data.right_title` name the columns ("Toolbox";
     "First toolbox" / "Second toolbox"; "Toolbox" / "Production package"). Technical names and hashes are only in
     `details`. Nothing is changed. The other actions return `reasons` as plain strings.
   - The scheduler's own switches (`airflow.*`): `wait_for_dag` (until a setting read at parse time has taken effect: `dag`, `schedule: assets|clock`, `has_tasks`, `lacks_tasks`; up to about 30 s, so it belongs in `demo.setup`), `unpause_dag` (the notice and on-demand jobs are created paused; the cleaner `dag` pauses them again, and a `run_dag` of the on-demand job does the same), `report_feeds` (`feeds: [orders, orders, carrier]`: a feed reports in by an asset event posted through the scheduler's container; `data.reasons` say what the nightly load still waits for), `wait_for_run` (`after: <id of an unpause_dag or report_feeds item>`: the first run that began after it, who started it and after how long), `announcements` (read-only: how many tables the newest nightly run announced and whether the named `tables` were among them). Clearing either of the two parse-time settings clears both and waits for the re-parse. `dbt.run` takes `explain: true` for a "Built 30 tables and ran 36 checks." line; after a chunked rebuild by swap (`full_refresh_strategy: swap`, `chunks`) it also says into how many parts it was loaded, how many checks passed on the shadow table before the swap, and that it was swapped in only then.
   - `airflow.run_dag` takes `watch_logbook: true` (and optionally `report: <model>`): while the run runs it reads the run
     logbook about once a second, each read before the scheduler's state, and shows the counts in its progress line. Its
     `data.reasons` are up to three moments read while the scheduler still called the run busy, each different from the
     one before (the first, the last, evenly between: "Na 6 seconden: 23 tabellen klaar, 2 bezig. Het managementrapport
     is nog niet begonnen."), and one line read after the end ("Na het einde: 29 tabellen klaar, 21 checks geslaagd,
     geen enkele tabel nog bezig. ..."). The lines are short enough for a projector: which tables were busy at each
     moment is only in `details`. The summary adds how often the logbook was read. Rows count as the run's when the run started after the newest run that was in the logbook before
     the trigger; a live row is one without `rows_affected`. No moment with the run's own live rows fails the step, which
     still reports what it touched (`models:<env>`, `mail`, as a plain run). Every read is in `details`.
   - An action may take `id: <name>`: its result is then kept under that name as well, so several runs of one action in a
     step each get a card, through `from_action: <name>` of a `result` item (without `id` the newest result of the action
     name is shown). `wait_for_run` reads its `after:` the same way.
   - `toolbox.run` (development only) runs what a developer does in the developer toolbox, in a throwaway container of the
     developer image with the project copied out of the package that development runs: `as: developer:pu_dev1|pu_dev2|pu_dev3`
     or `service` (the development robot), `auth: password|file|vault` (how the password reaches the toolbox: in the
     environment, in the settings file `.devcontainer/.env` of the copy, or only two vault ids in that file; the robot stays
     on `password`), `commands: [{run, expect: success|refused|failed, say, must_contain, changes}]` (1 to 8, each its own
     shell script in the project folder; `say` holds plain lines with `{facts}` such as `{tables}` or `{errors}`; the first
     line of the action is the summary, the rest are `reasons`; `changes: true` also reports what the command changed in the
     project's `.yml` files) and `use_repository: [paths]` (project files taken from the repository instead of the package,
     for a change that is not packaged yet). A developer's own copies are dropped by the cleaner `toolbox:<env>:<user>`; the
     robot has none and builds in the shared tables, so a scenario that runs it registers the undo first (a `sql.exec` with
     `undo`). Passwords and vault ids never appear in any output.
   - The stores of a numbered version (all read only): `storage.versions` (`show: numbers|codes|stored`: the numbers and
     the changes behind them, the same changes with and without a number, or what the package registry of GitLab holds),
     `storage.environment_copy` (`show: copy|note`, `expect_match`: the environment's copy in storage and what its note says),
     `storage.description` (`version`, `model`: the description of a report as stored with a version),
     `storage.catalogue_names` (`version`, `models`, `compare_with: developer:pu_dev1|2|3`: table names in the stored
     catalogue file next to the names a developer's own compile gives) and `package.open` (`versions`, one or two of
     `baseline`, `previous`, `latest` or a number: the number printed on the sealed package, the tools in it and the
     description in its code). They return `reasons` (plain strings or `{label, left, right, same}`), and where the table has
     headings `label_title`, `left_title` and `right_title` name them.
   - `docs.read_front_page` (`envs`, `expect: running`) reads the front page of each environment's documentation
     (`scripts/docs_overview.sh` of the dbt project writes it at deploy time): the version it names, when it was written and
     the counts of tables, checks, feeds and teams, or that it is still the standard page. `expect: running` fails the step
     when a page names another version than the one that runs.
   - `tech` (the presenter's technical line, never needed to follow the story): a scenario or flow may have `tech: [..]`,
     1 to 8 keywords of 1 to 40 characters, and a step may have `tech: "..."`, one line of 1 to 60 characters, both
     independent of `feature` and `status`. They are served as `tech` in `GET /api/catalog` (scenario and `steps`) and in
     `GET /api/scenarios/<id>` (scenario and step; absent on a step without it). The frontend draws them small, muted and
     monospace, joined with " · ", under the promise on a home card, under the title on every part of a scenario, on a step
     card of the demo, and on the closing page under a row (a flow stage shows its own line, an ordinary scenario its
     keywords), unless the switch "Technical names" is off. Use the real names (`state:modified+`, `drop_nodes`,
     `dbt_dataset_dependencies`), checked against the code the scenario shows; an item the code does not confirm is left out.
   - `reality` (what really happened at the client, shown under the heading "Bij ons gebeurd"): optional on a scenario
     and on a step, one fact in at most 7 words (the schema allows 260 characters), independent of `feature`, `status` and `quiz`. Served as `reality` in
     `GET /api/catalog` (scenario and `steps`, null without it) and in `GET /api/scenarios/<id>` (scenario; on a step
     only when it has one). The frontend draws it at the reveal of the question, in part 1 and in the step card (see
     "The quiz"). `[[term]]` works in it. How to write one: the skill, section "Bij ons gebeurd".
   - `vdp` and `vdp_note` (the mark at the client, shown as "Bij VDAB: ..."): optional on an ordinary scenario and on a
     step; `vdp` is `as_is`, `partial` or `missing`, `vdp_note` (1 to 160 characters, `[[term]]` works) says what differs
     there and is required with `partial`. A flow has no `vdp` of its own: `GET /api/catalog` and
     `GET /api/scenarios/<id>` serve the mark it takes from its stages. It must agree with `status`: `status: today` with
     `vdp: missing` and `status: next` with `vdp: as_is` are refused (`partial` fits both). Served as `vdp` and
     `vdp_note` (null without them; on a step of `GET /api/scenarios/<id>` only when it has them). How to judge one: the
     skill, section "Bij VDAB".
   - a flow node may have `state: fix` (the safeguard; at most one per flow); a code block may have `file_label`
     (plain words, up to 60 characters, shown instead of the path).
   - `quiz` (a question for the room, see "The quiz"): on a scenario (asked before it starts) or on a step (asked before
     that stage). `situation` (up to 320 characters), `question` (up to 90), `options` (2 or 3, each with `label` up to
     90, `impact` up to 220, `tone: good|warn|bad` and, on exactly one of them, `platform: true`: the choice the
     scenario or stage stands for), optional `takeaway` (up to 180) and `minutes` (1 to 5, default 2: the talking time
     the quiz page adds up). The labels of one question must differ. How to write one: the skill, section "The quiz".
   - **Flow (a long scenario):** `kind: flow` (default `scenario`). A scenario has 2-4 demo steps, 1-3 code blocks and
     at most 10 minutes; a flow has 3-8 steps, 1-8 code blocks and at most 30 minutes. The home card of a flow says
     "Flow · 6 stages"; with more than 4 steps the demo part gets a small map of buttons that jump to a step, and with
     more than 3 code blocks the code part gets one that jumps to a block.
   - **Status labels** ("In place today" or "Next step", shown as a badge): a step may have `feature` (1-50 characters,
     the plain name of what this stage is about) and `status: today|next`, which come together or not at all; a code
     block may have `status: today|next`; a scenario may have `feature` + `status` too (same pairing rule). In a flow
     every step needs `feature` and `status`, except the last one (the "everything switched on" stage). Step, scenario
     and roadmap extra may also have `why` (1-140 characters, one plain sentence: what goes wrong as long as the feature is
     not there; shown on the closing page as "Without it"). On a step or scenario it needs `feature` and `status`; an
     extra may always have it.
4. Check it, with the dbt project and the SQL folder mounted (`SCENARIOS_DIR`, `DBT_PROJECT_DIR` and `SQL_DIR` point
   at them): `python -m studio.catalog --check` lists every problem at once. A failing check is also a startup
   error of the app.
5. The closing overview: `scenarios/_roadmap.yaml` (optional, checked like the other `_*.yaml` files, unknown keys
   refused): `title` (up to 60 characters), `intro` (up to 300), `closing` (up to 300, optional) and `extras: [{area (up
   to 40), feature (up to 60), status: today|next, note (up to 160, optional), why (up to 140, optional)}]` for rows that
   have no demo of their own.
   `GET /api/catalog` returns it as `roadmap` (null without the file), and each catalog scenario carries `kind`,
   `feature`, `status`, `why` and `steps: [{id, title, feature, status, why}]`. The page `#/roadmap` (one closing card at the bottom of
   the home page; it works in Replay too, it is static content) lists, in the order of `_groups.yaml`, each flow with the
   `feature` and badge of its stages, each ordinary scenario that has `feature` + `status` as one row, then the extras
   grouped by `area`, under two counts (in place today, next steps). Every row links to its scenario. Without any status
   the page says so in one sentence.

## Throwaway containers

Every container the studio starts for one step (`studio-<8 hex>`: a dbt run, the pre-commit run, the toolbox listing and the toolbox runs,
copying the project out of a package, reading a file from a package, deploying a version) carries the label
`workshop.studio.throwaway=1` and is removed when its step ends, also when the step fails or is cancelled. A restart
in the middle of a step cannot do that, so at start-up the studio removes every container with that name pattern AND
label (and nothing else: `workshop-studio` and the personal `singlestore` are never touched; the feeder is no
container but a thread named `studio-feeder` inside the app).

## Replay

Mode `replay` (`POST /api/mode {"mode": "replay"}`, or the switch on the home page) plays recorded steps back, about
ten times faster, without touching the stack. A step without a recording says so. To record, run the steps once in
live mode; each successful step overwrites its entry in `recordings/<id>.json`. A recording keeps the type and
title of every evidence item, when it was made, and the last durations (their median is the "usually takes" shown
in the UI, as is the time of getting ready). A step whose `show` types no longer match its recording counts as not
recorded.

## Tests

Backend unit tests, in a throwaway container, from this folder (`infrastructure/workshop-studio/`):

```bash
docker run --rm -v "$PWD/backend:/b" -w /b python:3.15-slim sh -c "pip install -q -r requirements.txt && python -m pytest -q"
```
