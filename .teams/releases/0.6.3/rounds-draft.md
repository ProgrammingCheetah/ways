<!-- The rounds draft, kept as it stood on 2026-12-05. The Engineer moved the rounds to the next version during 0.6.3's interview ("I want to push rounds to the next version"). Not signed, not 0.6.3's objectives: the next version's interview starts from it.
     2026-12-14: the section "The planning algorithm" was added from a design talk with the Engineer, with the tuner beside it in rounds-tuner/. Everything else is as it stood. -->

# Release 0.6.3 objectives: tasks build in rounds, and a round is what CI checks

2026-11-23 drafted by Claude from the Engineer's words during 0.6.0's build · 2026-11-25 interview: Claude walks the draft with the Engineer, section by section · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     The 2026-11-23 draft was Claude's, on the Engineer's word ("I think we need this fixed ASAP, so yes please"); on 2026-11-25 the Engineer chose to walk it section by section.
     Quoted text is the Engineer's. -->

## Summary

**Moved from 0.6.2 on 2026-11-26** (the Engineer gave 0.6.2 to the Bookkeeper alone: "Let's make a single patch release ONLY for the Bookkeeper"). Also owed to this release's interview from 2026-11-26: one source of truth for the model login, answered by zaf through an action behind a mutex.

**Moved from 0.6.1 on 2026-11-25** (the Engineer: "push the current 0.6.1 to 0.6.2"). The text below is still the 2026-11-23 draft and says 0.6.1 where it now means 0.6.2; its own interview has not been held.

