---
signed: 2026-11-25T22:22:51Z
hash: af88b2e476c8e36ccbe0ce9393ecdcf1e9bd864abc54cebba962b927532130d7
---
# Release 0.6.1 objectives: zaf is configurable and can be perfectly isolated

2026-11-25 · Interview: Claude with the Engineer · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     Objectives are outcomes (what changes for someone), not features; features go under In scope, each serving an objective.
     The design document builds on this file once it's signed: its goals trace to O1…, its non-goals carry Out over,
     and its Decisions and One-way doors take up what this file parks. -->

## Summary

0.6.1 makes zaf fit a project that is not the standard setup, starting with the Engineer's workplace. In isolated mode zaf is a black box: it keeps its own state apart from the team's infrastructure, builds through a local forge, and a release's run leaves one local branch for the Engineer to push.
There are five objectives, all musts (O1 to O5): isolated mode, configuration by #575's list, every ticket of the work run resolved (#565 to #576 on GitHub), a build that can be stopped and picked up, and the cleanup phase. They are checked by one small isolated run on a pre-release binary before release.
The constraints that carry are signed ones: home projects keep working as today, and nothing about the workplace goes into ways. What bites hardest is a risk: 0.6.0 cannot merge any task (#566), so that is fixed by hand first. If something sticks, containers slip to the next release.
The rounds (the earlier 0.6.1 draft) are now 0.6.2.
Questions for the Engineer: 13 (Q1 to Q13), all answered as recommended on 2026-11-25. None open.

## Why this release

For the Engineer, using zaf at work on a project they do not own alone.

"I want zaf to be COMPLETELY configurable in every sense that matters. Not only that, but I want for it to be able to run in it's own, isolated environment (Possibly docker?) for cases like my job, where their infrastructure is different enough where maintaining a local zaf state and then replicating it by having the user do it is easier."

**The problem.** A 0.6.0 run at work showed that zaf assumes the standard setup in three ways (#575, "three real cases"):

- **The board and forge belong to a team.** zaf's tickets, ids and pull request text are noise to them.
- **The machine's tools are not standard.** This covers the test runner, the registries, a wrapped `git`, and where CI is defined.
- **Instances see the Engineer's whole setup.** They get the tokens, the credentials file and the personal instructions.

The same run filed twelve tickets on GitHub, ProgrammingCheetah/ways #565 to #576. "Every ticket / issue filed by that instance is to be resolved. That is this version."

**Why now.** "Let's make zaf configurable and able to be perfectly isolated for this release, and push the current 0.6.1 to 0.6.2." The rounds (the earlier 0.6.1 draft) are now 0.6.2.

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority |
|---|---|---|---|
| O1 | In isolated mode zaf is a black box. Objectives, design and planning go in as normal, and "the output is at most one branch to merge to main, rather than several merges to main". One branch per release: "0.6.1 would create `feature/0.6.1` ready to merge to main" | After a release's run in isolated mode, zaf's output is one local branch, the release's (`feature/<version>`), ready to merge to main (Q13: it merges into main's current head with no conflict, the project's gate passes on the result, and it holds none of zaf's files unless the configuration says so): "it should be a local branch and let the user choose to push it and open a PR themselves. That keeps it perfectly inline". Until the Engineer pushes it, the team's repository shows nothing from zaf: no branch, no ticket, no pull request. zaf's internal branches ("zaf may create several internal branches") and the rest of its state ("what zaf needs to keep it's state. For example, VCS or otherwise") stay in zaf's own place | must |
| O2 | zaf is "COMPLETELY configurable in every sense that matters" | #575 is the measure ("As for #575, yes"). By Q6: the design lists each item of #575's three "Configure:" lines with the setting, or the ticket, that serves it. For each, a test shows it took effect and zaf prints pass or fail. A setting zaf cannot honour is refused when the manifest loads. The pre-release run (Q3) sets them on a real project, with no edit to zaf and no shadowed action | must |
| O3 | "Every ticket / issue filed by that instance is to be resolved": ProgrammingCheetah/ways #565 to #576 | Each of the twelve tickets is closed with its own "Done when" lines met, as ruled (Q2): ruling 31 stands, so #568 and #570 are met with areas, never file paths in `Writes` | must |
| O4 | A running build can be stopped, and picks up later where it was: "`zaf`'s current project or build should be able to be stopped" | While a release builds, the Engineer gives one command. After it, no scheduler and no instance of that build is running, and nothing new starts. Started again, the build goes on from where it was ("a stopped build picks up where it was"), which by Q11 means: a finished phase is not run again; a phase that was running starts again in its own workspace with its work kept; nothing is filed twice; open questions stay open. It covers one release's build of the current project | must |
| O5 | A build leaves nothing behind: "the cleanup phase can go in this one" | After an epic is done, no process whose working directory is in one of its tasks' workspaces is running, and the configured workspaces folder holds no workspace of a merged or dropped task. The task's branch and its phase records stay (Q4) | must |

O4's and O5's checks are Claude's wording, accepted by the Engineer ("Yes, they are right", 2026-11-25) and sharpened by Q4 and Q11.

**How the musts are checked (Q3).** 0.6.1 is built by 0.6.0, so before 0.6.1 closes one small release runs end to end in isolated mode on a 0.6.1 pre-release binary (dapple or a scratch project). That run checks O1, O2 and O4. It is also 0.6.0's O1 run, which was never done, and it gives 0.6.0's build-times report (Q7). The run at work comes after the release.

**If something sticks (Q9).** One release, built in this order: #566 by hand, then the bugs, then stop and cleanup, then isolated mode and the settings, then containers. Containers (S3) are what slips to the next release.

O1 to O3 are musts ("yes, all are mosts", 2026-11-25), and so are O4 and O5, so there is no cut order. Isolation here is about zaf's state only: "Models are still using the network, and zaf still works outside of it. It is just state."

## In scope

| # | What | Serves |
|---|---|---|
| S1 | Isolated mode: a release's run leaves one local branch (`feature/<version>`). The Engineer chooses to push it and open the pull request; if zaf ever opens one, it is "done through an action" | O1 |
| S2 | zaf's state in its own place: the board on disk (#565), its internal branches, and a state and home root per project. "zaf's own place" in this file means these three | O1, O3 |
| S3 | Instances develop inside a container ("docker or the like"). By Q12 this is a setting of its own, apart from isolated mode: any project can turn it on, and it is off by default. Built last (Q9) | O2, O3 |
| S4 | The settings #575 lists for the board and forge, the tools, and the instances. #575 has no "Done when" of its own: it closes when O2's check passes | O2, O3 |
| S5 | Profile hardening (#576) | O2, O3 |
| S6 | Doctor names the setups that later fail (#574) | O2, O3 |
| S7 | The eight bugs from the 0.6.0 run (#566 to #573). #566 is fixed by hand on `feature/0.6.1` before the build, with its test and through CI, and zaf is installed from that branch (Q10). #569's change to `lift` lands with the reference and a fixture (Q7). Also here by Q7, from 0.6.0's known list: `zaf plan file` run by hand while the scheduler finishes the same epic can file a node twice | O3 |
| S8 | Stopping a build with one command, and starting it again from where it was. The stop also ends the build's instances, and stop and start are MCP tools too (Q11) | O4 |
| S9 | The cleanup phase: after every merged task zaf stops the processes started from its workspace; at the end of each epic a sweep takes what that missed, but only what zaf's own records name; any other workspace it finds is listed as a warning (Q4); a task that is not merged or dropped is never cleaned (a fix reuses its workspace) | O5 |

S1 to S7: "Scope accepted" (the Engineer, 2026-11-25). S8 and S9 were added with O4 and O5.

| # | What (added by the questions) | Serves |
|---|---|---|
| S10 | A local forge kind (Q1): a task's pull request is a local branch, zaf runs the gate itself as the task's CI and merges on green, and nothing is pushed. 0.6.2's rounds build on it | O1 |
| S11 | The pre-release run in isolated mode (Q3) | O1, O2, O4 |

## Out of scope

| What | Why it's out | Later (a release, or never) |
|---|---|---|
| The rounds (CI once per round, not once per task) | "push the current 0.6.1 to 0.6.2" | 0.6.2 |
| Jira as a board, and zaf writing to the work tracker | "Jira is out" | The for-work release (0.7.0) |
| Printing the tickets as a tree, so they can be carried to another tracker by hand: "zaf should be able to print \"tickets\" as a tree so they can be manually transported. A node graph is also fine" | "This can be done in a future release for 0.6" | A later 0.6 release, not named |
| Ticket ids from an outside tracker (one of #575's items) | Q6: it collides with the for-work release's ticket model. A pull request template may carry a free-text reference | The for-work release (0.7.0) |
| "CI by tree" and the optimisation quotient, both once promised to 0.6.1 | Q7 | 0.6.2's interview |
| CodeRabbit's review of 0.6.0 | Q7: dropped | Never |
| Limiting the models' network | "models still use the network, but isolation is done through Docker" | Not stated |

## Constraints

The Engineer stated none new ("I don't have any more constraints", 2026-11-25). By Q8 the signed ones carry:

- **Projects not in isolated mode keep working as today** (ways, dapple, zabo), and what zaf stored before still reads.
- **0.6.0's four:** breaking is allowed only if it is replaced in this release; abstractions first; waits stay inside the call; deterministic, never made by a model.
- **Nothing about the workplace goes into ways.** The twelve tickets' wording is fine as it is (Q8).
- **0.7.0's signed text is not changed by this release (Q5).** Isolated mode and the for-work flow are two modes; 0.7.0's O1 and O4 are re-read when its interview resumes.

## Assumptions and risks

- **#566 blocks the build.** 0.6.0's `zaf check pr` refuses every 0.6.0 task ticket, so no task merges, and 0.6.0 is what builds 0.6.1. The Engineer, 2026-11-25: "Yes, it needs to be unblocked first."
- **No instance has ever run in Docker under zaf** (Claude's, not confirmed by the Engineer). Logins, the MCP and the workspaces all have to work inside it, and none of that has been tried.
- **Docker, or the like, can be used at work without an admin** (Claude's, from QA C12; unverified).
- **The board on disk follows the board trait's change in 0.7.0** (QA C5). Passing the board contract suite keeps it substitutable.
- **The twelve tickets were written by another instance from one run** (Claude's). Several causes are marked there as "read in the source, not tested" or "Unverified".

## One-way doors seen

Flagged by Claude at the interview's close; named here, decided in the design.

- **The stored shape of the board on disk (S2, #565).** Tickets, epics, signatures and rulings kept in files: changing the format later breaks every stored board.
- **Who is trusted when there are no accounts (S2, #565).** Signatures and rulings count only from a trusted login today; a board on disk has none.
- **What an instance may see and reach (S3, S5, #576).** Tokens, the credentials file, the profile, the manifest and the git config: a security boundary. It includes zaf's MCP server, which the instance starts and which inherits the instance's environment (QA C14: `app/profile/mcp.rs`), the gate, which runs tests the instance wrote, and the container runtime's socket.
- **The settings' names (S4).** Every setting added to the manifest is a contract with each project that sets it.
- **What the sweep removes (S9, Q4).** Dropping a workspace deletes its folder, and work jj has not recorded is lost for good.
- **What the release branch carries (Q13).** zaf's files, once pushed, are on the team's repository.
- **What leaves zaf's own place (S1).** In isolated mode only the release branch may reach the team's repository, and only by the Engineer's hand.

## Questions for the design

- How instances run isolated. The Engineer, 2026-11-25: "I would like for zaf to handle development through instances that run docker or the like, because of isolation." Later the same day: "isolation is done through Docker". How Docker is used is the design's call.
- What isolates zaf's own environment. The Engineer, 2026-11-25: "Possibly docker?" Parked, not decided.

- What a container costs per run. The Engineer, 2026-11-25: "my fear is for containers to be expensive to create per run or build". A container must not cost a cold build per run.
- #565's open list: where the board on disk lives, its format, and how a pull request refers to a ticket whose number is local.
- How tokens reach zaf's own process if not through the instance's environment (#576, QA C14).
- `zaf setup` offers no board kind (#565, #574 "Also"): it sits outside every ticket's "Done when".

## Questions for the Engineer

**Q1. In isolated mode nothing is pushed, but today every task opens a pull request on the forge, waits on its CI and merges there. What replaces that? (QA C1)**

**Claude's answer (2026-11-25; the Engineer adjusts):** a local forge kind. A task's pull request is a local branch, zaf runs the gate itself as the task's CI and merges on green, and nothing is pushed. 0.6.2's rounds then build on it instead of building "zaf runs the gate" a second time. Open/closed decides it: a third adapter behind the existing forge port leaves the phases unchanged. The other ways are a forge you run yourself (what #565 wants gone) or pulling part of 0.6.2 in.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q2. #568 and #570 ask for `Writes` to hold file paths. Ruling 31 and 0.6.0's signed design say writes are areas in words, never files. Which gives? (QA C2)**

**Claude's answer (2026-11-25; the Engineer adjusts):** the ruling stands, and O3 reads "each closed with its Done when met, as ruled". #568 becomes: no owned path is read from prose, and the brief names the task's areas. #570 becomes: a file shared across areas, such as a test file, is an area of its own. Open/closed decides it: the vocabulary grows and the stored ticket shape does not change.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q3. 0.6.1 is built by 0.6.0, so its own build cannot show O1, O2 or O4. How are they checked before release? (QA C3)**

**Claude's answer (2026-11-25; the Engineer adjusts):** before 0.6.1 closes, one small release runs end to end in isolated mode on a 0.6.1 pre-release binary (dapple or a scratch project). That run checks O1, O2 and O4, and also does 0.6.0's O1 run that was never done. The run at work comes after.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q4. The cleanup sweep takes "workspaces zaf did not create". Removing one can lose work for good. Should it? (QA C4)**

**Claude's answer (2026-11-25; the Engineer adjusts):** no. The sweep removes only what zaf's own records name and lists any other workspace it finds as a warning. O5's check then also covers dropped tasks, and says the task's branch and phase records stay.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q5. The for-work release (0.7.0, signed) has zaf open a pull request per ticket and make every change itself. 0.6.1's O1 says one local branch that you push. Which stands? (QA C5)**

**Claude's answer (2026-11-25; the Engineer adjusts):** both, as two modes. Isolated mode is what you use at work until 0.7.0; 0.6.1 changes nothing in 0.7.0's signed text, and its O1 and O4 are re-read when its interview resumes.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q6. O2's check as worded means a run per setting, and #575's list is 14 items, some of which are not settings. How is O2 checked? (QA C6)**

**Claude's answer (2026-11-25; the Engineer adjusts):** the design lists each of #575's items with the setting, or the ticket, that serves it. For each, a test shows it took effect and zaf prints pass or fail. A setting zaf cannot honour is refused when the manifest loads (today `[isolation] kind = "container"` is accepted and does nothing). "Ticket ids from an outside tracker" goes out to 0.7.0; a pull request template may carry a free-text reference.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q7. Six items promised to 0.6.1 are in neither 0.6.1 nor 0.6.2. Where does each go? (QA C7)**

**Claude's answer (2026-11-25; the Engineer adjusts):** 0.6.0's O1 run and its build-times report go into Q3's run. `plan file` filing a node twice joins the bugs (S7). CodeRabbit's review of 0.6.0 is dropped. "CI by tree" and the optimisation quotient go to 0.6.2's interview. #569's change to `lift` lands here with the reference and a fixture, and 0.6.2 builds on it.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q8. "No constraints" leaves out ones you signed before. Do they carry? (QA C8)**

**Claude's answer (2026-11-25; the Engineer adjusts):** yes, three. (1) Projects not in isolated mode (ways, dapple, zabo) keep working as today, and what zaf stored before still reads. (2) 0.6.0's four: breaking only if replaced in this release, abstractions first, waits stay inside the call, deterministic. (3) Nothing about the workplace goes into ways. On (3): ways is public on GitHub and #573, #575 and #576 describe the work machine (a git wrapper, internal registries, code owners, a review bot); whether that wording is acceptable there is yours to judge.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q9. Five musts, twelve tickets and a local forge, with no cut order. One release? (QA C9)**

**Claude's answer (2026-11-25; the Engineer adjusts):** one release, built in this order: #566 by hand first (Q10), then the bugs, then stop and cleanup, then isolated mode and the settings, then containers. If something sticks, containers (S3) slip to the next release, since no check of O1 needs them. No design principle decides this; it is a risk call.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q10. How is #566 fixed, given 0.6.0 cannot merge its own fix? (QA C10)**

**Claude's answer (2026-11-25; the Engineer adjusts):** by hand on `feature/0.6.1` before the build, with #566's test and through CI, and zaf is installed from that branch. Its cause is confirmed in the code at main.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q11. What exactly does "picks up where it was" mean, and what does the stop cover? (QA C11)**

**Claude's answer (2026-11-25; the Engineer adjusts):** a finished phase is not run again; a phase that was running starts again in its own workspace with its work kept; nothing is filed twice; open questions stay open. The stop also ends the build's instances (today the chair's stop ends the scheduler only). Stop and start are MCP tools too. It covers one release's build of the current project.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q12. Are containers part of isolated mode, or a separate setting any project can use? (QA C12, and my earlier question)**

**Claude's answer (2026-11-25; the Engineer adjusts):** separate. "Isolated mode" is about zaf's state (O1); a container is how an instance is kept apart from the machine, a setting any project may turn on, off by default. So S3 serves O2 and O3, not O1, and the two get two names. Interface segregation decides it: a project can want one without the other.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

**Q13. What does "ready to merge to main" mean, and may the branch carry zaf's own files (the release papers, `.zaf.toml`)? (QA C13)**

**Claude's answer (2026-11-25; the Engineer adjusts):** the branch merges into main's current head with no conflict and the project's gate passes on the result. It holds none of zaf's files unless the configuration says so.

**Engineer:** (a), as recommended (2026-11-25, answered on the questions page).

## QA challenges

*From a fresh `teams:designer`, 2026-11-25. I made no changes. Sources: the objectives file; 0.6.0's objectives and design; 0.7.0's and 0.6.2's objectives; `docs/zaf-actions.md`, `zaf/memory/decisions/scheduler-rulings.md` and `zaf/CLAUDE.md` (there is no root CLAUDE.md); tickets #565 to #576; code at `main@origin` f96fc5da, including its commit message ("Known, for 0.6.1"). File:line references without a path point to `objectives.md` as it stood when QA read it.*

### To the Engineer

**C1. Isolated mode has no way for a task's pull request, CI and merge to happen.** *Needs the Engineer.*
- **What is wrong:** O1 says the team's repository shows nothing from zaf until the Engineer pushes. But every task phase at main writes to the forge:
  - `implement` runs `slice-pr`, which pushes and opens a pull request.
  - `ci` waits on the forge's checks.
  - The merge goes through `pr-merge`.
  - `base-open` opens the integration branch on the remote, and `papers-commit` pushes the release folder.
  - The scheduler opens the release pull request itself (`app/schedule/scheduler.rs:27-29`).
- The only forge kinds are `github` and `forgejo` (`manifest/sections.rs:162-168`). #565 adds a board only, one that sits "beside any `[forge]` kind".
- The CI-only gate (0.6.2/objectives.md:71) and rulings R28 and R29 (scheduler-rulings.md:50-51) all rest on the forge's checks. #572's Done when would raise `No check:` on every task. No In scope line says what replaces any of this.
- **Proposal:** add a scope line.
  - (a) **(Recommended)** A local forge kind. A task's pull request is a local branch, zaf runs the gate itself as its CI and merges on green, and nothing is pushed. Decide here whether 0.6.2's round gate (its S4 and S10, "zaf runs the gate itself") builds on this, so it is not built twice. Deciding principle: open/closed. A third adapter behind the existing Forge port leaves the phases unchanged.
  - (b) Isolated mode needs a forge the Engineer runs, the local Forgejo #565 describes. #565 itself calls this the burden to remove.
  - (c) Move "zaf runs the gate" from 0.6.2 into 0.6.1.

**C2. The Done when lines of #568 and #570 break a signed ruling and a signed one-way door.** *Needs the Engineer.*
- **What is wrong:**
  - #568 says "Owned paths come from a declared field of the ticket (`Writes`)".
  - #570 says the check "compares the files two tasks write (`Writes`)".
  - Ruling 31 says tickets state scope, not files (docs/zaf-actions.md:571).
  - 0.6.0's Q8 says "Writes are area names … not files; ruling 31 stands" (0.6.0/objectives.md:176-183).
  - D5 says "An area is a part of the system in words, never a file" (0.6.0/design.md:448). D5 is a decided one-way door (design.md:717).
- O3 requires every ticket closed with its own Done when met, so as written O3 would reopen that door.
- **Proposal:**
  - (a) **(Recommended)** O3 reads "each closed with its Done when met, as ruled". #568 becomes: no owned path is read from prose, and the brief names the task's areas. #570 becomes: a file shared across areas (such as a test file) is an area of its own, and settle orders the tasks that write it. Deciding principle: open/closed. The vocabulary grows and the stored ticket shape does not change.
  - (b) Amend ruling 31 and D5 so that Writes may hold paths. That reopens the door for every plan filed since 0.6.0.

**C3. The musts cannot be checked by 0.6.1's own build.** *Needs the Engineer.*
- **What is wrong:** O1 ("After a release's run in isolated mode"), O2 ("a run shows it took effect") and O4 ("While a release builds") each need a run on a 0.6.1 binary. 0.6.1 is built by 0.6.0.
- 0.6.0 fell into the same trap and shipped without its must-check: "O1's run was not done before this release" (f96fc5da, Known for 0.6.1).
- **Proposal:**
  - (a) **(Recommended)** Before 0.6.1 closes, run one small release end to end in isolated mode on a 0.6.1 pre-release binary (dapple, or a scratch project). That one run checks O1, O2 and O4. The run at work comes after the release. This follows 0.6.0's Q4 (0.6.0/objectives.md:141-148).
  - (b) Check them at work after the release.
  - Either way, 0.7.0's constraint "nothing about the workplace in ways" (0.7.0/objectives.md:71) limits what a run at work can record in ways.

**C4. The cleanup sweep can destroy work zaf did not create, and O5's check misses half of S9.** *Needs the Engineer.*
- **What is wrong:**
  - S9 sweeps "workspaces zaf did not create". `workspace-drop` forgets the workspace with `jj … --ignore-working-copy` and then runs `rm -rf`, so a change that jj has not snapshotted is lost for good. Today it refuses any folder that is not a jj workspace (`plugins/teams/actions/workspace-drop`). This is a one-way door that the file does not name.
  - O5's check tests only merged tasks. S9 also cleans dropped tasks and foreign workspaces.
  - The workspace half already holds at main: `slice-merge` ends with `board done` and then `workspace-drop`. What is actually new is stopping the processes and sweeping the leftovers.
  - `.zaf/workspaces` is only ways' `[workspaces] path` (.zaf.toml:38-39), and S2 moves zaf's state elsewhere.
  - `report --times` reads an epic's start time from the phase run folders (`app/report/times.rs`, module doc), and 0.6.0's O2 is reported on 0.6.1's epics.
- **Proposal:**
  - (a) **(Recommended)** The sweep removes only what zaf's own records name. It lists any other workspace it finds as a warning for the Engineer.
  - (b) As S9 says now.
  - O5's check would then read: "…no process whose working directory is in one of its tasks' workspaces is running; the configured workspaces folder holds no workspace of a merged or dropped task; the task's branch and its phase records stay."

**C5. O1 conflicts with 0.7.0's signed run at work.** *Needs the Engineer.*
- **What is wrong:**
  - 0.7.0's O1 and S10 have a pull request per ticket on the company's code host, which zaf opens (0.7.0/objectives.md:33, :56). 0.7.0's O4 says "Zaf is ALWAYS the thing that makes the change" (:36).
  - 0.6.1's O1 produces one local branch, and the Engineer pushes it and opens the pull request "rather than several merges to main".
  - Separately, #565 builds a third board kind on today's 25-action trait (0.7.0/objectives.md:94), which 0.7.0's S8 reshapes, alongside 0.7.0's zabo strategy. zabo is still one commit with an empty crate.
- **Proposal:**
  - (a) **(Recommended)** Treat them as two modes. Isolated mode is the one used at work until 0.7.0, and 0.7.0's O1 and O4 are re-read when its interview resumes. Add one line saying 0.6.1 changes nothing in 0.7.0's signed text. Add a risk: #565's board follows the trait change, and passing the board contract suite keeps it substitutable (Liskov).
  - (b) 0.6.1's O1 replaces 0.7.0's O1, and 0.7.0 is reopened and re-signed.
  - (c) zaf opens the release's pull request through an action, which keeps 0.7.0's O4.

**C6. O2's check cannot be run as worded.** *Needs the Engineer.*
- **What is wrong:**
  - **14 items:** #575's three "Configure:" lines hold 14 items, not three settings.
  - **Not settings:** three items are a ticket's behaviour, not a setting: a board kind (#565), a doctor check (#574), and "tokens handed to zaf's own process only" (#576).
  - **Clash with 0.7.0:** "ticket ids from an outside tracker" collides with Out of scope and with 0.7.0's S7 and its ticket-id door (0.7.0/objectives.md:53, :82).
  - **Exist already:** several items are settings at main today: `[branches]`, `[forbidden]` (each command becomes a deny), `[env]` and `[isolation]` (`manifest/document.rs:20-70`).
  - **Silent setting:** `[isolation] kind = "container"` is accepted and does nothing (`document.rs:202-212` only requires `image`; `manifest/NODE.inf.json:67`).
  - **Too many runs:** "a run shows it took effect" for 14 items means 14 runs. Against that, 0.6.0's Q11 rule is that zaf prints pass or fail (0.6.0/objectives.md:200-204).
- **Proposal:** O2's check becomes:
  - The design lists each Configure item with the setting that serves it, or the ticket that serves it for the three that are not settings.
  - For each, zaf prints pass or fail, and a test in the suite shows the setting took effect.
  - A setting zaf cannot honour is refused when the manifest loads, never accepted silently.
- For outside-tracker ids:
  - (a) **(Recommended)** Out, to 0.7.0. A pull request template may carry a free-text reference.
  - (b) In, written in branch names and pull request text only.

**C7. Six items fall between releases.** *Needs the Engineer.*
- **What is wrong:** none of these is carried by 0.6.1, and 0.6.2's S13 does not carry them either (0.6.2/objectives.md:58):
  1. 0.6.0's O1 run, a signed must, never done (0.6.0/objectives.md:35).
  2. CodeRabbit never reviewed 0.6.0: its CLI refused 307 files.
  3. Running `plan file` by hand while the scheduler finishes the same epic can file a node twice.

  Items 1 to 3 are all in f96fc5da's "Known, for 0.6.1".
  4. 0.6.0's O2 is to be reported on 0.6.1's epics (0.6.0/objectives.md:36; design.md:606).
  5. "CI by tree" was ruled into 0.6.1 (0.6.0/design.md:353-360, Q24). 0.6.2's draft drops it (:66), and this file says nothing.
  6. The optimisation quotient was signed for 0.6.1 (0.6.0/objectives.md:69). 0.6.2's draft sends it to "0.6.2" (:64), which is now itself.
- Also, #569 changes `lift` and 0.6.2's S13 changes `lift()`, the reference and the fixtures. Two releases would edit one pass.
- **Proposal:** give each one a row: in scope, Out with a release named, or dropped. Pre-filled:
  - 1 and 4 go into C3's run.
  - 3 joins S7.
  - 2 is owed now or dropped by the Engineer.
  - 5 and 6 go to 0.6.2's interview.
  - #569's change to `lift` lands with the reference and a fixture, and 0.6.2 builds on it.

**C8. "No constraint" leaves standing signed constraints behind.** *Needs the Engineer.*
- **What is wrong:**
  - Signed constraints already apply: 0.6.0's "Breaking is allowed if it's replaced in this release", "Abstractions first", "Waits stay inside the call" and "Deterministic" (0.6.0/objectives.md:77-82). Also 0.7.0's "What must not break … what zaf stored before still reads" and "Nothing about the workplace in ways" (0.7.0/objectives.md:70-71).
  - 0.6.1 changes every profile (#576).
  - It moves zaf's state (S2). Today the one hub lists projects from the zaf home's `projects.toml` (`app/projects.rs:1-8`).
  - It changes owned paths for tickets that have no Writes line (#568).
  - ways is PUBLIC on GitHub (`gh repo view`). #573, #575 and #576 describe the workplace's machine there: a git wrapper that limits `ls-remote`, internal registries, code owners and a review bot.
- **Proposal:** carry (a) non-isolated projects (ways, dapple, zabo) keep working as today, and state that S2 moves still reads; (b) 0.7.0's workplace rule, with the twelve tickets checked against it; (c) 0.6.0's four constraints.

**C9. Five musts and no cut order may be too much for one release.** *Needs the Engineer.*
- **What is wrong:** there is no cut order. #575 alone is 14 items. S3 has never been tried. C1 adds a forge path.
- 0.6.1 builds the way 0.6.0 did (8 epics, 96 tasks, 17 h), with CI per task, which "is starting to become very problematic" (0.6.2/objectives.md:22).
- One stuck must, such as a login inside a container, would hold S7's bug fixes that the workplace needs.
- **Proposal:**
  - (a) **(Recommended)** One release with a cut order: S3 goes first, since no check needs it (C12), then O4. #566 is fixed first, as a hotfix (C10).
  - (b) Split: #566 to #574, O4 and O5 in one release; O1, O2, #565, #575 and #576 in the next.
  - (c) As is.
- No design principle decides this; it is a risk call.

**C10. How #566 is unblocked is not stated.** *Needs the Engineer.*
- **What is wrong:** the cause is confirmed. `check_pr_target` calls `task_template`, which parses only `TaskTemplate` (`cli/check.rs:206-210`, `:245-262`). The task check uses `task_body()` (`:156`), and `TaskBody::parse` reads both shapes (`domain/task.rs:650-653`).
- 0.6.0 refuses every task at review, so the fix cannot merge through 0.6.0's own phases.
- **Proposal:**
  - (a) **(Recommended)** Fix it by hand on `feature/0.6.1` before the build, with #566's test and through CI, and install zaf from that branch. This follows 0.6.2's Q7 (0.6.2/objectives.md:153-160).
  - (b) Release it alone first and renumber this release.

**C11. O4's check is not a step, and "build" already means something else.** *Needs the Engineer.*
- **What exists at main:**
  - The chair's `B` "Stop the build" sends SIGTERM to the scheduler only, and the scheduler "never ends a phase" (`cli/chair/build.rs:8-11`; `app/schedule/scheduler.rs:7-8`).
  - `zaf spawn stop <task>` ends one task's process group and releases its claim (`app/spawn/stop.rs:1-15`).
  - `spawn start` starts the scheduler (`cli.rs:447-452`).
  - A resumed phase gets its pull request's diff (`app/brief/phase.rs:1`).
- **Proposal:** "picks up where it was" means:
  - every phase that finished is not run again;
  - each phase that was running starts again in its own workspace with its work kept;
  - nothing is filed twice;
  - open questions stay open.

  Also add "no process started from its tasks' workspaces" to O4, or say that part is O5's. Name the stop and start verbs as MCP tools (0.5.5's O1; 0.6.0/design.md:727). Say whether "current project" (the Engineer's word) is covered.

**C12. S3 traces to an objective that never checks it.** *Needs the Engineer.*
- **What is wrong:**
  - O1's check never uses containers.
  - The file says "Isolation here is about zaf's state only".
  - "Container isolation" is a #575 Configure item (so O2) and a #576 gap (so O3).
  - "Isolated mode" (O1) and `[isolation]` (how instances are kept apart from the host, `manifest/sections.rs:719-737`) are one word for two things (R1, scheduler-rulings.md:16).
  - Missing assumption: Docker, or the like, can be used at work without an admin. Docker's docs say the daemon "requires `root` privileges unless you opt-in to" rootless mode, and "only trusted users should be allowed to control your Docker daemon" (docs.docker.com/engine/security, read 2026-11-25).
- **Proposal:** S3 serves O2 and O3, give the two meanings two names, and add the Docker assumption (unverified).

**C13. O1's "ready to merge to main" is undefined, and so is what the branch carries.** *Needs the Engineer.*
- **What is wrong:** `papers-commit` commits the release folder onto the integration branch, and `.zaf.toml` and `.zaf/` live in the repository. Once the Engineer pushes, they are on the team's repository: 0.7.0's door "zaf's files, once pushed" (0.7.0/objectives.md:87) and #575's "whether the release papers … are pushed at all".
- **Proposal:** add to O1's check: "the branch merges into main's current head with no conflict, and the project's gate passes on the result; it holds none of zaf's files unless the configuration says so". Add that content as a door.

### Wording and traceability

**C14. The door "What an instance may see and reach" is too narrow.** *Wording/traceability.*
- zaf's MCP server is `zaf mcp`, started by the instance over stdio with no environment of its own (`app/profile/mcp.rs:17`, `:35-37`). So it inherits the instance's environment, including its tokens.
- The gate that #576 wants run "through a zaf verb" runs tests the instance wrote, inside that same process tree.
- Docker warns that API access from containers "can easily result in the privilege escalation" (docs.docker.com/engine/security).
- **Proposal:** name the MCP server, the gate and the container runtime's socket in this door. Add a risk: #576's line on tokens may need tokens to reach zaf some way other than the environment.

**C15. Traceability gaps.** *Wording/traceability.*
- S2 also serves O3 (#565). S4 also serves O3 (#575). S5 and S6 also serve O2.
- #575 has no Done when, so say it closes when O2's check passes.
- #565's "Open" list (where the board lives, its format, how a pull request refers to a local ticket) belongs under Questions for the design.
- The setup gaps in #565 and #574 (setup offers no board kind) sit outside every Done when.

**C16. One word per thing.** *Wording/traceability.*
- "Build", "a release's run", "a release builds" and "the work run" are used for one thing.
- "zaf's own place" (O1, S2) is undefined: say it is what S2 lists.

**C17. The Summary and two placeholders.** *Wording/traceability.*
- The Questions for the design section still holds the template's placeholder.
- `## Signed` points at `signoff.md`. zaf leaves alone a release folder that holds one (0.7.0/objectives.md:354), so sign with zaf's block.
- The Summary's "none yet" changes once these challenges are routed.

### Assumptions checked

| Assumption | Result |
|---|---|
| #566's cause in `cli/check.rs` | Holds (C10); the error text matches `domain/task.rs:402` |
| `[isolation] kind = "container"` exists, as #576 says | It exists with `image` required, and nothing acts on it |
| "No instance has ever run in Docker under zaf" | Holds in the code; whether any was run by hand is unverified |
| A whole-build stop or resume exists | Partly (C11) |
| What the cleanup already does | Drops the workspace after a merge; stops a task's own process group (C4) |
| #574.1: the scheduler drops `ZAF_` variables | Holds: `app/spawn/scheduler.rs:90-100`; ways uses `FORGEJO_TOKEN`, so its own build is not hit |
| #576: `printenv` allowed, credentials linked | Holds: `profile/mod.rs:787` and `:37`, `:366-371` |
| #568: owned paths are any token with a slash | Holds: `app/brief/mod.rs:278-292` |
| #571 hits ways' own build | No: ways runs `slots = 4` |
| #572: Forgejo reads `.github/workflows` | Unverified; Forgejo's Actions reference does not say |
| #567, #569, #570, #573, #574.3 | Not checked (unverified) |

## QA resolutions

- C1 to C13: **routed to the Engineer** as Q1 to Q13, in order. All answered (a) on 2026-11-25 and applied above.
- C14: **resolved.** The door now names zaf's MCP server, the gate and the container runtime's socket; how tokens reach zaf is a question for the design.
- C15: **resolved.** S2 and S4 also serve O3, S5 and S6 also serve O2; #575 closes when O2's check passes; #565's open list and the setup gap are questions for the design.
- C16: **resolved in part.** "zaf's own place" is defined in S2. The words for a build are left as the Engineer said them.
- C17: **resolved.** The placeholders are gone, the Summary counts the questions, and `## Signed` no longer points at `signoff.md`.
- From C12, the Docker-at-work assumption is added under risks, marked unverified.

## Signed

2026-11-25 · The Engineer, asked "Is it signed?": "Yes".
