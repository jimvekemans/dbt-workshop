# Release hub UI: review for a non-technical user

Date: 2026-12-01. Subject: `infrastructure/dbt-singlestore-dev-image/src/release-ui/frontend` (the release hub's web
application), as it was before and after the rework of the same day.

## How it was done

Two reviewers looked at the whole UI with one question: how well does it serve a release coordinator who knows tickets,
DROPs and environments but has never used git on a command line?

- A **non-technical analyst** used a live hub in a browser, without reading any source.
- A **frontend engineer** read the frontend source and checked it against a second live hub.

Both hubs ran on throwaway repositories made for the review (six dbt tickets `INTEL-101` to `INTEL-106` merged on `dev`;
four VaultSpeed zips `201_DDL` to `204_ETL`; environments LDV, ABT, CBT, PRD), with sign-in off and Jira and mail
deliberately not connected. Not covered by either: GitLab sign-in and rights, tickets filled from Jira, a mail that is
really sent, the conflict screen, merges to CBT and PRD. The reports below are the reviewers' own text; the line numbers
in them refer to the code before the rework. `<scratch>` stands for the temporary folder of the review.

## What was done with it

Every finding was taken up in a rework of the frontend on the same day (a shared layer for labels, errors, the step
indicator and a word list; then the dbt pages, the VaultSpeed pages and the announcement), followed by a second walk by
the non-technical reviewer on a fresh hub (last section). Left open after that second walk:

- After a patch, the release's announcement still lists the patched-in tickets as left out: a mail is built from one
  ticket overview. The page now says so; combining release and patch needs a backend change.
- The mail itself stays in English (the existing format; its wording is asserted by tests).
- The editor for the release steps in Airflow still opens empty for developers.
- On narrow screens the top menu is cut off and tables scroll sideways.
- The home page shows no progress (which release exists or is live).

## Report of the non-technical analyst (before the rework)

**Release Manager review as a non-technical analyst (live instance, real browser tab, everything clicked; I did not save any Jira/SMTP token)**

### 1. Verdict
Alone and on first sight, this persona would get the dbt release and the VaultSpeed release partly done, but only by trusting the buttons. I could not tell whether the many "dry run" and git steps were safe. The announcement cannot be sent here (no SMTP). The mail preview I would have sent is mostly git text and empty fields.
- **dbt:** I got through the full chain: clone, identity, analyse, choose tickets, create release, patch (add INTEL-104), promote to main. The promote result, though, looked like an error.
- **VaultSpeed:** I built feature/2026_DROP05.1 with 4 zips and merged it into LDV. I stopped at the ABT warning dialog and never merged to ABT, CBT or PRD. I opened the branches page (fix/reset tabs) without resetting anything. On clean-up I stopped at the delete preview.
- **Announcement:** I saw the preview and pressed send ("Niet verzonden: SMTP credentials not configured…"). Nothing was sent.

### 2. Top 7 obstacles
1. **The default selection reverts everything, and the wording hides it.** dbt "Nieuwe release", after "Analyseer": all 6 tickets sit in a red column "Reverted" with the note "Gerevert op de release-branch". Because Jira is off, every ticket shows "geen fix version / geen Jira-data / Jira is not configured". I only saw that "In de release" was empty at 0 because I looked. Past tense "Reverted" reads as "already undone". Neither the missing Jira nor the consequence is explained. What would help: a banner such as "Zonder Jira weten we niet welke tickets in deze DROP horen: kies zelf", and column titles in plain words ("Gaat mee" / "Gaat niet mee").
2. **Promote to main has an alarming, jargon-only confirmation.** Page "Promote naar main". The intro is "reset main naar de merge-base… merget (--no-ff)… lease". The confirm text is "Main wordt gereset naar f9f23d33… gemerged met --no-ff". Nowhere does it say this is the production release or what it triggers. The result, in green: "release/2026_DROP05 is already on main: niets te promoten.", with the old "dry run… would reset main" log still under it. I could not tell whether it had worked. Needed: "Dit zet de release live. Kan niet ongedaan gemaakt worden" and a clear "Gepromoot ✓".
3. **Git vocabulary in the UI.** Examples: "(vervangt ze, met een lease)", "cherry-pickt de merges (-m 1)", "HEAD detached at origin/dev; local branches removed: main", "force push", "Vanuit main (nieuwe branch); enkel gepusht als origin het nog heeft". Every action ends with a raw log in English. A non-git user cannot judge any confirmation. Need a plain "Wat gaat er gebeuren" sentence per button, with the log tucked away.
4. **The DAG step is a blank code editor.** After creating the dbt release: "Heeft 2026_DROP05 eigen stappen nodig in de dbt_release DAG…" with "Ja, de DAG bewerken…". The editor is an empty Python file ("bestaat nog niet… opslaan maakt het bestand aan"). I do not know what a DAG is, and the question is not skippable by guessing. I chose "Nee" and was then offered "Volgende stap". Needed: who to ask, and what "Nee" is the normal answer for.
5. **VaultSpeed environments: the order and the rules are not explained.** The release page says it is "gemerged naar ABT, CBT en PRD", but the merge page preselects ABT silently. ABT then warns "201_DDL has not been deployed on LDV" (English, with "Enkel een waarschuwing: merge toch als dit de bedoeling is"). LDV says "CI merget elke zip branch al in LDV, merge hier enkel om bij te benen". After LDV: "LDV is gepusht: CI deployt het nu". I see no way to know when CI is finished or what to do next. The hub shows a red "4 staged" badge that I only understood after reading a long grey paragraph.
6. **Jira is not configured, so most "suggestions" are empty.** The VaultSpeed release page: "Jira gaf geen antwoord voor 4 tickets… Jira is not configured. Zonder fix version worden hun zips niet voorgesteld". "Toon elke zip branch" and "Alles selecteren" saved me. A real user without Jira would not find that. The Jira status is a tiny dot in the top bar whose only explanation is an English tooltip, "jira: secret JIRA_USER not found in dotenv (none), process environment". Clicking the dots does nothing.
7. **The announcement mail content is poor.** "Included Features (1)" for INTEL-104 shows the summary as `Revert "Merge branch 'feature/INTEL-104' into 'dev'…"`. Status shows "Unknown"; text version "Status: | FixVersion: | Reporter:" are blank. It shows "Total Tickets: 3" next to "1 inbegrepen · 2 uitgesloten". The page chose the patch analysis (a2) over the release analysis (a1) without saying why. The mail is English ("Included Features", "Excluded Features (Filtered)") on a Dutch page. The HTML preview is a cramped table cut off at the right edge, so the "Jira Ref" column is unreadable. The send button is active even though the red box says sending cannot work.

