---
name: objectives
description: Set a release's objectives and scope with the Engineer: an interview one section at a time, written to the release's objectives.md, challenged by a fresh QA, then signed. The step after Understanding; works alone too. E.g. /teams:objectives v0.3
argument-hint: "[version, e.g. v0.3, optionally followed by a line on what it's for]"
---

# /teams:objectives: what a release is for, and what it isn't

The step after Understanding (`/teams:understanding`), whose Deliverables it serves. **The Engineer drives:** you interview them one section at a time, write each answer into `objectives.md` as it's confirmed, a fresh QA challenges the file, and the Engineer signs it. Everything after builds on it: the design documents and the epics trace to it, and the release instance runs each must's check before it merges the version.

Run it in the main session, never in a Spawn: an interview can't be delegated. The content is the Engineer's: you sharpen their words, probe for gaps and play each section back; you never supply an objective, a check, a scope line or a priority they didn't give. So the interview's questions aren't pre-filled; every question outside it is.

## In a zaf phase (`ZAF_PHASE` set)

A session started by a zaf phase (the `objectives` action) has `ZAF_PHASE` in its environment; with it unset, ignore this section and follow the steps as written. In a phase:

- **Write into the release folder:** `objectives.md` (or `scope.md` for a small release) goes into `ZAF_RELEASE_DIR`, the folder of the release `ZAF_RELEASE` names; never into another folder.
- **Write no `signoff.md`:** skip step 7's `git hash-object` table and its row. zaf takes the signature itself.
- **Tell the Engineer to end the session to sign:** at step 7, once the questions are answered, fill `## Signed` as usual, then say in one line that ending this session signs the document.
- **A document zaf signed is a signed document:** one whose first lines are zaf's signature block (a `---` line, `signed:`, `hash:`, a `---` line) is signed, with or without a `signoff.md` row; in a phase there is no row. Opening it again is a change to a signed document: open a round as step 1 says, change only the text below the block, never write or edit the block itself, and run steps 5 to 7. zaf signs again when the session ends. Never resume it as unfinished.
- **Epics:** this skill files none. A session that also files epics does it with the `epic` tool: `args` `["file","--version","<key>","--title","<t>"]`, the `<key>` being `ZAF_RELEASE`, the body in `stdin`.

## 0. Config

