---
signed: 2026-12-17T17:38:50Z
hash: 71d63784717ffffb166c7c37b264e77ce934214a28e32dea9034e5ee0aceb302
---
# Release 0.6.6 design: Labels before numbers

2026-12-17 · Written by Claude (the Designer) from the signed `objectives.md` and `understanding.md`, and zaf's code at `main` 00f679ce (0.6.5) · Questions answered 2026-12-17 · **Draft until the Engineer signs it.**

## Summary

**What changes, by objective.**

- **O1, one order.** Every list of releases zaf gives reads the same: the released ones by release date, then the ones not out, in the order they were made. In the chair it is `V`, now called **Releases**, which shows the released ones too; `zaf status` lists them all on one line in that order (Q4), and so does its JSON.
- **O2, the number when you sign the last epic.** Signing a release's last epic asks its number in the chair, filled with the next patch (0.6.7 after 0.6.6). Until it has one, nothing of it builds, and Waiting on You keeps asking. After, it shows as "0.6.7 Steadier build", and every epic still reads signed, because the number is kept in a file in the release's folder, never in the epics.
- **O3, the three become labels.** After installing 0.6.6 you run one command for each of them. Each keeps its epics, papers, signatures and the phase it has due.
- **O4, New Release and rename.** Waiting on You ends with "New Release" (`N` anywhere). Its Understanding suggests a label, given when you sign it. `R` renames any release not out.

**How, in one line:** a release has a key that never changes (its ID; the releases numbered before labels keep their number as key), a label, and a number given once. The papers are named by the key, the build by the number.

```mermaid
flowchart LR
  N[New Release] --> U[Understanding suggests label]
  U --> O[Objectives]
  O --> D[Design files epics]
  D --> S[All epics signed]
  S --> A[Number asked]
  A --> B[Build by number]
  B --> R[Out: release date]
```

**Worth knowing.**

- **New releases' folders are named by their ID** (Q1): `.teams/releases/019b…/`. The epics on the board name the ID on their first line.
- **`ZAF_VERSION` is the number,** set only once there is one; `ZAF_RELEASE` names the release (Q2).
- **0.6.6 keeps its number.** Its label is already in `release.toml` in this folder, and shows once 0.6.6 is out.
- **A release ships only after every Selected release with a lower number** (objectives Q1): the build's end waits until then.
- **Once ways is converted, do not go back to 0.6.5** unless you first take the conversion back (By hand 6, Q5): 0.6.5 would read the ID folders as versions.
- **The challenge found that zaf uses one version string for both the folder and the branch in about a dozen places.** So the key and the number become two types, and the compiler finds every place that mixes them (D25).

**Seven epics,** #3080 to #3086, filed unsigned. **Your answers:** Q1 to Q5, given 2026-12-17, all as recommended.

## Questions for the Engineer

Each gives its options, Claude's pick first, then Claude's answer, then yours. None is open.

**Q1. Where do a labelled release's papers live? (a one-way door: stored data)** Its epics name the release by its ID either way, so giving the number or renaming never touches a signed epic.

- (a) **(Recommended)** In a folder named by its ID, for good: `.teams/releases/<id>/`. It never moves. A small `release.toml` inside holds the label and, once given, the number.
- (b) In a folder named by its ID until the number is given, then moved to `.teams/releases/<number>/`.

**Claude's answer (2026-12-17; the Engineer adjusts):** (a). Single responsibility: one name that never changes, so no step of zaf owns a move that can half-fail, and no path written down earlier breaks. The price: the folder names are IDs; the chair and `zaf status` name the folder for each release.

**Engineer:** (a), the folder by ID (2026-12-17).

**Q2. What do actions and sessions get for a release with no number yet? (a one-way door: a published contract)** Today every action gets `ZAF_VERSION`, and this session was told "Version: 0.6.6".

- (a) **(Recommended)** `ZAF_VERSION` keeps meaning the number, and is set only once it is given. A new `ZAF_RELEASE` always names the release (its key), and `ZAF_RELEASE_LABEL` its label. Every `--version` takes a number, an ID or a label.
- (b) `ZAF_VERSION` holds the ID before the number is given, then the number.

**Claude's answer (2026-12-17; the Engineer adjusts):** (a). Open/closed: every reader of `ZAF_VERSION` stays right, and the new names are added beside it. (b) hands an ID to the actions that make a branch or a tag from `ZAF_VERSION` (`release-open`, `.zaf/actions/release`).

**Engineer:** (a), `ZAF_VERSION` is the number only (2026-12-17).

**Q3. Which characters may a label hold? (a one-way door: an input boundary)** A model suggests it, and it reaches the terminal; under Q1 it never reaches a file or branch name.

- (a) **(Recommended)** 1 to 48 printable characters, no control or format character, the first one a letter, so a label is never read as a number or an ID. Unique, ignoring case.
- (b) ASCII letters, digits, spaces and hyphens.

**Claude's answer (2026-12-17; the Engineer adjusts):** (a). Fail closed where it matters: control and format characters (a bidi override among them) are what can harm a terminal, and they are refused; the rest of the world's letters are not a risk. The first letter keeps the three kinds of name apart (D8). The challenge made "printable" exact (call 15): no invisible character, and NFC so the same-looking label is one.

**Engineer:** (a), printable, starting with a letter (2026-12-17).

**Q4. What does `zaf status`'s screen show of the releases? (from the challenge)** The signed O1 check says `zaf status` lists every release in the one order; the released ones are 25 and growing.

- (a) **(Recommended)** One line listing every release in the order: the released ones by date, then the ones not out.
- (b) Only the ones not out; the full order is in `--json`, and O1's check reads the JSON.

**Claude's answer (2026-12-17; the Engineer adjusts):** (a). The signed check holds as written. The price: a long line that wraps. No principle decides this; the objectives' words do.

**Engineer:** (a), all of them on one line (2026-12-17).

**Q5. What if the pre-release fails after it converted ways? (from the challenge)** The conversion runs on ways with the pre-release, before 0.6.6 ships (By hand 3); 0.6.5 cannot read what it leaves.

- (a) **(Recommended)** A written way back: a short worksheet that undoes it from what `release.toml` keeps (`was`). No new code.
- (b) An undo command, `zaf release to-label --back <release>`.
- (c) Accept the risk, and fix forward on 0.6.6.

**Claude's answer (2026-12-17; the Engineer adjusts):** (a). Every epic of the three is unsigned, so putting the old first lines back loses nothing, and a command for a step meant to run once is code kept for nothing (YAGNI). The price: if it is ever needed, it is done by hand.

**Engineer:** (a), a written way back (2026-12-17).

## Calls Claude made

Each is a decision below. Say which to change.

- **Call 1:** the label and number live in a `release.toml` in each release's folder, not in one shared file (D4): each release's data stays with its papers, and two releases are never written in one file.
- **Call 2:** "New Release" is the placeholder only `zaf release new` gives; a rename to it is refused (D35).
- **Call 3 (changed after the challenge):** the suggested label is given when you sign the Understanding at the session's end, not when the session ends unsigned, so a model's label never stands without your yes; and only while the release is still "New Release" (D34).
- **Call 4:** `V` becomes **Releases**, a box with the cursor and Enter, `N` and `R` (D15). The pick by 1 to 9 goes, since the released ones alone are more than nine.
- **Call 5:** replaced by Q4.
- **Call 6:** a command zaf prints for you to copy names the release by its key, not its label: an ID needs no quoting (D9).
- **Call 7:** DL4's conversion is a command you run once per release (D39, By hand 3), refused when any of the release's epics is signed.
- **Call 8:** a number whose tag or integration branch already exists is refused (D19): a branch left from an older plan is never built on.
- **Call 9:** the number box comes up by itself right after the last epic is signed, as the sign box does (D20). After it, you start the build with `b`, as today.
- **Call 10:** the build's names stay numbers: the scheduler's `--version` and its lock, the hub's `version`, the branches and the tag (D25).
- **Call 11:** a released version whose date cannot be read sorts after the dated ones, by number. A release numbered before labels and not out was made at its earliest signature, or else at its oldest paper's file time (D12, D14).
- **Call 12:** from a terminal, `zaf release number` gives the number; `zaf begin` only says to (D21).
- **Call 13 (from the challenge):** the key and the number are two types, and a bare text version is taken only at the edge (D25). The compiler then finds every place that mixes them.
- **Call 14 (from the challenge):** in `[env]`, `{version}` is the number and a new `{release}` is the key; a value naming `{version}` is left unset for a release with no number, rather than refusing its phases (D31a). `[versions."<name>"]` takes any of a release's names (D8). Both follow Q2.
- **Call 15 (from the challenge):** "printable" in Q3 means letters, marks, digits, punctuation, symbols and the plain space, in NFC, with no invisible character (D6).

## Goals and non-goals

| Objective | Met by | Epics |
|---|---|---|
| O1 releases have one order | D10 to D16 | E2, E6 |
| O2 a number at the last signature, chosen by you | D1 to D9, D17 to D31 | E1, E3, E4 |
| O3 the releases not started are labels | D39 to D42 | E6 |
| O4 you create and name releases from the chair | D32 to D38 | E5 |
| every objective: the pages | D43 | E7 |

Out of scope, as the objectives list it: labels for the releases already out (0.1.0 to 0.6.5), another order on request (D11 leaves the room only), free names such as 0.6.6a, labels on the board, changing a number once given or taking it back from a Selected release, an epic added later changing the number, and `zaf update` or `[requires]` following release date.

<details>
<summary><b>The objectives' questions and one-way doors, and where each is answered</b></summary>

