---
signed: 2026-12-06T05:40:37Z
hash: 98532bd5f07974a235357e1f5e727b7268cbb3848bbff9c2ee7d313048bcaaf8
---
# Release 0.6.3 design: QoL, bug fixes and improvements

2026-12-05 · Written by Claude (the Designer) from the signed `objectives.md` and zaf's code at `feature/0.6.3` 1d7bbc04 (zaf 0.6.2 plus the papers) · **Draft until the Engineer signs it.**

## Summary

**What changes, by objective.**

- **O1, a build that stops is loud.** Every tick leaves its result. A failed tick shows in `zaf status`, the chair and the hub, with its cause. `zaf doctor` runs the checks a tick runs. Three failed ticks in a row raise one escalated question. A held epic is listed with why and the way out, and a new verb, `zaf plan again`, re-plans one. A Bookkeeper run that files nothing fails loudly and stops the Bookkeeper until you switch it back on. The hub service gets its token and a start limit.
- **O2, the known bugs fixed.** All 12 entries of `zaf/BUGS.md`, both "Known, for 0.6.3" lists, 0.6.1's build bugs and the board's open bugs, each with a part and a test ("Where each bug is fixed", below). Two of them change what you see: a red integration branch is refused at `spawn start`, and a failure the base has too is named as the base's, not sent to a task's fix. Done epics are closed.
- **O3, the chair.** One tab per project whose folder still exists. Slots are shown with where the value comes from, and you change them in the chair; the change takes effect at the next tick, which no longer waits for a planner. The Bookkeeper switch is in the chair, with a role the pack now gives by default.
- **O4, one login.** You run `claude setup-token` once a year and give the token to `zaf login save`. zaf keeps it behind a lock, and only zaf's launcher hands it to a run. Claude Code is told to strip it from every shell an instance starts. Your own `/login` is never read or linked again.
- **O5, Work, Pretty, Fast.** A task type names a Strategy, a named phase list. The default is: Work, then Pretty (a SOLID review that also makes its own fixes), then publish, CI, review and merge. A version can switch its types to a strategy with a Fast phase. Pretty's questions always go to you.
- **O6, container mode.** #1848's seven findings, each fixed with its own test. The doctor's "not ready" warning goes.
- **O7, no work twice.** zaf records every tree that passed, keyed by tree and the gate's inputs. A tree that passed answers at once, with "passed at <tree>", locally and on the forge. `plan show` prints a quotient.

**Fourteen epics** (E1 to E14), filed unsigned as #2013 to #2026: a stopped tick is loud; a held epic says why; the Bookkeeper, on and loud; a red base is the base's; what an instance is given; the board's verbs and marks; the plan graph; the scheduler's turns; the chair; one login for zaf; Work, Pretty, Fast; container mode; no work twice; the records.

**Two things are done by hand.** The login spike (D55) runs before E10 is signed: it needs your `claude setup-token`. And the pre-release runs (Q12 of the objectives) run before the release closes.

**Questions for you: seven** (Q1 to Q7), each with Claude's pick and why. Q1 to Q3 shape Pretty and Fast; Q4 and Q5 decide where two secrets are kept; Q6 decides who closes done epics; Q7 reverses 0.6.2's D11.

<details>
<summary><b>Picture: a task's phases under the default strategy</b></summary>

```
 work ──▶ pretty ──▶ [fast] ──▶ publish ──▶ ci ──▶ review ──▶ merge
 (model)  (model)    (model)    (push, PR)  (wait)  (wait)    (zaf)
             │ a finding it cannot settle
             ▼
        question ──▶ escalated ──▶ you
```

One push, so one CI run covers Pretty's fixes. `[fast]` runs only in a strategy that lists it.

</details>

<details>
<summary><b>Picture: zaf's own login</b></summary>

```
 you: claude setup-token ──▶ zaf login save
                                  │ lock
                                  ▼
                    login action (~/.zaf/login, 600)
                                  │ lock, read
                                  ▼
          zaf launch ──env: token + scrub──▶ claude -p (instance)
                                                 │ its shells
                                                 ▼
                                         no token (scrubbed)
```

Your `~/.claude/.credentials.json` is not on this path.

</details>

## Questions for the Engineer

Each question gives its options, Claude's pick first, then Claude's answer. You answer on the **Engineer:** line.

**Q1. Who picks a task's Strategy? (the objectives' design question "Who picks a task's Strategy")** Today `[phases]` maps an issue type to a list of actions (`.zaf.toml:142-144`), and the planner sets the type with a `Type:` line (`domain/plan/text.rs:370-391`, filed as the label `type/<Type>`).

- (a) **(Recommended)** zaf, from the type. The planner keeps writing `Type:`. The manifest names strategies (`[strategies] build = [...]`), and `[phases]` maps each type to one (`Task = "build"`). A list in `[phases]` still reads, so old manifests work.
- (b) The planner names a strategy per task, in a `Strategy:` line.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Single responsibility decides it: the planner says what the work is, and the project says how that kind of work is built. It keeps the choice deterministic, and a planner cannot skip Pretty by naming a lighter strategy.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q2. How is a version set to Fast? (your words, 2026-11-28: "Could add a step or make it versioned")**

- (a) **(Recommended)** A version may map its types to other strategies: `[versions."0.7.0".phases] Task = "build-fast"`. Fast is then just a phase in a strategy's list, with no special case.
- (b) A list of Fast versions, `[fast] versions = ["0.7.0"]`. zaf puts `fast` after `pretty` in every strategy for those versions.
- (c) The version's signed design switches it, with a `Fast: yes` line.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Open/closed decides it: the type-to-strategy mapping is extended by version, and no rule edits a list behind its reader's back, as (b) would. A manifest key is checked when the manifest loads; a line in prose (c) is not.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q3. Pretty: one run that reviews and fixes, or a review and then a fix? (the objectives' design question "Where Pretty's fixes are made")**

- (a) **(Recommended)** One Pretty run. It reads the slice's diff against the project's page on how code is divided (`solid` on ways, the pack's `divide` elsewhere) and the release design. It posts its review on the task, one line per finding, each naming its principle. Then it makes its fixes in the task's workspace and commits them, all before `publish` pushes. A finding it cannot settle becomes a question, and zaf escalates it.
- (b) A Pretty run that only reviews, with no Edit tool, then a `fix` run that makes the fixes. That is two model starts per task.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). The deciding principle is single responsibility read at the right size: "Make it Pretty" is one job, leaving the code divided well, and the review is its record. YAGNI is the brake on a second phase: a separate fixer would start cold and re-read the review, on every task. CI and the release review still check what Pretty changed.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q4. Where is zaf's login token kept? (a one-way door: "The model login (O4, S14)")** The objectives chose one `claude setup-token` token that only the launcher hands on (their Q6). Your ruling of 2026-11-26: "make zaf answer the credentials through an action so that anybody that needs to add it or save it runs through zaf and a mutex."

- (a) **(Recommended)** Behind a machine action, `login`, that the pack carries, with zaf's lock around every call. The default action keeps the token in `~/.zaf/login/token`, mode 600, in a folder of mode 700. A machine may swap the action for one backed by a keyring.
- (b) The same action, but with the OS keyring as the default: Secret Service on Linux, Keychain on macOS.
- (c) zaf's own code writes the file, with no action.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). It is your ruling, and dependency inversion decides the shape: zaf depends on the action's contract, and the storage behind it can change. A mode-600 file is the protection your `/login` file has today. Whether a keyring answers a headless scheduler or a systemd user service on this machine is unverified, so (b) is not the safe default.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q5. The hub service's token (a one-way door: "The hub service's token (S3)")** On 2026-12-03 the hub service restarted 36,787 times with no token (BUGS 5). The unit zaf writes has no `EnvironmentFile=` (`app/hub/service.rs:85-103`).

- (a) **(Recommended)** `zaf hub service install` writes `~/.config/zaf/hub.env` (mode 600, written whole). It holds the value of each registered project's board and forge `token_env`, taken from the installer's own environment. The unit names the file in `EnvironmentFile=`. Install refuses, naming the variable, when one is unset.
- (b) The unit names `EnvironmentFile=`, but install refuses until you write the file yourself, so zaf never writes a secret.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). S3 says the service "gets its token"; (b) leaves it a hand step that a reboot already proved gets missed. The file is the copy BUGS 5's workaround made by hand on ZuriCachy. A rotated token makes the hub fail, and D11's crash-loop check then fails doctor, naming the re-install.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q6. Who closes a done epic? (the objectives' design question "Who closes a done epic")**

- (a) **(Recommended)** The tick, at each gather, for every epic on the board. An epic closes when it has at least one task, every task is closed, at least one is done, and no question is open on it or its tasks. Old done epics then close at the first tick.
- (b) The release instance, at the version's close, for that version's epics only.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). Single responsibility: the scheduler already owns an epic's state on the board, so the epic's last label is its job too. (b) leaves the old epics open, the "pollutes the table" you named, and the open epics of a running build stay open for days.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

