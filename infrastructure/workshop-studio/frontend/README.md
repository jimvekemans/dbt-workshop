# Workshop Studio: frontend

Presenter-driven web app for a projector: a home page with the scenarios in groups (26 in six groups today, the chapters
of one story; five of them are flows), and inside each scenario four parts (What goes wrong, The idea, The code, Live demo). A
scenario of `kind: flow` is a long one (up to 8 demo steps and 8 code blocks; its card says "Flow · N stages"; with more
than 4 steps the demo part, and with more than 3 blocks the code part, gets a map of jump buttons). A step, code block or
scenario may carry a status badge ("In place today" / "Next step"), and a closing card at the end of the home page opens
the page `#/roadmap` that lists both, with each next step's `why` ("Without it"). React 19 + TypeScript (strict) + Vite. The only
runtime dependencies besides React are `highlight.js` (core, only sql/yaml/python) and two self-hosted variable fonts
(`@fontsource-variable/bricolage-grotesque`, `@fontsource-variable/jetbrains-mono`).

**Language.** Everything the presenter or the audience reads is spoken Flemish (style guide: `.agents/skills/workshop-studio-scenarios/references/vlaams.md`; numbers and dates follow `nl-BE` in `src/lib/format.ts`). Code, ids, routes, test ids and `localStorage` keys stay English. The English names used in this README ("What goes wrong", "In place today", "Next step", "Without it", "Flow · N stages") are the names of the pieces; on screen they read "Wat loopt er mis", "Vandaag al in gebruik", "Volgende stap", "Zonder", "Flow · N stappen".

## Run it without a backend (the mock)

```
npm install
npm run dev          # then open http://127.0.0.1:5173/?mock
```

`?mock` switches on a complete in-browser fake of the studio API (`src/dev/mock.ts`, content in
`src/dev/mockContent.ts`): 16 of the 26 real scenarios, copied from the real API (`src/dev/fixtures/catalog.json`, `scenarios.json`) with the real recordings (`recordings.json`, converted from `../recordings/*.json`), every input and evidence type, a baseline that is "preparing" for the first 5 s, demo preparation (~3 s), steps of
4-8 s, one failing step (`one-clear-mail`, step 3, first attempt), cancel, leftovers and "Clean up now", Live and Replay.

| URL | Effect |
|---|---|
| `/?mock` | normal mock |
| `/?mock&fast=1` | all durations divided by 4 |
| `/?mock&offline=1` | the studio "cannot be reached": connection-lost banner |
| `/?mock&waiting=1` | the baseline check is being waited for (`waiting` in the state) |

`window.__studioMock.setOffline(true|false)` toggles the connection from the console. The mock is only included in dev
builds or when building with `VITE_MOCK=1`; the normal production bundle contains none of it.

The mock also has one sample flow (`flow-test`, 6 stages with mixed statuses, `src/dev/mockFlow.ts`), a few status labels on real scenarios and a closing overview, all added to the catalog by `withFlowAndRoadmap`.

The fixtures lack `docs-match-version`, `docs-front-page`, `only-what-changed`, `production-waits`, `same-toolbox` and the
five flows, so the mock does not show those ten (its own sample flow stands in for the flows). There is no script to refresh them: they are plain copies of `GET /api/catalog`, `GET /api/scenarios/<id>`
and the recordings (see the header of `src/dev/mockContent.ts`), made by hand.

The repo root has `.claude/launch.json` with the config `studio-frontend-mock`, which is how the app's preview tooling
starts the mock: `npm run dev` on `127.0.0.1:5199` (strict port), then open `http://127.0.0.1:5199/?mock`.

Without `?mock`, the dev server proxies `/api` to the studio backend at `http://127.0.0.1:8085` (override with the
`STUDIO_API` environment variable) and adds the `X-Studio: 1` header. `npm run dev:live` does the same on a fixed
`127.0.0.1:5198` (strict port), the address `e2e/README.md` uses for a working tree.