| Question for the design | Answered by |
|---|---|
| How a release's ID, label and number are kept | Q1; D1 to D4 |
| How a release with only a label goes through its phases, and how its papers and epics are named | Q1, Q2; D3, D5, D26, D30 |
| How an epic names its release, so the number or a new label leaves its signature whole | D5 |
| How the epics under 0.6.61 and 0.6.62 follow their releases | D39 |
| Where zaf finds the release date, tagged or not | D12, D13 |
| Where the room for another order is | D11 |
| How zaf's own release gets a plain number | D7, D25 |
| Which characters a label may hold | Q3; D6 |
| Which chair list shows the order, and how setup starts a first release | D15, D38 |
| The name for the version picked as current in the chair | D16 |

| One-way door | Decided by |
|---|---|
| The shape of stored data: ID, label, number; the folder; the epic's release line; `versions.toml` | Q1; D1 to D5 |
| `ZAF_VERSION` and `ZAF_RELEASE_DIR` | Q2; D26 |
| `zaf status --json`'s `versions` | D15 |
| The hub's `version` in `POST /api/tick` and `/api/watch` | D31 |
| `{version}` in `[release] folder`, `[release] tag` and `[branches]` | D3, D28 |
| The label as an input boundary | Q3; D6 |

</details>

<details>
<summary><b>Decisions D1 to D43</b> (the design itself)</summary>

Paths are under `zaf/src/` unless they say otherwise, read at `main` 00f679ce.

### A release: its key, ID, label and number (E1)

