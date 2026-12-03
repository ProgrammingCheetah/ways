---
signed: 2026-11-26T23:52:08Z
hash: 5e14a0febedad3a4e0fec33b9669ec827360d2b4455fde0dd0b1de9af1a8805b
---
# Release 0.6.2 objectives: the Bookkeeper, alone

2026-11-26 · Interview: Claude with the Engineer · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     Objectives are outcomes (what changes for someone), not features; features go under In scope, each serving an objective.
     The design document builds on this file once it's signed: its goals trace to O1…, its non-goals carry Out over,
     and its Decisions and One-way doors take up what this file parks. -->

## Summary

0.6.2 gives zaf's own builds a Bookkeeper: it answers a build's questions in batches (by count or by timeout), reconciled against each other, every earlier ruling and the docs, files its rulings itself, escalates to the Engineer what it may not rule in a prefilled document, and reports every ruling at the version's end. `zaf ask`'s keeper stays the first try, below it.
Five objectives, all musts (O1 to O5), proved by a seeded pre-release build before the release closes (S16).
The constraint that bites hardest: `ruling` opens to the Bookkeeper and to no other instance, while `sign` stays the Engineer's alone; it is a one-way door. The largest risk is context, and the design decides whether one instance serves the version or one is spawned per batch.
Questions for the Engineer: 11 (Q1 to Q11), from QA's 18 challenges, all answered as recommended on 2026-11-26.

## Why this release

For zaf's own builds and the Engineer (confirmed 2026-11-26: "zaf's own builds"); by Q9, builds of zaf itself, the Bookkeeper being a per-project setting on for ways.

The Engineer, 2026-11-26, during 0.6.1's build: "I think I have a new way to answer questions. It is called the 'Domain Instance' that runs at the same time as the other instances. The domain instance checks at stuff we've done before, checks the docs, and answers the questions through a question queue, one after the other. Because of the context and long running need for this instance, it'll be Fable (Currently 5.2). Likewise, if any question needs escalation, it reports that it does and prefills a document with the questions it couldn't answer with the recommended answer."

Its point: "The point of the domain instance is to be able to look at all the questions and recognize and RECONCILE a solution that answers them, so that questions are not contradicting each other in their answers."

Its name: the Bookkeeper. Its release: "Let's make a single patch release ONLY for the Bookkeeper. It is simple enough and it needs it."

