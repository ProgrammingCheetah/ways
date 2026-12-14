---
signed: 2026-12-09T21:53:56Z
hash: 44f2c5124fadcf256374d1e02ee65e1e969087c0a55f1f2fdb741d949062a18f
---
# Release 0.6.4 objectives: Understanding, a phase before objectives

2026-12-09 · Interview: Claude with the Engineer · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     Objectives are outcomes (what changes for someone), not features; features go under In scope, each serving an objective.
     The design document builds on this file once it's signed: its goals trace to O1…, its non-goals carry Out over,
     and its Decisions and One-way doors take up what this file parks. -->

## Summary

0.6.4 adds Understanding, a phase before objectives in which an AI interviews the Engineer, open-ended, until it knows exactly what is wanted, and writes down the Deliverables. Objectives then come from those, and stop designing.
There are four objectives: three musts (O1 every release begins with Understanding, O2 objectives come from the Deliverables, O4 these sessions open in their own terminal window) and one should (O3 a later phase can reopen Understanding).
The constraint that bites hardest: 0.6.4 waits for 0.6.3's release, with no deadline. The risk that bites hardest: its build is the first to run 0.6.3's Pretty phase.
Questions for the Engineer: 9 (Q1 to Q9), from QA's 15 challenges; all answered as recommended on 2026-12-09 and applied. None open. O4 is a named reversal of 0.5.3's goal (Q1).

## Why this release

For the Engineer, when a zaf release starts.

0.6.4 adds a phase before objectives: **Understanding**. In it, an AI interviews the Engineer about what they want: the "Final Product", described more abstractly than objectives. Until now the objectives phase also tried to design ("Objectives, until now, were trying to design altogether. This is no longer the case."). The order becomes: Understanding, then objectives made from it, then design ("the phase that already exists").

Why now: "Design was always a problem, because it would revolve around the objectives. Now, I ask what is needed, and objectives spawn from that."

The rounds, moved here from 0.6.3, move on to 0.6.5.

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority |
|---|---|---|---|
| O1 | Every release begins with Understanding, small releases included: an open-ended interview that bounces ideas around, may suggest paths to the Engineer, finds exactly what the Engineer wants, and at the end writes down everything it understood, the Deliverables among it | The Engineer runs Understanding for 0.6.5 (the rounds). It has no fixed sections: each question follows the last answer. The record it writes at the end holds what it understood, the paths it suggested and which ones the Engineer took, and the Deliverables in the Engineer's words, with no technology, file names, checks or priorities; the Engineer signs it without editing it by hand (corrections asked for in the session are part of the interview; Q7). zaf refuses to start objectives for a version that has no signed Understanding and no signed objectives, as 0.6.5 before its Understanding is signed (Q4) | must |
| O2 | Objectives come from the Deliverables, and the objectives phase stops designing | In 0.6.5's objectives, every objective names the Deliverable it serves, and every Deliverable has at least one objective or an Out of scope row naming it. The interview asks no "how" question (technology, schema, API), and no question routed to the Engineer, and no pre-filled answer, settles a how: each goes to Questions for the design (Q6) | must |
| O3 | A later phase that finds a want was misunderstood goes back to Understanding instead of guessing | During 0.6.5's design, the Engineer or the designer flags a Deliverable as unclear. The Engineer reopens Understanding from the chair on that Deliverable alone (Q8), re-signs it, and objectives and design pick up the change | should |
| O4 | Understanding, objectives and design sessions run outside zaf, in their own terminal window, so clicks reach Claude ("Zaf swallows clicking for Claude, so I prefer it to be external") | On the Engineer's Linux machine (macOS is unchecked unless CI covers it; Q9), the Engineer starts a phase from the chair, and Claude opens in a new terminal window. Clicking works there: the Engineer can pick an option and select text. The chair keeps running and shows the phase as running. Ending the session in that window brings the chair's `Sign <path>? [Y/n]`, as today, and the Engineer's yes signs it (Q2) | must |

O1, O2 and O4 are musts; O3 is the one should, cut first. The Engineer: "Keep all four, O4 must".

