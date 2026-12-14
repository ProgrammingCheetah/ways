---
signed: 2026-12-09T22:21:14Z
hash: 4a552323e22a02a22f986928763bd545c75e35256e2cab80acc3920197cb71a9
---
# Release 0.6.4 design: Understanding, a phase before objectives

2026-12-09 · Written by Claude (the Designer) from the signed `objectives.md` and zaf's code at `feature/0.6.3` 3802d600 (0.6.3 under build; 0.6.4 builds on its release) · **Draft until the Engineer signs it.**

## Summary

**What changes, by objective.**

- **O1, every release begins with Understanding.** A new first stage. Its session is an open interview that writes `understanding.md`: what Claude understood, the paths it suggested and which you took, and the Deliverables, numbered DL1, DL2… in your words. Its model ends the session only when you say so. zaf will not start objectives, or a small release's `scope.md`, until Understanding is signed. Folders whose objectives are already signed read as today.
- **O2, objectives come from the Deliverables.** The objectives session takes `understanding.md` as its input. Each objective names the Deliverables it serves, and the session asks no "how" question. zaf refuses to sign objectives that leave a Deliverable out, unless an Out of scope row names it.
- **O3, going back to Understanding.** The designer flags a Deliverable with one line, `Unclear: DL3: <why>`. zaf shows the flag, and a document holding one cannot be signed. You reopen Understanding on that Deliverable, from the chair or with `zaf begin`. Once you re-sign it, the objectives and then the design are due again. zaf works this out from the signed times and stores nothing new.
- **O4, sessions in their own window.** The chair opens Understanding, objectives and design in a new terminal window (Ghostty here), so your clicks reach Claude. The chair shows the session as running. When the session ends, the chair asks `Sign <path>? [Y/n]` as today. Where no window can open, the session runs in the chair's pane as today, and the chair says why. If you quit the chair, the session keeps running, and the chair asks for the signature when you next open it.

**Five epics** (E1 to E5), filed unsigned as #2565 to #2569: the Understanding stage; the pack's three phase sessions; Deliverables in zaf; the outside window; the records.

**By hand:** the checks run in 0.6.5's sessions, on a pre-release 0.6.4 binary, as the objectives' Q5 set. No manifest key is added, so the objectives' manifest-key risk does not arise.

**Questions for you: six** (Q1 to Q6): how a change to Understanding reaches the documents built on it; how a Deliverable is flagged; whether zaf checks the trace; quitting the chair during a session; the words; and what Understanding reads first. All six were answered as recommended on 2026-12-09, and the eight calls were kept.

<details>
<summary><b>Picture: a release's stages</b></summary>

```
 Understanding ──▶ Objectives ──▶ Design ──▶ Epics ──▶ Build
 understanding.md   objectives.md   design.md
                    (or scope.md)       │
       ▲                                │ Unclear: DL3
       └─────── you reopen on DL3 ◀─────┘
```

Re-signing Understanding makes the objectives due again, and then the design (D14).

</details>

<details>
<summary><b>Picture: a session in its own window</b></summary>

```
 chair ──writes──▶ hand-off record (mode 600)
   │ runs window-open
   ▼
 new window ──▶ zaf begin window ──▶ claude
                     │ writes: running, then ended
 chair ◀── watches ──┘
   │
   ▼
 Sign <path>? [Y/n]   (the chair's status line)
```

The ready token lives in the record and the session's environment, never on a command line.

</details>

## Questions for the Engineer

Each question gives its options, Claude's pick first, then Claude's answer. You answer on the **Engineer:** line.

**Q1. How does a re-signed Understanding reach the objectives and design built on it? (a one-way door from the objectives: "Whether a signed document records the one it was built from")** Today each signature block covers its own document only (`domain/document_signature.rs`). A key the block does not know reads as malformed (`take`, "unknown key"), so an older zaf would read a new key as a broken block.

- (a) **(Recommended)** zaf works it out from the signed times, storing nothing new. In a folder with a signed `understanding.md`, objectives signed before the Understanding are due again, and a design signed before the objectives is due again. A stale document is asked about and signed again even when the session changed nothing.
- (b) The signature block records the hash of the document it was built from (`from: understanding.md <hash>`). This is exact, but it changes stored data, and 0.6.3's zaf reads such a block as malformed.
- (c) Nothing automatic. After a re-signed Understanding, the chair says "reopen the objectives", and you do.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). Your rule that zaf derives state on read decides it, together with "what zaf stored before still reads". The times are already in every block. A re-signed Understanding is always a changed one, because a signed document is never asked again unless it was edited.

**Engineer:** (a), as recommended (2026-12-09).