Read the teams file (`.claude/TEAMS.md`, else `.claude/TEAMS.yaml`, else `.claude/TEAMS.toml`) at the root of this checkout; if absent and this is a secondary workspace, at the root of the main checkout (git: the first path `git worktree list` prints; jj: `jj workspace root --name default`). Use `Repository › docs` (`<docs>`, resolved from the main checkout's root), `owner`, `vcs`, `main`, `decisions` and `style`, and `Release › version format`.

No teams file: say so in one line. Test whether the repo is the Engineer's own (it has no remote, or its push remote's owner is the forge login, `gh api user --jq .login`, or an organization listed in `WAYS_OWN_ORGS`; a fork counts by its parent's owner; admin rights never count), then ask once, in one round: the version (step 1) and the docs folder, pre-filled `.teams`. In a repo that isn't the Engineer's own, also offer to add the docs folder to the repo's exclude file (`git rev-parse --git-path info/exclude`), pre-selected yes; that line is your first write, before any other file and with no jj command in between.

## 1. The version

- In a zaf phase the release is `ZAF_RELEASE` and its papers go into `ZAF_RELEASE_DIR`; else from the argument; else ask, pre-filled with the next version after the newest folder under `<docs>/releases/`, in `Release › version format`. A line after the version is the Engineer's first answer to **Why**.
- **A small release** (the Engineer calls it one, e.g. a patch) gets no interview: write a short `scope.md` (version, scope in the Engineer's words, what's out), unsigned and without QA; then stop. Its scope is a table, one row per line of scope, `| S<n> | <what> | <DL ids> |` (a bullet list is not read), and each `S<n>` row names the Deliverables it serves (`DL<n>`, from `understanding.md`); a Deliverable left for later gets a row under its `## Out of scope` naming it.
- **`scope.md` already there:** that release runs on it to the end; say so and stop. Its design is checked against `scope.md`'s scope and what's out, and its acceptance against the design's Features' "done when".
- **`objectives.md` there, not in `signoff.md`, and no signature block:** resume where it stopped. One of the six interview sections still holding the template's placeholder: carry on from the first such section. All six filled, the Summary still a placeholder: step 4. Summary written, no QA challenges: step 5. Challenges, no resolutions: step 6. Otherwise: step 7.
- **`objectives.md` in `signoff.md`, its id matching the row, or its first lines zaf's signature block (a `---` line, `signed:`, `hash:`, a `---` line; see "In a zaf phase"):** a change to a signed document. Leave the block as it is, and change only the text below it. Add `## Earlier rounds` at the end of the file if missing, and move into it, as `### Round <n> (signed <date>)`, the contents of the QA challenges, QA resolutions and Signed sections, leaving those sections empty; copy into that entry the signed text of each section before you first edit it. Interview only the sections the Engineer wants changed, then run steps 5 to 7.
- **In `signoff.md`, its id no longer matching:** with a round open (the newest `### Round` entry and `## Signed` empty), a change under way: ask which sections are still to change and carry on, then no QA challenges: step 5; challenges, no resolutions: step 6; otherwise step 7. With no round open, the file was edited outside this skill: tell the Engineer, then open a round as above, taking the signed text from VCS history where it's there.

**A reopen reaches only what the Changes name:** on an existing `objectives.md`, read the `## Changes` section of the release folder's `understanding.md` first; its lines made after the objectives were signed, each naming a Deliverable (`DL<n>`), are the only reach of the session: compare each line's date with the date of that signature (the `signed:` line of `objectives.md`'s signature block, else its row in `signoff.md`); an older line is already in the objectives, so don't act on it, and for a line dated the day of that signature ask the Engineer whether the objectives already cover it. Change only the Objectives, In scope and Out of scope rows those lines reach (the rows whose Serves names a changed Deliverable, and the row a new or dropped one needs), and leave every other row as signed. A change the Engineer wants beyond that reach goes back to the Understanding first. Objectives signed before the folder had an `understanding.md` are wholly in reach: every row gains its Serves.

On either change path, if release documents are signed too, list which parts of them rest on what changed: they go back to the Engineer with it.

## 2. Read before asking (cheap; skip what's absent)

First the release folder's `understanding.md`, when it is there: its Deliverables (`DL<n>`) are what the objectives serve. Then, so your probes are specific, not generic: the project's CLAUDE.md and README (what it is), the previous release's `objectives.md` (its Out of scope and Later column) and its design document's `## Parked (later releases)`, the newest `rulings-*.md` and `Repository › decisions` entries, and, in a zaf project (a `.zaf.toml` or `.zaf/config.toml`), the board's open questions (the `status` tool). Never whole source files.

## 3. The interview

Create `objectives.md` in the release folder (in a zaf phase `ZAF_RELEASE_DIR`; else `<docs>/releases/<version>/`, and the folder) from `${CLAUDE_SKILL_DIR}/objectives-template.md`, header filled, before the first question. Then one section per message, in this order. Each message is one short open question, plus at most two probes drawn from step 2 or from earlier answers (e.g. "v0.2 parked offline mode: in or out?"). The Engineer answers in their own words, and may answer several sections at once, say "skip" (that section reads "— none stated") or say "done" (every remaining section reads "— none stated"). Objectives can't be skipped.

1. **Why:** who it's for, the problem or opportunity, why now.
2. **Objectives:** the outcomes this release delivers, and how you'd check each one by hand. Once they're listed: which are musts, and if time runs short, which should goes first. More than about seven: ask whether it's two releases.
3. **In scope:** what the release includes, each line tied to an objective.
4. **Out of scope:** what it deliberately leaves out, why, and later or never. Probe the near misses: what a user would expect next to the In scope lines.
5. **Constraints:** a deadline or timebox, what must not break, compatibility, budget.
6. **Assumptions and risks.**

After each answer, **play it back** as it'll be written, sharpened, and on a yes or a correction write that section into the file before moving on:
- One outcome per objective. A feature given as an objective goes under In scope, and you ask which outcome it serves.
- Each objective's Serves column names the Deliverables it serves (`DL<n>`), at least one. A Deliverable no objective serves is left for later: it gets an Out of scope row naming it, or you ask which objective serves it.
- Each "Achieved when" is a check the Engineer could run by hand. A vague word ("fast", "simple", "secure") gets a question for the number or the observable.
- Each In scope line serves an objective. One that serves none: ask whether an objective is missing or the line is out.
- A "how" answer (a technology, a schema, an API shape) goes to **Questions for the design**, said so in one line. The interview stays at what and why: ask no how question, and no question, QA challenge or pre-filled answer settles a how.
- A one-way door (a security boundary, the shape of stored data, a permission, a published contract) goes to **One-way doors seen**, flagged when first seen.

## 4. Close the interview

Write the Summary, and "— none" into Questions for the design and One-way doors seen if nothing was parked there. Tell the Engineer in one line where the file is and that QA is next.

## 5. QA

Spawn a fresh QA as a subagent (no `name`): `teams:designer`, `model: "opus"`, as the challenger of a document. Its brief gives the file's absolute path and says: it changes nothing; it reads documents by absolute path and code at `origin/<main>` (git: `git show origin/<main>:<path>`; jj: `jj --ignore-working-copy file show -r <main>@origin <path>`), never the Engineer's working copy. It reads `objectives.md`, the project's CLAUDE.md and style rules, the previous release's objectives and design document, and the rulings and decisions. Its report is `## QA challenges`, each with a source, checking that:

- every objective is an outcome with a priority and an "Achieved when" someone could run by hand;
- every In scope line serves an objective, and every objective has at least one In scope line;
- nothing In scope contradicts Out of scope, a constraint, or a recorded ruling or decision (cited);
- the musts fit the constraints, or the file says what gives;
- each assumption it can check against the code or a source is checked; the rest are marked unverified;
- one-way doors the release will plausibly touch are named.
- no objective, check or question settles a how (a technology, a schema, an API shape): one that does is challenged as "to Questions for the design".

A challenge proposes, with why; QA never rewrites the Engineer's words. On a change to a signed file, the brief pastes each changed section before and after (from `## Earlier rounds`); QA reads the whole file and challenges only what changed and what it touches.

## 6. Resolve

Paste QA's report under `## QA challenges`, and resolve each challenge by number under `## QA resolutions`:
- **Resolved:** wording or a traceability link that doesn't change what the Engineer meant; fix it in place.
- **Routed to the Engineer:** anything that changes an objective, a check (a number or threshold they didn't give included), a scope line, a priority or a constraint; it becomes a question under **Questions for the Engineer** (replacing its "— none"): a `**Q<n>. <the question>**` line, a `**Claude's answer (<date>; the Engineer adjusts):** <answer and why>.` line, and an empty `**Engineer:**` line.
- **Rejected:** with a source.
- **A how:** a challenge that would settle a how (a technology, a schema, an API shape) is never routed to the Engineer and gets no pre-filled answer: it goes to **Questions for the design**.

Refresh the Summary's question count, and check your resolutions against the report before the Engineer sees them.

## 7. The Engineer signs

In one sitting: the Summary, the questions, and where to look (the path and section titles). Write each answer on its **Engineer:** line and apply it. When the Engineer says it's signed, fill `## Signed` (the date, their words); in a zaf phase stop there (see "In a zaf phase"). Otherwise take `git hash-object <file>` (never `-w`) and record it in the release folder's `signoff.md`, a table `| File | git hash-object | Signed |`, creating it if missing. A re-sign replaces the file's row and moves the old one under the table's `## History`. Any later edit changes the id: it's a change to a signed document (step 1).

Then:
Say where the file is, and stop. The design documents are next, and their author reads this signed file.

## Guardrails

- Never invent an objective, a check, a scope line or a priority, and never decide a design question here: park it.
- Never sign for the Engineer. "Looks good" while questions are open isn't a signature: ask.
- One section per message during the interview; never paste the whole template at the Engineer.