**A Deliverable** (Claude's wording, kept by the Engineer): something the Engineer will have when the release is done, said as what it lets them do or see, not how it is built ("I can see which round each task is in"). The Final Product is the whole list of them. Understanding is "an open-ended kind of thing, rather than a framework altogether. The entire goal is to understand exactly what is wanted. It defines 'Deliverables'." It "should try to understand and maybe even SUGGEST paths to the Engineer. It bounces ideas around and writes down at the end what it understood and everything."

The checks, and O3 itself, are Claude's suggestions, kept by the Engineer, as adjusted by Q2 and Q6 to Q9.

**When the checks run (Q5):** a pre-release 0.6.4 binary hosts 0.6.5's Understanding, its objectives and the start of its design; O1 to O4 are checked in those sessions. 0.6.4 waits for them; with no deadline, nothing gives. S2 (a small release) and S4 (0.7.0) are checked when each first happens, and listed as Known at release.

## In scope

| # | What | Serves |
|---|---|---|
| S1 | The Understanding phase: an open-ended interview that bounces ideas, suggests paths, and writes down at the end what it understood, with the Deliverables. The Engineer decides when it is done ("I decide when it's done"): its model runs `zaf begin ready` only on the Engineer's word, and may ask whether the interview is done. Objectives and design keep today's rule (Q3) | O1 |
| S2 | Every release goes through it, small ones too: a small release goes Understanding, then `scope.md`, with no objectives ("A small release always gets Understanding as well; even if no objectives") | O1 |
| S3 | zaf refuses objectives, or a small release's `scope.md`, for a version with no signed Understanding. This applies only to a version whose objectives or `scope.md` are not yet signed: older folders read and reopen as today (Q4) | O1 |
| S4 | Every release after 0.6.4 goes through it, 0.7.0's signed objectives included ("everything after the fact will require to go through the process as well"): 0.7.0 goes through Understanding when the Engineer opens it, and its signed objectives are then reopened as a change to a signed document (Q4) | O1 |
| S5 | The objectives phase works from the Deliverables: each objective names the one it serves, and it asks no "how" question | O2 |
| S6 | A later phase can send Understanding back on one unclear Deliverable: the designer only flags it (a line in its document, or a question), and the Engineer reopens Understanding from the chair and re-signs it (Q8) | O3 |
| S7 | Understanding, objectives and design open in their own terminal window, outside the chair. Where no window can open (over SSH, no display), the chair runs the session in its pane as today and says why; `zaf begin` in a terminal stays as it is (Q9) | O4 |

## Out of scope

| What | Why it's out | Later (a release, or never) |
|---|---|---|
| The rounds (CI once per round, the reconciliation step; draft in `../0.6.3/rounds-draft.md`) | moved on from 0.6.3 ("rounds 0.6.5") | 0.6.5 |
| What 0.6.3's build showed and 0.6.3 does not fix: the scheduler dying when the chair quits, and the slow board read (the project read fetches the board one request per ticket in flight). The idle lanes are not listed: their fix landed in 0.6.3 (PR #2466). Neither fault has a bug issue or a `zaf/BUGS.md` entry yet; both are in Claude's notes of 0.6.3's build only | "Both out, later" | later |
| The chair passing clicks through to Claude, in place of an outside window (O4) | "Both out, later" | later |

## Constraints

- **No deadline** (the Engineer: "No deadline").
- **0.6.4 waits for 0.6.3's release** and builds on it ("yes waits for 0.6.3").
- **O4 reverses 0.5.3's signed goal, on the Engineer's word (Q1):** 0.5.3 put "the phases and their Claude sessions" inside zaf's UI; Understanding, objectives and design sessions now leave the chair. The chair still starts them, shows them running and asks for the signature.
- **The earlier releases' constraints carry** ("earlier constraints carry"), as 0.6.3 listed them (its Q11): projects keep working as today, and what zaf stored before still reads; breaking only if replaced in the same release; abstractions first; waits stay inside the call; deterministic, never made by a model; `sign` stays the Engineer's alone, and `ruling` stays refused to every instance but the Bookkeeper.

## Assumptions and risks

- **An open-ended interview has no fixed end.** The Engineer decides when Understanding is done ("I decide when it's done"); the AI does not end it on its own.
- **0.6.4's build is the first to run 0.6.3's Pretty phase** (0.6.3's design, By hand: "0.6.3 builds without Pretty and 0.6.4 is the first build with it"): one more opus run per task, used for the first time. The Engineer: "yes, name it". Checked by QA: it holds once 0.6.3's E14.3 lands and 0.6.3 is installed; at feature/0.6.3 ca8ce1e4 ways' manifest still lists `Task = ["implement", "ci", "review", "merge"]`.
- **zaf learns when a session in another window ends** (Q2). Unverified.
- **A manifest key 0.6.4 adds must not reach the root checkout before 0.6.4 is installed:** a running zaf refuses keys it does not know (0.6.3's same risk).

## One-way doors seen

- **A new signed release document, and the phase order (S2, S3):** zaf refuses objectives or a small release's `scope.md` without a signed Understanding. A published contract; earlier releases' folders have none and must still read (Constraints).
- **The phase's name and any key it adds to the manifest or the pack (S1, S7),** with `begin`'s list of the release's stages and `zaf status --json`'s phase value. A published contract.
- **What the outside window is handed (S7):** its profile (the Engineer's own; zaf hands over no login), its phase's environment and `ZAF_READY`'s token, which ends the session to whoever knows it. If any of that travels on the terminal's command line, other processes may read it, which 0.6.3's O6 forbids for containers ("no secret on the host's `ps`"). Unverified: whether a window opened by a terminal's launcher inherits zaf's environment, and whether other processes can read a command line here. A security boundary.
- **Who may reopen Understanding (S6, Q8).** A permission.
- **Whether a signed document records the one it was built from (O3, S6),** so a re-signed Understanding unsigns or flags objectives and design. The shape of the signature block: stored data.

## Questions for the design

- Which terminal the external window opens in, and how, on Linux and on macOS (O4).
- How objectives and design learn that a Deliverable changed (O3, S6).
- What happens to the signature if the chair is quit while a session runs in an outside window (O4, Q2).
- The words: what the new step is called next to R1 ("a Phase is a ticket's step"; `begin` calls the release's steps stages), "Deliverable" next to "delivered" and the `deliver` action, and how Deliverables are numbered beside the design's D1… Decisions. The design's vocabulary block picks them.
- The Understanding document's name, and what a small release's `scope.md` takes from its Deliverables (S2).
- What Understanding reads before it asks: the earlier releases, and drafts such as `../0.6.3/rounds-draft.md`, which is written as objectives with technology in it (O1's "no technology").
- How a later phase flags a Deliverable as unclear (O3, S6).

## Questions for the Engineer

**Q1. O4 reverses 0.5.3's signed goal that nothing the Engineer needs sits outside zaf's UI, "the phases and their Claude sessions" included. Is that a named reversal?** (C1)

- (a) **(Recommended)** Yes. Constraints records it: the sessions leave the chair; the chair still starts them, shows them running and asks for the signature.
- (b) No. 0.5.3's goal stays: the chair passes clicks through to Claude (pulled back from Out of scope), and O4 changes.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). The Engineer's own words decide it ("I prefer it to be external"; clicks passed through, "later"), and the chair keeps the rest of 0.5.3's goal. No SOLID principle decides this.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q2. What signs the document when the session runs in an outside window?** (C2)

- (a) **(Recommended)** As today: ending the session brings the chair's `Sign <path>? [Y/n]`, and the Engineer's yes signs it. O4's check says so; "zaf learns when a session in another window ends" goes to Assumptions, unverified; what happens if the chair is quit while a session runs outside goes to the design.
- (b) The outside window asks the `[Y/n]` itself after Claude exits.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). `sign` stays the Engineer's alone, and the chair already owns that prompt; single responsibility decides it: the window changes only where Claude runs, not who signs.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q3. Today a phase's model says "Ready for Exit." and runs `zaf begin ready` when it judges the document done. "I decide when it's done": for which phases?** (C3)

- (a) **(Recommended)** Understanding only: its model runs `zaf begin ready` only on the Engineer's word, and may ask whether the interview is done. Objectives and design keep today's rule.
- (b) All three: no phase's model ends its session on its own.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). The Engineer's words were about Understanding, which is open-ended; objectives and design end on a fixed point (QA, the questions answered) and are still signed by the Engineer. No principle decides this.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q4. 0.7.0's objectives are signed (2026-11-18), not a draft, and S3's refusal as written would also block reopening any older signed folder. How do S3 and S4 read?** (C4)

- (a) **(Recommended)** S3 applies only to a version whose objectives or `scope.md` are not yet signed; older folders read and reopen as today. 0.7.0 goes through Understanding when the Engineer opens it, and its signed objectives are then reopened as a change to a signed document. S4 reads "0.7.0's signed objectives".
- (b) zaf refuses design for every version after 0.6.4 that has no signed Understanding. That keys on a version number, which other projects do not share.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). The carried constraint "what zaf stored before still reads" and the rule that zaf derives state on read decide it.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q5. When are the musts checked, and does the release wait for them?** (C5)

- (a) **(Recommended)** A pre-release 0.6.4 binary hosts 0.6.5's Understanding, its objectives and the start of its design; O4 is checked in those sessions. 0.6.4 waits for them; with no deadline, nothing gives. S2 (a small release) and S4 (0.7.0) are checked when each first happens, and listed as Known at release.
- (b) 0.6.4 ships first, and the checks are listed as Known.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). 0.6.0 to 0.6.2 shipped without their must checks; 0.6.3 chose to wait for its runs (its Q12).

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q6. O2's check tests only the interview's questions, but in 0.6.3 the "how" came in through QA and Claude's pre-filled answers (its Q6, Q7). Widen it?** (C6)

- (a) **(Recommended)** O2's check adds: no question routed to the Engineer, and no pre-filled answer, settles a how; each goes to Questions for the design. And: every Deliverable has at least one objective, or an Out of scope row naming it.
- (b) Keep the check as written.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). Single responsibility decides it: objectives own the what, the design owns the how, and QA is where the two mixed. The Out of scope row lets a Deliverable wait without reopening Understanding.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q7. O1's check says the Engineer signs the record "without editing it". Do corrections asked for in the session count as edits?** (C7)

- (a) **(Recommended)** No: "without editing it by hand; corrections asked for in the session are part of the interview".
- (b) Yes, strictly: any correction fails the check.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). Playing back and correcting is how the interview works.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q8. Who may reopen Understanding (S6)?** (C8)

- (a) **(Recommended)** The designer may only flag a Deliverable as unclear (a line in its document, or a question); the Engineer reopens Understanding from the chair.
- (b) zaf reopens Understanding on the designer's flag.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). `begin` is refused to the orchestrator (0.5.5's D11) and `sign` stays the Engineer's; a flag keeps the model on its side of that line.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

