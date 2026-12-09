---
signed: 2026-12-06T04:53:37Z
hash: 58acca08a4a5f818b682d00c4706b322a343205574e2560ea7ace2737dd7bc41
---
# Release 0.6.3 objectives: QoL, bug fixes and improvements

2026-12-05 · Interview: Claude with the Engineer · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     Objectives are outcomes (what changes for someone), not features; features go under In scope, each serving an objective.
     The design document builds on this file once it's signed: its goals trace to O1…, its non-goals carry Out over,
     and its Decisions and One-way doors take up what this file parks.
     The rounds draft this file held until 2026-12-05 is kept beside it as rounds-draft.md, for the next version. -->

## Summary

0.6.3 is quality of life, bug fixes and improvements; the rounds move to 0.6.4. It makes a stalled build loud, fixes the known bugs (BUGS.md, 0.6.1's and 0.6.2's Known lists, the board), makes the chair pleasant, keeps one model login, builds tasks in Work, Pretty and Fast phases, makes container mode run, and does no work twice.
There are seven objectives, all musts (O1 to O7), and no shoulds.
The constraint that bites hardest: O5 reverses two standing rulings, so a task no longer merges on CI alone; a Pretty phase holds the merge. No deadline; large on purpose; the release waits for its pre-release runs.
Questions for the Engineer: 12 (Q1 to Q12), from QA's 15 challenges; all answered as recommended on 2026-12-05 and applied. None open.

## Why this release

For the Engineer, running zaf on their own projects: ways, and `learning`, where 0.6.2 stalled.

0.6.3 is quality of life, bug fixes and improvements: "This version is all about QoL and bug fixes, as well as improvements." The rounds move to the next version.

