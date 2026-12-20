---
title: Vocabulary
type: note
tags:
- domain
- vocabulary
permalink: zaf/domain/vocabulary
---

# Vocabulary

The words of the scheduler direction, each with one meaning.

| Word | Meaning |
|---|---|
| **Ticket** | A scope-defined unit of work, created from an issue on the project's board. It is what gets queued. It is never expanded: more work is a new ticket |
| **Phase** | One step of a ticket. A ticket's phases always run one after the other; a phase is never queued by itself |
| **Current phase** | The phase a ticket is on. The ticket knows it; the queue does not |
| **Lane** | The ordered queue of tickets that can run: the event loop |
| **Slot** | The right to run one phase now. The lane gives each free slot to the ticket in front |
| **Waiting** | The unordered map of tickets that cannot run, keyed by what each waits on |
| **WaitingOn** | What a ticket waits on: its epic, a question, another ticket, or the checks at its head |
| **Report** | What a phase run leaves behind: facts only (exit code, any question raised, the head), written as its run record |
| **Outcome** | What the lane works out from a report and the facts: done, wait on something, or failed. Never handed up by the phase |
| **End fact** | The fact that says a phase is over, read at the pull request's head: a change is published, the checks are green, the review is posted, the pull request is merged |
| **Running** | The place of a ticket whose phase process is alive; one entry per slot in use |
| **Weight** | What decides a ticket's turn: how long it has been ready, plus its priority when one is set. Computed, never stored |
| **Priority** | Optional, set by the Engineer on a ticket. zaf never changes it |
| **Tick** | Not a length of time: the moment the next snapshot of the program exists |
| **Fact** | Something zaf reads and does not decide: a dependency is done, a question is open, a check has ended, a process is alive |
| **Engineer** | The person. Signs epics and rules what the Bookkeeper escalates; nothing else may sign an epic, and only the Bookkeeper rules besides (0.6.2 D15) |
| **Plan** | The epic's tasks as the planner writes them, one section per task, before zaf files anything: the input of `plan check` and `plan file` (D2) |
| **Node** | One task of the graph: the planner's key (`A`), `A+B` for a merge, `A.a` for a part, or `I@<epic>.<k>` for an interface task. It is a ticket once filed (D3) |
| **Behaviour** | One thing a task does. A task is one behaviour; a merged ticket holds one section per behaviour (D2, D3) |
| **Name** | What a task provides or needs, in lowercase letters, digits, `.`, `-`, `/` and `_`. It has a signature or none, and is given by an epic or by existing code (D5) |
| **Area** | A part of the system in words, never a file. A task writes areas, and two tasks that write one area must be ordered or merged (D5, D12) |
| **Interface task** | The one task per plan of an epic that gives the signatures of the names others need: stand-ins that build, with no behaviour. Its id is `I@<epic>.<k>` (D11) |
| **Turn** | The order zaf gives two tasks that write one area and do not merge: the one with more tasks waiting on it goes first, written `Turn: after <node> on <area>` (D12) |
| **Kept wait** | A wait on another epic's name or on a filed task named `#<n>`, never optimised or lifted, written `Waits on:` (D13) |
| **Chain** | The number of layers of the graph, by longest path: how many tasks run one after another at the least (D15) |
| **Width** | The size of a layer: how many tasks can run side by side. Layers narrower than the lanes are the narrow ones (D15) |
| **Critical path** | The heaviest chain of waits, weighed by size, named node by node with its length; every tie goes to the lower id (D15) |
| **Plan record** | The comment zaf posts on the epic before it files: the whole plan as written, its number k, the dropped tickets and the design's hash (D17) |
| **Filing mark** | The comment zaf posts after it files and reads the epic back: the record's number and the graph's hash. A record with no mark is a half-filed plan (D17) |
| **Re-plan** | Another `plan file` on a planned epic. It only adds: a filed ticket is fixed, never split, merged, lifted or rewritten, and a dropped one is closed as not planned (D29) |
| **Isolated mode** | zaf builds in a place of its own beside the team's checkout: a bare `store.git` cloned from it and zaf's clone `repo/`, with the board and the forge on disk. Nothing reaches the team's remote; the built release is delivered into the checkout as one branch. It is the `[isolated]` section, made by `zaf setup --isolated` (0.6.1 D1, D2, D7) |
| **Board on disk** | The board of `[board] kind = "local"`: a folder per ticket under `<state>/board/`, each change a numbered file made once, and the ticket's state those files replayed in order (0.6.1 D4) |
| **Local forge** | The forge of `[forge] kind = "local"`: pull requests are records under `<state>/forge/` over `store.git`, and a merge squashes in the store, moving the base only if nobody moved it first (0.6.1 D5) |
| **Local CI** | The gate runs the tick starts, with no model, at a local pull request's head and at the integration branch's head after each merge, each in a CI checkout and recorded once per commit (0.6.1 D6) |
| **Broker** | The scheduler serving zaf's tools on `<state>/broker/broker.sock` while it runs, in a folder that holds the socket alone and that the container mounts read-only (0.6.3 D73). An instance calls through it with its launch key and holds no token; with no broker answering, its launch is refused (0.6.1 D10) |
| **Stopped build** | The build after `zaf spawn stop` with no task: the mark `<state>/build.stopped` is written and every run and the scheduler are ended. While the mark is there nothing starts and no tick runs; `zaf spawn start` removes it (0.6.1 D14; `tests/spawn_stop_build.rs`) |
| **zaf clean** | Ends the processes with no terminal under a merged or dropped task's workspace, then drops the workspace; the slice record stays. The epic sweep runs it for a done epic's tasks (0.6.1 D15; `app/clean/tests.rs`) |
| **Bookkeeper** | The role that rules a version's questions while its build runs, switched on per project with `[bookkeeper] enabled`. One fresh instance per batch, holding no slot; it rules or escalates each question through `zaf bookkeeper file` and keeps nothing between batches (0.6.2 D1) |
| **Batch** | The questions one Bookkeeper takes: every waiting one, oldest first. It is due once the oldest has waited `longest_wait_minutes`, or once `start_at` wait and the newest has waited `quiet_seconds`; never while a Bookkeeper runs (0.6.2 D2) |
| **Answer set** | The Bookkeeper's output, not the keeper's answer: TOML on stdin to `zaf bookkeeper file`, one `[[entry]]` per question that either rules or escalates. zaf checks it whole and files all of it or none (0.6.2 D6) |
| **Failed Bookkeeper** | Its newest ended run filed nothing, a launch that never started a model included, and no resume is newer. It is treated as off: no batch starts and the version's questions wait on the Engineer. Worked out from the run folders, never stored (0.6.3 D10) |
| **Escalation** | A question sent on to the Engineer, by the Bookkeeper or by zaf: a comment holding who escalated, why, the recommended answer and what it rests on, then the label `escalated`. The question stays open until the Engineer rules it (0.6.2 D13) |
| **Strategy** | A named list of actions in `[strategies]`, which `[phases]` gives a task type and `[versions."<v>".phases]` may replace for one version. The pack carries `build` and `build-fast` (0.6.3 D60) |
| **Work** | The phase `work`: claim the task, open its slice, run the programmer and commit. It pushes nothing and opens no pull request (0.6.3 D61) |
| **Pretty** | The phase `pretty`: a model reviews the slice's diff against the project's page on how code is divided (`[pretty] page`), fixes what it finds, and its review is posted on the task. Its questions are escalated, never ruled by the Bookkeeper (0.6.3 D62, D63) |
| **Fast** | The phase `fast`, run only in a strategy that lists it: one measure with numbers before and after, no change of behaviour, and a review whose findings are tagged `[fast]` (0.6.3 D64) |
| **publish** | The phase with no model that pushes the slice and opens its pull request with `slice-pr`. `pretty` and `fast` come before it, so CI runs on their fixes (0.6.3 D61) |
| **Gate pass** | The record that a tree passed, under a digest of what the run depended on, in `<state>/cache/gate-passes.jsonl`. Only passes are recorded, and a pass of zaf's gate (`gate`) and of the forge's checks (`forge`) never stand for each other (0.6.3 D76 to D78) |
| **zaf's login** | zaf's own model token, saved by the Engineer with `zaf login save` and kept by the `login` action, by default in `<zaf home>/login/token`. Only the launcher hands it on, in the runner's environment (0.6.3 D56, D57) |
| **Understanding** | The first of a release's five stages, before objectives: an open interview whose record is `understanding.md`, with four sections (What I understood, Paths suggested, Deliverables, Changes). zaf starts no objectives, nor a small release's `scope.md`, until it is signed; a folder whose objectives are already signed reads as before (0.6.4 D1, D3, D8) |
| **Deliverable** | What the Engineer wants from a release, in their own words, one line of the Understanding's Deliverables section; each objective names the Deliverables it serves. Not the `deliver` action, which pushes an isolated build's integration branch to the checkout (0.6.4 D8, D10, Q5) |
| **DL<n>** | A Deliverable's id, `DL1`, `DL2`…, written `- **DL<n>.** <words>`. Never reused or renumbered: a dropped one keeps its line, marked "(dropped)". Not the design's `D<n>` decisions (0.6.4 D8, Q5) |
| **Flag line** | `Unclear: DL<n>: <why>` at the start of a line in `objectives.md` or `design.md`: a later phase saying a Deliverable is unclear. zaf shows it with the way on, reopening Understanding on that Deliverable, and will not sign a document that holds one. It only flags (0.6.4 D13, Q2) |
| **Stale document** | Objectives signed before the Understanding was, or a design signed before the objectives were, in a folder with a signed Understanding: due again, asked to be signed again even if unchanged, and refused by `spawn start`. Worked out from the signed times, never stored (0.6.4 D14, Q1) |
| **Active** | A version's state while it is neither released nor archived by the Engineer: all its epics show, finished ones too, its phase is read, work may start and it may ask the Engineer things. Found on each read, never stored (0.6.5 D27, D28) |
| **Archived** | A version's final state: archived by its release, or by the Engineer from one of its epics, which writes an entry in `.teams/releases/versions.toml`. It shows only with the `h` switch, starts nothing, asks nothing and is due nothing; its pull requests, branches and epics stay as they are. A released version is archived with no entry, so every version released before 0.6.5 is archived (0.6.5 D27, D29, D34 to D36) |
| **Current version** | The current release (0.6.6 D15, D16), the one the chair shows first: the one the Engineer made current, its key kept in `<state>/current-version`; with none kept, or that one gone or archived, the first active release in the one order (before 0.6.6, the lowest active version). `c` ("Show only current version") narrows the chair's Epics pane to it, and selecting changes nothing that runs (0.6.5 D30, D31) |
| **Behaviour wait** | A wait of the kind behaviour, written `Needs behaviour:` in a ticket: on the ticket that implements the name or, when the name was never lifted, the one that provides it; never on the interface ticket, which is a stand-in. The other kinds are name and turn, and the text of a name no longer decides its kind (0.6.5 D10 to D13, Q4) |
| **Ready to Sign** | The line "Ready to Sign: <version> (n epics)" in the chair's Waiting on You, for each active version with at least one unsigned epic. One yes in the question box signs each of them, one after the other, only as they read when the box asked; the version stores no signature of its own (0.6.5 D49, D50) |
| **Key** | What zaf stores a release under, and never changes: its ID for a release made from 0.6.6 on, its number for one numbered before labels. Its folder, its epics' `Release:` line and `ZAF_RELEASE` use it (0.6.6 D1, D3, D5) |
| **ID** | A release's key from 0.6.6 on: a UUIDv7 in its lowercase 36-character form, whose first bits are the time the release was made (0.6.6 D2) |
| **Label** | The name you read and may change, kept in `release.toml`: 1 to 48 characters, a letter first, unique among the releases. New Release is the placeholder `zaf release new` gives, and a rename to it is refused (0.6.6 D6, D35) |
| **Number** | `x.y.z`, given once when all a release's epics are signed, kept in `release.toml`, or for a release numbered before labels its folder's name, never changed. Branches, tags and `ZAF_VERSION` are named by it, and nothing builds without it (0.6.6 D7, D17 to D22, D26) |
| **Selected** | A release whose open epics are all signed. Read on each call, never stored; it is when the release is offered its number (0.6.6 D17) |

## Relationship words

How the nodes of a plan relate. These are zaf's and fixed, not per release (D5).

| Word | Meaning |
|---|---|
| **needs** | An order: a node needs a name, and waits for the node that provides it. The planner writes `Needs`, never an edge |
| **implements** | A node builds the body of a name whose signature an interface task gave. For the graph it reads as a need of that name |
| **turn** | An order between two nodes that write one area, kept when they do not merge (see **Turn**) |
| **waits on** | A kept wait: the ticket waits on another epic's name or on a filed task `#<n>` (see **Kept wait**) |

## Observations

- [definition] A plan is read as a graph: nodes are tasks, and needs, implements, turn and waits on are how they relate #plan #node
- [definition] A ticket is the unit of work and a phase is one step of it #ticket #phase
- [definition] A tick is the next snapshot of the program, not an amount of time #tick
- [naming] "Ticket and Phase" was ruled on 2026-11-12; the code still says "task" for a ticket and "phase" for a step #naming
- [definition] A check is anything that runs outside zaf's slots, such as CI or a review #check

## Relations

- part_of [[zaf overview]]
- used_by [[The scheduler]]