**Q9. O4 is a must; what happens where no window can open (over SSH, no display)?** (C9)

- (a) **(Recommended)** S7 adds: where no window can open, the chair runs the session in its pane as today and says why; `zaf begin` in a terminal stays as it is. O4's check runs on the Engineer's Linux machine; macOS is marked unchecked unless CI covers it.
- (b) No fallback: the chair refuses to start the phase there.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). Open/closed decides it: the window is one more way to run a session, beside the pane, and "projects keep working as today" carries.

**Engineer:** (a), as recommended (2026-12-09: "All as recommended").

<!-- Step 6 replaces "— none" with each challenge routed to the Engineer, numbered Q1…, in the shape the skill's step 6 gives. -->

## QA challenges

*From a fresh `teams:designer`, 2026-12-09. It changed nothing. It read the objectives file and the documents the brief names. It read code at main@origin 31d94178 and feature/0.6.3@origin ca8ce1e4. The brief names a root CLAUDE.md, but there is none at /home/zuri/code/ai/ways/CLAUDE.md or at either head; the only one is `zaf/CLAUDE.md`, and it names no style rules. It also tried to check on this machine whether one process can read another's command line. That check was refused, so the claim stays unverified. A bare `:NN` is a line of 0.6.4/objectives.md.*

**C1. O4 reverses 0.5.3's signed goal, and the file does not say so.**
- **Source:** 0.5.3/scope.md:11 (signed 2026-11-19) says "nothing the Engineer needs, to see or to do, sits outside `zaf`'s UI: … the phases and their Claude sessions". docs/zaf-actions.md:355 says "Objectives and design are the Engineer's interviews in the chair too". The code bears out O4's premise: the chair turns on mouse capture (cli/chair/terminal.rs:72) and sends every click to its own panes, never to the session (cli/chair/run.rs:300-305).
- **Proposal:** (a) **(Recommended)** Constraints records a named reversal, as 0.6.3 did for its O5: the sessions leave the chair, and the chair still starts them, shows them running and asks for the signature. Why: this keeps the rest of 0.5.3's goal. (b) Keep 0.5.3's goal and pull "clicks passed through" back in from Out of scope. A signed goal decides this, not a SOLID principle.
- **Kind:** Engineer's call (a constraint).