### 3. Page by page
**Home**
- [good] Three cards (dbt, VaultSpeed, Announcement) with one sentence each and a status line ("niet gecloned").
- [confusing] The cards use the same wording as the git screens: "reverts wat buiten scope valt", "origin/dev", "origin/main", "feature/<DROP>".
- [confusing] The announcement card says "enkel voorbeeld" but gives no "so what".

**Top bar & credentials**
- [confusing] Three little dots (repo/Jira/SMTP): hover only, click does nothing, English text.
- [good] Jira "Instellen" form: first says "Stel eerst je git-identiteit in", then "Account … je git-identiteit", "API-token" with a link to Atlassian, and "Wordt eerst geprobeerd bij Jira… de browser krijgt het niet terug". That was clear, and I did not save it.
- [minor] After I saved my identity the Jira warning "Stel eerst je git-identiteit in" stayed on screen until I reloaded.
- [minor] The nav menu changes per section (dbt: five links; VaultSpeed: six; announce: three), and the dots change too (SMTP dot disappears under VaultSpeed).

**dbt hub**
- [blocker] Without cloning, "Nieuwe release" opens and "Analyseer" is greyed with no explanation. Only the hub page shows a Clone button.
- [confusing] The repository URL box is prefilled with a "configured" badge: unclear whether I must change it. "Gefetcht nooit", "Sync met origin", "HEAD ffdeb76e" mean nothing to me.
- [minor] A saved identity "Commits worden gemaakt als Review Tester" is good.
- [good] Job list ("Recente jobs") with "Log".

**dbt new release**
- [good] The card board (Behouden / Revert →) is easy to understand once you see it; the filters (search, status, component, assignee, "Aandacht nodig") look useful. I did not understand what "Aandacht nodig (6)" does after ticking it.
- [good] The preview dialog "release/2026_DROP05 pushen?" listed three planned reverts with "gepland", and I could cancel.
- [confusing] Fix version field shows a grey "2026_DROP25" placeholder: looks like a prefilled answer.
- [confusing] "Conflicts: stoppen en het me vragen", the "Strict…" checkbox, and "Standaard tickets zonder fix version behouden" have no explanation of what a conflict is.
- [confusing] After the release is created there is no big "Klaar" notice; I only saw "release/2026_DROP05 is gepusht" (green) and the file list. After reload the result and "Volgende stap" were gone, replaced by "release/2026_DROP05 bestaat al op origin: maak ze opnieuw aan (vervangt ze, met een lease)".
- [good] "Volgende stap": "Promote release/2026_DROP05 naar main…" and "Announce de release…" after the DAG question.

**dbt patch**
- [good] Pick a branch, click analyse, then add a ticket: "← Toevoegen" / "Weglaten →". Clear after the new-release page.
- [confusing] Button names differ per page ("Revert →" vs "Weglaten →").
- [confusing] "gereverte tickets worden opnieuw ingeschakeld, andere worden volledig gecherry-picked"; "reverted op 4040353".
- [confusing] After "Toepassen en pushen" the page showed the preview and a small "patch release/2026_DROP05 klaar" far below; no clear success message.