**The quiz.** `#/quiz` (`screens/QuizPage.tsx`) lists every question for the room and adds a picked route up against
the time of the session; `#/quiz/<scenario>[/<step>]` (`screens/Question.tsx`) asks one: hands are counted per choice
(tap, or the keys A, B, C; Shift takes one off), Enter reveals the impact of every choice. `components/QuizStrip.tsx` is
the one line on part 1 of a scenario and on a step card. A scenario whose question was not asked or skipped opens with
it (`ScenarioPage` replaces the address with the question's). Everything the presenter does there (route, hands, clock,
the opening switch) is in `src/lib/quiz.ts`, kept in `localStorage` under `studio-quiz-v1`; the questions come from the
catalog (`quiz` on a scenario and on its `steps`, both optional: without any, there is no quiz link, card or page
content). `#/s/<id>/demo?step=<step>` scrolls to that step once the demo is open. The mock has five sample questions
(`MOCK_QUIZ` and `withQuiz` in `src/dev/mockFlow.ts`).

**The story.** The groups of the catalog are the chapters of one general talk (`lib/story.ts`: `chapters`,
`chapterRows`, `chapterOf`, and `afterIntro` / `afterChapter` / `afterScenario`, which say where "next" leads: the
introduction, chapter after chapter, the closing overview; a scenario leads back to its chapter). A scenario is one
slide of its chapter (beats `t:<id>` in `chapterBeats`) and otherwise a dive: `components/TopicLinks.tsx` are the three
ways in (question, parts, demo; `diveHref`), on a chapter's page and in `components/StoryRail.tsx`, the column beside
the page that follows the audience screen's current block and shows the plan of the talk against the clock
(`storyPlan`, `plannedAt`; `minutes` of the intro and of a group, else `TALK_MINUTES`). The driver remembers the beat a
page of the talk was left on, so coming back from a dive shows the same slide. `#/intro` (`screens/Intro.tsx`) shows the
catalog's optional `intro` (the backend's `_intro.yaml`): sections of points, a picture, the path of the chapters and a
comparison of three columns, each with an optional `say` for the presenter. `#/c/<group id>` (`screens/Chapter.tsx`) is
the opening of a chapter: its `growth`, its `why` points, the rows of the comparison whose `chapter` names it, and its
scenarios. The home page takes its kicker and title from the introduction, gets a card "Open de inleiding" and shows
every group as "Hoofdstuk n van m" with its moment and a link to its opening; without any of that it is as before
(title from `lib/workshop.ts`, plain groups). Audience slides: `screens/stage/IntroFrame.tsx`, `ChapterFrame.tsx` and
the shared `CompareRowFrame.tsx` (beats in `introBeats` and `chapterBeats`, `lib/stage/beats.ts`). The mock has a
sample (`MOCK_INTRO` and `MOCK_CHAPTERS` in `src/dev/mockFlow.ts`).