**Q7. A Bookkeeper run that files nothing: does one empty run fail it? (reverses 0.6.2's D11, which took two)**

- (a) **(Recommended)** One empty run fails the Bookkeeper loudly, as S4 asks. Its batch is escalated at once ("the Bookkeeper did not run"). No batch starts until you switch it back on in the chair or with `zaf bookkeeper resume`. Meanwhile the version's questions come to you, as when it is off.
- (b) Keep D11's two empty runs, and only add the loud line in status and on the hub.

**Claude's answer (2026-12-05; the Engineer adjusts):** (a). S4 says a run that files nothing "counts as failed and holds the next batch". BUGS 7 showed why: every later batch fails the same way, at one Opus run each. With (b), a second run is paid for to learn what the first already showed.

**Engineer:** (a), as recommended (2026-12-05: "All as recommended").

## Calls Claude made, kept by the Engineer

Each is a decision below. The Engineer was interviewed on every call but 2 (a bug fix) on 2026-12-05 and kept each as written: Pretty at opus, high; three failed ticks; three re-plans; three pass-overs. The `[gate] toolchain` key in 9 and the challenger's check in 7 follow from those answers.

1. **Three failed ticks in a row raise the escalation** (D4), the same three as "got nowhere" (`NOWHERE_LIMIT`, `domain/schedule/outcome.rs:20`).
2. **The tick reads rulings whether or not the Bookkeeper is on** (D6). This was the cause of BUGS 9: `tick_rulings` returns nothing while it is off (`cli/spawn.rs:1310-1313`).
3. **Planning from rulings is capped at three runs that file no task** (D6). After that, the epic is held and its question escalated. `zaf plan again` always launches once, past the cap.
4. **Planning and challenger launches stop holding the tick** (D52). They run detached, as model phases and the Bookkeeper already do, so a raised slot count fills the free slots at the next tick.
5. **Under the broker, the project root comes from the broker** (D16), passed as `ZAF_ROOT`, rather than being read back from `ZAF_RUN`. This is BUGS 7's "from `ZAF_RUN` or the broker"; S5 names `ZAF_RUN`.
6. **Tool limits per role** (D20) become a list in `[roles.*]`. The pack's defaults are copied from its agent files, and a test holds them equal.
7. **The behaviour mark is a line of its own**, `Needs behaviour:` (D34). BUGS 11's third want ("`plan check` refuses a graph in which a task's test names something only a later layer builds") cannot be read by code, since zaf does not know what a test calls. It becomes the challenger's check instead.
8. **The quotient's formula** (D40): work ÷ (lanes × the best length the lanes allow). It is 1 when the lanes can stay full.
9. **Gate passes:** only passes are recorded; a pass of zaf's own gate and a pass of the forge's CI do not stand in for each other; a new optional key, `[gate] toolchain`, adds a command's output to the key (D76 to D78).
10. **Pretty on ways runs at opus, high effort.** The pack's default for the role is the programmer's settings (D65).
11. **Container mode needs zaf's own login** (D69). A writable copy of your credentials file in a container is the way logins go stale.
12. **A run that fails on login stops launches** until a newer token is saved (D59). One escalated question says so.
13. **Merge order:** a ticket passed over three times at its merge goes first (D42), using the existing passed-over count.
14. **A refused delivery waits** while its question is open (D48).
15. **Briefs copy the version's signed design and objectives** (D19). The keeper reads them as pages, so it can cite them.
16. **`--json` escapes** C1 control and bidi characters rather than dropping them (D31), so no text is lost.
17. **`zaf plan again`** is refused to instances but open to your own Claude session, the chair and a terminal (D7).

## Goals and non-goals

| Objective | Met by | Epics |
|---|---|---|
| O1 a build that stops is loud | D1 to D11, D12 to D14 | E1, E2, E3, E4 |
| O2 the known bugs fixed | D12 to D48, D53 | E4, E5, E6, E7, E8, E3 |
| O3 the chair is pleasant | D49 to D54 | E9, E3 |
| O4 one login, never stale | D55 to D59 | E10 |
| O5 Work, Pretty, Fast | D60 to D67 | E11 |
| O6 container mode runs | D68 to D75 | E12 |
| O7 no work twice | D40, D76 to D79 | E13, E7 |

Out of scope, as the objectives list it: the rounds (0.6.4), Jira and work builds, one test binary, and the isolated-mode pre-release run. Signatures under #1316 stay open (objectives Q8).

<details>
<summary><b>The questions for the design, answered</b></summary>

| Parked in the objectives | Answered by |
|---|---|
| How the Claude CLI takes the login | D55 to D57: `CLAUDE_CODE_OAUTH_TOKEN` in the runner's environment, with `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`, confirmed by the spike first |
| Who picks a task's Strategy; Fast as a phase or a version setting | Q1, Q2; D60 |
| Where Pretty's fixes are made, and what Pretty reads | Q3; D62 |
| How many failed ticks raise an escalation | D4: three |
| Who closes a done epic | Q6; D25 |
| What a tree that passed is keyed on, and where it is recorded | D76: the tree, the gate line, its environment, the container image and `[gate] toolchain`; `<state>/cache/gate-passes.jsonl` |

</details>

<details>
<summary><b>Where each known bug is fixed</b> (O2's check reads this table)</summary>

| Source | Item | Decision | Epic, part |
|---|---|---|---|
| BUGS 1 | a failed tick is invisible | D1 to D4 | E1.1 to E1.4 |
| BUGS 2 | `{root}`: the dry run and the launch disagree (Q2: the boundary is kept) | D15 | E5.1 |
| BUGS 3 | `existing` paths not checked; `base-open` warnings | D17, D18 | E5.3, E5.4 |
| BUGS 4 | the same blocker paid once per epic | D9 | E2.6 |
| BUGS 5 | the hub service has no token | D11 | E1.5 |
| BUGS 6 | slots cannot be seen or changed in the chair | D50 to D52 | E9.3 to E9.5 |
| BUGS 7 | the Bookkeeper cannot file from its workspace; its failure is silent | D16, D10 | E5.2, E3.3 |
| BUGS 8 | switching the Bookkeeper on is a guess | D53, D54 | E3.1, E3.2, E9.6, E9.7 |
| BUGS 9 | "planned nothing" has no way out | D5 to D7 | E2.1 to E2.4 |
| BUGS 10 | a red base read as a task's failure | D12 to D14 | E4 |
| BUGS 11 | the lift drops behaviour waits | D34 | E7.1 |
| BUGS 12 | `slice drop`; closing as not planned; `Write(…)` rules; `spawn stop` orphans | D23, D24, D21, D26 | E6.1, E6.2, E5.7, E6.4 |
| 0.6.1 Known | container mode | D68 to D75 | E12 |
| 0.6.1 Known | a refused delivery re-runs every tick | D48, D77 | E8.8, E13.3 |
| 0.6.1 Known | a task stop leaves launch keys | D26 | E6.4 |
| 0.6.1 Known | a stuck build says nothing (#1849) | D5 to D8 | E2 |
| 0.6.1 Known | the lift drops behaviour waits | D34 | E7.1 |
| 0.6.1 Known | briefs and the keeper miss the release design | D19 | E5.5 |
| 0.6.1 Known | the isolated-mode pre-release run | out of scope (objectives) | — |
| 0.6.2 Known | the seeded pre-release build (its S16) | the pre-release run on `learning` | by hand |
| 0.6.2 Known | the batch timer and tick request | D10 | E3.6 |
| 0.6.2 Known | only empty runs bounded; a failed launch retried every tick | D10 | E3.3, E3.4 |
| 0.6.2 Known | no cap on re-plans of a planned-nothing epic | D6 | E2.3 |
| 0.6.2 Known | a ruling mark from an untrusted login | D27 | E6.5 |
| 0.6.2 Known | `read_to`; a deleted ruling stays | D29 | E6.6 |
| 0.6.2 Known | GitHub's 1000 cap | D30 | E6.7 |
| 0.6.2 Known | control characters in `--json` | D31 | E6.8 |
| 0.6.2 Known | the flaky tests (and #1317) | D49 | E9.2 |
| 0.6.1 build | `zaf ask` "Argument list too long" | D41 | E8.1 |
| 0.6.1 build | `Needs: #n` refused inside an epic | D36 | E7.3 |
| 0.6.1 build | `plan show` counts dropped tickets | D37 | E7.4 |
| 0.6.1 build | a ruling on a closed ticket labels it ready | D32 | E6.9 |
| 0.6.1 build | `plan check` passes an unsigned cross-epic wait | D38 | E7.5 |
| 0.6.1 build | merge-order starvation | D42 | E8.2 |
| 0.6.1 build | the challenger not relaunched after no report | D43 | E8.3 |
| 0.6.1 build | a late ruling misses a fix's brief (#1832) | D44 | E8.4 |
| 0.6.1 build | a fix run cannot read the CI log | D45 | E8.5 |
| 0.6.1 build | `Drop:` strands later turns | D39 | E7.6 |
| 0.6.1 build | a size M run's limit spent waiting on the gate | D46 | E8.6 |
| board | #1301 a planning run that dies counts as planned | D8 | E2.5 |
| board | #1302 an older project action | D47, D14 | E8.7, E4.6 |
| board | #1303 tool limits per role | D20 | E5.6 |
| board | #1316 the ruling mark (signatures stay open, objectives Q8) | D27 | E6.5 |
| board | #1317 the flaky status test | D49 | E9.2 |
| board | #1848 container mode | D68 to D75 | E12 |
| board | #1849 a stuck build says nothing | D5 to D8 | E2 |
| board | #144, #149, #201, #223, #229 (fixed at 0.6.2); #167 (built as `base-open`) | closed by hand | the close |
| board | #196's other half | D19 | E5.5 |
| board | done epics left open | D25 | E6.3 |
| rounds S13 | a re-plan replaces a dropped implementer (D29) | D35 | E7.2 |
| rounds S13 | a closed epic's tickets are read | D33 | E6.10 |
| rounds S13 | the planning marker's and `report`'s author | D28 | E6.5 |
| rounds S13 | an unknown page id made visible | D22 | E5.8 |

</details>

<details>
<summary><b>Decisions D1 to D79</b> (the design itself)</summary>

Paths are under `zaf/src/` unless they say otherwise, read at `feature/0.6.3` 1d7bbc04.

### O1: a stopped tick is loud (E1)

**D1. The tick's record keeps its cause (S1, BUGS 1).** Today a stopped tick writes `Entry::stopped` to `.zaf/ticks.jsonl` with a generic `error`: "the tick ended with exit 2 before it placed the tickets" (`cli/spawn.rs:214-223`, `:434-437`). The real sentence, such as a refused runner command, goes to stderr only. A tick that cannot load its manifest returns before writing any line (`cli/scheduler.rs:443-460`). Nothing reads `error` back (`app/schedule/trace.rs:725-800`). Now:

- a stopped tick's line holds the refusal's own sentence;
- a tick whose manifest does not load writes a stopped line too, in the state folder the scheduler started with;
- the trace reads back `at` and `error` of every line, and one pure function, `last_ticks`, gives the last tick and how many failed in a row. The count is worked out from the lines and never stored.

**D2. Every screen shows a failed tick (S1).** `zaf status` draws `last tick 14:02 failed (3 in a row): <sentence>` among its trouble lines (`app/status.rs:840-864`), and `--json`'s `problems` gains `tick-failed` with the sentence. The hub's `last_tick` (`app/hub/state.rs:534-537`) is set today only to `None` (`:800`); it now carries the time, the failure and the count, and a failed tick is a `Problem` of a new kind, `Tick`, which the chair's inbox shows as broken (`app/hub/next.rs:416-451`).

**D3. Doctor runs the tick's checks (S1).** After loading the manifest, the tick also builds the runner for planning and the challenger, checks profile staleness and resolves the manifest's environment (`cli/spawn.rs:434-458`). Doctor does none of these. That is why BUGS 1's refused runner command passed doctor. One function, `preflight`, now runs these checks for every role the tick may launch. The tick stops on its first failure; doctor fails one line per failure.

**D4. Three failed ticks escalate (S1).** At the third failed tick in a row, if the board answers, zaf raises one question on the lowest-numbered open epic of the version the scheduler builds. It reads: "The scheduler's last 3 ticks failed: <sentence>. Fix it, then rule this question." Its marker is `Ticks failed: <n>.`, and it is escalated at once, because no model can fix a manifest. While one is open, no second is raised. A tick that runs ends the count. When the board does not answer, the screens alone show the failures (D2).

**D11. The hub service (S3, BUGS 5, Q5).** The unit (`app/hub/service.rs:85-103`) gains `EnvironmentFile=%h/.config/zaf/hub.env`, plus `StartLimitIntervalSec=300` and `StartLimitBurst=5` in `[Unit]`. A hub that cannot start then ends `failed`. `hub service install` writes `hub.env` (mode 600, written whole) from its own environment, for each registered project's board and forge `token_env`, and refuses, naming the variable, when one is unset. Doctor's hub check (`app/doctor/hub.rs:93-144`) reads `NRestarts`, `ActiveState` and `Result` through `systemctl --user show`. A unit that is `failed`, or restarting with more than 5 restarts, fails doctor, printing the journal's last line (`journalctl --user -u zaf-hub -n 1 -o cat`). Today the check never fails doctor (`app/doctor.rs:565-586`); a crash loop now does, and "not installed" still does not.

### O1: a held epic says why (E2)

**D5. One reading of why an epic is held (S2, #1849).** Today `next_launch` skips an epic with a reason (`app/spawn/tick.rs:384-448`; the reason text at `app/spawn/mod.rs:1173`). The reason goes only into the trace's `skipped` lines, which nothing reads back. A pure function, `epic_hold`, now gives the hold. The tick's skip and every screen read it, so they cannot disagree. The holds:

| Hold | Reason shown | Way out shown |
|---|---|---|
| Questioned | question #q is open on the epic | rule #q |
| PlannedNothing | planning ran n times since the signature and filed no task | rule its question, or `zaf plan again #E` |
| PlanningFailed | planning failed n times (exit, last line) | fix the cause, then `zaf plan again #E` |
| VersionHeld | #E2's planner was refused on the design's vocabulary (#q) | rule #q |
| ReplanCap | planning from rulings filed nothing three times | `zaf plan again #E` |

`zaf status` lists each held epic with its reason and way out, and `--json` gives the same. The chair's inbox and the hub show them. When nothing runs, nothing is ready, nothing waits on CI or a clock, and the version is not built, status says `stuck: nothing can move` above the holds. That is #1849's third want.

**D6. A ruling clears the hold, whoever rules (S2, S7, BUGS 9).** Since 0.6.2, `plan_again_rulings` lets a ruling on a question raised on the epic or its tasks launch planning once (`app/spawn/tick.rs:347-368`). But `tick_rulings` returns no rulings at all while the Bookkeeper is off (`cli/spawn.rs:1310-1313`), which is BUGS 9's case. The tick now reads them in both cases. The cap (S7): when planning from rulings has filed no task three times since the signature, the epic is held as `ReplanCap`, and zaf raises an escalated question on it, marked `Replan cap: <n>.`.

**D7. `zaf plan again <epic> [<note>]` (S2, BUGS 9).** It posts a comment on the epic opening `<!-- zaf:plan-again -->`, followed by the note. The tick reads such a mark only from a trusted login (`Board::trusted_logins`) and treats it like a ruling: if it is newer than the last planning run, planning launches once, past any cap. The planning brief carries the note. The verb is refused to every instance in the MCP's policy, and open to your own session, a terminal and the chair, where a held epic offers it.

**D8. A planning run that dies is not a plan (#1301).** `PlannedNothing` now needs a planning run that exited 0. A run that exited non-zero with no task filed is retried at the next tick. After the second such run since the signature, the epic is held as `PlanningFailed`, and zaf raises an escalated question with the run's last message (D14's reader), marked `Planning failed: <run>.`. A run that failed on login is E10's (D59), and it counts as neither.

**D9. One vocabulary refusal holds the version's planners (BUGS 4).** A refusal from `release_vocabulary` (`app/release.rs:623-676`) is the design's fault, not the plan's: the block does not read, or an `existing` path is missing. When `plan check` or `plan file` gives one to a planning caller, zaf writes `vocabulary-refused` into that run's folder (a run record instances may not write, `app/profile/mod.rs` `RUN_RECORDS`). While a planning run of the version holds that record and a question it raised is open, no other planning launch of the version starts. Each waiting epic shows `VersionHeld` (D5). A refusal of the plan's own names holds no other planner.

### O1 and O2: the Bookkeeper, on and loud (E3)

**D10. The Bookkeeper fails loudly (S4, S7, Q7, BUGS 7).** One function, `bookkeeper.failed`, works out the failure from the run folders, and it is never stored. The Bookkeeper has failed when its newest ended run filed nothing, whether or not its model started, and no `resume` is newer. Then:

- its batch's open questions are escalated at once, as 0.6.2's "did not run" (D11 of 0.6.2, now after one run, Q7);
- no batch starts until `zaf bookkeeper resume` (or the chair's switch) writes `<state>/bookkeeper.resumed` with the time. That is a record instances may not write;
- meanwhile the version's questions are yours, as when it is off: the watch view, `epic wait` and the chair count them as waiting on you;
- `zaf status` says `bookkeeper on, failed: run 83 on #122 filed nothing ("<last line>"); its 11 questions are yours; resume in the chair or with zaf bookkeeper resume`. The hub shows the same.

A launch that fails before a model starts counts the same, so it is not retried every tick (S7). A question that two runs took and both left, while filing others, is escalated: "the Bookkeeper left it twice" (S7). The timer and the tick request are wired (S7): both scheduler hosts implement `next_batch` from `due` (`app/schedule/scheduler.rs:218-220`, `cli/scheduler.rs:307`, `app/spawn/watch.rs:372`), and `supervise` calls `request::bookkeeper_ended` (`app/bookkeeper/launch.rs:400-413`; `app/schedule/request.rs:146-153`).

**D53. The Bookkeeper's role has a default (S13, objectives Q3).** `RoleSection::pack_defaults` (`manifest/sections.rs:804-838`) gains `bookkeeper`: fable, xhigh, the build profile, 200 turns. The refusal "there is no [roles.bookkeeper]" (`manifest/document.rs:191-206`) and the launch's own check (`app/bookkeeper/launch.rs:153-157`) go. `zaf status`'s line when it is off reads `bookkeeper off (switch it on in the chair, or set [bookkeeper] enabled = true)` (`app/status/bookkeeper.rs:131-143`).

### O1 and O2: a red base is the base's (E4)

**D12. A red base is refused at the start (S19, BUGS 10).** A new verb, `zaf check base [--version <v>]`, runs zaf's own gate on the integration branch's head tree, through E13's record of passed trees, so a base that passed answers at once. It exits 0 when the base passes or there is no `[gate] full`, and 1 with the gate's last lines when it fails. `spawn start` runs it before starting the scheduler and refuses a red base (`cli/spawn_start.rs:66-100`). `base-open` runs it on the new branch and refuses a red one (`plugins/teams/actions/base-open`, `base-open.git`).

**D13. A failure the base has too is the base's (S19).** Today every failed check on a pull request becomes a must-fix for the task (`app/check/step/ci.rs:30-39`). `zaf check pr` now gives a fourth verdict, `BaseFails` (exit 3), when either:

- every failed check also failed at the pull request's base commit (`Forge::checks_at`), or zaf's own gate fails on the base's tree; or
- every finding that names a file names one outside the slice's diff.

The `review` action passes exit 3 on. `fix` does not answer it, so the scheduler raises the version's existing `Red base:` question, once per epic and head (`app/schedule/ask.rs:796-831`). While that question is open, no `fix` and no `merge` starts on any task of the version; work and Pretty go on. One question replaces one fix per task.

**D14. A fix instance may ask, and "got nowhere" carries the run's last message (S19, #1302).** The policy already lets the `fix` role raise a question (`domain/mcp.rs:354-467`). BUGS 10's refusal, "ZAF_INSTANCE is set with no launch key", is what a process with `ZAF_INSTANCE` and no `ZAF_KEY` gets (`cli/mcp.rs:158-172`), such as a phase's own body (`cli/spawn_phase.rs:369`). The part finds which process the fix programmer's MCP server inherited its environment from, and fixes it under a test that a fix instance raises a question. The "got nowhere" text (`app/schedule/ask.rs:198-267`) today takes the last line of `output`, which holds only what `zaf do` printed (`app/schedule/record.rs:496-501`). It now takes the run's last message: the last non-empty line of the launch's `report.md`, then `errors.log`, then `output`. This is one shared reader, `last_message`, moved from the Bookkeeper's (`app/bookkeeper/runs.rs:184-185`). A `ci-rerun` that refuses prints why, so the question names it (#1302).

### O2: what an instance is given (E5)

**D15. The dry run prints what the launch runs (S5, BUGS 2, objectives Q2).** 0.6.1's boundary is kept: an instance works in its workspace, and `{root}` in a launch is the run folder (`app/launch.rs:5-6`, `composition.rs:891-893`, `:1012`). The dry run today prints the bare runner line with the project root (`cli/spawn.rs:1359-1363`, `composition.rs:884-889`). It now describes through the same `launcher_for_role` and `role_launch_in(request, run_dir)` the tick uses, printing the `zaf launch` line and the runner line it will run. A test compares them.

**D16. Under the broker, the root comes from the broker (S5, BUGS 7).** The broker runs a verb in the caller's workspace (`app/broker.rs:658-662`), and discovery takes the nearest manifest (`composition.rs:297-336`). The Bookkeeper's workspace is a checkout of main holding its own `.zaf.toml`, outside `.zaf/workspaces` (`app/bookkeeper/launch.rs:69`, `:426-465`), so `bookkeeper file` found the wrong project. The broker now passes `ZAF_ROOT=<project root>` with the variables it already sets (`app/broker.rs:797-808`). `Composition::discover_here` takes it first when `ZAF_BROKERED` is set. Outside the broker nothing changes.

**D17. `existing` paths are checked early (S5, BUGS 3).** `release_vocabulary` (`app/release.rs:623-676`) runs today only in `plan check` and `plan verify`. Two more places now run it and refuse with the list of missing paths:

- signing a design (`app/begin.rs:440-485`), against the integration branch, or the default branch when the integration branch does not exist yet;
- `spawn start`, against the integration branch.

**D18. `base-open` warns (S5, BUGS 3).** The action prints a warning, and still exits 0, when:

- the project's working copy has changes that are not committed;
- the previous version's integration branch, the highest `feature/<x>` below the new version that is not merged, is not an ancestor of the new branch.

**D19. Briefs and the keeper carry the release's papers (S6, #196).** `zaf brief` gives a run only the release design's vocabulary today (`cli/brief.rs:314-321`), and the keeper reads the `[design]` source alone (`app/ask/mod.rs:489-603`). Now:

- every brief copies the version's `objectives.md` and `design.md` from the integration branch's head into the run folder's `papers/`, each only when its signature verifies, as the Bookkeeper's brief does (`app/bookkeeper/brief.rs`; the `Paper` type moves to be shared). The pack says where they are;
- the keeper reads them as pages through a second source behind the design port, with ids `release-objectives` and `release-design`, so `zaf ask` can quote them (dependency inversion, as the `solid` page's #1276 example).

**D20. Tool limits per role (#1303).** Each `[roles.<r>]` may give `disallowed_tools`, a list. The pack's defaults are copied from its agent files (planning, challenger, release, designer). The launch passes `--disallowedTools` for every role that has a list. The challenger's hard-coded list (`composition.rs:78-86`) becomes its pack default. The Bookkeeper keeps its allowlist (`--tools`). A test holds the pack's defaults equal to the agent files' `disallowedTools`. The check on a runner command's ending (`ENDS_OR_WRAPS_A_COMMAND`, `composition.rs:101-103`, `:926-944`) then applies to every limited role, and D3 makes doctor run it.

**D21. Deny rules: `Write(…)` dropped (S5, BUGS 12).** Claude Code prints, at the top of each run's `errors.log`: "`Write(**/.git/config)` is not matched by file permission checks — only Edit(path) rules are" (BUGS 12, read from run logs). `WRITE_TOOLS` (`app/profile/mod.rs:851`) becomes `["Edit"]`. The `Edit(…)` rules stay on every path they cover today. The pre-release run checks that a Write to `.git/config` is refused (step 6).

**D22. An unknown page id is made visible (S10).** `named_pages` drops a page that is not found, saying nothing (`app/brief/mod.rs:261-283`). The brief now writes `unknown design page: <id>` into the pack and to stderr. The keeper prints the same. `board lint` refuses a ticket whose Design pages name an unknown id.

### O2: the board's verbs and marks (E6)

**D23. `zaf slice drop <task> --version <v>` (BUGS 12).** `SliceAction::Drop` (`cli.rs:712-715`) gains `--version`, and passes `VersionFrom::Given` (`cli/slice.rs:36-43`).

**D24. `zaf board drop <task> <reason>` (S5, BUGS 12).** It closes a task as not planned through the existing `Board::drop_task` (`ports/board.rs:318-329`; Forgejo adds the `not planned` label, then closes, `adapters/forgejo/board.rs:575-600`), and posts the reason as a comment. Epic counts already leave out tickets closed as not planned (`domain/epic.rs:106-108`, `:404-409`). The verb is refused to every instance in the policy. A Forgejo issue closed by hand with no label still reads as done: a hand close is your word.

**D25. Done epics are closed (S9, Q6).** At each gather, the tick closes every open epic on the board that has at least one task, every task closed, at least one done, and no question open on it or its tasks. It closes the epic through a new port method, `Board::close_epic`. Its default answers "not supported", which every board implements, so the board contract covers it (Liskov). zaf logs `closed epic #E: every task done`. An epic with no task never closes this way.

**D26. Stops (S5, S6, BUGS 12).** A task stop (`app/spawn/stop.rs:175-226`) now ends the keys of the launches it ends, reusing the build stop's `ended_launches` (`app/spawn/stop/build.rs:511-541`). The build stop also re-reads phase folders under the lock after the scheduler has stopped. A folder whose holder was not yet recorded at the first read (`app/spawn/stop.rs:337-339`) is then marked `stopped` and its claim released, so a task started at that instant is not orphaned.

**D27. A ruling mark only from a trusted login (S7, #1316, objectives Q8).** `recorded_ruling_record` and `recorded_ruling`, and their callers on both forges, read a `<!-- zaf:ruling -->` comment only from `Board::trusted_logins` (`adapters/notes.rs:279-311`; `adapters/forgejo/board.rs:667`, `:704`, `:752-776`; `adapters/github/board.rs:797`, `:838`, `:880-895`). From any other login it is a plain comment, and the question stays open. Every ruling zaf ever wrote came from zaf's own token, so every stored ruling still reads. Signatures are unchanged (#1316 stays open for them).

**D28. Two more marks are checked for their author (S10).** The planning instance's exit marker (`adapters/notes.rs:618-622`) and the existing comment `Board::report` updates (`adapters/forgejo/board.rs:611-630`, `adapters/github/board.rs:709-721`) are read only from trusted logins.

**D29. The rulings cache (S7).** `read_to` (`app/bookkeeper/rulings.rs:92-96`) becomes the newest `updated_at` among every comment the board returned, not only rulings. The header gains `built_at`. A read rebuilds the cache whole when `built_at` is older than 10 minutes, which drops a deleted ruling. This is the informer's re-sync from the 2026-11-19 cache rule.

**D30. GitHub pages past 1000 (S7).** The rulings, escalations and unlabelled-escalations lists (`adapters/github/board.rs:35`, `:861-871`, `:937-948`, `:971-982`) page until a page comes back empty, in place of one call capped at `LIST_LIMIT`. GitHub's exact paging call is unverified; the part checks it against the `gh` the adapter already runs.

**D31. `--json` is cleaned (S7).** One writer, `json.print`, escapes the C1 controls (U+007F to U+009F) and the bidi and zero-width code points as `\uXXXX`. serde_json escapes only U+0000 to U+001F. The JSON stays valid, and no text is lost. Every verb's `--json` prints through it (`cli/bookkeeper.rs:151-173` and `app/bookkeeper/report/render.rs:113` today print raw text). A test refuses a CLI module that prints JSON any other way.

**D32. A ruling on a closed ticket labels nothing (S8).** `waits_on_ruling` (`adapters/issues.rs:69-71`) also checks that the issue is open.

**D33. A closed epic's tickets are read (S10).** `epic_dependency` (`app/schedule/gather.rs:663-695`) assumes a closed epic provided its names. It now reads the closed epic's tickets when another epic waits on one of its names. If the ticket that provided the name was closed as not planned, the wait is a dead dependency (`domain/schedule/wait.rs:328-335`).

### O2 and O7: the plan graph (E7)

**D34. Behaviour waits stay on their provider (S6, BUGS 11).** A plan section and a planned ticket's body gain a line, `Needs behaviour: <names>`. It names the needs whose provider's behaviour the task's tests call, not only its signature. `Behaviour` (`domain/plan.rs:231-247`) gains `behaviour_needs`, a subset of `needs`. `lift` (`domain/plan/optimise/lift.rs:31-43`, `:234-254`) never moves such a wait onto a stand-in. The planning brief says when to mark one. BUGS 11's third want becomes the challenger's: its brief asks it to check each task's acceptance against its waits (Calls, 7).

**D35. A re-plan may replace a dropped implementer (S10, rounds S13, 0.6.0's D29).** `PlanInput` and `Behaviour` carry `implements`, apart from `needs` (today `node_of` folds them together, `app/plan/replan.rs:89`). A re-plan's new task may implement a lifted name whose implementer was dropped, only when no open or done ticket still implements it. The signature stays in the filed interface ticket. The reference's `check()` and `lift()` change with it (`.teams/releases/0.6.0/plan-graph/`), and a new fixture, `21-replan-replaces-a-dropped-implementer.json`, covers it.

**D36. `Needs: #n` of the same epic (S8).** `provider` (`app/plan/input.rs:137-148`) maps a `#n` that is a task of the same epic to that task.

**D37. `plan show` leaves out dropped tickets (S8).** Its view and counts skip tickets closed as not planned (`app/plan/show.rs:202-231`), and one line lists them: `dropped: #a, #b`.

**D38. `plan check` refuses an unsigned cross-epic wait (S8).** The `UnsignedWait` rule (`domain/plan/shape.rs:407-441`) runs in `plan check` too (`app/plan/check.rs:188-202`), not only in `plan verify`.

**D39. `Drop:` strands nothing (S8).** A turn whose node is a ticket closed as not planned is not a wait (`domain/plan/read.rs:283-290`). The turn passes to the next ticket.

**D40. The quotient (S18, O7, objectives Q4).** It measures only, and the rerun rule stands. `Measures` (`domain/plan.rs:633-653`) gains `quotient`, as follows:

- `work` is the total weight;
- `critical` is the critical path's weight;
- `lanes` is the lanes `plan show` measures with (4 by default, `app/plan/show.rs:288`);
- the best length the lanes allow is `best = max(critical, ⌈work ÷ lanes⌉)`;
- `quotient = work ÷ (lanes × best)`.

It is 1 when the graph is wide enough to keep every lane busy, and lower the more the chain leaves lanes idle. A pure chain on 4 lanes gives 0.25. `plan show` prints `quotient 0.62 (work 26, critical 8, 4 lanes)`, and `--json` carries it.

### O2: the scheduler's turns (E8)

**D41. The keeper's prompt goes in a file (S8).** The keeper's prompt holds whole design pages (`app/ask/mod.rs:564-580`) and is passed as one argument (`adapters/runner.rs:257-263`, `app/launch.rs:318-321`), past the kernel's per-argument limit ("Argument list too long"). zaf now writes the prompt to `<state>/runs/ask-<n>/prompt.md` and passes a one-line prompt naming it. The keeper's `{root}` is that folder, so its `--add-dir` grants the read.

**D42. Merge order without starvation (S8).** Under R30, the ticket fresh from a fix merges first (`domain/schedule/merge.rs:9-11`, `:92-111`). A ticket passed over at its merge three times now goes first, counted with the existing passed-over count (`PASSED_OVER_LIMIT`, `app/schedule/tick.rs:342-355`).

**D43. The challenger is relaunched after a run with no report (S8).** `challenger_launched` (`app/spawn/tick.rs:195-204`) counts a launch only when it is running or ended with a report. An ended run with no report is launched again once. A second such run raises an escalated question on the epic, marked `Challenge failed: <run>.`.

**D44. A late ruling reaches the fix's brief (S8, #1832).** `rulings_since` (`app/brief/why.rs:167-197`) starts from the newest ended run that built a brief, so a `fix` that only ran `ci-rerun` (`plugins/teams/actions/fix:38-43`) no longer moves the cutoff.

**D45. A fix run reads the CI log (S8).** Forgejo's `check_log` returns a link without fetching it (`adapters/forgejo/forge.rs:511-517`). It now fetches the failed job's log and writes it into the fix's run folder, and the brief names the file. Forgejo 15's endpoint for a job's log is unverified. The part checks it against the server's own API description first, as 0.6.2's D14 did.

**D46. Waiting for the gate does not spend a run's time (S8).** A phase's bound is its action's `timeout`, else `[actions] timeout_minutes`, 30 by default (`app/actions/run.rs:230-235`). The gate inside the run waits on `[gate] slot` (`adapters/slot.rs:1-7`). The slot adapter now writes each wait's length into the run folder, and the bound is extended by it.

**D47. Doctor names a project action older than the pack's (#1302).** A project-tier action that shadows a pack action of the same name, and differs from it, gets a warning line naming both files and `zaf update`.

**D48. A refused delivery waits for its question (S6).** `open_release_once` (`app/schedule/scheduler.rs:325-361`) tries again every tick, running `store-sync` and the full gate (`app/deliver.rs:121-190`). It now skips while the delivery's question is open (`app/deliver.rs:396-411` already knows it). E13 makes a passed tree free in any case.

### O3: the chair (E9)

**D49. The registry prunes; tests keep their own home (S11, Q10, #1317).** `~/.zaf/projects.toml` holds 1,387 entries, 1,379 of them `/tmp/.tmp*/repo` (read 2026-12-05). `Projects::read` (`app/projects.rs:59-66`) marks a gone folder `missing` and never drops it. It now drops it and writes the pruned list back under `projects.lock`, so the registry heals itself. The chair draws what the registry gives (`cli/chair/source.rs:55-86`). Every test that runs zaf's binary does so through `tests/common`, with `ZAF_HOME` and `HOME` set to temporary folders. An architecture test refuses a test file that names `CARGO_BIN_EXE_zaf` anywhere else. That also stops tests reading the real `~/.claude` (`tests/common/mod.rs:217-232`). The three flaky tests are fixed at their causes:

- `status_through_server_matches_cli`: `verb_process` reads a child's pipes to their end, not for 500 ms (`adapters/verb_process.rs:45-47`, `:263-265`);
- `other_verbs_never_move_the_manifest`: it gets its own `HOME`;
- `container_probe_reads_docker_rootless_and_rootful`: the script is written to a temporary name and renamed before it runs (a "Text file busy" race is the likely cause, unproven).

**D50. Where a setting comes from (S12, BUGS 6).** `manifest::layers` merges tables before parsing (`manifest/layers.rs:130-142`). It now keeps the layer each leaf key came from, as `Provenance`: the default, or a file. The chair shows `slots 1 (default)` or `slots 4 (.zaf/local.toml)`.

**D51. Slots are changed in the chair (S12).** A chair control writes `[spawn] slots` to `.zaf/local.toml` through one writer, `settings.local`. It writes under a lock and with `toml_edit`, a new dependency, so the file's other tables and comments stay. Then it asks for a tick. `zaf guard` reads `<state>/local.toml` (`app/guard.rs:19`, `:129-137`) while the layers read `<root>/.zaf/local.toml` (`manifest/layers.rs:40`); both now read the layers' file.

**D52. A raised count takes effect at once (S12, BUGS 6).** The tick joins every planning and challenger launch (`app/spawn/mod.rs:809-846`, `cli/spawn.rs:648-669`). They now launch detached through `zaf launch`, as model phases and the Bookkeeper do, and their end asks for a tick (`app/schedule/request.rs`). The tick still starts at most one model.

**D54. Stale profiles are regenerated by the scheduler (S13, BUGS 8).** The tick refuses on a stale profile (`cli/spawn.rs:441-450`). It now regenerates the profile itself (`profile init` for that profile) when no live run uses it. While one does, launches on that profile wait, and status says `profile build is stale (roles changed); regenerating when its 2 runs end`.

The chair's Bookkeeper switch writes `[bookkeeper] enabled` through `settings.local`. The layer filter for `.zaf/local.toml` (`manifest/layers.rs:200-234`) widens to that key. After a failure (D10) the switch calls `resume`.

### O4: one login for zaf (E10)

**D55. The spike, by hand, before E10 is signed (S14).** It needs one `claude setup-token`, which only you can run, in a browser. Checked in the docs (code.claude.com, read 2026-12-05):

- `setup-token` makes a one-year token and "does not save the token anywhere";
- `CLAUDE_CODE_OAUTH_TOKEN` ranks above a `/login` sign-in and below `ANTHROPIC_API_KEY` and `apiKeyHelper`;
- `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1` "strip[s] credentials from the environments of the subprocesses Claude Code starts, such as Bash commands, hooks, and stdio MCP servers".

The spike confirms on this machine, with Claude Code 2.1.337:

1. `claude -p` runs with the token and a profile folder that holds no `.credentials.json`;
2. with the scrub set, `printenv CLAUDE_CODE_OAUTH_TOKEN` in the instance's Bash prints nothing, and neither does a hook or an MCP server's environment;
3. the run writes no `.credentials.json`;
4. your `~/.claude/.credentials.json` is unchanged, by its hash.

If (2) fails, E10 is not signed as written: the token could then be guarded only by container mode, and the door comes back to you. The answers go into `zaf/memory/` (E14).

**D56. The login store (S14, Q4).** The pack carries a machine-tier action, `login`, with two modes:

- `get` prints the token;
- `save` reads one on stdin.

Its default keeps the token in `<zaf home>/login/token` (mode 600; folder mode 700). zaf holds `<zaf home>/login.lock` around every call (std `File::lock`, as `app/projects.rs:173-193`). The verb `zaf login` has two subcommands:

- `save` reads the token from a terminal, never from an argument, and is refused inside Claude Code: `epic sign`'s seat check, `cli/seat.rs`;
- `status` says when it was saved and when it ends, about one year after, the documented life.

There is no `get` verb.

**D57. Only the launcher hands it on (S14).** `zaf launch` (0.6.1's one launcher) and the keeper's launch call `login get` under the lock. They put the token in the runner's environment only, as `CLAUDE_CODE_OAUTH_TOKEN`, with `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`. They remove `ANTHROPIC_API_KEY` and `ANTHROPIC_AUTH_TOKEN`, which rank above the token. The detached scheduler already drops every `CLAUDE*` variable (`manifest/sections.rs:43-48`), so the token reaches nothing but the runner. Once zaf has a login, `profile init` links no `.credentials.json` into a profile and removes an existing link (`app/profile/mod.rs:380-407`), so no instance reads your file. With no zaf login, today's link stays, and doctor warns `zaf has no login of its own: run zaf login save`. In a container the token travels by name (D70).

**D58. Instances may not read it (S14).** Every profile denies `Read` of `<zaf home>/login/**` and Bash lines naming `login/token` or `CLAUDE_CODE_OAUTH_TOKEN`, beside the credentials rules today (`app/profile/mod.rs:884-892`). `zaf do` refuses the `login` action to every brokered caller. These are advisory, as 0.5.5's D21 says of the policy. What holds is the scrub (D55, step 2), and in container mode that the folder is never mounted.

**D59. A run that fails on login is named (O4, #1301).** A launch whose `report.md` or `errors.log` holds one of the CLI's login failures is `LoginFailed`. The failures seen: "Failed to authenticate", "OAuth session expired and could not be refreshed" (#1301), "Invalid API key". Such a run:

- is not counted as a run: no "got nowhere", no `PlannedNothing`, no empty Bookkeeper run;
- raises one escalated question per version: "zaf's model login failed (<line>): run `zaf login save` in your terminal", marked `Login failed: <run>.`;
- stops launches until a token saved after the failure exists, worked out from `login status`.

### O5: Work, Pretty, Fast (E11)

**D60. Strategies (S15, Q1, Q2).** The manifest gains `[strategies]`, each a named list of actions. `[phases]` maps a type to a strategy name, or to a list as today, so old manifests read. `[versions."<v>".phases]` maps a version's types to other strategies.

```toml
[strategies]
build = ["work", "pretty", "publish", "ci", "review", "merge"]
build-fast = ["work", "pretty", "fast", "publish", "ci", "review", "merge"]

[phases]
Task = "build"
Bug = "build"

[versions."0.7.0".phases]
Task = "build-fast"
```

The pack defaults `build` and `build-fast` (`fill_pack_defaults`, `manifest/document.rs:569-573`); `zaf setup` writes `Task = "build"` into a new manifest (`app/init.rs:629-631`). A task's version is its epic's `Release:` line. `Manifest::phase_list` (`manifest/document.rs:127-131`) takes the version. The manifest refuses:

- a type naming an unknown strategy;
- an empty list, or a name listed twice (as today, `:300-317`);
- `pretty` or `fast` after the phase that opens the pull request. This holds the objectives' order: Work, Pretty, then the CI wait.

**D61. The actions (S15).** The pack gains four actions; `implement` stays for lists that name it.

| Action | kind | ends | What it does |
|---|---|---|---|
| `work` | model | exit | claims the task, opens its slice, runs the programmer, commits; pushes nothing |
| `pretty` | model | exit | D62 |
| `fast` | model | exit | D64 |
| `publish` | zaf | pr-open | runs `slice-pr`: pushes the slice, opens the pull request |

The current phase is derived from end facts at the pull request's head (`domain/schedule/phase.rs:350-369`). Before `publish`, there is no pull request, so a phase with `ends: exit` is read at the slice workspace's head, from the exit the launcher recorded (`app/spawn/phase.rs:382-388`).

**D62. Pretty (S15, Q3).** `zaf brief --phase pretty` gives:

- the ticket;
- the slice's diff against its base, in a file;
- the project's page on how code is divided, from `[pretty] page` (default `divide`, the pack's page; ways sets `solid`);
- the release's papers (D19).

The Pretty instance:

1. writes its review to `<run>/review.md`, one line per finding: `- [<principle>] <file>:<line>: <what> — fixed` or `— asked #<q>`, or the single line `No finding.`;
2. makes the fixes in the workspace and commits them;
3. runs the tests of what it changed (`zaf test`).

The action posts the review with a new verb, `zaf board review <task> --phase pretty` (stdin). The verb parses the review (`pretty-review`) and refuses a finding whose principle is not one of the page's `###` headings. It posts the review on the task with the mark `<!-- zaf:review pretty -->`, read only from trusted logins. The broker runs it only for the roles `pretty` and `fast`.

- Pretty exits 0 when its review is posted.
- A question it raised holds the ticket (`domain/schedule/place.rs:109-115`). When the question is ruled, Pretty runs again with the ruling in its brief: its `on-fail` is `pretty` (`domain/schedule/phase.rs:105-116`).
- Getting nowhere three times at one tree raises the usual question (`domain/schedule/outcome.rs:19-20`).

**D63. Pretty's questions are escalated (objectives Q7).** zaf appends the marker `Pretty: #<task>.` to every question a `pretty` run raises, since the broker knows the role, and to the "got nowhere" question of the `pretty` action. `CauseMarker` (`domain/bookkeeper/cause_marker.rs:16-49`) gains `Pretty`, which lets work past a check, so zaf escalates it on sight at every gather, Bookkeeper on or off. 0.6.2's check 4 then refuses a Bookkeeper ruling on it.

**D64. Fast (S15).** Fast's brief asks for one measure first: a benchmark or a timing the run names, with numbers before and after. Behaviour must not change: the task's tests pass. Its review uses the same format, each finding tagged `[fast]`, posted with `--phase fast`. It runs only in a strategy that lists it.

**D65. Roles (S15).** `[roles.pretty]` and `[roles.fast]` get pack defaults equal to the programmer's: sonnet, high effort, the lean profile, 150 turns. ways sets `[roles.pretty] model = "opus"`.

**D66. You see the phase (O5).** The chair, status and the hub already show a task's phase by name (`app/hub/state/line.rs:231`, `:320-354`; `app/chair/build.rs:447-459`), so they show `work`, `pretty` and `fast` without new code beyond tests.

**D67. ways builds with Pretty.** ways' `.zaf.toml` sets `[phases] Task = "build"` and `Bug = "build"`, `[pretty] page = "solid"`, and `[roles.pretty]`.

### O6: container mode (E12, #1848, read by a sub-agent at 1d7bbc04: all seven still present)

**D68. Gates and the keeper run inside (finding 1).** With `[container]` set, `zaf test` (`app/test.rs:30-45`), `zaf check <task>`'s gate (`cli/check.rs:123-136`) and the keeper (`app/launch.rs:288-350`) run through `runtime.exec`, as `gate_command` does (`app/local_ci/gate_command.rs:46-57`). `Composition` builds a container shell for `tests_shell_in_with_env` and `gate_in_with_env` (`composition.rs:719-805`). zaf's own verbs, run by the broker on the host, are zaf's code and stay there.

**D69. A copy of each profile is mounted (finding 2).** At build start, zaf copies each profile the build uses into `<state>/container/profiles/<p>/` and mounts the copy, never the real folder (`app/container.rs:173-184`). No host process reads the copy. Container mode needs zaf's own login (E10): doctor fails `[container]` without one, since a copy of your credentials file in a container is how logins go stale.

**D70. Secrets travel by name (finding 3).** `CliRuntime::exec` (`adapters/container.rs:154-187`) passes `--env NAME` for each variable and sets the values in the podman client's own environment. Nothing goes on its command line. The fake does the same (`fakes/container.rs:177-183`). That a bare `--env NAME` takes the value from the client's environment is podman's documented behaviour for `--env`; it is unverified here, and the part checks it against podman's own `exec --help`.

**D71. Bind sources exist (finding 4).** Every bind source folder is created before `ensure` (`app/container.rs:150-152`, `app/build.rs:217-222`). The fake refuses a missing host path, so the fake behaves like the real runtime.

**D72. Briefs are mounted (finding 5).** Brief packs move from `<state>/runs/<slug>/` (`app/brief/mod.rs:247-251`) to `<state>/briefs/<slug>/`, which is mounted read-only. `runs/` stays unmounted: it holds launch keys (`app/broker.rs:11-14`).

**D73. The socket's folder is mounted (finding 6).** The broker's socket lives alone in `<state>/broker/`, and the folder is mounted. A re-bind then reaches the container (`app/broker.rs:812-859`, `adapters/container.rs:285-323`).

**D74. Kills reach inside (finding 7).** The launch records the instance's process group inside the container. Time bounds and task stops end it with a new port method, `ContainerRuntime::signal`, which runs `kill` through `exec` (`app/launch.rs:212-264`, `:565-584`; `app/spawn/mod.rs:776-779`; `app/spawn/stop.rs:175-263`).

**D75. Doctor's warning goes.** `NOT_READY` (`app/doctor/container.rs:25-26`, `:62-66`) and its docs line (`tests/docs.rs:122-150`) are removed once D68 to D74 are in.

### O7: no work twice (E13)

**D76. The record of passed trees (S17; a stored record).** It lives in `<state>/cache/gate-passes.jsonl`. The header is `{"shape": 1}`, and each line is `{"kind", "tree", "inputs", "at", "hash"}`:

- `kind` is `gate` (zaf's own gate) or `forge` (the forge's checks);
- `inputs` is a SHA-256. For `gate`, it covers:
  - the `[gate] full` line as run;
  - the gate's environment after `[environment.gate]`, names and values, with values only hashed;
  - the `[container]` image;
  - the output of `[gate] toolchain` when set, a new optional key; ways sets `cargo --version && rustc --version`.

  For `forge`, it covers the names of the checks that passed.

The workflow files and any toolchain file are in the tree, so the tree id covers them; that meets the 2026-11-19 approval's key. Only passes are recorded. The file follows the 2026-11-19 cache rule, as the rulings cache does (`app/bookkeeper/rulings.rs:194-255`):

- a line whose hash fails, or a file that does not read, drops the whole file, and the cost is a run again, never a false pass;
- it is written whole, temp then rename, under `gate-passes.lock`;
- instances are already denied `cache` (`app/profile/mod.rs:835-842`).

**D77. zaf's own gate answers a passed tree at once (S17).** `gate_at` (`app/local_ci/run.rs:194-234`) looks up the key first. On a pass, it answers at once, logs `passed at <tree>` and prepares no checkout. On a run that passes, it records the pass. `ci_tick` gives a new head whose tree passed a passed check record at once (`app/local_ci.rs:119-122`). Delivery's `gate_tree` (`app/deliver.rs:168-171`) then costs nothing on a tree that passed.

**D78. The forge: no wait and no re-run on a passed tree (S17, objectives Q5).** When every check at a commit is green, zaf records a `forge` pass for that commit's tree. Then:

- `zaf check pr`'s ci step (`app/check/step/ci.rs:15-51`) answers clean at once for a pull request head whose tree has a forge pass;
- `ci-wait` (`plugins/teams/actions/ci-wait`) asks `zaf check tree` first;
- `ci-rerun` refuses with `passed at <tree>` (`plugins/teams/actions/ci-rerun`).

A pass of zaf's own gate does not stand for the forge's checks, nor the reverse (Calls, 9). The forge's own run still starts on every push; zaf cannot stop it (objectives Q5).

**D79. `zaf check tree <commit> [--kind gate|forge]`.** It prints `passed at <tree>` and exits 0, or exits 1. Actions call it.

</details>

<details>
<summary><b>Architecture: modules, interfaces, data shapes</b></summary>

zaf stays ports and adapters. The new rules are pure and live in the domain:

- the last ticks;
- the epic hold;
- the Bookkeeper's failure;
- the strategy lists;
- the Pretty review's parse;
- the behaviour waits;
- the quotient;
- the gate key.

The board gains one port method, `close_epic`, and the container runtime gains one, `signal`. Each passes its contract suite on every adapter (Liskov).

### Modules

| Id | Where | What it owns | New or changed |
|---|---|---|---|
| M1 | `domain/schedule/ticks.rs`, `app/schedule/trace.rs`, `cli/scheduler.rs`, `cli/spawn.rs` | the tick's record and `last_ticks` (D1) | new, changed |
| M2 | `app/status.rs`, `app/hub/state.rs`, `app/hub/next.rs`, `app/chair/build.rs` | what the screens show: failed ticks, held epics, the Bookkeeper's failure (D2, D5, D10) | changed |
| M3 | `app/preflight.rs`, `app/doctor.rs`, `app/doctor/hub.rs`, `app/hub/service.rs` | the shared preflight; the hub's unit and its health (D3, D11) | new, changed |
| M4 | `domain/spawn/hold.rs`, `app/spawn/tick.rs`, `app/plan/again.rs`, `cli/plan.rs` | the epic hold, the cap, `plan again`, the vocabulary hold (D5 to D9) | new, changed |
| M5 | `domain/bookkeeper/empty_run.rs`, `app/bookkeeper/*`, `cli/bookkeeper.rs`, `manifest/sections.rs` | the Bookkeeper's failure and `resume`; the timer; its role default (D10, D53) | changed |
| M6 | `app/check/*`, `cli/check.rs`, `app/schedule/ask.rs`, `plugins/teams/actions/review`, `base-open*` | `check base`, `BaseFails`, the lane held, the last message (D12 to D14) | changed |
| M7 | `composition.rs`, `app/launch.rs`, `app/broker.rs`, `app/brief/*`, `app/ask/*`, `app/profile/mod.rs`, `app/begin.rs` | what an instance is given (D15 to D22) | changed |
| M8 | `ports/board.rs`, `adapters/*/board.rs`, `adapters/notes.rs`, `adapters/issues.rs`, `app/board.rs`, `cli/board.rs`, `cli/slice.rs`, `app/spawn/stop*`, `app/bookkeeper/rulings.rs`, `cli/json.rs` | the board's verbs and marks (D23 to D33) | changed, new |
| M9 | `domain/plan/*`, `app/plan/*`, `.teams/releases/0.6.0/plan-graph/` | the plan graph and the quotient (D34 to D40) | changed |
| M10 | `app/ask/mod.rs`, `domain/schedule/merge.rs`, `app/brief/why.rs`, `adapters/forgejo/forge.rs`, `adapters/slot.rs`, `app/deliver.rs` | the scheduler's turns (D41 to D48) | changed |
| M11 | `app/projects.rs`, `manifest/layers.rs`, `app/settings.rs`, `cli/chair/*`, `app/spawn/mod.rs`, `tests/common/mod.rs` | the chair, the settings writer, the registry, the tests' homes (D49 to D54) | changed, new |
| M12 | `app/login.rs`, `cli/login.rs`, `plugins/teams/actions/login`, `app/launch.rs`, `app/profile/mod.rs` | zaf's own login (D56 to D59) | new, changed |
| M13 | `manifest/document.rs`, `manifest/sections.rs`, `domain/pretty.rs`, `plugins/teams/actions/{work,pretty,fast,publish}`, `zaf/assets/spawn/pretty-brief.md` | strategies, the four actions, Pretty's review (D60 to D67) | new, changed |
| M14 | `app/container.rs`, `adapters/container.rs`, `fakes/container.rs`, `ports/container.rs` | container mode (D68 to D75) | changed |
| M15 | `app/local_ci/passes.rs`, `app/local_ci/run.rs`, `app/check/step/ci.rs`, `plugins/teams/actions/ci-wait`, `ci-rerun` | the record of passed trees (D76 to D79) | new, changed |
| M16 | `docs/zaf-actions.md`, `zaf/assets/interface.md`, `zaf/memory/`, `.zaf.toml`, `zaf/BUGS.md` | the records | changed |

### Interfaces

| Id | Interface | Shape |
|---|---|---|
| I1 | The tick's record (zaf's own) | `ticks.jsonl` lines keep `error` with the sentence; read back by `last_ticks` |
| I2 | **The plan-again mark** (external, a one-way door) | a comment on the epic opening `<!-- zaf:plan-again -->`, then the note; read only from a trusted login (D7) |
| I3 | **The verbs** (MCP tools, by 0.5.5's D2) | `zaf plan again <epic> [<note>]`; `zaf bookkeeper resume`; `zaf check base [--version <v>]`; `zaf check tree <commit> [--kind gate\|forge]`; `zaf board drop <task> <reason>`; `zaf board review <task> --phase pretty\|fast` (stdin); `zaf slice drop <task> --version <v>`; `zaf login save\|status` |
| I4 | **The verdict** (external: the `review` action reads it) | `zaf check pr` exits 3 for `BaseFails` (D13) |
| I5 | **The settings** (external, a one-way door) | `[strategies]`; `[phases]` values a name or a list; `[versions."<v>".phases]`; `[pretty] page`; `[roles.*] disallowed_tools`; `[roles.pretty]`, `[roles.fast]`, `[roles.bookkeeper]` defaults; `[gate] toolchain`; `.zaf/local.toml` takes `[bookkeeper] enabled` |
| I6 | **The `login` action** (external: a machine may replace it) | modes `get` (prints the token) and `save` (stdin); exit 0, or 1 with no token; zaf holds `<home>/login.lock` around each call |
| I7 | **The Pretty review** (external, a one-way door) | lines `- [<principle>] <file>:<line>: <what> — fixed\|asked #<q>`, or `No finding.`; posted with `<!-- zaf:review pretty -->` or `<!-- zaf:review fast -->` |
| I8 | **The planned body's `Needs behaviour:` line** (external, a one-way door) | `Needs behaviour: <name>, <name>`; each also a need (D34) |
| I9 | The record of passed trees (zaf's own) | `<state>/cache/gate-passes.jsonl` (D76) |
| I10 | The Board port | `fn close_epic(&self, epic: TicketId) -> Result<(), PortError>`, defaulting to "not supported" |
| I11 | The ContainerRuntime port | `fn signal(&self, id: &ContainerId, group: i32) -> Result<(), PortError>` |
| I12 | The runner's environment | `CLAUDE_CODE_OAUTH_TOKEN` and `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1` set; `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` removed (D57) |
| I13 | The question markers zaf adds | `Ticks failed: <n>.`, `Replan cap: <n>.`, `Planning failed: <run>.`, `Challenge failed: <run>.`, `Login failed: <run>.`, `Pretty: #<task>.` |

### Data shapes

- **Ticket bodies** gain `Needs behaviour:` (I8). An older zaf reads such a body with the line ignored or refused; that is unverified, and the part's test says which.
- **Plan input** carries `implements` (D35).
- **The board** gains two marks (I2, I7) and nothing else; the ruling mark's reading narrows to trusted logins (D27).
- **The state folder** gains `cache/gate-passes.jsonl`, `bookkeeper.resumed`, a run's `vocabulary-refused`, `briefs/`, `broker/` and `container/profiles/`.
- **The zaf home** gains `login/token` and `login.lock`; `projects.toml` is pruned.
- **The manifest** gains I5's keys. Every manifest that loads today still loads.

</details>

## Vocabulary

The release's names. Areas are parts of the system in words.

```toml vocabulary
[areas]
"tick-record" = "the tick's line in ticks.jsonl, its cause, and the count of failed ticks"
"screens" = "what zaf status, the chair's inbox and the hub's state show"
"doctor" = "zaf doctor and its checks"
"preflight" = "the checks a tick runs after loading the manifest, shared with doctor"
"hub-service" = "the hub's systemd unit, its env file, and its health in doctor"
"scheduler-questions" = "the questions and escalations zaf raises itself, and their markers"
"epic-holds" = "why the tick holds an epic, the cap, and plan again"
"epic-launches" = "the tick's planning and challenger launches"
"bookkeeper" = "the Bookkeeper's runs, failure, resume, timer and role"
"red-base" = "the base's gate at the start, and the base-fails verdict"
"check" = "zaf check: pr, base, tree"
"launcher" = "zaf launch, its line and its environment"
"discovery" = "finding the project root"
"briefs" = "zaf brief, the release papers in a run, and the fix's brief"
"keeper" = "zaf ask's keeper and its pages"
"profiles" = "profile generation, deny rules and staleness"
"roles" = "role settings and their tool limits"
"pack-actions" = "the pack's action files"
"pack-prompts" = "the pack's standing briefs and agent files"
"board-verbs" = "zaf board's and zaf slice's subcommands"
"board-adapters" = "the Forgejo, GitHub, on-disk and fake boards, and their markers"
"rulings-cache" = "the cache of ruled questions"
"json-output" = "every verb's --json"
"stops" = "zaf spawn stop, for a task and for the build"
"plan-graph" = "the plan's domain: bodies, the optimiser, refusals, measures"
"plan-verbs" = "plan check, plan show, plan file and re-plans"
"merge-order" = "the order tickets merge in"
"forge-adapters" = "the Forgejo and GitHub forges"
"delivery" = "isolated mode's delivery of the integration branch"
"registry" = "the machine's list of projects"
"tests-harness" = "tests/common and the architecture tests"
"manifest" = "the manifest's sections, layers, provenance and refusals"
"settings-writer" = "zaf's writes to .zaf/local.toml"
"chair" = "the captain's chair: tabs, controls, panes"
"login" = "zaf's own model login: the action, the verb, the lock"
"strategies" = "strategies, the phase lists and versions"
"phase-model" = "how a task's current phase is read"
"pretty" = "the Pretty and Fast reviews: parse, verb, briefs"
"container" = "container mode: mounts, exec, kills"
"gate-passes" = "the record of passed trees and its key"
"local-ci" = "zaf's own gate and local CI"
"docs" = "the design pages under docs and the interface page"
"memory" = "zaf's memory notes"
"project-manifest" = "ways' own .zaf.toml"
"bugs-file" = "zaf/BUGS.md"

[names."trace"]
no_signature = true
existing = "zaf/src/app/schedule/trace.rs"

[names."scheduler-host"]
no_signature = true
existing = "zaf/src/cli/scheduler.rs"

[names."scheduler-loop"]
no_signature = true
existing = "zaf/src/app/schedule/scheduler.rs"

[names."spawn-cli"]
no_signature = true
existing = "zaf/src/cli/spawn.rs"

[names."status"]
no_signature = true
existing = "zaf/src/app/status.rs"

[names."status-cli"]
no_signature = true
existing = "zaf/src/cli/status.rs"

[names."status-bookkeeper"]
no_signature = true
existing = "zaf/src/app/status/bookkeeper.rs"

[names."hub-state"]
no_signature = true
existing = "zaf/src/app/hub/state.rs"

[names."hub-next"]
no_signature = true
existing = "zaf/src/app/hub/next.rs"

[names."hub-service"]
no_signature = true
existing = "zaf/src/app/hub/service.rs"

[names."hub-service-cli"]
no_signature = true
existing = "zaf/src/cli/hub/service.rs"

[names."doctor"]
no_signature = true
existing = "zaf/src/app/doctor.rs"

[names."doctor-cli"]
no_signature = true
existing = "zaf/src/cli/doctor.rs"

[names."doctor-hub"]
no_signature = true
existing = "zaf/src/app/doctor/hub.rs"

[names."doctor-container"]
no_signature = true
existing = "zaf/src/app/doctor/container.rs"

[names."tick"]
no_signature = true
existing = "zaf/src/app/spawn/tick.rs"

[names."spawn"]
no_signature = true
existing = "zaf/src/app/spawn/mod.rs"

[names."spawn-phase"]
no_signature = true
existing = "zaf/src/app/spawn/phase.rs"

[names."escalations"]
no_signature = true
existing = "zaf/src/app/spawn/escalations.rs"

[names."escalations-on-sight"]
no_signature = true
existing = "zaf/src/app/spawn/escalations/on_sight.rs"

[names."scheduler-questions"]
no_signature = true
existing = "zaf/src/app/schedule/ask.rs"

[names."cause-marker"]
no_signature = true
existing = "zaf/src/domain/bookkeeper/cause_marker.rs"

[names."schedule-record"]
no_signature = true
existing = "zaf/src/app/schedule/record.rs"

[names."tick-request"]
no_signature = true
existing = "zaf/src/app/schedule/request.rs"

[names."schedule-tick"]
no_signature = true
existing = "zaf/src/app/schedule/tick.rs"

[names."gather"]
no_signature = true
existing = "zaf/src/app/schedule/gather.rs"

[names."wait"]
no_signature = true
existing = "zaf/src/domain/schedule/wait.rs"

[names."phase"]
no_signature = true
existing = "zaf/src/domain/schedule/phase.rs"

[names."outcome"]
no_signature = true
existing = "zaf/src/domain/schedule/outcome.rs"

[names."merge-order"]
no_signature = true
existing = "zaf/src/domain/schedule/merge.rs"

[names."empty-run"]
no_signature = true
existing = "zaf/src/domain/bookkeeper/empty_run.rs"

[names."bookkeeper-runs"]
no_signature = true
existing = "zaf/src/app/bookkeeper/runs.rs"

[names."bookkeeper-due"]
no_signature = true
existing = "zaf/src/app/bookkeeper/due.rs"

[names."bookkeeper-launch"]
no_signature = true
existing = "zaf/src/app/bookkeeper/launch.rs"

[names."bookkeeper-brief"]
no_signature = true
existing = "zaf/src/app/bookkeeper/brief.rs"

[names."bookkeeper-cli"]
no_signature = true
existing = "zaf/src/cli/bookkeeper.rs"

[names."rulings-cache"]
no_signature = true
existing = "zaf/src/app/bookkeeper/rulings.rs"

[names."composition"]
no_signature = true
existing = "zaf/src/composition.rs"

[names."launcher"]
no_signature = true
existing = "zaf/src/app/launch.rs"

[names."broker"]
no_signature = true
existing = "zaf/src/app/broker.rs"

[names."verb-process"]
no_signature = true
existing = "zaf/src/adapters/verb_process.rs"

[names."release"]
no_signature = true
existing = "zaf/src/app/release.rs"

[names."begin"]
no_signature = true
existing = "zaf/src/app/begin.rs"

[names."spawn-start"]
no_signature = true
existing = "zaf/src/cli/spawn_start.rs"

[names."brief"]
no_signature = true
existing = "zaf/src/app/brief/mod.rs"

[names."keeper"]
no_signature = true
existing = "zaf/src/app/ask/mod.rs"

[names."ask-cli"]
no_signature = true
existing = "zaf/src/cli/ask.rs"

[names."profile"]
no_signature = true
existing = "zaf/src/app/profile/mod.rs"

[names."profile-stamp"]
no_signature = true
existing = "zaf/src/app/profile/stamp.rs"

[names."policy"]
no_signature = true
existing = "zaf/src/domain/mcp.rs"

[names."cli"]
no_signature = true
existing = "zaf/src/cli.rs"

[names."slice-cli"]
no_signature = true
existing = "zaf/src/cli/slice.rs"

[names."board"]
no_signature = true
existing = "zaf/src/ports/board.rs"

[names."app-board"]
no_signature = true
existing = "zaf/src/app/board.rs"

[names."board-cli"]
no_signature = true
existing = "zaf/src/cli/board.rs"

[names."board.forgejo"]
no_signature = true
existing = "zaf/src/adapters/forgejo/board.rs"

[names."board.github"]
no_signature = true
existing = "zaf/src/adapters/github/board.rs"

[names."board.local"]
no_signature = true
existing = "zaf/src/adapters/local_board.rs"

[names."board.fake"]
no_signature = true
existing = "zaf/src/fakes/board.rs"

[names."markers"]
no_signature = true
existing = "zaf/src/adapters/notes.rs"

[names."stop"]
no_signature = true
existing = "zaf/src/app/spawn/stop.rs"

[names."stop-build"]
no_signature = true
existing = "zaf/src/app/spawn/stop/build.rs"

[names."epic"]
no_signature = true
existing = "zaf/src/domain/epic.rs"

[names."plan"]
no_signature = true
existing = "zaf/src/domain/plan.rs"

[names."plan-body"]
no_signature = true
existing = "zaf/src/domain/plan/body.rs"

[names."plan-text"]
no_signature = true
existing = "zaf/src/domain/plan/text.rs"

[names."lift"]
no_signature = true
existing = "zaf/src/domain/plan/optimise/lift.rs"

[names."refuse"]
no_signature = true
existing = "zaf/src/domain/plan/refuse.rs"

[names."measure"]
no_signature = true
existing = "zaf/src/domain/plan/measure.rs"

[names."shape"]
no_signature = true
existing = "zaf/src/domain/plan/shape.rs"

[names."replan"]
no_signature = true
existing = "zaf/src/app/plan/replan.rs"

[names."plan-show"]
no_signature = true
existing = "zaf/src/app/plan/show.rs"

[names."plan-check"]
no_signature = true
existing = "zaf/src/app/plan/check.rs"

[names."plan-cli"]
no_signature = true
existing = "zaf/src/cli/plan.rs"

[names."plan-tickets"]
no_signature = true
existing = "zaf/src/app/plan/tickets.rs"

[names."plan-file"]
no_signature = true
existing = "zaf/src/app/plan/file.rs"

[names."plan-graph-reference"]
no_signature = true
existing = ".teams/releases/0.6.0/plan-graph/README.md"

[names."registry"]
no_signature = true
existing = "zaf/src/app/projects.rs"

[names."chair-source"]
no_signature = true
existing = "zaf/src/cli/chair/source.rs"

[names."chair-controls"]
no_signature = true
existing = "zaf/src/cli/chair/build.rs"

[names."chair"]
no_signature = true
existing = "zaf/src/app/chair.rs"

[names."chair-build"]
no_signature = true
existing = "zaf/src/app/chair/build.rs"

[names."layers"]
no_signature = true
existing = "zaf/src/manifest/layers.rs"

[names."manifest"]
no_signature = true
existing = "zaf/src/manifest/sections.rs"

[names."manifest-document"]
no_signature = true
existing = "zaf/src/manifest/document.rs"

[names."init"]
no_signature = true
existing = "zaf/src/app/init.rs"

[names."container"]
no_signature = true
existing = "zaf/src/app/container.rs"

[names."container-adapter"]
no_signature = true
existing = "zaf/src/adapters/container.rs"

[names."container-fake"]
no_signature = true
existing = "zaf/src/fakes/container.rs"

[names."container-port"]
no_signature = true
existing = "zaf/src/ports/container.rs"

[names."zaf-test"]
no_signature = true
existing = "zaf/src/app/test.rs"

[names."check-cli"]
no_signature = true
existing = "zaf/src/cli/check.rs"

[names."check-ci-step"]
no_signature = true
existing = "zaf/src/app/check/step/ci.rs"

[names."local-ci"]
no_signature = true
existing = "zaf/src/app/local_ci.rs"

[names."gate-run"]
no_signature = true
existing = "zaf/src/app/local_ci/run.rs"

[names."gate-tree"]
no_signature = true
existing = "zaf/src/app/local_ci/gate_tree.rs"

[names."deliver"]
no_signature = true
existing = "zaf/src/app/deliver.rs"

[names."actions-metadata"]
no_signature = true
existing = "zaf/src/app/actions/metadata.rs"

[names."actions-run"]
no_signature = true
existing = "zaf/src/app/actions/run.rs"

[names."forge"]
no_signature = true
existing = "zaf/src/ports/forge.rs"

[names."newtypes"]
no_signature = true
existing = "zaf/src/newtype.rs"

[names."tests-common"]
no_signature = true
existing = "zaf/tests/common/mod.rs"

[names."architecture-test"]
no_signature = true
existing = "zaf/tests/architecture.rs"

[names."board-contract"]
no_signature = true
existing = "zaf/tests/board_contract.rs"

[names."docs-test"]
no_signature = true
existing = "zaf/tests/docs.rs"

[names."memory-vocabulary-test"]
no_signature = true
existing = "zaf/tests/memory_vocabulary.rs"

[names."manifest-test"]
no_signature = true
existing = "zaf/tests/local_manifest.rs"

[names."mcp-server-test"]
no_signature = true
existing = "zaf/tests/mcp_server.rs"

[names."planning-brief"]
no_signature = true
existing = "zaf/assets/spawn/planning-brief.md"

[names."challenger-brief"]
no_signature = true
existing = "zaf/assets/spawn/challenger-brief.md"

[names."programmer-agent"]
no_signature = true
existing = "plugins/teams/agents/programmer.md"

[names."action.base-open"]
no_signature = true
existing = "plugins/teams/actions/base-open"

[names."action.base-open-git"]
no_signature = true
existing = "plugins/teams/actions/base-open.git"

[names."action.implement"]
no_signature = true
existing = "plugins/teams/actions/implement"

[names."action.fix"]
no_signature = true
existing = "plugins/teams/actions/fix"

[names."action.review"]
no_signature = true
existing = "plugins/teams/actions/review"

[names."action.ci-wait"]
no_signature = true
existing = "plugins/teams/actions/ci-wait"

[names."action.ci-rerun"]
no_signature = true
existing = "plugins/teams/actions/ci-rerun"

[names."action.slice-pr"]
no_signature = true
existing = "plugins/teams/actions/slice-pr"

[names."interface-page"]
no_signature = true
existing = "zaf/assets/interface.md"

[names."docs.actions"]
no_signature = true
existing = "docs/zaf-actions.md"

[names."memory.vocabulary"]
no_signature = true
existing = "zaf/memory/domain/vocabulary.md"

[names."memory.scheduler"]
no_signature = true
existing = "zaf/memory/domain/scheduler.md"

[names."memory.chair"]
no_signature = true
existing = "zaf/memory/domain/chair.md"

[names."project-manifest"]
no_signature = true
existing = ".zaf.toml"

[names."bugs-file"]
no_signature = true
existing = "zaf/BUGS.md"

[names."tick.record"]
signature = "text_newtype! { TickFailure } pub struct TickRecord { pub at: SystemTime, pub failure: Option<TickFailure> } pub struct LastTicks { pub last: Option<TickRecord>, pub failed_in_a_row: u32 } pub fn last_ticks(records: &[TickRecord]) -> LastTicks"
epic = 2013

[names."tick.preflight"]
signature = "pub enum PreflightCheck { Runner(RoleName), Profile(Profile), Environment } pub struct PreflightFailure { pub check: PreflightCheck, pub detail: TickFailure } pub fn preflight(composition: &Composition) -> Vec<PreflightFailure>"
epic = 2013

[names."hub.env-file"]
signature = "pub fn write_env_file(path: &Path, vars: &[(String, String)]) -> std::io::Result<()>"
epic = 2013

[names."hub.health"]
signature = "pub enum HubHealth { NotInstalled, Running, CrashLoop { restarts: u32, last_line: String }, Failed { last_line: String } } pub fn hub_health(show: &str, journal_last: Option<&str>) -> HubHealth"
epic = 2013

[names."epic.hold"]
signature = "pub enum EpicHold { Questioned(TicketId), PlannedNothing { runs: u32 }, PlanningFailed { runs: u32 }, VersionHeld { by: TicketId, question: TicketId }, ReplanCap { runs: u32 } } pub struct PlanningRun { pub ended_at: Option<SystemTime>, pub exit: Option<ExitCode>, pub filed: bool, pub vocabulary_refused: bool, pub from_ruling: bool } pub struct EpicFacts { pub epic: TicketId, pub open_questions: Vec<TicketId>, pub planning: Vec<PlanningRun>, pub newer_trigger: bool, pub plan_again: bool, pub version_held_by: Option<(TicketId, TicketId)> } pub fn epic_hold(facts: &EpicFacts) -> Option<EpicHold>; impl EpicHold { pub fn reason(&self) -> String; pub fn way_out(&self, epic: TicketId) -> String }"
epic = 2014

[names."plan.again"]
signature = "pub const PLAN_AGAIN_MARK: &str = \"<!-- zaf:plan-again -->\"; pub fn plan_again(board: &dyn Board, epic: TicketId, note: Option<&RulingText>) -> Result<(), PortError>"
epic = 2014

[names."bookkeeper.failed"]
signature = "pub struct BookkeeperFailure { pub run: InstanceName, pub last_line: Option<String> } pub fn failed(runs: &[BookkeeperRun], resumed_at: Option<SystemTime>) -> Option<BookkeeperFailure>; pub fn left_twice(runs: &[BookkeeperRun], open: &[TicketId]) -> Vec<TicketId>"
epic = 2015

[names."bookkeeper.resume"]
signature = "pub fn resume(composition: &Composition) -> std::io::Result<SystemTime>"
epic = 2015

[names."check.base"]
signature = "pub fn check_base(composition: &Composition, version: &ReleaseVersion) -> Result<CheckState, PortError>"
epic = 2016

[names."verdict.base-fails"]
signature = "pub enum Verdict { Clean, MustFix, StepFailed, BaseFails }"
epic = 2016

[names."run.last-message"]
signature = "pub fn last_message(run_dir: &Path) -> Option<String>"
epic = 2016

[names."launch.describe"]
signature = "pub struct LaunchLines { pub launch: String, pub runner: String } pub fn describe_launch(composition: &Composition, role: &RoleName, run_dir: &Path) -> Result<LaunchLines, PortError>"
epic = 2017

[names."papers.stage"]
signature = "pub struct Paper { pub name: RepoPath, pub signed: bool } pub fn stage_papers(composition: &Composition, version: &ReleaseVersion, run_dir: &Path) -> Result<Vec<Paper>, PortError>"
epic = 2017

[names."role.tool-limits"]
signature = "pub struct RoleSection { pub disallowed_tools: Vec<ToolName> }"
epic = 2017

[names."board.close-epic"]
signature = "fn close_epic(&self, epic: TicketId) -> Result<(), PortError>"
epic = 2018

[names."epics.done"]
signature = "pub struct EpicTasks { pub epic: TicketId, pub done: u32, pub dropped: u32, pub open: u32, pub questions_open: bool } pub fn done_epics(epics: &[EpicTasks]) -> Vec<TicketId>"
epic = 2018

[names."json.print"]
signature = "pub fn print_json<T: serde::Serialize>(value: &T) -> std::io::Result<()>; pub fn clean_json(text: &str) -> String"
epic = 2018

[names."needs-behaviour"]
signature = "pub struct Behaviour { pub needs: BTreeSet<Name>, pub behaviour_needs: BTreeSet<Name>, pub implements: BTreeSet<Name> }"
epic = 2019

[names."plan.quotient"]
signature = "pub fn quotient(work: u32, critical: u32, lanes: u32) -> f64"
epic = 2019

[names."keeper.prompt-file"]
signature = "pub fn write_prompt(run_dir: &Path, prompt: &str) -> std::io::Result<PathBuf>"
epic = 2020

[names."manifest.provenance"]
signature = "pub enum Provenance { Default, File(PathBuf) } pub fn provenance(&self, key: &str) -> Provenance"
epic = 2021

[names."settings.local"]
signature = "pub enum LocalSetting { Slots(NonZeroU32), BookkeeperEnabled(bool) } pub fn set_local(composition: &Composition, setting: LocalSetting) -> Result<(), PortError>"
epic = 2021

[names."registry.prune"]
signature = "pub fn prune(home: &Path) -> std::io::Result<Vec<PathBuf>>"
epic = 2021

[names."login"]
signature = "pub struct ModelLogin { pub saved_at: SystemTime } pub fn status(composition: &Composition) -> Result<Option<ModelLogin>, PortError>; pub fn save(composition: &Composition, token: &str) -> Result<ModelLogin, PortError>; pub fn token_for_launch(composition: &Composition) -> Result<Option<String>, PortError>"
epic = 2022

[names."login.failed"]
signature = "pub fn failed_on_login(text: &str) -> bool"
epic = 2022

[names."strategies"]
signature = "text_newtype! { StrategyName } pub enum TypePhases { Strategy(StrategyName), List(Vec<ActionName>) } pub fn phase_list(&self, kind: &str, version: Option<&ReleaseVersion>) -> Option<Vec<ActionName>>"
epic = 2023

[names."pretty-review"]
signature = "text_newtype! { PrincipleName } pub enum Settled { Fixed, Asked(TicketId) } pub struct ReviewFinding { pub principle: PrincipleName, pub place: String, pub what: String, pub settled: Settled } pub struct PrettyReview { pub findings: Vec<ReviewFinding> } pub fn parse_review(text: &str, principles: &[PrincipleName]) -> Result<PrettyReview, Vec<String>>; pub fn principles(page: &str) -> Vec<PrincipleName>"
epic = 2023

[names."container.signal"]
signature = "fn signal(&self, id: &ContainerId, group: i32) -> Result<(), PortError>"
epic = 2024

[names."gate-passes"]
signature = "pub enum PassKind { Gate, Forge } text_newtype! { InputsDigest } pub struct GateKey { pub kind: PassKind, pub tree: TreeId, pub inputs: InputsDigest } pub fn passed(state: &Path, key: &GateKey) -> bool; pub fn record_pass(state: &Path, key: &GateKey) -> std::io::Result<()>"
epic = 2025

[names."gate-key"]
signature = "pub fn gate_key(composition: &Composition, tree: &TreeId) -> Result<GateKey, PortError>; pub fn forge_key(tree: &TreeId, checks: &[String]) -> GateKey"
epic = 2025
```

## One-way doors

From the objectives, each decided:

- **The model login (O4, S14):** Q4 and D56 to D58. A token in a mode-600 file behind the pack's `login` action and zaf's lock. Only the launcher reads it, and Claude Code's scrub keeps it out of an instance's shells, which the spike confirms before E10 is signed (D55).
- **Container isolation (O6, S16):** D68 to D74, each #1848's own fix. A container mounts copies of profiles, the briefs folder read-only and the socket's folder, and never `runs/`. Secrets travel by name, and container mode needs zaf's own login.
- **Who is trusted on the board (S7, #1316):** D27 and D28. The ruling mark, the planning marker and `report`'s comment are read only from trusted logins. Signatures are unchanged (objectives Q8).
- **What lets a task merge (O5, S15):** Q3, D60 to D63. Pretty runs before the push. Its questions hold the ticket and are escalated, never ruled by the Bookkeeper. The merge comes after CI, as the objectives' Q7 set.
- **The profiles' deny rules (S5):** D21. `Write(…)` dropped, `Edit(…)` kept, checked in the pre-release run.
- **Strategies in the manifest, the Bookkeeper's default role (S15, S13):** D60 (Q1, Q2) and D53. Every manifest that loads today still loads.
- **Stored records (S10, S17):** D35 (`implements` in the plan input) and D76 (the record of passed trees, zaf's own cache, never a contract).
- **What an instance may read (S5, Q2):** D15. 0.6.1's boundary is kept; the dry run is made to agree with it.
- **The hub service's token (S3):** Q5 and D11.
- **Tool limits per role (#1303):** D20.
- **A fix instance raising a question (BUGS 10):** D14. The policy already allows it; the part finds why the call was refused.
- **The behaviour mark on `Needs` (BUGS 11):** D34, a line of its own (I8).
- **A verb that closes a task as not planned (S5):** D24. Refused to instances.

New doors this design opens:

- **The plan-again mark (I2)** is read back to launch planning.
- **The Pretty review's format and mark (I7)** are a contract between zaf and the pack's Pretty brief.
- **`zaf check pr`'s exit 3 (I4)** is read by the `review` action.
- **The `login` action (I6)** is a contract a machine may implement.
- **The new verbs (I3)** are MCP tools and command lines.
- **Planning launches stop holding the tick (D52).** This changes a documented behaviour (`cli/spawn.rs:16-20`, `app/schedule/scheduler.rs:13-15`).

## Epics

| Id | Filed | Epic | Serves | Waits on (names) |
|---|---|---|---|---|
| E1 | #2013 | A stopped tick is loud: its record, the screens, doctor's preflight, the escalation, the hub service | O1 | nothing |
| E2 | #2014 | A held epic says why: the hold, rulings that clear it, the cap, `plan again`, failed planning, the vocabulary hold | O1, O2 | E4's `run.last-message` |
| E3 | #2015 | The Bookkeeper, on and loud: its default role, its failure, `resume`, the timer | O1, O2, O3 | nothing |
| E4 | #2016 | A red base is the base's: `check base`, `BaseFails`, the lane held, the fix's question and last message | O1, O2 | nothing (E13 makes its gate free on a passed tree, with no new name) |
| E5 | #2017 | What an instance is given: the dry run, the root, `existing` paths, `base-open`, the papers, tool limits, deny rules, unknown pages | O2 | nothing |
| E6 | #2018 | The board's verbs and marks: drops, done epics, stops, trusted marks, the cache, paging, JSON | O2 | nothing |
| E7 | #2019 | The plan graph: behaviour waits, implements, same-epic needs, `plan show`, unsigned waits, `Drop:`, the quotient | O2, O7 | nothing |
| E8 | #2020 | The scheduler's turns: the keeper's prompt, merge order, the challenger, the fix's brief and log, the gate's wait, older actions, delivery | O2 | nothing |
| E9 | #2021 | The chair: tabs, the tests' homes, where a setting comes from, slots, a tick that does not wait, the Bookkeeper switch, stale profiles | O3, O2 | E3's `bookkeeper.resume` |
| E10 | #2022 | One login for zaf: the action and the lock, the launcher, profiles, denies, doctor, a failed login | O4 | nothing (signed after the spike, D55) |
| E11 | #2023 | Work, Pretty, Fast: strategies, the four actions, Pretty's review and its questions | O5 | E5's `papers.stage` |
| E12 | #2024 | Container mode runs: #1848's seven findings | O6 | E10's `login` |
| E13 | #2025 | No work twice: the record of passed trees, the local gate, the forge, `check tree` | O7, O2 | nothing |
| E14 | #2026 | The records: docs, memory, the interface page, ways' manifest, BUGS.md | all | the names it documents |

E1, E3, E4, E5, E6, E7, E8 and E13 start at once, and E10 once the spike is done. E2 follows E4; E9 follows E3; E11 follows E5; E12 follows E10; E14 closes. Each epic's body on the board carries its parts, with a "Done when" line naming the tests for each part, and points back here.

<details>
<summary><b>Each epic's parts</b></summary>

**E1. A stopped tick is loud** (S1, S3; BUGS 1, 5; D1 to D4, D11)

1. *The tick's record keeps its cause.*
   Done when: `stopped_tick_records_the_refusal_sentence`, `tick_that_cannot_load_the_manifest_writes_a_stopped_line`, `trace_reads_back_a_stopped_ticks_error` and `last_ticks_counts_failures_in_a_row` pass.
2. *Every screen shows a failed tick.*
   Done when: `status_shows_the_last_tick_and_its_error`, `status_json_problems_hold_a_failed_tick`, `hub_state_carries_the_last_tick_result` and `chair_inbox_shows_a_failed_tick` pass.
3. *Doctor runs the tick's preflight.*
   Done when: `doctor_fails_on_a_runner_command_the_tick_refuses`, `doctor_fails_on_a_stale_profile_the_tick_refuses` and `tick_and_doctor_share_one_preflight` pass.
4. *Three failed ticks escalate.*
   Done when: `third_failed_tick_raises_one_escalated_question`, `failed_tick_question_is_not_raised_twice`, `a_tick_that_runs_ends_the_count` and `failed_ticks_without_a_board_show_on_screens_only` pass.
5. *The hub service.*
   Done when: `hub_unit_names_its_environment_file_and_a_start_limit`, `hub_service_install_writes_the_env_file_private`, `hub_service_install_refuses_an_unset_token_variable` and `doctor_fails_on_a_hub_crash_loop_with_the_journals_last_line` pass.

**E2. A held epic says why** (S2, S7; BUGS 4, 9; #1301, #1849; D5 to D9)

1. *One reading of a hold.*
   Done when: `epic_hold_is_the_ticks_own_reading`, `status_lists_each_held_epic_with_reason_and_way_out`, `status_says_stuck_when_nothing_can_move` and `hub_and_chair_show_held_epics` pass.
2. *A ruling clears it, whoever rules.*
   Done when: `ruling_clears_planned_nothing_with_the_bookkeeper_off` and `ruling_clears_planned_nothing_with_the_bookkeeper_on` pass.
3. *The cap.*
   Done when: `fourth_replan_without_a_task_is_held_and_escalated` and `plan_again_launches_past_the_cap` pass.
4. *`zaf plan again`.*
   Done when: `plan_again_launches_planning_once`, `plan_again_mark_read_only_from_a_trusted_login`, `plan_again_refused_to_every_instance` and `planning_brief_carries_the_plan_again_note` pass.
5. *A planning run that dies is not a plan.*
   Done when: `planning_run_that_exits_non_zero_is_not_planned_nothing` and `failed_planning_retried_then_escalated_with_its_last_line` pass.
6. *One vocabulary refusal holds the version's planners.*
   Done when: `vocabulary_refusal_holds_the_versions_other_planners`, `plan_level_refusal_holds_no_other_planner` and `vocabulary_hold_lifts_when_its_question_is_ruled` pass.

**E3. The Bookkeeper, on and loud** (S4, S7, S13; BUGS 7, 8; Q7; D10, D53)

1. *Its role has a default.*
   Done when: `bookkeeper_role_has_a_pack_default` and `bookkeeper_on_without_a_role_section_loads` pass.
2. *Status says how to switch it on.*
   Done when: `status_says_how_to_switch_the_bookkeeper_on` passes.
3. *One empty run fails it.*
   Done when: `one_empty_bookkeeper_run_escalates_its_batch`, `failed_bookkeeper_starts_no_batch_until_resumed`, `failed_bookkeeper_questions_wait_on_the_engineer` and `failed_bookkeeper_shows_in_status_and_hub` pass.
4. *A failed launch and a question left twice.*
   Done when: `bookkeeper_launch_that_fails_before_a_model_counts_as_failed` and `question_two_runs_left_is_escalated` pass.
5. *`zaf bookkeeper resume`.*
   Done when: `bookkeeper_resume_clears_the_failure` and `bookkeeper_resume_refused_to_every_instance` pass.
6. *The timer and the tick request.*
   Done when: `scheduler_host_wakes_at_the_batch_deadline`, `hub_host_wakes_at_the_batch_deadline` and `bookkeeper_end_writes_a_tick_request` pass.

**E4. A red base is the base's** (S19; BUGS 10; #1302; D12 to D14)

1. *`zaf check base`.*
   Done when: `check_base_passes_a_green_integration_head`, `check_base_fails_a_red_integration_head_with_its_last_lines` and `check_base_passes_with_no_gate` pass.
2. *Refused at the start.*
   Done when: `spawn_start_refuses_a_red_base` and `base_open_refuses_a_red_base` pass.
3. *`BaseFails`.*
   Done when: `check_pr_says_base_fails_when_the_base_check_failed_too`, `check_pr_says_base_fails_when_every_finding_is_outside_the_diff` and `review_passes_base_fails_on_as_three` pass.
4. *The lane held.*
   Done when: `base_fails_raises_the_red_base_question_once_per_epic` and `no_fix_or_merge_starts_while_the_base_is_red` pass.
5. *A fix instance asks.*
   Done when: `fix_instance_raises_a_question_through_the_mcp` passes.
6. *The run's last message.*
   Done when: `nowhere_question_carries_the_runs_last_message` and `nowhere_question_names_a_refused_ci_rerun` pass.

**E5. What an instance is given** (S5, S6, S10; BUGS 2, 3, 7, 12; #1303, #196; D15 to D22)

1. *The dry run prints the launch.*
   Done when: `dry_run_prints_the_line_the_launch_runs` passes.
2. *The root under the broker.*
   Done when: `brokered_verb_finds_the_root_from_a_workspace_with_its_own_manifest` and `bookkeeper_files_from_its_workspace` pass.
3. *`existing` paths checked early.*
   Done when: `design_sign_refuses_a_missing_existing_path` and `spawn_start_refuses_a_missing_existing_path` pass.
4. *`base-open` warns.*
   Done when: `base_open_warns_on_uncommitted_changes` and `base_open_warns_when_the_previous_branch_is_not_an_ancestor` pass.
5. *The release's papers.*
   Done when: `brief_carries_the_signed_release_design`, `brief_leaves_out_an_unsigned_design` and `keeper_cites_the_release_design` pass.
6. *Tool limits per role.*
   Done when: `every_limited_role_launch_carries_its_tool_limits` and `pack_role_limits_match_the_agent_files` pass.
7. *Deny rules.*
   Done when: `profile_writes_edit_rules_and_no_write_rules` passes.
8. *An unknown page.*
   Done when: `brief_names_an_unknown_design_page` and `board_lint_refuses_an_unknown_design_page` pass.

**E6. The board's verbs and marks** (S5, S6, S7, S8, S9, S10; BUGS 12; #1316; D23 to D33)

1. *`slice drop --version`.*
   Done when: `slice_drop_takes_a_version` passes.
2. *`board drop`.*
   Done when: `board_drop_closes_a_task_as_not_planned`, `board_drop_refused_to_every_instance` and `epic_count_leaves_out_dropped_tasks` pass.
3. *Done epics are closed.*
   Done when: `board_contract_close_epic`, `tick_closes_an_epic_whose_tasks_are_all_done`, `epic_with_no_task_is_not_closed` and `epic_with_an_open_question_is_not_closed` pass.
4. *Stops.*
   Done when: `task_stop_ends_its_launch_keys` and `build_stop_releases_a_phase_started_at_the_read` pass.
5. *Marks from trusted logins.*
   Done when: `forgejo_ruling_from_an_untrusted_login_is_not_a_ruling`, `github_ruling_from_an_untrusted_login_is_not_a_ruling`, `planning_exit_marker_read_only_from_a_trusted_login` and `report_comment_read_only_from_a_trusted_login` pass.
6. *The rulings cache.*
   Done when: `rulings_cache_read_to_is_the_newest_comment` and `rulings_cache_rebuilds_after_ten_minutes_dropping_a_deleted_ruling` pass.
7. *GitHub pages.*
   Done when: `github_rulings_read_past_a_thousand_questions` and `github_escalations_read_past_a_thousand_questions` pass.
8. *Clean JSON.*
   Done when: `json_output_escapes_c1_and_bidi_characters` and `every_json_verb_prints_through_the_one_writer` pass.
9. *A ruling on a closed ticket.*
   Done when: `ruling_on_a_closed_ticket_labels_nothing` passes.
10. *A closed epic's tickets.*
   Done when: `closed_epic_whose_provider_was_dropped_is_a_dead_dependency` passes.

**E7. The plan graph** (S6, S8, S10, S18; BUGS 11; D34 to D40)

1. *Behaviour waits.*
   Done when: `lift_keeps_a_behaviour_wait_on_its_provider`, `body_reads_needs_behaviour`, `plan_text_reads_needs_behaviour` and `challenger_brief_checks_acceptance_against_waits` pass.
2. *Implements in a re-plan.*
   Done when: `replan_may_replace_a_dropped_implementer`, `replan_refuses_a_second_implementer_while_one_is_open` and `plan_graph_reference_fixtures_all_hold` (with fixture 21) pass.
3. *Same-epic needs.*
   Done when: `needs_a_task_of_the_same_epic_by_number` passes.
4. *`plan show` and dropped tickets.*
   Done when: `plan_show_leaves_out_dropped_tickets` passes.
5. *Unsigned waits in `plan check`.*
   Done when: `plan_check_refuses_an_unsigned_cross_epic_wait` passes.
6. *`Drop:` strands nothing.*
   Done when: `turn_after_a_dropped_ticket_is_not_a_wait` passes.
7. *The quotient.*
   Done when: `quotient_is_one_when_the_lanes_stay_full`, `quotient_of_a_chain_is_one_over_the_lanes` and `plan_show_prints_the_quotient` pass.

**E8. The scheduler's turns** (S6, S8; #1302; D41 to D48)

1. *The keeper's prompt in a file.*
   Done when: `keeper_prompt_over_the_argument_limit_runs` passes.
2. *Merge order.*
   Done when: `ticket_passed_over_three_times_at_its_merge_goes_first` passes.
3. *The challenger again.*
   Done when: `challenger_run_with_no_report_is_launched_again_once` and `second_challenger_run_with_no_report_is_escalated` pass.
4. *A late ruling.*
   Done when: `fix_brief_carries_a_ruling_made_before_a_rerun_only_fix` passes.
5. *The CI log.*
   Done when: `forgejo_check_log_reads_the_job_log` and `fix_brief_carries_the_failed_checks_log` pass.
6. *The gate's wait.*
   Done when: `gate_slot_wait_extends_the_runs_time_bound` passes.
7. *Older project actions.*
   Done when: `doctor_names_a_project_action_older_than_the_packs` passes.
8. *Delivery waits.*
   Done when: `refused_delivery_waits_for_its_question` passes.

**E9. The chair** (S11, S12, S13; BUGS 6, 8; #1317; D49 to D52, D54)

1. *The registry prunes.*
   Done when: `registry_drops_a_project_whose_folder_is_gone` and `chair_draws_one_tab_per_registered_project` pass.
2. *Tests keep their own home.*
   Done when: `every_test_runs_zaf_with_its_own_home`, `verb_process_reads_its_pipes_to_the_end`, `status_through_server_matches_cli`, `other_verbs_never_move_the_manifest` and `container_probe_reads_docker_rootless_and_rootful` pass.
3. *Where a setting comes from.*
   Done when: `slots_show_where_their_value_comes_from` passes.
4. *Slots in the chair.*
   Done when: `chair_sets_slots_in_the_local_layer`, `local_layer_write_keeps_its_other_tables` and `guard_and_layers_read_one_local_file` pass.
5. *A tick that does not wait.*
   Done when: `tick_returns_while_its_planner_runs`, `planner_end_asks_for_a_tick` and `raised_slots_fill_free_slots_at_the_next_tick` pass.
6. *The Bookkeeper switch.*
   Done when: `chair_switches_the_bookkeeper_on`, `chair_resumes_a_failed_bookkeeper` and `local_layer_takes_bookkeeper_enabled` pass.
7. *Stale profiles.*
   Done when: `tick_regenerates_a_stale_profile_no_run_uses` and `tick_waits_to_regenerate_a_profile_in_use` pass.

**E10. One login for zaf** (S14; O4; D56 to D59; signed after the spike, D55)

1. *The action, the verb and the lock.*
   Done when: `pack_login_action_gets_and_saves`, `login_save_reads_the_token_from_a_terminal`, `login_save_refused_inside_claude_code`, `login_store_is_private` and `login_calls_hold_the_lock` pass.
2. *The launcher hands it on.*
   Done when: `launch_puts_the_token_and_the_scrub_in_the_runner_env_only`, `launch_drops_api_key_variables` and `keeper_launch_gets_the_token` pass.
3. *Profiles stop linking.*
   Done when: `profile_init_links_no_credentials_when_zaf_has_a_login` and `profile_init_keeps_the_link_without_a_login` pass.
4. *Instances may not read it.*
   Done when: `profiles_deny_the_login_folder` and `do_refuses_the_login_action_to_an_instance` pass.
5. *Doctor.*
   Done when: `doctor_shows_zafs_login_and_its_end`, `doctor_warns_a_month_before_the_login_ends` and `doctor_warns_with_no_login_of_zafs_own` pass.
6. *A failed login is named.*
   Done when: `run_failed_on_login_is_not_counted_as_a_run`, `login_failure_raises_one_escalated_question` and `launches_wait_until_a_newer_login_is_saved` pass.

**E11. Work, Pretty, Fast** (S15; O5; Q1 to Q3; D60 to D67)

1. *Strategies in the manifest.*
   Done when: `phases_name_a_strategy`, `phases_still_read_a_list`, `version_maps_a_type_to_another_strategy`, `manifest_refuses_an_unknown_strategy`, `manifest_refuses_pretty_after_publish` and `pack_carries_build_and_build_fast` pass.
2. *The phase list by version.*
   Done when: `task_of_a_fast_version_runs_fast` and `task_of_another_version_runs_no_fast` pass.
3. *The four actions.*
   Done when: `work_commits_and_pushes_nothing`, `publish_opens_the_pull_request` and `phase_before_publish_is_read_from_the_workspace_head` pass.
4. *Pretty's brief.*
   Done when: `pretty_brief_carries_the_diff_the_division_page_and_the_papers` passes.
5. *The review and its verb.*
   Done when: `pretty_review_refuses_a_finding_with_no_principle`, `pretty_review_reads_the_pages_principles`, `board_review_posts_with_its_mark` and `board_review_refused_to_roles_but_pretty_and_fast` pass.
6. *Pretty's questions go to you.*
   Done when: `pretty_question_is_escalated_on_sight`, `pretty_nowhere_question_is_escalated` and `bookkeeper_may_not_rule_a_pretty_question` pass.
7. *The merge waits for Pretty.*
   Done when: `task_cannot_merge_before_pretty_ends` and `ruled_pretty_question_runs_pretty_again` pass.
8. *Fast.*
   Done when: `fast_brief_asks_for_a_measure` passes.
9. *You see the phase; the roles.*
   Done when: `chair_shows_the_pretty_phase`, `status_names_the_pretty_phase` and `pretty_and_fast_roles_have_pack_defaults` pass.

**E12. Container mode runs** (S16; #1848; D68 to D75)

1. *Gates and the keeper inside.*
   Done when: `zaf_test_runs_inside_the_container`, `check_task_gate_runs_inside_the_container` and `keeper_runs_inside_the_container` pass.
2. *Profile copies.*
   Done when: `container_mounts_a_copy_of_each_profile`, `host_profile_folder_is_never_mounted` and `doctor_fails_container_mode_without_zafs_login` pass.
3. *Secrets by name.*
   Done when: `exec_passes_secrets_by_name_only` and `fake_exec_passes_secrets_by_name_only` pass.
4. *Bind sources.*
   Done when: `build_starts_with_no_local_forge_in_container_mode` and `fake_runtime_refuses_a_missing_bind_source` pass.
5. *Briefs mounted.*
   Done when: `containerised_programmer_reads_its_brief` and `runs_folder_never_mounted` pass.
6. *The socket's folder.*
   Done when: `instance_keeps_its_tools_after_a_scheduler_restart` passes.
7. *Kills reach inside.*
   Done when: `time_bound_ends_the_instance_inside_the_container` and `task_stop_ends_the_instance_inside_the_container` pass.
8. *Doctor's warning goes.*
   Done when: `doctor_drops_the_not_ready_warning` passes.

**E13. No work twice** (S17; O7; D76 to D79)

1. *The record.*
   Done when: `gate_pass_record_reads_back`, `gate_pass_record_drops_a_bad_line_whole`, `gate_pass_record_written_whole` and `instance_may_not_read_the_gate_passes` pass.
2. *The key.*
   Done when: `gate_key_changes_with_the_gate_line`, `gate_key_changes_with_the_toolchain_output`, `gate_key_changes_with_the_container_image` and `gate_key_holds_no_secret_value` pass.
3. *zaf's own gate.*
   Done when: `gate_on_a_passed_tree_answers_at_once`, `passed_tree_logs_passed_at_tree`, `failed_tree_runs_again` and `local_ci_records_a_pass_at_once_for_a_passed_tree` pass.
4. *The forge.*
   Done when: `check_pr_ci_step_takes_a_forge_pass_by_tree`, `ci_wait_does_not_wait_on_a_passed_tree`, `ci_rerun_refuses_a_passed_tree` and `local_pass_does_not_stand_for_a_forge_check` pass.
5. *`zaf check tree`.*
   Done when: `check_tree_says_passed_at_tree` passes.

**E14. The records**

1. *The docs* gain §5.1's tick record, failed ticks, holds and detached planning; the strategies and the four actions in the phases section; zaf's login; container mode as ready; the record of passed trees; the new verbs; the settings table. The interface page gains the verbs.
   Done when: `docs_list_every_manifest_setting`, `docs_name_the_strategies_and_the_pretty_phase`, `docs_describe_zafs_login` and `interface_page_lists_the_new_verbs` pass.
2. *zaf's memory* gains Strategy, Work, Pretty, Fast, publish, a gate pass and zaf's login in its Vocabulary. The scheduler note records the CI-only gate's reversal and the tick no longer waiting for planners. A decisions note records the spike's answers.
   Done when: `memory_vocabulary_names_strategy_pretty_and_gate_pass` passes.
3. *ways' manifest* builds with Pretty (D67), sets `[gate] toolchain`, and drops `[roles.bookkeeper]` if it equals the default.
   Done when: `ways_manifest_builds_tasks_with_pretty` passes.
4. *`zaf/BUGS.md`* loses every entry this release fixed.
   Done when: `bugs_file_has_no_entry_this_release_fixed` passes.

</details>

## By hand

**Before E10 is signed: the login spike (D55).** You run `claude setup-token` and `zaf`'s spike steps with Claude, by worksheet, on this machine. The answers go into the design's Facts and `zaf/memory/` (E14).

**Before the release closes: the pre-release runs (objectives Q12).** On a 0.6.3 binary:

1. **`learning`, from a fresh `feature/0.1.0`** with its papers committed and its own content fixed first (paths only in its working copy, the duplicate bibliography key). It hosts O1, O2, O4 and O5, and 0.6.2's O1 to O5 (its S16):
   - **O1:** the four breaks, each seen in `zaf status` and on the hub within one tick, and doctor failing on the first and third;
   - **O2:** a run from `spawn start` to the release pull request with no hand fix, and the Bookkeeper ruling at least one batch;
   - **O4:** three hours or more on both profiles, nothing in `runs-failed-login/`, and your session still logged in;
   - **O5:** each task through Work and Pretty, a review naming principles, and a Fast version on one epic.
2. **O6 on a scratch project with `[container]`**, to its release pull request, with each of #1848's seven seen fixed.
3. **O3 and O7 by hand on ways:** the tabs, slots from 1 to 4, the Bookkeeper switch; `passed at <tree>`; `plan show`'s quotient.
4. **The board:** no open bug issue already fixed (#144, #149, #201, #223, #229 and #167 closed), and no open epic whose tasks are all done.
5. **D21's check:** in an instance, a Write to `.git/config` is refused.

<details>
<summary><b>Risks</b></summary>

- **Large on purpose.** Fourteen epics, perhaps 90 to 110 tasks. Several epics write `app/launch.rs`, `app/spawn/tick.rs` and `app/status.rs`; the area turns order them, at a cost in time.
- **Pretty costs a model run on every task.** On ways at opus, roughly one more opus run per task. The release's own build is the first to pay it, if ways' manifest changes before the build. E14 changes it last, so 0.6.3 builds without Pretty and 0.6.4 is the first build with it.
- **The phase before `publish`** (D61) is read from the workspace's head, where today every end fact is read at the pull request's head. E11's part 3 proves it; it is the riskiest change to the phase model.
- **The scrub** (D55) is a documented setting not yet run here. If it does not strip `CLAUDE_CODE_OAUTH_TOKEN`, E10 changes before it is signed.
- **A forge that requires its own check at the head** (branch protection) still refuses a merge that D78 calls clean. ways' integration branch has no such rule, unverified; zaf then waits as today.
- **Older zaf on a newer board:** a body with `Needs behaviour:` (I8) and the new marks may read differently on 0.6.2. Mixed versions on one board are not supported.
- **Detached planning** (D52) changes when a tick ends. A planner and a model phase could then start in the same minute, still one per tick.
- **Regenerating a profile** (D54) runs `profile init`, which installs the pack; under load that slows a tick.
- **This release is built by zaf 0.6.2**, which refuses the manifest keys it does not know (`[strategies]`, `[versions]`, `[pretty]`, `[gate] toolchain`). ways' manifest change (E14.3) must not reach the root checkout the running scheduler reads until 0.6.3 is installed, as with 0.5.3's `[merge]`.
- **The existing paths** were read at 1d7bbc04. Planning checks them again.

</details>

<details>
<summary><b>Facts checked</b> (read in the code, read at a source, or run here)</summary>

**Read in the code** at `feature/0.6.3` 1d7bbc04, from an export of its tree. Seven read-only sub-agents read the areas and cited every line; Claude read the vocabulary parser, the epic filer, `Verdict`, the `review` and `implement` actions and the `solid` page itself. The file:line references in D1 to D79 are theirs, and every `existing` path in the vocabulary block exists at that commit (checked by script). No new type name in the block is already a type in `zaf/src`, except `Paper`, `Behaviour`, `RoleSection` and `Verdict`, which the block names as changed.

**Read at a source:**

- **Claude Code's docs** (read 2026-12-05 by a sub-agent):
  - code.claude.com/docs/en/authentication: `setup-token` makes "a one-year OAuth token" and "does not save the token anywhere"; the precedence list (`ANTHROPIC_API_KEY` and `apiKeyHelper` above `CLAUDE_CODE_OAUTH_TOKEN`, which is above `/login`).
  - code.claude.com/docs/en/env-vars: `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB`, "Set to `1` to strip credentials from the environments of the subprocesses Claude Code starts, such as Bash commands, hooks, and stdio MCP servers".
  - code.claude.com/docs/en/sandboxing: without it, subprocesses inherit "any secrets in its environment".
- **The installed CLI** (`claude --version`: 2.1.337): `setup-token`, "Set up a long-lived authentication token (requires Claude subscription)"; `--bare` reads only `ANTHROPIC_API_KEY` or `apiKeyHelper`, so zaf's runner must not use it.
- **The board** (Forgejo, 2026-12-05): #1848, #1849, #1301, #1302, #1303, #1312, #1316, #1317, and the list of open issues: the old bugs and about 40 open epics, some labelled `state/done`.
- **The machine registry:** `~/.zaf/projects.toml`, 1,387 entries, 1,379 under `/tmp/`.

**Not checked:**

- whether the scrub removes `CLAUDE_CODE_OAUTH_TOKEN` by name (the spike);
- whether a token-authenticated run writes a credentials file (the spike);
- podman's `--env NAME` taking the client's value (D70);
- Forgejo 15's job-log endpoint (D45);
- GitHub's paging call (D30);
- the cause of the container probe's flake (D49);
- whether ways' forge requires checks at the head (Risks).

</details>

## Signed

zaf takes the signature when the Engineer ends this session.