Why now: on 2026-12-05 a build of `learning` stalled and no screen of zaf said so (`zaf/BUGS.md`). 0.6.1 and 0.6.2 each shipped with a list of what is "Known, for 0.6.3".

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority |
|---|---|---|---|
| O1 | A build that stops is loud: zaf says so in `zaf status` and on the hub | On `learning` the Engineer breaks the build three ways BUGS.md saw: a runner command zaf refuses, a design the planner cannot read, the hub service with no token. Within one tick each shows in `zaf status` and on the hub as an error with its cause; `zaf doctor` fails on the first and the third. A fourth: a Bookkeeper run that files nothing shows as failed in `zaf status` and on the hub (Q9) | must |
| O2 | The known bugs are fixed: `zaf/BUGS.md`, and the "Known, for 0.6.3" lists of 0.6.1 and 0.6.2 | Every entry of `zaf/BUGS.md` and every "Known, for 0.6.3" item is fixed (its BUGS.md entry deleted) or moved out by the Engineer. Then `learning`'s 0.1.0 runs from `spawn start` to its release pull request with no hand fix (no hand edit, no API close, no moved run folder), and the Bookkeeper rules at least one batch. On the board, no open bug issue is already fixed, and no open epic has all its tasks done (Q9) | must |
| O3 | The captain's chair is pleasant to use: no pile of "repo ?1" tabs; slots and the Bookkeeper seen and changed there | In the chair on ways: one tab per registered project whose folder still exists, no "repo ?1" tabs, and the test suite leaves the machine registry as it was (Q10). The slot count shows where it comes from; the Engineer changes it from 1 to 4 there and the next launch uses 4, with no file edited by the Engineer; while a tick waits on a planner it launched, the raised count fills the free slots (Q10). The Engineer switches the Bookkeeper on there with no other step (no role to add, no `profile init`) | must |
| O4 | The model login never goes stale: zaf keeps one login of its own, behind a lock, apart from the Engineer's session (Q6) | The Engineer logs in for zaf once (a year). A build with parallel instances on both profiles runs 3 hours or more: no run fails on login, `runs-failed-login/` stays empty, and the Engineer's own session is never touched (still logged in afterwards) | must |
| O5 | A task is built in phases: Make it Work, Make it Pretty (a SOLID review), Make it Fast (optional) | On a test epic, each task goes through Work and then Pretty, and the chair shows which one it is in. Pretty leaves a SOLID review on the task, naming the principle for each finding, and its fixes land before the merge. A task type or version set to Fast runs a Fast phase; the others do not. A Pretty phase that gets nowhere holds the merge, and its question is escalated (Q7) | must |
| O6 | Container mode isolates and runs (#1848) | On a scratch project with `[container]` set, a build runs to its release pull request and `zaf doctor` no longer warns. Each of #1848's seven findings is shown fixed by one thing you can see: verbs and the keeper run inside; profiles are mounted read-only; no secret on the host's `ps`; it starts with no local forge; briefs are mounted; a scheduler restart keeps the socket; a time bound or a task stop ends an instance inside the container | must |
| O7 | A build does no work twice | zaf's own gate, given a tree that already passed, answers at once without running again, and the log says "passed at <tree>"; on a forge, zaf neither waits on that tree's CI nor re-triggers it (Q5). `plan show` prints each plan's quotient, and a rerun of the optimiser changes nothing (Q4) | must |

All seven are musts: O1 to O6 ("List is right; all musts"), and O7, added with In scope for "CI by tree" and the quotient ("Keep it, must"). There is no cut order.

The checks are Claude's suggestions, kept by the Engineer ("Keep them"), as adjusted by Q4 to Q10.

**When the checks run (Q12):** one pre-release run on a 0.6.3 binary hosts O1, O2, O4 and O5 on `learning`, from a fresh `feature/0.1.0` with its papers committed; fixing `learning`'s own content first (paths only in its working copy, the duplicate bibliography key) is not a hand fix. The same run proves 0.6.2's O1 to O5 (its S16). O6 runs on a scratch project; O3 and O7 by hand on ways. The release waits for both runs; with no deadline, nothing gives.

## In scope

| # | What | Serves |
|---|---|---|
| S1 | A failed tick shows in `zaf status` and on the hub with its error; `doctor` runs the manifest check a tick runs; a run of failed ticks raises an escalation (BUGS 1) | O1 |
| S2 | Every held epic or task shows in `zaf status` as blocked, with the reason and the way out; why a ruling did not clear the hold at 0.6.2 is found and fixed; a verb re-plans an epic on request (#1849, BUGS 9) | O1 |
| S3 | The hub service gets its token and a start limit; a crash loop fails `doctor`, with the journal's last line (BUGS 5) | O1 |
| S4 | A Bookkeeper run that files nothing counts as failed and holds the next batch; a planner refused on the vocabulary holds the version's other planners (BUGS 4, 7) | O1 |
| S5 | BUGS 2, 3, 7, 12: the dry run prints the command the launch runs, and an instance keeps 0.6.1's boundary (it works in its workspace, with no `--add-dir` of the project root; Q2), the planner getting the release design through its brief (S6); `existing` paths checked when a design is signed or a build starts; `base-open` warns on uncommitted changes, or when the previous integration branch is not an ancestor; inside an instance the root comes from `ZAF_RUN`; `slice drop --version`; a verb closes a task as not planned; the `Write(…)` deny rules the warning names are dropped (zaf already writes `Edit(…)` beside them); `spawn stop` orphans nothing | O2 |
| S6 | 0.6.1's Known list: a refused delivery re-runs the gate every tick; a task stop leaves launch keys; the lift drops behaviour waits (BUGS 11); briefs and the keeper miss the release design | O2 |
| S7 | 0.6.2's Known list: the batch timer and tick request wired; non-empty runs bounded; a launch that fails before a model starts is no longer retried every tick; a cap on re-plans of a planned-nothing epic; a ruling mark from a login that is not trusted (#1316, the ruling mark only: signatures stay open there, left by ruling #1312 to the for-work release; Q8); `read_to`, and a deleted ruling no longer stays until the version changes; GitHub's 1000 cap; control characters in `--json`; the flaky tests `other_verbs_never_move_the_manifest`, `container_probe_reads_docker_rootless_and_rootful` and `status_through_server_matches_cli` (#1317) | O2 |
| S8 | 0.6.1's build bugs (Claude's notes of that build): `zaf ask` "Argument list too long"; `Needs: #n` refused inside an epic; `plan show`'s count of tickets closed as not planned; a ruling on a closed ticket labels it ready; `plan check` passes an unsigned cross-epic wait; merge-order starvation; the challenger not relaunched after a run with no report; a late ruling misses a fix's brief (#1832); a fix run cannot read the CI log; `Drop:` strands tickets that take a turn after the dropped one; the 30-minute limit of a size M run is spent waiting on the gate under load | O2 |
| S9 | The board's open bugs: #1301, #1302, #1303 and the older #144 to #229. Of those, #144, #149, #201, #223 and #229 are already fixed at 0.6.2 and are closed; #167 is built as `base-open`; #196's other half is S6. An epic whose tasks are all done is closed, since open done epics pollute the table (the Engineer: "it pollutes the table") | O2 |
| S10 | The rounds draft's S13 (0.6.0's review): a re-plan may replace a dropped ticket that implemented a lifted name (D29); a closed epic's tickets are read; the planning marker's author is checked; an unknown page id is made visible | O2 |
| S11 | The chair's tabs: one per registered project whose folder still exists; the registry prunes, the chair only draws; tests no longer write into the machine's real `~/.zaf` (Q10, #1317) | O3 |
| S12 | Slots in the chair: shown with where the value comes from, changed there, in effect at once, even while a tick waits on a planner it launched (BUGS 6) | O3 |
| S13 | The Bookkeeper switch in the chair and in `status`; the pack carries its default role; stale profiles are regenerated (BUGS 8) | O3 |
| S14 | One login for zaf: zaf keeps one `claude setup-token` token behind a lock, and only the launcher hands it to the runner; instances may not read it; a spike confirms the way first (Q6) | O4 |
| S15 | Strategies: a task type names its phase list; Work, then Pretty (a SOLID review against the `solid` page), then Fast where a type or version sets it | O5 |
| S16 | Container mode: #1848's findings fixed | O6 |
| S17 | "CI by tree": zaf's own gate never runs again on a tree that already passed; on a forge, zaf neither waits on that tree's CI nor re-triggers it (Q5) | O7 |
| S18 | The optimisation quotient: a measure of how optimised a plan is, printed by `plan show` (Q4) | O7 |
| S19 | BUGS 10, a red base read as a task's failure (Q1): `spawn start` and `base-open` refuse a red integration branch; a review whose every finding is outside the slice's diff says "the base fails" and holds the lane for all tasks; a fix instance may raise a board question, and the "got nowhere" question carries its last message | O1, O2 |

## Out of scope

| What | Why it's out | Later (a release, or never) |
|---|---|---|
| The rounds (CI once per round, the reconciliation step) | "I want to push rounds to the next version"; this version is QoL, bug fixes and improvements. Their draft is kept as `rounds-draft.md` in this folder | 0.6.4 |
| Jira and work builds | "they're out until a later version" | a later version |
| One test binary in place of 83 | the same | a later version |
| The pre-release run in isolated mode (0.6.1's S11, never run) | the same | a later version |

## Constraints

- **No deadline** (the Engineer: "No deadline").
- **O5 reverses two standing rulings, on the Engineer's word** (2026-12-05: "Yes"): a task no longer merges on CI alone ("CI is the only gate", 2026-11-05), and review is no longer only a wait with no model (ruling on #452). Make it Pretty is a model phase on every task.
- **A Pretty phase holds the merge (Q7):** the order is Work, then Pretty, then the CI wait, then the merge, so one CI run covers Pretty's fixes. A Pretty phase that gets nowhere holds the merge; its question is escalated, never ruled by the Bookkeeper (as 0.6.2's S13 escalates every ruling that lets work past a check).
- **0.6.2's D22 is reversed (Q3):** the pack carries a default `[roles.bookkeeper]`, naming Fable ("The Bookkeeper is Fable", 0.6.2).
- **The earlier releases' constraints carry (Q11):** projects keep working as today, and what zaf stored before still reads; breaking only if replaced in the same release; abstractions first; waits stay inside the call; deterministic, never made by a model; `sign` stays the Engineer's alone, and `ruling` stays refused to every instance but the Bookkeeper. The named exceptions are O5's reversal and Q3's.
- **`zaf/BUGS.md` is committed with the release papers (Q9),** so tasks can delete its entries.

## Assumptions and risks

- **Large on purpose.** Seven musts and 18 scope lines, perhaps more than 0.6.1's 94 tasks: "It's alright if large. It'll put this to the test."
- **O4's assumption, checked in part by QA (2026-12-05, the CLI's help and its authentication docs):** `claude setup-token` makes a one-year token, used through `CLAUDE_CODE_OAUTH_TOKEN` and saved nowhere. Unverified: whether an instance can read that variable from inside (its Bash's environment). S14's spike answers it first.
- `zaf/BUGS.md`'s file and line references were read at 0.5.2 (BUGS.md says so), and some Known items may already be fixed in 0.6.2: the design checks each at `main`.

## One-way doors seen

- **The model login (O4, S14):** where zaf's one token is kept, and that instances may not read it (Q6). A security boundary.
- **Container isolation (O6, S16):** what a container mounts, and where secrets travel. A security boundary.
- **Who is trusted on the board (S7, #1316):** a ruling mark from a login that is not trusted (Q8). A permission.
- **What lets a task merge (O5, S15):** a model's Pretty review joins CI before the merge. A permission, and a change to two standing rulings (Constraints).
- **The profiles' deny rules (S5):** the `Write(…)` rules dropped, the `Edit(…)` rules kept. A security boundary.
- **Strategies in the manifest (S15), the Bookkeeper's default role (S13):** keys of `.zaf.toml` and the pack. A published contract.
- **Stored records (S10, S17):** the plan input carrying implements (D29), and the record of a tree that passed CI. The shape of stored data.
- **What an instance may read (S5, Q2):** `{root}` in a launch; 0.6.1's boundary is kept (Q2). A security boundary.
- **The hub service's token (S3):** written to a file systemd reads. Where a secret is kept: a security boundary.
- **Tool limits per role (S9, #1303):** today only the challenger and the Bookkeeper have them. A permission.
- **A fix instance raising a board question (BUGS 10, Q1):** the broker's policy. A permission.
- **A "behaviour" mark on `Needs` (S6, BUGS 11):** the planned ticket's body is read back from the board. The shape of stored data.
- **A verb that closes a task as not planned (S5):** a tool's contract, and it changes how done is counted. A published contract.

## Questions for the design

- How the Claude CLI takes the login from zaf: `claude setup-token`, `apiKeyHelper`, or another way (S14's spike).
- Who picks a task's Strategy: the planner, or zaf from the task's type; and whether Fast is a phase or a version setting (the Engineer, 2026-11-28: "Could add a step or make it versioned").
- Where Pretty's fixes are made (the task's own workspace, before its pull request?) and what Pretty reads (the `solid` page, the release design).
- How many failed ticks in a row raise an escalation (S1).
- Who closes a done epic: zaf when its last task is done, or the release (S9).
- What a tree that passed CI is keyed on, and where that is recorded (S17). Inputs: the 2026-11-19 approval puts the workflow file's hash and the toolchain in the key; a cache is allowed only if it resists corruption and heals itself (2026-11-19).

## Questions for the Engineer

**Q1. Is BUGS 10 (a red integration branch read as a task's failure) in 0.6.3?** (C1)

- (a) **(Recommended)** Yes, its own line serving O1 and O2: `spawn start` and `base-open` refuse a red base; a review whose every finding is outside the diff says "the base fails" and holds the lane; a fix instance may raise a question, and "got nowhere" carries its last message.
- (b) No, it goes to 0.6.4 with the rounds, whose draft holds the first two wants (rounds-draft.md S11, S12).

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). It stopped `learning`'s build, and O2's check cannot pass while a red base sends every task to fix. Single responsibility decides the second want: the base's health is the gate's to report, not a task's fix.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q2. `{root}` in a launch: keep 0.6.1's signed boundary, or reverse it?** (C3)

- (a) **(Recommended)** Keep it: an instance works in its workspace and gets no `--add-dir` of the project root (0.6.1/design.md:271). The dry run is fixed to print what the launch does, and the planner gets the release design through its brief (S6).
- (b) Reverse it: `{root}` is the project root in every launch, recorded in Constraints as a reversal and listed as a door.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). The signed boundary on what an instance may read decides this, not a SOLID principle; BUGS 2's planner failed for want of the design, which S6 gives it without widening what every instance can read.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q3. Does the pack carry a default `[roles.bookkeeper]` (S13), reversing 0.6.2's D22?** (C4)

- (a) **(Recommended)** Yes: a default naming Fable (0.6.2's "The Bookkeeper is Fable"), recorded in Constraints as a reversal of D22.
- (b) No, keep D22: the chair's switch writes both `[bookkeeper] enabled` and the role; a hand-written `enabled = true` still stops every verb.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Open/closed, as the `solid` page puts it: "A rule that will differ by project is a list or a setting with a default, never a constant".

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q4. O7's quotient: a measure only, or does it drive more passes?** (C5)

- (a) **(Recommended)** A measure only. 0.6.0's signed rule stands (a rerun of the optimiser changes nothing, ids included). O7's second half reads: "`plan show` prints each plan's quotient, and the rerun changes nothing"; S18 reads "a measure of how optimised a plan is, printed by `plan show`".
- (b) Reverse 0.6.0's Q3: the optimiser runs until the quotient stops rising. That reopens id stability and the shape check, and is a door.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). What decided 0.6.0's Q3 still holds: renamed ids would churn the board. Not a SOLID question.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q5. Where does O7's "no second CI run" apply?** (C6)

- (a) **(Recommended)** zaf's own gate does not run again on a tree that passed; on a forge, zaf neither waits on that tree's CI nor re-triggers it (the forge's runner starts CI on every push, which zaf cannot stop).
- (b) Also stop the forge's run, by the workflow's own condition (more to build, and the workflow files change).

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). It is what zaf controls; a refused delivery that re-runs the full gate every tick (S6) is exactly the case.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q6. O4 (one login): what gives if zaf cannot share your own `/login`?** (C7: QA read the CLI's help and the authentication docs on 2026-12-05. `claude setup-token` makes a one-year token used through `CLAUDE_CODE_OAUTH_TOKEN` and saves it nowhere; whether `apiKeyHelper` can carry a subscription is unverified.)

- (a) **(Recommended)** zaf keeps one `setup-token` token, and only the launcher hands it to the runner. O4 reads "the Engineer logs in for zaf once a year; their own session is never touched"; the door names where the token is kept and that instances may not read it.
- (b) Your `/login` file stays the one copy, behind zaf's lock (the Claude CLI does not know the lock, so whether it holds is unverified).
- (c) `apiKeyHelper` with a Console API key (billing moves off the subscription).

**Claude's answer (2026-12-05; the Engineer adjusts):** (a), with S14's spike confirming it first. Single responsibility decides it: zaf owns zaf's login and your session owns yours, so no refresh of one retires the other, which is the staleness seen on 2026-11-26.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q7. O5's merge rules: where Fast is set, and what a Pretty phase that gets nowhere does.** (C8)

- (a) **(Recommended)** O5's check reads "a task type or version set to Fast". The order is Work, then Pretty, then the CI wait, then the merge, so one CI run covers Pretty's fixes. A Pretty phase that gets nowhere holds the merge, and its question is escalated (as 0.6.2's S13 escalates every ruling that lets work past a check), never ruled by the Bookkeeper.
- (b) A Pretty finding is advice: it is noted on the task and the merge goes on.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). It keeps your "Could add a step or make it versioned" open for the design, and a review the merge could ignore would not be the gate you chose to add.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q8. #1316: the ruling mark only, or signatures too?** (C10)

- (a) **(Recommended)** The ruling mark only; #1316 stays open for signatures, left by ruling #1312 to the for-work release's configured signer. The door line drops "or signature".
- (b) Signatures too, reversing #1312's deferral, recorded in Constraints.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Work builds are out of scope, and #1312 tied signatures to them.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q9. Should the checks cover S4 and S9, and is `zaf/BUGS.md` committed before the build?** (C11)

- (a) **(Recommended)** Yes: O1's check gains a fourth break (a Bookkeeper run that files nothing shows as failed in `zaf status` and on the hub); O2's check gains "no open bug issue that is already fixed, and no open epic whose tasks are all done". `zaf/BUGS.md` is committed with the release papers, so tasks can delete its entries.
- (b) No: the checks stay as they are.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Every scope line then has a check that tests it; today `zaf/BUGS.md` is only in the working copy, so no task could delete an entry.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q10. O3's tab and slot checks.** (C12: the tabs come from the machine registry, `~/.zaf/projects.toml`, where 1379 of 1387 entries are test folders under `/tmp`, written by tests that use the real `~/.zaf`.)

- (a) **(Recommended)** O3's check reads "one tab per registered project whose folder still exists, and the test suite leaves the machine registry as it was", and gains "while a tick waits on a planner it launched, a raised slot count fills the free slots". The question for the design on "a real thing" is then answered and dropped.
- (b) Keep the check as written.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Single responsibility: the registry owns pruning and the chair only draws.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q11. Do the earlier releases' constraints carry into 0.6.3?** (C13: what zaf stored before still reads; breaking only if replaced in the same release; abstractions first; waits stay inside the call; deterministic, never made by a model; `sign` stays the Engineer's alone and `ruling` stays refused to every instance but the Bookkeeper.)

- (a) **(Recommended)** Yes, all of them, with O5's reversal as the named exception (and any reversal Q2, Q3 or Q8 adds).
- (b) Only those you name.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). S10, S17, O4 and S15 all change stored data or keys, and these are the rules that keep old projects reading.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q12. When do the checks run, and from what state?** (C14, C9: 0.6.0, 0.6.1 and 0.6.2 each shipped without their pre-release run.)

- (a) **(Recommended)** One pre-release run on a 0.6.3 binary hosts O1, O2, O4 and O5 on `learning`, from a fresh `feature/0.1.0` with its papers committed; fixing `learning`'s own content first (paths only in its working copy, the duplicate bibliography key) is not a hand fix. The same run proves 0.6.2's O1 to O5 (its S16). O6 runs on a scratch project; O3 and O7 by hand on ways. The release waits for both runs; with no deadline, nothing gives.
- (b) The checks run as the release review finds time; the release may ship with a run listed as Known.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Three releases shipped unproven in a row; with no deadline, waiting costs nothing but time.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

## QA challenges

*From a fresh `teams:designer`, 2026-12-05. It changed nothing. It read the objectives file, every source the brief names, the forge issue JSON, and the code at main@origin (31d94178). A bare `:NN` is a line of objectives.md as it stood before the resolutions. "BUGS n" is the `### n.` heading of zaf/BUGS.md (entries 10 and 11 were added during this interview; 12 is "Smaller ones").*

**C1. BUGS 10 has no scope line, and S5's label is wrong.**
- **Source:** S5 (:50) says "BUGS 2, 3, 7, 10", but its items come from BUGS 2, 3, 7 and 12: `slice drop`, the not-planned verb, the `Edit` rules, `spawn stop`. BUGS 10 is a red integration branch read as a task's failure. It wants three things: the gate runs on the base at `spawn start` and `base-open`; a review whose every finding is outside the diff says "the base fails"; a fix instance may raise a question. None of these is in scope, yet O2's check (:31) needs every BUGS entry fixed or moved out. Its first two wants are the rounds draft's S11 and S12 (rounds-draft.md:60-61), which went to 0.6.4 with the rounds.
- **Proposal:** (a) (Recommended) Give BUGS 10 its own line in 0.6.3, serving O1 and O2. It stopped `learning`'s build, and O2's check cannot pass while a red base sends every task to fix. (b) Move it to 0.6.4 with the rounds, as an Out of scope row. Either way, S5 should read "BUGS 2, 3, 7, 12".
- **Kind:** Engineer's call (a scope line). The label fix is traceability.

**C2. Three BUGS entries are only partly in scope, and O2 counts whole entries.**
- **Source:** BUGS 3's second want is not in S5: `base-open` warns on uncommitted changes, or when the previous integration branch is not an ancestor. BUGS 9's "a verb re-plans an epic on request" is not in S2. Also, 0.6.2 already claims "A ruling on a planner's question lets the tick plan the epic again" (release-0.6.2.md:10; `plan_again_rulings`, app/spawn/tick.rs:430), yet BUGS 9 saw a ruling fail to clear the block on 0.6.2; S2 only shows the block, nothing in scope finds out why the built path failed. BUGS 11 is cited nowhere; S6's "the lift drops behaviour waits" (0.6.1 Known) is the same fault.
- **Proposal:** add the two missing wants to S5 and S2, or move them out by name. Add "why the ruling did not clear it" to S2. Cite BUGS 11 in S6.
- **Kind:** Engineer's call for the two wants; the rest is traceability.

**C3. S5's `{root}` fix reverses a signed 0.6.1 decision.**
- **Source:** BUGS 2 reads "`{root}` is the workspace" as a bug, but 0.6.1 signed it: the launcher "passes no `--add-dir` of the project root: an instance works in its workspace (QA C7)" (0.6.1/design.md:271). It is built in `role_launch_in` (composition.rs:891-893) and app/launch.rs:5. The dry run is what disagrees: `role_launch` uses `self.root`. Neither Constraints nor the doors mention this.
- **Proposal:** (a) (Recommended) Keep 0.6.1's line. The dry run prints the workspace, and the planner gets the design through S6 (briefs carry the release design); 0.6.2 already copies the project's role brief into the run folder (release-0.6.2.md:39). (b) Reverse it: `{root}` is the project root in every launch; record that in Constraints, as O5's reversal is, and list it as a door. The signed boundary on what an instance may read decides this; no SOLID principle does.
- **Kind:** Engineer's call (a scope line, a constraint).

**C4. S13's pack default reverses 0.6.2's D22.**
- **Source:** 0.6.2/design.md:120: "`[roles.bookkeeper]` is required when the Bookkeeper is on (D22), and the pack has no default", built as the refusal at manifest/document.rs:191-199. 0.6.2's constraint "The Bookkeeper is Fable" (0.6.2/objectives.md:85) says which model a default would name.
- **Proposal:** (a) (Recommended) The pack carries a default naming Fable, and Constraints records it as a reversal of D22. The `solid` page decides it by open/closed: "A rule that will differ by project is a list or a setting with a default, never a constant". (b) Keep D22: the chair's switch writes both `[bookkeeper] enabled` and the role; a hand-written `enabled = true` would then still stop every verb (BUGS 8).
- **Kind:** Engineer's call (a constraint).

**C5. O7's quotient check cannot pass while 0.6.0's signed rule stands.**
- **Source:** 0.6.0 signed "running the optimiser on its own output changes nothing, ids included", and that one run reaches the end (0.6.0/objectives.md:37; Q3 (a) at :116 and :134). zaf enforces it: the plan's shape check fails any graph that a rerun would change (domain/plan/shape.rs:10). So a second pass never improves a plan: O7's "a fixture whose second pass improves the plan runs two passes" (:36) has nothing to test, and S18's "deciding when the optimiser stops running passes" (:63) rests on the same premise.
- **Proposal:** (a) (Recommended) Keep the rule. The quotient measures a plan and `plan show` prints it; the check reads "`plan show` prints each plan's quotient, and the rerun changes nothing". What decided Q3 still holds: renamed ids would churn the board (0.6.0 C3). Not a SOLID question. (b) Reverse Q3: the optimiser becomes one step, run until the quotient stops rising (Q3's option (b)); that reopens id stability and the shape check, and it is a door.
- **Kind:** Engineer's call (an objective's check, a scope line).

**C6. O7 and S17 say "no second CI run" without saying which CI, or what a pass is keyed on.**
- **Source:** on Forgejo, the runner starts CI on every push of a pull request's head, whether zaf waits or not; zaf can stop waiting and stop re-triggering it (`ci-rerun`), but it cannot stop the run. Only zaf's own gate (local CI, delivery's `gate_tree`) is fully under zaf's control, and today it "writes no check record: the tree is no commit any record could name" (app/local_ci/gate_tree.rs:6-7). The Known item "a refused delivery runs ... the full gate again after every tick" (release-0.6.1.md:52, in S6) is exactly this case. The 2026-11-19 approval puts the workflow file's hash and the toolchain in the key (memory zaf-060-integrity, a memory note, not a paper); the cache rule of the same day allows a cache only if it "resists corruption" and "heals itself" (memory zaf-derive-state).
- **Proposal:** O7's check says where it applies: zaf's own gate does not run again on a tree that passed; on a forge, zaf neither waits on that tree's CI nor re-triggers it. Carry the key and the cache rule into the question for the design at :103, as inputs.
- **Kind:** Engineer's call (a check). The inputs are traceability.

**C7. O4's assumption, checked: neither documented way gives zaf one copy of the Engineer's own login.**
- **Source:** the installed CLI (2.1.337 lists `claude setup-token`: "Set up a long-lived authentication token (requires Claude subscription)") and code.claude.com/docs/en/authentication, fetched 2026-12-05. `setup-token` creates a one-year OAuth token through its own browser login and "does not save the token anywhere"; it is used through `CLAUDE_CODE_OAUTH_TOKEN`, which takes priority over `/login`. `apiKeyHelper` runs "a shell script that returns an API key"; whether it can carry a subscription login the docs do not say: unverified. A `/login` sign-in has end dates, and "Using Claude Code doesn't extend the login".
- **What follows:** with `setup-token`, "logs in once, in their own session" (:33) and "one copy" cannot both be true. A token in an instance's environment can be read from inside the instance unless Claude Code strips it from its Bash's environment (unverified); today the profiles deny every read of the credentials file (app/profile/mod.rs), and 0.6.1 says "Instances no longer hold a token" (release-0.6.1.md:8). "Never goes stale" cannot outlive the sign-in's end date.
- **Proposal:** decide now what gives if the spike finds no way to share the one `/login`. (a) (Recommended) zaf keeps one `setup-token` token, and only the launcher hands it to the runner; O4 reads "the Engineer logs in for zaf once a year; their own session is never touched"; the door names where the token is kept and that instances may not read it. (b) The `/login` file stays the one copy, behind zaf's lock; the Claude CLI does not know about that lock, so whether it would hold is unverified. (c) `apiKeyHelper` with a Console API key; billing then moves off the subscription.
- **Kind:** Engineer's call (an objective, a check, an assumption).

**C8. O5's check settles something the design was asked to settle, and leaves a merge rule open.**
- **Source:** the check (:34) puts Fast on a task type; the question at :99 keeps "a phase or a version setting" open, and S15 (:60) says "a type or version". The file is silent on whether a Pretty finding that cannot be fixed holds the merge; on whether the Bookkeeper may rule past the question that raises (0.6.2's S13 escalates every ruling "that lets work go on past a check", 0.6.2/objectives.md:63); and on where Pretty sits beside today's `review`, a wait with no model that runs `zaf check pr` (plugins/teams/actions/review:2).
- **Proposal:** the check reads "a task type or version set to Fast". Pre-filled: the order is Work, then Pretty, then the CI wait, then the merge, so one CI run covers Pretty's fixes; a Pretty phase that gets nowhere holds the merge; its question is escalated, as S13's are.
- **Kind:** Engineer's call (a check, the merge rule).

**C9. Items owed by earlier papers are dropped or narrowed.** O2's own check needs each Known item fixed or moved out.
- **Source:** #1848 lists seven findings; O6's check (:35) names six, as release-0.6.1.md:50 does. The missing one is item 7: "Time bounds and task stops cannot end an instance inside the container". From 0.6.2's Known list: the seeded pre-release run (S16) that would prove 0.6.2's O1 to O5 never ran (release-0.6.2.md:42), and O2 keeps only "the Bookkeeper rules at least one batch"; missing are "a launch that fails before a model starts is retried every tick" (:44) and "a deleted ruling stays until the version changes" (:47). S7's "the flaky tests (#1317)" names the wrong tests: the Known list names `other_verbs_never_move_the_manifest` and `container_probe_reads_docker_rootless_and_rootful` (:50); #1317 is a third test, `status_through_server_matches_cli`. S8 cites no source; the list it matches (memory zaf-061-build.md:19, :37, :47, a memory note, not a paper) has two more items: "`Drop:` strands tickets that take a turn after the dropped one" and "the 30-minute limit of a size M run is spent waiting on the gate under load".
- **Proposal:** add each to O6, S7 or S8, or move it out by name. Say whether 0.6.2's O1 to O5 get proven in 0.6.3's run (see C14).
- **Kind:** Engineer's call for #1848's item 7 and 0.6.2's run; the rest is traceability.

**C10. S7 and the door at :90 touch #1316's signatures, which ruling #1312 put off.**
- **Source:** at 0.6.2, `read_signature` still reads the signature marker without checking who wrote it (adapters/notes.rs:146). #1316 records ruling #1312: signatures "are left for the configured signer (SigningStrategy) of the for-work release". Work builds are Out of scope (:70). S7 names only the ruling mark (0.6.2 Known :46), but the door line says "ruling or signature mark".
- **Proposal:** (a) (Recommended) 0.6.3 fixes the ruling mark only; #1316 stays open for signatures, and the door line drops "or signature". (b) Fix signatures too; that reverses #1312's deferral, so Constraints should say so.
- **Kind:** Engineer's call (a scope line).

**C11. Some scope is already done at 0.6.2, and some scope lines are not tested by any check.**
- **Source:** checked at main@origin. Of S9's "#144 to #229": #223 is fixed (d119b0db is an ancestor of main@origin); #201 is fixed (the question square is purple, `--sq-question: #8b5cf6`, zaf/web/src/app.css:10); #229 is fixed (`VcsKind::Git`, manifest/sections.rs:218, and doctor checks the repository kind, app/doctor/repository.rs:95); #144 and #149 shipped in 0.5.1 (191583df); #167 is the `base-open` action; #196 is half built (`papers-commit`), its other half is S6. So S9's work on these is closing the issues. S5's "deny rules written as `Edit(…)`": zaf already writes `Edit` rules beside the `Write` ones (app/profile/mod.rs:851); what remains is dropping the `Write` rules the warning names, so that door (:92) is smaller than it reads. O2's check never tests S9 (board bugs, done epics); O1's three breaks never test S4 (a Bookkeeper run that files nothing). `zaf/BUGS.md` is not on main@origin, only in the working copy, so tasks cannot delete its entries as O2 asks.
- **Proposal:** add S9 to O2's check ("no open bug issue that is already fixed, and no open epic whose tasks are all done"). Add a fourth break to O1's check. Commit BUGS.md with the papers.
- **Kind:** wording or traceability.

**C12. O3: the "repo ?1" tabs have a known cause, so the question at :104 can be answered now.**
- **Source:** the chair builds its tabs from the machine registry (cli/chair/source.rs:81), and "?1" is a question badge (cli/chair/draw.rs:101-106). `~/.zaf/projects.toml` holds 1387 entries, 1379 of them `/tmp/.tmp*/repo`: test folders written into the real registry. This is #1317's fault: tests read and write the real `~/.zaf`. "With no file edited" (:32) can only mean no file edited by the Engineer, since zaf itself writes the machine-private layer (BUGS 6). The check also misses BUGS 6's "a raised slot count takes effect at once, not after the running tick's launch returns".
- **Proposal:** the check reads "one tab per registered project whose folder still exists, and the test suite leaves the machine registry as it was". The registry owns pruning and the chair only draws: single responsibility decides it. Add "while a tick waits on a planner it launched, a raised count fills the free slots".
- **Kind:** Engineer's call (a check).

**C13. The constraints carried by earlier releases are dropped without a word.**
- **Source:** 0.6.2 carried (0.6.2/objectives.md:87-88): from 0.6.1, "projects keep working as today, and what zaf stored before still reads"; from 0.6.0, four: breaking only if replaced in the same release; abstractions first; waits stay inside the call; deterministic, never made by a model; and "`sign` stays the Engineer's alone, and `ruling` stays refused to every instance but the Bookkeeper". 0.6.3 says "Nothing else was named as must-not-break" (:78), yet S10 (the plan input carries implements), S17 (a new stored record), O4 (the login moves) and S15 (new manifest keys) all touch "what zaf stored before still reads", and O5 touches "never made by a model".
- **Proposal:** ask whether they carry. Pre-filled: yes, all of them, with O5's reversal as the one named exception.
- **Kind:** Engineer's call (a constraint).

**C14. The file does not say when the checks run, or from what state.**
- **Source:** three releases in a row shipped without their must check: 0.6.0 without O1's run, 0.6.1 without its isolated pre-release run (release-0.6.1.md:51), 0.6.2 without S16 (release-0.6.2.md:42). 0.6.3's musts need five whole builds and have no cut order (:38); the file says neither when they run nor what gives if one cannot. O2's "learning's 0.1.0 runs from spawn start" leaves open that the build is half done (merges have landed and #152 reached review, BUGS 10), and that some of its faults are `learning`'s own: paths that exist only in its working copy (BUGS 3), a duplicate bibliography key (BUGS 10).
- **Proposal:** pre-filled: one pre-release run on a 0.6.3 binary hosts O1, O2, O4 and O5 on `learning`, from a fresh `feature/0.1.0` with its papers committed; fixing `learning`'s own content first does not count as a hand fix. O6 runs on a scratch project. The release waits for both runs; the file says what gives if one cannot run.
- **Kind:** Engineer's call (a check, what gives).

**C15. Doors the release will plausibly touch are missing from :88-94.**
- **Source:** what an instance may read: `{root}` (C3). The hub service's token written to a file systemd reads (S3, BUGS 5): where a secret is kept. Tool limits per role (#1303, in S9); today only the challenger and the Bookkeeper have them (composition.rs:78, :1037). A fix instance allowed to raise a board question (BUGS 10): the broker's policy. A "behaviour" mark on `Needs` (BUGS 11, S6): the planned ticket's body is read back from the board, so this is stored data. A verb that closes a task as not planned (S5): a tool's contract, and it changes how done is counted.
- **Proposal:** list each as a door, with its kind.
- **Kind:** wording or traceability.

## QA resolutions

- **C1.** Resolved: S5 reads "BUGS 2, 3, 7, 12". Routed: whether BUGS 10 is in 0.6.3 (Q1).
- **C2.** Resolved: BUGS 3's `base-open` warning added to S5; BUGS 9's re-plan verb and "why the ruling did not clear it" added to S2; BUGS 11 cited in S6. O2, as the Engineer gave it, already counts every BUGS.md entry, so these complete lines the Engineer put in scope.
- **C3.** Routed (Q2).
- **C4.** Routed (Q3).
- **C5.** Routed (Q4).
- **C6.** Resolved: the key's inputs and the cache rule added to the question for the design on S17. Routed: where O7's "no second CI run" applies (Q5).
- **C7.** Routed (Q6).
- **C8.** Routed (Q7).
- **C9.** Resolved: #1848's seventh finding added to O6's check (S16 already covers all of #1848's findings); 0.6.2's two missing Known items and the correct flaky tests added to S7; S8 given its source and its two missing items (the Engineer said the carried lists are "In"). Routed: whether 0.6.3's run also proves 0.6.2's O1 to O5 (inside Q12).
- **C10.** Routed (Q8).
- **C11.** Resolved: S9 names the issues already fixed at 0.6.2 (they are closed); S5 and its door say what is left of the deny rules. Routed: the two checks it would widen, and committing BUGS.md (Q9).
- **C12.** Resolved: O3's "no file edited" reads "no file edited by the Engineer". Routed: the tab and slot checks (Q10).
- **C13.** Routed (Q11).
- **C14.** Routed (Q12).
- **C15.** Resolved: the six doors added to One-way doors seen.

## Signed

2026-12-05 · the Engineer answered every question ("All as recommended"); zaf takes the signature when the Engineer ends this session.
