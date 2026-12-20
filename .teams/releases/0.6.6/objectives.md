---
signed: 2026-12-17T08:02:16Z
hash: 11fda8b21fa241fffb30725ee96e2854807bbb354c5edff36adfec8b77c93832
---
# Release 0.6.6 objectives: Labels before numbers

2026-12-17 · Interview: Claude with the Engineer · QA: a fresh `teams:designer` · **Draft until the Engineer signs it.**

<!-- Written by /teams:objectives from the Engineer's answers: their words, lightly edited, never invented.
     Objectives are outcomes (what changes for someone), not features; features go under In scope, each serving an objective.
     The design document builds on this file once it's signed: its goals trace to O1…, its non-goals carry Out over,
     and its Decisions and One-way doors take up what this file parks. -->

## Summary

0.6.6, **Labels before numbers**, is for the Engineer alone. It gives releases one order, so new ones stop landing between the old ones and the ones the Engineer suddenly wants.
There are four objectives, all musts, each checked in the chair: one order by release date (O1), a number the Engineer chooses when he signs all of a release's epics (O2), the three releases not started become labels (O3), and the Engineer creates and names releases from the chair (O4).
The constraint that bites hardest: nothing may break, yet zaf orders and makes versions by number in many places today (QA's C15 lists them). There is no deadline.
Questions for the Engineer: 10 (Q1 to Q10), from QA's 16 challenges, all answered on 2026-12-17 as recommended and applied. None open.

## Why this release

For the Engineer alone.

**The problem:** releases have no single order, and "new releases keep being put between the previous ones and the ones I suddenly want".

**The aim:** "so releases have one order".

**Why now:** it keeps happening.

## Objectives

| # | Objective (an outcome) | Achieved when (a check the Engineer could run by hand) | Priority | Serves |
|---|---|---|---|---|
| O1 | Releases have one order | In the chair, released versions show too, listed by release date, and the releases not out yet come after them, in the order they were made: zaf for work, Steadier build, Through the night (Q6). `zaf status` lists them in the same order (Q5) | must | DL1 |
| O2 | A release gets its number when I sign all its epics, and I choose it | In the chair, a release with unsigned epics shows only its label. When I sign its last epic, the chair asks me for the number, filled in with the next small step after the highest number given so far, out or not (with 0.6.6 given, 0.6.7); a number not higher than every one given, or not three numbers, is refused (Q2). Once I confirm, it shows number and label together, and every epic of the release still reads signed (Q7). A release whose epics are all signed but which has no number yet waits in Waiting on You, asking for it, and nothing of it builds (Q3) | must | DL2, DL3, DL5 |
| O3 | The releases not started yet are labels | In the chair, Steadier build, Through the night and zaf for work show their labels and no number. #3063 to #3067 still show under Steadier build and #3068 to #3079 under Through the night, unsigned as before; each release keeps the phase it had due, and zaf for work's objectives still read signed (Q7) | must | DL4 |
| O4 | I create and name releases from the chair | In the chair, I tap "New Release" and an empty "New Release" appears; tapping again opens the same one (Q8). I open it, its Understanding suggests a label, and when it exits the release carries that label. I rename it in Waiting on You, and the new label shows; a label already in use is refused (Q8). Renaming a Selected release leaves every epic of it reading signed (Q7, Q9) | must | DL6, DL7 |

The Engineer grouped the Deliverables by Claude's proposal ("group them as you see fit"; "Grouping is fine"). All four are musts, so none is cut first. Every check runs in the chair, and O1's also in `zaf status`.

**When the checks run (Q10):** O2 and O4 on a pre-release 0.6.6 in a throwaway project, O1 and O3 on ways; 0.6.6 ships once they pass.

**Selected**, in this file, means the moment the Engineer has signed all of a release's epics so it can start working (DL2). It is not the version picked as current in the chair, which 0.6.5 also called "selected" (QA C16); the design names that one differently.

## In scope

| # | What | Serves |
|---|---|---|
| S1 | Releases are ordered by release date, not by name; releases not out yet come after, in the order they were made (DL1). "Made" is when a release's first paper was written, a tie in the order its papers give (Q6). Every list of releases zaf gives follows this order: the chair, its archived versions and `zaf status`; the chair shows the released versions too (Q5) | O1 |
| S2 | A release is identified by its label, and gets its number only when it is Selected: when the Engineer taps sign on all the epics it holds so it can start working (DL2) | O2 |
| S3 | When all the epics are signed, the Engineer is asked for the number, filled in with the next small step after the highest number given so far, out or not; a number not higher than every one given, or not three numbers, is refused (DL3, Q2) | O2 |
| S4 | Once a release has its number, number and label show together (DL5) | O2 |
| S5 | The releases that had numbers but have not started building go back to being labels: Steadier build, Through the night and zaf for work (DL4), keeping their epics, signatures and due phases (Q7) | O3 |
| S6 | A button makes an empty "New Release"; its Understanding suggests a label, and on exit zaf gives the release that label (DL6). While a "New Release" exists, the button opens it (Q8) | O4 |
| S7 | The Engineer renames a release in Waiting on You (DL7): any release not out yet, Selected ones included; a label already in use is refused (Q8, Q9) | O4 |
| S8 | A release ships only once every Selected release with a lower number is out or archived, so number order and release-date order never disagree (Q1) | O1 |
| S9 | A release whose epics are all signed but which has no number waits in Waiting on You, asking for it; nothing of it builds until it has one (Q3) | O2 |
| S10 | Giving the number or a new label leaves every epic's signature whole (Q7) | O2, O4 |
| S11 | New Release replaces the chair's "Begin" offer and `V`'s `+`; `zaf begin` keeps working on a release that exists and refuses to make a new numbered one, naming New Release (Q4) | O4 |

"Basically just what I asked for in the deliverables." S8 to S11 came from QA, answered by the Engineer (Q1 to Q10, "As recommended").

## Out of scope

| What | Why it's out | Later (a release, or never) |
|---|---|---|
| Labels for the releases already out (0.1.0 to 0.6.5) | "It is fine that they have no labels" | never |
| Another order on request, such as by creation | "For now, only Release Date"; the design leaves room for it, nothing more | later, no release named |
| Free names such as 0.6.6a or pre-alphav0.6.6 | labels replaced them: "The in between makes no sense anymore when I have the numbers" | never |
| A view of labels on the board for the Engineer (an epic on the board still names its release; how is the design's) | the chair is where the Engineer checks ("board out") | no release named |
| Changing a number once given, or a Selected release going back to a label only | "number fixed once given" | never |
| An epic added after the number is given changing the number | the number is fixed once given (Q3) | never |
| `zaf update` and `[requires]` following release date | they keep number order, and S8 keeps the two orders agreeing (Q1, Q5) | never |

Every Deliverable of this release (DL1 to DL7) is served by an objective.

## Constraints

- **Nothing may break** ("Nothing may break"): the releases already out, `zaf update` and every other part of zaf work as they do today. The one thing that gives: the ways to start a release by typing its number, which New Release replaces (Q4, S11).
- **This release keeps its number:** 0.6.6 was given before labels existed and is built by 0.6.5, so it is the one exception to DL2; once out it shows "0.6.6 Labels before numbers" (Q2).
- **No deadline** ("no deadline").

## Assumptions and risks

- **Assumption:** zaf can tell the release date of every version already out, 0.1.0 to 0.6.5. QA (C14): it holds for ways, whose tags are dated by the commit they point at, but zaf reads no tag date today.
- **Assumption, unverified:** zaf can tell the release date in a project that tags no release. QA (C14): there a version counts as released when its pull request merges, and zaf keeps no date for it.
- **Risk:** zaf orders and makes versions by number in many places today (QA C15 lists them); one left on the old order breaks "Nothing may break".
- **Risk:** an epic's signature covers its whole body, and the body's first line names its release (QA C2). Writing the number or a new label into it would void the signatures that made the release Selected.

## One-way doors seen

- **The shape of stored data:** a release gains an ID, a label and a number given once and never changed. Every place that keeps a release holds it: its papers and folder, the release line of each epic on the board (QA C2), and `versions.toml`, which is keyed by version today.
- **Published contracts:** zaf names a release by its version today (this session ran as "Version: 0.6.6"), and a release with no number has to be named another way. The contracts QA named (C12): the variables `ZAF_VERSION` and `ZAF_RELEASE_DIR`, the `versions` list of `zaf status --json`, the `version` field of the hub's `POST /api/tick` and `/api/watch`, and the `{version}` placeholder in every project's release folder, release tag and integration branch.
- **An input boundary:** a label is text a model suggests (DL6), and it may reach folder and branch names and the terminal (QA C12).

## Questions for the design

- How a release's ID, label and number are kept. The Understanding notes the ID carries the time it was made ("UUIDv7").
- How a release with only a label goes through its Understanding, objectives and design, and how its papers and epics are named before it has a number.
- How an epic names its release, so that giving the number or a new label leaves its signature whole (QA C2).
- How the epics already filed under 0.6.61 and 0.6.62 follow their releases once those are labels.
- Where zaf finds the release date of the versions already out, and in a project that tags no release (the Assumptions).
- Where the design leaves room for another order on request, such as by creation, without building it.
- How zaf's own release gets a plain number for its build once it is Selected.
- Which characters a label may hold (QA C12).
- Which chair list shows the order (QA C7), and how setup starts a project's first release (QA C6).
- The name for the version picked as current in the chair, now that "Selected" means signed (QA C16).

## Questions for the Engineer

**Q1. When two Selected releases are both not out yet, may the one with the higher number ship first?** If it may, `zaf update` never offers the lower one, since it only offers numbers above the one installed (QA C3).
**Claude's answer (2026-12-17; the Engineer adjusts):** No. A release ships only once every Selected release with a lower number is out or archived, so number order and release-date order never disagree. Open/closed decides it: `zaf update` and `[requires]`, which read numbers, stay as they are, and the one rule sits at the release step. That keeps "Nothing may break".
**Engineer:** As recommended (2026-12-17).

**Q2. Which number does the ask offer, and which does it refuse?** "The newest number" is unclear when two Selected releases are not out yet, and this release already holds 0.6.6 (QA C4).
**Claude's answer (2026-12-17; the Engineer adjusts):** It offers the next small step after the highest number given so far, out or not (0.6.6 is given, so 0.6.7), so two releases are never offered the same number. It refuses a number that is not higher than every number given so far, and one that is not three numbers (x.y.z), since zaf's own build needs a plain version. This release keeps 0.6.6, given before labels existed, as the one exception to DL2. No principle decides this; "Nothing may break" does.
**Engineer:** As recommended (2026-12-17).

**Q3. What happens when all of a release's epics are signed but it has no number yet?** For example, the last epic was signed in a terminal, where there is no chair to ask, or the ask was dismissed (QA C5).
**Claude's answer (2026-12-17; the Engineer adjusts):** The release waits in Waiting on You, asking for its number, and nothing of it builds until it has one. An epic added after the number is given changes nothing about the number. No principle decides this.
**Engineer:** As recommended (2026-12-17).

**Q4. Do the ways that start a release by typing its number go?** Today these are the chair's "Begin <next>" offer, `V`'s `+` (a new number), `zaf begin --version` and setup. DL2 says a number comes only at Selection, and "Nothing may break" keeps all of them (QA C6).
**Claude's answer (2026-12-17; the Engineer adjusts):** Yes. New Release replaces the Begin offer and `V`'s `+`. `zaf begin` keeps working on a release that exists, and refuses to make a new numbered one, naming New Release. The Constraint gains this as the one thing that gives. Single responsibility decides it: numbers come from one place, the ask at Selection, so the order has one source.
**Engineer:** As recommended (2026-12-17).

**Q5. Where does the order hold?** The chair lists no released versions today, and the Understanding says "every place that lists releases uses the same order" (QA C7).
**Claude's answer (2026-12-17; the Engineer adjusts):** Every list of releases zaf gives follows it: the chair, its archived versions and `zaf status`. The chair shows the released versions too, so O1's check runs there; which list is the design's. Only `zaf update` and `[requires]` keep number order, and Q1 keeps the two orders agreeing. No principle decides this; the Understanding's words do.
**Engineer:** As recommended (2026-12-17).

**Q6. "In the order they were made": made when, for the three releases that become labels?** All three were numbered before IDs existed, and Steadier build and Through the night were split at the same moment (QA C8).
**Claude's answer (2026-12-17; the Engineer adjusts):** When the release's first paper was written, with a tie in the order its papers give. The releases not out then read: zaf for work, Steadier build, Through the night. O1's check names that order. No principle decides this.
**Engineer:** As recommended (2026-12-17).

**Q7. Should the checks prove that nothing already filed is lost?** Today an epic's signature covers its whole body, which names its release. The three releases hold epics #3063 to #3079, unsigned, and zaf for work's objectives are signed (QA C2, C9).
**Claude's answer (2026-12-17; the Engineer adjusts):** Yes. O2's check adds "after I confirm the number, every epic of the release still reads signed", and O4's adds the same after renaming a Selected release. O3's check adds that #3063 to #3067 still show under Steadier build and #3068 to #3079 under Through the night, unsigned as before, that each release keeps the phase it had due, and that zaf for work's objectives still read signed. "Nothing may break" decides it.
**Engineer:** As recommended (2026-12-17).

**Q8. May two releases have the same label?** Two taps on the button would make two "New Release"s (QA C10).
**Claude's answer (2026-12-17; the Engineer adjusts):** No, labels are unique. While a "New Release" exists, the button opens it, and a rename to a label already in use is refused. That keeps DL2's "identified by its label" true. No principle decides this; DL2's words do.
**Engineer:** As recommended (2026-12-17).

**Q9. Which releases can you rename?** Waiting on You holds a release only while something waits on you, so a release that is building has no line there (QA C11).
**Claude's answer (2026-12-17; the Engineer adjusts):** Every release not out yet, Selected ones included, as the Understanding says ("whenever the Engineer likes"). How a building release reaches the rename is the design's. No principle decides this.
**Engineer:** As recommended (2026-12-17).

**Q10. Where do the checks run?** The number O2's check gives is fixed for good, and O4's check makes a real release (QA C13).
**Claude's answer (2026-12-17; the Engineer adjusts):** As in 0.6.5: O2 and O4 on a pre-release 0.6.6 in a throwaway project, O1 and O3 on ways, and 0.6.6 ships once they pass. No principle decides this.
**Engineer:** As recommended (2026-12-17).

## QA challenges

*From a fresh `teams:designer`, 2026-12-17. Nothing was changed. Code was read at main@origin 00f679ce (0.6.5), not run. The board was read only through `zaf status --json` and four GETs to the Forgejo API. `:NN` is a line of 0.6.6/objectives.md as QA read it (before the resolutions) unless another file is named.*

**Passes:** every In scope line serves an objective, every objective has a scope line, and DL1 to DL7 are all served (:31-48). No objective or check settles a how. UUIDv7 is listed under Questions for the design (:81), which is the right place for it.

**C1. O2's word "starts" changes DL2's moment.** O2 says a release "gets its number when it starts" (:32, and :13 "a number chosen when a release starts"). O4 uses "start" for the New Release button: "I start and name releases from the chair" (:34). Read together, O2 says the number comes when the release is made, and that is the path the Understanding turned down (understanding.md:36). DL2 puts the moment at "when I tap sign on all the epics it holds" (understanding.md:47). Proposal: O2's outcome uses DL2's moment ("when I sign all its epics"), and O4 says "create" instead of "start". Why: the planner reads the outcome, and as written the two outcomes disagree.

**C2. Giving the number, or renaming, can void the signatures that made the release Selected.** An epic names its release on its body's first line, `Release: <version>` (zaf/src/domain/epic.rs:79-97). Its signature is a hash of the whole body (:197-203) and holds only while the hash still matches (:406-410). The framework page says the same: "an edit to its body voids" the signature (docs/zuri-ai-framework.md:23). On the board, #3063 and #3067 open with `Release: 0.6.61`, and #3068 and #3079 open with `Release: 0.6.62`. If the number (DL2) or a new label (DL7) is written into that line, every signature taken by the last sign is void, and the release is no longer "all signed". Proposal:
- Add a Risk line.
- Name the epic's release line under "The shape of stored data" (:76).
- Add to O2's check "after I confirm the number, every epic of the release still reads signed", and to O4's check the same after renaming a Selected release.
- How an epic names its release goes to Questions for the design.

Note also that "Labels shown on the board" being out of scope (:59) cannot keep the release's name off the board, because the board is where an epic names its release.

**C3. Two Selected releases that ship out of number order break `zaf update`.** Numbers are given at Selection (DL2), but the order is by release date (DL1). `zaf update` takes the highest number (zaf/src/app/update.rs:44-51) and lists only numbers above the running one (:55-65). zaf's own numbers stay semver, because the release action refuses unless Cargo.toml is at the release's number (docs/zaf-actions.md:345). So if Through the night gets 0.6.8 and ships before Steadier build gets 0.6.7, update never offers 0.6.7. That breaks the Constraint, which names `zaf update` (:66). Proposal, a question for the Engineer:
- (a) **(Recommended)** A release ships only once every Selected release with a lower number is out or archived, so number order and release-date order never disagree.
- (b) Only one release may be Selected and not yet out at a time.
- (c) Allow it, and `zaf update` follows release date. This breaks `[requires]` checks, which compare numbers (zaf/src/manifest/requirement.rs:21-56).

Claude's answer: (a). Open/closed decides it: update and `[requires]` keep reading numbers unchanged, and the one rule sits at the release step.

**C4. O2's example cannot come out as written, and "newest number" is ambiguous.** This release already holds 0.6.6. It has the folder `.teams/releases/0.6.6`, `zaf status --json` lists 0.6.6 as active with objectives due, and this session runs as 0.6.6. So the first Selection after it should offer 0.6.7, not "0.6.5 gives 0.6.6" (:32). If "newest" meant newest released, two Selected releases not yet out would both be offered the same number. Today's `next_version` gives the minor after the highest tag or folder (zaf/src/app/release.rs:679-697), so it answers 0.8.0 now. Proposal:
- O2 says "the next small step after the highest number given so far, out or not", and its example becomes "with 0.6.6 given, 0.6.7".
- O2 adds the refused cases: a number already given or tagged, and one that is not three numbers.
- The Constraints say this release is the one exception to DL2: it keeps the number it got ahead, because 0.6.5 builds it, and once out it shows "0.6.6 Labels before numbers" (DL5).

**C5. The number ask has edges no check covers.**
- The last epic signed in a terminal: 0.6.5 kept `zaf epic sign` one by one there (0.6.5/design.md:130), and a terminal has no chair to ask.
- The ask dismissed: a dismissed question does not come up again until the chair reopens (0.6.5/design.md:419).
- An epic added after Selection: 0.6.5 O8 says it "is signed alone".

A build cannot run without a number: the build's end refuses a text that is not a version (zaf/src/app/spawn/built.rs:62), and the branch is `feature/{version}`. Proposal: O2's check says a Selected release with no number waits in Waiting on You until it gets one, and nothing builds before that. The Out of scope line (:60) says outright that an epic added later changes nothing.

**C6. Today's number-first ways in contradict DL2, and the Constraint forbids removing them.** Today a release begins by its number in four places:
- the chair's "Begin <next>" offer (zaf/src/app/chair/build.rs:146-167);
- `V` with `+`, "a new number" (zaf/src/cli/chair/build.rs:566-567, :803), which makes the folder (zaf/src/cli/chair/build/machine.rs:194-200; release.rs:632-677);
- `zaf begin --version <v>`;
- setup (zaf/src/cli/setup.rs:423).

0.6.5 signed `V` "takes a new number typed" (0.6.5/design.md:357). "Every other part of zaf work as they do today" (:66) keeps these paths, and DL2 removes them. Proposal, a question for the Engineer:
- (a) **(Recommended)** New Release replaces the Begin offer and `V`'s `+`. `zaf begin` keeps working on a release that already exists and refuses to make a numbered one, naming New Release. The Constraint says this is what gives.
- (b) Keep both ways in.

Claude's answer: (a). Single responsibility decides it: numbers come from one place, Selection, so the order has one source.

**C7. O1's check has no place in the chair, and it narrows DL1.** The Understanding says "every place that lists releases uses the same order" (understanding.md:27), but every check runs in the chair only (:36). The chair lists no released versions today:
- `V` lists active ones only (zaf/src/cli/chair/build.rs:566-578; zaf/src/app/versions.rs:202-211).
- Released versions are archived and show only as closed epics behind `h` (0.6.5 D30).
- Versions out with no folder and no epic (0.1.0 to 0.4.3, and 0.5.4) appear only in `zaf status --json`, which sorts them as plain text (zaf/src/app/status/versions.rs:25, :36).
- The current version falls back to "the lowest active one" (zaf/src/app/versions.rs:189-199).

Proposal: the check names which chair list shows the order. If that is a how, it goes to Questions for the design. The check also covers `zaf status --json`'s `versions` (a published contract, 0.6.5 I2) and the current-version fallback. What keeps number order (zaf's own update, see C3; the browser page, kept out in 0.6.5) goes under Out of scope.

**C8. The order of the releases not yet out is undefined for the three that become labels.** "In the order they were made" (:31) needs a time:
- zaf for work's first paper is from 2026-11-17 (0.7.0/objectives.md:1-7).
- Steadier build and Through the night were split at the same moment from 0.6.6's papers of 2026-12-14/15 (0.6.61/objectives.md:3; 0.6.62/objectives.md:3).
- This release's Understanding is from 2026-12-16.

If "made" means the ID's time, and the IDs are made at conversion, the order is whatever order the conversion runs in. Proposal, ask the Engineer:
- (a) **(Recommended)** "Made" is when a release's first paper was written, and a tie goes in the order the Engineer gives at conversion (Steadier build first, as its papers say: 0.6.62/objectives.md:14). O1's check then states the expected order: zaf for work, Steadier build, Through the night, Labels before numbers.
- (b) The order of conversion.

No principle decides this.

**C9. O3's check passes even if the work already filed is lost.** O3 checks labels only (:33). Epics #3063 to #3079 exist and are unsigned (`zaf status --json`). zaf for work's objectives are signed (0.7.0/objectives.md:1-4), and its design is due. Proposal: O3's check adds:
- #3063 to #3067 still show under Steadier build, and #3068 to #3079 under Through the night, still unsigned;
- each release keeps the phase due it had: design for zaf for work, Understanding for the other two;
- zaf for work's objectives still read signed.

Why: "Nothing may break" (:66).

**C10. DL2 says a release is "identified by its label", but DL6 calls every new one "New Release".** Two taps make two releases with the same label (understanding.md:47, :51). The Understanding also says "its name is only a label" and the ID identifies it (:27, :39). Proposal, ask the Engineer:
- (a) **(Recommended)** Labels are unique. While a "New Release" exists, the button opens it, and a rename to a label already in use is refused. This keeps DL2's and DL6's words true.
- (b) Labels may repeat; the ID tells them apart in the chair.

No principle decides this.

**C11. O4 does not say which releases can be renamed.** A release shows in Waiting on You only while something waits on the Engineer: a due phase, or the Begin offer (zaf/src/app/chair/build.rs:146-167). A Selected release that is building has no line there. Yet the Understanding says "renamed whenever the Engineer likes" (understanding.md:39), and O4's check renames only a fresh release (:34). Proposal: O4 says which releases can be renamed (every one not out, Selected ones included?) and where the Engineer renames one that is building. Ask if the answer is not already the Engineer's.

**C12. Several one-way doors are not named.** The file names two doors generically (:76-77). These are missing:
- the environment variables `ZAF_VERSION` and `ZAF_RELEASE_DIR` (zaf/src/app/actions/slice_env.rs:28, zaf/src/app/actions/run.rs:452; docs/zuri-ai-framework.md:258);
- the `versions` list of `zaf status --json` (0.6.5 I2);
- the `version` field of the hub's `POST /api/tick` and `/api/watch` (docs/zaf-actions.md:184, :186);
- the `{version}` placeholder in every project's `[release] folder`, `[release] tag` and `[branches] integration`. A folder whose name does not start with a digit is no release today (zaf/src/app/release.rs:426-431).
- `versions.toml`, keyed by version (0.6.5 I1; release.rs:438-504);
- the epic's release line (C2).

There is also an input boundary: the label is text a model suggests (DL6), and if it is used as a key it reaches folder names, branch names and the terminal. Today a release name with control characters is refused (epic.rs:88-92), and so is a file name that is not safe (zaf/src/app/release/released.rs:13-21). Proposal: list these doors by name. The characters a label may hold go to Questions for the design.

**C13. The file does not say when or where the checks run, and O2's check is permanent.** O2's check gives a number that is "fixed once given" (:60). Run on ways, it Selects a real release. O4's check makes a real release and runs an Understanding interview, and O3's check can only run on ways. 0.6.5 settled this as its Q7 (0.6.5/objectives.md:46). Proposal, ask the Engineer:
- (a) **(Recommended)** As in 0.6.5: a pre-release 0.6.6 in a throwaway project for O2 and O4, and ways for O1 and O3. 0.6.6 waits for those.
- (b) O2's check is the real Selection of Steadier build on ways.

**C14. The Assumption holds for ways, with gaps.** The data is there for ways:
- Tags `zaf-v0.5.0` to `zaf-v0.6.5` are on origin (`git ls-remote`, 12 tags), and older tags go back to `zaf-v0.1.0` locally.
- From 0.3.0 on, the tags are lightweight, so the date is the tagged commit's. For example, `zaf-v0.6.5` points at 00f679ce, dated 2026-12-16 12:58:41 -0800. The release action makes that commit and tags it in one run (docs/zaf-actions.md:345).

The gaps:
- zaf reads no tag date today: the version-control port has `has_tag` and `tags` only (zaf/src/ports/vcs.rs:128, :136).
- A project with no `[release] tag` (every one but ways, 0.6.5/design.md:165) counts a version as released when its pull request merges. zaf keeps only the word "released" (zaf/src/app/release/released.rs:28-39), and the forge's answer holds a number and a link, no time (zaf/src/ports/forge.rs:105-110). There the release date is kept nowhere. Whether each forge gives a merge time is unverified.
- The versions out run from 0.1.0, not 0.5.0: `zaf status --json` lists 0.1.0 to 0.4.3 and 0.5.4 as archived by release.

Proposal: widen the Assumption and the Out of scope range (:56) to every version out (0.1.0 to 0.6.5), and add an Assumption line for projects with no tag.

**C15. The Risk's list, checked against the code.** Confirmed or corrected:
- `newest`, zaf/src/app/update.rs:44: the highest number. `skipped` (:55) also orders by number. (`newest` in zaf/src/app/chair/pending.rs:84 has nothing to do with versions.)
- `release_versions`, release.rs:405: orders by `version_key` (:434, :540), and drops any folder whose name does not start with a digit (:429).
- `version_order`, versions.rs:214: used for `V`'s list (:209) and the build list (zaf/src/cli/chair/build.rs:595).
- `select_version`, release.rs:640, orders nothing: it refuses a text that is not a full version (:648) and makes the folder by number.
- `open_release` orders nothing: it refuses a text that is not a version at the build's end (zaf/src/app/spawn/built.rs:62).

Not named in earlier notes:
- `next_version` (release.rs:686), which `zaf begin`, setup, the scheduler's end screen, the hub and the chair's Begin offer use (zaf/src/cli/begin.rs:558, zaf/src/cli/setup.rs:423, zaf/src/cli/scheduler.rs:541, zaf/src/app/hub/state.rs:879);
- the current-version fallback (versions.rs:189-199);
- `zaf status --json`'s plain text sort (zaf/src/app/status/versions.rs:36);
- the chair's plain text sorts (zaf/src/cli/chair/source.rs:169, :249).

Proposal: name these places in the Risk line, so the design has to answer for each one.

**C16. "Selected" collides with "selected" in 0.6.5.** In 0.6.5, "the current one is the one the Engineer selected last" (0.6.5/objectives.md:32). The code uses the same word: `select_current` and the `current-version` file (versions.rs:184-232), and `select_version` (release.rs:632). Proposal: keep the Engineer's word, and add one line saying that here "Selected" means all of a release's epics are signed. Then the design's vocabulary gives the chair's pick another name.

## QA resolutions

1. **C1, resolved:** O2's outcome now names DL2's moment ("when I sign all its epics"), O4 says "create", and the Summary follows. The meaning is the Engineer's DL2.
2. **C2, resolved in part:** a Risk line, the epic's release line under One-way doors, how an epic names its release under Questions for the design, and the board's Out of scope row worded so it does not claim to keep the release's name off the board. The added checks are routed: Q7.
3. **C3, routed:** Q1.
4. **C4, resolved in part:** O2's example now reads "with 0.6.6 given, 0.6.7", since this release holds 0.6.6. Which number is offered and refused, and this release as the exception, are routed: Q2.
5. **C5, routed:** Q3.
6. **C6, routed:** Q4. How setup starts a project's first release goes to Questions for the design.
7. **C7, routed:** Q5. Which chair list shows the order goes to Questions for the design.
8. **C8, routed:** Q6.
9. **C9, routed:** Q7, with C2's checks.
10. **C10, routed:** Q8.
11. **C11, routed:** Q9.
12. **C12, resolved:** the doors are listed by name under One-way doors seen, with the label as an input boundary; the characters a label may hold go to Questions for the design.
13. **C13, routed:** Q10.
14. **C14, resolved:** the Assumption and the Out of scope range now read 0.1.0 to 0.6.5, the same meaning ("the releases already out") with the full range; a second Assumption, unverified, covers projects that tag no release; where zaf finds the date is under Questions for the design.
15. **C15, resolved:** the Risk line points to C15's list, so the design answers for each place.
16. **C16, resolved:** one line under Objectives says what Selected means here; naming the chair's current pick goes to Questions for the design.

## Signed

2026-12-17 · The Engineer answered Q1 to Q10 "As recommended". zaf takes the signature when this session ends.