**dbt promote**
- See obstacle 2. Radio choices "Zoals gedetecteerd (new) / Nieuwe release (reset main) / Patch (merge op main)" are English-mixed ("Gedetecteerd: new — main has nothing of release/2026_DROP05 yet: a new release").
- [good] The "Voorbeeld…" button before the real action, and the file list of what main gets.

**VaultSpeed overview**
- [good] Each environment shows its last commit and badges; the zip table with LDV/ABT/CBT/PRD columns is a useful overview.
- [confusing] Badges "automatisch" and "rechtstreekse zips" are unexplained; the explanation under "Zips" is a dense paragraph (Gedeployed/Staged/Fouten, "deploy_errors_*.csv").
- [confusing] "Vraag het opnieuw aan Jira": I clicked it and saw no feedback.
- [confusing] The "Met een zip branch" checkbox changed nothing I could see (all 4 zips stayed).
- [minor] Tickets show "INTEL-204 ?" with no legend for the "?".

**VaultSpeed release**
- [confusing] There is no button at first, and the form looks empty. Only after typing a release name did the zip list appear. "De DROP, met .n voor de n-de VaultSpeed release ervan" took a re-read. The placeholder "2026_DROP25.1" is not a real value.
- [good] "Waarom staat een zip hier (of niet)…" is a helpful collapsed explainer; zip rows say "nog niet door LDV".
- [confusing] "Preview…" then "Push feature/…" appears below the fold; no signal after Preview that a second button appeared.
- [confusing] The force-push checkbox that appears afterwards: "Opnieuw aanmaken vanuit main (een force push: wat enkel de huidige branch heeft, wordt getoond en moet aanvaard worden)".
- [confusing] "PML scripts" ("SQL die draait vóór de SQL van de zips") with a placeholder "ami_inc.sql"; I did not know whether I need one. I did not try "Nieuw script maken" or "Upload".
- [good] Confirm dialog "feature/2026_DROP05.1 pushen?" and the green "gepusht met 4 zips en 0 PML scripts" with a "Merge naar een omgeving…" button.
- [minor] Dialog lines are "release/201_DDL — planned" (English).

**VaultSpeed merge**
- [good] Environment radio list, a preview ("Wat CI zou deployen op ABT"), and a confirm dialog that shows warnings in orange.
- [confusing] "4 waarschuwingen" with no explanation until the dialog; "Plan ook wat CI zou deployen (offline, tegen de state van ABT in git)"; "(ledger: legacy)".
- [confusing] "Zip branches (ABT neemt ze rechtstreeks)" and "Release branches": unclear when to tick which.
- [good] "LDV is gepusht: CI deployt het nu." is at least a status message.

**VaultSpeed branches ("Branch fixen of resetten")**
- [blocker, for me] Page title, "Direct fix" ("commit één bestand", prefilled path vaultspeed/staging/manual_changes/DDL/QUERY_MODIFICATIONS.json) and "Reset" ("force push") mean nothing to me. I would not touch it.
- [good] The reset table lists commits with author and date and a red button "Preview van de reset…"; I saw it but did not press it.

**VaultSpeed clean-up ("Opruimen")**
- [confusing] The summary says "4 branches met een reden", yet the list shows "0 van 4 getoond" and "Geen branch past bij deze keuze" because the age filter is 30 days. I had to discover that "Ouder dan 30 dagen" hides them. It should say so.
- [confusing] Column "ACHTER" shows "?" and the reason "Nooit in ABT" is shown as a warning, yet it is not explained.
- [confusing] The number field behaved oddly: typing 0 into "30" gave 320 until I selected all.
- [minor] Preview log says only "preview deleting 1 branch… HEAD detached at origin/main": it does not name the branch, although the red button is "Verwijder 1 branch…" (I did not press it). The page says nothing is deleted without a preview, which is reassuring.

**Announcement**
- See obstacle 7. [good] The recipients box shows "1 adres", the Tekst/HTML switch works, and the red box about SMTP is clear. [confusing] The "Release branch" field is read-only and prefilled.

### 4. Words I did not understand
clone/cloned, origin, HEAD, HEAD detached, local branches removed, merge-base, revert/reverted, cherry-pick, push/gepusht, force push, lease, dry run, --no-ff, EDROP, DAG (dbt_release), fix version (a bit), full refresh, run-operation, PML scripts, zip branch, "skelet", ledger: legacy, staged, "rechtstreekse zips", "automatisch" (LDV), LDV/ABT/CBT (only guessable), CI, deploy_errors csv, "Achter", main as "production", "Aandacht nodig", "Conflicts", "Strict", "analyse a1/a2".