**D1. Three names, one key (Q1).** A release has a key, a label and a number. The key is what zaf stores it under, and it never changes: its ID for a release made from 0.6.6 on; its number for a release numbered before labels (0.1.0 to 0.6.6 here, and other projects' numbered releases), which therefore run exactly as today. The label is what you read, and you may change it. The number is given once, at Selection, and never changes.

**D2. The ID is a UUIDv7** (the Understanding's word), in its lowercase 36-character form only, so `019B…` and `019b…` never name two releases. Its first 48 bits are the time it was made, in milliseconds (RFC 9562 §5.7), and zaf reads "made" from it. It is minted from the clock port's time with the `uuid` crate's `v7` feature; IDs made in the same millisecond go one millisecond apart, so they keep an order.

**D3. The folder is named by the key (Q1).** `[release] folder`'s `{version}` is filled with the key: `.teams/releases/<id>/` for a new release, `.teams/releases/0.6.5/` as today. It never moves. A folder whose name reads as a UUIDv7 is a release; one whose name starts with a digit is a release numbered before labels, as today (`app/release.rs:405-436`); any other is none.

**D4. `release.toml` in the folder (call 1)** holds `label` and, once given, `number`; a converted release also holds `was`, its old number, as a record only (D40). It is written whole: a temporary file renamed over it. A field this zaf does not know is skipped. A file that does not read makes its release unknown, so it starts nothing (0.6.5 D28), and `zaf doctor` names the file. A release numbered before labels needs no file; one may give it a label, as 0.6.6's does (D42).

**D5. An epic names its release by its key,** on its body's first line, `Release: <key>`, as today (`domain/epic.rs:79-97`). Giving the number or a new label writes only `release.toml`, so no epic's body changes and every signature holds (S10, objectives Q7): a signature is the hash of the body (`domain/epic.rs:197-203`).

**D6. A label (Q3, call 15):** trimmed and put in NFC, so a label typed in a terminal finds the same release; 1 to 48 characters; each a letter, a mark, a digit, punctuation, a symbol or the plain space, so no control or format character, no line or paragraph separator, no private-use or unassigned character, and no invisible one (no default-ignorable code point, such as U+3164); the first character a letter; unique among the project's releases, ignoring case.

**D7. A number:** exactly three numbers, `x.y.z`, with no pre-release or build part, since zaf's own release action wants the crate's version equal to the release's (`docs/zaf-actions.md:345`).

**D8. One place finds a release by any of its names.** Whatever names a release from outside (a `--version`, `ZAF_VERSION`, `ZAF_RELEASE`, the hub's `version`, the `current-version` file, the planning box's policy, a `[versions."<name>"]` table of the manifest) is resolved once, at the edge, to the release: first a folder's key (a number or an ID), then a number given in a `release.toml`, then a tagged version no `release.toml` holds, then a label, ignoring case. A label starts with a letter, and a number and an ID with a digit, so no name is two. One not found is refused by name.

**D8a. A shipped release is listed once.** A tag whose number a `release.toml` holds is that release, not a second one: after 0.6.7 Steadier build ships, `zaf-v0.6.7` dates the release in the `<id>` folder, and `0.6.7` finds it (today folder names and tag names are joined as text, `app/versions.rs:60-73`, `app/release.rs:700-713`). Its closed epics are read by its key (`app/chair/look.rs:256-266`).

**D9. Shown as number and label (DL5, S4).** One function gives what you read: `0.6.7 Steadier build` once it has a number, `Steadier build` before, `0.6.5` for one numbered before labels with no label, `0.6.6 Labels before numbers` for this one. Every list, line, box title and end screen goes through it. A command zaf prints for you to copy names the key (call 6).

### One order (E2)

**D10. The order (DL1, S1).** The released ones first, by release date; then the ones not out (active, archived by you, unknown), by when they were made; a tie goes by key. One domain function computes it, and every list asks it.

**D11. Room for another (DL1's possibility).** The function takes a `ReleaseOrder`, which has one value, `ReleaseDate`. Another order, such as by creation, is a new value and a way to ask for it, and nothing else changes. Not built.

**D12. The release date, in a project that tags its releases:** the committer time of the commit its tag points at (not the author time, which jj keeps from when a change was first made). ways' tags are lightweight from 0.3.0 on, so that is the release's own commit (objectives C14). The version control port gains `tag_time`, with git and jj adapters. A released version whose date cannot be read sorts after the dated ones, by number (call 11).

**D13. The release date, in a project that tags none:** the merge time of its release pull request, from `merged_from` then `pull_request(..).merged_at`, which the Forgejo, GitHub and local forges read today. It is kept in `cache/released/<key>` as the time, where today the file holds the word `released` (`app/release/released.rs`). An older file, or one with no time, reads as released at a time not known, and the forge is asked again, so the cache heals itself.

**D14. When a release was made:** its ID's time. A release numbered before labels and not out was made at the earliest signature among its papers; with none, at the oldest file time among its papers (when its first paper was written, as S1 says); with no paper, it sorts after the others not out, by number (call 11). So once converted (D41), the ones not out read: zaf for work, Steadier build, Through the night (objectives Q6).

**D15. Where the order shows (S1, objectives Q5).**
- `V` opens **Releases** (call 4): a box listing every release in the order. The released ones are dim, with their release date. The ones not out show their phase due or their stage; the current one is marked. The foot of the box names the folder of the release under the cursor (Q1). ↑ and ↓ move; Enter makes the one under the cursor current (an active one only); `R` renames it (D35); `N` makes a New Release (D33); Esc leaves. It opens on the current release.
- The archived switch `h` and the epics pane's grouping by release follow the order.
- `zaf status --json`'s `versions` comes in the order, and each gains `id`, `label`, `number`, `folder`, `released_at` and `made_at`; `version` holds the key; nothing is removed. Its `releases` (the phases due) gains `label`, and its `command` names the key.
- `zaf status` gains one line (Q4) listing every release in the order, each as D9 shows it: `releases: 0.1.0, …, 0.6.6 Labels before numbers · not out: zaf for work, Steadier build, Through the night`.
- The plain sorts go: `version_order` and `version_key` (`app/versions.rs:214`, `app/release.rs:540`), and the text sorts at `app/status/versions.rs:36`, `app/versions.rs:73`, `cli/chair/source.rs:169` and `:249`, and `cli/chair/build.rs:595`.

**D16. "Current", not "selected" (objectives C16).** The release the chair shows first is the **current release**; "Selected" means every epic signed. When none was made current, or that one is gone or archived, it is the first active one in the order (today the lowest number, `app/versions.rs:189-199`). `select_current` becomes `make_current`; the palette says "Releases: pick the current one". The `current-version` file keeps its name and holds a key.

### The number at Selection (E3)

**D17. Selected is read, never stored:** a release whose open epics are all signed (`all_signed`, `domain/epic.rs`).

**D18. The number offered (DL3, S3):** the next patch after the highest number given so far, out or not: the numbers of the folders, of the `release.toml`s and of the tags. With 0.6.6 given, 0.6.7. It replaces `next_version` (`app/release.rs:679-697`), which offers the next minor.

**D19. The number refused,** each with one sentence: not three numbers (D7); not higher than every number given; one whose tag exists, or whose integration branch is on the remote (call 8); for a release that has one; for one not Selected; for one out or archived.

**D20. Asked in the chair (DL3, call 9).** When the chair's sign box signs the last unsigned epic of a release with no number, the number box comes up by itself: the release's label, "All its epics are signed. Its number:", a field filled with D18's number. Enter gives it; Esc leaves it. Given, zaf writes `number` into `release.toml` and says `0.6.7 Steadier build`. You start its build with `b`, as today; nothing starts by itself.

**D21. Waiting until it has one (S9, objectives Q3).** A Selected release with no number has a line in Waiting on You, `Number for Steadier build: its epics are signed`; Enter opens the box. Signed in a terminal, `zaf epic sign` ends with "all its epics are signed: give it its number in the chair, or `zaf release number <key>`" (call 12).

**D22. Nothing builds without a number.** The one check every start makes (`app/versions.rs:173-187`, 0.6.5 D36) refuses a release with no number: "Steadier build has no number yet: give it one in Waiting on You". The scheduler launches nothing of it; `b`, `zaf spawn start` and `zaf begin`'s build refuse it. Its Understanding, objectives and design are not work, and run as before.

**D23. Fixed once given.** An epic added later leaves the number as it is; the release builds again once that epic is signed, as today.

**D24. Lower numbers ship first (S8, objectives Q1).** The build's end, `open_release` (`app/spawn/built.rs:52-71`, the one path every release takes), refuses while a release with a lower number is Selected or numbered by the ask, and neither out nor archived: "0.6.8 waits for 0.6.7 Steadier build to ship or be archived". The scheduler's end screen and `zaf begin` say so, and the release opens once the lower one is out. `zaf update` and `[requires]` stay on number order.

### The papers take the key, the build the number (E4)

**D25. The rule, held by the compiler (Q2, calls 10 and 13).** Every name the papers get uses the key: the folder, the epic's line, `versions.toml`, the ready files, the current release, the planning box. Every name the build uses takes the number: the integration and task branches, the release tag, `ZAF_VERSION`, the scheduler's `--version` and its lock, the hub's `version`, the crate's version. A release numbered before labels has one name for both, so it runs as today.

Today one text names both, and the challenge found about a dozen places that would mix them. So the two are two types: the key stays `ReleaseVersion` (the text on the epic's line) and the number is `ReleaseNumber` (D7). `ReleaseFolder::of`, `of_version`, `versions.toml` and the epics' reads take the key; `integration_branch`, the task branch, the tag and `ZAF_VERSION` take the number. A bare text version is read only at the edge (D8), and from there on the resolved release is passed. The places the compiler will name include:
- the plan's `existing` paths, read at the number's integration branch (`app/release.rs:979-1007`, `integration_head`);
- the papers placed each tick, which skip a release with no number (`app/spawn/papers.rs:85-146`, `planning_waits`, `place_missing`);
- the papers staged into a brief (`app/launch.rs:944-953`, `cli/brief.rs:410-442`, `app/bookkeeper/launch.rs:315`);
- the reads of a build's epics by a number, which find none when the number is not the key (`app/spawn/built.rs:21-26`, `app/deliver.rs:211`, `:296`, `:388-392`, `app/spawn/escalations/ticks.rs:51-55`, `app/spawn/escalations/login.rs:124`, `app/bookkeeper/rulings.rs:296`, `cli/spawn.rs:1297-1305`, `cli/chair/source.rs:272-283`, `app/chair/facts.rs:34`);
- the planning box's broker variables (`app/broker.rs:990`), which carry `ZAF_RELEASE` and set `ZAF_VERSION` only with a number;
- the isolated delivery's branch and kept folder (`app/deliver.rs:211`, `:296`), branch by the number and folder by the key.

The task that moves them adds the typed functions beside the old ones, moves the callers file by file, and removes the old ones last, so each step compiles.

**D26. The variables (Q2).** `ZAF_VERSION`: the number, set only once there is one (`app/actions/slice_env.rs:28`, `app/actions/run.rs`, `PhaseEnv`). New: `ZAF_RELEASE`, the key, on every run for a release; `ZAF_RELEASE_LABEL`, the label, when there is one. `ZAF_RELEASE_DIR` is the key's folder.

**D27. `--version` takes a number, an ID or a label** (D8), on every verb that has it: `begin`, `epic file`, `spawn`, `status`, `bookkeeper` and the scheduler. `zaf epic file --version <any name>` writes `Release: <key>`.

**D28. Branches and tag from the number.** `integration_branch` (`app/schedule/gather.rs:384`) takes the number, and so do the task branches and the tag (`is_released`, `app/release.rs`). The typed function comes with the release itself (E1), so the checks that need a branch name (D19, D39) do not wait for the rest of E4. A release with no number has none of them, and nothing asks, since nothing of it builds (D22).

**D29. The build's start and end.** `base-open` and `papers-commit` run with `ZAF_VERSION` the number and `ZAF_RELEASE_DIR` the key's folder (`app/build.rs:197-260`); `open_release` takes the number (`app/spawn/built.rs:62`).

**D30. The phase header** (the `understanding`, `objectives` and `design` actions) says `Release: <shown name>`, `Release key: <key>` and `Version: <number, or none>`, and files epics with `--version <key>`.

**D31. The hub and the Bookkeeper.** The hub's `version` in `POST /api/tick` and `/api/watch` stays a number (`app/hub/controls/tick.rs:78`); one that names no numbered release is refused, as an unknown version is today. The Bookkeeper's filing reads `ZAF_VERSION` and resolves it (`app/bookkeeper/filing.rs:28`), and so do `cli/status.rs:112` and `cli/forge.rs:202`. The planning box's policy (`domain/mcp.rs:576`) compares keys: the name a command gives is resolved before it is compared with the session's own, so naming another release by its label is still refused.

**D31a. The manifest (call 14).** In `[env]`, `{version}` is the number, and a new `{release}` is the key (`manifest/sections.rs:1614-1640`). For a release with no number, a value naming `{version}` is left unset, and the run goes on; today such a run is refused (`cli/do_action.rs:414-419`), which would stop a labelled release's phases. `[versions."<name>"]` tables (`manifest/document.rs:188-196`) take any of a release's names, resolved by D8, so you never write an ID there.

### New Release and its label (E5)

**D32. New Release (DL6, S6).** `zaf release new` makes the folder `<id>` with `label = "New Release"` and prints the key. While a release labelled "New Release" is not out, it hands that one back and makes nothing (objectives Q8). An empty folder has its Understanding due (`app/release.rs:337-357`).

**D33. In the chair (S11).** Waiting on You always ends with **New Release**, in the place of "Begin <next>" (`app/chair/build.rs:146-167`). Enter on it, or `N` anywhere, runs D32 and puts the cursor on the release's Understanding line; Enter there (or `o`) opens it: "I press on it". `V`'s `+` goes (`cli/chair/build.rs:566-567`, `:803`, and `cli/chair/build/machine.rs:194-200`).

**D34. The suggested label (call 3).** The `understanding` action's header asks the session for one line, `Label: <label>`, under the document's title. When the session ends and you sign the Understanding (the one end step, `complete_phase_checked`, `app/begin.rs:645`), while the release is still "New Release", zaf gives it that label if D6 takes it: the line is inside the text you signed. Declined, or with no line or one D6 refuses, it stays "New Release" and the chair's status line says why; the signature is asked as usual. After that the label is yours: a later Understanding does not change it.

**D35. Rename (DL7, S7, call 2).** `R` on a release's line in Waiting on You (its phase due, Ready to Sign, its number) or in Releases asks in the box, the label filled in; Enter renames. Any release not out, Selected and building ones included (objectives Q9); a building one is reached from Releases. A label in use, "New Release", or one D6 refuses is refused, naming why. Only `release.toml` changes (D5).

**D36. Your verbs.** `zaf release new`, `label`, `number` and `to-label` are yours: refused inside an instance with the check signing uses (`app/epic.rs:425-444`), listed as yours in the tools' policy (`domain/mcp.rs`), and never brokered, beside `epic sign` and `board ruling` (`app/broker.rs:92`).

**D37. A number typed starts nothing new (S11, objectives Q4).** `zaf begin --version <x>` for a release that does not exist is refused: "no release is called <x>: make one with New Release (`N` in the chair, or `zaf release new`)". `select_version` goes (`app/release.rs:632-677`). `zaf begin` on a release that exists is unchanged.

**D38. Setup and the end screens** (`cli/setup.rs:423`, `cli/scheduler.rs:541`, `cli/begin.rs:558`) name New Release as the next step, not `zaf begin --version <next>`. The hub's `status.next_version` holds D18's number; only the chair's Begin offer read it.

### The three become labels (E6)

**D39. `zaf release to-label <number> <label> --made <time>` (DL4, S5, call 7).** It turns a release numbered before labels into a label. Each step is done once; run again, it finishes what is left.
1. It refuses a release that is out, archived or Selected, one with a signed epic, and one whose integration branch is on the remote (the branch named by E1's typed function, D28).
2. It mints an ID at `--made` (D2).
3. It moves the folder from `<number>` to `<id>`, and writes `release.toml` with the label and `was = "<number>"`.
4. It moves the release's entry in `versions.toml`, if any, and the current release, if it names it.
5. It rewrites the first line of each open epic of the release, `Release: <number>` to `Release: <id>`, through `replace_epic`, which refuses a signed one (`app/epic.rs:378-392`).

Its papers stay signed: a document's signature hashes its text, not its path (`domain/document_signature.rs:87-92`). So each keeps its phase due.

**D40. `was` is never a number given.** D18 and D19 do not read it, so after converting, 0.6.7 is offered after 0.6.6, and 0.6.61, 0.6.62 and 0.7.0 are free again.

**D41. The three, by you after installing 0.6.6 (By hand 3).** zaf for work from 0.7.0, made 2026-11-17; Steadier build from 0.6.61 and Through the night from 0.6.62, both made 2026-12-14, the day their papers were first written as 0.6.6, Steadier build first, as its papers say (objectives Q6). D2 puts Through the night one millisecond later.

**D42. 0.6.6 keeps its number** (the objectives' one exception). Its label is in `.teams/releases/0.6.6/release.toml`, written with this design; 0.6.5, which builds it, does not read the file. Once out, it shows "0.6.6 Labels before numbers".

### The records (E7)

**D43. The pages say what a release is:** the actions page (the `release` verb, the variables, `release.toml`, the keys `V`, `N` and `R`), the interface page (`ZAF_VERSION` is the number, `ZAF_RELEASE` the key), the agents and skills that name `ZAF_VERSION` (`--version` takes the key), and zaf's vocabulary and chair notes (Selected, the current release, key, label, number).

### Modules

| Id | Where | What it owns | New or changed |
|---|---|---|---|
| M1 | `domain/release.rs` (new) | the ID, the label, the number, the release and how it is shown, the order, the next number and its refusals (D1, D2, D6, D7, D9 to D11, D14, D17 to D19, D24) | new |
| M2 | `app/releases.rs` (new), `app/release.rs` | a project's releases: their folders, `release.toml`, finding one by any name, minting (D3, D4, D8, D18) | new, changed |
| M3 | `ports/vcs.rs`, `adapters/git.rs`, `adapters/jj.rs`, `fakes/vcs.rs`, `app/release/released.rs` | the release date (D12, D13) | changed |
| M4 | `app/versions.rs`, `app/status/versions.rs`, `app/status.rs`, `cli/status.rs` | the order in every list, the current release, the start check (D15, D16, D22) | changed |
| M5 | `cli/chair/build.rs`, `cli/chair/build/machine.rs`, `cli/chair/version_question.rs`, `cli/chair/palette.rs`, `cli/chair/source.rs`, `cli/chair/panes/inbox.rs`, `app/chair/build.rs`, `app/chair.rs` | Releases, the number box and line, New Release, rename (D15, D20, D21, D33, D35) | changed |
| M6 | `app/epic.rs`, `cli/epic.rs`, `app/spawn/built.rs`, `cli/begin.rs` | Selection after a signature, the ship order (D17, D21, D24) | changed |
| M7 | `app/actions/run.rs`, `app/actions/slice_env.rs`, `app/begin.rs`, `app/build.rs`, `app/schedule/gather.rs`, `cli/spawn.rs`, `cli/scheduler.rs`, `app/hub/controls/tick.rs`, `app/bookkeeper/filing.rs`, `cli/forge.rs`, `app/broker.rs`, `domain/mcp.rs`, the three phase actions; from the challenge: `app/spawn/papers.rs`, `app/launch.rs`, `cli/brief.rs`, `app/bookkeeper/launch.rs`, `app/bookkeeper/rulings.rs`, `app/deliver.rs`, `app/spawn/escalations/`, `cli/chair/source.rs`, `app/chair/facts.rs`, `app/chair/look.rs` | key on paper, number on the build, as two types (D25 to D31) | changed |
| M7a | `manifest/sections.rs`, `manifest/document.rs`, `cli/do_action.rs` | `{version}` and `{release}` in `[env]`, `[versions."<name>"]` by any name (D31a) | changed |
| M8 | `cli/release.rs` (new), `cli.rs`, `cli/setup.rs`, `app/hub/state.rs` | the `release` verb, the end screens (D32, D35 to D38) | new, changed |
| M9 | `app/releases/to_label.rs` (new), `app/versions/archive.rs` | the conversion (D39 to D41) | new, changed |
| M10 | `docs/zaf-actions.md`, `zaf/assets/interface.md`, `plugins/teams/agents/`, `plugins/teams/skills/`, `zaf/memory/domain/` | the records (D43) | changed |

### Interfaces

| Id | Interface | Shape |
|---|---|---|
| I1 | **`release.toml`** (stored data, a one-way door, Q1) | in the release's folder: `label = "<label>"`; `number = "x.y.z"` once given, never changed; `was = "<old number>"` on a converted one; an unknown field is skipped |
| I2 | **The release folder** (a one-way door, Q1) | `{version}` in `[release] folder` is the key: an ID, or the number of one numbered before labels |
| I3 | **The epic's release line** (a one-way door) | `Release: <key>` on the body's first line, as today |
| I4 | **The variables** (a published contract, Q2) | `ZAF_VERSION` the number, set only once given; `ZAF_RELEASE` the key, always; `ZAF_RELEASE_LABEL` the label, when there is one; `ZAF_RELEASE_DIR` the key's folder |
| I5 | **`--version <name>`** (external) | a number, an ID or a label, resolved by D8 |
| I6 | **`zaf release`** (external, your verbs) | `new`; `label <release> <label>`; `number <release> [<x.y.z>]`; `to-label <number> <label> --made <time>` |
| I7 | **`zaf status --json`** (a published contract) | `versions[]` in the order, gains `id`, `label`, `number`, `folder`, `released_at`, `made_at`; `releases[]` gains `label`; nothing removed |
| I8 | **A label** (an input boundary, Q3) | in NFC; 1 to 48 characters, each a letter, mark, digit, punctuation, symbol or the plain space, none invisible; a letter first; unique ignoring case |
| I9 | **`Vcs::tag_time`** | `tag_time(root, tag) -> Result<Option<SystemTime>, PortError>`: the committer time of the commit the tag points at |
| I10 | **`cache/released/<key>`** | an RFC 3339 time; the word `released` alone reads as a time not known |
| I11 | **An Understanding's `Label:` line** | `Label: <label>`, a line of its own under the title |
| I12 | **The chair's keys** | `V` opens Releases; new: `N` New Release, `R` rename |
| I13 | **The hub's `version`** (a published contract) | unchanged: a number |
| I14 | **`[env]` patterns** (a published contract, D31a) | `{version}` the number, its variable unset with none; new `{release}` the key |
| I15 | **`[versions."<name>"]`** (a published contract, D31a) | any of a release's names, resolved by D8 |

### Data shapes

- **A release folder** gains `release.toml` (I1), and new ones are named by ID (I2).
- **The board:** a new release's epics name its ID on their first line; the three converted ones are rewritten so (D39).
- **The state folder:** `cache/released/<key>` holds a time (I10); `current-version` holds a key.
- **`versions.toml`** is unchanged in shape, its tables keyed by the key.

</details>

## Vocabulary

The release's names. Areas are parts of the system in words.

```toml vocabulary
[areas]
"release" = "a release's key, ID, label and number, its file in its folder, and finding one by any of its names"
"release-order" = "the one order of releases: the released ones by release date, then the ones not out by when they were made"
"release-number" = "the number asked when all of a release's epics are signed, its rules, and what waits for it"
"release-edges" = "the papers take the key and the build takes the number: variables, branches, tags, names given on the command line"
"new-release" = "New Release, the label its Understanding suggests, renaming, and the release verb"
"to-label" = "turning a release numbered before labels into a label"
"records" = "the pages, agents, skills and notes that say what a release is"

[names."release.id"]
signature = "pub struct ReleaseId(..); impl ReleaseId { pub fn parse(text: &str) -> Option<Self>; pub fn made(&self) -> SystemTime; pub fn as_str(&self) -> &str; } pub fn mint_id(at: SystemTime, random: [u8; 10], taken: &[ReleaseId]) -> ReleaseId"
epic = 3080

[names."release.label"]
signature = "pub struct Label(..); pub enum LabelRefusal { Empty, TooLong(usize), Unprintable(char), NotALetterFirst, InUse(String), Placeholder } pub const PLACEHOLDER_LABEL: &str = \"New Release\"; impl Label { pub fn parse(text: &str) -> Result<Self, LabelRefusal>; pub fn as_str(&self) -> &str; pub fn same(&self, other: &Label) -> bool; } pub fn unique(label: &Label, others: &[Label]) -> Result<(), LabelRefusal>"
epic = 3080

[names."release.number"]
signature = "pub struct ReleaseNumber(..); impl ReleaseNumber { pub fn parse(text: &str) -> Option<Self>; pub fn next_patch(&self) -> Self; pub fn as_str(&self) -> &str; }"
epic = 3080

[names."release.entity"]
signature = "pub struct Release { pub key: ReleaseVersion, pub id: Option<ReleaseId>, pub label: Option<Label>, pub number: Option<ReleaseNumber>, pub made: Option<SystemTime>, pub released_at: Option<SystemTime>, pub state: VersionState } impl Release { pub fn shown(&self) -> String; pub fn is_out(&self) -> bool; }"
epic = 3080

[names."release.file"]
signature = "pub struct ReleaseFile { pub label: Option<Label>, pub number: Option<ReleaseNumber>, pub was: Option<ReleaseNumber> } pub fn read_release_file(folder: &Path) -> Result<Option<ReleaseFile>, String>; pub fn write_release_file(folder: &Path, file: &ReleaseFile) -> io::Result<()>"
epic = 3080

[names."release.list"]
signature = "pub struct Releases { .. } impl Releases { pub fn read(root: &Path, manifest: &Manifest, state_dir: &Path, vcs: Option<&dyn Vcs>, forge: Option<&dyn Forge>) -> Self; pub fn all(&self) -> &[Release]; pub fn numbers_given(&self) -> Vec<ReleaseNumber>; pub fn labels(&self) -> Vec<Label>; }"
epic = 3080

[names."release.resolve"]
signature = "pub enum ResolveError { NoSuchRelease(String), Unreadable(String) } impl Releases { pub fn resolve(&self, name: &str) -> Result<&Release, ResolveError>; }"
epic = 3080

[names."release.order"]
signature = "pub enum ReleaseOrder { ReleaseDate } pub fn ordered(releases: Vec<Release>, by: ReleaseOrder) -> Vec<Release>"
epic = 3081

[names."vcs.tag-time"]
signature = "fn tag_time(&self, root: &Path, tag: &str) -> Result<Option<SystemTime>, PortError>;"
epic = 3081

[names."released.time"]
signature = "pub enum Seen { No, At(SystemTime), TimeUnknown } pub fn seen(state_dir: &Path, key: &ReleaseVersion) -> Seen; pub fn keep(state_dir: &Path, key: &ReleaseVersion, at: SystemTime) -> io::Result<()>"
epic = 3081

[names."release.current"]
signature = "pub fn make_current(state_dir: &Path, key: &ReleaseVersion) -> io::Result<()>; pub fn current_release(state_dir: &Path, releases: &[Release]) -> Option<ReleaseVersion>"
epic = 3081

[names."chair.releases-box"]
no_signature = true
epic = 3081

[names."status.releases"]
no_signature = true
epic = 3081

[names."release.next-number"]
signature = "pub fn next_number(given: &[ReleaseNumber]) -> ReleaseNumber"
epic = 3082

[names."release.number-rule"]
signature = "pub struct NumberFacts { pub given: Vec<ReleaseNumber>, pub taken: Vec<ReleaseNumber>, pub selected: bool } pub enum NumberRefusal { NotThreeNumbers(String), NotHigher(ReleaseNumber), Taken(ReleaseNumber), HasOne(ReleaseNumber), NotSelected, NotActive } pub fn check_number(typed: &str, release: &Release, facts: &NumberFacts) -> Result<ReleaseNumber, NumberRefusal>"
epic = 3082

[names."release.give-number"]
signature = "pub enum GiveError { Refused(NumberRefusal), NoSuchRelease(String), InsideInstance(String), Io(String) } pub fn give_number(composition: &Composition, name: &str, typed: Option<&str>, guard: &SignGuard) -> Result<Release, GiveError>"
epic = 3082

[names."release.start-check"]
signature = "pub fn unnumbered_refusal(release: &Release) -> Option<String>"
epic = 3082

[names."release.ships-in-order"]
signature = "pub fn waits_to_ship<'a>(release: &Release, others: &'a [Release], selected: &dyn Fn(&ReleaseVersion) -> bool) -> Option<&'a Release>"
epic = 3082

[names."chair.number-box"]
no_signature = true
epic = 3082

[names."env.release-vars"]
signature = "pub const RELEASE_VAR: &str = \"ZAF_RELEASE\"; pub const RELEASE_LABEL_VAR: &str = \"ZAF_RELEASE_LABEL\";"
epic = 3083

[names."branch.of-number"]
signature = "pub fn integration_branch_of(branches: &BranchesSection, number: &ReleaseNumber) -> Option<BranchName>"
epic = 3080

[names."env.release-pattern"]
no_signature = true
epic = 3083

[names."cli.version-name"]
no_signature = true
epic = 3083

[names."phase.header-release"]
no_signature = true
epic = 3083

[names."policy.resolved-version"]
no_signature = true
epic = 3083

[names."release.new"]
signature = "pub enum NewRelease { Made(ReleaseVersion), There(ReleaseVersion) } pub fn new_release(root: &Path, manifest: &Manifest, releases: &Releases, at: SystemTime, random: [u8; 10]) -> io::Result<NewRelease>"
epic = 3084

[names."release.rename"]
signature = "pub enum RenameError { NoSuchRelease(String), Out, Label(LabelRefusal), Io(String) } pub fn rename(root: &Path, manifest: &Manifest, releases: &Releases, name: &str, label: &str) -> Result<Release, RenameError>"
epic = 3084

[names."release.suggested-label"]
signature = "pub enum Suggested { Given(Label), Kept(String), NotAsked } pub fn suggested_label(understanding: &str) -> Option<&str>; pub fn apply_suggested_label(root: &Path, manifest: &Manifest, releases: &Releases, key: &ReleaseVersion) -> Suggested"
epic = 3084

[names."release.verbs"]
no_signature = true
epic = 3084

[names."chair.new-release"]
no_signature = true
epic = 3084

[names."chair.rename"]
no_signature = true
epic = 3084

[names."release.to-label"]
signature = "pub struct ToLabel { pub number: ReleaseNumber, pub label: Label, pub made: SystemTime } pub enum ToLabelError { Refused(String), Board(String), Io(String) } pub fn to_label(composition: &Composition, request: &ToLabel, guard: &SignGuard) -> Result<ReleaseVersion, ToLabelError>"
epic = 3085

[names."records.release-pages"]
no_signature = true
epic = 3086

[names."cargo"]
no_signature = true
existing = "zaf/Cargo.toml"

[names."domain-root"]
no_signature = true
existing = "zaf/src/domain.rs"

[names."app-root"]
no_signature = true
existing = "zaf/src/app.rs"

[names."cli"]
no_signature = true
existing = "zaf/src/cli.rs"

[names."release-app"]
no_signature = true
existing = "zaf/src/app/release.rs"

[names."released"]
no_signature = true
existing = "zaf/src/app/release/released.rs"

[names."versions-app"]
no_signature = true
existing = "zaf/src/app/versions.rs"

[names."versions-archive"]
no_signature = true
existing = "zaf/src/app/versions/archive.rs"

[names."status-versions"]
no_signature = true
existing = "zaf/src/app/status/versions.rs"

[names."status-app"]
no_signature = true
existing = "zaf/src/app/status.rs"

[names."cli-status"]
no_signature = true
existing = "zaf/src/cli/status.rs"

[names."vcs-port"]
no_signature = true
existing = "zaf/src/ports/vcs.rs"

[names."git-adapter"]
no_signature = true
existing = "zaf/src/adapters/git.rs"

[names."jj-adapter"]
no_signature = true
existing = "zaf/src/adapters/jj.rs"

[names."vcs-fake"]
no_signature = true
existing = "zaf/src/fakes/vcs.rs"

[names."chair-keys-build"]
no_signature = true
existing = "zaf/src/cli/chair/build.rs"

[names."chair-machine"]
no_signature = true
existing = "zaf/src/cli/chair/build/machine.rs"

[names."chair-version-question"]
no_signature = true
existing = "zaf/src/cli/chair/version_question.rs"

[names."chair-palette"]
no_signature = true
existing = "zaf/src/cli/chair/palette.rs"

[names."chair-source"]
no_signature = true
existing = "zaf/src/cli/chair/source.rs"

[names."chair-inbox"]
no_signature = true
existing = "zaf/src/cli/chair/panes/inbox.rs"

[names."chair-modal"]
no_signature = true
existing = "zaf/src/cli/chair/modal.rs"

[names."chair-view"]
no_signature = true
existing = "zaf/src/app/chair/build.rs"

[names."chair-state"]
no_signature = true
existing = "zaf/src/app/chair.rs"

[names."epic-app"]
no_signature = true
existing = "zaf/src/app/epic.rs"

[names."cli-epic"]
no_signature = true
existing = "zaf/src/cli/epic.rs"

[names."actions-run"]
no_signature = true
existing = "zaf/src/app/actions/run.rs"

[names."slice-env"]
no_signature = true
existing = "zaf/src/app/actions/slice_env.rs"

[names."begin-app"]
no_signature = true
existing = "zaf/src/app/begin.rs"

[names."cli-begin"]
no_signature = true
existing = "zaf/src/cli/begin.rs"

[names."build-start"]
no_signature = true
existing = "zaf/src/app/build.rs"

[names."spawn-built"]
no_signature = true
existing = "zaf/src/app/spawn/built.rs"

[names."schedule-gather"]
no_signature = true
existing = "zaf/src/app/schedule/gather.rs"

[names."cli-spawn"]
no_signature = true
existing = "zaf/src/cli/spawn.rs"

[names."cli-scheduler"]
no_signature = true
existing = "zaf/src/cli/scheduler.rs"

[names."hub-tick"]
no_signature = true
existing = "zaf/src/app/hub/controls/tick.rs"

[names."hub-state"]
no_signature = true
existing = "zaf/src/app/hub/state.rs"

[names."bookkeeper-filing"]
no_signature = true
existing = "zaf/src/app/bookkeeper/filing.rs"

[names."cli-forge"]
no_signature = true
existing = "zaf/src/cli/forge.rs"

[names."broker"]
no_signature = true
existing = "zaf/src/app/broker.rs"

[names."mcp-policy"]
no_signature = true
existing = "zaf/src/domain/mcp.rs"

[names."cli-setup"]
no_signature = true
existing = "zaf/src/cli/setup.rs"

[names."understanding-action"]
no_signature = true
existing = "plugins/teams/actions/understanding"

[names."objectives-action"]
no_signature = true
existing = "plugins/teams/actions/objectives"

[names."design-action"]
no_signature = true
existing = "plugins/teams/actions/design"

[names."understanding-skill"]
no_signature = true
existing = "plugins/teams/skills/understanding/SKILL.md"

[names."objectives-skill"]
no_signature = true
existing = "plugins/teams/skills/objectives/SKILL.md"

[names."designer-agent"]
no_signature = true
existing = "plugins/teams/agents/designer.md"

[names."planning-agent"]
no_signature = true
existing = "plugins/teams/agents/planning.md"

[names."challenger-agent"]
no_signature = true
existing = "plugins/teams/agents/challenger.md"

[names."release-agent"]
no_signature = true
existing = "plugins/teams/agents/release.md"

[names."team-agent"]
no_signature = true
existing = "plugins/teams/agents/team.md"

[names."interface-page"]
no_signature = true
existing = "zaf/assets/interface.md"

[names."actions-page"]
no_signature = true
existing = "docs/zaf-actions.md"

[names."vocabulary-note"]
no_signature = true
existing = "zaf/memory/domain/vocabulary.md"

[names."chair-note"]
no_signature = true
existing = "zaf/memory/domain/chair.md"

[names."spawn-papers"]
no_signature = true
existing = "zaf/src/app/spawn/papers.rs"

[names."launch"]
no_signature = true
existing = "zaf/src/app/launch.rs"

[names."cli-brief"]
no_signature = true
existing = "zaf/src/cli/brief.rs"

[names."bookkeeper-launch"]
no_signature = true
existing = "zaf/src/app/bookkeeper/launch.rs"

[names."bookkeeper-rulings"]
no_signature = true
existing = "zaf/src/app/bookkeeper/rulings.rs"

[names."deliver"]
no_signature = true
existing = "zaf/src/app/deliver.rs"

[names."escalation-ticks"]
no_signature = true
existing = "zaf/src/app/spawn/escalations/ticks.rs"

[names."escalation-login"]
no_signature = true
existing = "zaf/src/app/spawn/escalations/login.rs"

[names."chair-facts"]
no_signature = true
existing = "zaf/src/app/chair/facts.rs"

[names."chair-look"]
no_signature = true
existing = "zaf/src/app/chair/look.rs"

[names."manifest-sections"]
no_signature = true
existing = "zaf/src/manifest/sections.rs"

[names."manifest-document"]
no_signature = true
existing = "zaf/src/manifest/document.rs"

[names."cli-do-action"]
no_signature = true
existing = "zaf/src/cli/do_action.rs"
```

## One-way doors

From the objectives, each decided:

- **The shape of stored data** (ID, label, number; the folder; the epic's release line; `versions.toml`): Q1; D1 to D5; I1 to I3.
- **`ZAF_VERSION` and `ZAF_RELEASE_DIR`:** Q2; D26; I4.
- **`zaf status --json`'s `versions`:** D15; I7, fields added, none removed.
- **The hub's `version`:** D31; I13, unchanged.
- **`{version}` in `[release] folder`, `[release] tag` and `[branches]`:** D3 (the key), D28 (the number).
- **The label as an input boundary:** Q3; D6; I8.

New doors this design opens:

- **`ZAF_RELEASE` and `ZAF_RELEASE_LABEL`** (I4), and **`zaf release`** with its four subcommands (I6): scripts may use them.
- **`{release}` in `[env]`, and `{version}` left unset without a number** (I14), and **`[versions."<name>"]` by any name** (I15): a manifest may use them.
- **`release.toml`** (I1) and **an Understanding's `Label:` line** (I11).
- **`cache/released/<key>` holds a time** (I10): an older zaf reads any file there as released, so it still works.

## Epics

| Id | Filed | Epic | Serves | Waits on |
|---|---|---|---|---|
| E1 | #3080 | A release has a key, a label and a number | O2, O3, O4 | nothing |
| E2 | #3081 | One order: released by date, then the rest by when they were made | O1 | E1 |
| E3 | #3082 | The number, asked when the last epic is signed | O2 | E1 |
| E4 | #3083 | The papers take the key, the build the number | O2 | E1 |
| E5 | #3084 | New Release, its suggested label, and renaming | O4 | E1, E2, E3, E6 |
| E6 | #3085 | The three releases not started become labels | O3 | E1 |
| E7 | #3086 | The records | every one | E2 to E6 |

A wait above is on a name another epic provides (its Needs, in its parts below), so a task waits only on the task that provides it, not on that whole epic.

<details>
<summary><b>Each epic's parts</b></summary>

**E1. A release has a key, a label and a number** (O2, O3, O4; Q1, Q3; D1 to D9, D28, #3080)

Provides `release.id`, `release.label`, `release.number`, `release.entity`, `release.file`, `release.list`, `release.resolve`, `branch.of-number`. Needs nothing. Writes `cargo`, `domain-root`, `app-root`, `release-app`.

1. *The ID (D2).* A UUIDv7 minted from a given time, with the `uuid` crate's `v7` feature; its time read back; a text that is not a v7 ID in lowercase is none; IDs made in the same millisecond go one millisecond apart.
   Done when: `release_id_reads_back_the_time_it_was_made`, `release_id_refuses_a_text_that_is_not_a_v7_id`, `release_id_refuses_uppercase` and `release_ids_made_in_one_millisecond_go_one_apart` pass.
2. *The label (Q3, D6).* Trimmed and put in NFC; 1 to 48 characters, each a letter, mark, digit, punctuation, symbol or the plain space; no control, format, line or paragraph separator, private-use, unassigned or invisible character; a letter first; unique ignoring case.
   Done when: `label_takes_printable_text_starting_with_a_letter`, `label_refuses_a_control_or_format_character`, `label_refuses_a_separator_private_use_or_unassigned_character`, `label_refuses_an_invisible_letter`, `label_typed_in_nfd_is_the_nfc_label`, `label_refuses_more_than_48_characters`, `label_refuses_a_first_character_that_is_not_a_letter` and `label_in_use_is_refused_ignoring_case` pass.
3. *The number (D7).* Exactly three numbers, with no pre-release or build part.
   Done when: `release_number_takes_three_numbers` and `release_number_refuses_a_suffix_or_two_numbers` pass.
4. *The folder and `release.toml` (Q1, D3, D4).* The folder is named by the key: an ID folder is a release, a folder starting with a digit reads as today, any other is none. The file is written whole; a field it does not know is skipped; a file that does not read makes its release unknown.
   Done when: `release_folder_named_by_an_id_is_a_release`, `release_folder_named_by_a_number_reads_as_today`, `folder_of_another_name_is_no_release`, `release_file_is_written_whole_and_read_back`, `release_file_skips_a_field_it_does_not_know` and `release_file_that_does_not_read_makes_its_release_unknown` pass.
5. *Finding a release by any name (D8).* A folder's key first, then a number given in a `release.toml`, then a tagged version no `release.toml` holds, then a label, ignoring case; one not found is refused by name.
   Done when: `resolve_finds_a_release_by_its_key`, `resolve_finds_a_release_by_its_given_number`, `resolve_prefers_a_given_number_to_a_tag_alone`, `resolve_finds_a_release_by_its_label_ignoring_case` and `resolve_refuses_a_name_no_release_has` pass.
6. *Shown as number and label (DL5, D9).* `0.6.7 Steadier build` once numbered, the label alone before, the number alone for a release numbered before labels, with the label its file gives when it has one.
   Done when: `release_shows_number_and_label_once_numbered`, `release_shows_its_label_alone_before_its_number`, `release_numbered_before_labels_shows_its_number` and `release_numbered_before_labels_shows_the_label_its_file_gives` pass.
7. *The branch from the number (D28).* `integration_branch_of` fills `[branches] integration` with the number, beside today's function, which E4 retires.
   Done when: `integration_branch_of_fills_the_number` passes.

**E2. One order: released by date, then the rest by when they were made** (O1; S1; objectives Q5, Q6; D8a, D10 to D16, #3081)

Provides `release.order`, `vcs.tag-time`, `released.time`, `release.current`, `chair.releases-box`, `status.releases`. Needs `release.entity`, `release.list`. Writes `vcs-port`, `git-adapter`, `jj-adapter`, `vcs-fake`, `released`, `release-app`, `versions-app`, `status-versions`, `status-app`, `cli-status`, `chair-keys-build`, `chair-source`, `chair-state`, `chair-palette`, `chair-modal`, `chair-look`.

1. *The order (D10, D11, D14).* The released ones by release date, then the ones not out by when they were made, a tie by key; a release numbered before labels and not out was made at its earliest signature, or with none at its oldest paper's file time; `ReleaseOrder` has one value, `ReleaseDate`.
   Done when: `released_releases_come_first_by_release_date`, `releases_not_out_follow_in_the_order_they_were_made`, `released_release_with_no_date_follows_the_dated_ones_by_number`, `release_numbered_before_labels_was_made_at_its_first_signature`, `release_numbered_before_labels_with_no_signature_was_made_at_its_oldest_paper` and `order_has_release_date_as_its_one_value` pass.
2. *The release date (D12, D13).* The committer time of the commit the tag points at, from git and from jj; in a project that tags none, the release pull request's merge time, kept in `cache/released/<key>` as a time; a file there with no time asks the forge again.
   Done when: `git_tag_time_is_the_committer_time_of_its_commit`, `jj_tag_time_is_the_committer_time_of_its_commit`, `untagged_release_date_is_its_pull_requests_merge`, `released_cache_keeps_the_time` and `released_cache_without_a_time_asks_the_forge_again` pass.
3. *`zaf status` (D15).* `versions` comes in the order, each with `id`, `label`, `number`, `folder`, `released_at` and `made_at`, nothing removed; `releases` gains `label` and its command names the key; one line lists every release in the order (Q4).
   Done when: `status_json_lists_versions_in_the_one_order`, `status_json_versions_carry_id_label_number_folder_and_dates`, `status_json_due_releases_carry_their_label` and `status_lists_every_release_in_the_one_order` pass.
4. *Releases, behind `V` (D15).* A box listing every release in the order, the released ones dim with their release date, its foot naming the folder of the one under the cursor; Enter makes an active one current and changes nothing on a released one; the archived switch, the epics pane and the build list follow the order, and the plain sorts go.
   Done when: `v_opens_releases_listing_every_release_in_order`, `releases_box_shows_released_ones_dim_with_their_date`, `releases_box_names_the_folder_under_the_cursor`, `releases_box_enter_makes_an_active_release_current`, `releases_box_enter_on_a_released_one_changes_nothing` and `chair_lists_follow_the_one_order` pass.
5. *The current release (D16).* Made current and kept as a key; with none, or one gone or archived, the first active one in the order; the palette says "Releases: pick the current one".
   Done when: `current_release_is_kept_as_its_key`, `current_release_falls_back_to_the_first_active_in_order` and `palette_says_releases_pick_the_current_one` pass.
6. *A shipped release is listed once (D8a).* A tag whose number a `release.toml` holds is that release, dated by it; its closed epics are read by its key.
   Done when: `released_labelled_release_is_listed_once` and `closed_epics_of_a_released_labelled_release_are_read_by_its_key` pass.

**E3. The number, asked when the last epic is signed** (O2; S2 to S4, S8 to S10; objectives Q1 to Q3; D17 to D24, #3082)

Provides `release.next-number`, `release.number-rule`, `release.give-number`, `release.start-check`, `release.ships-in-order`, `chair.number-box`. Needs `release.entity`, `release.number`, `release.file`, `release.list`, `release.resolve`, `branch.of-number`. Writes `release-app`, `epic-app`, `cli-epic`, `chair-version-question`, `chair-view`, `chair-state`, `chair-inbox`, `versions-app`, `spawn-built`, `cli-begin`, `cli-scheduler`.

1. *The number offered (D18).* The next patch after the highest number given so far, out or not: the folders', the `release.toml`s' and the tags'. A converted release's `was` is not one.
   Done when: `next_number_is_the_patch_after_the_highest_given`, `next_number_counts_numbers_out_or_not` and `next_number_skips_a_converted_releases_old_number` pass.
2. *The number refused (D19),* each with one sentence: not three numbers; not higher than every one given; its tag or integration branch existing; for a release that has one; for one not Selected; for one out or archived.
   Done when: `number_not_three_numbers_is_refused`, `number_not_higher_than_every_one_given_is_refused`, `number_whose_tag_or_branch_exists_is_refused`, `number_for_a_release_with_one_is_refused` and `number_for_a_release_not_selected_is_refused` pass.
3. *Given, every signature whole (D5, S10).* Only `release.toml` is written; giving it is the Engineer's, refused inside an instance.
   Done when: `giving_the_number_writes_only_the_release_file`, `every_epic_reads_signed_after_the_number_is_given` and `giving_the_number_is_refused_inside_an_instance` pass.
4. *Asked (DL3, D20, D21).* The number box comes up by itself once the chair signs a release's last epic, filled with the next number; dismissed, a line in Waiting on You asks for it; signing the last epic in a terminal says how to give it; given, no build starts by itself.
   Done when: `signing_the_last_epic_asks_the_number`, `number_box_is_filled_with_the_next_number`, `giving_the_number_starts_no_build`, `selected_release_without_a_number_waits_in_waiting_on_you` and `epic_sign_of_the_last_epic_says_how_to_give_the_number` pass.
5. *Nothing builds without a number (D22, D23).* The one start check refuses it, and the scheduler launches nothing of it; its Understanding, objectives and design run as before; an epic added later leaves the number as it is.
   Done when: `release_without_a_number_starts_no_work`, `scheduler_launches_nothing_for_a_release_without_a_number`, `release_without_a_number_still_runs_its_phases` and `epic_added_after_the_number_leaves_it` pass.
6. *Lower numbers ship first (S8, D24).* The build's end waits while a release with a lower number, Selected or numbered by the ask, is neither out nor archived, and says which; it opens the release once that one is out.
   Done when: `release_waits_to_ship_while_a_lower_numbered_one_is_not_out`, `release_ships_once_the_lower_one_is_out_or_archived` and `end_screen_says_which_release_it_waits_for` pass.

**E4. The papers take the key, the build the number** (O2; Q2; D25 to D31a, #3083)

Provides `env.release-vars`, `env.release-pattern`, `cli.version-name`, `phase.header-release`, `policy.resolved-version`. Needs `release.entity`, `release.number`, `release.list`, `release.resolve`, `branch.of-number`. Writes `actions-run`, `slice-env`, `begin-app`, `cli-begin`, `build-start`, `spawn-built`, `schedule-gather`, `release-app`, `versions-app`, `cli-spawn`, `cli-scheduler`, `cli-epic`, `cli-status`, `cli-forge`, `hub-tick`, `bookkeeper-filing`, `broker`, `mcp-policy`, `understanding-action`, `objectives-action`, `design-action`, `spawn-papers`, `launch`, `cli-brief`, `bookkeeper-launch`, `bookkeeper-rulings`, `deliver`, `escalation-ticks`, `escalation-login`, `chair-source`, `chair-facts`, `manifest-sections`, `manifest-document`, `cli-do-action`.

1. *The variables (Q2, D26).* `ZAF_VERSION` is the number, set only once there is one; `ZAF_RELEASE` is the key on every run for a release; `ZAF_RELEASE_LABEL` is the label; `ZAF_RELEASE_DIR` is the key's folder.
   Done when: `zaf_version_is_set_only_for_a_numbered_release`, `zaf_release_names_the_key_on_every_release_run`, `zaf_release_label_carries_the_label` and `zaf_release_dir_is_the_keys_folder` pass.
2. *Any name on the command line (D27).* Every `--version` takes a number, an ID or a label; `zaf epic file` writes the key on the epic's first line.
   Done when: `begin_takes_a_release_by_its_label`, `epic_file_by_label_writes_the_key_line`, `status_takes_a_release_by_its_id` and `spawn_takes_a_release_by_its_number_and_reads_its_keyed_epics` pass.
3. *The build's names from the number (D25, D28, D29).* The integration and task branches and the tag are made from the number, and a release with no number has none; the build's start runs with the number and the key's folder; `open_release` takes the number.
   Done when: `integration_branch_of_a_labelled_release_is_made_from_its_number`, `task_branch_of_a_labelled_release_is_made_from_its_number`, `labelled_release_with_no_number_has_no_integration_branch`, `labelled_release_is_out_when_its_numbers_tag_exists`, `build_start_runs_with_the_number_and_the_keys_folder` and `open_release_takes_the_number` pass.
4. *The phase header (D30).* The `understanding`, `objectives` and `design` actions name the release as shown, its key and its version or none, and file epics with the key.
   Done when: `phase_header_names_the_release_its_key_and_its_version` and `design_header_files_epics_with_the_key` pass.
5. *The hub, the Bookkeeper and the planning box (D31).* The hub's `version` stays a number and an unnumbered release is refused there; the Bookkeeper's filing, `zaf status` and `zaf forge` resolve `ZAF_VERSION`; the planning box's policy resolves the name a command gives before it compares it with its own, and its broker sets `ZAF_RELEASE`, and `ZAF_VERSION` only with a number.
   Done when: `hub_tick_takes_a_number_and_refuses_an_unnumbered_release`, `bookkeeper_filing_resolves_zaf_version_to_the_key`, `planning_policy_resolves_the_name_before_comparing`, `planning_policy_refuses_another_release_named_by_label` and `planning_box_broker_sets_zaf_release_and_no_version_without_a_number` pass.
6. *Two types, every path (D25, call 13).* The key and the number are two types, a bare text read only at the edge; the plan's `existing` paths, the papers placed each tick, the papers staged into a brief, the reads of a build's epics, the escalations and the isolated delivery each take the one they need; the old `integration_branch` goes.
   Done when: `labelled_release_plans_builds_and_opens_its_release_pr`, `labelled_release_vocabulary_reads_existing_paths_at_its_numbers_branch`, `papers_are_placed_only_for_a_numbered_release`, `brief_stages_the_papers_from_the_keys_folder`, `escalation_finds_the_epic_of_a_labelled_release_by_its_number` and `isolated_delivery_takes_the_number_for_its_branch_and_the_key_for_its_folder` pass.
7. *The manifest (D31a, call 14).* In `[env]`, `{version}` is the number and `{release}` the key; a value naming `{version}` is unset for a release with no number and the run goes on; `[versions."<name>"]` takes any of a release's names.
   Done when: `env_version_pattern_is_the_number_and_release_pattern_the_key`, `env_value_naming_version_is_unset_for_an_unnumbered_release` and `versions_table_takes_a_release_by_its_label` pass.

**E5. New Release, its suggested label, and renaming** (O4; S6, S7, S11; objectives Q4, Q8, Q9; D32 to D38, #3084)

Provides `release.new`, `release.rename`, `release.suggested-label`, `release.verbs`, `chair.new-release`, `chair.rename`. Needs `release.id`, `release.label`, `release.file`, `release.list`, `release.resolve`, `release.give-number`, `release.to-label`, `chair.releases-box`. Writes `cli`, `mcp-policy`, `broker`, `release-app`, `begin-app`, `cli-begin`, `chair-view`, `chair-state`, `chair-keys-build`, `chair-machine`, `chair-palette`, `chair-inbox`, `chair-modal`, `cli-setup`, `cli-scheduler`, `hub-state`, `understanding-action`.

1. *New Release (DL6, D32).* A folder named by a new ID, labelled "New Release"; while one is not out it is handed back and nothing is made; its Understanding is due.
   Done when: `release_new_makes_an_id_folder_labelled_new_release`, `release_new_hands_back_the_new_release_there` and `new_release_has_its_understanding_due` pass.
2. *In the chair (S11, D33).* Waiting on You ends with New Release, in the place of the Begin offer; Enter on it, or `N` anywhere, makes it and moves the cursor to its Understanding; Releases has no `+`.
   Done when: `waiting_on_you_ends_with_new_release`, `enter_on_new_release_moves_to_its_understanding`, `n_makes_a_new_release_from_anywhere` and `releases_has_no_new_number` pass.
3. *The suggested label (D34).* The `understanding` header asks for a `Label:` line; when you sign the Understanding at the session's end, a release still called "New Release" takes it if D6 does; declined, or with no line or one D6 refuses, it keeps "New Release", the status line says why, and the signature is asked as usual; a later Understanding leaves a given label.
   Done when: `understanding_header_asks_for_a_label_line`, `signing_the_understanding_gives_new_release_its_suggested_label`, `declined_understanding_leaves_new_release`, `suggested_label_in_use_leaves_new_release_and_says_why`, `missing_label_line_leaves_new_release_and_asks_the_signature` and `later_understanding_leaves_a_given_label` pass.
4. *Rename (DL7, D35).* `R` on a release's line in Waiting on You or in Releases, a building release included; a label in use, "New Release" or one D6 refuses is refused, and so is a release out; a Selected release's epics stay signed.
   Done when: `r_renames_a_release_from_waiting_on_you`, `r_renames_a_building_release_from_releases`, `rename_to_a_label_in_use_is_refused`, `rename_to_new_release_is_refused`, `rename_of_a_release_out_is_refused` and `renaming_a_selected_release_leaves_every_epic_signed` pass.
5. *The verb (D36).* `zaf release new`, `label`, `number` and `to-label`: the Engineer's, refused inside an instance, listed as the Engineer's in the tools' policy, and never brokered.
   Done when: `release_verbs_are_refused_inside_an_instance`, `release_tool_is_the_engineers_in_the_policy`, `release_verbs_are_never_brokered`, `release_label_renames_from_a_terminal`, `release_number_gives_the_number_from_a_terminal` and `release_to_label_runs_the_conversion` pass.
6. *A typed number starts nothing new (D37, D38).* `zaf begin` on a name no release has is refused, naming New Release; on a release that exists it is unchanged; setup's and the scheduler's end screens name New Release.
   Done when: `begin_with_a_name_no_release_has_names_new_release`, `begin_on_an_existing_release_is_unchanged`, `setup_end_names_new_release` and `scheduler_end_screen_names_new_release` pass.

**E6. The three releases not started become labels** (O3; S5; DL4; objectives Q6, Q7; D39 to D41, #3085)

Provides `release.to-label`. Needs `release.id`, `release.label`, `release.number`, `release.file`, `release.list`, `branch.of-number`. Writes `versions-archive`, `versions-app`.

1. *What it refuses (D39, step 1).* A release out, archived or Selected; one with a signed epic; one whose integration branch is on the remote.
   Done when: `to_label_refuses_a_released_release`, `to_label_refuses_an_archived_or_selected_release`, `to_label_refuses_a_release_with_a_signed_epic` and `to_label_refuses_a_release_whose_branch_is_on_the_remote` pass.
2. *The steps (D39, steps 2 to 5).* An ID minted at the time given; the folder moved to it, with `release.toml` holding the label and `was`; the `versions.toml` entry and the current release moved; each open epic's `Release:` line rewritten to the ID; the papers still signed, and each phase due kept.
   Done when: `to_label_mints_the_id_at_the_time_given`, `to_label_moves_the_folder_and_writes_the_label_and_was`, `to_label_moves_the_versions_entry_and_the_current_release`, `to_label_rewrites_each_open_epics_release_line` and `to_label_keeps_the_papers_signed_and_their_phase_due` pass.
3. *Run again, it finishes (D39).* Each step is done once; a run stopped halfway is finished by the next.
   Done when: `to_label_run_again_finishes_what_is_left` passes.
4. *The three (D41).* Three releases converted with the times By hand 3 gives, two of them at one time, get IDs that read in that order.
   Done when: `converted_releases_ids_read_in_their_made_order` passes.

**E7. The records** (every objective; D43, #3086)

Provides `records.release-pages`. Needs `release.verbs`, `env.release-vars`, `env.release-pattern`, `chair.releases-box`, `chair.new-release`, `chair.rename`, `chair.number-box`, `release.to-label`. Writes `actions-page`, `interface-page`, `designer-agent`, `planning-agent`, `challenger-agent`, `release-agent`, `team-agent`, `understanding-skill`, `objectives-skill`, `vocabulary-note`, `chair-note`.

1. *The actions page.* The `release` verb and its four subcommands, the variables, `release.toml`, `--version` taking any name, `{release}` in `[env]`, and the chair's `V`, `N` and `R`.
   Done when: `actions_page_names_the_release_verb_and_its_subcommands`, `actions_page_names_zaf_release_and_its_label`, `actions_page_describes_release_toml`, `actions_page_names_the_release_env_pattern` and `actions_page_names_the_chairs_release_keys` pass.
2. *The interface page and the agents.* `ZAF_VERSION` is the number and `ZAF_RELEASE` the key; an agent that files epics passes the key.
   Done when: `interface_page_says_zaf_version_is_the_number` and `every_agent_that_files_epics_names_the_release_key` pass.
3. *The skills.* The Understanding writes its `Label:` line; both skills write into `ZAF_RELEASE_DIR`, the release being `ZAF_RELEASE`.
   Done when: `understanding_skill_writes_a_label_line` and `skills_name_zaf_release` pass.
4. *zaf's notes.* The vocabulary names the key, the label, the number, Selected and the current release; the chair note names Releases, `N` and `R`.
   Done when: `vocabulary_note_names_selected_and_the_current_release` and `chair_note_names_releases_new_release_and_rename` pass.

</details>

## By hand

1. **While it is built,** ways does not change: 0.6.5 builds 0.6.6 and does not read `release.toml`, which goes with the papers.
2. **The checks before the release (objectives Q10),** with a pre-release 0.6.6:
   - **O2 and O4, in a throwaway project:** New Release, its Understanding, its label; a rename; its epics signed, the number asked as 0.x.y's next patch, given, the epics still signed; a rename of it, the epics still signed; a release with all epics signed and no number builds nothing.
   - **O1 and O3, on ways,** after step 3: Releases (`V`) lists 0.1.0 to 0.6.5 by release date, then zaf for work, Steadier build, Through the night, and 0.6.6 last until it is out; `zaf status` says the same. #3063 to #3067 show under Steadier build and #3068 to #3079 under Through the night, unsigned; zaf for work's design is due and its objectives read signed; the other two have their Understanding due.
3. **The conversion, on ways, by you** (D41), once the pre-release is installed:
   - `zaf release to-label 0.7.0 "zaf for work" --made 2026-11-17T00:00:00Z`
   - `zaf release to-label 0.6.61 "Steadier build" --made 2026-12-14T00:00:00Z`
   - `zaf release to-label 0.6.62 "Through the night" --made 2026-12-14T00:00:00Z`
4. **After that, stay on 0.6.6 or later on ways,** or take it back first (step 6): 0.6.5 would read the ID folders as versions (they start with a digit, `app/release.rs:429`).
5. **The papers of the three still say 0.6.61, 0.6.62 and 0.7.0 in their words.** Their next sessions write them anew; their designs name epics by number, which do not change.
6. **The way back (Q5),** only if the pre-release fails and ways must run 0.6.5 again. For each of the three, with zaf stopped: move `.teams/releases/<id>/` back to the number its `release.toml` gives as `was`, and delete that `release.toml`; put each of its epics' first line back to `Release: <was>` (they are unsigned, so nothing is lost); move its `versions.toml` entry back, if any; then install 0.6.5. Claude gives you this as a worksheet with the IDs filled in when it is needed.

<details>
<summary><b>Risks</b></summary>

- **Many places print a release:** one left on the key shows you an ID. D9 is one function, and E1 to E5's tests read the chair, `zaf begin`, `zaf status` and the scheduler's end screen.
- **Many places take a number from the build:** one left comparing a number with an epic's line finds no epics. D25 makes the key and the number two types, so the compiler names each, and E4's test `labelled_release_plans_builds_and_opens_its_release_pr` runs a labelled release from its plan to its release pull request.
- **The conversion runs on ways with the pre-release** (step 3), before 0.6.6 ships. What it writes is I1's shape, decided here; a change to I1 after that would need the conversion's data changed too. If the pre-release fails, By hand 6 takes it back (Q5).
- **The epics on the board name an ID** on their first line. Labels on the board are out of scope.
- **0.6.6 is built by 0.6.5:** none of this works on ways until 0.6.6 is installed.

</details>

<details>
<summary><b>Facts checked, and not checked</b></summary>

**Checked,** in zaf's code at `main` 00f679ce: every path and line cited above; that an epic's signature hashes its body (`domain/epic.rs:197-203`) and a paper's signature its text (`domain/document_signature.rs:87-92`); that the three forge adapters read a pull request's `merged_at`; that `integration_branch` fills `{version}` (`app/schedule/gather.rs:384-396`); that the planning box's policy compares the name a command gives (`domain/mcp.rs:576-600`); that papers are committed only at the build's start (`app/build.rs:1-13`).

**Checked elsewhere:**
- ways' `.zaf.toml`: `[release] tag = "zaf-v{version}"`, `[branches] integration = "feature/{version}"`.
- ways' tags `zaf-v0.6.0` to `zaf-v0.6.5` are commits with dates (`git for-each-ref`, 2026-12-17).
- No `feature/0.6.6`, `feature/0.6.61`, `feature/0.6.62` or `feature/0.7.0` on the remote (`git ls-remote`, 2026-12-17).
- `zaf status --json` lists 0.1.0 to 0.6.5 as archived by release and 0.6.6, 0.6.61, 0.6.62 and 0.7.0 as active.
- Forgejo's pull request carries `merged_at` (one GET on zuri/ways, 2026-12-17).
- The UUIDv7 layout, a 48-bit Unix time in milliseconds first, then version bits `0111` (RFC 9562 §5.7, read through [Hibernate's `UuidVersion7Strategy`](https://docs.hibernate.org/orm/7.0/javadocs/org/hibernate/id/uuid/UuidVersion7Strategy.html) and [the `uuid7` crate](https://docs.rs/crate/uuid7/1.8.0/source/README.md); [the RFC](https://www.rfc-editor.org/rfc/rfc9562) itself was not read).
- The `uuid` crate's `v7` feature: `Uuid::new_v7(Timestamp)`, `Timestamp::from_unix`, and `get_timestamp` to read the time back ([`uuid` 1.23 `src/v7.rs`](https://docs.rs/crate/uuid/1.23.3/source/src/v7.rs)).

**Not checked:**
- zaf's own tests, or any build: nothing was compiled or run.
- How jj reads the committer time of a tag's commit (D12's jj adapter), and whether jj keeps a change's author time from when it was first made (the reason D12 says committer time).
- Whether `uuid`'s builder takes random bytes as `mint_id`'s signature does (the challenge recalls `Builder::from_unix_timestamp_millis(millis, &[u8; 10])`, unchecked); the task may take them through another call of the crate.
- The Unicode classes D6 names (general categories, default-ignorable code points, NFC): from the Unicode standard by memory; the task picks a crate that gives them and its tests pin the cases D6 names.
- That GitHub's `mergedAt` is set on every merged release pull request (read by `gh pr view` today, `adapters/github/forge.rs:236-260`).

</details>

## Signed

zaf takes the signature when the Engineer ends this session.