**C2. "Ending the session in that window signs the document, as it does today": today, ending a session does not sign anything by itself.**
- **Source:** Today the chair owns the session's pty. It learns the session ended from the child's exit and the ready file, then asks `Sign <path>? [Y/n]` on its status line (cli/chair/session.rs:1-11, app/begin.rs:489). Once a session is ready, the chair types `/exit` into it, and quitting the chair hangs the session up (zaf/memory/domain/chair.md). A window that zaf does not own allows none of this. It is unverified whether zaf can learn that a session in another window ended, or its exit code. Carried constraint (:66): "`sign` stays the Engineer's alone".
- **Proposal:** (a) **(Recommended)** O4's check reads: "ending the session in that window brings the chair's `Sign it? [Y/n]`, as today; the Engineer's yes signs it". Add to Assumptions, unverified: "zaf learns when a session in another window ends". Add to Questions for the design: what happens to the signature if the chair is quit while a session runs outside. Why: if ending a session signed with no yes, a model that runs `zaf begin ready` would be signing, which breaks the carried constraint. (b) Ask the `[Y/n]` in the outside window after Claude exits.
- **Kind:** Engineer's call (a check).

**C3. S1's "I decide when it's done" contradicts how a phase ends today.**
- **Source:** The `objectives` and `design` actions (feature/0.6.3@origin, objectives:25, design:26) tell the model: "When you judge the document done, say "Ready for Exit." and run 'zaf begin ready': zaf then ends this session". The file says at :46 "I decide when it's done" and at :70 "the AI does not end it on its own".
- **Proposal:** (a) **(Recommended)** S1 adds: "in Understanding, the model runs `zaf begin ready` only on the Engineer's word; it may ask whether the interview is done". Also ask whether the same rule should hold for objectives and design. (b) Understanding keeps today's rule. The Engineer's own words decide this, not a principle.
- **Kind:** Engineer's call (a scope line).