### 5. What already works well
- Cards with Behouden/Revert and Toevoegen/Weglaten make ticket choice tangible; the filters look useful.
- Nearly every risky step has a preview first and a confirm dialog with Annuleren (dbt create, patch, promote; VaultSpeed push, merge, clean-up).
- Reloading preserves most of my place (analysis id in the URL, ticket choices kept; the VaultSpeed environment state updates).
- Informative inline help where it exists: the Jira form, "Waarom staat een zip hier", the SMTP warning.
- A "Volgende stap" box after the DAG question, and "Merge naar een omgeving…" after the VaultSpeed push, give some guidance.

### 6. Not seen
- Real Jira data and a real SMTP send (deliberately not configured).
- Drag and drop of cards (I used the buttons only).
- The DAG editor with real content, "Nieuw script maken" / "Upload .sql" for PML, and PML editing.
- A conflict pause (no conflict occurred).
- A merge to ABT/CBT/PRD, the actual reset and clean-up delete, "Direct fix", and the SMTP credential form (I opened only Jira's).
- Mobile layout; I used one desktop viewport.
- Unsure whether the odd "Met een zip branch" filter and the greyed "Analyseer" were bugs or just features I misunderstood.

## Report of the frontend engineer (before the rework)

All paths below are relative to infrastructure/dbt-singlestore-dev-image/src/release-ui/frontend/src/. I verified live on :8766 (tab-2) and from source where I say so. Live testing covered: dbt clone, identity, analysis, preview, release, promote preview, announce send, VaultSpeed clone, build, push, and the merge, cleanup and branches pages. A 375px width was checked once. Nothing real was touched; I typed no credentials.

### 1. Verdict
Today the UI suits a release engineer who knows git, not a functional analyst. The ticket board (keep or revert, drag and drop) is a good model, and the confirmation dialogs with a preview before every push are solid. The analyst is still the one who has to do the git work: pick the source branch and compare branch, read "dry run" logs, and decide on "Reset main en merge". The biggest structural reason is that the git model is the interface. The pages are named after git operations (clone, revert, promote, reset, force, lease), not after the analyst's goals ("kies tickets", "zet de release live", "stuur de mail"). Nothing shows a sequence (analyse, release, promote, announce) or says where you are in it.

### 2. Top 10 changes
1. **Add a visible release path** (stepper: Tickets kiezen, Release maken, Live zetten, Mail sturen), shown on all four dbt pages and the announce page. Where: `routes/+layout.svelte:23-37`, `routes/dbt/+page.svelte:77-82`. Today the hub shows four equal cards and "Volgende stap" appears only after the run (`new/+page.svelte:~215`). Effort M, frontend-only.
2. **Warn loudly when Jira is missing before any ticket decision.** Live: with Jira "not configured" every ticket gets "geen fix version", and the default (unchecked `keepEmpty`, `new/+page.svelte:157`) reverts all 6 tickets. I could push that and the UI showed no warning. A banner and a block or confirm on the board are needed. Effort S, frontend-only. Better: ask the backend for a "Jira unavailable" flag in the analysis.
3. **Translate all server text.** Examples seen live: "jira: secret JIRA_USER not found in dotenv (none), process environment" (`routes/dbt/+page.svelte`, header dot title), "SMTP credentials not configured (SMTP_USER / SMTP_PASSWORD)" (home card, announce, `announce/+page.svelte:116-122,132`), "Jira is not configured" (TicketCard), "main has nothing of release/2026_DROP05 yet: a new release" (promote), "planned" (VS push dialog). Add a `problems.ts`-style table or server error codes. Effort M, text plus API codes.
4. **Use ProblemCard on every page.** It is imported only by `Board`, `Execute` and `promote`. The five VaultSpeed pages and `BranchPicker` show the raw `notice error {error}` (`vaultspeed/merge:182`, `cleanup:313`, `branches:159`, `release:540`). Effort S, frontend-only. Add VaultSpeed rules to `problems.ts`.
5. **Hide git detail behind "Details".** Hashes, `--no-ff`, "HEAD detached at origin/dev; local branches removed: main" and "merge-base" are the content, not the footnote. Sources:
   - `lib/components/JobLog.svelte:93-101` (raw step stream)
   - `Execute.svelte:164-167`
   - `promote/+page.svelte:111-113,221-223`
   - `OutcomeView.svelte:26` (hash per step)
   - `new/+page.svelte:~190` ("Merge-base … source op …")

   Show one plain sentence ("6 tickets worden teruggedraaid, het nieuwe release-branch gaat naar GitLab") and collapse the rest. Effort M, frontend-only.
6. **Put a confirmation on "Announcement verzenden"** (`announce/+page.svelte:124`). It is the only irreversible, outward-facing action that sends with one click: no dialog, recipients not echoed, and it is re-sendable after "Verzonden". The button also stays enabled when SMTP is off (live: it still said "Niet verzonden: …"). Effort S, frontend-only (ConfirmDialog already exists).
7. **Say what promote does to production in plain words.** The dialog title is "release/2026_DROP05 promoten naar origin/main?" with the button "Reset main en merge" (`promote:212`), and the body mentions `--no-ff`. Replace with: "Dit zet 2026_DROP05 live op main (productie-pad). Terugdraaien kan niet zomaar." Add a rollback or undo note. Effort S, text-only.
8. **Auto-detect, not choose.** `new` asks for source and "Vergelijk met" (`origin/dev`, `origin/main`, free text, `new:~147-153`); `patch` and `promote` require picking a branch from a list and show `analyse a1`, `(a1)` ids and `Promotion`, `new/patch`. Put these under "Geavanceerd", pre-select the newest branch on promote and patch, and drop ids from user-visible text. Effort M, frontend-only.
9. **Rename for the audience and make naming consistent.** Examples: "Reverted/Behouden", "Promote", "Patch release" and "New release" (English headings: `routes/dbt/+page.svelte:78-80`, `new:119`), "Repair"/"Re-clone", "Sync met origin", "Eigen token…", "PML". Pick one term per concept: release branch vs "feature/" in VaultSpeed (a release is `feature/2026_DROP05` while zip branches are `release/201_DDL`, the inverse of dbt). Effort S text, plus M to remove the prefix inversion (backend config).
10. **Make job feedback accessible and plain.** `JobLog` has `aria-live="polite"` on the whole log list (`:77`) and the status table prints raw `done/failed/running` (`routes/dbt/+page.svelte`, `vaultspeed/+page.svelte:303`) while JobLog uses `statusLabel` ("klaar", "mislukt"). Add a one-line status summary above the log with a `role="status"` ("Bezig: stap 3 van 7", "Klaar: gepusht naar GitLab"), then log collapsed. Effort S/M, frontend-only.

### 3. Cross-cutting findings
**Language/concepts**
- Git jargon is the vocabulary (counts: about 155 "merge", 116 "revert", 94 "clone", 145 "push"). Examples: `Execute.svelte:165` ("Checkt … uit … cherry-pickt … (-m 1) … met een lease"), `Execute.svelte:173` (conflict options), `promote:111-113`, `release/+page.svelte:259` ("gepusht met een lease … daarna gemerged naar ABT, CBT en PRD", environment names hardcoded), `merge/+page.svelte:116-118` (Merge branch '…' into '…'). Verified live and from source.
- Mixed languages: English headings "New release", "Patch release", "Announcement" (nav: `+layout.svelte:30`), "Promote", "Direct fix", "Reset", "Preview", job log lines ("creating … from origin/dev"), job table statuses, "Gedetecteerd: new" (`promote:129`), "at {hash}" (`promote:181`). Verified live.
- Same thing, different names: "Opnieuw clonen…" (VS) vs "Re-clone…" (dbt); "Herstel de clone" vs "Repareer de clone"; "gecloned"/"cloned"/"niet cloned"; "preview"/"voorbeeld" ("Voorbeeld…" on promote, "Preview…" elsewhere, "Preview van de git-stappen…"); "analyse" for what an analyst would call "ticketlijst". From source.

**Guidance and flow**
- No flow indicator or "what is left" anywhere. The home page (`+page.svelte`) has three cards and no order. The first-run path on the dbt hub is clone, then identity, then Integraties, then actions, with the repo section above the fold and "Wie released er" blocking all actions (`routes/dbt/+page.svelte:183`: "Clone eerst."). Verified.
- The clone path shown ("/tmp/…/dbt-clone") and the repo URL form are exposed to every user; the analyst should never need them (`routes/dbt/+page.svelte:134,142`, `vaultspeed/+page.svelte:127`). Verified live.
- Good: empty states link on ("Analyseer eerst een nieuwe release", `announce:85`; "Clone eerst… op de VaultSpeed hub").
- Flow is inconsistent: after a dbt preview the confirm dialog opens by itself (`Execute:189`, `promote:163`) but on VaultSpeed you must click "Push feature/…" yourself (live). On the new release page the "Volgende stap" is hidden until the DAG question is answered (`new:~210`).

**Decisions and safety**
- Default is "revert everything without fix version" (see top 2). The board shows "Reverted 6" with every ticket "geen fix version" (live).
- `acceptLosses` / force: the wording ("Opnieuw aanmaken verliest 3 commits die enkel release/x heeft", `Execute:246`) is accurate but jargon. The danger button pattern works (`danger` on the confirm button for force/loss/reset). Reversibility is stated in only one place (cleanup "Terugzetten", which prints `git push origin <hash>:refs/heads/<branch>` verbatim, `cleanup:163`). Source only for the promote loss and rollback checkboxes.
- Cleanup defaults are tricky: the reason "Nooit in ABT" (`never_promoted`) is pre-checked (`cleanup:26`) next to a 30-day age filter; "waarvan commits gaan verloren" is a small red pill. Live: all four reason boxes checked.
- Release page "Opnieuw aanmaken vanuit main (een force push …)" is a plain checkbox (`release:~525`).
- `branches` lets anyone with push rights "Direct fix" a file on PRD with a free-text path (placeholder `vaultspeed/staging/manual_changes/DDL/QUERY_MODIFICATIONS.json`, `:171`) and a code editor. That is a developer tool on the same level as the analyst's tools.
- Drag and drop: the keyboard alternative exists (move button "← Behouden"), good.

**Feedback**
- Job logs mix timestamps and git output (`JobLog:93-101`); the dry-run log and the real-run log both stay on screen, so the page is about 3800 px tall after one release (live). The outcome list repeats each log line once more.
- `JobLog` polls every 500 ms (1.5 s waiting) with no backoff; "Contact met de hub verloren… Opnieuw proberen…" is good (`:111`).
- The hub status polls every 15 s (`+layout.svelte:66`). There is a global banner ("Bezig: … andere git-acties wachten", `:116`), good.
- Deep link `?analysis=a1` works (verified live: reopened the board). A page reload loses the branch and promotion choice (`promote` has `?branch=`; `release/new` does not keep the choice).
- Success states are clear ("release/x is gepusht", "Verzonden naar …").

**Features needing real services (source only)**
- GitLab sign-in (`SignIn.svelte`) asks for "Persoonlijke access token … scopes read_api en write_repository" with no link or steps to create one (the Jira form does have one, `Credentials.svelte:187`).
- Read-only users see "(read only)" in the header and disabled buttons with reasons in `title` tooltips and `.hint` (`+layout.svelte:80`, `Execute:179`); the reason text is the server's (English).
- Conflict resolution (`ConflictResolver.svelte`): per file three radios ("De versie van de branch behouden / De revert nemen / Het bestand verwijderen") and three-column diffs "Voor (common ancestor) / De branch nu / Na de stap". That is workable for a developer, not an analyst. The "Vermijd het door de selectie aan te passen" suggestion buttons are the right model for an analyst. Make them the primary route and say "vraag een developer" for the rest.
- DAG editing (`DagSteps.svelte`) puts a Python editor in the analyst flow for every new release ("Heeft … eigen stappen nodig in de dbt_release DAG … RELEASE_STATEMENTS"). A yes/no question with an editor behind it. Better: "Ja, ik laat dit door een developer doen" with an announcement note.
- Jira connected: ticket cards carry summary, status, assignee (`TicketCard:46-72`), which is the best analyst-facing view. Not verifiable live.
- Announce: the preview is a sandboxed iframe, good. The analysis picker lists any analysis, including one that was never released or pushed (`announce:98-100`); no check that the branch is pushed or promoted.

**Basics**
- A11y: `lang="nl"`, one `h1` per page, labelled inputs, `focus-visible` outline (`app.css:119`), `<dialog>` with `aria-labelledby`. Gaps:
  - Same `<title>` on every route ("Release Manager · dbt-vdp", live).
  - No skip link.
  - Header dots `repo / Jira / SMTP` use colour only plus a `title` tooltip, so the state is invisible to assistive tech (live DOM: `dot svelte-… on|title`).
  - `role="tab"`/`tablist` on buttons with no arrow keys or `tabpanel` (`announce:141`, `branches:153`).
  - Confirm dialog opens focus on a `<summary>` ("Changelog: …") rather than the dialog heading or Annuleren (live).
  - The ticket `<article draggable>` is fine with the move button.
  - Muted text `#6a707b` (about 5:1 on white) with 12-13 px hints (`app.css:244,306,367`).
- Responsive: 375px width is fine (no horizontal overflow, lanes stack to one column, tabs scroll), verified live.
- Density: very high on VaultSpeed pages (`release/+page.svelte` has a 40-line explanation; the zips table has 7 columns; filter syntax with `*` and `?`). Code-looking content on analyst screens: branch names in `<code>`, hashes, `git push …` command, JSON path placeholder, monospace inputs for DROP names.

### 4. Per page (worst / best)
- `/` : worst, the three cards do not say which to do first and show "enkel voorbeeld" or "niet gecloned" as pills; best, one clear entry per goal with status facts.
- `/dbt` : worst, repo and identity admin (paths, "Origin", "HEAD", "Gefetcht nooit") before any action; best, the repair/re-clone notice explains it does not touch origin.
- `/dbt/release/new` : worst, source and "Vergelijk met" fields and the silent all-revert default; best, suggestion "neem 2026_DROP05 over" and the derived release branch field.
- `/dbt/release/patch` : worst, the branch must be picked first and the page says "analyseer … cherry-picked"; best, "Volgende stap" links to promote and announce.
- `/dbt/release/promote` : worst, the "Reset main en merge" dialog and "Gedetecteerd: new"; best, the "Wat main krijgt" file/author diff.
- `/announce` : worst, one-click send with no confirmation; best, the HTML preview with included/excluded counts.
- `/vaultspeed` : worst, Zips table with "?" pills and cryptic statuses; best, the per-environment overview and the hint text.
- `/vaultspeed/release` : worst, density and the `feature/` vs `release/` naming inversion; best, release name proposals ("neem … over") and "Waarom staat een zip hier" explainer.
- `/vaultspeed/merge` : worst, "lease"/"Merge branch '…' into '…'" text and the free-choice of environment; best, the CI deploy plan and pipeline status link.
- `/vaultspeed/branches` : worst, PRD file editing and reset by commit hash; best, the history table with "head" and the reset preview.
- `/vaultspeed/cleanup` : worst, the pre-checked "Nooit in ABT" reason and the revealed git restore command; best, the reason explanations and blocking confirm for losses.

(`/dbt/announce` is not dead: live it redirects to `/announce?analysis=a1`.)

### 5. Bugs / dead ends observed
- The announce send button stays enabled when SMTP is not ready and then reports "Niet verzonden: SMTP credentials not configured (SMTP_USER / SMTP_PASSWORD)." (live, `announce:124`).
- The dbt job status column prints English raw `done` (live, `/vaultspeed` jobs table; source `routes/dbt/+page.svelte` likewise) while the JobLog pill is Dutch.
- The release page "Volgende stap" is hidden until the DAG question is answered; refreshing the page after pushing restarts that question (state is local, `new:24`). Source.
- `Execute.svelte:178` Preview button vs `Execute` dialog auto-open means a user who closes the dialog has no visible "re-open the confirmation" button other than starting another dry run. Source.
- Two entries reached the dialog: the `promote` page has two `<dialog>`s (the DAG commit dialog and the promote dialog); the first is closed so fine, but title text of the DAG dialog is "airflow/dags/dbt_release.py committen op release/…?" (live DOM).

### 6. Keep
- Preview, then bound confirmation (`expect`, `accept_losses`) on every write.
- The Kanban board with a keyboard move button.
- `ProblemCard` ("title, hint, actions, Melding collapsed") as the model for all errors.
- Suggested release names and "neem … over Tab" (`new`, `vaultspeed/release`).
- The file/author "ChangesView" diff after a release and before a promote.
- Credentials form: account derived from the identity, check-before-save, link to Atlassian token page.

### 7. Not verified
- Real GitLab sign-in, the read-only (no push) UI, Jira-connected ticket cards, filters on real data.
- SMTP success path and the mail HTML as a real client shows it.
- Conflict pause and resolver, pipelines, the DAG editor, the PML editor and upload.
- The VaultSpeed merge, reset and cleanup executions (I only opened their pages and previews).
- Screen reader behaviour and real keyboard-only operation (checked only through DOM attributes).

One correction to the engineer's report: the send button that stayed active without mail was by design (the hub then
only previews), not a bug. Both reviewers read it as broken, so the button is now absent when mail is not connected.