**The audience screen.** `#/stage` (`screens/stage/Stage.tsx`, chosen in `main.tsx` instead of `App`, so none of the
app's chrome, keys or redirects mount there) is the window for the projector: it shows the page the presenter is on one
*beat* at a time. `lib/stage/beats.ts` turns a screen into its beats (a pure function of the content; each beat has
`gates` that say when it may be shown, and both windows show the last open beat at or before the position);
`lib/stage/cursor.ts` holds the shared position and the small stores next to it (`localStorage`, followed through the
`storage` event, the pattern of `lib/quiz.ts`); `lib/stage/screen.ts` decides which screen an address is (a scenario
that still has its question is that question); `lib/stage/driver.tsx` is the presenter's side (the keys are in `App.tsx`,
the strip is `components/StageDock.tsx`, the tags on the blocks are `components/StageMark.tsx` with `useBeatBlock`).
One frame per screen in `screens/stage/` (`QuestionFrame`, `ProblemFrame`, `IdeaFrame`, `CodeFrame` with `StageCode`,
`DemoFrame`, `IntroFrame`, `ChapterFrame` with `CompareRowFrame`, `RoadmapFrame`, `TitleFrame`), and `BridgeFrame` for
the slide between the talk and a side trip: the position also carries `bridge` (`leave` or `return`), `topic` (the
scenario of the trip) and `tech` (a technical deep-dive, opened with `?tech=1` on a scenario's code part: the code
frame then shows the file path and the `tech` keywords). The audience window's root size follows its own window (`Stage.module.css`:
the canvas is always 64rem by 36rem), and `Fit` draws a picture, code block or evidence card as large as fits, so a
frame never scrolls. The visuals take `shown` (pieces visible) and `showCaption`; a hidden piece keeps its place. A
block of a presenter's page that is a beat carries `data-beat-block`, and a test per screen checks that these equal
the `block` values of `beatsFor()`. On the mock every tab has its own fake studio, so a tab opened on `#/stage` follows
the tab that drives over a `BroadcastChannel` (`dev/mock.ts`): open `/?mock`, press "Publieksscherm".

Without Node on the host, the launch config `studio-frontend-mock-docker` (and any script, as
`docker run --rm --user "$(id -u):$(id -g)" -e HOME=/tmp -v "$PWD:/web" -w /web node:26-alpine npm test`) runs the same
commands in the Node image the studio's Dockerfile builds with.

## Scripts

| script | what |
|---|---|
| `npm run dev` | Vite dev server |
| `npm run dev:live` | dev server on `127.0.0.1:5198` (strict port), for use against the running backend |
| `npm run build` | `tsc --noEmit` then `vite build` into `dist/` |
| `npm run preview` | `vite preview`: serves the built `dist/` (run `build` first) |
| `npm test` | vitest (jsdom, testing-library) |
| `npm run typecheck` | `tsc --noEmit` |

## Where things are

- `src/api/types.ts`: the contract with the backend (catalog, scenario, state, evidence data). `src/api/client.ts`: HTTP
  client (header `X-Studio: 1`), SSE with reconnect and a connection-lost flag.
- `src/styles/tokens.css`: all design tokens (colour roles for light and dark, spacing, type scale, radii, shadows,
  motion). `base.css`: reset, focus ring, syntax colours, reduced motion. Each component has its own `*.module.css`.
