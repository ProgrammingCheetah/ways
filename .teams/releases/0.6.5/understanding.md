---
signed: 2026-12-14T20:09:36Z
hash: dc35aaec75475607dedeb20aaf818ff447517630210c93b7637097b92a3ac3c6
---
# Release 0.6.5 understanding: "a release to fix a bunch of stuff"

2026-12-14 · Interview: Claude with the Engineer · **Draft until the Engineer signs it.**

<!-- Written by /teams:understanding from an open interview: the Engineer's words, played back and corrected, never invented.
     The objectives build on this file once it is signed: each objective names the Deliverables it serves.
     zaf reads the Deliverables section. Each Deliverable is one line in the shape below; ids are never reused or
     renumbered, and a dropped one keeps its line, marked (dropped). No technology, file names, checks or priorities
     there, and nothing in backticks. -->

## What I understood

0.6.5 is a fix release. The rounds, pencilled in for it since 0.6.3, wait until a later version.

**The chair opens on one project, and opens fast.** Today the chair has a tab for other projects where zaf is present. "I think it tries loading everything, which sometimes leads to slow loading times." The Engineer wants zaf to care only about the folder it was opened in, and to load no other. The trouble is in the chair; the hub page in the browser was not named as a problem. Dropping the tabs may not cure the slowness alone (one project's own board is slow to read, and the chair sometimes opens with every section empty and no reason given), so both are fixed here too: "We may add those right now, since it's a fix round and I want zaf to open faster."

**The version decides what shows, not the epic.** "Versions are archived or active as phases. Understanding, objectives and design are subphases of active. Only active versions are the ones shown in Epics, which means even completed epics are shown if their version is active, unless the toggle for showing a single version is set. This moves the responsibility to be shown from epics to the version." Archived ones need a toggle to be shown, and a second toggle says "Show only current version". Each epic shows the version it belongs to, and zaf shows which version is currently selected.

A released version is archived by itself: "it is completely automatic for now". The Engineer can also archive one: "I 'archive' pressing on an epic, and that archives the version it belongs to." If that version is not finished, zaf says what gets archived, and once confirmed it stops working on it. Archiving is final for now, and the confirmation says so; the epics stay on the board. For the design: "Make sure to use correct patterns with the active and archived states, expecting them to possibly grow in the future as well."

**Planning sessions cannot change the project.** From the Engineer's plan-mode notes: "Plan mode cannot edit: the tools are denied, not discouraged." Understanding, objectives and design get the same: "Lock the project except the release papers." Three things these sessions do for the Engineer stay allowed, since none touches the project: saving to Claude's memory, adding to the Patreon ideas, and filing the epics on the board.

**Moved to the next version: questions come before the code.** The Engineer moved this and the guesses below out of 0.6.5 ("Move them"), since they change how every build runs; what was understood is kept here for that version. From the same notes: a task's questions are raised in a read-only first look, before any code is written, so they are ruled in one batch instead of mid-build. The Engineer gets them "all at once, right after the first bookkeeper settles them": every task of the version is read first, the Bookkeeper rules what it can, and what is left reaches the Engineer as one batch. Only the tasks a question touches wait; the rest start.

**Moved to the next version: what is left may be guessed.** The Engineer asked for agents to make "'Educated Guesses' as to what I will answer for the questions": "guesses are fine, as long as they are presented to me. They build on top, since zaf is so effective with tokens." So a task with an open question is built on the guess, and the Engineer sees each guess and can overturn it; the work built on an overturned one is redone. Guessing is the Bookkeeper's role: "Let's keep them with the Bookkeeper." What cannot be undone (deleted data, a published format others rely on) and security questions are never guessed: "those always wait for me."

**The open bugs the Engineer feels.** Of the open bugs, three groups belong here ("All of them belong in this release"): builds that get stuck and say nothing, or do not say why, so the Engineer has to ask Claude to read the logs (#2573, #1849, #1301, #2667); flaky tests, which fail because of the machine and not the code and set off fixes for nothing (#2467, #1317, #223), "a problem for a hot minute now"; and updating zaf, which ends in an error at every new version of its agent pack (#2698, with the misleading hint of #2699).

**A question from zaf must look like one.** "The 'Sign Epic?' and all makes the UI look frozen, since they are small letters. Please, put them in a modal, center of it." That is every question zaf asks: signing papers, signing epics, starting a build, confirming an archive. "The modal takes up all attention until signed or dismissed."

**The Engineer signs versions, not epics.** "Have me sign versions, not epics. I always sign every epic at the same time and they cannot build at different times anyways, so it doesn't make sense to keep them separate." It is a shortcut, not a new kind of signature: "Signing a version is just sugar to signing every single one of its epics, so epics can still be signed individually", for example one added while the rest is already building. A version that waits for its signature, a dismissed one included, shows as Ready to Sign in Waiting on You.

## Paths suggested

- The rounds stay the heart of 0.6.5, for builds that finish sooner without being watched: not taken. "This is going to be a release to fix a bunch of stuff"; "Rounds will wait until a later version."
- Ideas 1 (read-only by enforcement) and 3 (questions before the plan is final) of the Engineer's plan-mode notes: taken ("Zaf does the two 'Take Now' in the file").
- Ideas 2 (the plan is the only handoff), 4 (verification written into the plan) and 5 (critical files named up front) of the same notes: not taken for 0.6.5; the Engineer named only the two.
- The chair also opens quickly on its own project, and says so when it is still loading or could not load: taken ("We may add those right now, since it's a fix round and I want zaf to open faster").
- The selected version alone decides which epics show: not taken as the rule; it became a toggle of its own, "Show only current version".
- An epic is active when at least one of its tickets is not done or abandoned, and one with no tickets yet counts as active: the Engineer's first rule, replaced in the same interview by the version's own phase ("This moves the responsibility to be shown from epics to the version").
- A version is archived both ways, by its release and by the Engineer: taken; the Engineer does it by pressing on an epic.
- Archiving an unfinished version also stops the work on it, not only hides it: taken ("Stop working on it, after confirming what gets archived").
- Planning sessions lock the whole project except the release papers, and memory, Patreon ideas and filing epics stay allowed: taken ("Lock the project except the release papers, those three stay allowed").
- One sitting per version for the questions, before the build starts, rather than as each task comes up: taken ("All at once, right after the first bookkeeper settles them").
- Only the tasks a question touches wait for the answer, not the whole build: taken ("only those tasks, by the way").
- A guess only comes pre-filled, and the tasks still wait: not taken ("They build on top").
- Questions about what cannot be undone, or about security, always wait for the Engineer with no guess built on them: taken ("Yes, those always wait for me").
- The open bugs in three groups (silent stuck builds, flaky tests, updating zaf): all three taken ("All of them belong in this release").
- Forged signatures on a shared board (#1316) and the container problems (#1848) stay out, since they matter more for using zaf at work: suggested; the Engineer did not object.
- The modal can be put aside to look around and come back to, with a "1 question waiting" left on screen: not taken ("No. The modal takes up all attention until signed or dismissed").
- A dismissed question to sign means "not now", and the Engineer presses on the epic to bring it back: not taken as such; it waits as Ready to Sign in Waiting on You, and it is the version that is signed.
- An epic added or changed after the signature sends the whole version back to be signed for what is new: not taken as such; a version's signature is only the signature of each of its epics, and the new one can be signed alone.
- Zaf uses Dapple, the Engineer's tag engine, for epics, versions and their states, with a search to type later: not taken for 0.6.5. "Dapple will be public eventually. Dapple will come in a future version. It will help with keeping everything flat."
- Questions before code and the Bookkeeper's guesses (DL10, DL11) move to the next version, after stuck builds say why and tests stop failing by chance: taken ("Move them"). Idea 3 of the plan-mode notes goes with them; idea 1 stays (DL9).
- An archived version can be brought back: not taken. "Is there a reason to bring them back?"; "Leave it out."

## Deliverables

- **DL1.** Zaf cares only about the folder I opened it in: no other project where zaf is present is shown or loaded.
- **DL2.** Zaf opens faster, and when something is still loading or could not be loaded it says so instead of showing empty sections.
- **DL3.** A version is active or archived, and only the epics of active versions are shown, completed ones too. Archived ones need a toggle to be shown.
- **DL4.** A toggle that says "Show only current version" leaves only that version's epics on the screen.
- **DL5.** Zaf shows the version an epic belongs to.
- **DL6.** Zaf shows the currently selected version.
- **DL7.** A version is archived automatically when it is released, and I can archive one by pressing on an epic, which archives the version it belongs to.
- **DL8.** When I archive a version, zaf asks me to confirm what gets archived, then stops working on it.
- **DL9.** Understanding, objectives and design sessions cannot change the project, except the release papers. Saving to memory, adding Patreon ideas and filing epics stay allowed.
- **DL10.** Each task's questions are raised before any code is written, and I get them all at once, right after the first bookkeeper settles them. Only the tasks those questions touch wait. (dropped)
- **DL11.** The Bookkeeper makes educated guesses as to what I will answer, the tasks build on top of them, and every guess is presented to me so I can overturn it. What cannot be undone and security questions always wait for me. (dropped)
- **DL12.** When a build is stuck or cannot start, zaf shows it and says why, so I do not need Claude to read the logs.
- **DL13.** Tests no longer fail by chance, so a failure means something is really wrong.
- **DL14.** Updating zaf works from start to end, its agent pack included, and its hints tell me what really fixes a warning.
- **DL15.** The question to sign, and every other question zaf asks me, shows in a modal in the center of the screen, which takes up all attention until signed or dismissed, so the UI never looks frozen.
- **DL16.** I sign a version, and that signs every single one of its epics. Epics can still be signed individually.
- **DL17.** A version that waits for my signature shows as Ready to Sign in Waiting on You, also after I dismissed the question.

## Changes

— none yet.