## Second walk of the non-technical analyst (after the rework)

Its findings of the second round were fixed afterwards as well, except the open points listed above.

**1. Verdict**
Mostly yes. I completed a dbt release end to end (working copy, identity, overview, picking 4 of 6 tickets, example plus confirmation, patch adding INTEL-105, setting live), and a VaultSpeed release up to and including ABT (composed 2026_DROP05.1 from 201_DDL and 202_ETL, sent to ABT, then stopped before CBT/PRD). Clean-up was walked through to the final confirmation dialog, which I cancelled. The announcement can only be viewed, and the default overview behind it gives a wrong mail (see item 1 below), so I could not safely prepare it without help. The mail cannot be sent at all and the page shows no send button, so I could not test sending.

**2. A to J**
- A: Solved. The warning "Jira is niet verbonden. Zonder Jira weet de hub niet welke tickets bij deze DROP horen: dan staat elk ticket standaard bij "Gaat niet mee"". The board shows "0 tickets gaan mee, 6 gaan niet mee" and the create button shows "4 tickets gaan mee".
- B: Solved. The confirmation reads "main, de productielijn, wordt gelijkgezet met deze release… Terug naar een eerdere release kan door die opnieuw live te zetten." The result is "release/2026_DROP05 staat live op main … Volgende stap: de aankondiging."
- C: Partly. The headings and buttons are Dutch and the glossary is good. English git lines remain (section 5).
- D: Partly. The question is now explained and marked "(voor ontwikkelaars)", and there is "Nee, geen extra stappen" and "Toch geen extra stappen". "Ja" still opens an empty editor with no example.
- E: Solved. The "In welke volgorde" box explains LDV, ABT, CBT, PRD. After ABT it says "De uitrol loopt nu in GitLab CI… Daarna: stuur de release naar CBT, als ABT in orde is." The warning is Dutch: "Nog niet uitgerold op de vorige omgeving: 201_DDL op LDV".
- F: Solved. It explains why no zips are proposed, offers "Toon elke zip branch", and you can proceed.
- G: Partly. Sending is gone and the page says "aankondigingen kan je bekijken, niet versturen". It explains the preselected overview, but the choice is still wrong (see 3.1).
- H: Solved. There is a numbered four-step bar with "huidige stap", but see 3.5 for its inconsistent state.
- I: Solved. "2 branches verborgen omdat de laatste wijziging jonger is dan 30 dagen. Toon ook branches jonger dan 30 dagen (2)", plus "Nooit in ABT".
- J: Partly. The dots have text labels ("werkkopie", "Jira", "mail") and are links to the integrations. The tooltips start in Dutch but append English, e.g. "(jira: secret JIRA_USER not found in dotenv (none), process environment)".

