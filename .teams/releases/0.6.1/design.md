---
signed: 2026-11-25T23:13:13Z
hash: 3353a84fc2d31a4a5413d6ac1d0300ca449b62daa8d3cc1f93d3b2985d61ddc3
---
# Release 0.6.1 design: zaf is configurable and can be perfectly isolated

2026-11-25 · Written by Claude (the Designer) from the signed `objectives.md` and zaf's code at `main` f96fc5da (zaf 0.6.0) · **Draft until the Engineer signs it.**

## Summary

**Isolated mode (O1).** zaf works in a clone of the project that it keeps in its own folder. The clone's only remote is a bare copy beside it, so every push zaf makes lands there and nothing can reach the team. The bare copy reads the base branch from the Engineer's checkout and gives back one thing: the local branch `feature/<version>`. zaf hands it over only after three checks. It merges into the checkout's `main` with no conflict. The gate passes on the merged result. It holds none of zaf's files.

**The local board and the local forge (S2, S10).** The board is a folder of plain-text files, one folder per ticket. zaf only ever adds files there, never rewrites one, so two writers cannot lose anything. A task's pull request is a branch in the bare copy. zaf's tick runs the project's gate on it as its CI, in a checkout zaf keeps clean. On green zaf squash-merges it locally. No token, no server, no network.