**Q2. How does a later phase flag a Deliverable as unclear? (the objectives' design question "How a later phase flags a Deliverable as unclear")**

- (a) **(Recommended)** With a line of its own in its document, `Unclear: DL<n>: <why>`. zaf reads it. `zaf status`, the hub and the chair list it with the way on (reopen Understanding on DL<n>). A document holding such a line cannot be signed until the line is gone.
- (b) With a question in the document's Questions for the Engineer. zaf reads nothing.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). The carried constraint "deterministic, never made by a model" decides it: a fixed line is something code can read, and it cannot be signed past by mistake. It is still only a flag: you reopen Understanding (objectives Q8).

**Engineer:** (a), as recommended (2026-12-09).

**Q3. Does zaf check, at signing, that the objectives trace to the Deliverables? (O2's check)**

- (a) **(Recommended)** Yes. zaf refuses to sign `objectives.md` (or a small release's `scope.md`) while a Deliverable is named in no objective row and in no Out of scope row, or while an objective row names no Deliverable, or names one that does not exist. The refusal lists each fault, as the design's missing-paths refusal does today. A folder with no `understanding.md` is not checked.
- (b) No. The skill asks for the trace, and you check it by eye.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). Your rule "zaf: automate, do not read" decides it. The trace is pure text, so code can check it every time. The "no how" half of O2 cannot be checked by code; it stays the skill's job, and you check it in 0.6.5's objectives.

**Engineer:** (a), as recommended (2026-12-09).

**Q4. You quit the chair while a session runs in its own window. What happens? (the objectives' design question "What happens to the signature if the chair is quit")**

- (a) **(Recommended)** The session keeps running: the window is not the chair's. When it ends, it writes so in its hand-off record. The next chair you open on that project, or `zaf begin --version <v>` in a terminal, asks `Sign <path>? [Y/n]` first. A session still running is shown as running and watched.
- (b) Quitting asks first, then ends the window's session, as quitting ends the pane's session today.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). Single responsibility decides it: the window owns the session, and the chair owns the signature. With (b), an hour-long interview is lost to one keypress. Nothing is stored beyond the record, which the session itself writes.

**Engineer:** (a), as recommended (2026-12-09).

**Q5. The words. (the objectives' design question about naming)**

- (a) **(Recommended)** The document is `understanding.md`, and Deliverables are numbered `DL1`, `DL2`… They are never renumbered: a Deliverable that is dropped keeps its line, marked "(dropped)". In code the stage stays a `Phase` as today, because `zaf status --json` already publishes "objectives" and "design" as phase values; prose calls the five steps "stages", as `begin` does.
- (b) The document is `deliverables.md`, and they are numbered `W1`, `W2`… ("what you will have").

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). One word per thing (R1): the stage, its document and its action all say "understanding", as objectives and design do. `DL` cannot be confused with the design's D1… Decisions or with 0.5.3's F numbers. "Deliverable" stays your word. The vocabulary block says how it differs from the `deliver` action.

**Engineer:** (a), as recommended (2026-12-09).

**Q6. What does Understanding read before it asks? (the objectives' design question "What Understanding reads before it asks")**

- (a) **(Recommended)** Three things: the release folder's drafts (such as 0.6.5's copy of `rounds-draft.md`); the previous release's signed papers, with their Known-at-release lists; and the open bug issues. It reads them as material to ask you about, never as answers. A draft written as objectives with technology in it becomes questions about what it lets you do or see.
- (b) Only what you say in the interview.

**Claude's answer (2026-12-09; the Engineer adjusts):** (a). You asked it to "suggest paths" and "bounce ideas around", which needs material to work from. Reading drafts only as questions keeps O1's "no technology" in the Deliverables. No SOLID principle decides this.

**Engineer:** (a), as recommended (2026-12-09).

## Calls Claude made, kept by the Engineer

Each is a decision below. The Engineer kept all eight as written (2026-12-09).

1. **No manifest key** (D15, D22). The window is an action a machine may replace, and Understanding is one more pack action, like objectives. The objectives' manifest-key risk does not arise.
2. **The window opens the chair's own zaf binary** (D17), so a pre-release 0.6.4 binary hosts its own sessions (objectives Q5).
3. **The ready token stays off every command line** (D16). It is kept in a mode-600 record. Checked on this machine: `/proc/<pid>/cmdline` is readable by everyone (`r--r--r--`), and `/proc/<pid>/environ` only by its owner (`r--------`). So the record gives the same protection the environment gives today.
4. **A ready session in the window is ended by a hang-up** (D18), the signal the chair already sends when it quits. Today the chair types `/exit` into a session it owns; nothing can type into another window.
5. **The window has ten seconds to take its session** (D20). After that, the chair takes it back and runs the session in its pane.
6. **The terminal order** (D22): `$TERMINAL`, then `xdg-terminal-exec`, then the first installed of Ghostty, kitty, Alacritty, foot, WezTerm, Konsole, GNOME Terminal and xterm. On macOS, Terminal.app (unchecked, objectives Q9).
7. **A reopen names one Deliverable, and zaf does not police the others** (D12). The session is told to change that Deliverable alone. Its record gains a Changes line, which objectives and design read.
8. **What zaf checks in the Understanding** (D8): a Deliverables section with at least one Deliverable, no id twice, and nothing in backticks inside that section. Whether a word is a technology cannot be read by code.

## Goals and non-goals

| Objective | Met by | Epics |
|---|---|---|
| O1 every release begins with Understanding | D1 to D9 | E1, E2, E3 |
| O2 objectives come from the Deliverables | D10, D11 | E2, E3 |
| O3 a later phase can reopen Understanding | D12 to D14 | E2, E3 |
| O4 sessions in their own window | D15 to D23 | E4 |

Out of scope, as the objectives list it: the rounds (0.6.5), the scheduler dying when the chair quits, the slow board read, and the chair passing clicks through. Neither fault has a bug issue yet; filing them is left to you (objectives, C13).

<details>
<summary><b>The questions for the design, answered</b></summary>

| Parked in the objectives | Answered by |
|---|---|
| Which terminal the window opens in, and how, on Linux and macOS | D22, call 6 |
| How objectives and design learn that a Deliverable changed | Q1; D14 |
| What happens to the signature if the chair is quit | Q4; D21 |
| The words: the step's name, "Deliverable", their numbering | Q5; D1, D2, D8 |
| The Understanding document's name; what `scope.md` takes from it | Q5; D2, D9 |
| What Understanding reads before it asks | Q6; D7 |
| How a later phase flags a Deliverable | Q2; D13 |

| One-way door in the objectives | Decided by |
|---|---|
| A new signed document and the phase order (S2, S3) | D2, D3, D4 |
| The phase's name and any key it adds; `begin`'s stages; `status --json`'s value | D1; no key (call 1) |
| What the outside window is handed (S7) | D16, D17 |
| Who may reopen Understanding (S6) | D12: the Engineer, through `begin`'s guard |
| Whether a signed document records the one it was built from | Q1; D14 |

</details>

<details>
<summary><b>Decisions D1 to D23</b> (the design itself)</summary>

Paths are under `zaf/src/` unless they say otherwise, read at `feature/0.6.3` 3802d600.

### O1: the Understanding stage (E1, E2, E3)

**D1. A first stage, Understanding.** `release::Phase` (`app/release.rs:85`) gains `Understanding`, before `Objectives`. `Phase::name` and `begin::phase_word` give `"understanding"`, the value `zaf status --json` carries. `begin` draws five stages: Understanding, Objectives, Design, Epics, Build (`cli/begin.rs:436`, `STAGES`). Its words are "you say what you want; Claude asks until it knows, and writes down the Deliverables; you sign". The code keeps the word "phase" for these, because "objectives" and "design" are already published values (Q5).

**D2. Its document is `understanding.md`** in the release folder (Q5), with the same signature block. `ReleaseFolder` gains `understanding_document()`.

**D3. The phase due (S3, objectives Q4).** `phase_due` (`app/release.rs:222`) reads:

1. Objectives (or `scope.md`) signed: as today, then the chain (D14).
2. Otherwise, Understanding signed: objectives are due.
3. Otherwise: Understanding is due.

A folder whose objectives or `scope.md` are signed never has Understanding due, so older folders read as today. A folder with `signoff.md`, and a released version, are skipped as today (`due_releases`, `app/release.rs:526`). Checked against ways' folders: no unreleased folder changes stage. 0.5.0's unsigned `scope.md` is tagged `zaf-v0.5.0`, and 0.6.4 and 0.7.0 have signed objectives.

**D4. What `begin` opens.** `--phase understanding` opens Understanding at any time: to reopen it, and for 0.7.0, whose objectives are signed (S4). `--phase objectives` is refused while neither the objectives nor the Understanding is signed: "Understanding comes first: run `zaf begin --version <v>`". `--phase design` is as today. The chair's `o` follows the phase due. `spawn start`'s check (`check_signed`, `app/build.rs:370`) names `understanding.md` when that is what is due.

**D5. Its output.** `missing_after` (`app/begin.rs:399`) for Understanding: `understanding.md` with a body that is not empty, and the shape check (D8). After a signed Understanding, the chair says objectives are due next, as it does after objectives today (`cli/chair/session.rs:511`).

**D6. The inputs.** The objectives phase's `ZAF_PHASE_INPUT` is `understanding.md` when the folder holds one (`phase_env`, `app/begin.rs:148`; today objectives have no input). In an older folder it has none. The design's input stays the objectives. Its header also names `understanding.md` and the flag line (D13).

**D7. The `understanding` action and skill.** A pack action like `objectives` (`plugins/teams/actions/objectives`): `claude --agent teams:designer "/teams:understanding <v>"` in your own profile, with a phase header. The header says: write `understanding.md`; zaf takes the signature; **run `zaf begin ready` only when the Engineer says the interview is done, and you may ask whether it is** (objectives Q3); and, when reopened, `Deliverable: DL<n>` (D12). A new skill, `teams:understanding`, runs the interview with no fixed sections: each question follows the last answer, it bounces ideas and suggests paths, and it reads first what Q6 names. Corrections you ask for in the session are part of the interview (objectives Q7).

**D8. The record's shape.** `understanding.md` has four sections: What I understood; Paths suggested (each marked taken or not, in your words); Deliverables; Changes (one line per reopen). Each Deliverable is a line `- **DL<n>.** <your words>`. Ids are never reused or renumbered; a dropped one keeps its line, marked "(dropped)". At signing, zaf checks only what code can (call 8): the `## Deliverables` heading, at least one Deliverable, no id twice, and no backticked span in that section, since a file name or a command is a how. Each failure is a `Completion::Missing` line, so the document is not signed.

**D9. A small release** goes Understanding, then `scope.md` (S2). Each `S<n>` row names the Deliverables it serves, and the same trace check runs (D11).

### O2: objectives from the Deliverables (E2, E3)

**D10. The objectives session works from the Deliverables (S5).** The `objectives` action's header gives `understanding.md` as its input. The `teams:objectives` skill and its template add a "Serves" column naming Deliverables to each objective, and ask no "how" question. Any how that comes up, from the interview, QA or a pre-filled answer, goes to Questions for the design (objectives Q6). When `objectives.md` is already there, the session is a change: it reads the Understanding's Changes section and changes only what that touches.

**D11. The trace, checked at signing (Q3).** Before `objectives.md` or `scope.md` is asked about, zaf refuses when:

- a Deliverable that is not dropped is named in no objective row (first cell `O<n>`; in `scope.md`, `S<n>`) and nowhere under `## Out of scope`;
- an objective row names no Deliverable;
- a row names an id that `understanding.md` does not hold.

It runs where the design's refusal runs today (`complete_phase_checked`, `app/begin.rs:454`). A folder with no `understanding.md` is not checked.

### O3: back to Understanding (E2, E3)

**D12. Reopening on one Deliverable (S6, objectives Q8).** In a terminal: `zaf begin --version <v> --phase understanding --deliverable DL<n>`. In the chair: a palette entry, "reopen Understanding on a Deliverable", lists the Deliverables read from `understanding.md`, flagged ones first. The id travels as `ZAF_DELIVERABLE`: `PhaseEnv` (`app/actions/run.rs:463`) gains `deliverable`. An id the document does not hold is refused. `begin`'s guard refuses every instance, so only you reopen. The session changes that Deliverable alone unless you widen it, and it adds a Changes line. zaf does not police the rest (call 7).

**D13. The flag (Q2).** A line that starts `Unclear: DL<n>: <why>`, in `objectives.md` or `design.md`. zaf reads it. `zaf status`, the hub's next list and the chair's inbox show "release <v>: the design flags DL<n> as unclear", with the way on. A document holding one is not signed; the refusal names the line. The `design` action's header and the designer agent say how to flag, and that the designer only flags.

**D14. The chain (Q1).** Derived on each read, only in a folder whose `understanding.md` is signed:

- objectives signed before the Understanding was signed: objectives are due ("the Understanding changed since");
- otherwise, a design signed before the objectives were: the design is due.

`complete_phase` asks about a stale document even when its block still holds, and signs it again on yes, so an unchanged document can be confirmed. Today a signed document is not asked about (`app/begin.rs:483`). `spawn start` refuses on a stale document as on an unsigned one. A build already running goes on, since only `start` checks.

### O4: the outside window (E4)

**D15. Where sessions run.** From the chair, Understanding, objectives and design open in a new terminal window, which the chair asks the `window-open` action for. The pane is the fallback (D20). `zaf begin` in a terminal is unchanged: Claude gets that terminal, as today (objectives Q9). Nothing else moves. The chair's mouse capture stays as it is: the window is a plain terminal, so clicks reach Claude there.

**D16. The hand-off record.** The chair writes `<state>/begin/<version>/<phase>.<handle>.window`: JSON, mode 600, in a folder of mode 700, written whole (temporary file, then rename). It holds the root, the version, the phase, the phase's environment (the ready file and `ZAF_DELIVERABLE` included) and a state: handed, then running (pid, time), then ended (exit code, or hung up, and time). The handle is 16 hex digits from `begin::session_token`, and is not the ready token. That token is in the record and in the session's environment, never on a command line (call 3).

**D17. The command.** `window-open <zaf> begin window <record>`. `<zaf>` is the chair's own binary (`std::env::current_exe`), so the window runs the same zaf as the chair (call 2).

**D18. `zaf begin window <record>`.** It runs only in the window:

- Refused inside an instance and without a terminal, by `begin`'s guard (`app/begin.rs:89`).
- Claims the record by renaming it; a record claimed or taken back is refused with "zaf's chair took this session back".
- Runs the phase's action on its own terminal (`Terminal::Present`) with the phase's environment, and writes its pid.
- Once the ready file is there and a moment has passed for "Ready for Exit." to show, ends the session with a hang-up (call 4).
- When the window is closed, still writes the end.
- Writes the end, prints "Ended: zaf's chair asks for the signature" and exits with the action's code.

It signs nothing (objectives Q2).

**D19. The chair's window run.** `cli/chair/session.rs` gains a window run beside its pty run: one more way to run a session (open/closed). The phase's thread writes the record, runs `window-open`, waits for the claim, then reads the record and checks the pid with `process::alive` on each poll. An ended record, or a pid that has died, ends the run. From there it is as today: `leads_to_sign`, then `complete_phase_checked`, whose `[Y/n]` the chair asks on its status line. The phase pane says "running in its own window" with the pid; no key is typed to Claude.

**D20. The fallback (S7, objectives Q9).** The chair runs the session in its pane, as today, when `window-open` is missing, exits 3 ("no window here"), fails, or its window has not claimed the record within ten seconds (call 5). In that last case the chair takes the record back by renaming it first. The status line says why, in the action's own sentence.

**D21. The chair quit, and opened again (Q4).** The window is started with `setsid`, so quitting the chair leaves it running. At start, the chair reads the records of each version, and so does `zaf begin` in a terminal:

- a running record is shown as running and watched;
- an ended record whose document is unsigned is asked about (`Sign <path>? [Y/n]`) before anything else.

A record is removed once its question is answered. All of this is derived from the records.

**D22. The `window-open` action** is a machine-tier pack action, like `login`; a machine may replace it. On Linux, it tries `$TERMINAL`, then `xdg-terminal-exec`, then the first installed of Ghostty, kitty, Alacritty, foot, WezTerm, Konsole, GNOME Terminal and xterm, each given the command in its own form. It starts the window with `setsid` and returns at once. It exits 3 with one sentence when neither `WAYLAND_DISPLAY` nor `DISPLAY` is set, or when no terminal is found. On macOS it uses Terminal.app through `osascript`, unchecked. This machine runs Ghostty 1.4.0 on KDE Wayland; Ghostty's help documents `-e <command>`.

**D23. What the Engineer sees.** In the chair, `o` opens the window and the phase pane says where the session is. When the session ends, the sign question comes up on the status line, as today. There is nothing new to learn in the window: it is Claude in a terminal.

### Modules

| Id | Where | What it owns | New or changed |
|---|---|---|---|
| M1 | `app/release.rs`, `app/build.rs` | the stages, the phase due, the chain (D1 to D4, D14) | changed |
| M2 | `app/begin.rs`, `cli/begin.rs`, `cli.rs` | what `begin` opens and signs; `--deliverable`; `begin window` (D4, D5, D12, D18) | changed |
| M3 | `domain/deliverables.rs` (new), `domain.rs` | reading Deliverables and flags; the shape and the trace (D8, D11, D13) | new |
| M4 | `app/begin/window.rs` (new), `cli/begin/window.rs` (new) | the hand-off record and `zaf begin window` (D16 to D18) | new |
| M5 | `cli/chair/session.rs`, `cli/chair/model/phase.rs`, `cli/chair/panes/phase.rs`, `cli/chair/palette.rs` | the chair's window run, fallback, adoption; the reopen entry (D12, D19 to D21) | changed |
| M6 | `app/status.rs`, `app/hub/next.rs`, `app/hub/state.rs`, `cli/epic.rs` | the screens: Understanding due, flags (D1, D13) | changed |
| M7 | `app/actions/run.rs` | `PhaseEnv` and `ZAF_DELIVERABLE` (D12) | changed |
| M8 | `plugins/teams/actions/{understanding,objectives,design,window-open}`, `plugins/teams/skills/{understanding,objectives}/`, `plugins/teams/agents/designer.md`, `zaf/tests/pack_actions.rs` | the pack (D7, D10, D13, D22) | new, changed |
| M9 | `docs/zaf-actions.md`, `zaf/assets/interface.md`, `zaf/memory/domain/{chair,vocabulary}.md` | the records | changed |

### Interfaces

| Id | Interface | Shape |
|---|---|---|
| I1 | **The stage** (external, a one-way door) | `zaf status --json` phase value `"understanding"`; `begin` draws five stages |
| I2 | **The document** (external, a one-way door) | `understanding.md` with a signature block; `## Deliverables` lines `- **DL<n>.** <words>`, `(dropped)` kept |
| I3 | **The flag line** (external) | `Unclear: DL<n>: <why>` at the start of a line in `objectives.md` or `design.md` |
| I4 | **The verbs** (command lines) | `zaf begin --version <v> --phase understanding [--deliverable DL<n>]`; `zaf begin window <record>` (terminal only; not an MCP tool) |
| I5 | **The phase environment** (external: actions read it) | `ZAF_DELIVERABLE=DL<n>` when reopened; `ZAF_PHASE_INPUT` for objectives is `understanding.md` |
| I6 | **The `window-open` action** (external: a machine may replace it) | args: the command to run; exit 0 once the window is asked for and detached; exit 3 with one sentence where no window can open |
| I7 | The hand-off record (zaf's own) | `<state>/begin/<v>/<phase>.<handle>.window`, JSON, mode 600 |
| I8 | **The `understanding` action** (external) | like `objectives`: `terminal: yes`, a phase header, `claude --agent teams:designer` |

### Data shapes

- **A release folder** gains `understanding.md`. A folder with signed objectives and no Understanding reads as today.
- **The signature block** is unchanged (Q1).
- **The state folder** gains the hand-off records under `begin/<version>/`, beside the ready files.
- **The manifest** gains nothing.

</details>

## Vocabulary

The release's names. Areas are parts of the system in words.

```toml vocabulary
[areas]
"release-stages" = "the stages of a release (understanding, objectives, design, epics, build), the phase due and the chain"
"begin" = "zaf begin: what it opens, refuses, checks and signs"
"deliverables" = "reading the Deliverables (DL1...) of understanding.md, the Unclear flag lines, the shape and the trace; not the deliver action"
"signing-checks" = "the refusals run before a release document is asked to be signed"
"begin-window" = "the hand-off record and zaf begin window"
"chair-window" = "the chair's run of a phase session in a window, its fallback to the pane, and adoption at start"
"chair-palette" = "the chair's command palette and its reopen entry"
"screens" = "what zaf status, the hub's next list and the chair's inbox show"
"phase-env" = "the environment a release phase's action runs with"
"pack-actions" = "the pack's action files"
"pack-skills" = "the pack's skills and their templates"
"pack-agents" = "the pack's agent files"
"docs" = "the design pages under docs and the interface page"
"memory" = "zaf's memory notes"

[names."stage.understanding"]
signature = "pub enum Phase { Understanding, Objectives, Design, Nothing } impl ReleaseFolder { pub fn understanding_document(&self) -> PathBuf }"
epic = 2565

[names."signed-at"]
signature = "pub fn signed_at(path: &Path) -> Option<SystemTime>"
epic = 2567

[names."deliverables"]
signature = "text_newtype! { DeliverableId } pub struct Deliverable { pub id: DeliverableId, pub words: String, pub dropped: bool } pub fn deliverables(understanding: &str) -> Vec<Deliverable>; pub fn unclear_lines(document: &str) -> Vec<(DeliverableId, String)>"
epic = 2567

[names."deliverables.shape"]
signature = "pub fn shape_faults(understanding: &str) -> Vec<String>"
epic = 2567

[names."deliverables.trace"]
signature = "pub enum RowKind { Objective, Scope } pub fn trace_faults(deliverables: &[Deliverable], document: &str, rows: RowKind) -> Vec<String>"
epic = 2567

[names."phase-env.deliverable"]
signature = "pub const DELIVERABLE_VAR: &str = \"ZAF_DELIVERABLE\"; impl PhaseEnv { pub fn with_deliverable(self, id: DeliverableId) -> Self }"
epic = 2567

[names."window-record"]
signature = "pub enum WindowState { Handed, Running { pid: u32 }, Ended { code: Option<i32> } } pub struct WindowRecord { pub root: PathBuf, pub version: String, pub phase: Phase, pub env: PhaseEnv, pub state: WindowState } pub fn hand(state_dir: &Path, record: &WindowRecord) -> std::io::Result<PathBuf>; pub fn claim(path: &Path) -> Result<WindowRecord, WindowRefusal>; pub fn withdraw(path: &Path) -> bool; pub fn records(state_dir: &Path, version: &str) -> Vec<(PathBuf, WindowRecord)>"
epic = 2568

[names."begin-window-cli"]
no_signature = true
epic = 2568

[names."action.understanding"]
no_signature = true
epic = 2566

[names."skill.understanding"]
no_signature = true
epic = 2566

[names."action.window-open"]
no_signature = true
epic = 2568

[names."release"]
no_signature = true
existing = "zaf/src/app/release.rs"

[names."build"]
no_signature = true
existing = "zaf/src/app/build.rs"

[names."app-begin"]
no_signature = true
existing = "zaf/src/app/begin.rs"

[names."begin-cli"]
no_signature = true
existing = "zaf/src/cli/begin.rs"

[names."cli"]
no_signature = true
existing = "zaf/src/cli.rs"

[names."domain"]
no_signature = true
existing = "zaf/src/domain.rs"

[names."document-signature"]
no_signature = true
existing = "zaf/src/domain/document_signature.rs"

[names."actions-run"]
no_signature = true
existing = "zaf/src/app/actions/run.rs"

[names."do-action"]
no_signature = true
existing = "zaf/src/cli/do_action.rs"

[names."process"]
no_signature = true
existing = "zaf/src/adapters/process.rs"

[names."status"]
no_signature = true
existing = "zaf/src/app/status.rs"

[names."status-cli"]
no_signature = true
existing = "zaf/src/cli/status.rs"

[names."hub-next"]
no_signature = true
existing = "zaf/src/app/hub/next.rs"

[names."hub-state"]
no_signature = true
existing = "zaf/src/app/hub/state.rs"

[names."epic-cli"]
no_signature = true
existing = "zaf/src/cli/epic.rs"

[names."chair-app"]
no_signature = true
existing = "zaf/src/app/chair.rs"

[names."chair-session"]
no_signature = true
existing = "zaf/src/cli/chair/session.rs"

[names."chair-model"]
no_signature = true
existing = "zaf/src/cli/chair/model.rs"

[names."chair-phase"]
no_signature = true
existing = "zaf/src/cli/chair/model/phase.rs"

[names."chair-phase-pane"]
no_signature = true
existing = "zaf/src/cli/chair/panes/phase.rs"

[names."chair-palette"]
no_signature = true
existing = "zaf/src/cli/chair/palette.rs"

[names."action.objectives"]
no_signature = true
existing = "plugins/teams/actions/objectives"

[names."action.design"]
no_signature = true
existing = "plugins/teams/actions/design"

[names."skill.objectives"]
no_signature = true
existing = "plugins/teams/skills/objectives/SKILL.md"

[names."template.objectives"]
no_signature = true
existing = "plugins/teams/skills/objectives/objectives-template.md"

[names."agent.designer"]
no_signature = true
existing = "plugins/teams/agents/designer.md"

[names."pack-actions-test"]
no_signature = true
existing = "zaf/tests/pack_actions.rs"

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

From the objectives, each decided:

- **A new signed document, and the stage order (S2, S3):** D2 to D4. `understanding.md` comes first only in a folder whose objectives or `scope.md` are not yet signed. Older folders read and reopen as today.
- **The stage's name, and keys:** D1 and Q5. `"understanding"` is the new `zaf status --json` phase value, and `begin` draws five stages. No manifest or pack key is added (call 1).
- **What the outside window is handed (S7):** D16 and D17. The window gets your own profile, as the actions run today, and a record of mode 600. The ready token is never on a command line. The window does not rely on inheriting zaf's environment, which is unverified for a terminal's launcher.
- **Who may reopen Understanding (S6):** D12. You, through `begin`'s guard; the designer only flags (D13).
- **Whether a signed document records the one it was built from:** Q1 and D14. It does not: the chain is derived from the signed times.

New doors this design opens:

- **The Deliverable line and the flag line (I2, I3)** are read by code, so their shape is a contract between zaf and the pack's skills.
- **`ZAF_DELIVERABLE` (I5)** is a new variable that actions read.
- **The `window-open` action (I6)** is a contract a machine may implement.
- **A stale document is asked to be signed again (D14).** This changes documented behaviour ("A document already signed is not asked about", `app/begin.rs:439`).

## Epics

| Id | Filed | Epic | Serves | Waits on (names) |
|---|---|---|---|---|
| E1 | #2565 | The Understanding stage: first stage, its document, the phase due, `begin`, the screens | O1 | nothing |
| E2 | #2566 | The pack's phase sessions: the `understanding` action and skill, objectives from Deliverables, the designer's flag | O1, O2, O3 | nothing |
| E3 | #2567 | Deliverables in zaf: reading them, the shape, the trace, the flag, the reopen, the chain | O1, O2, O3 | E1's `stage.understanding` |
| E4 | #2568 | Sessions in their own window: the record, `begin window`, the chair's window run, the fallback, `window-open` | O4 | nothing |
| E5 | #2569 | The records: the actions page, the interface page, the chair and vocabulary notes | all | the names it documents |

E1, E2 and E4 start at once. E3 follows E1. E5 closes. Each epic's body on the board carries its parts, with a "Done when" line naming the tests for each part, and points back here.

<details>
<summary><b>Each epic's parts</b></summary>

**E1. The Understanding stage** (O1; S1 to S4; D1 to D6)

1. *The stage and its document.* `Phase::Understanding` comes first; its document is `understanding.md`; the phase due follows D3; older folders read as today.
   Done when: `understanding_is_due_first_in_a_new_folder`, `objectives_due_once_understanding_is_signed`, `folder_with_signed_objectives_and_no_understanding_reads_as_today`, `folder_with_signed_scope_and_no_understanding_reads_as_today` and `phase_name_of_understanding_is_understanding` pass.
2. *What `begin` opens and refuses.* `--phase understanding` opens it in any folder; `--phase objectives` is refused while neither is signed; five stages are drawn.
   Done when: `begin_opens_understanding_when_due`, `begin_phase_understanding_opens_a_folder_with_signed_objectives`, `begin_refuses_objectives_before_a_signed_understanding` and `begin_draws_five_stages_with_understanding_first` pass.
3. *Its output and what follows it.* An unwritten Understanding is missing; a signed one leads on to objectives.
   Done when: `understanding_left_unwritten_is_missing` and `signed_understanding_leads_on_to_objectives` pass.
4. *The objectives' input.* `ZAF_PHASE_INPUT` is `understanding.md` when the folder holds one.
   Done when: `objectives_input_is_the_understanding` and `objectives_in_an_older_folder_have_no_input` pass.
5. *The screens and the words.* Status, its JSON, the hub's next list, the chair's inbox and the way-on line name Understanding.
   Done when: `status_says_understanding_due`, `status_json_phase_is_understanding`, `hub_next_says_its_understanding_is_due` and `way_on_names_understanding` pass.
6. *The build waits for it.* `spawn start` names `understanding.md` while Understanding is due.
   Done when: `spawn_start_refuses_while_understanding_is_due` passes.

**E2. The pack's phase sessions** (O1, O2, O3; S1, S2, S5, S6; Q6; D7, D9, D10, D13)

1. *The `understanding` action.* A phase header that names `understanding.md`, says zaf takes the signature, runs `zaf begin ready` only on the Engineer's word, and names the reopened Deliverable when `ZAF_DELIVERABLE` is set.
   Done when: `understanding_action_opens_the_understanding_skill`, `understanding_header_says_ready_only_on_the_engineers_word` and `understanding_header_names_the_reopened_deliverable` pass.
2. *The `teams:understanding` skill.* An open interview with no fixed sections; reads what Q6 names as material for questions; suggests paths; writes the four sections, with Deliverables as `- **DL<n>.**` lines, never renumbered; adds a Changes line on a reopen.
   Done when: `understanding_skill_names_the_record_sections` and `understanding_template_holds_a_deliverables_section` pass.
3. *Objectives from the Deliverables.* The `objectives` header gives `understanding.md` as input and says no question settles a how; the skill and template add a Serves column; a small release's `scope.md` rows name Deliverables; an existing `objectives.md` is changed only where the Changes section reaches.
   Done when: `objectives_header_names_the_understanding_as_input`, `objectives_header_sends_every_how_to_the_design`, `objectives_template_has_a_serves_column` and `objectives_skill_names_deliverables_in_scope_rows` pass.
4. *The design's flag.* The `design` header names `understanding.md` and the `Unclear: DL<n>: <why>` line; the designer agent only flags.
   Done when: `design_header_names_the_understanding_and_the_flag_line` and `designer_agent_only_flags_a_deliverable` pass.
5. *The pack lists.* The pack carries `understanding`.
   Done when: `pack_carries_the_understanding_action` passes.

**E3. Deliverables in zaf** (O1, O2, O3; S5, S6; Q1 to Q3; D8, D11 to D14)

1. *Reading Deliverables and flags.*
   Done when: `deliverables_reads_each_id_and_its_words`, `deliverables_reads_a_dropped_one` and `unclear_lines_reads_each_flag_with_its_deliverable` pass.
2. *The Understanding's shape at signing.*
   Done when: `understanding_without_deliverables_is_not_signed`, `understanding_with_an_id_twice_is_not_signed`, `understanding_with_a_backticked_span_in_deliverables_is_not_signed` and `well_formed_understanding_is_asked_to_sign` pass.
3. *The trace at signing.*
   Done when: `objectives_leaving_a_deliverable_out_are_not_signed`, `objective_row_naming_no_deliverable_is_not_signed`, `objective_row_naming_an_unknown_deliverable_is_not_signed`, `deliverable_named_out_of_scope_is_traced`, `scope_rows_are_traced_in_a_small_release` and `older_folder_objectives_skip_the_trace` pass.
4. *The flag on the screens and at signing.*
   Done when: `status_lists_an_unclear_deliverable_with_the_way_on`, `hub_next_lists_an_unclear_deliverable` and `document_with_an_unclear_line_is_not_signed` pass.
5. *Reopening on one Deliverable.* `--deliverable`, `ZAF_DELIVERABLE`, and the chair's palette entry.
   Done when: `begin_reopens_understanding_on_one_deliverable`, `begin_refuses_an_unknown_deliverable`, `phase_env_carries_the_deliverable` and `chair_palette_reopens_understanding_on_a_picked_deliverable` pass.
6. *The chain.* Stale objectives and designs are due again, only in a folder with a signed Understanding; a stale document is asked about though unchanged; `spawn start` refuses a stale one.
   Done when: `objectives_signed_before_the_understanding_are_due_again`, `design_signed_before_the_objectives_is_due_again`, `older_folder_with_a_design_older_than_its_objectives_reads_as_today`, `stale_document_is_asked_to_sign_though_unchanged` and `spawn_start_refuses_stale_objectives` pass.

**E4. Sessions in their own window** (O4; S7; Q4; D15 to D23)

1. *The hand-off record.*
   Done when: `window_record_is_written_private_and_whole`, `window_record_is_claimed_once`, `withdrawn_window_record_cannot_be_claimed` and `window_command_line_holds_no_ready_token` pass.
2. *`zaf begin window`.*
   Done when: `begin_window_refused_inside_an_instance`, `begin_window_runs_the_phase_action_with_its_environment`, `begin_window_ends_the_session_once_ready`, `begin_window_writes_the_end_when_hung_up` and `begin_window_signs_nothing` pass.
3. *The chair runs a phase in a window.*
   Done when: `chair_opens_a_phase_in_a_window`, `chair_hands_its_own_binary_to_the_window`, `chair_asks_to_sign_when_the_window_session_ends`, `chair_reads_a_dead_window_as_ended` and `phase_pane_shows_a_session_in_its_window` pass.
4. *The fallback to the pane.*
   Done when: `chair_runs_in_the_pane_when_no_window_opens`, `chair_runs_in_the_pane_when_the_window_does_not_claim` and `chair_says_why_it_used_the_pane` pass.
5. *Quitting the chair, and opening it again.*
   Done when: `quitting_the_chair_leaves_a_window_session_running`, `chair_asks_to_sign_an_ended_window_session_at_start`, `begin_asks_to_sign_an_ended_window_session_first` and `chair_adopts_a_running_window_session` pass.
6. *The `window-open` action.*
   Done when: `window_open_uses_the_terminal_variable_first`, `window_open_exits_three_with_no_display`, `window_open_returns_at_once` and `pack_carries_window_open_in_the_machine_tier` pass.

**E5. The records** (all)

1. *The actions page:* five stages, the window, the flag, the chain.
   Done when: `actions_page_describes_the_understanding_stage` and `actions_page_describes_the_outside_window` pass.
2. *The interface page:* `begin --phase understanding --deliverable`, `begin window`.
   Done when: `interface_page_lists_the_new_begin_forms` passes.
3. *Memory:* the chair note records the window and the reversal of 0.5.3's goal (objectives Q1); the vocabulary note names Understanding, Deliverable, `DL<n>`, the flag and a stale document.
   Done when: `chair_note_records_the_outside_window` and `vocabulary_note_names_understanding_and_deliverable` pass.

</details>

## By hand

**Before the release closes: the checks (objectives Q5).** A pre-release 0.6.4 binary hosts 0.6.5's Understanding, its objectives and the start of its design. In those sessions:

1. **O1:** the Understanding interview has no fixed sections; its record holds the four sections, with Deliverables in your words; you sign it without editing it by hand; before it was signed, zaf refused `--phase objectives` for 0.6.5.
2. **O2:** every objective of 0.6.5 names a Deliverable, and zaf signed them only once each Deliverable was traced. No question or pre-filled answer settles a how.
3. **O3:** during 0.6.5's design, a Deliverable is flagged, you reopen Understanding on it from the chair, re-sign it, and the objectives and then the design come up due.
4. **O4:** on this machine, each session opens in a Ghostty window; clicking picks an option and selects text; the chair shows the session running; ending it brings `Sign <path>? [Y/n]`.

S2 (a small release) and S4 (0.7.0) are checked when each first happens, and listed as Known at release. macOS is unchecked.

<details>
<summary><b>Risks</b></summary>

- **0.6.4's build is the first to run Pretty**, one more opus run per task (objectives, Assumptions). It holds once 0.6.3's E14.3 lands and 0.6.3 is installed.
- **This design reads 0.6.3 before its release.** Paths and lines are from 3802d600. Planning checks the `existing` paths again at the integration head.
- **Ending a session in the window by hang-up** (call 4) relies on Claude Code ending on SIGHUP. The chair's quit relies on the same today, but it has not been checked on a session outside a pseudo-terminal zaf owns. E4's part 2 tests it with a stand-in; the real one is checked in 0.6.5's sessions.
- **Terminals other than Ghostty** are not run here; each one's form for a command comes from that terminal and is unverified. `$TERMINAL` and replacing the action are the way out.
- **The chain compares clocks.** Documents signed on two machines whose clocks differ could read stale, or fresh, by mistake. Signing happens on this machine today.
- **A stale design after the build has closed** cannot be signed again: the design needs an open epic of its version (`missing_after`). A change that late belongs to the next release.
- **Mixed versions:** 0.6.3's zaf ignores `understanding.md`. On a folder with an unsigned Understanding it shows objectives due, and a stale document reads as signed. The pre-release binary and the installed one see one folder differently until 0.6.4 is installed.
- **Fixed-length lists in tests:** `NAMES` and `MACHINE_NAMES` in `zaf/tests/pack_actions.rs` grow in E2 and E4. Merged, the lengths can disagree, as they did in 0.6.3's red base. One epic should own each list's growth, or the second to merge fixes the length.

</details>

<details>
<summary><b>Facts checked</b> (read in the code, or run here)</summary>

**Read in the code** at `feature/0.6.3` 3802d600, from an export of its tree: `app/release.rs` (`Phase`, `phase_due`, `stage`, `due_releases`, `WAY_ON`), `app/begin.rs` (the guard, `phase_env`, `ready_file`, `session_token`, `leads_to_sign`, `missing_after`, `complete_phase_checked`), `domain/document_signature.rs` (an unknown key makes the block malformed), `cli/begin.rs` (`--phase`, the four stages), `cli/chair/session.rs` (the pty run, the hang-up on close), `app/actions/run.rs` (`Terminal`, `PhaseEnv`), `app/build.rs` (`check_signed` at `spawn start`), `app/hub/next.rs`, `app/setup.rs` (every pack file is installed; no list in code), `app/epic/check.rs` (`Done when:` lines; every backticked span on one is run as a test), the `objectives` and `design` pack actions, and `zaf/tests/pack_actions.rs`. Every `existing` path in the vocabulary block was checked to exist at that commit.

**Run here:**

- `ls -l /proc/self/cmdline /proc/self/environ`: `r--r--r--` and `r--------` (kernel 7.3.6-3-cachyos).
- The display: `XDG_SESSION_TYPE=wayland`, KDE, `TERM_PROGRAM=ghostty`; Ghostty 1.4.0 (`gtk-single-instance = false`), Alacritty and Konsole are installed; `$TERMINAL` is unset; `xdg-terminal-exec` is not installed.
- `ghostty --help`: "`ghostty -e top` will run the `top` command inside the terminal".
- The release folders and their signed times, and the release tags (`zaf-v0.5.0` to `zaf-v0.6.2`).

**Not checked:**

- whether a window opened by a terminal's launcher inherits zaf's environment (the design does not rely on it);
- whether Claude Code ends on SIGHUP in a window zaf does not own;
- each terminal's form for a command, Ghostty's aside;
- macOS.

</details>

## Signed

zaf takes the signature when the Engineer ends this session.