- `src/lib/`: hash router, state reducer and selectors (`store.ts`), glossary `[[term]]` parser, formatting, theme, text size (`textSize.ts`: the five sizes 0.45 / 0.55 / 0.65 (default) / 0.75 / 0.85 behind the two "A" buttons, kept in `localStorage` under `studio-text-size-v2`), the "Technical names" switch (`techNames.ts`, key `studio-tech-names`, shared through `useSyncExternalStore`; `components/TechLine.tsx` draws every technical line and nothing when it is off).
- `src/components/`: one small component per file (`StatusBadge` for the two status labels, `JumpNav` for the map of a long page). `src/screens/`: Home, ScenarioPage, the four parts and Roadmap (`src/lib/roadmap.ts` builds its rows from the catalog).
- The home page tile (`components/ScenarioCard.tsx`) is one link to part 1 (the title is the link and its `::after` covers the tile; there is no Start button, only an arrow as a visual cue) with "Direct naar de demo" as the one other link above it. After the pointer (mouse or pen, not touch) has rested on a tile for 450 ms (120 ms when another preview just closed), or at once on keyboard focus, the idea of the scenario hangs from the tile as a drawer (`ScenarioPreview.tsx`: headline, the small `compact` flow, comparison or timeline, and for a flow its stages under the two status labels); it is part of the tile, flips above it when there is no room below, and Esc closes it. Nothing else moves.
- Layout rules worth knowing: the header is one fixed-height row (the running job is a fixed pill at the bottom centre, above the sticky Back / Next bar from 1024 px, via `--footer-reserve`; its stop button sits the same gap from the pill's edge on three sides and takes the radius pill minus border minus gap, so the two curves are concentric at every text size; a nested control follows the same rule); environments are shown as development, validation and production (`src/lib/env.ts`); the home page has one status row whose Details open by themselves when something needs a look (`src/lib/health.ts`).

Optional contract fields the UI renders when present and ignores when absent (the mock sends them all): a catalog or scenario `kind` (`flow`), `feature`, `status` (`today|next`) and `why`, a `reality` line on a scenario, a catalog stage or a step (the block "Bij ons gebeurd", component `Reality`: after the reveal of a question, in part 1 and in a step card), a catalog scenario's `steps: [{id, title, feature, status, why}]`, a step's `feature` and `status`, a code block's `status`, the catalog's `roadmap: {title, intro, closing, extras}` (without it there is no closing card and no page); a flow node `state: "fix"`; a step `usual_seconds` and a scenario `prepare_usual_seconds`; a day input `mark: {day, label}`; an input `help` as `{on, off}`; a show item `before_of: "<step id>"` and `recorded_at`; a step `outcome_kind: "not_quite"` and `status: "stopped"`; a bar chart `unit` (item or data) for the y axis; a table row `details` (shown only under "Technical details"); the state's `waiting`; a catalog scenario's `idea: {headline, visual}` (the idea part in short, without caption, for the tile preview; without it a tile has no preview), a catalog `first_pick` (id) or scenario `first_pick` (otherwise the first scenario of the first group is the good first pick). Also optional: bars `bars: [{key,label,today}]` (oldest first, today last, drawn instead of `labels`); run_history `tables_built/tables_total/not_run/checks_total/checks_failed/tables_failed` (chips); pipeline `failures: [{kind,text,rows,details}]` and job state `manual`; tasks `count`, `state_text` and the fold rule (3+ quiet rows after the first failure); result `details` (Technical details only). `[[term]]` is rendered as the plain word everywhere (popover where possible, plain in links, aria labels and the tab title). Scenario order on the home page is exactly the API's order. Nothing assumes a fixed number of scenarios: card rows are balanced per group (3 -> 3, 4 -> 2+2, 5 -> 3+2, 6 -> 3+3, 7 -> 4+3, 8 -> 4+4).

Third-round optional fields (all may be absent): run_history `tables_not_run`, `tables_failed`, `tables_left_out`, `checks_passed`, `checks_failed`, `checks_warned`, `checks_not_run`, `retry` (the chip says "No problems" only without failure and warning, "1 warning" amber, otherwise "Problems"; the run a step caused is "This run", a retry "Retry"); tasks rows `not_needed`, `part`, `parts` (a skipped row in a run without failure is "Not needed" anyway; repeated "one part" rows are numbered); pipeline `rehearsed: {tables, checks, tables_total, seconds, names}` (one large line "<n> of <total> tables rehearsed" with a proportion bar and a quiet line); a table column `unit` and a table item/data `footer`; any item `caption` (shown only once it has data; a mail's caption is its reading guide, one line per hint); result `reasons` as strings or as `{label, left, right, same}` (a small comparison table, stacked at 390 px; headings from `data.label_title`, `left_title`, `right_title`). Number cards keep a trail of the values they showed (from the successive states). In replay the evidence says "Recorded <date>", Stop is hidden and one line says what is fixed in the recording. The mock has a test scenario `states-test` (and `stress-test`) at the end of "releases" that shows all of this.

- Keyboard: `/` or Ctrl/Cmd+K opens the scenario switcher; left and right arrows move between the four parts (not while
  typing or using a slider); Esc closes popovers and dialogs. While the window drives the audience screen, PageDown /
  PageUp, the arrows and Space (not on a button) move the room one beat, `.` blanks it and Shift + arrow changes the part.