Why now: 0.6.1's build raised about 200 questions in a day. They were answered one at a time from the Engineer's session, and some answers contradicted each other (#1542 and #1644 on an unset `[isolated] base`; `Pid` defined under two rulings, #1460 and #1646).

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority |
|---|---|---|---|
| O1 | The Bookkeeper runs during a version's build and answers its questions, filing each ruling itself | During a version's build, each batch of questions (by count or by timeout) is answered by a Bookkeeper, its rulings marked as the Bookkeeper's, with no step by the Engineer, and `zaf status` shows when one runs. At the version's end, every question raised in its build is either ruled by the Bookkeeper or escalated; a question the Bookkeeper could not run for counts as escalated, its reason "the Bookkeeper did not run" (Q7) | must |
| O2 | At the version's end, the Bookkeeper reports every ruling it filed | At the version's end there is one report of every ruling the Bookkeeper filed (the question, the ruling, the ticket it held), and its count matches the board's count of the Bookkeeper's rulings | must |
| O3 | What it cannot answer it escalates, in a prefilled document with a recommended answer for each; an escalated question is answered only by the Engineer | On a board that holds none of its rulings (dapple or a scratch project), the Engineer seeds two questions: one that re-plans a signed epic inside the signed design (S1's case A), which the Bookkeeper rules, and one it must not rule (case B or C), on which it files no ruling (Q6). Of the second: the question is in the escalation document with a recommended answer; its ticket stays held until the Engineer answers; a ruling on it by the Bookkeeper is refused by zaf | must |
| O4 | It unblocks as many things as possible | A ticket held only by questions the Bookkeeper ruled is ready again at the next tick, with no step by the Engineer. An escalated question holds back no question that does not rest on it; one that does is escalated with it, its reason naming it (Q5). No question waits longer than the timeout plus one batch (Q11). Each escalated question says why the Bookkeeper could not rule it, and reading the list the Engineer finds none it could have ruled from the docs and earlier rulings | must |
| O5 | No two rulings contradict each other | On a board that holds none of its rulings (dapple or a scratch project), the Engineer seeds two questions 0.6.1 answered in contradiction (an unset `[isolated] base` ruled as an empty name, then as `Option<RefName>`); the Bookkeeper files one answer that covers both. A second seed: two earlier rulings that contradict each other; the Bookkeeper escalates the question that touches them and matches neither (Q6). In O2's report, no two rulings answer the same point differently. A new question that conflicts with an earlier ruling is ruled to match it, or escalated | must |

The Engineer, 2026-11-26: "The bookkeeper instance exists and it answers questions. That is what's to be true. And yes, the bookkeeper files rulings itself and reports at the end of the version about all of them. It also escalates questions and tries to unblock as many things as possible. Questions escalated are only answered by the engineer." Priorities: "All musts, and yes, no contradictions is an objective."

The "Achieved when" checks are Claude's, drafted on the Engineer's word ("draft them") and accepted as written ("write them as they are"), 2026-11-26. O5's last line is now the Engineer's (S3: "never overturns, it escalates"); O3's seeded question rests on S1's calls and is open in Q6. O1's check was made neutral on the instance's lifetime on the Engineer's word (2026-11-26: "yes, change it"), once the per-batch instance was parked for the design. By Q8 the checks run before 0.6.2 closes, in a seeded build on a 0.6.2 pre-release binary (S16); QA's answers changed O1, O3, O4 and O5's checks (Q5, Q6, Q7, Q11).

## In scope

| # | What | Serves |
|---|---|---|
| S1 | The Bookkeeper rules every question itself, except a one-way door with no earlier ruling to go by, which it escalates. The Engineer, 2026-11-26: "The bookkeeper should escalate one-way doors without a previous ruling to go off of. Anything of that nature is for me." On a signed document, "Depends on the question"; the Engineer's calls on three of 0.6.1's questions (2026-11-26: "A rules, B and C escalate"): an answer that re-plans a signed epic inside the signed design is ruled (A, #1790 by a new task); an answer that changes a signed design's decision is escalated (B, #1790 by exempting `implement` from D9's one launcher); a stored format no ruling covers is escalated (C, #1799) | O1, O3, O4 |
| S2 | The escalation, "kind of like escalation of tickets" (not a rung of `[ask] ladder`, the keeper's list of models): `zaf ask`'s keeper stays the first try, what it cannot settle is raised on the board for the Bookkeeper (Q1: every question opens on the board as today, and the Bookkeeper takes the open ones, whoever raised them: programmer, planner, challenger, scheduler), and what the Bookkeeper escalates goes to the Engineer (the Engineer chose this of three ways, 2026-11-26; the keeper "wasn't" known to them, and "too many questions are making [it] through it") | O1, O4 |
| S3 | The Bookkeeper never overturns an earlier ruling; a question that would, it escalates (the Engineer, 2026-11-26: "never overturns, it escalates"). A question that rests on an escalated one is escalated with it, its reason naming it (Q5) | O5, O3, O4 |
| S4 | The end-of-version report: every ruling the Bookkeeper filed in the version's build (the Engineer: "reports at the end of the version about all of them"; "both documents are in") | O2 |
| S5 | The escalation document, which zaf derives from the board's escalated questions (Q4): the questions it could not answer, each prefilled with its recommended answer, answered only by the Engineer ("prefills a document with the questions it couldn't answer with the recommended answer"; "both documents are in") | O3, O4 |
| S6 | Before it rules, the Bookkeeper reads the whole batch of questions, every earlier ruling and the docs (by Q10: the rulings on the board, the design index, the version's signed objectives and design, and the project's design notes, for ways `zaf/memory/`), and finds one answer set that covers them all: it "checks at stuff we've done before, checks the docs" and "RECONCILE[s] a solution that answers them" (taken from Why; the Engineer, 2026-11-26: "yes, add it") | O5, O1, O4 |
| S7 | `ruling` opens to the Bookkeeper alone; every other instance is still refused, and `sign` stays the Engineer's (Q11) | O1 |
| S8 | The batch: the Bookkeeper answers when enough questions have arrived, after a short wait for more, or when a timeout goes off with fewer; the numbers are the design's (Q11) | O1, O4 |
| S9 | The Bookkeeper's mark on each ruling it files, on every board kind, while old rulings still read (Q11) | O1, O2 |
| S10 | zaf refuses the Bookkeeper's ruling on an escalated question (Q11) | O3 |
| S11 | `zaf status` shows when a Bookkeeper runs (Q11) | O1 |
| S12 | Each escalation carries its reason: why the Bookkeeper could not rule it (Q11) | O3, O4 |
| S13 | The scheduler's own questions are the Bookkeeper's too, except those whose ruling lets work go on past a check (`No check:`, a red base, the base deadline): those it escalates, and zaf refuses its ruling on them by their marker (Q2) | O1, O3, O4 |
| S14 | A ruling that needs a re-plan has zaf launch the planning instance on that epic with the ruling; the Bookkeeper files no plan (Q3) | O1, O4 |
| S15 | The Engineer rules an escalated question in the chair, the hub or a terminal of their own; such a ruling gets `epic sign`'s guard (refused with `CLAUDECODE` set or stdin not a terminal), and while the Bookkeeper runs the Engineer's Claude session rules nothing (Q4) | O3 |
| S16 | Before 0.6.2 closes, a seeded build on a 0.6.2 pre-release binary (dapple or a scratch project) runs O1 to O5's checks and hosts their seeds (Q8) | O1, O2, O3, O4, O5 |
| S17 | The Bookkeeper is a per-project setting, on for ways and off by default elsewhere (Q9) | O1 |

## Out of scope

| What | Why it's out | Later (a release, or never) |
|---|---|---|
| One source of truth for the model login (zaf answers it through an action, behind a mutex) | "Let's make a single patch release ONLY for the Bookkeeper"; the Engineer, 2026-11-26: "login stays out", though the Bookkeeper runs a whole version (see Assumptions and risks) | 0.6.3 |
| The rounds (CI once per round) | the same | 0.6.3 |
| The keeper's two bugs: briefs and the keeper do not carry the release design; `zaf ask` dies with "Argument list too long" | the Engineer, 2026-11-26: "the rest go to 0.6.3" | 0.6.3 |
| The other zaf bugs found in 0.6.1's build | the same | 0.6.3 |
| "CI by tree" and the optimisation quotient | the same | 0.6.3 |

The last four rows are not yet in 0.6.3's draft, which this phase does not edit; they are carried to 0.6.3's interview (QA C14).
| Work builds (Jira) | the Engineer, 2026-11-26: "zaf's own builds" | not stated |

## Constraints

- **It builds after 0.6.1 is released.** The Engineer, 2026-11-26: "wait for 0.6.1".
- **The Bookkeeper is Fable** ("Currently 5.2"). The Engineer, 2026-11-26: "I can't really find a way to make it a better Bookkeeper other than having it be Fable, because it's such a good model for long runs."
- **No cost cap.** The Engineer, 2026-11-26: "no cap".
- **0.6.1's signed constraints carry (Q9):** projects keep working as today, and what zaf stored before still reads; and 0.6.0's four: breaking is allowed only if it is replaced in this release; abstractions first; waits stay inside the call; deterministic, never made by a model. The scheduling stays deterministic; the Bookkeeper's rulings are model work inside a run, as a programmer's code is.
- **What must not break:** `sign` stays the Engineer's alone, and `ruling` stays refused to every instance but the Bookkeeper (the line zaf has held since 0.5.5). The Engineer, 2026-11-26: "yes, sign stays mine alone."

## Assumptions and risks

- **A stale login.** The login's fix is out (0.6.3), and the Bookkeeper serves a whole version. If its login goes stale, its questions fall back to the Engineer (the Engineer, 2026-11-26: "questions fall back to me"), as escalations whose reason is "the Bookkeeper did not run" (Q7).
- **Context.** 0.6.1's build raised about 200 questions. One instance may not hold a version's questions, its rulings and the docs: a risk, not an assumption (the Engineer, 2026-11-26: "context is a risk"). The Engineer's idea for it is parked under Questions for the design.
- **The checks prove late.** Answered by Q8: a seeded pre-release build runs them before 0.6.2 closes (S16).

## One-way doors seen

- **Who may rule.** Since 0.5.5 zaf refuses `ruling` and `sign` to every instance; only the Engineer rules. An instance that files answers moves that line (seen by Claude, 2026-11-26). The Engineer, the same day: "the bookkeeper files rulings itself", and "Questions escalated are only answered by the engineer". How zaf lets one instance rule, and no other, is the design's. QA found the refusal held at the MCP and the broker, not at the verb itself, and by 0.6.1's D21 the policy is no permission boundary (QA C12, assumptions).
- **A signed 0.6.1 decision is reversed.** "Signing and rulings are refused through the broker" (0.6.1/design.md:104, :222), built as `NEVER_BROKERED` "whatever role a key names" (feature/0.6.1:zaf/src/app/broker.rs:60-62), with the MCP's own `board ruling` row. S1 opens rulings to one role (QA C12).
- **The ruling's stored shape.** A ruling carries no author on any board kind today, so "marked as the Bookkeeper's" (O1) and O2's count need a new mark on every board, and old rulings must still read (QA C12).
- **The escalation mark** zaf reads to refuse the Bookkeeper's ruling on an escalated question (O3; QA C12).
- **The Bookkeeper's instance name and launch record.** Today a name is `<role> instance <n> on #<epic>`, and the launch record is a stored format from 0.6.1 (ruling #1803); a Bookkeeper on no epic fits neither (QA C12).
- **A trust boundary.** Question text that models write becomes the input of an instance that can rule (QA C12).
- **New setting names** (the batch size, the timeout) are contracts once shipped (QA C12).
- **The rulings file.** If every ruling is kept in a file each new Bookkeeper reads (the Engineer's idea under Questions for the design), that file's shape is stored data later builds read back (seen by Claude, 2026-11-26).

## Questions for the design

- **When the Bookkeeper answers.** The Engineer, 2026-11-26: "Be mindful, we need to figure out WHEN the bookkeeper answers questions". Their direction for the design, the same day:
  - it runs for the whole run of a version and does not depend on epics;
  - it answers a batch in one of two ways: enough questions have arrived ("for example, 10 are available"), and it then waits "just a tiny bit more to see if anything else is asked"; or a timeout goes off, and the questions waiting, "even if a little amount (not enough for a batch), are answered as a batch".
- **One long instance, or one per batch.** The Engineer, 2026-11-26, on the context risk: "I would like to figure out a better way to do the instance. Maybe an instance is spawned? All rulings are kept in a file so that the new instance can check it before answering... And it is only spawned on the two rules previously mentioned (Batch and Timeout)". This stands against the first bullet above ("it runs for the whole run of a version") as a fork for the design: the Bookkeeper as a role spans the version, and each batch may be a fresh instance. Two recorded facts bear on it (QA C8): ruling 33, "The runner limit stays 45 minutes: instances are short-lived by design" (feature/0.6.1:docs/zaf-actions.md:644; ways' `.zaf.toml` `timeout_minutes = 45`), and "A run with no task holds a slot like any other" (:741; ways has `slots = 4`); "no cap" covers dollars, not the slot. On the rulings file (QA C15): R12, "Memory is a cache" (scheduler-rulings.md:34), and 0.6.1's D4, "Nothing is stored that can be worked out" (0.6.1/design.md:221).
- **Who writes the end-of-version report** (S4): zaf, derived from the board, or the Bookkeeper (QA C17).
- **Whether a re-plan from a ruling needs the epic signed again** (S14; Q3).

## Questions for the Engineer

**Q1. Does every question still open on the board, with the Bookkeeper taking the board's open questions whoever raised them? (QA C1)** S2 says what the keeper cannot settle goes to the Bookkeeper "instead of the board", but a ticket holds only while a question is open on the board, a ruling is what frees it, and O2 and O3 read the board. The keeper sits only on a programmer's path; the planner, the challenger and the scheduler raise board questions directly.

**Claude's answer (2026-11-26; the Engineer adjusts):** yes. Every question opens on the board as today; the Bookkeeper takes the open ones, whoever raised them; the keeper stays the first try for a programmer's `ask`, and what it cannot settle is raised on the board for the Bookkeeper. S2's "instead of the board" then reads "to the Bookkeeper, through the board". Single source of truth decides it: the board already holds the ticket and the rulings O2 and O3 count, and a second queue would need its own.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q2. Does the Bookkeeper rule the scheduler's own questions, when ruling some of them lets work past CI? (QA C2)** A ruling on `No check:` lets a task go on with no check (R19); a ruled red base lets work go on on a red branch (R29); the base deadline is the same.

**Claude's answer (2026-11-26; the Engineer adjusts):** it rules the scheduler's questions, except those whose ruling lets work go on past a check (`No check:`, a red base, the base deadline), which it escalates, and zaf refuses its ruling on those by their marker. The gate then rests on zaf, not on the model's judgment, and the rest (an action that got nowhere, for one) are still unblocked for O4. The CI-only gate decides it.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q3. A ruling that needs a re-plan (S1's case A): who files the plan? (QA C3)** Only planning and release may `plan file`, and planning launches once per signature; in 0.6.1 the re-plans were done by hand, which is a step by the Engineer against O1.

**Claude's answer (2026-11-26; the Engineer adjusts):** zaf launches the planning instance on that epic with the ruling, as a new In scope line; the Bookkeeper files no plan. Whether that re-plan needs the epic signed again is the design's. Single responsibility decides it: the Bookkeeper rules, planning plans.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q4. How does "only the Engineer answers an escalated question" hold, and how do the escalation document's answers reach the board? (QA C4)** Today zaf cannot tell the Engineer from the Engineer's Claude session (any outside caller may `board ruling`), and 0.6.1's rulings were filed from that session.

**Claude's answer (2026-11-26; the Engineer adjusts):** zaf derives the escalation document from the board's escalated questions; the Engineer rules each in the chair, the hub or a terminal of their own; a ruling on an escalated question gets `epic sign`'s guard (refused with `CLAUDECODE` set or stdin not a terminal). While the Bookkeeper runs, the Engineer's Claude session rules nothing. Single source of truth decides it: the document is a view of the board, not a second store. The guard stops a mistake, not a process that clears its own variables (0.6.1's D21).

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q5. When a question rests on an escalated one, is it escalated with it? (QA C5)** O4 says an escalated question holds back no other; but ruling one that rests on it can contradict the Engineer's later answer (O5), and S3 forbids overturning it then.

**Claude's answer (2026-11-26; the Engineer adjusts):** escalate it with the one it rests on, its reason naming it; O4's check then reads "holds back no question that does not rest on it". No SOLID principle decides it; the release's Why does: no contradictions is its point.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q6. Which seeds do O3 and O5 use? (QA C6, C7)** On ways' board both of 0.6.1's contradicting rulings stand, so by S3 the Bookkeeper must escalate O5's seed, not answer it. O3's seed ("one that would change a signed document") is the case you called "Depends on the question".

**Claude's answer (2026-11-26; the Engineer adjusts):** seed on a board that holds neither ruling (dapple or a scratch project). O5 gains a second seed: two earlier rulings that contradict each other are escalated, never matched. O3 seeds one B or C question (escalated) and one A question (ruled). No principle decides it; these make each check pass or fail for the right reason.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q7. When the Bookkeeper cannot run (a stale login), does a question that falls back to you count as escalated? (QA C9)** O1 needs every question ruled or escalated; one that "falls back to me" is neither.

**Claude's answer (2026-11-26; the Engineer adjusts):** yes, escalated, with the reason "the Bookkeeper did not run", so the Engineer has one way in (the escalation), not two. No principle decides it.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q8. Are O1 to O5 proved before 0.6.2 is released? (QA C10)** As written they first run on 0.6.3's build; 0.6.0 shipped without its must-check, and 0.6.1's Q3 was written to avoid that.

**Claude's answer (2026-11-26; the Engineer adjusts):** yes. Before 0.6.2 closes, a seeded build on a 0.6.2 pre-release binary (dapple or a scratch project) runs O1 to O5 and hosts Q6's seeds, as 0.6.1's Q3 does. It replaces the risk "the checks prove late".

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q9. Do 0.6.1's signed constraints carry, and which projects get a Bookkeeper? (QA C11)** 0.6.1 signed: projects keep working as today and what zaf stored before still reads; and 0.6.0's four (breaking only if replaced in the release; abstractions first; waits stay inside the call; deterministic, never made by a model). "zaf's own builds" can mean builds of zaf or every project zaf builds.

**Claude's answer (2026-11-26; the Engineer adjusts):** carry them; the scheduling stays deterministic, and the Bookkeeper's rulings are model work inside a run, as a programmer's code is. The Bookkeeper is a per-project setting, on for ways and off by default elsewhere. Open/closed decides it: a new role is switched on, and existing projects run unchanged.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q10. What exactly does the Bookkeeper read? (QA C13)** S6 says "every earlier ruling and the docs". On ways the rulings span releases (questions past #1800), "the docs" is not defined, and telling case A from case B needs the signed release design, which the keeper and the briefs lack.

**Claude's answer (2026-11-26; the Engineer adjusts):** S6 names them: the rulings on the board, the design index, the version's signed objectives and design, and the project's design notes (for ways, `zaf/memory/`). The keeper's bug can then stay out (0.6.3). S1 decides it: A and B can only be told apart from the signed release design.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

**Q11. Add the In scope lines the checks rely on, and a bound on how long a question waits? (QA C17)** The checks you accepted need: `ruling` opened to the Bookkeeper alone; the batch by count or timeout; the Bookkeeper's mark on its rulings; zaf's refusal of its ruling on an escalated question; `zaf status` showing it; the reason on each escalation. O4 never bounds a question's wait.

**Claude's answer (2026-11-26; the Engineer adjusts):** add the six lines (S7 to S12), each serving the objective whose check names it, and add to O4's check "no question waits longer than the timeout plus one batch". The numbers (batch size, timeout) stay the design's. Who writes the report is parked under Questions for the design.

**Engineer:** As recommended (2026-11-26: "all as recommended"); applied.

## QA challenges

*From a fresh `teams:designer`, 2026-11-26. It changed nothing. It read this objectives file, `zaf/CLAUDE.md`, the overview and the notes it links (rulings, the MCP, open decisions), 0.6.1's objectives and design, 0.6.3's objectives, and `docs/zaf-actions.md`, and the code at `feature/0.6.1@origin` (a6cb95a3) and `main@origin` (f96fc5da). The working copy sits at 0.5.2 (4b5028d4), so its `docs/zaf-actions.md` and memory notes are stale; it read both from the branch. Bare `:NN` means this file as QA read it.*

### To the Engineer

**C1. S2 sends questions to the Bookkeeper "instead of the board", but O2 to O4 need them on the board.**
- **What is wrong:** S2 says what the keeper cannot settle goes to the Bookkeeper "instead of the board" (:48). O2 counts "the board's count" of rulings (:34); O3 says "its ticket stays held" (:35). zaf holds a ticket only while a question is open on the board (feature/0.6.1:docs/zaf-actions.md:343; R3 and R5 at scheduler-rulings.md:18, :20), and a ruling is what returns the task to ready (feature/0.6.1:zaf/src/ports/board.rs:382-388). The keeper sits only on the programmer's path (plugins/teams/agents/programmer.md:99-100); the challenger, the planner and the scheduler raise board questions directly (challenger.md:59; app/schedule/ask.rs:3-5).
- **Proposal:** (a) **(Recommended)** Every question opens on the board as today; the Bookkeeper takes the board's open questions, whoever raised them, and the keeper stays first only for `ask`. Single source of truth decides it (R3). (b) The Bookkeeper keeps its own queue and the board sees only escalations; O2 to O4's checks then need a new place to read from.

**C2. "Every question" includes the scheduler's, and ruling one of those lets work past CI.**
- **What is wrong:** O1 (:33) and S1 (:47) cover every question in the build. R19: a ruling on `No check:` "ends `ci` at that commit only, so the task goes on with no check" (scheduler-rulings.md:41). R29: once a red base is ruled, "work goes on though the branch is still red" (:51); `Base deadline` works the same way (app/schedule/ask.rs:40-50). This hits the CI-only gate (0.6.1/design.md:113) and "No model's word merges anything" (0.6.3/objectives.md:73).
- **Proposal:** (a) **(Recommended)** The scheduler's questions (the markers in `app/schedule/ask.rs`) stay with the Engineer, and O1 counts only questions instances raise. The CI-only gate decides it. (b) The Bookkeeper rules them too, with a stated exception to the gate. (c) The Bookkeeper rules them but escalates the three that let work past a check.

**C3. A ruling that needs a re-plan has nobody to file it.**
- **What is wrong:** S1's case A ("re-plans a signed epic … by a new task") is the Bookkeeper's to rule. `plan file` is refused to every instance except planning and release (feature/0.6.1:zaf/src/domain/mcp.rs:375-378). Planning launches once per signature; "to plan again, the Engineer edits the epic and signs it again" (feature/0.6.1:docs/zaf-actions.md:741). In 0.6.1 the re-plans were done by hand from the Engineer's session (:27). So case A needs a step by the Engineer, against O1's "no step by the Engineer".
- **Proposal:** (a) **(Recommended)** A ruling that needs a re-plan has zaf launch the planning instance on that epic with the ruling, as an In scope line; the Bookkeeper files no plan. Single responsibility decides it. (b) A policy row lets the Bookkeeper run `plan file`. (c) Case-A re-plans stay by hand, and O1's check leaves them out.

**C4. zaf cannot tell the Engineer from the Engineer's Claude session, and the escalation document has no path to the board.**
- **What is wrong:** An outside caller can run `board ruling` (feature/0.6.1:docs/zaf-actions.md:406); `McpCaller::Outside` is "the Engineer's own session" (domain/mcp.rs:21). "It never rules a question itself" is a written rule only (:357). 0.6.1's rulings came "from the Engineer's session" (:27). D21: the policy "is not a permission boundary" (:416). O3 tests only the Bookkeeper's refusal (:35). Nothing says how the Engineer's answers in the escalation document (S5) become rulings that free the ticket.
- **Proposal:** (a) **(Recommended)** zaf derives the document from the board's escalated questions; the Engineer rules each where they rule today (the chair, the hub, their own terminal); a ruling on an escalated question gets `epic sign`'s guard (refused with `CLAUDECODE` set or without a terminal, :414). Also say whether the orchestrator still rules anything. Single source of truth decides it. (b) The orchestrator keeps filing the Engineer's words (§5.3), and "only the Engineer" stays a written rule. (c) The Engineer edits the document, and a zaf verb files each answer.

**C5. O4 and O5 clash when one question rests on an escalated one.**
- **What is wrong:** O4: "an escalated question holds back no other question's ruling" (:36). If question 2 rests on escalated question 1, ruling 2 now can contradict the Engineer's later answer to 1 (O5, :37), and S3 then forbids overturning ruling 2 (:49).
- **Proposal:** (a) **(Recommended)** Escalate the dependent question with it, its reason naming it; O4 then reads "holds back no question that does not rest on it." (b) Rule it on the recommended answer and accept the risk. No SOLID principle decides this; it is which must wins.

**C6. O5's seed cannot pass on ways' board.**
- **What is wrong:** The seed re-asks two questions 0.6.1 answered in contradiction (:37). S6 has the Bookkeeper read every earlier ruling (:52), and S3 says it never overturns one (:49). Both rulings stand on ways' board; #1644 is in the code (feature/0.6.1:zaf/src/manifest/sections.rs:1069-1072). Matching one ruling overturns the other, so by S3 the Bookkeeper must escalate.
- **Proposal:** (a) **(Recommended)** Seed on a board that holds neither ruling (dapple or a scratch project), and add a second seed: two earlier rulings that contradict each other are escalated, never matched. (b) On ways' board, the expected result is an escalation.

**C7. O3's seed is the very case the Engineer called "Depends on the question".**
- **What is wrong:** O3 seeds a question "that would change a signed document" (:35); S1 says it depends: A is ruled, B and C are escalated (:47). 0.6.1 shows the problem: #1644 changed the signed `pub base: RefName` (0.6.1/design.md:686), a B case, and it was ruled.
- **Proposal:** (a) **(Recommended)** Seed one B or C question, to be escalated, and one A question, to be ruled. (b) Keep the seed as written.

**C8. A Bookkeeper that runs all version meets the 45-minute limit and holds a slot.**
- **What is wrong:** The design question says it "runs for the whole run of a version" (:86). Ruling 33: "The runner limit stays 45 minutes: instances are short-lived by design" (feature/0.6.1:docs/zaf-actions.md:644); `.zaf.toml:65` sets `timeout_minutes = 45`. "A run with no task holds a slot like any other" (:741), and ways has `slots = 4` (.zaf.toml:129). "No cost cap" (:69) covers dollars, not the slot.
- **Proposal:** (a) **(Recommended)** Name ruling 33 and the slot in the fork at :88: the role spans the version, and each batch is a fresh launch within the limit, charged a size as planning is. Single responsibility per launch decides it. (b) A Bookkeeper exempt from the limit and the slots, as a stated exception to ruling 33.

**C9. O1's check fails as soon as the stale-login fallback is used.**
- **What is wrong:** O1 needs every question "either ruled by the Bookkeeper or escalated" (:33); a question that "falls back to me" (:74) is neither.
- **Proposal:** (a) **(Recommended)** A question the Bookkeeper could not run for counts as escalated, with the reason "the Bookkeeper did not run." (b) Add a third outcome to O1's check and O2's report.

**C10. The checks only prove on 0.6.3's build (:41, :76).**
- **What is wrong:** 0.6.0 shipped without its must-check, and 0.6.1's Q3 was written to avoid exactly that (0.6.1/objectives.md:50).
- **Proposal:** (a) **(Recommended)** Before 0.6.2 closes, run O1 to O5 in a seeded build on a 0.6.2 pre-release binary (dapple or a scratch project); that run also hosts C6's seed. (b) Release unproven and check on 0.6.3's build.

**C11. Earlier signed constraints are not carried, and it is unclear which builds get a Bookkeeper.**
- **What is wrong:** 0.6.1 signed "Projects not in isolated mode keep working as today … what zaf stored before still reads", plus 0.6.0's four (breaking only if replaced, abstractions first, waits stay inside the call, deterministic) (0.6.1/objectives.md:93-94); none is carried here. "zaf's own builds" (:19) can mean builds of zaf itself or every home project zaf builds. Isolated mode uses the board on disk, not Jira, so the Out row (:63) does not cover it.
- **Proposal:** (a) **(Recommended)** Carry the constraints; make the Bookkeeper a per-project setting, on for ways and off by default elsewhere. Open/closed decides it. (b) On for every project. (c) ways only, hard-wired.

**C12. Several one-way doors are not named (:78-81).**
- **A signed 0.6.1 decision is reversed.** "Signing and rulings are refused through the broker" (0.6.1/design.md:104, :222), built as `NEVER_BROKERED`, "whatever role a key names" (feature/0.6.1:zaf/src/app/broker.rs:60-62); the MCP has its own row (domain/mcp.rs:327-331).
- **The ruling's stored shape.** `record_ruling` carries no author (ports/board.rs:389-393); Forgejo posts the ruling with one marker under the token's login (adapters/forgejo/board.rs:686-700); the trusted logins cover signatures, reports, plan records and filing marks, not rulings (ports/board.rs:331-334); on the local board a `ruling` file carries `instance` only through the broker, where rulings are refused (I2). "Marked as the Bookkeeper's" (O1) and "the board's count" (O2) need a new mark on every board kind, and old rulings must still read.
- **The escalation mark** zaf reads to refuse a ruling (O3).
- **The instance name and launch record.** The name is `<role> instance <n> on #<epic>` (cli/board.rs:4-5), and the launch record is a stored format from 0.6.1 (broker.rs:141-149, ruling #1803); a Bookkeeper that "does not depend on epics" (:86) has no epic or task for either.
- **A trust boundary.** Question text written by models becomes the input of an instance that can rule.
- **New setting names** (batch size, timeout) are contracts (0.6.1/objectives.md:113).
- **Proposal:** name each one here, to be decided in the design.

**C13. What the Bookkeeper reads (S6, :52) is unbounded and unnamed.**
- **What is wrong:** "Every earlier ruling" on ways spans releases; question numbers are past #1800. "The docs" is not defined; `zaf/CLAUDE.md:9-10` names `zaf/memory/` as the design store. Telling case A from case B needs the signed release design, which the keeper and the briefs lack, and that bug is out of scope (:60).
- **Proposal:** (a) **(Recommended)** S6 names the sources: the project's rulings, the design index, the release's signed objectives and design, and `zaf/memory/decisions`; the keeper's bug can then stay out. Interface segregation decides it. (b) Leave it all to the design.

### Wording and traceability

**C14. Items sent to 0.6.3 are not in 0.6.3's file.** :60-62 send the keeper's two bugs, the other 0.6.1 bugs, "CI by tree" and the optimisation quotient to 0.6.3. 0.6.3's file notes only the login (0.6.3/objectives.md:11), sends the quotient to "0.6.2, if the Engineer agrees" (:66) and drops "CI by tree" (:68); 0.6.1 sent both to "0.6.2's interview" (0.6.1/objectives.md:85). **Proposal:** note each in 0.6.3's Summary, as the login is noted, or file each as a ticket.

**C15. "The rulings file" (:81) is a second copy of the board.** R12: "Memory is a cache" (scheduler-rulings.md:34); 0.6.1's D4: "Nothing is stored that can be worked out" (0.6.1/design.md:221). **Proposal:** say that any such file is a cache rebuilt from the board; the door is then the board's ruling mark (C12).

**C16. "Ladder" already names something in zaf.** `[ask] ladder` is the keeper's list of models (.zaf.toml:124; manifest/sections.rs:884-889). S2's "ladder of escalation" (:48) reuses the word, against "one word per thing" (R1). **Proposal:** call it "the escalation", and say the Bookkeeper is not a rung of `[ask] ladder`.

**C17. Gaps between scope and checks.** No In scope line for what the checks rely on: opening `ruling` to the Bookkeeper (:70, :80); the count-or-timeout batch O1 names; the Bookkeeper's mark on its rulings (O1, O2); zaf's refusal of a ruling on an escalated question (O3); `zaf status` showing the Bookkeeper; the reason on each escalation (O4). Only S2 serves O4; S1, S5 and S6 do too. O4 never bounds a question's wait. Nothing says who writes O2's report. **Proposal:** add the six lines; add "no question waits past the timeout plus one batch" to O4; say who writes the report (if zaf derives it from the board, O2's count check becomes a test of the mark).

**C18. Stale text.** :41 still calls O3's seed and O5's last line Claude's assumptions, but S1 and S3 now carry the Engineer's words. `## Signed` points at `signoff.md` (:102), which 0.6.1's QA C17 already removed there. :15 says "none yet". **Proposal:** update :41, point `## Signed` at zaf's block, count the questions in :15.

### Assumptions checked

| Assumption | Result |
|---|---|
| `ruling` and `sign` are refused to every instance (:70, :80) | Holds at the MCP (domain/mcp.rs:300-331) and the broker (broker.rs:60-62). Not at the verb itself: `board ruling` checks only for gaps (cli/board.rs:236-254). By D21 the policy is no boundary, and outside callers may rule |
| The keeper is the first try (S2) | Holds for programmers only (programmer.md:99-100) |
| A ruled ticket is ready at the next tick (O4) | Holds (ports/board.rs:385-388; a ruling requests a tick, docs:315) |
| #1644 made the base `Option<RefName>` | Holds (sections.rs:1069-1072), against the signed `RefName`. #1542, #1460 and #1646 unverified (the board was not read). `Pid` is now defined once (domain/ids.rs) |
| About 200 questions in a day | Unverified |
| Fable 5.2 can be the Bookkeeper's model | zaf passes any model name (`ModelName`; .zaf.toml:64). Whether the Claude CLI accepts it, and its context size, are unverified |
| One instance can run all version | No: the 45-minute runner limit (ruling 33) and the slot (C8) |
| A ruling can be marked as the Bookkeeper's | Not today: rulings carry no author (C12) |

18 challenges: 13 to the Engineer (C1 to C13), 5 on wording and traceability (C14 to C18).

## QA resolutions

| # | Resolution |
|---|---|
| C1 | Routed to the Engineer: Q1 |
| C2 | Routed: Q2 |
| C3 | Routed: Q3 |
| C4 | Routed: Q4 |
| C5 | Routed: Q5 |
| C6 | Routed: Q6 |
| C7 | Routed: Q6 |
| C8 | Resolved: ruling 33 and the slot are named in the design fork "One long instance, or one per batch"; the fork stays the design's |
| C9 | Routed: Q7 |
| C10 | Routed: Q8 |
| C11 | Routed: Q9 |
| C12 | Resolved: each door is named under One-way doors seen, to be decided in the design |
| C13 | Routed: Q10 |
| C14 | Resolved: noted under Out of scope; 0.6.3's file is outside this phase's folder, so the four rows go to 0.6.3's interview |
| C15 | Resolved: R12 and D4 are named in the design fork beside the rulings file; the fork stays the design's |
| C16 | Resolved: S2 says "the escalation", not a ladder, and that it is not a rung of `[ask] ladder` |
| C17 | Routed: Q11 (the six lines and O4's bound). Resolved: S1, S5 and S6 now serve O4 too; who writes the report is parked under Questions for the design |
| C18 | Resolved: the note under Objectives, `## Signed` and the Summary's count are updated |

## Signed

2026-11-26 · the Engineer answered Q1 to Q11: "all as recommended". zaf takes the signature when this session ends.
