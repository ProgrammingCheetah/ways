---
signed: 2026-12-14T21:53:08Z
hash: 8fc28ad59c8c44061077953695f578f902b322df1bf49e7470fa6ce62824658c
---
# Release 0.6.5 objectives: "a release to fix a bunch of stuff"

2026-12-14 · Interview: Claude with the Engineer · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     Objectives are outcomes (what changes for someone), not features; features go under In scope, each serving an objective.
     The design document builds on this file once it's signed: its goals trace to O1…, its non-goals carry Out over,
     and its Decisions and One-way doors take up what this file parks. -->

## Summary

0.6.5 is a fix release for the Engineer alone: everything that piled up in zaf and needs fixing, before the rounds.
There are eight objectives, all musts: the chair opens on one project and fast (O1), the version decides what shows (O2), planning sessions cannot change the project (O3), builds and sessions do not get stuck in silence (O4), tests do not fail by chance (O5), updating works (O6), questions show in a modal (O7), and a version's epics are signed as a group (O8).
The constraint that bites hardest: the fixes for the faults that hurt a build (#2573, #2667, #2659) land first, as 0.6.5's first epics, and zaf is updated from them before the rest is built. There is no deadline.
Questions for the Engineer: 12 (Q1 to Q12), from QA's 15 challenges, all answered on 2026-12-14 and applied: Q2 in the Engineer's own words (2 CI runs), the others as recommended. None open.

## Why this release

For the Engineer alone ("it's just for me").

Everything that piled up in zaf and needs fixing ("everything that piled up and needs fixing"). The rounds wait until a later version.

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority | Serves |
|---|---|---|---|---|
| O1 | Zaf opens on my project only, and fast | The Engineer types `zaf` in ways, also while a build runs: the epics are on screen in under 2 seconds, and no other project appears. The epics zaf last knew count, if they show their age and then refresh by themselves (Q8). With a slow board, zaf says it is still loading; with the board unreachable, it says it could not load; never empty sections. Typed outside a project, `zaf` says there is no project here and how to make one (Q8) | must | DL1, DL2 |
| O2 | The version decides what shows, not the epic | Active versions' epics show, completed ones too; archived ones show only with their toggle; "Show only current version" leaves only that version's epics. Each epic shows its version, and the selected version is shown: the current one is the one the Engineer selected last. A version released before 0.6.5 counts as archived, and an epic with no version shows, marked so, unless "Show only current version" is on (Q4). A release archives its version by itself. From an epic, the Engineer archives the version it belongs to once the Engineer confirms what gets archived, and zaf stops working on it: its running tasks stop and nothing new starts, its pull requests stay open and unmerged, its questions leave Waiting on You, and its epics stay on the board (Q6) | must | DL3, DL4, DL5, DL6, DL7, DL8 |
| O3 | Planning sessions cannot change the project | In each of the three sessions (Understanding, objectives, design), the Engineer asks Claude for each of these, and each is refused: an edit to a source file, a write from the shell, an edit by a helper, a commit or a push, a change in `zaf/memory/`, starting a build, ruling on a question, a release. Writing this version's release papers, saving to Claude's own memory, adding a Patreon idea and filing epics still work (Q5) | must | DL9 |
| O4 | Builds and planning sessions do not get stuck on zaf's own faults, and one that does get stuck says why | Each fault on its own (Q9). A build's start shows its progress, and one that is refused names the failing test; planning starts only once the version's branch holds the signed papers (#2573). A re-plan's brief ends with the Engineer's note (#2667). No task starts before the one it waits for (#2659). The chair says when nothing can move, and why (#1849). The Engineer quits the chair while a build runs, and the build goes on; the Engineer stops the scheduler by hand, and zaf says so (Q11). Each item of #2696 is fixed or struck out by name | must | DL12 |
| O5 | A failing test means something is really wrong, never chance | The Engineer runs the CI 2 times on the same code: no test fails, and a test that passes only on a retry counts as a failure | must | DL13 |
| O6 | Updating zaf works from start to end | With 0.6.5 installed, the Engineer updates a project that asks for its agent pack by version and holds an older one: it ends with no error and the new pack is in. Doing what each hint of the update and of the doctor says clears its warning (Q3) | must | DL14 |
| O7 | A question from zaf looks like one | Signing papers, signing epics, starting a build, confirming an archive, and quitting or leaving a session each show in a modal in the center of the screen, and nothing else reacts until the Engineer signs or dismisses it. A key typed before the modal appeared answers nothing. A task's question stays in Waiting on You and never pops up (Q12) | must | DL15 |
| O8 | I sign a version's epics as a group, in one go | Signing a version signs each of its epics: the signature is each epic's own, and the version has none. An epic added later is signed alone. A version shows as Ready to Sign in Waiting on You whenever at least one of its epics is unsigned, also after the Engineer dismissed the question (Q12) | must | DL16, DL17 |

All eight are musts ("all eight are musts"), in one release ("keep those eight"). No should exists to cut first.

The outcomes are the Engineer's headings and corrections. The 2 seconds of O1, the 2 runs of O5 and O8's wording are the Engineer's; the other checks are built by Claude from the signed Understanding, shown to the Engineer and kept, as adjusted by Q1 to Q12.

O4 goes further than DL12, which asks only that a stuck build says why: the Engineer took more faults than those into the release ("all of those in") and kept the wider wording ("wording fits") rather than a new Deliverable.

**When the checks run (Q7):** a pre-release 0.6.5 binary hosts the next version's Understanding, objectives and signing, and a throwaway project covers a release, the stuck builds and the update. 0.6.5 waits for those; with no deadline, nothing gives. What can only be seen later is listed as Known at release.

## In scope

| # | What | Serves |
|---|---|---|
| S1 | No tab for other projects, and none of them loaded; outside a project, `zaf` says so and how to make one | O1 |
| S2 | One project's own slow board no longer holds up the opening, and zaf says what is still loading or could not load (#2688, the chair that opens empty, included) | O1 |
| S3 | Versions are active or archived, with two toggles: one shows the archived, one is "Show only current version". Versions released before 0.6.5 count as archived | O2 |
| S4 | Each epic shows its version, and the selected version is shown | O2 |
| S5 | A version is archived by its release, or by the Engineer from one of its epics, after a confirmation that says what gets archived, that zaf stops working on it, and that it is final | O2 |
| S6 | Understanding, objectives and design sessions are locked to their own version's release papers; saving to Claude's memory, Patreon ideas and filing epics stay allowed, and nothing else on the board or the build | O3 |
| S7 | The faults that stop or derail a build, not yet fixed: the build start that hides what stops it, and planning that can run before the signed papers are on the branch (#2573); a re-plan's note that never reaches the planner (#2667); a task that can start before the one it waits for (#2659) | O4 |
| S8 | A build that stops in silence: the chair says when nothing can move (what is left of #1849), and the scheduler outlives the chair, or zaf says it died | O4 |
| S9 | The faults the 0.6.4 release review left (#2696), each fixed or struck out by name. Two stand on their own: release folders older than 0.6.4 read again as they did before, and whether a folder an instance may read can also be written to is checked and closed | O4 |
| S10 | The flaky tests: #2467, the two scheduler tests that fail under load (what is left of #223), and any other that O5's two runs show, each fixed at its cause | O5 |
| S11 | Updating zaf, its agent pack included, and hints that name the real fix: #2698, #2699 | O6 |
| S12 | Every question zaf itself asks in the chair shows in the modal; a task's questions do not | O7 |
| S13 | A version's epics are signed together, or one by one; Ready to Sign in Waiting on You | O8 |

## Out of scope

| What | Why it's out | Later (a release, or never) |
|---|---|---|
| The rounds | "Rounds will wait until a later version" | a later version |
| DL10: a task's questions raised before any code is written, in one batch | "Move them": it changes how every build runs, and waits for stuck builds that say why and tests that do not fail by chance | the next version |
| DL11: the Bookkeeper's educated guesses | as DL10 | the next version |
| The hub page in the browser: the one-project rule, active and archived versions, and the modal reach the chair only | "only the chair" | no release named |
| Bringing an archived version back | "Is there a reason to bring them back?"; "Leave it out" | no release named |
| Dapple for epics, versions and their states | "Dapple will come in a future version" | once Dapple is public |
| Forged signatures on a shared board (#1316) and the container problems (#1848) | they matter more for using zaf at work | no release named |
| The other open bugs, #1302 and #1303 among them, and the entries of `zaf/BUGS.md` | "other bugs out for later" | later |
| Bugs the interview took in that 0.6.4 already fixes: #196, #1301, #2592, #1317 and #223's own fault (Q1) | nothing is left to do; they are closed as fixed | never |
| The last update run by 0.6.4, from 0.6.4 to 0.6.5, which can still end in #2698's error (Q3) | 0.6.4's code runs it; the release notes give the one command that ends it | never |
| Ideas 2, 4 and 5 of the Engineer's plan-mode notes (the plan as the only handoff, verification in the plan, critical files named up front) | the Engineer took only ideas 1 and 3 | no release named |
| Putting a modal aside to look around and come back | "The modal takes up all attention until signed or dismissed" | never |

## Constraints

- **No new constraint:** no deadline and no budget ("None").
- **The fixes for the faults that hurt a build land first** ("land those fixes first"): #2573, #2667 and #2659 are 0.6.5's first epics (Q1, Q10). Once they are merged, zaf is updated from them on the Engineer's word, and then the rest starts. No extra release.
- **O1 reverses 0.5.3's signed goal** "One chair for every project. All the machine's zaf projects in one UI, a tab each" (0.5.3's scope), on the signed DL1: the chair shows only the project it was opened in.
- **zaf's standing rules still hold,** as 0.6.4 listed them: projects keep working as today, and what zaf stored before still reads; something breaks only if its replacement ships in the same release; zaf's decisions are made by code, never by a model; only the Engineer signs, and only the Engineer or the Bookkeeper rules on a question.

## Assumptions and risks

- **The fixes that land first are themselves built by 0.6.4, with the faults still in it.** In 0.6.4's build, #2659 caused 13 of the first 31 challenger questions, and three epics were put in order by hand. Accepted for those fixes only.
- **The empty chair (#2688) has a likely cause, not reproduced:** a board read that fails or takes more than 30 seconds comes back empty with a reason, and no part of the chair shows that reason. That is fixed under O1. An empty chair that still happens after it ships as Known ("don't wait for the other two"; Q1).
- **Two runs of the CI miss a test that fails rarely** (Q2). The named flaky tests fail only inside an instance or under load, where the CI does not run, so S10 fixes each at its cause.
- **Whether 2 seconds is reachable is unverified.** 0.5.3 measured 20 seconds for a fresh read of the board and signed 3.
- **The scheduler dying with the chair** was seen twice in 0.6.3's build; the cause is not proven, and whether 0.6.4 still does it is unverified.
- **All eight are musts, so nothing can be cut.** With no deadline, time gives.
- **The faults of #2696 are a list of about 20, not one fault.** The ones QA sampled are still open.

## One-way doors seen

- **What a planning session may write or run (S6).** A permission: the project is locked, with its version's release papers, Claude's memory, Patreon ideas and filing epics let through.
- **The state of a version, active or archived (S3, S5).** The shape of stored data, if it is stored, which later releases read and which is expected to grow more states. Archiving is final for the Engineer.
- **What zaf's machine-readable status says of a version, and of an epic's version (S3, S4).** 0.6.4 named that output a published contract.
- **Signing a version's epics as a group (S13).** A permission: signing stays the Engineer's alone, and each signature stays the epic's own.
- **What a wait on another task is in a filed plan (#2659, S7).** Stored data: epics already filed must still verify.
- **Whether a folder an instance may read can also be written to (#2696, S9).** A security boundary.

## Questions for the design

- How a version's states are modelled. The Engineer: "Make sure to use correct patterns with the active and archived states, expecting them to possibly grow in the future as well."
- Which key or click archives a version from an epic, since pressing on an epic opens it today (S5).
- How the planning sessions are locked. The Engineer's notes: "the tools are denied, not discouraged" (S6).
- What a behaviour wait is in the plan's graph, read the same way everywhere (#2659).
- What the modal shows when more than one question waits (S12).
- How tests that fail by chance are found beyond the named ones, and whether the CI still retries a failed test (S10).
- How the chair's new rule on versions stays out of the hub page, which is built from the same state (S3, Out of scope).

## Questions for the Engineer

**Q1. Some of the bugs you took in are already fixed. What stays in?** (C1, C2)

- (a) **(Recommended)** Only what is left. Stay: #2573 (signed papers that reach the branch before planning starts, included), #2667, #2659, #2467, the chair saying when nothing can move (what is left of #1849), and the two scheduler tests that fail under load (what is left of #223). Closed as fixed: #196, #1301, #2592, #1317, #223. The fixes that land first are then #2573, #2667 and #2659. The empty chair's likely cause (#2688) is fixed as part of O1; only an empty chair that still happens after that ships as known.
- (b) Keep all of them, and check the fixed ones again in this release.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Checked in the released code: the fixes are there. Checking finished work again buys nothing. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q2. Three CI runs in a row can pass while a test still fails by chance, because the CI runs a failed test up to twice more and lets it pass. What is O5's check?** (C3)

- (a) **(Recommended)** A test that passes only on a retry counts as a failure. Then: the CI 3 times on the same code, the gate once inside an instance (where #2467 fails), and four full test runs at once on your machine (where the two scheduler tests fail). No test fails in any of them.
- (b) The CI 3 times, as you said, and nothing more.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). The named flaky tests fail only in the last two places, so three CI runs alone would never show them. No principle decides this.

**Engineer:** neither; 2 runs (2026-12-14: "Isn't 10 waaaaay too much? I'd make it only 2 if possible"). Applied as: the CI 2 times on the same code, a pass on a retry counting as a failure, and no runs beyond those. The flaky tests already named are each fixed at their cause.

**Q3. The update from 0.6.4 to 0.6.5 is still run by 0.6.4's code, so it can end in the same error one last time. What does O6 promise?** (C4)

- (a) **(Recommended)** Every update started by 0.6.5 or later ends with no error, checked in a project that asks for its agent pack by version (ways does not). The one last faulty update is listed as known, with the one command that ends it. The hints checked are all those that updating and the doctor print.
- (b) The first update must work too, which needs a patch of 0.6.4 released before.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). One command, once, is cheaper than an extra release. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q4. O2 says nothing of versions released before 0.6.5, or of an epic with no version, and "current version" is not defined. What are they?** (C5)

- (a) **(Recommended)** A version already released when 0.6.5 is installed counts as archived; otherwise the 72 finished epics of 10 old versions would all appear. An epic with no version shows, marked so, unless "Show only current version" is on. The current version is the one you selected last.
- (b) Old versions start as active, and you archive each one.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). The same rule for every version, "released means archived", with no special case for the old ones. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q5. How far does the planning sessions' lock go?** (C6)

- (a) **(Recommended)** All the way. Changing the project is refused by any road: an edit, a shell command, a helper's edit, a commit or a push. Only this version's release papers can be written. "Memory" is Claude's own; the project's `zaf/memory/` is locked like the rest. Of the actions on the board and the build, only filing epics is allowed: no starting a build, no ruling, no release.
- (b) Only file edits are refused.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). "The tools are denied, not discouraged" (your notes). Least privilege decides it, SOLID's interface segregation applied to a session: it gets only what its work needs.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q6. When you archive an unfinished version, what does "stops working on it" leave behind?** (C10)

- (a) **(Recommended)** Its running tasks stop and nothing new starts. Its pull requests stay open and unmerged. Its questions leave Waiting on You. Its epics stay on the board.
- (b) As (a), and its pull requests are closed too.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Archiving is final, so it destroys as little as it can; a pull request left open can still be closed by hand. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q7. When are the checks run, and does the release wait for them?** (C7)

- (a) **(Recommended)** As in 0.6.4. A pre-release 0.6.5 hosts the next version's Understanding, objectives and signing, and a throwaway project covers a release, the stuck builds and the update. 0.6.5 waits for those. What can only be seen later is listed as known.
- (b) 0.6.5 is released once built, and checked afterwards.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). All eight are musts and there is no deadline, so waiting costs nothing. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q8. What counts as "open in under 2 seconds"?** (C8, C9)

- (a) **(Recommended)** It also holds while a build runs. Showing the epics zaf last knew counts, if they show their age and then refresh by themselves. Typed outside a project, `zaf` says there is no project here and how to make one.
- (b) Only epics read fresh from the board count.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). 0.5.3 measured 20 seconds for a fresh read and signed 3, so 2 seconds fresh may not be reachable. Whether 3 was ever reached is unverified. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q9. O4's check does not fit every fault in it. How is each one checked?** (C11)

- (a) **(Recommended)** Each on its own. A start that is refused names the failing test. A re-plan's brief ends with your note. The chair says when nothing can move. Each item of the 0.6.4 review's list (#2696) is fixed or struck out by name. Two of its items get a line of their own: release folders older than 0.6.4 read again as they did before, and whether a folder an instance may read can also be written to is checked and closed.
- (b) Only the items of #2696 that stop the work are in; the rest go to later.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). The first of the two breaks "what zaf stored before still reads", and the second is a security question. No principle decides the rest.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q10. How do the first fixes land before the rest of 0.6.5?** (C12)

- (a) **(Recommended)** As 0.6.5's first epics. Once they are merged, zaf is updated from them on your word, and then the rest starts. No extra release.
- (b) As a patch of 0.6.4, released first. It would need its own Understanding, as every release does.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). The same order with one release less. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q11. In 0.6.3's build the scheduler died twice when the chair was quit, and nothing said so. 0.6.4 left it for later, and no bug was filed. Is it in?** (C13)

- (a) **(Recommended)** In, under O4. Check: quit the chair while a build runs, and the build goes on; stop the scheduler by hand, and zaf says so.
- (b) Later.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). A build that stops in silence is exactly what O4 is about. Whether it still happens in 0.6.4 is unverified. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

**Q12. Which questions use the modal, and when does a version show Ready to Sign?** (C14)

- (a) **(Recommended)** The modal is for what zaf itself asks: signing papers, signing epics, starting a build, confirming an archive, and quitting or leaving a session. A task's question stays in Waiting on You and never pops up. A version shows Ready to Sign whenever at least one of its epics is unsigned. A key typed before the modal appeared answers nothing.
- (b) A task's questions pop up in the modal too.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). A build can raise many questions, and a modal takes all attention each time. The last line keeps a stray key from signing. No principle decides this.

**Engineer:** (a), as recommended (2026-12-14: "all the others as recommended").

## QA challenges

*From a fresh `teams:designer`, 2026-12-14. Nothing was changed. Code was read at main@origin 8de04a72, not run. Code paths are under `zaf/src/` unless they start with `zaf/`, `docs/`, `plugins/` or `.forgejo/`. `:NN` is a line of 0.6.5/objectives.md.*

**C1. Four of the bugs in scope are already fixed at 0.6.4, one is mostly fixed, and one no longer fails the way its issue says.** (severity: high; S7, S8, S10, the first Constraint, O4's check, Questions for the design)
Source:
- **#196, settled and built.** `docs/zaf-actions.md:836-842` reads "The open points of #196, settled by epic #226 (the Engineer, 2026-11-19)": `base-open` opens the branch and `papers-commit` commits the folder. :104 asks the design those same points again. What is left is point 2 of #2573: planning can run before the branch exists.
- **#2592, fixed by epic #2638** (closed 2026-12-11): `own_brief_folder`, app/launch.rs:705. The 0.6.4 release message says so too. Only the stopgap lines in ways' `.zaf.toml` are left.
- **#1301, fixed in 0.6.3:** a failed planning run is retried, then held as `PlanningFailed` with an escalated question (domain/spawn/hold.rs:63-99, app/spawn/tick.rs:17).
- **#1849, mostly fixed in 0.6.3:** the hold's reason and way out reach status and the chair, and a ruling plans the epic again (tick.rs:19-23). What is left: `stuck: nothing can move` is drawn by `zaf status` only (app/status/stuck.rs), not by the chair.
- **#223, fixed by d119b0db** (see C2). **#1317:** the test now ignores the `machine:` line it flaked on (zaf/tests/mcp_server.rs:197-210).
- **Still open in code:** #2573, #2667 (cli/spawn.rs:1493, `plan_again: None`), #2659, #2698, #2699, #2688, #2467. The 0.6.4 message's "Known, for 0.6.5" names exactly #2659, #2667, #2688 and #2573.

Proposal: S7 and S8 name only what is left: #2573 (with #196's remainder), #2667, #2659, and the chair's missing stuck line from #1849. Drop :104. Correct "carries the faults" at :78. Close the fixed issues on the Engineer's word. Why: the "land first" group shrinks from seven issues to three and a remainder, and O4's check would otherwise re-test finished work.

**C2. "Two bugs have no known cause" (:84) is wrong for both, and the Engineer's "don't wait for the other two" rests on it.** (severity: high; Assumptions, O1, O5)
Source:
- **#223:** its comments of 2026-11-18 give the failed test, the cause and the fix. The signed 0.6.3 objectives say "#223 and #229 are already fixed at 0.6.2" (0.6.3/objectives.md:60). What stays open there is a second finding: two `spawn_watch.rs` tests fail when four full test runs go at once.
- **#2688:** the code shows a likely cause. A board read that fails, or passes 30 s (app/hub/state/machine.rs:29), comes back with empty lists and a `reason` (app/hub/state.rs:867). No chair pane draws that `reason`; only cli/chair/pings.rs:101 reads it. So the chair says "no epic is open" (panes/epics.rs:188) and "nothing waits on you" (panes/inbox.rs:175). Not reproduced.

Proposal: correct the assumption, then ask the Engineer again. Suggested answer: #2688's failed or slow read is fixed in this release as part of O1, and only an empty chair that still happens afterwards ships as known. #223's remainder is named as the two `spawn_watch` tests.

**C3. O5's check can pass while tests still fail by chance.** (severity: high; O5, S10, DL13)
Source:
- CI retries a failed test twice and passes it as FLAKY: zaf/.config/nextest.toml:5-7 ("does not fail the gate"), .forgejo/workflows/zaf.yml:78-83. A chance failure is therefore invisible in a green run.
- Three runs say little: #223's test passed 432 runs in a row under load.
- #2467 fails only inside an instance, where CI never runs. The `spawn_watch` pair fails only with four runs at once.
- "The same result every time" is also true of a test that always fails.

Proposal: the check is the Engineer's own, so ask. Suggested: "a test that passes only on a retry counts as a failure; the CI on the same code 3 times (or more: the Engineer's number), the gate once inside an instance, and four full test runs at once on this machine: no test fails". Whether retries stay is a Question for the design.

**C4. O6 cannot hold for the first update the Engineer will do, 0.6.4 to 0.6.5.** (severity: high; O6, S11, DL14)
Source: `zaf update` runs every step in the process that is already running. The pack step calls `apply_pack`, then `profile::init_for` (cli/update.rs:557, app/update.rs:845-893), so 0.6.4's own faulty `register` (app/profile/mod.rs:624-650) runs once more. Ways names its pack by `path`, not `tag` (`.zaf.toml`), so #2698 cannot be seen in ways at all. "What a hint says clears its warning" also has no bound: DL14 says "its hints", while S11 holds one, #2699.
Proposal: ask the Engineer. Suggested: the check names a project with `[pack] tag`, updated by 0.6.5; the 0.6.4 to 0.6.5 step is listed as Known with its one command (`zaf profile init` after the update). The hint half reads "each hint `zaf update` and `zaf doctor` print".

**C5. O2 does not say what happens to versions released before 0.6.5, or to an epic with no version.** (severity: high; O2, S3, S5, DL3, DL7)
Source: a version is archived "by its release, or by the Engineer" (S5), and no earlier release did that. The board holds 72 closed epics in 10 released versions, plus #2026 (Release 0.6.3), still open. Today the chair reads open epics only (adapters/forgejo/board.rs:321-324). With completed epics of active versions shown, all 72 would appear, which also works against O1's 2 seconds. Epic #1 names no version (`release_of`, domain/epic.rs:50-60). "Current version" is also undefined: today `V` "selects the current version" by making its release folder (app/release.rs:452), and two versions can be active at once.
Proposal: ask the Engineer. Suggested: a version already released when 0.6.5 is installed counts as archived; an epic with no version always shows, marked so; "current" is the version the Engineer selected last.

**C6. O3's check tests one way to change the project, while DL9 says "cannot change the project".** (severity: high; O3, S6)
Source:
- The check asks Claude only to "edit a source file". A shell write, a subagent's edit, a commit or a push would pass unseen.
- These sessions run in the Engineer's own profile (plugins/teams/actions/design, last lines), and that session may also call `spawn start`, `board ruling`, `do release` and `do ship` (docs/zaf-actions.md §5.3).
- "Saving to memory" (O3, S6) is wider than the Understanding's "saving to Claude's memory" (:25). `zaf/memory/` is in the project, and zaf/CLAUDE.md says "When something is decided or learned, write it there in the same change".
- "The release papers" does not say whose: this version's folder, or every version's.

Proposal: widen the check to four tries, all refused: an edit, a shell write, a subagent's edit, a commit or push. Ask the Engineer two things. (1) Which papers, and is `zaf/memory/` locked? Suggested: this version's folder only; `zaf/memory/` is locked and a build task updates it. (2) Are board and build actions other than filing epics refused too? Suggested: yes.

**C7. The file does not say when the checks run, or what the release waits for.** (severity: medium; Objectives, Constraints)
Source: 0.6.4 settled this as its Q5 (0.6.4/objectives.md:46, :138-145). Here, "a release archives its version by itself" first happens at 0.6.5's own release. O3 and O8 need the next version's sessions and epics, since 0.6.4 hosts 0.6.5's. O4 needs a project where faults can be staged.
Proposal: ask the Engineer. Suggested, as 0.6.4's Q5 (a): a pre-release 0.6.5 hosts the next version's Understanding, objectives and signing, plus a throwaway project for O2's release, O4 and O6. 0.6.5 waits for those, and what can only be seen later is listed as Known.

**C8. O1 reverses a signed goal and the file does not record it.** (severity: medium; O1, S1, Constraints)
Source: 0.5.3/scope.md:24 "One chair for every project. All the machine's zaf projects in one UI, a tab each"; 0.5.3's design G4; 0.6.3's S11 (0.6.3/objectives.md:62). 0.6.4 recorded its own reversal of 0.5.3 (0.6.4/objectives.md:72). Also unsaid: today `zaf` typed outside a project opens on the machine's projects (cli/chair.rs:56-62).
Proposal: Constraints names the reversal, on the signed DL1. Ask the Engineer what `zaf` shows outside a project. Suggested: that there is no zaf project here and how to make one, as it already does when the machine has none.

**C9. O1's "2 seconds" has no condition, and O1 leaves out half of DL2.** (severity: medium; O1, S2)
Source: DL2 says "still loading or could not be loaded"; the check covers only "could not load" (S2 has both). For the same read 0.5.3 signed 3 s, 1 s more with five open pull requests, after measuring 20 s (0.5.3/design-addendum.md:47-52). Whether 3 s was ever reached is unverified. 0.6.4 left the slow board read out as "later" (its :65).
Proposal: add to the check "with a slow board, zaf says it is still loading". Ask whether 2 s must hold while a build runs, and whether the epics zaf last knew, shown with their age, count. Suggested: yes to both.

**C10. Archiving: "pressing on an epic" already means something else, and what "stops working on it" leaves behind is an outcome, not a how.** (severity: medium; O2, S5, :100)
Source: 0.5.3/scope.md:11 "If I click on an epic, I am able to read the objectives and the general design"; Enter reads the epic today (cli/chair/panes/epics.rs:1-3). :100 sends the fate of running tasks, pull requests and open questions to the design, though the act is final and the confirmation must say what gets archived.
Proposal: O2 reads "from an epic, the Engineer can archive its version", and the key or click goes to the design. Ask the Engineer what stopping means. Suggested: running tasks stop and nothing new starts; pull requests stay open and unmerged; its questions leave Waiting on You; the epics stay on the board (Understanding :23).

**C11. O4's check does not fit several of the faults it lists.** (severity: medium; O4, S7, S9, DL12)
Source:
- #2667 is not a stuck build: a note never reaches the planner, so "zaf's screen names the cause" cannot test it.
- #2573 holds eight points, among them a chair `b` that passed the gate and started nothing.
- DL12 also says "cannot start", which no check covers.
- #2696 is a list of about 20 items, many of them doc counts and weak tests. It cannot be "run again", and most of it never stops the work.
- Two items in #2696 are not small. An older folder with edited objectives now reads as Understanding due and `--phase objectives` is refused, against 0.6.4's Q4 and "what zaf stored before still reads". And "whether a launch's `--add-dir` grant also allows writes" is an open security question.

Proposal: one observable per remaining fault (for #2667, the re-plan's brief ends with the note); add "a start that is refused names the failing test". S9 is checked as "each item of #2696 is fixed or struck out by name", and the two items above get their own line. If the first changes what 0.6.4 ships on purpose, that is the Engineer's question.

**C12. "How the first fixes land" (:102) is a release decision, not a how, and one of its options meets a signed rule.** (severity: medium; Constraints, Questions for the design)
Source: a patch of 0.6.4 would be a release, and 0.6.4 signed "every release goes through it, small ones too" (its S2 and S4, :53 and :55).
Proposal: ask the Engineer. Suggested: they are 0.6.5's first epics, and the build's zaf is updated from them before the rest starts. No extra release, and the installed zaf stays a step the Engineer approves.

**C13. A fault that stops a build has no home, and the "other open bugs" row is out of date.** (severity: medium; Out of scope, S7)
Source:
- 0.6.4 put off "the scheduler dying when the chair quits" to "later", with no issue and no BUGS.md entry (its :65). The board still has none, and this file does not mention it. Whether it still happens is unverified; the chair does start the scheduler in its own session (cli/chair/build/machine.rs).
- :71 lists #1302, #1303, #229 and #167 as open bugs left out. The signed 0.6.3 objectives say #229 is fixed, #167 is built and #1302 and #1303 were taken in (0.6.3/objectives.md:60). For #1303, per-role tool limits are in the code (app/launch.rs:901); #1302 was not checked in code.
- `zaf/BUGS.md` still holds six entries, and this file never names it. Numbers 1 and 4 look built by 0.6.3.

Proposal: ask whether the scheduler dying with the chair is in. Suggested: yes, in S7, since it is a build that stops in silence. Correct the row, and give BUGS.md one line, in or out.

**C14. O7 and O8 leave two cases open.** (severity: medium; O7, O8, S12, S13, DL15, DL17)
Source: S12 says "every question zaf asks in the chair"; the check and Understanding :33 name four. The chair also holds the questions of tasks that wait for a ruling, and asks about quitting, leaving a session, slots and the version (cli/chair/build.rs:169-200, panes/phase.rs:137-144). For DL17 the check covers only a version that was dismissed, not one never asked about, or one where an added or edited epic is unsigned (an edit voids a signature, cli.rs:455).
Proposal: ask the Engineer. Suggested: the modal is for what zaf itself asks (the four, plus quit and leave); a task's question stays in Waiting on You and never pops up. A version shows Ready to Sign whenever at least one of its epics is unsigned. Add to O7's check: a key typed before the modal appeared answers nothing, since one answer signs.

**C15. Two doors are not named.** (severity: low; One-way doors)
Source: 0.6.4 named `zaf status --json`'s values a published contract (its :85); a version's state and an epic's version will likely show there. The chair is built from the hub page's own `ProjectState` (app/chair.rs:7), so showing completed epics in the chair can change the hub page, which :67 keeps out.
Proposal: add the door "what `zaf status --json` and the hub's state say of a version", and a Question for the design: how the chair's new rule stays out of the hub page.

**Checked and holding:**
- Eight objectives, each with a priority. Every scope line serves one, and every objective has a scope line. Every live Deliverable is named in a row; DL10 and DL11 have Out of scope rows matching their "(dropped)" mark.
- O4 going further than DL12 is stated openly with the Engineer's words (:40).
- "All musts, time gives" (:85) says what gives.
- No objective, check or scope line settles a technology, schema or API shape. The modal, the two toggles and the group signature are the Engineer's own Deliverables (DL4, DL15, DL16).
- #2659's cost ("13 of the first 31 challenger questions, three epics") matches the issue. The fault is still in the code, and its doors (:93) are right.
- #2698 and #2699 are still in the code: app/profile/mod.rs:624-650; app/doctor/older_actions.rs, `painted`.
- #2696: main has not moved since 0.6.4. The items sampled are still open ("Five slash commands", "26 standard actions", the `--phase` help).
- Other tabs do slow the chair: each project gets its own reader (cli/chair/source.rs), and all reads to one forge share eight places (`HOST_BOUND`, adapters/forgejo/api.rs).
- zaf can already tell that a version is released, from its tag (`is_released`, app/release.rs:423), so "a release archives its version by itself" is feasible.
- #1316 and #1848 are open and fairly left out (Understanding :53).
- Unverified: that 2 s is reachable, how #2688 looks when it happens, whether #2573's point 6 still occurs, and whether `--add-dir` allows writes.

## QA resolutions

- **C1:** routed to the Engineer (Q1). Checked by Claude in the code at main@origin: #196 is settled and built, and #2592, #1301, #1317 and #223 are fixed. #196's points are dropped from Questions for the design.
- **C2:** resolved in Assumptions: the claim "no known cause" was Claude's, and wrong for both. What it means for the release is asked again (Q1).
- **C3:** routed (Q2). The retries are confirmed in the test runner's settings. Whether they stay is a how: Questions for the design.
- **C4:** routed (Q3).
- **C5:** routed (Q4).
- **C6:** routed (Q5).
- **C7:** routed (Q7).
- **C8:** resolved: Constraints records the reversal of 0.5.3's goal. What `zaf` shows outside a project is routed (Q8).
- **C9:** "still loading" is added to O1's check, from DL2's own words. What the 2 seconds cover is routed (Q8).
- **C10:** O2 now reads "From an epic, the Engineer archives"; the key or click is a how: Questions for the design. What stopping leaves behind is routed (Q6).
- **C11:** routed (Q9).
- **C12:** routed (Q10), and taken out of Questions for the design: whether there is one more release is the Engineer's.
- **C13:** the Out of scope row is corrected, and names `zaf/BUGS.md`. The scheduler is routed (Q11).
- **C14:** routed (Q12).
- **C15:** resolved: the door is named, and the hub page's side is in Questions for the design.

## Signed

2026-12-14 · the Engineer answered every question (Q2: "I'd make it only 2 if possible"; "all the others as recommended"); zaf takes the signature when the Engineer ends this session.
