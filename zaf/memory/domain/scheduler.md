---
title: The scheduler
type: note
tags:
- domain
- scheduler
- queue
permalink: zaf/domain/scheduler
---

# The scheduler

How tickets move. This is the direction ruled on 2026-11-12, after a QA review the same day; see `zaf/zuri.domain.md` for the Engineer's own text and code sketches. Built by 2026-11-13 on `feature/0.4.0`: the pure rules are `zaf/src/domain/schedule/`, the tick and the scheduler process `zaf/src/app/schedule/`. As built there is one scheduler per project (not per machine), a check wait is overdue after 2 hours and an unchallenged epic after 24, and a priority is the label `priority/1` to `priority/3`, 1 the most urgent, each level worth 60 minutes of age.

## One scheduler, always current

zaf is a process that stays up. It holds a lock for its whole life, so a second one says where the first is and exits. Each tick it compares itself with the installed binary and starts again as the new one when nothing is being launched. Across machines, the claim on the board is still the guard. A verb run while no scheduler is up still works by itself.

## Memory is a cache

The queue lives in memory and nowhere else, but everything in it names the fact it is rebuilt from:

| What the scheduler holds | The fact behind it |
|---|---|
| Where a ticket sits | The placement facts below |
| A ticket's current phase | The first of its phases whose end fact does not hold at the pull request's head |
| How a run ended | Its run record: exit code, any question it raised, the head it left |
| How often a phase got nowhere | The run records |
| The order of the lane | Each ticket's ready-since time and priority |

A restart, an upgrade or a crash loses nothing.

## Where a ticket sits is its state

A ticket sits in exactly one place: the first of these that holds.

1. **Running:** a phase process of it is alive. It leaves only when its end is recorded.
2. **Waiting on its epic:** the epic is not signed, or not challenged yet. A challenger's report challenges only a plan it is newer than and whose graph hashes as it says: a plan record filed after it (a re-plan from a ruling) voids it without touching the signature, so the epic reads as planned and the challenger runs again, while tickets already in their phases go on (0.6.2, #1860).
3. **Waiting on a question:** one is open on it or on its epic.
4. **Waiting on a ticket:** a dependency is not done (done means closed as completed). Where the dependencies come from depends on the epic: in an epic with a plan record, a ticket waits on what its node's graph says, the graph's kept waits (`Waits on:`) and the needs the optimiser kept as edges, and its `Blocked by` line is not read; an epic with no plan record keeps its `Blocked by` lines, each read as a need. A wait that can never end raises a question either way, and its way on fits the source: a re-plan for a graph ticket, leaving the `Blocked by` line for an older one.
5. **Waiting on a check:** the checks required at its head have not all ended; no check yet counts as not ended.
6. **In the lane:** none of the above.

The lane is an ordered queue. Waiting is an unordered map from what is waited on to tickets. Running is its own place, one entry per slot in use. A completed ticket is in none.

State labels on the board are output only. What the Engineer sets on a ticket (priority, kind) is input and is read.

## The tick

A tick is the next snapshot, not an amount of time. Events (a phase ending, a ruling, a check finishing) only ask for a tick; the tick alone moves tickets. A timer asks too, for what no event announces. A tick that cannot read the facts keeps the last placement and starts nothing. The `pre-tick`, `post-tick` and `post-phase` hooks stay.

What the tick does besides placing (0.6.1):