**C4. S3 and S4 collide with 0.7.0's signed objectives and with "what zaf stored before still reads".**
- **Source:** 0.7.0/objectives.md:1-4 is signed (`signed: 2026-11-18T08:05:43Z`). It is not a draft, as S4 calls it, and its title still reads "Release 0.6.0 objectives". zaf works out the phase due from the folder alone (`phase_due`, app/release.rs:222): signed objectives make design due, so S3's refusal "to start objectives" never fires for 0.7.0. Meanwhile `--phase objectives` reopens a signed document (app/begin.rs:103-107). As written, S3 would refuse that reopen in every older folder, 0.6.3's included.
- **Proposal:** (a) **(Recommended)** S3 applies only to a version whose objectives (or scope) are not signed yet. A folder with signed objectives reads as today, and reopening it works as today. 0.7.0 goes through Understanding because the Engineer opens it by name, and its objectives are then reopened as a change to a signed document. S4 says "0.7.0's signed objectives". Why: the carried constraint and the derive-on-read rule. (b) zaf refuses design for every version after 0.6.4 that has no signed Understanding. That rule keys on a version number, which other projects' numbering does not share.
- **Kind:** Engineer's call (a scope line, a constraint).

**C5. The file does not say when the musts are checked, or what the release waits for.**
- **Source:** :40 says "0.6.5's Understanding, objectives and design are where O1 to O3 are checked", but O4 has no host. The skill says "the release instance runs each must's check before it merges the version" (SKILL.md:9). 0.6.0, 0.6.1 and 0.6.2 each shipped without their must checks (0.6.3's C14 and Q12). No check tests S2 (a small release) or S4 (0.7.0).
- **Proposal:** (a) **(Recommended)** A pre-release 0.6.4 binary hosts 0.6.5's Understanding, its objectives and the start of its design, and O4 is checked in those sessions. 0.6.4 waits for them; with no deadline, nothing gives. S2 and S4 are either checked by hand on the next small release and on 0.7.0, or marked unchecked. (b) 0.6.4 ships first, and the checks are listed as Known.
- **Kind:** Engineer's call (a check, what gives).

**C6. O2's check tests only the interview's questions, but most of the designing came from somewhere else, and it leaves no way to put a Deliverable off.**
- **Source:** The skill already sends every "how" answer to Questions for the design (SKILL.md:59). In 0.6.3 the "how" arrived through QA and Claude's pre-filled answers: Q6 (keep one `setup-token` token, handed out only by the launcher) and Q7 (Work, then Pretty, then the CI wait, then the merge) (0.6.3/objectives.md:168-185). Also, "every Deliverable has at least one objective" means the only way to put a Deliverable off is to reopen Understanding.
- **Proposal:** (a) **(Recommended)** O2's check gains: "no question routed to the Engineer, and no pre-filled answer, settles a how; each goes to Questions for the design". It also reads: "every Deliverable has at least one objective, or an Out of scope row naming it". Why: single responsibility, since objectives own the what and the design owns the how, and QA is where the two mixed. (b) Keep the check as written.
- **Kind:** Engineer's call (a check).

**C7. O1's "signs it without editing it" is ambiguous.**
- **Source:** In the objectives interview, playing a section back and correcting it is the method (SKILL.md:55). As written, one spoken correction could fail O1.
- **Proposal:** (a) **(Recommended)** The check reads "without editing it by hand; corrections asked for in the session are part of the interview". (b) Keep it strict: any correction fails the check.
- **Kind:** Engineer's call (a check).

**C8. S6 may let a model reopen a phase. That is a permission, and it is not listed as a door.**
- **Source:** O3's check says "the Engineer or the designer flags a Deliverable as unclear. Understanding reopens". 0.5.5's D11 refuses `begin` from the orchestrator (0.5.5/design.md:196), and docs/zaf-actions.md:355 says "the orchestrator never begins them".
- **Proposal:** (a) **(Recommended)** The designer may only flag, with a line in its document or a question; the Engineer reopens Understanding from the chair. Add a door: "who may reopen Understanding (S6): a permission". Why: D11 and "`sign` stays the Engineer's alone". (b) zaf reopens Understanding on the designer's flag.
- **Kind:** Engineer's call (a scope line).

**C9. O4 is a must, but nothing says what happens where no window can open.**
- **Source:** The carried constraint "projects keep working as today". The chair can run over SSH or on a machine with no display; whether a window can open there is unverified. The only design question at :81 asks which terminal to use on Linux and macOS. `zaf begin` in a terminal already gives Claude that terminal, with no zaf screen in between (cli/begin.rs:3-5; app/actions/run.rs:258, `OnTerminal`).
- **Proposal:** (a) **(Recommended)** S7 adds: "where no window can open, the chair runs the session in its pane as today and says why; `zaf begin` in a terminal stays as it is". O4's check names the platform it runs on (the Engineer's Linux machine), and macOS is either checked by CI or marked unchecked. Why: open/closed, since the window is one more way to run a session, next to the pane. (b) No fallback: the chair refuses to start the phase.
- **Kind:** Engineer's call (a scope line; whether a must fits a constraint).

