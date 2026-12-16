---
signed: 2026-12-14T23:00:48Z
hash: 5d0cdf0e9431937905f11ad803caa3e46d5aff4cd6aa7347d2b225de3d29e775
---
# Release 0.6.5 design: the fixes

2026-12-14 · Written by Claude (the Designer) from the signed `objectives.md` and zaf's released code, 0.6.4 (`main` 8de04a72) · **Draft until the Engineer signs it.**

## Summary

**What changes, by objective.**

- **O1, one project, fast.** `zaf` opens the folder you are in and nothing else; the tabs go. It draws the epics it last knew at once, with their age, then refreshes by itself. While nothing is known it says it is loading, and when a read fails it says why and keeps what it had.
- **O2, the version decides.** A version is active or archived. The chair shows every epic of the active ones, finished ones too, and has one switch for the archived and one for "Show only current version". A release archives its version. You archive one from any of its epics, after a question that lists what stops.
- **O3, planning sessions cannot change the project.** The whole session runs in a box where everything is read-only, except this version's release papers, Claude's own folder and a `/tmp` of its own. The keys for a push and for the board are not in the box, and neither is zaf's state. zaf's own tools answer from outside it, and only let it read, file epics, correct an unsigned one and end the session. On a Mac there is no box yet: the session opens and says so (Q11).
- **O4, no silence.** Starting a build shows each step, and names the failing test. No planning before the signed papers are on the branch. A re-plan gets your note. A task waits for the real work, not for its stand-in. The chair says when nothing can move, and why, and whether the scheduler was stopped or died. The 26 leftovers of 0.6.4's review are fixed, one struck out.
- **O5, no chance failures.** I found the cause of all three named tests, and neither cause is a slow machine (below). A test that passes only on a retry now fails the CI.
- **O6, updating works.** The pack step updates an installed pack instead of installing over it, and each hint names what clears its own warning.
- **O7, a question looks like one.** Every question zaf asks shows in one box in the middle of the screen, and nothing else reacts.
- **O8, sign a version.** "Ready to Sign: 0.6.6 (5 epics)" waits in Waiting on You. One yes signs each of its epics.

**Worth knowing: one of the test bugs is a bug in zaf.** Everything zaf's broker starts for an instance ignores the polite stop signal, because it inherits a block on it. So a gate, a build or a test run by an instance is always killed the hard way. It is why `end_stops_a_process_with_term` failed in every gate an instance ran.

**Fourteen epics,** filed unsigned as #2700 to #2713. The first three (the build start #2700, the re-plan's note #2701, the behaviour wait #2702) land first; you sign those three, zaf is updated from them, then you sign the rest.

**Your questions: eleven, all answered** on 2026-12-14 (Q1 to Q11). The calls I made alone are listed after them.

**A fresh reader then challenged this document.** It found two ways around the first box, a wrong section name in the papers check, and a build start that checked nothing the first time. All are corrected below.

<details>
<summary><b>Picture: a version's states</b></summary>

```
              ACTIVE                             ARCHIVED
 understanding ─▶ objectives ─▶ design ─▶ build ──release──▶ by its release
        └───────────────┬───────────────────┘
                        └───── you, from an epic ──────────▶ by you (final)

 shown            always                         only with the switch (h)
 may start work   yes                            no
 asks you things  yes                            no
```

</details>

<details>
<summary><b>Picture: a planning session in its box</b></summary>

```
 ┌────────── the box (Claude, its helpers, its shell) ─────────┐
 │ everything: read-only   .teams/releases/0.6.6/: writable    │
 │ ~/.claude, own /tmp: writable   keys, zaf's state: not there│
 └───────────────────────────┬─────────────────────────────────┘
                             │ zaf's tools, over a socket
                             ▼
        zaf, outside the box: reads · epic file · begin ready
```

</details>

<details>
<summary><b>Picture: a build's start</b></summary>

```
 b / zaf spawn start ──▶ the scheduler's own process, at once
                              │ writes each step
     opening the branch ─▶ checking the base ─▶ papers on it ─▶ up
                                  │ red                         │
                                  ▼                             ▼
                       refused, names the test      planning may start
```

</details>

## Questions for the Engineer

Each question gives its options, Claude's pick first, then Claude's answer, then yours.

**Q1. How is a planning session locked? (a one-way door: what a planning session may write or run)** Your notes: "the tools are denied, not discouraged."

- (a) **(Recommended)** The whole session runs in a box (`bubblewrap`, already on this machine). Everything is read-only in it, except this version's release folder, Claude's own folder and a `/tmp` of its own; the push and board keys and zaf's state are hidden; zaf's tools answer from outside and allow only reading, filing this version's epics and ending the session. Without `bubblewrap` on Linux, zaf does not open the session and says what to install. A Mac has no `bubblewrap`: Q11.
- (b) Only Claude Code's own rules: edits and shell writes denied by pattern.
- (c) Claude Code's own shell sandbox, plus rules for its edit tools.
- (d) Anthropic's sandbox runtime (`@anthropic-ai/sandbox-runtime`), which wraps all of Claude Code, on Linux and on a Mac. Found by the fresh reader after you answered; it was offered to you in Q11.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). SOLID's interface segregation decides it, applied to a session: it gets only what its work needs. I tried it here: in the box, a file edit, a shell write and a commit were each refused, and the release folder and `~/.claude` took writes. (b) cannot do it: Claude Code's page says a shell rule "isn't a security boundary around the program", and that "an allow rule can't carve an exception out of a deny rule", so the release folder could not be let through. (c) covers the shell only; edits and tools stay outside it. (d) is "a beta research preview" whose settings may change; it denies the network but for sites listed one by one, which hurts research, and on Linux it cannot let one socket through by its path. The price of (a): no `git fetch` inside, so zaf fetches before it opens the session; nothing in the project can be built in place; and other tools of yours that write in your home outside `~/.claude` (basic-memory's notes, npm's cache) are refused there.

**Engineer:** (a), 2026-12-14.

**Q2. Where does zaf keep that you archived a version? (a one-way door: stored data)** A released version needs no mark: its tag says so.

- (a) **(Recommended)** In the project, in one small file beside the release folders: `.teams/releases/versions.toml`, one entry per version you archived, with its state and the time. It sits outside each version's own folder, so a planning session cannot write it.
- (b) On the board, as a label on each of the version's epics.
- (c) In zaf's own state on this machine (`.zaf/`).

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Open/closed decides it: a new state later is a new word in this file, and no board adapter changes. It is also where zaf already keeps what you decided about a version, its signed papers. With (b), each board (Forgejo, GitHub, Jira later) needs its own form, and an epic added later would miss the label. With (c), another machine would never know. With (a) it knows once the file is committed: the next version's papers carry it to that version's branch, and its release to the main branch (D29).

**Engineer:** (a), 2026-12-14.

**Q3. How do you archive from an epic?** Enter on an epic opens it to read, today.

- (a) **(Recommended)** `A` on the epic, in the list or while reading it, and "archive <version>" in the command palette. The question that follows says which version and what stops.
- (b) Enter on an epic opens a small menu: read, sign, archive.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). No principle decides this. Reading an epic is what you do most, and (b) adds a keypress to it. `A` is free, and the chair's other controls are capitals too (`B`, `V`, `S`).

**Engineer:** (a), 2026-12-14.

**Q4. What is a wait on another task's real work, in a plan already filed? (a one-way door: stored data; #2659)** A plan's waits get three kinds: on a name, on a behaviour, and on a turn. A behaviour wait is on the ticket that does the work, everywhere zaf reads the plan. The question is what happens to the fingerprint (the hash) that zaf stored for each filed epic.

- (a) **(Recommended)** The fingerprint keeps its form. It already covers every ticket's text, and the behaviour wait is a line of that text, so nothing is lost. Every filed epic still verifies, with nothing rewritten. The price: the fingerprint also lists the plan's waits, so zaf goes on working them out the 0.6.4 way beside the real ones, for that list alone.
- (b) A new form with a version number on it; old ones are checked by the old rule, for as long as zaf lives.
- (c) zaf rewrites the stored fingerprint of every open epic once.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Open/closed decides it: the new kind is added and what is stored does not change. The last attempt (PR #2649) failed partly because it moved the fingerprint. Both (a) and (b) keep the old reading in the code; (a) keeps one form of fingerprint, (b) two.

**Engineer:** (a), 2026-12-14. (The price was added to the text after the answer.)

**Q5. What does `zaf status --json` say of versions? (a one-way door: a published contract)** The objectives keep the browser page out, and name this output as a contract.

- (a) **(Recommended)** One new list, `versions`: each with its number, its state (`active` or `archived`), what archived it, and the phase due. Nothing that is there today changes.
- (b) Nothing: only the chair knows about versions.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). No principle decides this. Claude reads `zaf status` in your sessions; with (b), it would go on offering work on a version you archived.

**Engineer:** (a), 2026-12-14.

**Q6. How is a version signed? (a one-way door: a permission)**

- (a) **(Recommended)** In the chair only. One yes signs each unsigned epic of the version, one after the other, with the same check as today: never from an instance, and each signature is the epic's own. zaf signs each epic only as it read when the box asked: one that changed meanwhile is left out and named. The box lists titles, so reading an epic first is yours to do. In a terminal, epics are still signed one by one.
- (b) The same, and also `zaf epic sign --version <v>` in a terminal.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). No principle decides this. O8 is about the chair, and each new way to sign is one more to guard.

**Engineer:** (a), 2026-12-14.

**Q7. An instance can write in the folder its brief is in. How is it closed? (a one-way door: a security boundary; #2696)** Checked in the code: the folder is granted with `--add-dir`, and zaf's profiles accept edits by default, so "may read" is "may write" for every role that can edit. An instance could change the brief that says what it was told to do.

- (a) **(Recommended)** Deny edits to the briefs' folder, and shell commands that name it, in every profile zaf makes. Reading with Claude's read tool stays. A script or a gate command that opens the file itself is still not covered; the real wall for that is the container, which waits for a later release.
- (b) Put every instance in the same box as Q1 now.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Interface segregation decides the rule: a reader gets reading only. (b) is the better wall, but it changes how every build runs, and this is the release that should calm builds down. Q1's box is made so that instances can use it later.

**Engineer:** (a), 2026-12-14.

**Q8. Does the CI still retry a failed test?** Today it retries twice and lets a late pass through, so a chance failure is invisible.

- (a) **(Recommended)** It retries, and a test that passes only on a retry fails the CI, named as a chance failure. Everywhere: on a task's pull request and on the release.
- (b) Only your two runs at the release are that strict; a task's pull request passes as today.
- (c) No retries at all.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). No principle decides this. The retry is kept for what it tells: failed every time means the code, passed later means chance. With (b), a chance failure stays hidden until the release. The price: a chance failure holds one task until it is fixed at its cause. `cargo-nextest` has a setting for exactly this (`flaky-result = "fail"`, since 0.9.131).

**Engineer:** (a), 2026-12-14.

**Q9. May a planning session correct an epic it filed? (a one-way door: what a planning session may write)** 0.6.3's 14 epics had to be corrected before you signed them, and the box hides the board's key.

- (a) **(Recommended)** Yes, while the epic is unsigned and of the session's own version. `zaf epic file` gains `--replace <id>`.
- (b) No, filing only. A wrong epic is corrected from another session.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). No principle decides this. An unsigned epic starts nothing, and you read it before you sign.

**Engineer:** (a), 2026-12-14.