- **A stopped build:** while the mark `<state>/build.stopped` is there, no tick runs: the phase launcher's tick request, `spawn --once`, the hub's watch and the chair's `b` read the mark and say why, and `spawn phase` and `zaf launch` refuse. A run marked `stopped` does not count, so after `zaf spawn start` its phase is open again, and a finished phase keeps its end fact (0.6.1 D14; `tests/spawn_stop_build.rs`).
- **The local CI's runs:** on a local forge the tick starts the gate, when a CI checkout is free, at each open pull request's head that has no record and no running run, and at the integration branch's head after each merge. A run never starts twice for one head; a pending record whose run is dead reads as none, so the run starts again (0.6.1 D6).
- **The epic sweep:** when the tick sees an epic done, it runs `zaf clean` for each merged or dropped task whose recorded workspace is still there. It warns, in its output and in `zaf status`, of every folder under the workspaces folder that no record names, and never removes one (0.6.1 D15; `epic_sweep_*` in `app/spawn/tick/tests.rs`).
- **Closing done epics (0.6.3, D25):** at each gather the tick closes every done epic through `Board::close_epic`. A failed close is warned of, stops nothing, and is tried again at the next tick (ruling on #2369; `tick_goes_on_when_close_epic_fails`).
- **Planning does not hold the tick (0.6.3, D52):** planning and challenger launches run detached through `zaf launch`, as model phases and the Bookkeeper do, and their end asks for a tick. The tick does not wait for planners, so a raised slot count fills the free slots at the next tick. It still starts at most one model.
- **What lets a task merge (0.6.3, O5, D60 to D63):** the 2026-11-05 ruling that CI is the only gate, so a task merges on CI alone, is reversed on the Engineer's word (2026-12-05). The reason: every task is to be reviewed against how code is divided, so Pretty, a model phase before the push, holds the merge; its questions hold the ticket and are escalated, never ruled by the Bookkeeper. The merge still comes after CI.

## A turn

1. The lane gives a free slot to the ticket in front, by weight and within the budget.
2. The ticket runs its current phase.
3. The phase leaves a **report** of facts: exit code, any question raised, the head. It judges nothing.
4. The lane works out the **outcome** from the report and the facts, in this order:

| If | Outcome |
|---|---|
| A question this run raised is still open | Wait on it, whatever the exit code |
| The phase's end fact holds at the current head | Done |
| The phase started something outside that has not ended | Wait on the check |
| Anything else | Failed |

## Failing

- A failed check runs its `on_fail` phase (a model that fixes), then the check applies again at the new head.
- What counts is getting nowhere: the same phase ending at the same head with the same failure. Three times, and the ticket waits on a question.
- A failure of the machinery (an action that never ran, an unreadable forge) never counts.

## Waits that cannot end

Every wait has a deadline; past it a question is raised on the waiting ticket. A dependency that can never complete (closed as not planned, a cycle, not a ticket) raises a question at once.

## Budget and weight

The budget stays as built: a ticket's size costs units, the machine has a budget, each project has its own slots, and a big ticket passed over for too long holds the line. Weight is age plus an optional priority; a priority is worth a fixed amount of age, so age wins in the end.

## The trace

Every tick appends one line to `.zaf/ticks.jsonl`: where every ticket sits and why, what the tick did and skipped, and which tickets moved. The tick prints each move, and `zaf spawn trace` reads the history back. It is kept for 14 days. Like the labels it is output only, with one exception (D21, ruled on #1471): a ready `implement` phase that the last three lines each name as passed over for a launch goes before any launch on the next tick. The count is derived from those lines, never stored. `zaf status` shows the last line's passed-over phases.

## Observations

- [rule] Every tick leaves a trace of where each ticket sits and why; output only, but for the D21 count of a passed-over implement phase #trace

- [rule] A ticket's state is where it sits: running, waiting under a reason, or in the lane #structural
- [rule] Tickets are placed from facts, the first that holds; running comes first #facts
- [rule] A ticket in a planned epic waits on what the graph says; an epic with no plan keeps its Blocked by lines #graph
- [rule] Memory is a cache: every field names the fact it is rebuilt from #memory
- [rule] A phase leaves a report of facts and the lane works out the outcome #report
- [rule] The current phase is derived at the pull request's head, so a push after review opens the review again #phase
- [rule] Events only ask for a tick; the tick alone moves tickets #tick
- [rule] Three runs that get nowhere at the same head raise a question; machinery failures never count #failures
- [rule] Every wait has a deadline and a dead dependency raises a question #waiting
- [rule] One scheduler per machine, under a lock, restarting itself when the binary changes #process
- [rule] While the build is stopped no tick runs and nothing starts; a stopped run does not count #stop
- [rule] On a local forge the tick drives the CI: one gate run per head, with no model #local-ci
- [rule] A done epic is swept: its tasks' recorded workspaces are cleaned, and an unrecorded folder is only warned of #sweep
- [rule] The tick does not wait for planners: planning and challenger launches run detached #detached-planning
- [rule] The CI-only gate is reversed: Pretty holds a task's merge before the push, and the merge comes after CI #gate-reversal
- [status] Built by 2026-11-13 on feature/0.4.0, in seven slices with a trace; not released #status

## Relations

- follows [[The principle]]
- uses [[Vocabulary]]
- decided_in [[Scheduler rulings]]
- part_of [[zaf overview]]