**C10. A re-signed Understanding cannot reach the documents built on it. This is stored data, and it is not a door yet.**
- **Source:** O3 says "objectives and design pick up the change". Today a signature block covers one document (`DocumentSignature::sign`, app/begin.rs), and `phase_due` reads each document's own block. Nothing records which Understanding a signed objectives rests on. The skill only lists the dependent parts for the Engineer (SKILL.md:38).
- **Proposal:** Add a door: "whether a signed document records the one it was built from, so a re-signed Understanding unsigns or flags objectives and design: the shape of the signature block, stored data". Add a Question for the design: how objectives and design learn that a Deliverable changed.
- **Kind:** traceability.

**C11. The third door names a login that never travels, and misses the one value that should stay secret.**
- **Source:** Both actions run `claude` in "the Engineer's own profile: CLAUDE_CONFIG_DIR stays as the Engineer's shell has it" (objectives:32-33, design:44-45), so zaf hands over no login. What zaf does hand over is the phase environment and `ZAF_READY`, whose file name holds a token "no one can guess", so that "no file or link left there beforehand can stand in for it" (app/begin.rs:168, :176). Whoever knows that token can end the session early. Two things are unverified: whether a window opened by a terminal's launcher inherits zaf's environment, and whether other processes can read a command line here. For the second, the project's own 0.6.3 O6 is the source, not a check by QA.
- **Proposal:** The door reads "its profile (the Engineer's own), its phase's environment and `ZAF_READY`'s token". Add the inheritance question as unverified.
- **Kind:** wording.