**3. Still stops or confuses**
1. [blocker] Announcement, overview dropdown. After a patch, the preselected overview is the patch (1 ticket). The mail then says "Total Tickets: 2", with INTEL-105 included and INTEL-106 excluded. INTEL-101 to 104 are missing. The page says "het nieuwste ticketoverzicht staat vooraf gekozen", but a non-technical user would send the wrong mail. Preselect the release overview, or combine release and patch. Even with the release overview selected, it still lists INTEL-105 as "gaat niet mee" although I patched it in.
2. [confusing] The announcement has no visible send or copy action. Say how to use the text without mail (copy the tab "Tekst").
3. [confusing] DAG question, "Ja, ik bewerk ze nu": still an empty editor with only "Op release/2026_DROP05 bestaat dit bestand nog niet: opslaan maakt het aan." Add an example or a "ask a developer" button.
4. [confusing] Task list. "release aanmaken" appears twice, both "klaar" (example and real), and VaultSpeed shows "clone <scratch>/vs-origin.git" as the task title. Above the real result, a stale block "Dit was een voorbeeld" also says "klaar".
5. [confusing] The step bar is inconsistent. /dbt still says "Voorbereiden: huidige stap" after I created and promoted a release. Reloading /dbt/release/new without ?analysis forgets the finished release and offers "neem 2026_DROP06 over". My selections survived a reload only because ?analysis=a1 is in the URL. The VaultSpeed bar still says "Release samenstellen: huidige stap" after the release exists.
6. [confusing] The home page shows no progress (which release exists or is live). The VaultSpeed Jira link goes to /dbt#integraties.
7. [confusing] Patch page. Tickets appear as "Revert "Merge branch 'feature/INTEL-105'…" with badge "weggelaten in de vergelijkingsbranch" and "Weggelaten door Review Tester". "Vergelijkingsbranch" is not explained.
8. [minor] "Nadien: 2 zips (201_DDL, 202_ETL), 0 PML scripts." in the VaultSpeed dialog. Also the unexplained badge "archief" and "nog niet uitgerold op LDV" on zips.
9. [minor] Clean-up. The row badge "commits gaan verloren" and "Overal samengevoegd/uitgerold" are heavy. 201_DDL and 202_ETL were never shown or explained as non-deletable.
10. [minor] The first load of the app was a blank page (one chunk request had no status). A reload fixed it.