**What an instance sees (#575, #576).** Every model instance starts through one zaf verb, which removes every token from the environment it gets. The instance's zaf tools are served by the scheduler over a local socket, with a key that names the instance's role. The tokens stay in the scheduler, and no gate run gets them either. The profiles derive no "`<word> *`" rule any more: an instance runs the exact gate lines, `zaf test` and `zaf check`. They also deny `printenv`, `gh` and the credentials file. Containers are a setting of their own (`[container]`), off by default and built last. Each build has one long-lived container, so a run never pays for a cold build.

**Stop and cleanup (O4, O5).** `zaf spawn stop`, with no task named, stops the whole build: the scheduler, every phase and every instance. A mark then keeps anything new from starting. `zaf spawn start` resumes from where the build was. After each merge, zaf ends the processes zaf's runs left in the task's workspace (those with no terminal) before it drops the workspace. When an epic ends, a sweep takes only the workspaces zaf's own records name.

**The twelve tickets (O3).** #566 is fixed by hand before the build. The other eleven are split across the epics below, each "Done when" met as the objectives rule it.

**Epics.** Nine, filed unsigned on 2026-11-25 as #1409 to #1417:

1. The planning bugs.
2. The scheduler, CI, push and doctor bugs.
3. Stop and start.
4. Cleanup.
5. zaf's own place and the board on disk.
6. The local forge and isolated mode.
7. What instances see.
8. Containers.
9. The records.

The build order is the one Q9 signed. If something sticks, containers slip.

**Questions for the Engineer: 6** (Q1 to Q6), all answered as recommended on 2026-11-25. They cover: where isolated mode works, the stored shape of the board on disk, who is trusted without accounts, where the local CI runs, how tokens reach zaf but not an instance, and how many containers there are. A fresh QA then raised 20 challenges. The Engineer ruled the six that needed a call (C1, C5, C9, C11, C14, C15), all as recommended, and the other fourteen are applied (see "QA resolutions"). None is open.

<details>
<summary><b>Picture: isolated mode</b></summary>

```
 team remote ✗ (no remote of zaf's points at it)
     ▲ the Engineer pushes, by hand
 the Engineer's checkout
     │ base (read)            ▲ feature/<v> (delivered)
     ▼                        │
 bare store ──────────────────┘
     ▲ push / fetch
 zaf's clone ── workspaces ── instances
     ├─ local board
     └─ local forge, local CI (over the store)
```

Everything below the checkout sits in zaf's own folder.

</details>

## Before the build: #566 by hand (Q10)

0.6.0's `zaf check pr` parses a ticket as the old template only (`cli/check.rs:206-210`, `:245-262`). So every 0.6.0 task fails review, and 0.6.0 cannot merge its own fix. The fix is made by hand on `feature/0.6.1`, cut from `main`, through CI, and zaf is installed from that branch before the build starts:

- `check_pr_target` reads the ticket through `TaskBody::parse` (`domain/task.rs:650-653`), and `flagged` comes from any section's security trigger;
- the test `check_pr_reads_a_planned_ticket` runs `check pr` on a ticket with `Node` and `Writes`.

This is not an epic. The design's `existing` paths are checked against `feature/0.6.1`'s head, which is `main` plus this fix.

## Questions for the Engineer

Each has its options, Claude's pick first, then Claude's answer. The Engineer answers on the **Engineer:** line.

**Q1. Where does isolated mode do its work?** O1 wants zaf's internal branches and state kept in zaf's own place. Today every action pushes to and fetches from `origin` (`push` :88, `base-open` :94, `papers-commit` :143, `workspace-open` :95), and workspaces are made from the project's own repository.

- (a) **(Recommended)** zaf's own clone. `zaf setup --isolated <checkout>` makes a folder holding a bare **store** and zaf's **clone** of the checkout. The clone's only remote, `origin`, is the store. The store reads the base branch from the checkout and is the one place the release branch is delivered from. The clone holds the manifest, `.zaf/` and the workspaces, and the Engineer runs zaf from there. Nothing in zaf's folder knows the team's address.
- (b) zaf works in the Engineer's checkout, with a second remote pointing at a store. Internal branches show in the Engineer's repository, and a `git push --all` would send them to the team.
- (c) Two roots: the manifest stays in the checkout and zaf works in a clone. Every verb and action then learns a second path.

**Claude's answer (2026-11-25; the Engineer adjusts):** (a). No SOLID principle decides it. The deciding argument is least privilege by construction: the clone has no remote that reaches the team, so neither a wrong action nor a model can push there. Every action keeps working unchanged, because `origin` is simply the store. (b) relies on nobody slipping. (c) costs a second root in every verb.

**Engineer:** (a), as recommended (2026-11-25, answered in the design session).

**Q2. The stored shape of the board on disk (a one-way door; #565).**

- (a) **(Recommended)** Only ever added to. The board is a folder with one folder per ticket (`tickets/<n>/`). Each change is a new numbered file: the ticket opens with `0001-open.md`, a TOML header and then the body, and every later label, comment, edit, claim or close is the next number. A file is written by exclusive create, so of two writers one gets the number and the other takes the next. Nothing is ever rewritten, and the ticket's state is read by replaying its files. `cat tickets/12/*` reads a ticket without zaf.
- (b) One file per ticket, rewritten under a lock.
- (c) One SQLite database.

**Claude's answer (2026-11-25; the Engineer adjusts):** (a). The Engineer's rule "derive state on read" (2026-11-09) decides it: a ticket's state is worked out from facts that never change. "Two zaf processes writing at once lose nothing" then holds by construction, with no lock. The history stays, as it does on a forge. (b) loses a write when a lock is broken. (c) cannot be read without a tool.

**Engineer:** (a), as recommended (2026-11-25, answered in the design session).

**Q3. Who is trusted when there are no accounts? (a one-way door; #565)** Signatures, challenger reports, plan records and filing marks count only from a trusted login (`ports/board.rs`, `trusted_logins`).

- (a) **(Recommended)** Every file records its author. A write made through an instance carries the instance's name, given by the key the broker holds (Q5). A write made by the Engineer in their own terminal carries `[board] login`, by default the name of the operating system's user. Only that login and `trusted_logins` are trusted, as on the other boards.
- (b) Signatures and rulings are signed with a key that only zaf can read.
- (c) A local board trusts every comment.

**Claude's answer (2026-11-25; the Engineer adjusts):** (a). Liskov decides it: the local board answers `trusted_logins` as the forge boards do, so no caller's trust rule changes. (b) adds key handling for the same guard.

**Engineer:** (a), as recommended (2026-11-25, answered in the design session).

**Amended by QA C1 (the Engineer, 2026-11-25, as recommended).** As first written, an instance's challenger report, plan record and filing mark would never count, since only trusted logins count (`adapters/notes.rs:274-280`). On the forge boards instances post with the Engineer's token. So the local board does the same:

- every file's `author` is the login zaf writes with, `[board] login`;
- an `instance` field names the instance when the write came through the broker;
- signing and rulings are refused through the broker;
- without `[container]` an instance's tests run as the Engineer's user and could write the files directly, so the trust is advisory, and doctor says so.

**Q4. Where does the local forge run a task's CI? (S10, Q1 of the objectives)**

- (a) **(Recommended)** In a CI checkout zaf keeps, one per `[forge] ci_slots` (default 1) and reused across tasks. Before each run zaf resets it to the pull request's head and removes every untracked file except the folders `[forge] keep` names (build caches such as `target`). It then runs `[gate] full` there and records pass or fail, with the output, against the head commit.
- (b) In the task's own workspace, once zaf checks that it holds the head.
- (c) A fresh checkout for every run.

**Claude's answer (2026-11-25; the Engineer adjusts):** (a). The CI-only gate rule (2026-11-05) decides it: a merge rests on a run that no model's leftovers can touch. (b) lets ignored files a model left behind change a test's result. (c) is a cold build every time, which is the cost the Engineer fears. Reusing the checkout keeps the build warm.

**Engineer:** (a), as recommended (2026-11-25, answered in the design session).

**Q5. How do tokens reach zaf's own process and not the instance? (#576; parked in the objectives, QA C14)** Today an instance inherits zaf's whole environment, tokens included. The runner and the `implement` and `fix` actions start `claude` without clearing it (`adapters/runner.rs:153-161`; `implement`:64; `fix`:52). Its `zaf mcp` inherits it too (`app/profile/mcp.rs:18`).

- (a) **(Recommended)** A broker. While a build runs, the scheduler serves zaf's tools on a socket in zaf's state folder. Each launch gets a random key that names its instance, role and task, and the broker applies the policy table to the role the key names, never to the instance's environment. The instance's `zaf mcp` sends each call over the socket with its key, so its environment holds no token. A container later gets the socket and nothing else.
- (b) A token file that only zaf reads, plus an allow list for the instance's environment. `zaf mcp` reads the file, and the profile denies the instance any read of it. A container would need the file mounted.
- (c) Leave tokens in the environment and deny `printenv`, `echo` and `cat`.

**Claude's answer (2026-11-25; the Engineer adjusts):** (a). Dependency inversion decides it: an instance depends on the tools, never on the credentials behind them. It is also the one way that serves both the containers (S3) and the board on disk: a container must not hold tokens or the board's files. (b) protects nothing in a container. (c) fails #576's "an instance's environment holds none". Cost: a new part of the scheduler, and an instance's zaf tools work only while the scheduler runs. Today a phase can also be launched with no scheduler, by a phase's own end or by the hub's tick (`cli/spawn_phase.rs:244-277`, `cli/hub/tick.rs:65-71`). So the launch fails closed when no broker answers (QA C4, D10).

**Engineer:** (a), as recommended (2026-11-25, answered in the design session).

**Q6. How many containers? (S3; the Engineer: "my fear is for containers to be expensive to create per run or build")**

- (a) **(Recommended)** One per build. It starts from `[container] image` when the build starts and ends when the build stops or finishes. Every instance and every local CI run of that build runs inside it (`exec`). The workspaces are mounted from the host, so builds stay warm across runs.
- (b) One per task, kept until the task merges.
- (c) One per run.

**Claude's answer (2026-11-25; the Engineer adjusts):** (a). No SOLID principle decides it; cost does. A build creates one container, and no run pays for a cold start. The price is that two instances of one build share a container, which is how they share the machine today. Separating the instances from the machine is S3's job; separating them from each other is not.

**Engineer:** (a), as recommended (2026-11-25, answered in the design session).

## Calls Claude made that the Engineer did not speak to

Each is a decision below, open to the Engineer's change before signing.

1. `[isolation] kind = "container"` is refused at load, naming `[container]`. `kind = "process"`, which ways sets, still loads with a doctor warning to remove it (D1, QA C2).
2. Release papers in isolated mode live in `.zaf/releases/{version}` in zaf's clone and are never committed (D3).
3. "zaf's files" that a delivered branch may not hold are the manifest files, `.zaf/`, and the release folder's root. `[isolated] carry` lets named ones through (D7).
4. The local forge squash-merges, so the release branch has one commit per task. Each commit's message is the pull request's title and body as the templates render them, which in isolated mode name no ticket (D5, D17).
5. A lifted interface keeps every need of the behaviour it was lifted from, as #569 asks. The reference measures what that costs (D18).
6. A ready implement phase that is passed over three ticks in a row goes first. That is a fixed rule, not a setting (D21).
7. A `token_env` the scheduler would drop is refused when the manifest loads, and doctor fails it (D24).
8. The instance's HOME stays the user's by default. `[profiles] home = "own"` gives each profile its own folder, which hides the user's `~/.claude/CLAUDE.md` and git credential helper (D12).
9. The stop sends TERM, waits 5 s, then sends KILL, as `spawn stop <task>` does today (D14).
10. Every `token_env` name is always removed from the gate's environment, the local CI's and every model launch's. That is fixed, not a setting (D12, QA C3).
11. `[isolated] base` defaults to the checkout's `origin/main` when it has one, else `main`. zaf never fetches from the team, so "main's current head" is main as of the Engineer's last fetch (D7, QA C10).
12. On the Engineer's word ("We may clone the CLAUDE.md into it as well, just in case", 2026-11-25), the checkout's root `CLAUDE.md` and `CLAUDE.local.md` are copied into zaf's clone when the team does not track them, again at each build start, and never committed. Claude read "it" as zaf's clone (D2).

## Goals and non-goals

| Objective | Met by | Epic |
|---|---|---|
| O1 isolated mode is a black box | D2 to D7, D17 | 5, 6 |
| O2 configurable "in every sense that matters" | the settings table, D1, D8, D10 to D13, D24 | 2, 5, 6, 7, 8 |
| O3 the twelve tickets resolved | #566 by hand; D4, D10 to D12, D18 to D25 | 1, 2, 5, 7 |
| O4 a build stops and picks up | D14 | 3 |
| O5 a build leaves nothing behind | D15 | 4 |

Carried as Out: the rounds (0.6.2); Jira and writing to the work tracker; printing tickets as a tree; outside-tracker ids; CI by tree and the optimisation quotient (0.6.2's interview); limiting the models' network.

The must checks are one run by hand at the close (S11, "The pre-release run" below), as Q3 signed.

If the containers epic slips (Q9), #575 closes by the Engineer's ruling, and its container row is carried to a new ticket for the next release (QA C9, ruled 2026-11-25). O3 then still holds.

<details>
<summary><b>The questions for the design, answered</b></summary>

| Parked in the objectives | Answered by |
|---|---|
| How instances run isolated; how Docker is used | D13 (Q6) |
| What isolates zaf's own environment | D2, D8 (Q1): its own folder and clone; the container is for instances |
| What a container costs per run | D13 (Q6): one per build, workspaces mounted |
| #565's list: where the board lives, its format, a pull request's ticket reference | D4 (Q2, Q3); D17 |
| How tokens reach zaf's own process | D10 (Q5) |
| `zaf setup` offers no board kind | D4, last line |

</details>

<details>
<summary><b>Decisions D1 to D25</b> (the design itself)</summary>

### Two modes, two names

**D1. `[isolated]` and `[container]` (Q12 of the objectives).** Isolated mode is the `[isolated]` section, and containers are the `[container]` section. Either can be set without the other.

- The old `[isolation]` section was accepted and nothing acted on it (`manifest/sections.rs:719-738`; `document.rs:202-212` only requires `image`; nothing outside `manifest/` reads it). ways sets `[isolation] kind = "process"` (`.zaf.toml:132-133`).
- `kind = "process"` still loads, and doctor warns that the section does nothing and can go. `kind = "container"` refuses the manifest, naming `[container]`. So ways keeps loading, and nothing is accepted that zaf cannot honour.

O2's rule applies to every setting of this release: a setting zaf cannot honour is refused when the manifest loads, never accepted in silence.

### Isolated mode (O1, S1, S2, S10)

**D2. zaf's own place (Q1).** `zaf setup --isolated <checkout> [--root <dir>]` makes the folder. The root defaults to `<zaf home>/isolated/<project>`. In it:

- `store.git`: a bare clone of the checkout, made with `--local`, so its objects are hard links. It plays the forge's repository. Its one remote, `source`, is the checkout: the store fetches the base from it and delivers into it.
- `repo/`: zaf's clone of the store, with the project's VCS (`git clone` or `jj git clone --colocate`):
  - its only remote, `origin`, is `store.git`;
  - its `user.name` and `user.email` are the ones git resolves in the checkout, since a clone does not copy them;
  - the checkout's `CLAUDE.md` and `CLAUDE.local.md` at its root, when the team's repository does not track them, are copied in. A clone takes only tracked files, so without the copy the instances and design sessions would lose the project's instructions. A tracked one already comes with the clone. Every isolated build's start copies them again, so an edit in the checkout reaches the next build. Instances in workspaces read the copy, since Claude reads CLAUDE.md files from the folders above where it runs;
  - `.git/info/exclude` lists `.zaf.toml`, `.zaf/` and the copied files, so they are never committed;
  - `.zaf.toml` holds `[isolated]`, `[board] kind = "local"`, `[forge] kind = "local"` and `[environment.instances] clean = true`.
- The project is registered in the machine's `projects.toml`, so the one hub lists it.

The Engineer runs zaf from `repo/`. Every verb, phase and design session runs there. The checkout's own remotes are never copied, so nothing in zaf's place holds the team's address.

**D3. A build's start in isolated mode.** `build::start` (`app/build.rs:109-154`) refuses a project with no remote, then runs `base-open` and `papers-commit`. In isolated mode it:

1. runs the new pack action `store-sync`, in which the store fetches `[isolated] base` from `source`. The base is a ref of the checkout: its `origin/main` when it has one, else `main`. zaf never fetches from the team, so this is main as of the Engineer's last fetch;
2. runs `base-open` unchanged: it fetches `origin`, asks `zaf forge default-branch` (the local forge answers the base) and pushes the integration branch to the store;
3. runs no `papers-commit`. The release folder defaults to `.zaf/releases/{version}`, inside the excluded `.zaf/`, so the papers stay in zaf's place.

**D4. The board on disk (Q2, Q3; #565).** `[board] kind = "local"`, behind the same Board port. It lives at `<state>/board/`:

- `tickets/<n>/` for each ticket. `<n>` is taken by `mkdir`, which fails when the number is taken, so the writer then tries the next.
- In it, `NNNN-<kind>.md` files, each made with exclusive create. Each has a TOML header (`author`, `at`, and the fields of its kind) and a body. The kinds are `open` (type, title, parent epic, labels, body), `label`, `edit`, `comment`, `report`, `claim`, `heartbeat`, `release`, `close` (done or not planned), `ruling` and `sign`.
- A ticket's state is its files replayed in number order. Nothing is stored that can be worked out.
- `author` is the login zaf writes with, `[board] login`, by default the operating system's user. A write that came through the broker (D10) also carries `instance`, the instance's name. `sign` and `ruling` are refused through the broker (QA C1).
- `trusted_logins()` follows the port (`ports/board.rs:366-376`): the listed `[board] trusted_logins` when there are any, else `[board] login`.
- The folder is outside every workspace, and the profiles deny the instances its paths (D11). Without `[container]` an instance's tests run as the Engineer's user and could still write there, so the trust is advisory, and doctor says so.
- It passes `tests/board_contract.rs` like the other kinds, and a tick places, labels and asks on it as on the others. `zaf doctor` passes it with no token and no network. The hub shows it, since the hub reads boards through the port.
- `zaf setup` asks for the board kind and offers all four. Today it offers none on a GitHub origin (#565, #574 "Also").

**D5. The local forge (Q4; S10).** `[forge] kind = "local"`, behind the same Forge port (`ports/forge.rs:330-416`), over `store.git` and records at `<state>/forge/`:

- `open_pull_request` writes `prs/<n>.toml` (head branch, base, title, body, opened) and answers `AlreadyOpen` for a head that already has one. Numbers are local and start at 1.
- `head` and `changed_files` read the store (`git rev-parse`, `git diff --name-status <base>...<head>`). `merged` reads the record's `merged` field, which the merge sets: a squash commit's only parent is the base, so ancestry cannot tell (QA C6).
- `checks`, `checks_at`, `check_runs` and `check_log` read the CI records (D6). `check_log` gives the gate's failing lines. `branch_checks` reads the record of the integration branch's head, which the gather reads every tick for R29 (`app/schedule/gather.rs:447`).
- `review_comments` and `scanning_alerts` are empty. `handoff` and `set_handoff` are a field of the record.
- `merge_pull_request` squash-merges in the store, with no worktree. `git merge-tree --write-tree` makes the tree, `git commit-tree` makes the commit, with the pull request's rendered title and body as its message, and `git update-ref <base> <new> <old>` moves the base only if nobody moved it first. A conflict is the port's `Conflict`, as on the forges. It needs git 2.38 or later, which doctor checks.
- It passes the forge contract. Today `tests/forge_contract.rs` tests Forgejo against a real instance only, so it is first made a suite shared by every forge, as `board_contract.rs` is, run on the fake forge every time and on Forgejo when its variables are set.

**D6. The local CI.** A pull request on the local forge has no outside CI, so zaf's tick drives one, with no model:

- For each open local pull request whose head has no record and no running run, the tick starts the gate if a CI checkout is free. A checkout is a worktree of the store at `<state>/ci/<slot>`, reset as Q4 says.
- After each merge, the tick also runs the gate on the integration branch's new head, which `branch_checks` then reads. Two green tasks that break together are found at once, not at delivery.
- A run is a detached process with its own run folder. It records its process groups (D14) and writes `checks/<commit>.toml`: pending, pass or fail, the output path and the time. A run never starts twice for one head. A pending record whose run is no longer alive reads as no record, so a stopped or crashed run starts again (QA C12).
- The gate runs with every `token_env` name removed (D12).
- The `ci` phase is unchanged: `ci-wait` polls `zaf forge checks` and sees pending, then pass or fail. A red run starts `fix` as today, and `check_log` hands the fixer the failing lines.
- 0.6.2's rounds build on this runner (objectives Q1), not on a second one.

**D7. Delivery (O1, Q13).** `release-open` is run from three places: the scheduler's release step (`app/schedule/scheduler.rs:26-31`), the hub's watch (`app/spawn/built.rs:39`) and `zaf begin` at the built stage (`cli/begin.rs:340`). All three go through the one `open_release`, which in isolated mode runs the delivery in place of `release-open`. zaf checks, in order:

1. `store-sync` fetches the checkout's base again;
2. `git merge-tree --write-tree <base> <integration>` merges with no conflict;
3. the gate passes on that merged tree, in a CI checkout;
4. `git diff --name-only <base>...<integration>` names no zaf file: `.zaf.toml`, `ZAF.toml`, anything under `.zaf/`, the release folder's root, and a `CLAUDE.md` or `CLAUDE.local.md` that setup copied in, except paths `[isolated] carry` lists.

Then the pack action `deliver` pushes the integration branch from the store to its `source`, the checkout, as `refs/heads/<[isolated] branch>` (default `feature/{version}`). It refuses to move a branch the checkout already has unless the move only adds commits. A failed check raises one question naming what failed, and nothing is delivered. Opening the team's pull request stays the Engineer's: "if zaf ever opens one, it is done through an action".

### zaf's own place in every mode (S2, #575 case 3)

**D8. A state and home root per project.**

- `[state] root` (default `.zaf`, under the project) holds runs, logs, phases, profiles, slice records, the board on disk and the forge's records. Every path goes through `Composition::state_dir()`. The pack actions take `ZAF_STATE`.
- The workspaces keep their own key, `[workspaces] path` (`sections.rs:273`), which must stay below the manifest's folder, since `Composition::discover` finds the manifest by walking up from a workspace (`composition.rs:217-262`). The actions take it as `ZAF_WORKSPACES`. The pack hard-codes `.zaf/workspaces` and `$ZAF_ROOT/.zaf/…` in about fifteen places (for example `commit`:38, `slice-pr`:27, `push.git`:38, `workspace-drop`:30, `implement`:41 and `:64`), and every one goes (QA C7).
- `[state] home` (default the machine's zaf home) replaces the machine home's `config.toml` layer and its machine-tier actions for this project. zaf reads the project's manifest once for the key, then layers that home under it. `setup --isolated` and `zaf update` install the pack's actions into that home too, and doctor checks they are there (QA C8).

A project in isolated mode should set `home`, so that a machine action such as `bug-report` cannot file a work project's details on the Engineer's own board. Doctor warns when it does not.

### What an instance sees (S5, #575 case 3, #576)

**D9. One launcher.** Every instance starts through `zaf launch <role> --dir <workspace> --prompt <text>`. That covers the `implement`, `fix` and `review-epic` actions, which today run `claude -p …` themselves (`implement`:64, `fix`:52, `review-epic`:38), the planning and challenger launches, and the `zaf ask` keeper. The `objectives` and `design` actions start the Engineer's own sessions and are exempt by name. The launcher:

- takes the profile, model, effort and turns from `[roles.<role>]`. The actions' hard-coded `sonnet` and `high` go;
- builds the environment from `[environment.instances]` (D12), the role's `ZAF_` variables and the launch key (D10);
- starts the runner line in a process group of its own and records it in the run folder (D14). It passes no `--add-dir` of the project root: an instance works in its workspace (QA C7);
- refuses, and says why, when no broker answers (D10);
- runs inside the build's container when `[container]` is set (D13).

**D10. The broker (Q5).** While the scheduler runs, it serves zaf's tools on `<state>/broker.sock` (mode 600).

- Each launch gets a 256-bit random key, kept in the scheduler's memory and in the launch record, which lies under the state folder the instances are denied. The key names the instance, its role, its task and its workspace.
- `zaf mcp` with `ZAF_KEY` and `ZAF_BROKER` in its environment forwards each call: one JSON request (key, tool, args, stdin) and one reply (exit, stdout, stderr). With neither and no `ZAF_INSTANCE`, it runs the verbs itself, as today; that is the Engineer's own session. With `ZAF_INSTANCE` but no key, it refuses every call: the instance was started some other way, so it fails closed (QA C4).
- The broker refuses an unknown key. It applies the policy table (`domain/mcp.rs`) to the key's role, runs the verb in the key's workspace with the scheduler's environment, tokens included, and answers.
- The scheduler keeps the `token_env` variables. The instance's environment holds none.
- A verb that runs the gate (`zaf test`, `zaf check`) runs it with every `token_env` name removed, since the gate runs code the instance wrote (QA C3).

**D11. Profiles hardened (#576).** In `app/profile/mod.rs`:

- zaf derives no `Bash(<word> *)` rule at all: not from a gate line's words (mod.rs:1035-1071), and not from `[requires]` (mod.rs:922-928). `cargo`, `make`, `uv`, `npm` and any interpreter each run any code, so a list of exceptions would always miss one (QA C15, ruled 2026-11-25). The exact gate lines stay allowed, and so do the fixed read-only rules and git's read verbs.
- An instance runs one named test through the new verb `zaf test <name>` (the `[gate] tests` line), and its whole gate through `zaf check <task>`, which already runs the light gate and the named tests (`cli/check.rs:160`).
- `printenv`, `echo $*`, `gh`, `env`, `set` and every read of the credentials file are denied, and `printenv` leaves the read-only allow list (mod.rs:785-788).
- Edits and writes of the profile folder, the manifest files and any `.git/config` are denied. Reads and writes of the state folder's named paths are denied: `board/`, `forge/`, `phases/`, `runs/`, `profiles/` and `broker.sock`. The workspaces are not among them, since the instances work there (QA C7).
- `[profiles] deny` appends the Engineer's own rules.
- Doctor names each of these when a profile has it.

Without a container the instances run as the Engineer's user, so these rules guard the tools a model calls, not the processes it starts. A test the gate runs can still read what the user can. The container (D13) is the boundary.

**D12. The environment of what zaf starts (#575 case 2 and 3).** A new section `[environment]` has one table each for `gate`, `actions` and `instances`. Each table holds:

- `clean` (bool): start from an empty environment;
- `keep` (names): what passes through when clean;
- `unset` (names);
- `set` (name = value).

The existing `[env]` still sets variables for everything. Every table defaults to today's environment (not clean). On top of every table, every `token_env` name is always removed from the gate's environment, the local CI's and every model launch's. That rule is fixed, not a setting (QA C3, C11). `setup --isolated` writes `[environment.instances] clean = true`, keeping `PATH`, `HOME`, `USER`, `LANG`, `TERM`, `TMPDIR` and `SHELL`. A workplace that reaches the model through a proxy adds its proxy and CA variables to `keep`.

`[profiles] home = "own"` (default `"user"`) gives each profile its own HOME under the state folder. It holds a `.gitconfig` with the user's name and email only, plus links to the paths `[profiles] home_links` names (such as `.cargo`, `.rustup`). The user's `~/.claude/CLAUDE.md` and global git credential helper are then out of reach. That CLAUDE_CONFIG_DIR alone still loads `~/.claude/CLAUDE.md` is reported in anthropics/claude-code#30230 and is unverified; the pre-release run checks it.

### Containers (S3; built last)

**D13. One container per build (Q6).** `[container]` takes `runtime` (`"podman"` or `"docker"`, default podman), `image`, and `caches` (named volumes to mount, such as a package cache).

- When the build starts, zaf runs one container, named `zaf-<project>-<version>`, from the image and keeps it until the build stops or finishes.
- It mounts only what the instances work in, at the host paths (jj and git workspaces point at their repository by path) (QA C5, ruled 2026-11-25):
  - the workspaces folder;
  - the CI checkouts;
  - the repository's VCS folder (`.git` or `.jj`), with `.git/config` and `.git/hooks` read-only;
  - the copied `CLAUDE.md` and `CLAUDE.local.md` of an isolated project, read-only, since the clone's root is not mounted;
  - the broker's socket;
  - the zaf binary, read-only;
  - the profile folders, with `settings.json` and `CLAUDE.md` read-only;
  - the Claude login file the profile links to. Claude cannot log in without it, so code in the container can read it. That is a named, accepted risk.
- It mounts nothing else of `.zaf/`, so the board, the forge's records and the launch keys stay outside.
- The host's git, as zaf and its actions run it, runs with hooks and `core.fsmonitor` off. git runs hooks from `core.hooksPath` and `core.fsmonitor` as a command, so code in the container must not be able to plant either for the host to run.
- It never mounts the runtime's own socket. Docker's docs warn that API access from a container "can easily result in the privilege escalation" (docs.docker.com/engine/security).
- `zaf launch` and the local CI's gate run inside it with `exec`, in the workspace, with the allowed environment.
- Doctor checks that the runtime is there, whether it runs rootless, that the image exists, and that `claude --version` and `zaf --version` run inside the image. It names a macOS host as unsupported for now: the zaf binary mounted inside must be Linux's.

### Stop and start (O4, S8)

**D14. One command stops the build.** Today the chair's `B` sends TERM to the scheduler only, and a phase that ends with no scheduler runs `zaf spawn --once --no-wait` itself (`cli/spawn_phase.rs:240-291`). So new phases can start after `B`. Also, `zaf spawn stop <task>` misses the action body's own process group (`app/actions/run.rs:1132-1141`).

- **Records.** A phase run folder, a launch folder and a local CI run each get a `groups` file. It lists every process group zaf made for the run: the launcher's, the action body's and the instance's.
- **`zaf spawn stop`** (no task) runs these steps, in order (QA C13):
  1. writes the mark `<state>/build.stopped` (version, time). From then on `spawn phase` and `zaf launch` refuse, so nothing new starts;
  2. sends every group of every live run TERM, waits 5 s, then sends KILL. The tick, which waits on its planning and challenger launches, then ends at once;
  3. sends TERM to the scheduler, waits up to 30 s for its lock, then sends KILL;
  4. reads the runs again and ends any that started in between, as in step 2;
  5. writes `stopped` in each run folder;
  6. releases each claim;
  7. ends the build's container.

  Questions, workspaces, pull requests and records stay.
- **While the mark is there** no tick runs. The phase launcher's tick request, `spawn --once`, the hub's watch and the chair's `b` read it and say why.
- **`zaf spawn start`** removes the mark and starts the scheduler. A run marked `stopped` does not count, so its phase is open again. `implement` and `fix` take the workspace as it stands (`implement`:38-47), so the work is kept. A finished phase has its end fact and does not run again.
- **Nothing is filed twice.** A planning run stopped mid-filing leaves its plan record unmarked, and the tick finishes it under the lock of D20. A challenger stopped before its report reports once, when it runs again.
- **MCP.** `spawn stop` and `spawn start` are already tools for the Engineer's session and refused to instances (`domain/mcp.rs:313-355`). The no-task form joins them.

### Cleanup (O5, S9)

**D15. Processes, then workspaces.**

- **A Processes port.** `under(dir)` lists the processes whose working directory is in `dir`, each with whether it has a controlling terminal, and `end(pids, grace)` sends TERM, then KILL after the grace. On Linux it reads `/proc/<pid>/cwd` and the terminal field of `/proc/<pid>/stat`. On macOS it runs `lsof -a -d cwd -F pn` and `ps -o tty=`; that this works is unverified, and a test checks it.
- **Slice records stay.** `.zaf/slices/<task>` is deleted today when a slice merges or drops (`app/actions/records.rs:252-264`). Now it gains a `dropped` time and stays, so zaf's records name every workspace it made. Phase records and the branch stay too (Q4).
- **`zaf clean <task>`** ends the processes under the task's workspace that have no terminal, which are the ones zaf's runs left. It names any with a terminal as a warning and leaves them running, so a shell or editor the Engineer has open there survives (QA C14, ruled 2026-11-25; O5's check then reads "no process without a terminal"). Then it runs `workspace-drop`. `slice-merge` and `slice-drop` call it in place of `workspace-drop`. It refuses a task that is not merged or dropped, because a fix reuses its workspace.
- **The epic sweep.** When the tick sees an epic done, it runs `clean` for each merged or dropped task whose recorded workspace is still there. It warns, in the tick's output and in `zaf status`, about every folder under the workspaces folder that no record names, and never removes one.

### The bugs (S7)

**D16. #566** is fixed before the build (above).

**D17. Pull request text (#565 open list, #575 case 1).** `[forge] pr_title` and `pr_body` are templates over `{title}`, `{body}`, `{task}`, `{epic}` and `{version}`.

- The defaults are today's text: `{title} (#{task})`, and `Refs #{task}.` before the body.
- In isolated mode the defaults are `{title}` and `{body}`, so local numbers never reach the team.
- `slice-pr` renders them through `zaf forge open`. A template may carry a free-text reference, which is how outside-tracker ids stay out of scope (objectives Q6).

**D18. A lifted interface keeps its waits (#569).** `lift_name` builds the interface node with no needs (`domain/plan/optimise/lift.rs:106-112`). Now:

- the interface behaviour takes every need of the behaviour the name was lifted from, except names the interface node itself provides. A need on another epic's name becomes a kept wait, as D13 of 0.6.0 does;
- `plan file` and `plan show` list each wait the optimiser moved or dropped, with why: lifted to the interface, implied by another path, or met by existing code;
- the change lands first in the reference (`plan-graph/reference/optimize.py`, `lift()`), with fixture 30 (two epics, the second's interface needs a type the first builds), then in Rust. 0.6.2 builds on it (objectives Q7).

**D19. Areas, not paths (#568, #570, as ruled by Q2 of the objectives).**

- *#568.* For a planned ticket, the brief reads no path out of prose. It lists the task's `Writes` areas with each area's note from the vocabulary. It loads the node chain of each `existing` path among the names the task needs, provides or implements. Today `Vocabulary` drops both the notes and the paths (`domain/plan.rs:316-332`), so it keeps them first. A ticket from before 0.6.0 keeps its `Owned paths` field as today.
- *#570.* A file that two areas both edit, such as a test file, is an area of its own. The vocabulary lists the ones the designer knows of, and a plan may add one in `New names:`. The planning brief and role tell the planner to put that area in the `Writes` of every task that edits the file. Settle then orders them, as it orders any two writers of one area.

**D20. A plan is filed once (S7, from 0.6.0's known list).** `plan file`, its finish with empty stdin, and the tick's finish (`cli/spawn.rs:438-449`) each take `<state>/plan/<epic>.lock`, then re-read the filed nodes under it. Only one of them files a given node, and the filing mark is posted once. Today `complete` works from a snapshot read before any lock (`app/plan/file.rs:263-275`).

**D21. A passed-over phase says so (#571).**

- A tick that gives the slot to a launch while a ready phase waits names the phase and why in its output. `zaf status` shows the same line.
- A ready `implement` phase passed over three ticks in a row goes before any launch on the next tick.

**D22. Where CI is defined (#572).**

- The Forgejo lookup reads `.forgejo/workflows`, and `.github/workflows` when the first folder is absent. Forgejo's own guide says so (forgejo.org/docs/v17.0/user/actions/overview); the instance here runs Forgejo 15.0.11, where it is unverified.
- `[forge] workflows` sets the folders.
- When no workflow is found, the phase raises the `No check:` question, unless `[forge] no_check = "pass"` says that no CI is expected.

**D23. The push step (#573).**

- `push.git` retries a refused `ls-remote` up to `[vcs] retries` times (default 3), `[vcs] retry_wait_seconds` apart (default 30). A failure names the command, the remote and the tool's message.
- `implement` does not end 2 when its pull request is open and only a later check failed. It reports what is left to verify.
- Once a pull request is open, `slice-pr` and `fix` check the pushed head with `zaf forge head <pr>` instead of `ls-remote`. Before that, one `ls-remote` with the retries above remains, since `zaf forge head` takes a pull request, not a branch (`app/forge.rs:293`).
- `[vcs] program` names the `git` or `jj` the actions run (`ZAF_VCS_PROGRAM`).

**D24. Doctor's three lines (#574).**

- (1) A `token_env` the scheduler would drop (`ZAF_…` but `ZAF_HOME`, or `CLAUDE…`; `app/spawn/scheduler.rs:88-100`) is refused when the manifest loads, and doctor fails it, naming the rule.
- (2) No `[design]` section is a warning.
- (3) Doctor resolves actions as `zaf do` does, with the VCS (`resolve_for`). It names a project's `.git` twin and the machine action it shadows.

**D25. `[branches]` covers every branch zaf makes.** The integration branch and the task branches already follow `[branches]` (`sections.rs:289-303`). The delivered branch follows `[isolated] branch`. A test checks that no action makes a branch whose name is not one of these.

</details>

<details>
<summary><b>#575's items, each with its setting or ticket and its test (O2)</b></summary>

QA counted 14 items; split as below they are 15. Each row's test is in the suite, and `zaf epic check` of its epic prints its pass or fail.

| # | #575 item | Served by | Test |
|---|---|---|---|
| 1.1 | a board that is only local files | `[board] kind = "local"` (D4) | `local_board_passes_the_board_contract` |
| 1.2 | pull request title and body templates | `[forge] pr_title`, `pr_body` (D17) | `pr_title_template_takes_effect` |
| 1.3 | ticket ids from an outside tracker | Out (objectives Q6); a template may carry a reference | none |
| 1.4 | branch names | `[branches]`, `[isolated] branch` (D25) | `every_branch_zaf_makes_follows_branches` |
| 1.5 | whether the papers and the integration branch are pushed | `[isolated]` (D2, D3) | `isolated_build_start_pushes_nothing_to_the_team_remote` |
| 2.1 | the environment each gate and action runs in | `[environment.gate]`, `[environment.actions]` (D12) | `environment_gate_clean_takes_effect`, `environment_actions_unset_takes_effect` |
| 2.2 | which git commands the actions use, with retries and waits | `[vcs] program`, `retries`, `retry_wait_seconds` (D23) | `vcs_program_setting_takes_effect`, `push_retries_a_refused_ls_remote` |
| 2.3 | where CI is defined | `[forge] workflows` (D22) | `forge_workflows_setting_sets_the_folders` |
| 2.4 | what counts as "no check" | `[forge] no_check` (D22) | `no_workflow_raises_no_check_question` |
| 3.1 | a state and home root per project | `[state] root`, `home` (D8) | `state_root_moves_runs_workspaces_and_profiles`, `state_home_replaces_machine_actions_for_the_project` |
| 3.2 | the variables an instance receives; tokens to zaf only | `[environment.instances]` (D12), the broker (D10) | `launch_env_holds_only_allowed_variables`, `instance_env_holds_no_token`, `gate_env_holds_no_token` |
| 3.3 | a clean config folder, no personal instructions | `[profiles] home = "own"` (D12) | `profiles_own_home_hides_user_claude_md` |
| 3.4 | deny rules the Engineer adds | `[profiles] deny` (D11) | `profiles_deny_setting_takes_effect` |
| 3.5 | container isolation | `[container]` (D13); if it slips, carried by ruling (QA C9) | `one_container_serves_every_instance_of_a_build` |
| 3.6 | a doctor check for a `token_env` the scheduler drops | #574 (D24) | `doctor_fails_a_token_env_the_scheduler_drops` |

</details>

<details>
<summary><b>Architecture: modules, interfaces, data shapes</b></summary>

zaf stays ports and adapters. The local board and local forge are adapters behind the existing ports, and each passes that port's contract suite (Liskov). The process list and the container runtime are new ports. Nothing new enters the domain but pure types.

### Modules

| Id | Where | What it owns | New or changed |
|---|---|---|---|
| M1 | `manifest/sections.rs`, `document.rs`, `layers.rs` | the sections and keys of the settings table; the refusals; `[state] home` layering | changed |
| M2 | `adapters/local_board.rs` | the board on disk (D4) | new |
| M3 | `adapters/local_forge.rs` | the forge over the store and its records (D5) | new |
| M4 | `app/local_ci.rs` | the CI checkouts and runs, driven by the tick (D6) | new |
| M5 | `app/setup.rs`, `app/isolate.rs` | `setup --isolated`; the board kinds offered (D2, D4) | changed, new |
| M6 | `app/build.rs`, `app/deliver.rs`, `app/schedule/scheduler.rs` | the isolated start; delivery in place of the release pull request (D3, D7) | changed, new |
| M7 | `composition.rs` | `state_dir`, the home, the new adapters' wiring (D8) | changed |
| M8 | `app/launch.rs`, `cli/launch.rs` | the one launcher (D9) | new |
| M9 | `app/broker.rs`, `cli/mcp.rs` | the broker; `zaf mcp` forwarding (D10) | new, changed |
| M10 | `app/profile/mod.rs` | the hardened rules; own home (D11, D12) | changed |
| M11 | `ports/processes.rs`, `adapters/processes.rs` | the Processes port, Linux and macOS (D15) | new |
| M12 | `app/clean.rs`, `cli/clean.rs`, `app/actions/records.rs`, `app/spawn/tick.rs` | `zaf clean`, the epic sweep, slice records kept (D15) | new, changed |
| M13 | `app/spawn/stop.rs`, `app/spawn/scheduler.rs`, `cli/spawn_phase.rs`, `app/schedule/record.rs`, `app/actions/run.rs` | the build stop, the mark, the `groups` records, start (D14) | changed |
| M14 | `ports/container.rs`, `adapters/container.rs` | the runtime over the podman or docker CLI (D13) | new |
| M15 | `domain/plan/optimise/lift.rs`, `plan-graph/reference/optimize.py`, the fixtures | #569 (D18) | changed |
| M16 | `app/plan/tickets.rs` | #567 | changed |
| M17 | `app/brief/mod.rs` | #568 (D19) | changed |
| M18 | `app/plan/file.rs`, `finish.rs`, `cli/spawn.rs` | the plan lock (D20) | changed |
| M19 | `cli/spawn.rs` (`phase_tick`), `app/status` | #571 (D21) | changed |
| M20 | `adapters/forgejo/ci_filter.rs`, `app/schedule/gather.rs` | #572 (D22) | changed |
| M21 | `app/doctor*` | #574, #576 and the new kinds' lines (D11, D13, D24) | changed |
| M22 | `plugins/teams/actions/*` | `ZAF_STATE`; `zaf launch`; `zaf clean`; `store-sync`, `deliver`; templates; push retries (D8, D9, D15, D17, D23) | changed, new |
| M23 | `plugins/teams/agents/planning.md`, the planning brief, `docs/`, `zaf/memory/` | shared-file areas; the records | changed |

### Interfaces

| Id | Interface | Shape |
|---|---|---|
| I1 | **The settings** (external; a one-way door) | as the settings table; each key refused when zaf cannot honour it |
| I2 | **The board on disk** (external; a one-way door) | `<state>/board/tickets/<n>/NNNN-<kind>.md`: a TOML header between `+++` lines (`author`, `instance` when through the broker, `at`, the kind's fields), then a body (D4) |
| I3 | **The local forge's records** (external) | `<state>/forge/prs/<n>.toml` (`head`, `base`, `title`, `body`, `opened`, `handoff`, `merged`); `<state>/forge/checks/<commit>.toml` (`state`, `output`, `started`, `ended`, `run`: the run folder, so a dead pending run reads as none) |
| I4 | `Processes` | `under(&self, dir: &Path) -> Result<Vec<Found>, PortError>` with `Found { pid: Pid, terminal: bool }`; `end(&self, pids: &[Pid], grace: Duration) -> Result<(), PortError>` |
| I5 | `LocalBoard`, `LocalForge` | `impl Board for LocalBoard`; `impl Forge for LocalForge`, nothing beyond the ports |
| I6 | `local_ci` | `ci_tick(&Composition) -> Result<Vec<CiStarted>, PortError>`, called once a tick |
| I7 | **New verbs** (MCP tools by 0.5.5's D2) | `zaf spawn stop` (no task); `zaf setup --isolated <checkout> [--root <dir>]`; `zaf launch <role> --dir <path> --prompt <text>`; `zaf clean <task>`; `zaf test <name>`. `launch` and `clean` are refused to every instance (the actions run them as zaf's own processes) |
| I8 | **The broker's wire** (external within the machine) | `<state>/broker.sock`; one JSON line each way: `{key, tool, args, stdin}` → `{exit, stdout, stderr}` |
| I9 | **Action variables** (external: the pack reads them) | `ZAF_STATE`, `ZAF_WORKSPACES`, `ZAF_VCS_PROGRAM`, `ZAF_VCS_RETRIES`, `ZAF_VCS_RETRY_WAIT`; `ZAF_KEY`, `ZAF_BROKER` for instances |
| I10 | Run records | `groups` (one pgid per line) and `stopped` in a run folder; `<state>/build.stopped`; a slice record's `dropped` |
| I11 | `ContainerRuntime` | `ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError>`; `exec(&self, id: &ContainerId, dir: &Path, env: &[(String, String)], argv: &[String]) -> Command`; `end(&self, id: &ContainerId) -> Result<(), PortError>` |
| I12 | **New pack actions** | `store-sync` (fetch the base from `source` into the store); `deliver` (push the integration branch into the checkout); each with its `.git` twin |

### Data shapes

- **The manifest** gains the settings table's keys. `[isolation]` is refused.
- **The board on disk** (I2) and **the forge's records** (I3) are new stores, in zaf's state folder only.
- **Run folders** gain `groups` and `stopped`. Slice records stay with `dropped` (I10).
- **Ticket bodies, plan records, the vocabulary block** are unchanged. D18 changes what the optimiser derives, not what is stored.

</details>

## Vocabulary

The release's names. Areas are parts of the system in words; a file two areas share is an area of its own (D19).

```toml vocabulary
[areas]
"manifest" = "the manifest's sections, keys, layering and refusals"
"board-local" = "the board kept on disk by zaf"
"forge-local" = "the forge over zaf's store and its records"
"local-ci" = "the CI checkouts and the gate runs the tick starts"
"isolated-mode" = "setup of zaf's own place, the isolated start and the delivery"
"state-paths" = "where zaf's state lives: the composition's state and home"
"launcher" = "the one way an instance starts"
"broker" = "the scheduler serving zaf's tools to instances over a socket"
"mcp-server" = "zaf mcp, the tool server an instance starts"
"profiles" = "the instance profiles' settings, rules and homes"
"environment" = "the environment of gates, actions and instances"
"doctor" = "zaf doctor's checks"
"setup" = "zaf setup"
"stop-start" = "stopping a build and starting it again"
"run-records" = "phase run, launch and slice records"
"processes" = "finding and ending processes by folder"
"cleanup" = "zaf clean and the epic sweep"
"container" = "the container runtime and its lifecycle"
"plan-optimiser" = "the optimiser's passes in Rust"
"plan-reference" = "the Python reference, its fixtures and their Rust copy"
"plan-filing" = "plan file, its finish and the tick's finish"
"interface-ticket" = "the body zaf writes for an interface ticket"
"brief" = "the brief a phase hands a programmer"
"scheduler-tick" = "the tick's placing and its output"
"status" = "zaf status"
"ci-lookup" = "where the forges' CI workflows are read"
"pack-actions" = "the pack's shell actions"
"pack-prompts" = "the pack's agent files and briefs"
"docs" = "the design pages under docs"
"memory" = "zaf's memory notes"
"tests.board-contract" = "the board contract suite, shared by every board"
"tests.forge-contract" = "the forge contract suite, shared by every forge"
"tests.pack-actions" = "the ways_* action tests, shared by every action change"

[names."board"]
no_signature = true
existing = "zaf/src/ports/board.rs"

[names."forge"]
no_signature = true
existing = "zaf/src/ports/forge.rs"

[names."gate"]
no_signature = true
existing = "zaf/src/ports/gate.rs"

[names."composition"]
no_signature = true
existing = "zaf/src/composition.rs"

[names."manifest"]
no_signature = true
existing = "zaf/src/manifest/sections.rs"

[names."policy"]
no_signature = true
existing = "zaf/src/domain/mcp.rs"

[names."runner"]
no_signature = true
existing = "zaf/src/adapters/runner.rs"

[names."scheduler"]
no_signature = true
existing = "zaf/src/app/spawn/scheduler.rs"

[names."tick"]
no_signature = true
existing = "zaf/src/app/spawn/tick.rs"

[names."build-start"]
no_signature = true
existing = "zaf/src/app/build.rs"

[names."spawn-stop"]
no_signature = true
existing = "zaf/src/app/spawn/stop.rs"

[names."phase-record"]
no_signature = true
existing = "zaf/src/app/schedule/record.rs"

[names."action-run"]
no_signature = true
existing = "zaf/src/app/actions/run.rs"

[names."slice-records"]
no_signature = true
existing = "zaf/src/app/actions/records.rs"

[names."profile"]
no_signature = true
existing = "zaf/src/app/profile/mod.rs"

[names."mcp"]
no_signature = true
existing = "zaf/src/cli/mcp.rs"

[names."doctor"]
no_signature = true
existing = "zaf/src/app/doctor.rs"

[names."setup"]
no_signature = true
existing = "zaf/src/app/setup.rs"

[names."lift"]
no_signature = true
existing = "zaf/src/domain/plan/optimise/lift.rs"

[names."settle"]
no_signature = true
existing = "zaf/src/domain/plan/optimise/settle.rs"

[names."plan-reference"]
no_signature = true
existing = ".teams/releases/0.6.0/plan-graph/reference/optimize.py"

[names."plan-file"]
no_signature = true
existing = "zaf/src/app/plan/file.rs"

[names."interface-ticket"]
no_signature = true
existing = "zaf/src/app/plan/tickets.rs"

[names."brief"]
no_signature = true
existing = "zaf/src/app/brief/mod.rs"

[names."ci-filter.forgejo"]
no_signature = true
existing = "zaf/src/adapters/forgejo/ci_filter.rs"

[names."action.push"]
no_signature = true
existing = "plugins/teams/actions/push.git"

[names."action.implement"]
no_signature = true
existing = "plugins/teams/actions/implement"

[names."action.slice-merge"]
no_signature = true
existing = "plugins/teams/actions/slice-merge"

[names."board-contract"]
no_signature = true
existing = "zaf/tests/board_contract.rs"

[names."forge-contract"]
no_signature = true
existing = "zaf/tests/forge_contract.rs"

[names."run.groups"]
signature = "pub fn record_group(run_dir: &Path, group: Pid) -> io::Result<()>; pub fn groups(run_dir: &Path) -> Vec<Pid>"
epic = 1411

[names."build.stopped"]
signature = "pub fn stopped(state_dir: &Path) -> Option<Stopped>"
epic = 1411

[names."processes"]
signature = "pub struct Found { pub pid: Pid, pub terminal: bool } pub trait Processes { fn under(&self, dir: &Path) -> Result<Vec<Found>, PortError>; fn end(&self, pids: &[Pid], grace: Duration) -> Result<(), PortError>; }"
epic = 1412

[names."clean"]
signature = "pub fn clean(composition: &Composition, task: TicketId) -> Result<Cleaned, CleanError>"
epic = 1412

[names."state.root"]
signature = "pub fn state_dir(&self) -> PathBuf (from [state] root); pub fn home_dir(&self) -> PathBuf (from [state] home)"
epic = 1413

[names."board.local"]
signature = "pub struct LocalBoard; impl LocalBoard { pub fn open(dir: &Path, login: Login) -> Result<Self, PortError> } impl Board for LocalBoard"
epic = 1413

[names."author"]
signature = "pub struct Authored { pub login: Login, pub instance: Option<InstanceName> } pub fn authored(board: &BoardSection, caller: &Caller) -> Authored"
epic = 1413

[names."forge.local"]
signature = "pub struct LocalForge; impl LocalForge { pub fn open(store: &Path, records: &Path) -> Result<Self, PortError> } impl Forge for LocalForge"
epic = 1414

[names."ci.local"]
signature = "pub fn ci_tick(composition: &Composition) -> Result<Vec<CiStarted>, PortError>"
epic = 1414

[names."isolated"]
signature = "pub struct IsolatedSection { pub source: CheckoutPath, pub base: RefName, pub branch: BranchPattern, pub carry: Vec<RepoPath> }"
epic = 1414

[names."deliver"]
signature = "pub fn deliver(composition: &Composition, version: &str) -> Result<Delivered, DeliverRefusal>"
epic = 1414

[names."pr-templates"]
signature = "pub fn render_pr(forge: &ForgeSection, isolated: bool, fields: &PrFields) -> (String, String)"
epic = 1414

[names."launch"]
signature = "pub fn launch(composition: &Composition, request: &LaunchRequest) -> Result<Launched, LaunchError>"
epic = 1415

[names."environment"]
signature = "pub fn environment_for(manifest: &Manifest, who: Consumer, base: &Env) -> Env"
epic = 1415

[names."broker"]
signature = "pub fn serve(composition: &Composition, socket: &Path, keys: Keys) -> Result<Broker, BrokerError>; pub struct LaunchKey"
epic = 1415

[names."zaf-test"]
signature = "pub fn test(composition: &Composition, name: &TestName) -> Result<GateRun, PortError>"
epic = 1415

[names."action.store-sync"]
no_signature = true
epic = 1414

[names."action.deliver"]
no_signature = true
epic = 1414

[names."action-variables.state"]
no_signature = true
epic = 1413

[names."action-variables.vcs"]
no_signature = true
epic = 1410

[names."container.runtime"]
signature = "pub trait ContainerRuntime { fn ensure(&self, spec: &ContainerSpec) -> Result<ContainerId, PortError>; fn exec(&self, id: &ContainerId, dir: &Path, env: &[(String, String)], argv: &[String]) -> Command; fn end(&self, id: &ContainerId) -> Result<(), PortError>; }"
epic = 1416
```

## One-way doors

From the objectives, each decided:

- **The stored shape of the board on disk:** decided by D4 (Q2). Files are only ever added, a ticket is its folder replayed, and each file has a TOML header and a body. Renaming a kind or a header key later breaks every stored board.
- **Who is trusted with no accounts:** decided by D4 and D10 (Q3 as amended by QA C1, Q5). Every write is by `[board] login`, with the instance named beside it; signing and rulings are refused through the broker; without a container the trust is advisory.
- **What an instance may see and reach:** decided by D9 to D13 (Q5, Q6).
  - The launcher is the only way an instance starts.
  - Tokens stay in the scheduler.
  - The MCP server forwards with a key.
  - The gate runs in the container when one is set.
  - The runtime's socket is never mounted.
  - Without a container, the boundary is the profile's rules and no more (D11).
- **The settings' names:** decided by the settings table (I1). Each is a contract with every project that sets it.
- **What the sweep removes:** decided by D15. Only workspaces zaf's records name, and only of merged or dropped tasks.
- **What the release branch carries:** decided by D7. No zaf file unless `carry` names it.
- **What leaves zaf's own place:** decided by D2 and D7. Only the delivered branch, and only into the checkout. The push to the team stays the Engineer's.

New doors this design opens:

- **The broker's wire and the launch key (I8).** Every instance's tool call goes through it.
- **`zaf launch` as the only way to start an instance (D9).** The pack's actions stop running `claude` themselves, and a project's own actions must do the same.
- **The local forge's records (I3)** and **the action variables (I9).** Later releases read them back, 0.6.2's rounds first.
- **`[isolation]` refused (D1).** It takes away a section that was accepted, though it did nothing.

## Epics

| Id | Filed | Epic | Serves | Waits on (names) |
|---|---|---|---|---|
| E1 | #1409 | The planning bugs of the 0.6.0 run | O3 | nothing |
| E2 | #1410 | The scheduler, CI, push and doctor bugs | O3, O2 | nothing |
| E3 | #1411 | Stop a build and start it again | O4 | nothing |
| E4 | #1412 | Cleanup: processes, then workspaces | O5 | E3's `run.groups` |
| E5 | #1413 | zaf's own place and the board on disk | O1, O2, O3 | nothing |
| E6 | #1414 | The local forge and isolated mode | O1, O2 | E5's `state.root`, `board.local`; E3's `run.groups` |
| E7 | #1415 | What instances see: the launcher, the broker, the profiles | O2, O3 | E5's `state.root`, `author`; E3's `run.groups` |
| E8 | #1416 | Containers | O2, O3 | E7's `launch`, `broker`; E6's `ci.local` |
| E9 | #1417 | The records | O2 | the names it documents: `build.stopped`, `clean`, `board.local`, `isolated`, `launch`, `broker`, `zaf-test`, `container.runtime` |

The build follows the order Q9 signed: #566 by hand, then E1 and E2, then E3 and E4, then E5 to E7, then E8. E9 closes. If something sticks, E8 slips to the next release, since no check of O1 needs it. Each epic's body on the board carries its parts, with a "Done when" line for each that names its tests, and points back here.

<details>
<summary><b>Each epic's parts</b></summary>

**E1. The planning bugs of the 0.6.0 run** (#567, #568, #569, #570, the plan filed twice; D18 to D20)

1. *The interface ticket's fields (#567).* Design pages merge as whole entries, in first-seen order, each once; security triggers are listed once each. Done when: `interface_ticket_keeps_whole_design_pages_once` passes.
2. *Areas, not paths (#568).* `Vocabulary` first keeps each area's note and each existing name's path. Done when: `vocabulary_keeps_area_notes_and_existing_paths`, `brief_reads_no_path_from_scope_prose` (a Scope that mentions `/dev/zero` and `A/B` gives neither) and `brief_lists_the_tasks_areas_with_their_notes` pass.
3. *A lifted interface keeps its waits (#569).* Reference first, then Rust. Done when: `fixture_30_lifted_interface_keeps_cross_epic_wait` and `plan_show_names_each_moved_wait` pass, and every earlier fixture still gives its output (`plan_graph_fixtures_all_hold`).
4. *A shared file is an area (#570).* Done when: `settle_orders_two_areas_sharing_a_file_area` and `planning_brief_names_shared_file_areas` pass.
5. *A plan is filed once.* Done when: `plan_file_by_hand_and_tick_file_each_node_once` passes.

**E2. The scheduler, CI, push and doctor bugs** (#571 to #574; D21 to D24)

1. *A passed-over phase (#571).* Done when: `tick_names_a_passed_over_phase` and `ready_implement_waits_at_most_three_ticks` pass.
2. *Where CI is defined (#572).* Done when: `forgejo_ci_reads_github_workflows_when_no_forgejo_folder`, `forge_workflows_setting_sets_the_folders` and `no_workflow_raises_no_check_question` pass.
3. *The push step (#573).* Done when: `push_retries_a_refused_ls_remote`, `push_failure_names_command_remote_and_message`, `implement_with_open_pr_does_not_end_two`, `slice_pr_after_open_asks_the_forge_not_ls_remote` and `vcs_program_setting_takes_effect` pass.
4. *Doctor's three lines (#574).* Done when: `doctor_fails_a_token_env_the_scheduler_drops`, `doctor_warns_without_a_design_section` and `doctor_names_a_project_git_twin_shadowing` pass.

**E3. Stop a build and start it again** (O4; D14)

1. *Every group recorded.* Done when: `phase_run_records_the_action_body_group` passes.
2. *The stop.* Done when: `build_stop_ends_scheduler_and_every_phase_group` and `build_stop_keeps_questions_and_workspaces` pass.
3. *Nothing new starts.* Done when: `stopped_build_starts_no_tick` passes.
4. *The start picks up.* Done when: `started_build_reruns_only_the_stopped_phase` and `restarted_implement_keeps_the_workspace_changes` pass.
5. *The tool.* Done when: `mcp_spawn_stop_build_refused_to_instances` passes.

**E4. Cleanup: processes, then workspaces** (O5; D15)

1. *The Processes port.* Done when: `processes_under_finds_a_child_started_in_the_folder` and `processes_under_tells_a_terminal` pass.
2. *Slice records stay.* Done when: `slice_record_stays_after_merge` passes.
3. *`zaf clean`.* Done when: `clean_ends_processes_then_drops_workspace`, `clean_leaves_a_process_with_a_terminal` and `clean_refuses_an_open_task` pass.
4. *The epic sweep.* Done when: `epic_sweep_drops_only_recorded_workspaces` and `epic_sweep_warns_on_unknown_workspace` pass.

**E5. zaf's own place and the board on disk** (#565; D4, D8)

1. *State and home roots.* `[workspaces] path` stays the workspaces' key, below the manifest's folder, passed as `ZAF_WORKSPACES`. Done when: `state_root_moves_runs_workspaces_and_profiles`, `state_home_replaces_machine_actions_for_the_project`, `state_home_gets_the_pack_actions` and `pack_actions_name_no_dot_zaf_path` pass.
2. *The board on disk.* Done when: `local_board_passes_the_board_contract` and `tick_places_labels_and_asks_on_a_local_board` pass.
3. *Two writers.* Done when: `local_board_two_writers_lose_nothing` passes.
4. *Trust (Q3 as amended by QA C1).* Done when: `local_board_writes_carry_the_login_and_the_instance`, `local_board_trust_follows_the_port` and `doctor_warns_local_board_trust_is_advisory_without_container` pass.
5. *Read without zaf, seen in the hub.* Done when: `local_ticket_reads_as_plain_text` and `hub_shows_a_local_board` pass.
6. *Setup and doctor.* Done when: `setup_offers_every_board_kind` and `doctor_passes_local_board_offline` pass.

**E6. The local forge and isolated mode** (O1; D2, D3, D5 to D7, D17)

1. *zaf's own place.* Done when: `isolate_makes_a_clone_whose_remotes_never_reach_the_team`, `isolate_copies_the_checkouts_identity` and `isolate_copies_untracked_claude_md_and_excludes_it` pass.
2. *The local forge.* The forge contract is first made a suite shared by every forge. Done when: `forge_contract_runs_on_the_fake_forge`, `local_forge_passes_the_forge_contract`, `local_forge_merged_reads_the_record` and `local_forge_squash_merge_refuses_a_moved_base` pass.
3. *The local CI.* Done when: `local_ci_runs_the_gate_once_per_head`, `local_ci_gates_the_integration_head_after_a_merge`, `local_ci_reruns_a_dead_pending_run`, `local_ci_log_holds_the_failing_lines`, `local_ci_clean_checkout_drops_untracked_files` and `local_ci_env_holds_no_token` pass.
4. *The isolated start and branch names.* Done when: `isolated_build_start_pushes_nothing_to_the_team_remote`, `store_sync_takes_origin_main_when_present`, `isolated_start_copies_claude_md_again` and `every_branch_zaf_makes_follows_branches` pass.
5. *Delivery.* Done when: `delivery_refuses_a_conflict_with_main`, `delivery_refuses_zaf_files_not_carried`, `delivery_leaves_one_branch_in_the_checkout` and `every_release_caller_delivers_in_isolated_mode` pass.
6. *Pull request text.* Done when: `pr_title_template_takes_effect` and `isolated_pr_text_names_no_ticket` pass.
7. *End to end on fakes.* Done when: `isolated_release_leaves_one_local_branch_and_team_untouched` passes.

**E7. What instances see** (#575 case 3, #576; D9 to D12)

1. *The launcher.* It also covers `review-epic` and the `ask` keeper; `objectives` and `design` are exempt by name. Done when: `pack_actions_start_no_bare_claude`, `launch_env_holds_only_allowed_variables` and `launch_refuses_without_a_broker` pass.
2. *The broker.* Done when: `broker_runs_a_tool_with_the_keys_role`, `broker_refuses_an_unknown_key`, `broker_refuses_sign_and_ruling`, `mcp_with_instance_but_no_key_refuses` and `instance_env_holds_no_token` pass.
3. *Profiles hardened.* Done when: `profile_derives_no_word_star_rule`, `zaf_test_runs_one_named_test`, `profile_denies_printenv_gh_and_credentials`, `profile_denies_edits_of_profile_manifest_and_git_config` and `profiles_deny_setting_takes_effect` pass.
4. *The environment and own home.* Done when: `gate_env_holds_no_token`, `environment_gate_clean_takes_effect`, `environment_actions_unset_takes_effect` and `profiles_own_home_hides_user_claude_md` pass.
5. *Doctor and refusals.* `[isolation] kind = "container"` is refused at load here, so the refusal holds even if E8 slips; `kind = "process"` loads with a warning. Done when: `doctor_names_each_profile_gap` and `manifest_refuses_isolation_container_and_warns_on_process` pass.

**E8. Containers** (S3; D1, D13)

1. *The section.* Done when: `container_section_parses_and_takes_effect` passes.
2. *The runtime.* Done when: `container_mounts_only_what_instances_work_in`, `host_git_runs_with_hooks_and_fsmonitor_off` and `one_container_serves_every_instance_of_a_build` pass.
3. *Inside it.* Done when: `launch_in_container_execs_with_allowed_env` and `local_ci_runs_inside_the_container` pass.
4. *Doctor.* Done when: `doctor_checks_the_container_image` passes.

**E9. The records**

1. *The interface page and the docs* list every new verb and setting. Done when: `interface_page_lists_the_0_6_1_verbs` and `docs_list_every_manifest_setting` pass.
2. *zaf's memory* gains isolated mode, the board on disk, the broker and the stop in its Vocabulary and scheduler notes. Done when: `memory_vocabulary_names_isolated_mode` passes.

</details>

## The pre-release run (S11; by hand at the close, not an epic)

On a 0.6.1 pre-release binary, on a scratch git project whose checkout's `origin` is a bare "team" repository. It is also 0.6.0's O1 run (Q3, Q7 of the objectives).

1. `git ls-remote` the team repository and keep the output.
2. `zaf setup --isolated <checkout>`, set every row of #575's table that applies to an isolated project, and run `zaf doctor`: it is green, and no action is shadowed (O2). A row that cannot apply here (`[forge] workflows` on a local forge, refused at load) is proven by its test; the container row only if E8 landed.
3. Run objectives, design and one small epic through the build.
4. Mid-build, `zaf spawn stop`. No scheduler, instance or gate run is left, and nothing starts. `zaf spawn start` resumes, and no finished phase runs again (O4).
5. At the end: the checkout has one new branch, `feature/<v>`. The team's `ls-remote` is unchanged. The branch merges into `main` with no conflict, the gate passes on the result, and the branch holds no zaf file (O1).
6. No process runs in any task's workspace, and the workspaces folder holds none of a merged task's (O5).
7. A spawned instance's transcript shows no token in its environment, and no line from `~/.claude/CLAUDE.md` with `[profiles] home = "own"`.
8. 0.6.0's O1: `zaf epic check` on the epic finds every planned behaviour built, the Engineer checks the product, and the spawned challenger's tool list shows no Bash (ruling #1294).

In ways itself, once E1 to E9 are done: `zaf report --times` over #1409 to #1417 gives 0.6.0's O2, minutes per planned task (Q7).

<details>
<summary><b>Risks</b></summary>

- **Same user without a container.** The profile rules guard what a model calls, not what a test the gate runs can read. Without S3 the instances' reach is the user's. If S3 slips, this stays true at work.
- **Rootless containers at work (objectives).** Rootless podman needs subordinate id ranges in `/etc/subuid` and `/etc/subgid` (the podman rootless tutorial). Whether those are set for the Engineer's user at work is unknown; if not, it is an admin's job.
- **The Claude login inside the container** can be read by code the instance runs there (D13). Accepted and named.
- **Programmers run tests only through zaf** (D11, QA C15). A slow or wrong `zaf test` slows every task; the pre-release run shows whether it bites.
- **The broker makes the scheduler a single point.** If it dies, every instance's zaf tools fail until it is back. Stop ends the instances first, so this only bites on a crash.
- **One `manifest` file for six epics.** E2, E5, E6, E7 and E8 all add keys to `manifest/sections.rs`. The optimiser orders writers within an epic, not across epics, so a merge may conflict (R28 shows it).
- **The macOS process list** (`lsof`) and the **`[profiles] home = "own"`** effect on the claude CLI are unverified until their tests and the pre-release run.
- **The local CI is a new runner on one machine.** With `ci_slots = 1`, a busy build queues on it. That is the load 0.6.2's rounds are for.
- **D18 may lengthen chains.** An interface now waits on what its implementer needs. The reference measures by how much on fixture 30 and the old fixtures.
- **Forgejo 15.0.11's fallback to `.github/workflows`** is unverified (the v17 guide states it; the v16 guide does not).

</details>

<details>
<summary><b>Facts checked</b> (read in the code, read at a source, or run here)</summary>

**Read in the code** at `main` f96fc5da, from an export of its tree. Some were read by three read-only helpers, and the ones the design leans on were read again by Claude: `adapters/runner.rs:153-161`, `cli/spawn_phase.rs:240-262`, `app/actions/run.rs:1132-1141`, `app/spawn/scheduler.rs:88-100`, `app/schedule/scheduler.rs:24-32`, `cli/check.rs:195-262`, `app/brief/mod.rs:278-294`, `:434`, `app/plan/tickets.rs:500-535`, `domain/plan/optimise/lift.rs:98-148`, `ports/board.rs:179-429`, `ports/forge.rs:150-158`, `:330-416`, `manifest/sections.rs:60-200`, `domain/plan/vocabulary.rs:1-221`, `plugins/teams/actions/implement:30-80`.

- Profiles: allow rules from gate lines, `printenv` read-only, the credentials link (`app/profile/mod.rs:37-40`, `:349-376`, `:785-788`, `:897-1071`); the MCP entry has no env (`app/profile/mcp.rs:18`).
- Every action that pushes or fetches, and each forge verb (`push`:88, `base-open`:94, `papers-commit`:143, `slice-pr`:58-62, `ci-wait`:55-119, `slice-merge`:45-55; `app/forge.rs:5-6`).
- Stop and resume today (`app/spawn/stop.rs:11-14`, `:127-239`; `domain/schedule/outcome.rs:72-78`; `app/schedule/lock.rs:93-229`).
- Workspaces and slice records (`workspace-drop`:33-65; `app/actions/records.rs:69-264`).
- The plan race (`app/plan/file.rs:175-289`; `app/spawn/tick.rs:266-286`).
- Doctor's git-blind resolve (`app/doctor/actions.rs:131`; `app/actions/resolve.rs:211-363`).
- Every path in the vocabulary block exists at `main`.

**Read at a source**, 2026-11-25:

- Forgejo Actions, v17 user guide: "In the absence of a .forgejo/workflows directory, workflows will be looked up in the .github/workflows directory, if it exists" (forgejo.org/docs/v17.0/user/actions/overview).
- `git merge-tree --write-tree` is documented in git 2.38.0's manual (git-scm.com/docs/git-merge-tree/2.38.0). That 2.38 introduced it is inferred from its absence in older pages, not read.
- Rootless podman needs `/etc/subuid` and `/etc/subgid` ranges (github.com/containers/podman, docs/tutorials/rootless_tutorial.md).
- Docker: API access from containers "can easily result in the privilege escalation" (docs.docker.com/engine/security, as quoted by the objectives' QA).
- CLAUDE_CONFIG_DIR may still load `~/.claude/CLAUDE.md`: a user report, anthropics/claude-code#30230, unconfirmed.
- Claude Code's MCP servers can also be reached over HTTP with headers (code.claude.com/docs/en/mcp); not used here, noted for the broker's later form.

**Not checked:** #567's cause beyond the lines above; whether Forgejo 15.0.11 reads `.github/workflows`; macOS `lsof -d cwd`.

</details>

## QA challenges

*From a fresh `teams:designer`, 2026-11-25, on the first draft. It made no changes. It read the objectives, the tickets, 0.6.0's design and the code at `main` f96fc5da. Full findings are summarised here, one line each.*

| # | Challenge | Routed |
|---|---|---|
| C1 | On the board on disk an instance's report, plan record and filing mark would never be trusted, so the build stalls | the Engineer |
| C2 | Refusing all of `[isolation]` breaks ways, which sets `kind = "process"` | the Engineer's constraint decides |
| C3 | The gate through the broker would get the tokens, and so would the `ask` keeper | the Engineer's #576 decides |
| C4 | Instances also start with no scheduler (a phase's end, the hub's tick), so the broker is not always there | fail closed |
| C5 | The container's mounts held `.zaf/` and a writable `.git` (hooks, fsmonitor), and missed the login and the CI checkouts | the Engineer |
| C6 | `merged` by ancestry fails on a squash; `branch_checks` missing; the forge contract is Forgejo-only | one answer each |
| C7 | D11 denied the folder the instances work in; `--add-dir` of the root; about 15 hard-coded `.zaf` paths, not 4 | one answer |
| C8 | A project's own home has no actions | one answer |
| C9 | If containers slip, #575 and so O3 fail | the Engineer |
| C10 | Which main delivery merges with; the other `release-open` callers; the clone loses the checkout's identity | one answer each |
| C11 | Clean instances by default change every project | the Engineer |
| C12 | A stopped CI run stays pending forever | one answer |
| C13 | The stop's order waits on a whole tick | one answer |
| C14 | `zaf clean` would end the Engineer's own shell in a workspace | the Engineer |
| C15 | `[requires]` and `cargo`, `make`, `uv` still give "run any code" | the Engineer |
| C16 | The launcher missed `review-epic` and the keeper; `objectives` and `design` must be exempt | wording |
| C17 | The pre-release run's 0.6.0 O1 and O2 lines were wrong; "set every row" clashes with refusals | wording |
| C18 | `source` was on the clone in one place and the store in another; the diagram followed neither | wording |
| C19 | Vocabulary gaps; bare `String`s against the newtype rule; `Vocabulary` drops notes and paths; E9 waited on whole epics; trust as a union against the port | wording |
| C20 | #565's tick line and #573's forge-API line had no test; `zaf forge head` takes a pull request | wording |

## QA resolutions

- **Ruled by the Engineer, 2026-11-25, each as recommended:**
  - C1: Q3 amended; every write by `[board] login` with an `instance` field; sign and ruling refused through the broker; advisory without a container (D4).
  - C5: the container mounts only what instances work in, with read-only git config and hooks; the host's git has hooks and fsmonitor off; the login file is a named risk (D13).
  - C9: if E8 slips, #575 closes by ruling and its container row is carried.
  - C11: instances inherit as today minus every token; clean is opt-in and `setup --isolated` writes it (D12).
  - C14: `clean` ends only processes with no terminal and warns about the rest; O5's check reads "no process without a terminal" (D15).
  - C15: no `<word> *` rule is derived at all (D11).
- **Applied, as the signed text decides:**
  - C2: `kind = "process"` loads with a warning, by the constraint "projects not in isolated mode keep working as today" (D1).
  - C3: token names are always removed from gate runs and model launches, by #576's "tokens are handed to zaf's own process only" (D10, D12).
  - C4: launches fail closed with no broker, by Q5 (D9, D10).
- **Applied as one answer each:** C6 (D5, D6), C7 (D8, D9, D11), C8 (D8), C10 (D2, D3, D7), C12 (D6), C13 (D14), C16 (D9), C17 (the pre-release run), C18 (Q1, D2, D3, D7, the picture), C19 (vocabulary, D4, D19, E9), C20 (E2, E5, D23).
- **The epics' bodies on the board** were updated to match these parts on 2026-11-25.