**C12. The Pretty assumption, checked: it holds only after 0.6.3's last epic lands.**
- **Source:** :71. The quote is from 0.6.3/design.md:1623, in the Risks block under "## By hand". At ca8ce1e4, ways' `.zaf.toml:142-144` still reads `Task = ["implement", "ci", "review", "merge"]`, with no `[roles.pretty]`. The manifest change is still to land (E14.3, D65, D67). 0.6.3's own risk applies here too: a running zaf refuses manifest keys it does not know.
- **Proposal:** Mark it "holds once E14.3 lands and 0.6.3 is installed (not yet at ca8ce1e4)". Add a risk: any manifest key 0.6.4 adds must not reach the root checkout before 0.6.4 is installed.
- **Kind:** wording.

**C13. The two faults moved to "later" have no record.**
- **Source:** :59. Neither fault is in `zaf/BUGS.md` at ca8ce1e4, whose entries are 1, 4, 7, 8, 10 and 12. Claude's notes of the 0.6.3 build, a memory note and not a paper, call the first "not yet proven in code" and the second "not fixed, not in 0.6.3". QA did not search the board.
- **Proposal:** Say where each fault is recorded (a bug issue or a BUGS.md entry), so "later" has somewhere to point.
- **Kind:** traceability.

**C14. The new words collide with existing ones.**
- **Source:** Ruling R1 (zaf/memory/decisions/scheduler-rulings.md:16): a Phase is a ticket's step, "one word per thing". `begin` already calls the release's steps "stages" (docs/zaf-actions.md:145, "the release's four stages"), so Understanding would be a fifth. "Deliverable" sits next to "delivered" (vocabulary.md:46) and the `deliver` action. Deliverables numbered D1 and up would clash with the design's Decisions, which 0.6.3 numbers D1 to D79.
- **Proposal:** The design picks the words in its vocabulary block, with R1 in view; nothing in the Engineer's text changes. The second door also names `begin`'s stage list and `zaf status --json`'s phase value (app/release.rs:85-98).
- **Kind:** traceability.

**C15. Small consistency points.**
- **Source:**
  - The Summary's "constraint that bites hardest" includes the Pretty run, which the file lists under Assumptions, not Constraints.
  - Why says "the design phase as it is today", yet O3 and O4 both change the design phase.
  - S2 does not say what a small release's `scope.md` takes from the Deliverables.
  - Three things are not parked: the Understanding document's name; what Understanding reads before it asks (0.6.5 already has `rounds-draft.md`, written as objectives with technology in it, which bears on O1's "no technology"); and how a later phase flags a Deliverable.
- **Proposal:** Align the Summary and Why with the sections, and park the four points above as Questions for the design.
- **Kind:** wording.

## QA resolutions

1. **C1:** routed to the Engineer as Q1.
2. **C2:** routed to the Engineer as Q2.
3. **C3:** routed to the Engineer as Q3.
4. **C4:** routed to the Engineer as Q4 (S4's "draft" is corrected there, since the fix changes what S4 asks).
5. **C5:** routed to the Engineer as Q5.
6. **C6:** routed to the Engineer as Q6.
7. **C7:** routed to the Engineer as Q7.
8. **C8:** the door is resolved (One-way doors seen: who may reopen Understanding); who may reopen it is routed to the Engineer as Q8.
9. **C9:** routed to the Engineer as Q9.
10. **C10:** resolved: a door (whether a signed document records the one it was built from) and a Question for the design (how objectives and design learn that a Deliverable changed).
11. **C11:** resolved: the third door now names the Engineer's own profile, the phase's environment and `ZAF_READY`'s token, with the two unverified points.
12. **C12:** resolved: the Pretty assumption says when it holds (0.6.3's E14.3 landed and 0.6.3 installed), and the manifest-key risk is added.
13. **C13:** resolved: the Out of scope row says neither fault has a bug issue or a BUGS.md entry yet. Filing them is left to the Engineer.
14. **C14:** resolved: the words go to Questions for the design, and the second door names `begin`'s stage list and `zaf status --json`'s phase value. The Engineer's text is unchanged.
15. **C15:** resolved: the Summary separates the constraint from the risk; Why now quotes the Engineer ("the phase that already exists") instead of "as it is today"; the four unparked points are in Questions for the design.

## Signed

2026-12-09 · the Engineer answered every question ("All as recommended"); zaf takes the signature when the Engineer ends this session.