**4. New problems**
- "bij deze DROP De wijziging wordt…" on the promote page has a missing full stop.
- "vergeleken met het verstuurderesultaat" (VaultSpeed) has a missing space or an odd word.
- The "[release_hub].repo_url" label appeared as a button (inside "Geavanceerd") as raw configuration text.
- The environment line "ABT … Merge branch 'feature/2026_DROP05.1' into 'ABT'" shows a raw git message.
- Three identical "Technische details" labels inside one dialog.
- On mobile, tables scroll sideways and the top menu is cut off ("Pat…").

**5. English or raw technical text visible**
- Top-bar tooltips: "secret JIRA_USER not found in dotenv", "SMTP credentials not configured (SMTP_USER / SMTP_PASSWORD)".
- Ticket titles: Merge branch 'feature/INTEL-101' into 'dev'; Revert "Merge branch…".
- "main staat nu op: Merge branch 'release/2026_DROP05' into main", "initial · Review", "skeleton · Review … d9b7583", "ABT op d9b7583b vergeleken".
- Home: "origin/dev", "origin/main".
- Announcement tab content (the mail itself): "VDP Release Announcement", "Included Features", "Excluded Features (Filtered)", "COMMITTED BY". The page says this is on purpose ("De mail zelf is in het Engels").
- "Aandacht nodig: … Fix version".

**6. Not seen**
- Sending to CBT and PRD (I stopped at ABT).
- The confirmed delete (cancelled at the final dialog).
- Saving the Jira or mail forms (instructed not to). I only opened the Jira form: "Account review@example.com", "API-token".
- Actual mail sending (impossible).
- The PML script editor, the "Branch terugzetten" form and the drag-and-drop on the board (I used the buttons).
- Drag-based moves and the Technische details contents (not needed to understand the pages).