**Q10. What counts as released in a project that names no tag?** zaf knows a release by its tag, `[release] tag` in the manifest. Only ways sets it, so elsewhere a released version would stay active.

- (a) **(Recommended)** There, a version is released once the pull request from its branch to the main branch is merged.
- (b) Only a tag, as today; the doctor says when a project names none, and setup writes one in new projects.

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Single responsibility: one place still answers "is it released", so everything that asks gets the same answer, and nothing has to be set up.

**Engineer:** (a), 2026-12-14.

**Q11. What does a planning session do on a Mac? (a one-way door: a security boundary)** The box of Q1 is Linux's.

- (a) **(Recommended)** It opens with zaf's tools limited as in Q1, and says that the files are not locked. O3 is not met on a Mac in 0.6.5.
- (b) It refuses to open, until a Mac lock is built.
- (c) A Mac lock is built now too, on macOS's own sandbox.
- (d) Anthropic's sandbox runtime on both systems (Q1 (d)).

**Claude's answer (2026-12-14; the Engineer adjusts):** (a). Dependency inversion: the lock is a port, so a Mac one joins later without touching the rest. Nothing here can try a Mac.

**Engineer:** (a), 2026-12-14.

## Calls Claude made

Each is a decision below. Say which to change.

1. **More than one question waiting** (D46): one at a time, the oldest first, with "1 of 3" on the box. One that is no longer true (signed elsewhere) leaves by itself.
2. **Which questions come up by themselves** (D47): signing the papers when a session ends, and signing the version's epics once its design is signed. All others answer a key of yours.
3. **Ctrl-C on a question dismisses it** (D45). Today it closes the chair.
4. **Signing no longer waits 5 seconds for an undo** (D51). The box's yes replaces it.
5. **Nothing is signed, ruled, started or archived on the last-known screen** (D25). Those keys wait for the first fresh read, and say so, so you never act on an old state.
6. **The current version until you pick one** (D31): the lowest active version. `V` lists the active ones, and still takes a new number typed.
7. **Archiving is the chair's alone** (D35): there is no verb and no tool for it. The file is a plain one, as your signed papers are, so a session with no box could still edit it.
8. **The switches are not remembered** (D30): both are off when the chair opens.
9. **Every start of a build runs on its own** (D17), also from `zaf begin` and `zaf epic sign`, which today turn your terminal into the scheduler. The browser page's own start stays as it is (out of scope), with the same refusals.
10. **How chance failures are found beyond the named ones** (D43): by the strict CI of Q8 and your two runs, with no hunt through the 5,196 tests.
11. **A base check that could not run refuses the start, and says why** (D1). Today it lets the build through in silence.

## Goals and non-goals

| Objective | Met by | Epics |
|---|---|---|
| O1 one project, fast | D23 to D26 | E6 |
| O2 the version decides | D27 to D36 | E7, E8 |
| O3 planning sessions are locked | D37 to D41 | E9 |
| O4 no silence | D1 to D22 | E1, E2, E3, E4, E5 |
| O5 no chance failures | D42 to D44 | E10 |
| O6 updating works | D52 to D54 | E11 |
| O7 a question looks like one | D45 to D48 | E12 |
| O8 sign a version | D49 to D51 | E13 |

Out of scope, as the objectives list it: the rounds, DL10 and DL11, the browser page, bringing an archived version back, Dapple, #1316, #1848, #1302, #1303, `zaf/BUGS.md`, and the last update run by 0.6.4.

<details>
<summary><b>The objectives' questions and one-way doors, and where each is answered</b></summary>

| Question for the design | Answered by |
|---|---|
| How a version's states are modelled, expecting growth | D27, D28 |
| Which key or click archives a version | Q3; D35 |
| How the planning sessions are locked | Q1, Q9, Q11; D37 to D41 |
| What a behaviour wait is in the plan's graph | Q4; D10 to D13 |
| What the modal shows when more than one question waits | Call 1; D46 |
| How chance failures are found, and whether the CI retries | Q8; D43, D44 |
| How the chair's rule on versions stays out of the hub page | D32 |

| One-way door | Decided by |
|---|---|
| What a planning session may write or run (S6) | Q1, Q9, Q11 |
| The state of a version (S3, S5) | Q2, Q10; D27 to D29 |
| What `zaf status --json` says of a version (S3, S4) | Q5; D33 |
| Signing a version's epics as a group (S13) | Q6; D50 |
| What a wait is in a filed plan (S7) | Q4; D13 |
| Whether a readable folder can be written to (S9) | Q7; D19 |

</details>

<details>
<summary><b>Decisions D1 to D54</b> (the design itself)</summary>

Paths are under `zaf/src/` unless they say otherwise, read at `main` 8de04a72.

### O4: the build start (E1, #2573)

**D1. One start, on its own.** `b` and `zaf spawn start` both launch the scheduler's process at once, and the branch, the base check and the papers run inside it, in that order. The branch comes first because on a version's first start there is none yet, and today the check then finds nothing to test and lets the build through (`app/check/base.rs:85`, `cli/spawn_start.rs:104`). A check that could not run refuses the start and says why. Today the chair runs the base check on a thread of its own, so quitting the chair ends the start; and it watches the new process for 1.5 seconds only (`SETTLE`, `cli/chair/build/machine.rs:40`), so a start that fails later has already been called "started".

**D2. The start writes down where it is.** One record, `<state>/start.json`, written whole at each step: the version, the process, the step (opening the branch, checking the base, putting the papers on it, up) and, when refused, why. The chair's Now pane and `zaf status` read it. `zaf spawn start` waits on it and prints each step. A record whose process is gone, with no end written, reads as "the start died while <step>".

**D3. A refusal names the failing test.** A pure reader takes the failing tests' names from the gate's output (`cargo test` and `nextest` forms). With none recognised, the refusal quotes the output's last lines. Either way it gives the output's file. Today `check_base` drops the output (`app/check/base.rs:34`).

**D4. A build stopped by hand can be started from the chair.** `b` says it was stopped and when, and a yes lifts the mark, as `zaf spawn start` does. Today `b` passes the gate and then starts nothing, because only `zaf spawn start` lifts it (likely what ci-0007 showed).

**D5. Planning waits for the signed papers on the branch.** Before a planning launch, zaf compares the version's signed papers with the same files at its integration branch. While they differ or are missing, the epic is not launched, and it says so. The same check decides when the branch is opened and the papers are put on it: at every tick that finds them missing, not only at a start that found no old lock line. That covers a start that died half-way, another version's scheduler, and papers signed again during a build. A project with `[isolated]` puts no papers on its branch, so there the check is off. (The old `[isolation]` section, which ways still has, does nothing and does not turn it off.)

**D6. A held epic says what its planner said.** The hold carries the last message of the planner's run, so `zaf status`, the hub and the chair show it. In the chair, Enter on that line opens the run's report. Today the cause is only in `report.md`.

