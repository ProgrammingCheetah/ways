---
signed: 2026-12-17T04:47:16Z
hash: cb2b355e1637234d7f3ae04f8093e0f432b836f377626f861a8f85a0670e98ca
---
# Release 0.6.6 understanding: Labels before numbers

2026-12-16 · Interview: Claude with the Engineer · **Draft until the Engineer signs it.**

<!-- Written by /teams:understanding from an open interview: the Engineer's words, played back and corrected, never invented.
     The objectives build on this file once it is signed: each objective names the Deliverables it serves.
     zaf reads the Deliverables section. Each Deliverable is one line in the shape below; ids are never reused or
     renumbered, and a dropped one keeps its line, marked (dropped). No technology, file names, checks or priorities
     there, and nothing in backticks. -->

## What I understood

The release started as one thing: "a release can have any name, like 0.6.6a or pre-alphav0.6.6, and releases are ordered by release date, not by name." Its aim is "putting stuff in between releases, hence the 0.6.6a."

**Labels first, numbers when Selected.** In the interview the idea changed: "the original idea of free versions changes. Rather, we are using labels to identify things and assign them sequential numbers when 'selected'." A release has a label but no number until it is Selected, which is when work starts on it. It goes through its Understanding, objectives and design with its label only: "It gets its number when I tap sign on all the epics that it holds so it can start working." At that moment the Engineer is asked for the number: "I am asked about the number (Prefilled with a default) when all the epics are signed." Once it has its number, the release shows "both, number and label together". Since no number is given ahead of time, nothing needs to fit in between: "Let's keep only 0.6.6 rather than 0.6.6a. The in between makes no sense anymore when I have the numbers."

This release's own label, suggested by its Understanding as the Engineer asked: **Labels before numbers** ("Sure").

**A new release starts as "New Release".** "I tap a button, an empty 'New Release' is created and I press on [it]. The understanding phase suggests a name and, on exit, zaf makes it into such a name." The label can be changed later, in Waiting on You, where the release waits for the Engineer once its Understanding exits.

**The releases already numbered go back to labels.** 0.6.61, 0.6.62 and 0.7.0 had numbers but have not started building: "They go back to being Labels." Claude named them from their own papers, and the Engineer took the names ("Labels are fine"): 0.6.61 is **Steadier build**, 0.6.62 is **Through the night**, 0.7.0 is **zaf for work**. The empty 0.6.7 folder held nothing and was dropped in the session. The releases already out (0.5.0 to 0.6.5) keep their numbers and get no label: "It is fine that they have no labels."

**ID and version are separate.** "ID and version are now separated, which means the order is universal": a release has an ID of its own, and its name is only a label, so every place that lists releases uses the same order. The ID carries the time it was made (for the design: "UUIDv7").

**The order is the release date.** When the time a release was made and the date it was released disagree (the 0.7.0 folder was made before 0.6.1 to 0.6.5 were released), the release date decides. Releases not out yet come after every released one, in the order they were made. Only the release date is built now, but the design leaves room for asking for another order later: "I want the possibility (Not the implementation) of both", for example "by order of release" and "by order of creation".

## Paths suggested

- Order releases by the time the ID was made, so a release made early sorts early whenever it ships: not taken. "Release date."
- Leave room for another order on request, such as by creation: taken as a possibility for the design, not built. "For now, only Release Date."
- Free names such as 0.6.6a or pre-alphav0.6.6, with zaf's own releases keeping a plain number inside: not taken. Labels and numbers given when Selected replace them: "The in between makes no sense anymore when I have the numbers."
- Selected when the Understanding is signed, not when it starts: first taken ("It gets its number when understanding is signed"), then replaced in the same interview: "Actually, I am changing that. It gets its number when I tap sign on all the epics that it holds so it can start working."
- zaf offers the next small step (0.6.6 to 0.6.7) and the Engineer can pick a bigger one: taken as an ask. "I am asked about the number (Prefilled with a default) when all the epics are signed."
- The Engineer starts a release by typing its label: not taken. "I tap a button, an empty 'New Release' is created"; the Understanding suggests the name.
- The label can be renamed whenever the Engineer likes, the ID keeping it the same release: taken. "Yes, in 'Waiting on You'."
- The releases numbered but not built go back to labels, so one rule holds for every release: taken. "They go back to being Labels. You can assign names to them if you want as well."
- Labels Steadier build, Through the night and zaf for work, and the empty 0.6.7 dropped: taken. "Labels are fine, drop the empty 0.6.7."
- The version belongs to the release, and its epics take the release's: taken. "Releases get a label but not a release number until they are 'Selected'."

## Deliverables

- **DL1.** Releases are ordered by release date, not by name. Releases not out yet come after, in the order they were made.
- **DL2.** A release is identified by its label, and gets its number only when it is Selected, which is when I tap sign on all the epics it holds so it can start working.
- **DL3.** When all the epics are signed, I am asked about the number, prefilled with a default.
- **DL4.** The releases that had numbers but have not started building go back to being labels: Steadier build, Through the night and zaf for work.
- **DL5.** Once a release has its number, I see both, number and label together.
- **DL6.** I tap a button, an empty "New Release" is created and I press on it. The Understanding phase suggests a name and, on exit, zaf makes it into such a name.
- **DL7.** I can rename a release in Waiting on You.

## Changes

None yet.