0.6.1 changes what CI checks. Today every task opens a pull request and waits for its own CI run. In 0.6.1 the tasks that can run together build in parallel with no CI of their own, and one reconciliation step joins their diffs on a round's branch, runs CI once and, if it is red, fixes it there. Then the next round opens.
There are five objectives: four musts (O1 to O4) and one should (O5, starting the next tasks before the round's CI ends).
The constraint that bites hardest: a merge still rests on CI that zaf runs itself, never on a model's word. It moves from the task to the round.
Questions for the Engineer: 7 (Q1 to Q7); the Engineer answered all seven as recommended on 2026-11-23. By Q7 the cheaper test run (S8) is done by hand on 0.6.0's branch and leaves this release; by Q2 the optimisation quotient moves to 0.6.2.

## The planning algorithm

**Agreed with the Engineer on 2026-12-14, in a design talk. Not signed, not built.** The rest of this draft says how a round is built and checked. This section says how an epic is cut into the tasks that fill the rounds. It would replace 0.6.0's split, lift and settle passes.

### Who does what

| Part | By | Deterministic |
|---|---|---|
| The list of pieces: each piece's size (small 1, medium 2), the areas it writes, the names it provides and needs | the planning instance (a model), from the signed epic | no |
| The tree, the waits, the merges | plain code in zaf | yes: the same list and settings give the same plan |

The code refuses a list that is plainly broken (a loop, a name nobody provides, a piece over the size limit). It cannot see a wrong size or a missing area: those give a valid but worse plan.

### The four functions

| Function | Rule |
|---|---|
| **IsAtomic** | True when the task is marked atomic or fits the size limit. Size decides, not the number of behaviours: this replaces "one behaviour per ticket" |
| **Decompose** | Cuts a task in two, never an atomic one. A name without a signature may cross the cut in one direction only, so no loop can form. No limit on levels |
| **Dependency** | A name with a signature that crosses a cut becomes an interface. The provider and every user wait on it, not on each other. One interface task per epic holds them all |
| **Merge** | Joins two tasks that write the same area and have no order between them, when they fit the merge limit. The result is marked atomic **for good** |

### The recursion

The pieces are first sorted by id, so the order the planner lists them in cannot change the plan. The epic is the root. Every cut gives two halves, so the cuts form a full binary tree: N tasks come from N - 1 cuts. The inner nodes are not tasks, only the leaves are.

```
Plan(t):
    if IsAtomic(t): return t as a task
    if t has no legal cut: refuse the plan, naming t
    L, R = Decompose(t)
    for each name with a signature that crosses the cut, not lifted yet:
        Dependency(name)
    Plan(L)
    Plan(R)
    for each name without a signature, provided in L and needed in R:
        the task that needs it waits on the task that provides it
    while a task of L and a task of R write the same area, with no order between them:
        if they fit the merge limit: Merge them
        else: they take turns, the one in L first
```

A name that another epic needs is lifted too. The plans of two epics that wait on each other in a loop are refused.

**Which cut is best.** The cheapest, adding up: 4 for each name without a signature that crosses, 2 for each area written on both sides, 1 for each new interface name, and up to 1 for uneven halves. With 11 pieces or fewer every legal cut is tried. With more, a side is grown from each piece, cheapest step first.

### From the plan to the rounds

The plan is a graph of tasks with no loop. Its layers, by longest path, forecast the rounds. The build itself cuts a round by readiness (Q3), so a slow task holds nobody. One plan per epic; the four slots are shared by all open epics of the project.

### The settings

| Setting | Value | Why |
|---|---|---|
| Size limit (where cutting stops) | 2 | The largest size that has ever run |
| Merge limit | 3 | Go to 4 only after real size-3 runs look good |
| Cut costs (4, 2, 1, 1) | as above | Mostly noise: not worth tuning |
| Slots | 4 | 6 or 8 change the sum by 1% at most |

### What the simulation says

Simulated on 399 real tasks in 40 epics, with run, fix and CI times measured on past builds. Build hours:

| Plan | 0.6.2 | 0.6.3 | 0.6.4 | 0.6.5 | Sum | CI runs | Largest task's runs cut off at 30 min |
|---|---|---|---|---|---|---|---|
| 0.6.0's plan, CI per task | 5.7 | 14.7 | 5.0 | 12.2 | 37.6 | 836 | 15% |
| 0.6.0's plan, in rounds | 5.6 | 10.3 | 4.4 | 10.0 | 30.2 | 612 | 15% |
| This algorithm, merge up to 2 | 5.5 | 9.6 | 4.8 | 10.1 | 30.0 | 583 | 15% |
| **This algorithm, merge up to 3** | 5.2 | 9.3 | 4.2 | 9.0 | **27.7** | 556 | 22% |
| This algorithm, merge up to 4 | 4.5 | 8.8 | 4.2 | 8.0 | 25.4 | 523 | 28% |

- Rounds are the first win, whichever algorithm makes the plan. Merge going above the size limit is the second.
- At merge up to 2 this algorithm only ties 0.6.0's, and is slower on 0.6.4.
- With 200 random sets of cut costs the sum mostly stays between 29.4 and 31.6 hours at merge up to 2, and between 26.9 and 29.8 at merge up to 3.
- A CI run of 4 minutes in place of 7 takes the sum from 30.0 to 24.3 hours (at merge up to 2), far more than extra slots do.

**What it does not say.** Only sizes 1 and 2 have ever run, so anything above is a projection. An interface task's minutes are a guess. A bigger task is assumed no harder to fix once CI is red.

### Still to settle before it is built

- **Implied waits are not dropped.** 0.6.0's thin pass does this; here almost 1 wait in 4 is implied by another path.
- **Re-plans are not covered**: tickets already filed stay as they are, and a rerun keeps its ids (0.6.0's fixtures 19, 27 and 28).
- **Sizes are the model's guess.** Comparing each guess with how long the run really took would show when they drift.

### The tuner

Open `rounds-tuner/rounds-tuner.html` in a browser: it stands alone and needs no server. Every setting is a slider, and the tree, the rounds and the timeline redraw. It opens with the merge limit at 2, so set it to 3 to see the values chosen above.

In the same folder: `engine.js` is the algorithm and the simulation, `node test.js` runs the checks (235,726, none failed on 2026-12-14), `node find.js` prints the figures above, and `python3 assemble.py` rebuilds the page. To refresh the data, run `fetch.py`, then `build_data.py`, then `assemble.py`.

## Why this release

For zaf's own builds and the Engineer.

The problem, seen on 0.6.0's build (2026-11-23): 92 tasks mean 92 CI runs on one machine. The load average sat at 64 to 70 on 24 cores, tests that depend on timing failed under it, each failure cost a fix round and a re-run, and the re-runs added load. "This is starting to become very problematic."

The measure behind it (0.5.5's build): about 12 minutes of work per task, then about 38 waiting on CI and the merge. 0.6.0's objectives left that wait to this release ("That will go in 0.6.1").

The idea, the Engineer's: "having everything build their own parts and reconcile in a step. Kind of like what a GPU does. We divide the work into tasks and run them in parallel. Tasks that have dependencies in the previous tasks wait. After the first 'round' of tasks is done, a reconciliation step is performed with the diff of all the tasks (Maybe a branch to which all the tasks PR to?) and THEN it continues. Then, each task doesn't have to perform CI, but rather only a reconciliation step does. The reconciliation step runs the CI, checks how the tests are done and if they pass, another round opens and repeats the same process until it's all done."

Why it fits 0.6.0's graph: "that's how we discover interfaces and model them". The optimiser's layers are the rounds: the interface tasks (signatures) first, then every body that builds against them. And settle already leaves no two unordered tasks writing one area, so a round's diffs should join without conflict.

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority |
|---|---|---|---|
| O1 | CI runs once per round, not once per task | On an epic built by 0.6.1, the forge shows one CI run per reconciliation (plus one per fix of it) and none per task. The count of CI runs is lower than the count of tasks | must |
| O2 | A red round is fixed, whoever broke it | The Engineer breaks one task's test on purpose in a round of several tasks. The reconciliation's CI is red, zaf starts one fix on the round's branch with the red output and the round's diff, CI is green after it, and every task of the round is merged. Nobody is asked which task broke it. "All that matters is that it is fixed" | must |
| O3 | A slow or stuck task holds nobody | In a round of several tasks, one task is held on a question. The others are reconciled and merged without it, the tasks that needed only them start, and the held task joins a later round once ruled | must |
| O4 | A build is faster and the machine is not overloaded | Reported by 0.6.0's `report --times` on 0.6.1's first epics against 0.6.0's own: minutes per planned task are lower, and the machine's load during the build stays under its core count | must |
| O5 | The next tasks start before the round's CI ends | A task whose needs are all in a merged round's branch starts as soon as that branch is made, while its CI runs. If the round's fix changes what it built on, it takes the new base as today | should |

O1 to O3 are the Engineer's idea and words, sharpened by Claude. S10 to S12 are Claude's, from what caused the fix rounds of 0.6.0's build, added on the Engineer's word (2026-11-23: "add those"). O4's check and O5 are Claude's. O5 is cut first: it buys the most time and carries the most risk, so it is built last and only after O1 to O3 are measured.

## In scope

| # | What | Serves |
|---|---|---|
| S1 | A round: the tasks that are done when the round is cut. A round is cut by readiness, not by layer: when nothing of the current set still runs, or when the oldest finished task has waited a set time | O1, O3 |
| S2 | A task waits on tasks, never on a round: once the tasks it needs are reconciled it starts, even if a sibling of the same layer still runs. A task that raises a question leaves its round | O3 |
| S3 | The round's branch: every task of the round is joined onto it. One pull request per round into the integration branch, in place of one per task | O1 |
| S4 | The reconciliation step: zaf joins the diffs, runs the gate once, and merges on green. zaf runs the gate itself | O1 |
| S5 | The reconciliation's fix: on red, one fix instance works on the round's branch with the red output and the whole round's diff | O2 |
| S6 | The way out when the fix fails a set number of times: zaf finds the one task to take out of the round (by halving the round's merges), lands the rest, and raises a question on that task | O2, O3 |
| S7 | A task's own check stays, and stays cheap: it compiles and runs its own tests in its workspace before it is done (the `gate-light` action), so a programmer is not blind until the round ends | O2, O4 |
| S8 | **Moved out by Q7: done by hand on 0.6.0's branch.** The test run itself is made cheaper: `cargo-nextest` as the gate's runner (retries that name a flaky test, a cap on how many scheduler tests run at once, leaked child processes named), and `sccache` switched on for workspaces and CI | O4 |
| S9 | The chair and the hub show the round: which tasks are in it, the reconciliation's state, and the fix | O1, O2 |
| S10 | zaf runs the round's gate itself, on the round's branch, and keeps its output. A fix of the round is handed the failing lines; no fixer works without them ("the forge gives no job log" was in every blind fix of 0.6.0's build). The forge's CI then runs on the round's pull request only | O1, O2 |
| S11 | Triage before any model is started on a red gate, by fixed checks and no tokens: a test that passed on a retry is a flake (noted, a bug report filed, the round goes on); a failure the base has too is the base's (S12); a failure in a test a task of the round names is theirs, and only then a fix starts | O2, O4 |
| S12 | The base's health: after every merge into the integration branch zaf knows whether it builds and passes. While it does not, no fix starts on any task or round; zaf raises one question naming the merge that broke it | O2, O3 |
| S13 | Carried from 0.6.0's release review (the Engineer, 2026-11-24: "A is fine"): a re-plan may replace a dropped ticket that implemented a lifted name (D29). The signature stays in the filed interface ticket and the new provider becomes its implementer (`Implements: <name>`, a wait on the interface if it is open), allowed only when no open or done ticket still implements the name. The plan input carries implements, the reference's `check()` and `lift()` change with it, and a new fixture covers it. Also carried: a closed epic's tickets are read to tell whether it provided a name another epic waits for; the planning marker and `Board::report` check the comment's author; an unknown page id in a ticket's Design pages is made visible | 0.6.0's review |

## Out of scope

| What | Why | Where |
|---|---|---|
| The optimisation quotient | 0.6.0's objectives put it in 0.6.1 with the CI and the merge. This draft leaves it out so the rounds ship alone and soon (Q2) | 0.6.2, if the Engineer agrees |
| One test binary in place of 83 | The largest cut in link time, but it is restructuring of zaf's own tests, not of zaf | a task of its own, any release |
| "CI by tree" (an unchanged tree is never built twice) | A round's one CI run removes most of what it would save; what is left is the workspace's own gate, which S7 already makes cheap | dropped unless measured otherwise |
| Rounds across epics | 0.6.0 optimises one epic at a time; so do the rounds | later |

## Constraints

- **A merge rests on CI that zaf runs.** The standing rule (2026-11-05: a task merges on CI alone) becomes: a round merges on CI alone. No model's word merges anything.
- **Deterministic.** Which tasks are in a round, and when it is cut, follow from the graph and the clock by fixed rules. A model checks; it does not decide.
- **Nothing 0.6.0 does is lost.** The graph, the waits read from it, `plan verify` and the challenge stay as built.
- **Merges in groups (0.5.3) is replaced**, not kept beside the rounds.

## Assumptions and risks

- **A round's diffs may still conflict.** Areas are words, not files: two tasks in different areas can both touch one `mod` line or the lock file. The reconciliation needs a way to join such text, or the fix takes it.
- **A red round holds every task in it** until it is fixed. S6 is the way out; how many fixes before it is used is Q5.
- **A later fix is a colder fix.** The programmer that wrote the task has ended by the time the round is red. S7 is there to catch most faults before the round.
- **O5 builds on unchecked work.** It leans on bodies building against signatures fixed in an earlier round; where a plan has no interface for a wait, a task would build on code CI has not seen.
- **Seen on 0.6.0's build, for the design to answer.** Twice the integration branch stopped compiling after tasks that each passed alone merged one after another (#1196 with #1197; #1202, #1204 and #1227). Three tasks conflicted in one file two or three times each, a fix round and a CI run per lap. And zaf's merge group queued four green, reviewed tasks behind one still in CI, for laps of a full CI run each: no merge landed for over two hours. A round joins its set once and checks the join, which is the answer to all three.
- **What the rounds do not fix.** Of the causes of 0.6.0's fix rounds (56 implement runs, 42 fix runs), the rounds remove the load, the joins that break and the moving base. They do not give a fixer the failing output, nor stop a model being started to find a flake or a broken base: S10 to S12 are for those.
- **No round has ever run.** The times are from a simulation of 0.5.5's plan, not from a build.

## One-way doors seen

— none seen yet.

## Questions for the design

— none yet.

## Questions for the Engineer

<!-- Q1 to Q7 were asked with the 2026-11-23 draft and answered then. Questions QA routes to the Engineer continue at Q8. -->

**Q1. When is this built?**

- (a) **(Recommended)** As 0.6.1, right after 0.6.0 is released. 0.6.0's own build finishes on today's flow, with the watch tests' hotfix (#1306) and the test run made cheaper by hand.
- (b) As a patch on 0.5.5, built before the rest of 0.6.0, so 0.6.0's remaining tasks build in rounds.

**Claude's answer:** (a). The rounds read the graph that 0.6.0 is building (layers, waits from the graph), so (b) would build them twice, once on `Blocked by` lines.

**Engineer:** (a), as recommended (2026-11-23).

**Q2. Does the optimisation quotient stay in 0.6.1?**

- (a) **(Recommended)** No, it moves to 0.6.2, so 0.6.1 is the rounds alone.
- (b) Yes, as 0.6.0's objectives said.

**Claude's answer:** (a). The quotient changes nothing about the wait that hurts today.

**Engineer:** (a), as recommended (2026-11-23).

**Q3. How is a round cut?**

- (a) **(Recommended)** When nothing of the current set still runs, or when the oldest finished task has waited 15 minutes, whichever comes first.
- (b) Strictly by the graph's layer: a round is a layer, and waits for all of it.
- (c) By a count: every N finished tasks.

**Claude's answer:** (a). (b) lets one stuck task hold a whole layer, which O3 forbids.

**Engineer:** (a), as recommended (2026-11-23).

**Q4. One pull request per round, or one per task into the round's branch?**

- (a) **(Recommended)** One per round. A task's work is a commit on the round's branch, with the task's number in its message.
- (b) One per task into the round's branch (no CI on it), and one for the round.

**Claude's answer:** (a). It is the Engineer's "a branch to which all the tasks PR to" with the fewest moving parts; the task's commit keeps the history readable.

**Engineer:** (a), as recommended (2026-11-23).

**Q5. How many fixes before a task is taken out of a red round?**

- (a) **(Recommended)** Three, as a phase's "got nowhere three times" is today.
- (b) One.

**Claude's answer:** (a).

**Engineer:** (a), as recommended (2026-11-23).

**Q6. Is O5 (starting before the round's CI ends) in 0.6.1?**

- (a) **(Recommended)** Yes, as a should, built last and switched on by a setting, off by default until measured.
- (b) No, it waits for a later patch.

**Claude's answer:** (a).

**Engineer:** (a), as recommended (2026-11-23).

**Q7. Is the cheaper test run (S8) part of 0.6.1, or done now by hand?**

- (a) **(Recommended)** Now, by hand, as a second hotfix on 0.6.0's branch: it is configuration only and 0.6.0's build needs it today. S8 then leaves this release.
- (b) In 0.6.1.

**Claude's answer:** (a).

**Engineer:** (a), as recommended (2026-11-23).

## QA challenges

## QA resolutions

## Signed