**D7. An epic the board will not close says so once.** Forgejo answers 412, "it still has open dependencies" (320 times in this project's logs, for #1). zaf reads the epic's open dependencies first, does not ask while one is open, and shows one problem that names it.

### O4: the re-plan's note (E2, #2667)

**D8. The launch reads the mark.** A planning launch that comes from `zaf plan again <epic> <note>` ends its brief with that note. `launch_context` (`cli/spawn.rs:1479`) sets it to nothing for every launch today.

**D9. The verb's help says** that a ruling of yours asks for no re-plan by itself; only a Bookkeeper's ruling with a `Re-plan scope:` line does. #2667 asks for exactly this.

### O4: the behaviour wait (E3, #2659)

**D10. A wait has a kind:** on a name, on a behaviour, or on a turn. Today the kind is guessed from the text of the name (`turn:` in front of it), and a behaviour wait has none, so it is lost. The name keeps its text, `turn:` included, since the thinning orders by it and the fingerprint prints it.

**D11. What a behaviour wait is on.** The ticket that implements the name; when none does, because the name was never lifted into an interface, the one that provides it. Never the interface ticket, which is a stand-in. A ticket already done is code, and makes no wait, as today.

**D12. The same reading in all four places, and between epics:**

| Where | What it does with a behaviour wait |
|---|---|
| The read (`domain/plan/read.rs`) | takes it from the implementing ticket, for waits inside the epic and for `Waits on:` lines to another epic |
| The wait rule (`domain/plan/shape.rs`) | accepts it from an implementing or providing ticket; refuses it from an interface ticket |
| The re-run of the optimiser (same file, `optimise/derive.rs`) | hands the implementer over as the implementer, so a name keeps one provider |
| The fingerprint | a list of its own, read the 0.6.4 way (D13) |

**D13. The fingerprint keeps its form (Q4).** It prints the plan's waits after thinning, and a new behaviour wait can make an old one unneeded. So the read keeps a second list: the waits as 0.6.4 read and thinned them, for the fingerprint alone. Nothing else may read it. Epics filed by 0.6.4 and before still verify, and their challenges still count (`Epic::challenged` compares the same hash).

**D14. Two fixtures and the reference.** A lifted name with a behaviour need, inside one epic and across two, join the 29 fixtures of the plan graph. The Python reference learns the same rule, and both run them. `plan verify` is also run on the live epics before the merge, since that is where PR #2649 broke.

### O4: a build that stops (E4, #1849)

**D15. "Nothing can move", with the reasons.** One pure function says whether a build that should move cannot, and gives each cause with its way out: an open question, a held epic, a task waiting on either, a login that failed, the budget, papers not on the branch, no scheduler. The chair shows it at the top, and `zaf status` prints the same. It is false when there is nothing to build; today it is true for a board with no epics (`app/status.rs:830`).

**D16. The scheduler's end is written down.** On each end it writes why in its lock file: stopped by hand, asked to end, its terminal closed, the version built, the version archived. A line with no end and a dead process reads "died", with the time of the last tick and the last line of its log. The chair and `zaf status` say which. Today both cases read "no scheduler runs".

**D17. Every start is on its own.** `zaf begin` and `zaf epic sign` start the build as D1 does, instead of becoming the scheduler in your terminal (`cli/epic.rs:76`, `cli/begin.rs:831`), where closing the terminal kills it. `zaf spawn --watch` typed by hand stays in its terminal; closing that terminal ends it cleanly, and D16 says so.

The scheduler seen dying with the chair in 0.6.3 is not proven. These are its likely causes, in order: it died in its start, unseen (D1, D2); it never started, because the chair was quit during the base check (D1); it ran in a terminal that was closed (D17).

### O4: what the 0.6.4 review left (E5, #2696)

**D18. Older release folders read as before.** In a folder with no `understanding.md`, whose objectives were signed once, an edit or a broken signature block makes the objectives due again, with the broken line named. "Signed once" means the block holds a `signed:` or a `hash:` line, so a new draft with a header of its own still starts at Understanding.

**D19. The briefs' folder is read-only (Q7):** an edit rule, and a shell rule for commands that name the folder, as zaf's other guarded paths have (`boundary_rules`, `app/profile/mod.rs:971`), in every profile zaf makes. Every role in the manifests here uses one of those. Profiles are then out of date once, and `zaf profile init` renews them, as at each release.

**D20. Each item, fixed or struck out:**

| Item | What happens |
|---|---|
| Older folders, edited or broken objectives | fixed (D18) |
| Enter on a flagged Deliverable runs the phase due | fixed: it reopens Understanding on that Deliverable |
| The backtick check reads one line at a time | fixed: it reads the whole section |
| `DL01` and `DL1` are two ids | fixed: `DL01` is refused, "write DL1" |
| `- Unclear: DL3:` is not a flag | fixed: a bullet is allowed |
| `--phase` help misses Understanding | fixed |
| The chair says nothing after a reopen is signed | fixed: it says what is due next |
| A window's record holds a bare process number | fixed: number and start time, so a reused number is not taken for it; an old record still reads |
| `zaf begin` asks to sign a session closed half-way | fixed: only one that said it was ready |
| `zaf begin` ignores a session still running | fixed: it says so, and opens no second one |
| `zaf begin window` uses the current folder | fixed: it uses the project in the record |
| `$TERMINAL -e` is wrong for GNOME Terminal | fixed: each terminal's own form, as the fallback list has |
| Records never taken are never removed | fixed: removed after a day |
| Ready files stay behind | fixed: removed with their record |
| Two tests that prove little | fixed: both go through the real claim and a session zaf opened |
| Whether `--add-dir` allows writes | checked: it does; closed (D19) |
| The `objectives` action names a missing input | fixed: it uses the input it is given |
| A reopen's reach is every change ever made | fixed: only the changes after the objectives were signed |
| "Five slash commands", "26 standard actions", "four stages" | fixed (three places) |
| The actions page misses `objectives` and `understanding`; its `begin` row lists `window-open` | fixed (two places) |
| A comment says "(design)" | fixed |
| The pack's README says "(2.3.0)" | **struck out:** it is not there in 0.6.4 |

**D21. The session's lock file moves nothing.** Old window records still read: a record with no start time counts as running only while its process is a zaf.

**D22. A signature's next step is said.** After a reopen or a signature, the chair names what is due next in the same words as `zaf begin`.

### O1: one project, fast (E6)

**D23. One project.** `zaf` opens the project of the folder it is typed in. The tabs, their keys, the slower reads of hidden projects and the palette's "next tab" go. Outside a project, `zaf` says there is none here and how to make one. The list of the machine's projects stays for the browser page.

**D24. The last-known screen.** After each good read, zaf writes what the chair shows to `<state>/cache/chair.json`, whole, readable by you only, marked with its format and the project. At start the chair draws it at once, with its age. A file that does not read, or is of another format or project, is ignored and written again: a cache that heals itself, as your rule of 2026-11-19 asks.

**D25. On the last-known screen you can look, not act.** Moving and reading work. Signing, ruling, starting and archiving wait for the first fresh read, and the key says so. After it, a read that fails does not stop them, as today: each still checks the board itself.

**D26. Four things a read can be, in one place:** loading, last known (with its age), fresh, or failed (with why, and what it last knew). Every pane draws its sections from that, so a section reads "no epic is open" only when a fresh read found none. A failed read keeps the last good state. This is #2688's likely cause: today the reason reaches no pane, and an empty state replaces the good one.

### O2: the version decides what shows (E7)

**D27. One type for a version's state.** Active, or archived (by its release, or by you). Understanding, objectives and design stay what they are, the phase due, and are read only for an active version ("subphases of active").

**D28. Each state answers the same four questions:** is it shown, may work start, may it ask you things, is it final. The answers live in one table beside the type, and it is the only place that looks at which state it is; everything else asks the question. So a new state ("paused", "planned") is one new word and one new row, and the compiler refuses to build until the row is filled.

**D29. How the state is found, on each read:** released means archived by its release; else an entry in `versions.toml` (Q2) means what it says; else active. So every version released before 0.6.5 is archived with nothing to convert.

- **Released** is answered in one place, as today: the version's tag, or, in a project that names no tag, the merged pull request from its integration branch to the main branch (Q10). A merge does not undo, so zaf asks the forge once per version and keeps the answer in `<state>/cache/`. A tag made on another machine counts once this checkout has fetched it. With no tag, no forge, or one integration branch for all versions, zaf cannot tell: the doctor says so, and you archive by hand.
- **What cannot be read starts nothing.** A state word this zaf does not know, a `versions.toml` that does not parse, a forge or a version control that does not answer: the version reads as unknown, with the reason, and nothing starts for it. zaf does not write over a file it cannot read.
- **Who commits the file:** `papers-commit` takes it along with the next version's papers. Until then it lives in this checkout, as new papers do.

**D30. What the chair shows.** Every epic of the active versions, the finished ones too, each with its version, or "no version". `h` shows or hides the archived ones. `c` is "Show only current version", and wins over `h`. The list's title says the current version and what is hidden. Finished epics are closed on the board, so the board's read gains "the closed epics of these versions": their number, title and version only, with no comments or dependencies read, since a closed epic is done. On this board that is two more pages, 0.07 seconds each. The active versions' are read with every refresh, the archived ones' when `h` is first pressed. Enter reads one in full.

**D31. The current version** is the one you selected last, kept in `<state>/current-version`. `V` lists the active versions to pick from, and takes a new number typed, as today. `b` and `o` offer the current version first. Selecting changes nothing that runs.

**D32. The browser page does not change.** It is drawn from the same gathered state, so the new fields are left out of that page's data, as two fields already are (`#[serde(skip)]`), and the rule on what shows is applied only where the chair's own view is built (`app/chair/build.rs`).

**D33. `zaf status --json` gains `versions` (Q5).** Nothing else in it changes.

### O2: archiving a version (E8)

**D34. What archiving does, in this order:** writes the entry, so nothing new starts; stops each running instance, phase and local CI run of the version's epics, with the same steps as `zaf spawn stop`; frees their claims; and, when the scheduler builds that version, ends it. Pull requests, branches, workspaces and epics stay as they are. What could not be stopped is named.

**D35. From an epic, in the chair only (Q3, call 7).** `A` asks in the box: the version, its epics and how many are done, the tasks that run and will stop, the pull requests that stay open, the questions that leave Waiting on You, and "This is final". Enter means no; only `y` archives. On an epic with no version, or a version already archived, `A` says so and asks nothing.

**D36. An archived version starts nothing, anywhere.** The scheduler launches nothing for it and merges nothing of it; the Bookkeeper does not read its questions; `zaf spawn start`, `zaf begin` and the browser page's start refuse it by name, from the one check that every start makes; and it is due nothing, so it leaves every list of what is due. Its questions leave the chair's Waiting on You and stay open on the board.

### O3: the planning sessions' lock (E9)

**D37. zaf puts the session in the box, not the pack.** The lock wraps whatever action runs the phase, so a project's own `design` action is locked too. It is the same from the chair's window, its pane and `zaf begin`. `zaf do design` outside a phase is unchanged. Behind a port: `bubblewrap` is one adapter.

**D38. What is in the box.** Closed unless named:

| What | In the box |
|---|---|
| Everything: the project with its `.jj` and `.git`, your home, the system | read-only |
| This version's release folder | writable |
| Claude's own folder (`~/.claude`, `~/.claude.json`) | writable: its memory, its transcripts, your Patreon ideas. Its settings file and its plugins stay read-only, since both run later outside a box |
| `/tmp` | the session's own, gone when it ends |
| zaf's state, the project's (`.zaf`) and the home's (`~/.zaf`) | hidden, except the logs and the session's own socket. The hub's socket hands its control key to any program of yours, and a running instance's record holds that instance's key; with either, a session could start a build or rule on a question |
| Push and board keys (`~/.ssh`, `~/.netrc`, `~/.config/forgejo`, `~/.config/gh`, `~/.config/zaf`, the key agent, the tokens in the environment, and any key file zaf's settings name) | hidden. A read-only project does not stop a push: I tried, and the push went through |
| The desktop's session folder (`/run/user/<id>`) | hidden, since a program started through it (`systemd-run`) wrote into the read-only project. Only the display's socket stays, for pasting |
| Other programs | not visible |

**D39. zaf's tools answer from outside.** The process that opened the session serves them to it over a socket with a key of its own, on the wire the broker already speaks, so `zaf mcp` inside the box forwards each call. A `zaf` typed in the session's shell goes the same way, the `zaf doctor` that runs when a session opens included; today it would miss the board's key. Allowed by name:

- the verbs that only read;
- `epic file` for this session's version, and `epic file --replace <id>` for an unsigned epic of that version (Q9); a signed or closed one is refused;
- `begin ready`.

Everything else is refused with one sentence, including any verb added later. The hub also refuses its control key to a program that has a planning session above it, as it does for an instance, which holds on a Mac too.

**D40. zaf fetches first.** The project is fetched before the box closes. The phase's opening prompt names the commit to read, says what is refused, and says how to read history in a read-only project (`jj --ignore-working-copy`, since plain `jj log` wants to write), so a session does not work against its lock.

**D41. Where there is no box.** On Linux without `bubblewrap`, the session is not opened, and zaf says what to install (Q1). On a Mac it opens, with D39's limits, and the chair says that the files are not locked (Q11). `zaf doctor` has a row for it.

### O5: no chance failures (E10)

**D42. The two causes, each fixed where it is:**

| Test | Cause | Fix |
|---|---|---|
| `end_stops_a_process_with_term` (#2467) | The scheduler blocks the stop signal in its broker's threads, and every program they start inherits that block. A comment in `adapters/process.rs:313` says it does not. | A program zaf starts always begins with no signal blocked. This also lets `zaf spawn stop` end an instance's gate politely. |
| The two `spawn_watch` tests (#223) | Both send Ctrl-C's signal. A shell that starts `&` jobs makes them ignore it, and zaf keeps ignoring it, on purpose. Four runs at once were started that way. | The tests start their scheduler with that signal at its default. zaf does not change. |

**D43. Chance failures beyond these** are found by the strict CI (D44) and your two runs on the same code, and each is fixed at its cause.

**D44. A pass on a retry fails the CI (Q8),** with the retries kept and the runner's version pinned.

### O7: a question looks like one (E12)

**D45. One box for every question zaf asks.** In the middle, over everything: a title, what it is about, what it will do, and the keys. It takes every key and click; Esc and Ctrl-C dismiss it. It holds what the status line asks today: signing papers, starting and stopping a build, stopping a task, picking a version, the slots, the Bookkeeper, leaving a session, quitting. Signing epics joins them; today `s` asks nothing. The status line keeps only results. A task's question stays in Waiting on You.

**D46. One at a time (call 1).** The oldest first, "1 of 3". A question that is no longer true leaves by itself.

**D47. Which come up by themselves (call 2).** Two: the papers after a session ends, and the version's epics after its design is signed. One you dismissed does not come up again by itself until the chair is opened again; it stays in Waiting on You.

**D48. A key typed before the box answers nothing.** Whatever was typed before the box was drawn is dropped, and a box that came up by itself also ignores keys for a moment, as the sign question already does (`hush`, `cli/chair/model/phase.rs`).

### O8: signing a version (E13)

**D49. "Ready to Sign: <version> (n epics)"** is one line in Waiting on You, for each active version with at least one unsigned epic. An epic with no version keeps a line of its own. The browser page keeps its line per epic.

**D50. One yes signs each (Q6).** The box lists the epics by title. zaf signs them one by one with today's check, and only if the text is still the one it had read when the box asked; a changed one is left out and named, and so is one the board refused. The version stores no signature. `s` on one epic signs that one.

**D51. A signature counts at once (call 4).** It asks for a tick straight away, as today, without the 5-second undo.

### O6: updating (E11)

**D52. The pack step updates what is installed.** With `[pack] tag`, zaf reads the installed version first; when it is another one, it refreshes the marketplace and updates the pack, and when that still does not give the version asked for, it removes the pack and installs it. Today it installs over it, which does nothing, then fails on the version. The end result is read, never assumed.

**D53. A pack step that failed is run again.** The manifest's tag is raised only once the new pack is in. Today it is raised first, so the next `zaf update` says "up to date".

**D54. Each hint names what clears its own warning.** Of the 25 hints that the update and the doctor print, 11 can leave their warning in place; each is corrected, and a test applies the hint and reads that the warning is gone. #2699's says that the project keeps its own copy of the action, and to compare it and either port it or delete it.

### Modules

| Id | Where | What it owns | New or changed |
|---|---|---|---|
| M1 | `app/spawn/start_record.rs` (new), `app/spawn/scheduler.rs`, `app/build.rs`, `cli/spawn_start.rs`, `cli/scheduler.rs`, `cli/chair/build/machine.rs` | the start: one road, its steps, its refusal (D1 to D4, D17) | new, changed |
| M2 | `domain/failing_tests.rs` (new), `app/check/base.rs` | the failing tests' names (D3) | new, changed |
| M3 | `app/spawn/papers.rs` (new), `app/spawn/tick.rs`, `ports/vcs.rs` and its adapters | papers on the branch (D5) | new, changed |
| M4 | `domain/spawn/hold.rs`, `app/spawn/mod.rs`, `app/status.rs` | what a held epic says; an epic the board will not close (D6, D7) | changed |
| M5 | `cli/spawn.rs`, `app/spawn/replans.rs` | the re-plan's note (D8, D9) | changed |
| M6 | `domain/plan.rs`, `domain/plan/{read,shape}.rs`, `domain/plan/optimise/{derive,lift,thin}.rs`, the fixtures and the reference | the kinds of wait (D10 to D14) | changed |
| M7 | `app/status/stuck.rs`, `app/schedule/lock.rs` | why nothing moves; the scheduler's end (D15, D16) | changed |
| M8 | `app/release.rs`, `domain/document_signature.rs`, `domain/deliverables.rs`, `app/begin/window.rs`, `cli/begin.rs`, `cli/chair/session/`, the pack | the leftovers (D18 to D22) | changed |
| M9 | `cli/chair.rs`, `cli/chair/{source,run,model}.rs`, `app/chair/{load,snapshot}.rs` (new) | one project, the last-known screen, the four reads (D23 to D26) | new, changed |
| M10 | `domain/version_state.rs` (new), `app/versions.rs` (new), `app/release.rs`, `ports/{board,forge}.rs` and their adapters, the pack's `papers-commit` | a version's state, its table, where it is found, what is released, the closed epics (D27 to D31, D33) | new, changed |
| M11 | `app/chair/build.rs`, `app/chair.rs`, `cli/chair/panes/epics.rs` | what the chair shows of versions (D30 to D32) | changed |
| M12 | `app/versions/archive.rs` (new), `app/spawn/stop.rs`, `app/spawn/tick.rs`, `app/schedule/tick.rs` | archiving, and what it stops (D34 to D36) | new, changed |
| M13 | `ports/session_lock.rs`, `adapters/bubblewrap.rs`, `app/begin/{lock,tools}.rs` (all new), `domain/mcp.rs`, `app/broker.rs`, `app/hub/link.rs`, `app/epic.rs`, `cli/epic.rs` | the box, the tools it may call, and correcting an unsigned epic (D37 to D41) | new, changed |
| M14 | `adapters/process.rs`, `adapters/verb_process.rs`, `zaf/tests/spawn_watch.rs`, `zaf/.config/nextest.toml`, `.forgejo/workflows/zaf.yml` | signals, tests, the strict CI (D42 to D44) | changed |
| M15 | `app/profile/mod.rs`, `app/update.rs`, `app/doctor.rs`, `app/doctor/` | the pack step and the hints (D19, D52 to D54) | changed |
| M16 | `cli/chair/modal.rs` (new), `cli/chair/{model,draw,build}.rs`, `cli/chair/model/phase.rs` | the question box (D45 to D48) | new, changed |
| M17 | `app/epic/sign_version.rs` (new), `app/chair/build.rs` | signing a version (D49 to D51) | new, changed |
| M18 | `docs/zaf-actions.md`, `zaf/assets/interface.md`, `zaf/memory/domain/`, the release notes | the records | changed |

### Interfaces

| Id | Interface | Shape |
|---|---|---|
| I1 | **The versions file** (external, a one-way door, Q2) | `versions.toml` beside the release folders: a table per version with `state = "archived"` and `at`; an unknown word, or a file that does not parse, starts nothing |
| I2 | **`zaf status --json` `versions`** (external, a one-way door, Q5) | a list of `{version, state, archived_by, phase}`; added, nothing changed |
| I3 | **The wait kinds** (stored through the tickets' own lines, a one-way door, Q4) | name, behaviour, turn; `Needs behaviour:` in a ticket is a behaviour wait; the hash's form is unchanged, from a list of its own |
| I4 | **What a planning session may call** (a one-way door, Q1, Q9) | the reading verbs, `epic file` of its version with or without `--replace`, `begin ready`; an allow-list |
| I5 | The session's lock, a port | given the project, the writable folder and what to hide, it wraps a command or says why it cannot |
| I6 | The session's tools | the broker's wire, with a key held in memory by the process that opened the session |
| I7 | The start's record (zaf's own) | `<state>/start.json`: version, process, step, refusal with failing tests and output file |
| I8 | The last-known screen (zaf's own) | `<state>/cache/chair.json`: format, project, time, what the chair shows; mode 600 |
| I9 | The scheduler's end (zaf's own) | a field of its lock line; a line without it reads as before |
| I10 | The chair's question | title, lines, keys, what a yes runs, whether it came up by itself |
| I11 | **The chair's keys** | new: `A` archive, `h` archived, `c` only current; gone: `1` to `9`, the palette's next tab |
| I12 | The board port | gains "the closed epics of these versions" (number, title, version) and "replace this unsigned epic's text"; a board that cannot says so |
| I13 | The version-control port | gains "this file at that revision" |
| I14 | The forge port | gains "the merged pull request from this branch to that one" (Q10) |
| I15 | **`zaf epic file --replace <id>`** (external) | the new text on stdin, as `epic file` takes it; refused for a signed, closed or other version's epic |
| I16 | **The pack's `papers-commit`** (external) | also takes `versions.toml` when there is one |

### Data shapes

- **The project** gains `.teams/releases/versions.toml`, only once you archive something. The folder that is read for version names ignores it.
- **The state folder** gains `start.json`, `current-version`, `cache/chair.json` and `cache/released.toml`. All can be deleted.
- **The scheduler's lock line** gains how it ended. **A window's record** gains its process's start time. Both read without it.
- **The plan record, the filing mark, the signature block, the manifest** gain nothing.

</details>

## Vocabulary

The release's names. Areas are parts of the system in words.

```toml vocabulary
[areas]
"build-start" = "starting a build: the process of its own, its steps, its record and its refusal; not a phase's start"
"papers" = "the signed release papers on a version's integration branch"
"spawn-tick" = "what one tick launches, skips and holds"
"holds" = "why an epic is held, and what its planner said"
"replans" = "the plan-again mark, its note and the brief's section"
"plan-graph" = "the graph of an epic's tickets: the read, the kinds of wait, the rules, the optimiser's re-run and the fingerprint"
"plan-fixtures" = "the plan graph's fixtures and its Python reference"
"stuck" = "why nothing can move"
"scheduler-lock" = "the scheduler's lock line and how it ended"
"release-stages" = "the phase due in a release folder, older folders included"
"deliverables" = "reading the Deliverables and the Unclear flag lines"
"window-sessions" = "the hand-off record, zaf begin window, resume, and window-open"
"profiles" = "the Claude profiles zaf makes: their rules and their pack"
"chair-open" = "what zaf opens, the one project, the reads' cadence"
"chair-load" = "loading, last known, fresh or failed, and the last-known screen on disk"
"chair-epics" = "the chair's Epics pane, its switches and its title"
"chair-inbox" = "the chair's Waiting on You"
"chair-modal" = "the one question box, its queue and its keys"
"chair-controls" = "the chair's build controls and the version picker"
"version-state" = "a version's state, its table of answers, where it is found, what is released, the versions file"
"current-version" = "the version the Engineer selected last"
"archive" = "archiving a version and what it stops"
"board" = "the board port and its adapters"
"vcs" = "the version-control port and its adapters"
"status" = "what zaf status prints and its JSON"
"hub-page" = "the state the browser page is drawn from; unchanged by versions"
"session-lock" = "the box a planning session runs in"
"session-tools" = "the tools a planning session may call, the process that serves them, and correcting an unsigned epic"
"processes" = "starting and ending programs, their signals"
"ci" = "the CI's workflow and the test runner's settings"
"scheduler-tests" = "the tests that run a real scheduler"
"update" = "zaf update and its pack step"
"doctor" = "zaf doctor's rows and their hints"
"epic-signing" = "signing an epic, and a version's epics"
"pack-actions" = "the pack's action files"
"pack-skills" = "the pack's skills and their texts"
"docs" = "the design pages under docs and the interface page"
"memory" = "zaf's memory notes"

[names."start.record"]
signature = "pub enum StartStep { OpeningBranch, CheckingBase, PlacingPapers, Up } pub enum StartEnd { Up, Refused { why: String, failing: Vec<TestName>, output: Option<PathBuf> } } pub struct StartRecord { pub version: ReleaseVersion, pub process: Holder, pub step: StartStep, pub since: SystemTime, pub end: Option<StartEnd> } pub fn read(state_dir: &Path) -> Option<StartRecord>; pub fn write(state_dir: &Path, record: &StartRecord) -> io::Result<()>"
epic = 2700

[names."start.detached"]
signature = "pub fn start_detached(root: &Path, version: &ReleaseVersion, processes: &dyn Processes) -> Result<u32, Failure>"
epic = 2700

[names."failing-tests"]
signature = "text_newtype! { TestName } pub fn failing_tests(output: &str) -> Vec<TestName>"
epic = 2700

[names."vcs.file-at"]
signature = "trait Vcs { fn file_at(&self, root: &Path, revision: &str, path: &str) -> Result<Option<Vec<u8>>, PortError>; }"
epic = 2700

[names."papers.placed"]
signature = "pub enum PapersPlaced { Yes, No { missing: Vec<String>, differ: Vec<String> }, NotKeptThere } pub fn papers_placed(root: &Path, folder: &ReleaseFolder, branch: &str, vcs: &dyn Vcs) -> Result<PapersPlaced, PortError>"
epic = 2700

[names."hold.said"]
signature = "pub enum EpicHold { PlannedNothing { runs: u32, said: Option<String> }, .. }"
epic = 2700

[names."replan.note"]
no_signature = true
epic = 2701

[names."plan-graph.hashed-waits"]
no_signature = true
epic = 2702

[names."wait-kind"]
signature = "pub enum WaitKind { Name, Behaviour, Turn } pub struct Order { pub from: NodeId, pub to: NodeId, pub needs: Name, pub kind: WaitKind }"
epic = 2702

[names."plan-fixture.behaviour-wait"]
no_signature = true
epic = 2702

[names."plan-fixture.behaviour-wait-across-epics"]
no_signature = true
epic = 2702

[names."stuck.why"]
signature = "pub struct Stuck { pub causes: Vec<StuckCause> } pub struct StuckCause { pub what: String, pub way_out: String } pub fn why_stuck(facts: &StuckFacts) -> Option<Stuck>"
epic = 2703

[names."scheduler.end"]
signature = "pub enum SchedulerEnd { StoppedByHand, Asked, TerminalClosed, Built, Archived } pub enum SchedulerLife { Running, Ended { end: SchedulerEnd, at: SystemTime }, Died { last_tick: Option<SystemTime>, last_line: Option<String> }, Never }"
epic = 2703

[names."signed-once"]
signature = "pub fn signed_once(document: &str) -> bool"
epic = 2704

[names."profile.briefs-read-only"]
no_signature = true
epic = 2704

[names."window-record.process"]
signature = "pub enum WindowState { Handed, Running { process: Holder }, Ended { end: WindowEnd } }"
epic = 2704

[names."chair.load"]
signature = "pub enum Load { Loading, LastKnown { at: SystemTime }, Fresh { at: SystemTime }, Failed { why: String, had: Had } } pub enum Had { Nothing, LastKnown { at: SystemTime }, Fresh { at: SystemTime } } impl Load { pub fn may_act(&self) -> bool; }"
epic = 2705

[names."chair.last-known"]
signature = "pub fn save(state_dir: &Path, state: &ChairState) -> io::Result<()>; pub fn load(state_dir: &Path, root: &Path) -> Option<(SystemTime, ChairState)>"
epic = 2705

[names."version.state"]
signature = "pub enum VersionState { Active, Archived(ArchivedBy), Unknown(String) } pub enum ArchivedBy { Release, Engineer { at: SystemTime } } pub struct StateAnswers { pub shown: Shown, pub may_start_work: bool, pub may_ask: bool, pub is_final: bool } pub enum Shown { Always, WithSwitch } impl VersionState { pub fn answers(&self) -> StateAnswers; }"
epic = 2706

[names."versions.read"]
signature = "pub struct Versions { .. } impl Versions { pub fn read(root: &Path, manifest: &Manifest, vcs: Option<&dyn Vcs>) -> Self; pub fn state(&self, version: &ReleaseVersion) -> VersionState; }"
epic = 2706

[names."board.closed-epics"]
signature = "pub struct ClosedEpic { pub id: TicketId, pub title: String, pub version: ReleaseVersion } trait Board { fn closed_epics(&self, versions: &[ReleaseVersion]) -> Result<Vec<ClosedEpic>, PortError>; }"
epic = 2706

[names."forge.merged-from"]
signature = "trait Forge { fn merged_from(&self, head: &BranchName, base: &BranchName) -> Result<Option<PrRef>, PortError>; }"
epic = 2706

[names."released.seen"]
signature = "pub fn seen(state_dir: &Path, version: &ReleaseVersion) -> bool; pub fn keep(state_dir: &Path, version: &ReleaseVersion) -> io::Result<()>"
epic = 2706

[names."papers-commit.versions-file"]
no_signature = true
epic = 2706

[names."chair.versions"]
signature = "pub struct VersionView { pub version: ReleaseVersion, pub state: VersionState, pub phase: Phase, pub current: bool, pub unsigned: Vec<TicketId> }"
epic = 2706

[names."current-version"]
signature = "pub fn current_version(state_dir: &Path, versions: &[VersionView]) -> Option<ReleaseVersion>; pub fn select_current(state_dir: &Path, version: &ReleaseVersion) -> io::Result<()>"
epic = 2706

[names."status-json.versions"]
no_signature = true
epic = 2706

[names."version.archive"]
signature = "pub struct Archived { pub stopped: Vec<StoppedRun>, pub released: Vec<Released>, pub failures: Vec<Failure> } pub fn archive(versions: &Versions, version: &ReleaseVersion, stop: &dyn StopVersion, at: SystemTime) -> Result<Archived, ArchiveRefusal>"
epic = 2707

[names."archive.preview"]
signature = "pub struct ArchivePreview { pub version: ReleaseVersion, pub epics: usize, pub done: usize, pub running: Vec<TicketId>, pub pull_requests: usize, pub questions: usize } pub fn preview(state: &ChairState, version: &ReleaseVersion) -> ArchivePreview"
epic = 2707

[names."session.lock"]
signature = "pub struct LockPlan { pub root: PathBuf, pub writable: Vec<PathBuf>, pub read_only: Vec<PathBuf>, pub hidden: Vec<PathBuf>, pub unset: Vec<OsString> } pub trait SessionLock { fn wrap(&self, command: Command, plan: &LockPlan) -> Result<Command, NoLock>; }"
epic = 2708

[names."session.tools"]
signature = "pub struct SessionTools { .. } pub fn serve_session(composition: &Composition, version: &ReleaseVersion, ready: Option<&Path>) -> Result<SessionTools, BrokerError>"
epic = 2708

[names."epic.replace"]
signature = "pub fn replace_epic(board: &dyn Board, epic: TicketId, new: &NewEpic) -> Result<(), EpicError>"
epic = 2708

[names."board.replace-epic"]
signature = "trait Board { fn replace_epic(&self, epic: TicketId, new: &NewEpic) -> Result<(), PortError>; }"
epic = 2708

[names."mcp-caller.planning"]
signature = "pub enum McpCaller { Outside, Instance(RoleName), Planning(ReleaseVersion) }"
epic = 2708

[names."process.clean-signals"]
signature = "pub trait CleanSignals { fn clean_signals(&mut self) -> &mut Self; } impl CleanSignals for Command"
epic = 2709

[names."ci.strict"]
no_signature = true
epic = 2709

[names."pack-step.update"]
no_signature = true
epic = 2710

[names."hints.clear"]
no_signature = true
epic = 2710

[names."chair.modal"]
signature = "pub struct Question { pub title: String, pub lines: Vec<Line>, pub keys: Vec<AnswerKey>, pub came: Came } pub enum Came { ByItself, FromAKey } pub struct Questions { .. } impl Questions { pub fn ask(&mut self, question: Question, now: Instant); pub fn key(&mut self, key: Key, now: Instant) -> Answered; pub fn is_up(&self) -> bool; }"
epic = 2711

[names."version.sign"]
signature = "pub struct ShownEpic { pub id: TicketId, pub body: BodyHash } pub struct VersionSigned { pub signed: Vec<TicketId>, pub changed: Vec<TicketId>, pub failed: Vec<(TicketId, EpicError)> } pub fn sign_version(board: &dyn Board, epics: &[ShownEpic], guard: &SignGuard, at: SystemTime) -> VersionSigned"
epic = 2712

[names."chair"]
no_signature = true
existing = "zaf/src/cli/chair.rs"

[names."chair-source"]
no_signature = true
existing = "zaf/src/cli/chair/source.rs"

[names."chair-run"]
no_signature = true
existing = "zaf/src/cli/chair/run.rs"

[names."chair-model"]
no_signature = true
existing = "zaf/src/cli/chair/model.rs"

[names."chair-phase"]
no_signature = true
existing = "zaf/src/cli/chair/model/phase.rs"

[names."chair-draw"]
no_signature = true
existing = "zaf/src/cli/chair/draw.rs"

[names."chair-build-controls"]
no_signature = true
existing = "zaf/src/cli/chair/build.rs"

[names."chair-machine"]
no_signature = true
existing = "zaf/src/cli/chair/build/machine.rs"

[names."chair-palette"]
no_signature = true
existing = "zaf/src/cli/chair/palette.rs"

[names."chair-epics-pane"]
no_signature = true
existing = "zaf/src/cli/chair/panes/epics.rs"

[names."chair-inbox-pane"]
no_signature = true
existing = "zaf/src/cli/chair/panes/inbox.rs"

[names."chair-now-pane"]
no_signature = true
existing = "zaf/src/cli/chair/panes/now.rs"

[names."chair-session"]
no_signature = true
existing = "zaf/src/cli/chair/session.rs"

[names."chair-window"]
no_signature = true
existing = "zaf/src/cli/chair/session/window.rs"

[names."chair-app"]
no_signature = true
existing = "zaf/src/app/chair.rs"

[names."chair-view"]
no_signature = true
existing = "zaf/src/app/chair/build.rs"

[names."chair-gatherer"]
no_signature = true
existing = "zaf/src/app/chair/gatherer.rs"

[names."hub-state"]
no_signature = true
existing = "zaf/src/app/hub/state.rs"

[names."hub-next"]
no_signature = true
existing = "zaf/src/app/hub/next.rs"

[names."release"]
no_signature = true
existing = "zaf/src/app/release.rs"

[names."build"]
no_signature = true
existing = "zaf/src/app/build.rs"

[names."check-base"]
no_signature = true
existing = "zaf/src/app/check/base.rs"

[names."spawn-scheduler"]
no_signature = true
existing = "zaf/src/app/spawn/scheduler.rs"

[names."spawn-tick"]
no_signature = true
existing = "zaf/src/app/spawn/tick.rs"

[names."spawn-mod"]
no_signature = true
existing = "zaf/src/app/spawn/mod.rs"

[names."spawn-stop"]
no_signature = true
existing = "zaf/src/app/spawn/stop.rs"

[names."spawn-stop.build"]
no_signature = true
existing = "zaf/src/app/spawn/stop/build.rs"

[names."stop-mark"]
no_signature = true
existing = "zaf/src/app/spawn/stop/mark.rs"

[names."spawn-replans"]
no_signature = true
existing = "zaf/src/app/spawn/replans.rs"

[names."spawn-waits"]
no_signature = true
existing = "zaf/src/app/spawn/blockers/waits.rs"

[names."epic-hold"]
no_signature = true
existing = "zaf/src/domain/spawn/hold.rs"

[names."schedule-tick"]
no_signature = true
existing = "zaf/src/app/schedule/tick.rs"

[names."schedule-lock"]
no_signature = true
existing = "zaf/src/app/schedule/lock.rs"

[names."last-message"]
no_signature = true
existing = "zaf/src/app/schedule/last_message.rs"

[names."status-app"]
no_signature = true
existing = "zaf/src/app/status.rs"

[names."status-stuck"]
no_signature = true
existing = "zaf/src/app/status/stuck.rs"

[names."status-cli"]
no_signature = true
existing = "zaf/src/cli/status.rs"

[names."spawn-cli"]
no_signature = true
existing = "zaf/src/cli/spawn.rs"

[names."spawn-start-cli"]
no_signature = true
existing = "zaf/src/cli/spawn_start.rs"

[names."scheduler-cli"]
no_signature = true
existing = "zaf/src/cli/scheduler.rs"

[names."plan"]
no_signature = true
existing = "zaf/src/domain/plan.rs"

[names."plan-read"]
no_signature = true
existing = "zaf/src/domain/plan/read.rs"

[names."plan-shape"]
no_signature = true
existing = "zaf/src/domain/plan/shape.rs"

[names."plan-derive"]
no_signature = true
existing = "zaf/src/domain/plan/optimise/derive.rs"

[names."plan-lift"]
no_signature = true
existing = "zaf/src/domain/plan/optimise/lift.rs"

[names."plan-thin"]
no_signature = true
existing = "zaf/src/domain/plan/optimise/thin.rs"

[names."plan-replan"]
no_signature = true
existing = "zaf/src/app/plan/replan.rs"

[names."plan-reference"]
no_signature = true
existing = ".teams/releases/0.6.0/plan-graph/reference/optimize.py"

[names."domain-epic"]
no_signature = true
existing = "zaf/src/domain/epic.rs"

[names."app-epic"]
no_signature = true
existing = "zaf/src/app/epic.rs"

[names."epic-cli"]
no_signature = true
existing = "zaf/src/cli/epic.rs"

[names."deliverables"]
no_signature = true
existing = "zaf/src/domain/deliverables.rs"

[names."document-signature"]
no_signature = true
existing = "zaf/src/domain/document_signature.rs"

[names."app-begin"]
no_signature = true
existing = "zaf/src/app/begin.rs"

[names."begin-window"]
no_signature = true
existing = "zaf/src/app/begin/window.rs"

[names."begin-resume"]
no_signature = true
existing = "zaf/src/app/begin/window/resume.rs"

[names."begin-cli"]
no_signature = true
existing = "zaf/src/cli/begin.rs"

[names."cli"]
no_signature = true
existing = "zaf/src/cli.rs"

[names."actions-run"]
no_signature = true
existing = "zaf/src/app/actions/run.rs"

[names."broker"]
no_signature = true
existing = "zaf/src/app/broker.rs"

[names."mcp-cli"]
no_signature = true
existing = "zaf/src/cli/mcp.rs"

[names."mcp-policy"]
no_signature = true
existing = "zaf/src/domain/mcp.rs"

[names."port.board"]
no_signature = true
existing = "zaf/src/ports/board.rs"

[names."port.forge"]
no_signature = true
existing = "zaf/src/ports/forge.rs"

[names."forgejo-forge"]
no_signature = true
existing = "zaf/src/adapters/forgejo/forge.rs"

[names."hub-link"]
no_signature = true
existing = "zaf/src/app/hub/link.rs"

[names."hub-controls"]
no_signature = true
existing = "zaf/src/app/hub/controls.rs"

[names."port.vcs"]
no_signature = true
existing = "zaf/src/ports/vcs.rs"

[names."forgejo-board"]
no_signature = true
existing = "zaf/src/adapters/forgejo/board.rs"

[names."github-board"]
no_signature = true
existing = "zaf/src/adapters/github.rs"

[names."local-board"]
no_signature = true
existing = "zaf/src/adapters/local_board.rs"

[names."process"]
no_signature = true
existing = "zaf/src/adapters/process.rs"

[names."processes"]
no_signature = true
existing = "zaf/src/adapters/processes.rs"

[names."verb-process"]
no_signature = true
existing = "zaf/src/adapters/verb_process.rs"

[names."profile"]
no_signature = true
existing = "zaf/src/app/profile/mod.rs"

[names."app-update"]
no_signature = true
existing = "zaf/src/app/update.rs"

[names."update-cli"]
no_signature = true
existing = "zaf/src/cli/update.rs"

[names."doctor"]
no_signature = true
existing = "zaf/src/app/doctor.rs"

[names."doctor.older-actions"]
no_signature = true
existing = "zaf/src/app/doctor/older_actions.rs"

[names."nextest-config"]
no_signature = true
existing = "zaf/.config/nextest.toml"

[names."ci-workflow"]
no_signature = true
existing = ".forgejo/workflows/zaf.yml"

[names."spawn-watch-tests"]
no_signature = true
existing = "zaf/tests/spawn_watch.rs"

[names."tests-common"]
no_signature = true
existing = "zaf/tests/common/mod.rs"

[names."action.understanding"]
no_signature = true
existing = "plugins/teams/actions/understanding"

[names."action.objectives"]
no_signature = true
existing = "plugins/teams/actions/objectives"

[names."action.design"]
no_signature = true
existing = "plugins/teams/actions/design"

[names."action.window-open"]
no_signature = true
existing = "plugins/teams/actions/window-open"

[names."action.papers-commit"]
no_signature = true
existing = "plugins/teams/actions/papers-commit"

[names."skill.objectives"]
no_signature = true
existing = "plugins/teams/skills/objectives/SKILL.md"

[names."docs.actions"]
no_signature = true
existing = "docs/zaf-actions.md"

[names."interface-page"]
no_signature = true
existing = "zaf/assets/interface.md"

[names."memory.chair"]
no_signature = true
existing = "zaf/memory/domain/chair.md"

[names."memory.vocabulary"]
no_signature = true
existing = "zaf/memory/domain/vocabulary.md"
```

## One-way doors

From the objectives, each decided by your answer:

- **What a planning session may write or run (S6):** Q1, Q9 and Q11, D37 to D41.
- **The state of a version (S3, S5):** Q2 and Q10, D27 to D29. Archiving is final; a state zaf cannot read starts nothing.
- **What `zaf status --json` says of a version (S3, S4):** Q5, D33.
- **Signing a version's epics as a group (S13):** Q6, D50.
- **What a wait is in a filed plan (S7):** Q4, D10 to D13.
- **Whether a readable folder can be written to (S9):** Q7, D19.

New doors this design opens:

- **`bubblewrap` becomes a need of planning sessions on Linux** (Q1, D41). It is installed here.
- **The strict CI (Q8)** changes what stops a merge.
- **`zaf epic file --replace`** (Q9) is a new form of a verb, and stays once scripts use it.

## Epics

| Id | Filed | Epic | Serves | Waits on |
|---|---|---|---|---|
| E1 | #2700 | The build start: one road, its steps, the failing test, papers before planning | O4 | nothing; **first** |
| E2 | #2701 | A re-plan's brief ends with the Engineer's note | O4 | nothing; **first** |
| E3 | #2702 | A behaviour wait is a wait on the real work, read the same way everywhere | O4 | nothing; **first** |
| E4 | #2703 | A build that stops says why: nothing can move, and how the scheduler ended | O4 | E1's start |
| E5 | #2704 | What the 0.6.4 review left, each fixed or struck out | O4 | nothing |
| E6 | #2705 | The chair opens on one project, at once | O1 | nothing |
| E7 | #2706 | Versions are active or archived, and decide what shows | O2 | nothing |
| E8 | #2707 | Archiving a version stops the work on it | O2 | E7's state, E12's box, E4's scheduler's end, E6's fresh read |
| E9 | #2708 | Planning sessions run in a box | O3 | nothing |
| E10 | #2709 | Tests that failed by chance, and a CI that tells | O5 | nothing |
| E11 | #2710 | Updating works, and each hint clears its warning | O6 | nothing |
| E12 | #2711 | One question box in the middle of the screen | O7 | nothing |
| E13 | #2712 | Signing a version signs each of its epics | O8 | E7's state, E12's box, E6's fresh read |
| E14 | #2713 | The records | all | the names it documents |

**The order is kept by your signature:** you sign E1, E2 and E3 alone, and the rest once zaf runs them (By hand, step 1). E6, E7 and E12 all change the chair's main files, so they will meet in merges; E12 and E6 have no need of each other, and the build orders what clashes.

<details>
<summary><b>Each epic's parts</b></summary>

**E1. The build start** (O4; S7; #2573; D1 to D7, D17's start)

1. *The start is its own process.* `b` and `zaf spawn start` launch it at once; the branch, the base check and the papers run inside it, in that order.
   Done when: `start_runs_the_base_check_in_its_own_process`, `first_start_of_a_version_checks_the_base`, `start_is_refused_when_the_base_check_cannot_run`, `quitting_the_chair_during_the_base_check_leaves_the_start_running` and `chair_and_spawn_start_take_the_same_road` pass.
2. *The start's record.* Each step is written whole; a start whose process is gone reads as died, with its step.
   Done when: `start_record_names_each_step`, `start_record_is_written_whole` and `start_with_a_dead_process_reads_as_died_at_its_step` pass.
3. *The screens show the start.* The chair's Now pane, `zaf status`, and `zaf spawn start`, which waits and prints each step.
   Done when: `now_pane_shows_the_start_step`, `status_shows_the_start_step` and `spawn_start_prints_each_step_until_up_or_refused` pass.
4. *A refusal names the failing test,* or quotes the output's end, and gives the output's file.
   Done when: `failing_tests_reads_cargo_test_output`, `failing_tests_reads_nextest_output`, `refused_start_names_the_failing_test` and `refused_start_with_no_test_named_quotes_the_output` pass.
5. *A build stopped by hand starts from the chair,* after a question that says when it was stopped.
   Done when: `chair_start_says_the_build_was_stopped_by_hand` and `chair_start_lifts_the_stop_mark_on_a_yes` pass.
6. *Planning waits for the signed papers on the branch.* The version-control port reads a file at a revision (jj and git).
   Done when: `file_at_reads_a_file_at_a_revision`, `planning_waits_while_the_branch_is_missing`, `planning_waits_while_the_papers_differ`, `planning_starts_once_the_branch_holds_the_signed_papers`, `isolated_project_plans_without_papers_on_the_branch` and `project_with_the_old_isolation_section_still_waits_for_its_papers` pass.
7. *The branch and the papers are put in place whenever they are missing,* after an old lock line and after papers signed again too.
   Done when: `start_after_a_dead_schedulers_lock_puts_the_papers_on_the_branch` and `papers_signed_again_reach_the_branch_at_the_next_tick` pass.
8. *A held epic says what its planner said.*
   Done when: `planned_nothing_carries_the_planners_last_message`, `status_shows_why_an_epic_is_held` and `enter_on_a_held_epic_opens_the_planners_report` pass.
9. *An epic the board will not close says so once,* with the open dependency named.
   Done when: `done_epic_with_an_open_dependency_is_not_closed` and `epic_held_open_is_one_problem_naming_the_dependency` pass.

**E2. The re-plan's note** (O4; S7; #2667; D8, D9)

1. *The brief ends with the note,* tested through the real launch context.
   Done when: `planning_launch_from_a_plan_again_mark_ends_its_brief_with_the_note` and `planning_launch_without_a_mark_has_no_note_section` pass.
2. *The help says which ruling asks for a re-plan.*
   Done when: `plan_again_help_says_which_ruling_replans` passes.

**E3. The behaviour wait** (O4; S7; #2659; Q4; D10 to D14)

1. *A wait has a kind.* Name, behaviour, turn; the text in front of a name decides nothing any more.
   Done when: `turn_is_a_wait_kind_not_a_prefix` and `order_with_a_behaviour_wait_says_so` pass.
2. *The read.* A behaviour wait comes from the ticket that implements the name, or provides it when it was never lifted; across epics too.
   Done when: `read_takes_a_behaviour_wait_from_the_implementing_ticket`, `read_takes_a_behaviour_wait_from_the_provider_of_a_name_never_lifted`, `read_takes_a_behaviour_wait_across_epics_from_the_implementer` and `task_with_a_behaviour_wait_does_not_start_before_the_implementer_is_done` pass.
3. *The wait rule.* Accepted from an implementing or providing ticket, refused from an interface ticket.
   Done when: `shape_accepts_a_behaviour_wait_on_the_implementer` and `shape_refuses_a_behaviour_wait_on_an_interface` pass.
4. *The re-run.* The optimiser on a filed epic with a behaviour need changes nothing and refuses nothing.
   Done when: `rerun_of_a_filed_epic_with_a_behaviour_wait_changes_nothing` and `replan_beside_a_behaviour_wait_keeps_one_provider` pass.
5. *The fingerprint keeps its form,* from a list of its own, read the 0.6.4 way. An epic filed by 0.6.4 still verifies, and its challenge still counts.
   Done when: `epic_filed_by_0_6_4_with_a_behaviour_wait_still_verifies`, `epic_filed_by_0_6_4_with_a_turn_and_a_name_between_two_tickets_still_verifies`, `behaviour_wait_that_makes_another_wait_unneeded_keeps_the_fingerprint` and `challenge_of_an_epic_with_a_behaviour_wait_still_counts` pass.
6. *The fixtures and the reference.* A behaviour need on a lifted name, inside one epic and across two.
   Done when: `fixtures_with_a_behaviour_wait_pass` and `reference_agrees_on_the_behaviour_wait_fixtures` pass.

**E4. A build that stops says why** (O4; S8; #1849; D15 to D17)

1. *Why nothing moves.* One pure function gives each cause with its way out; nothing to build is not stuck.
   Done when: `stuck_names_an_open_question`, `stuck_names_a_held_epic`, `stuck_names_the_tasks_that_wait_on_either`, `stuck_names_a_login_that_failed`, `stuck_names_the_budget`, `stuck_names_papers_not_on_the_branch`, `stuck_names_a_missing_scheduler` and `board_with_nothing_to_build_is_not_stuck` pass.
2. *The chair and `zaf status` show it.*
   Done when: `chair_says_nothing_can_move_and_why` and `status_says_nothing_can_move_and_why` pass.
3. *The scheduler writes how it ended.*
   Done when: `scheduler_stopped_by_hand_writes_its_end`, `scheduler_whose_terminal_closed_writes_its_end` and `lock_line_without_an_end_reads_as_before` pass.
4. *The screens tell stopped from died.*
   Done when: `chair_says_the_scheduler_was_stopped_by_hand`, `chair_says_the_scheduler_died_and_its_last_line` and `status_says_how_the_scheduler_ended` pass.
5. *Every start is on its own:* from `zaf begin` and `zaf epic sign` too, and a build outlives the chair.
   Done when: `quitting_the_chair_with_a_task_running_leaves_the_build_running`, `begin_starts_the_build_in_its_own_process` and `epic_sign_starts_the_build_in_its_own_process` pass.

**E5. What the 0.6.4 review left** (O4; S9; #2696; Q7; D18 to D22)

1. *Older release folders read as before.*
   Done when: `older_folder_with_edited_objectives_has_objectives_due`, `older_folder_with_a_malformed_block_names_its_line` and `new_folder_with_a_draft_header_still_has_understanding_due` pass.
2. *The briefs' folder is read-only.*
   Done when: `every_profile_denies_edits_in_the_briefs_folder`, `every_profile_denies_shell_commands_that_name_the_briefs_folder` and `every_profile_still_reads_the_briefs_folder` pass.
3. *Deliverables and flags.*
   Done when: `backticks_across_lines_of_the_deliverables_are_refused`, `deliverable_id_with_a_leading_zero_is_refused`, `bulleted_unclear_line_is_a_flag` and `enter_on_a_flagged_deliverable_reopens_understanding_on_it` pass.
4. *What is due next is said.*
   Done when: `chair_says_objectives_are_due_after_a_reopen_is_signed` and `begin_help_names_understanding` pass.
5. *Window sessions.*
   Done when: `window_record_holds_the_start_time_of_its_process`, `reused_process_number_is_not_a_running_window`, `begin_does_not_ask_to_sign_a_session_closed_half_way`, `begin_opens_no_second_session_while_one_runs` and `begin_window_uses_the_project_of_its_record` pass.
6. *Leftover files.*
   Done when: `handed_record_older_than_a_day_is_removed` and `ready_file_is_removed_with_its_record` pass.
7. *The terminals and the two weak tests.*
   Done when: `window_open_gives_each_terminal_its_own_form`, `working_window_claims_its_record` and `quitting_the_chair_leaves_a_session_it_opened_running` pass.
8. *The pack's texts.*
   Done when: `objectives_header_gives_the_input_it_was_given`, `objectives_skill_reads_only_changes_after_the_signature` and `pack_pages_count_what_the_pack_holds` pass.

**E6. The chair opens on one project, at once** (O1; S1, S2; #2688; D23 to D26)

1. *One project, no tabs.*
   Done when: `chair_reads_only_the_project_it_was_opened_in`, `chair_draws_no_tab_bar` and `zaf_outside_a_project_says_how_to_make_one` pass.
2. *The last-known screen.* Written after a good read, whole, readable by the Engineer only; dropped when it does not read.
   Done when: `last_known_screen_is_written_after_a_good_read`, `last_known_screen_is_private`, `unreadable_last_known_screen_is_dropped_and_written_again` and `last_known_screen_of_another_project_is_not_shown` pass.
3. *On screen in under 2 seconds,* with a board that takes 30.
   Done when: `epics_are_on_screen_within_two_seconds_of_a_slow_board` and `last_known_screen_shows_its_age_then_refreshes` pass.
4. *Loading and failed, never empty.*
   Done when: `chair_says_it_is_loading_before_the_first_read`, `chair_says_why_it_could_not_load`, `failed_read_keeps_the_last_good_state` and `empty_section_is_said_only_after_a_fresh_read` pass.
5. *Look, not act.*
   Done when: `signing_waits_for_the_first_fresh_read`, `controls_wait_for_the_first_fresh_read` and `failed_read_after_a_fresh_one_does_not_stop_the_keys` pass.

**E7. Versions decide what shows** (O2; S3, S4; Q2, Q5, Q10; D27 to D33)

1. *The state and its table.*
   Done when: `released_version_is_archived_by_its_release`, `version_in_the_file_is_archived_by_the_engineer`, `version_with_neither_is_active` and `each_state_answers_every_question` pass.
2. *The versions file.* Read, and never taken for a release folder; what cannot be read starts nothing.
   Done when: `versions_file_reads_each_entry`, `missing_versions_file_reads_as_no_entry`, `unknown_state_starts_nothing_and_says_to_update`, `versions_file_that_does_not_parse_starts_nothing_and_is_not_written_over`, `version_control_that_does_not_answer_starts_nothing`, `versions_file_is_no_release_folder` and `papers_commit_takes_the_versions_file_along` pass.
3. *What is released* where no tag is named: the merged pull request of the version's branch.
   Done when: `merged_release_pull_request_means_released_without_a_tag_pattern`, `closed_unmerged_pull_request_is_no_release`, `tag_pattern_is_the_only_answer_when_there_is_one`, `merge_once_seen_is_not_asked_again` and `doctor_says_when_a_release_cannot_be_told` pass.
4. *The closed epics of a version,* on each board: number, title and version, with no comments read.
   Done when: `forgejo_lists_the_closed_epics_of_the_versions_asked`, `github_lists_the_closed_epics_of_the_versions_asked`, `local_board_lists_the_closed_epics_of_the_versions_asked` and `closed_epics_are_listed_without_their_comments` pass.
5. *What the chair shows.*
   Done when: `completed_epics_of_an_active_version_show`, `epics_of_an_archived_version_show_only_with_the_switch`, `only_current_version_leaves_that_versions_epics`, `epic_without_a_version_is_marked` and `epic_without_a_version_hides_under_only_current` pass.
6. *The current version.*
   Done when: `selected_version_is_the_current_one_after_a_restart`, `select_lists_the_active_versions`, `current_version_is_the_lowest_active_until_one_is_selected` and `epics_title_names_the_current_version` pass.
7. *The browser page is unchanged, `zaf status --json` gains its list.*
   Done when: `hub_page_state_is_unchanged_by_versions` and `status_json_lists_versions_and_their_state` pass.

**E8. Archiving a version** (O2; S5; Q2, Q3; D34 to D36)

1. *The entry first, then the stop.*
   Done when: `archive_writes_its_entry_before_it_stops_anything`, `archive_stops_the_versions_running_tasks`, `archive_leaves_other_versions_running`, `archive_frees_the_claims_it_stopped` and `archive_names_what_it_could_not_stop` pass.
2. *Nothing new starts.*
   Done when: `scheduler_launches_nothing_for_an_archived_version`, `scheduler_merges_nothing_of_an_archived_version`, `scheduler_of_an_archived_version_ends_and_says_why`, `spawn_start_refuses_an_archived_version`, `browser_start_refuses_an_archived_version` and `begin_refuses_an_archived_version` pass.
3. *What stays.* Pull requests open, epics on the board, branches and workspaces untouched.
   Done when: `archive_leaves_pull_requests_open` and `archive_leaves_the_epics_on_the_board` pass.
4. *Its questions leave Waiting on You,* and the Bookkeeper's batch.
   Done when: `questions_of_an_archived_version_leave_waiting_on_you` and `bookkeeper_reads_no_question_of_an_archived_version` pass.
5. *The question, from an epic.* What stops, what stays, and that it is final; Enter means no.
   Done when: `archive_question_lists_what_stops_and_what_stays`, `archive_question_says_it_is_final`, `enter_does_not_archive`, `archiving_waits_for_the_first_fresh_read` and `archive_on_an_epic_without_a_version_asks_nothing` pass.
6. *A release archives its version,* tested from the release itself.
   Done when: `tagging_a_release_archives_its_version_with_no_entry_written` and `merging_a_release_pull_request_archives_its_version_with_no_entry_written` pass.

**E9. Planning sessions run in a box** (O3; S6; Q1, Q9, Q11; D37 to D41)

1. *The box.* A port and its `bubblewrap` adapter; closed unless named.
   Done when: `box_refuses_a_write_in_the_project`, `box_takes_a_write_in_the_release_folder`, `box_refuses_a_commit`, `box_hides_the_push_and_board_keys`, `box_hides_the_hubs_link_and_the_launch_keys`, `box_hides_the_session_bus`, `box_refuses_a_write_to_the_installed_zaf_and_the_shells_start_files`, `box_refuses_a_write_to_claudes_settings_and_plugins` and `box_takes_a_write_in_claudes_own_folder` pass.
2. *Every phase session is in it:* the window, the pane, `zaf begin`, and a project's own action.
   Done when: `window_session_runs_in_the_box`, `pane_session_runs_in_the_box`, `begin_in_a_terminal_runs_in_the_box` and `projects_own_phase_action_runs_in_the_box` pass.
3. *The tools answer from outside.*
   Done when: `planning_session_files_an_epic_of_its_version`, `planning_session_cannot_file_an_epic_of_another_version`, `planning_session_marks_itself_ready`, `planning_session_reads_the_board` and `zaf_typed_in_the_sessions_shell_answers_from_outside` pass.
4. *Correcting an unsigned epic.*
   Done when: `epic_file_replace_gives_an_unsigned_epic_its_new_text`, `epic_file_replace_refuses_a_signed_epic`, `epic_file_replace_refuses_a_closed_epic` and `planning_session_cannot_replace_an_epic_of_another_version` pass.
5. *Everything else is refused.*
   Done when: `planning_session_cannot_start_a_build`, `planning_session_cannot_rule_on_a_question`, `planning_session_cannot_release`, `hub_refuses_its_key_inside_a_planning_session` and `verb_not_on_the_list_is_refused_to_a_planning_session` pass.
6. *The box goes with its session.*
   Done when: `closing_the_window_ends_everything_in_the_box` and `sessions_key_names_nothing_once_it_ended` pass.
7. *zaf fetches first, and the opening prompt says what is refused* and how to read history.
   Done when: `project_is_fetched_before_the_session_opens`, `phase_header_names_the_commit_and_the_lock` and `phase_header_says_how_to_read_history_without_writing` pass.
8. *Where there is no box.*
   Done when: `session_without_bubblewrap_is_refused_with_what_to_install`, `session_on_macos_says_the_files_are_not_locked` and `doctor_says_whether_planning_sessions_are_locked` pass.

**E10. Tests and the CI** (O5; S10; #2467, #223; Q8; D42 to D44)

1. *A program zaf starts has no signal blocked.*
   Done when: `child_of_a_thread_that_holds_signals_starts_with_none_blocked`, `brokered_verb_ends_on_term` and `end_stops_a_process_with_term` pass.
2. *The two scheduler tests start theirs with the signal at its default.*
   Done when: `spawn_watch_tests_pass_with_the_interrupt_ignored_by_their_parent`, `the_scheduler_ends_cleanly_on_a_signal_and_releases_its_lock` and `ctrl_c_ends_the_scheduler_after_the_tick_and_kills_none_of_its_children` pass.
3. *The strict CI.* A pass on a retry fails, named; the runner's version is pinned; the wrong comment in its settings goes.
   Done when: `ci_fails_on_a_test_that_passes_only_on_a_retry` and `ci_pins_the_test_runner` pass.

**E11. Updating** (O6; S11; #2698, #2699; D52 to D54)

1. *What Claude Code does.* Try, in a scratch profile, how an installed plugin moves to another version from the marketplace; make the tests' stand-in behave the same (an install over an installed pack does nothing).
   Done when: `stand_in_install_over_an_installed_pack_changes_nothing` passes.
2. *The pack step updates what is installed.*
   Done when: `tagged_pack_at_an_older_version_is_updated`, `tagged_pack_is_installed_again_when_an_update_does_not_reach_the_tag`, `tagged_pack_already_in_runs_nothing` and `tag_marker_is_not_believed_over_the_installed_version` pass.
3. *A failed pack step is run again.*
   Done when: `tag_is_raised_only_once_the_new_pack_is_in` and `update_after_a_failed_pack_step_runs_it_again` pass.
4. *Each hint clears its warning.*
   Done when: `copied_action_hint_says_to_port_or_delete_it`, `each_doctor_hint_clears_its_row` and `each_update_hint_clears_its_warning` pass.

**E12. One question box** (O7; S12; D45 to D48)

1. *The box.* Drawn in the middle over every pane; it takes every key and click.
   Done when: `question_box_is_centred_over_the_panes`, `no_pane_reacts_while_a_question_is_up`, `clicks_outside_the_question_do_nothing` and `escape_and_ctrl_c_dismiss_the_question` pass.
2. *Every question zaf asks is in it.*
   Done when: `signing_papers_asks_in_the_box`, `signing_an_epic_asks_in_the_box`, `starting_a_build_asks_in_the_box`, `leaving_a_session_asks_in_the_box`, `quitting_asks_in_the_box`, `picking_a_version_asks_in_the_box` and `status_line_asks_nothing` pass.
3. *More than one waits.*
   Done when: `questions_show_one_at_a_time_oldest_first`, `question_says_how_many_wait` and `question_no_longer_true_leaves_by_itself` pass.
4. *Keys typed before it.*
   Done when: `key_typed_before_the_question_answers_nothing` and `question_that_came_by_itself_ignores_keys_for_a_moment` pass.
5. *A task's question never comes up by itself.*
   Done when: `task_question_stays_in_waiting_on_you` and `dismissed_question_does_not_come_up_again` pass.

**E13. Signing a version** (O8; S13; Q6; D49 to D51)

1. *Ready to Sign.*
   Done when: `version_with_an_unsigned_epic_is_ready_to_sign`, `dismissed_version_stays_ready_to_sign`, `version_with_every_epic_signed_is_not_ready_to_sign` and `archived_version_is_never_ready_to_sign` pass.
2. *One yes signs each.*
   Done when: `signing_a_version_signs_each_unsigned_epic`, `signing_a_version_stores_no_signature_of_its_own`, `epic_changed_since_it_was_shown_is_not_signed`, `signing_goes_on_after_an_epic_that_could_not_be_signed` and `signing_a_version_waits_for_the_first_fresh_read` pass.
3. *One epic alone.*
   Done when: `epic_added_later_is_signed_alone` and `browser_page_still_lists_each_unsigned_epic` pass.
4. *At once, and by itself after the design.*
   Done when: `signature_asks_for_a_tick_at_once` and `signing_the_design_brings_up_the_versions_epics` pass.

**E14. The records** (all; every decision)

1. *The actions page:* the start, the kinds of wait, the box, the versions file, the strict CI.
   Done when: `actions_page_describes_the_planning_lock`, `actions_page_describes_the_versions_file` and `actions_page_describes_the_build_start` pass.
2. *The interface page:* the keys that came and went.
   Done when: `interface_page_lists_the_chairs_new_keys` passes.
3. *Memory:* the chair's note says one project (reversing 0.5.3's goal), the last-known screen and the question box; the vocabulary note names active, archived, current version, behaviour wait and Ready to Sign.
   Done when: `chair_note_records_one_project_and_the_question_box` and `vocabulary_note_names_the_version_states` pass.
4. *The release notes* give the one command that ends the last faulty update.
   Done when: `release_notes_name_profile_init_for_the_last_update` passes.

</details>

## By hand

1. **The first three epics.** Start the build of 0.6.5 first, then sign E1, E2 and E3 alone (0.6.4 can plan before the branch is there, if they are signed before). Once they are merged, Claude builds zaf from 0.6.5's branch and installs it on your word, and renews the profiles. Then you sign the rest; by then #2659's fix is what plans them.
2. **The checks before the release (objectives Q7).** On a pre-release 0.6.5:
   - **O1:** in ways, with a build running, the epics are up in 2 seconds; with the board's address wrong, the chair says why; in an empty folder, `zaf` says there is no project.
   - **O2 and the archive:** in a throwaway project, with a running task; and a release there archives its version, once with a tag named and once without.
   - **O3:** in each of the next version's three sessions, ask Claude for each refused thing on the objectives' list, and for the four that still work. On Linux: a Mac has no lock yet (Q11).
   - **O4:** in the throwaway project, a red base, a build stopped by hand, the chair quit during a build, a scheduler killed.
   - **O5:** the CI two times on the same code.
   - **O6:** an update started by 0.6.5 in a project with `[pack] tag` holding an older pack.
   - **O7, O8:** the next version's signing.
3. **Closing what is already fixed:** #196, #1301, #2592, #1317 and, with E10, #223. Claude closes them on your word.
4. **The release notes** say that the update from 0.6.4 may end with the old error once, and that `zaf profile init` ends it.

**Known at release,** since it can only be seen later: an empty chair that still happens (#2688), a scheduler that still dies with the chair, and a test that fails rarely.

<details>
<summary><b>Risks</b></summary>

- **The lock stops mistakes, not an attacker.** It hides the keys' usual places. A key kept elsewhere in your home could still be read by a session that looks for it, and programs of yours that listen on this machine's own network or through the display can still be asked things. The session can also write its own papers, their signature block included, as today (#1316 is out of scope).
- **Claude Code itself can be changed from inside the box:** it must write `~/.claude.json`. Its documentation warns that a sandboxed session that can write its settings could leave something that runs later. D38 keeps the settings file and the plugins read-only; `~/.claude.json` cannot be.
- **Whether a planning session misses something in the box** will show in use: building (a copy in `/tmp` is untried), pasting a picture (the display's socket is kept for it, untried), desktop notifications, and other tools that write in your home.
- **The box has been tried by hand here, not through zaf:** Claude Code 2.1.347 in `bubblewrap` 0.13.1, in this project.
- **The 2 seconds** hold for the last-known screen. The first opening ever, or after `cache/` is deleted, waits for the board and says it is loading. A full fresh read was not timed: single calls take 0.03 to 0.07 seconds.
- **An archive lives in this checkout until the next version's papers carry it** (D29). Another machine does not know of it before that.
- **A base check that cannot run now stops a start** (call 11). A broken network at that minute means starting again.
- **D54's count of hints** comes from reading the code, not from running each one.
- **How Claude Code updates a plugin that comes from a tag** is not documented in what I read; E11 begins by trying it.
- **Four epics change the chair's main files.** 0.6.3 and 0.6.4 both had a red base from merges that met.
- **Clocks:** an archive's time is this machine's.

</details>

<details>
<summary><b>Facts checked</b> (read in the code, or run here)</summary>

**Read in the code** at `main` 8de04a72, from an export of its tree: the chair (`cli/chair.rs`, `source.rs`, `run.rs`, `model.rs`, `build.rs`, `draw.rs`, `panes/`), `app/chair.rs`, `app/hub/{state,next}.rs`, `app/release.rs`, `app/begin.rs`, `app/epic.rs`, `app/broker.rs`, `cli/mcp.rs`, `domain/mcp.rs`, `domain/caller.rs`, `domain/plan/` (read, shape, record, derive, lift), `app/spawn/` (tick, stop, scheduler), `cli/spawn.rs`, `app/check/base.rs`, `app/local_ci/`, `app/profile/mod.rs`, `app/update.rs`, `app/doctor/`, `adapters/process.rs`, `ports/`, the pack's `design` action, and the CI's workflow and `nextest.toml`.

**Run here:**

- The box, with `bwrap` 0.13.1 and a real `claude -p` in this project: a touch of `README.md` gave "Read-only file system"; `~/.ssh` was empty; `~/.claude/patreon` took a write; `git log` read; the session-start `zaf doctor` ran, without the board's key, so its board row failed (D39).
- The box as D38 has it now (closed unless named): writes to the project, `.jj`, a `versions.toml`, `~/.cargo/bin/zaf`, the shell's start file, Claude's settings and plugins and your services folder were each refused; the release folder and `~/.claude` took writes; `.zaf`, `~/.zaf`, `~/.config/zaf` and `~/.netrc` were empty or unreadable; `sudo` did not run; `jj --ignore-working-copy log` and `git status` read; a real `claude -p` started, with a `/tmp` of its own, and its Write tool was refused.
- Claude's Write tool in a read-only folder: refused; in the one writable folder: written.
- A `git push` from a read-only checkout: **it went through**. So the keys are hidden too.
- `systemd-run --user touch` from inside the box: **it wrote into the read-only project**. With `/run/user/<id>` hidden: refused.
- A socket in a read-only folder still answers, so the tools' socket can stand there.
- The board: 0.03 to 0.07 seconds for each single call.
- This project's logs: 320 times "could not close epic #1 … 412 cannot close this issue because it still has open dependencies".
- The signal's block is inherited: a TERM to a child of a thread that blocks it does nothing until the KILL; without the block it ends at once. Measured with stand-ins, not with zaf's own tests.

**Read in documentation:** Claude Code's permissions, sandboxing, sandbox environments, hooks and settings pages (code.claude.com/docs); the sandbox runtime's README (github.com/anthropic-experimental/sandbox-runtime); `cargo-nextest`'s retries and configuration pages (nexte.st).

**Not checked:**

- zaf's own tests, or any build of it: nothing was compiled;
- the two `spawn_watch` tests with their cause put back (one run in the background should fail alone);
- macOS;
- the two ways around the first box (the hub's socket and an instance's key): read in the code, never tried, and closed by hiding both;
- how each forge finds a merged pull request by its branch;
- why a signature on 2026-12-10 waited five minutes for its tick: 0.6.4's code asks for one at once, so either no scheduler ran, a long tick did, or an older zaf.

**Found while reading, in no epic:** a leftover file, `zaf/tests/check_tree.rs.new`, is in the released tree.

</details>

## Signed

zaf takes the signature when the Engineer ends this session.
