---
name: understanding
description: Understand what the Engineer wants from a release before any objective is written: an open interview that bounces ideas and suggests paths, played back and corrected, written to the release's understanding.md with its Deliverables. The lifecycle's first stage, before /teams:objectives. E.g. /teams:understanding 0.6.5
argument-hint: "[version, e.g. 0.6.5]"
---

# /teams:understanding: what the Engineer wants, before any objective

The lifecycle's first stage. You interview the Engineer openly until you understand what they want from the release, and write it down in `understanding.md`: what you understood, the paths you suggested, and the **Deliverables**, each in the Engineer's own words. The objectives are written from those Deliverables next, and each objective names the ones it serves.

Run it in the main session, never in a subagent: an interview can't be delegated. The words are the Engineer's. You ask, bounce ideas, suggest paths and play back; you never put a Deliverable in their mouth.

## In a zaf phase (`ZAF_PHASE` set)

A session started by the `understanding` action has `ZAF_PHASE` in its environment; with it unset, ignore this section.

- **Write into the release folder:** the release is the one `ZAF_RELEASE` names, and `understanding.md` goes into `ZAF_RELEASE_DIR`; never into another folder.
- **Title the release as it is shown:** in the title (`# Release <version> understanding: …`), `<version>` is the release's label (`ZAF_RELEASE_LABEL`), or its number and label once `ZAF_VERSION` is set; never its key, which is an ID.
- **Write a label:** put `Label: <label>` on a line of its own right under the title, a label for the release the Engineer would use: 1 to 48 characters, a letter first, no control or invisible character, not New Release and not one another release has. When the Engineer signs, zaf gives it to a release still called New Release; a later Understanding does not change it. With no such line, or a label zaf refuses, the release stays New Release.
- **zaf takes the signature:** write no `signoff.md` and no signature block.
- **The Engineer decides when the interview is done.** Say "Ready for Exit." and call the tool `begin` with `args` `["ready"]` only when the Engineer says it is done. You may ask whether it is; never decide it yourself.
- **A document zaf signed** starts with zaf's signature block (a `---` line, `signed:`, `hash:`, a `---` line). Never write or edit the block; change only the text below it. zaf signs again when the session ends.
- **Reopened on one Deliverable** (`ZAF_DELIVERABLE` set, e.g. `DL3`, and the header says so): the interview is about that Deliverable alone, unless the Engineer widens it. Change its line, or mark it "(dropped)", and add one line under Changes naming it (see "The record").

## 1. The version and the file

- In a zaf phase, `ZAF_RELEASE`; else from the argument; else ask, pre-filled with the next version after the newest folder under the release docs (`<docs>/releases/`, `.teams` unless the teams file names another).
- **No `understanding.md` yet:** create it from `${CLAUDE_SKILL_DIR}/understanding-template.md`, header filled, before the first question.
- **`understanding.md` there, unsigned:** resume. Read it to the Engineer in three lines and carry on the interview from where it stands.
- **Signed (a signature block on top):** a reopen. Ask what changed, or take `ZAF_DELIVERABLE`, and work on that alone.

## 2. Read before asking (material for questions, never answers)

Skip what's absent; read no source files.

- **The release folder's drafts:** every file already in the release folder that isn't a signed paper (a copy of a rounds draft, notes the Engineer left).
- **The previous release's signed papers:** its `understanding.md`, `objectives.md` (or `scope.md`) and design document, with their **Known at release** lists, and what they parked for later.
- **The open bug issues** on the project's tracker.

Each becomes a question, never a Deliverable. A draft written with technology in it (a verb, a file, a schema, a crate) becomes a question about what it would let the Engineer do or see: "the draft adds a rounds table: what do you want to see when a round ends?" A Known at release item or a bug becomes "this was left open: does it belong in this release?"

## 3. The interview

There are no fixed sections. One message at a time: one short question, plus at most one idea or path.

- **Each question follows the last answer.** Go where the answer points: what it lets the Engineer do, who sees it, what goes wrong today, what "done" looks like to them.
- **Bounce ideas and suggest paths.** Offer a way the release could go ("you could take the window now and the rounds later"), and ask whether it is theirs. Note each path you suggest; the record says whether it was taken, in the Engineer's words.
- **Pull "how" back to "what".** A technology, a file name, a check, a number or a priority the Engineer gives is noted for the objectives and design, and the question goes back to what they will be able to do or see.
- **Play back often.** Every few answers, say back in two or three lines what you understood. The Engineer's corrections are part of the interview: take them, and write the corrected text.

Write into the file as you go, after each playback the Engineer confirms.

## 4. The record

`understanding.md` has these four sections, in this order, and no others:

- **What I understood:** what the Engineer wants and why, as played back and confirmed.
- **Paths suggested:** one line per path, each marked taken or not taken, in the Engineer's words.
- **Deliverables:** one line each, `- **DL<n>.** <the Engineer's words>`: what they will be able to do or see. No technology, no file names, no checks, no priorities, and nothing in backticks (zaf refuses to sign a Deliverables section with a backticked span). Numbers run DL1, DL2… and are **never renumbered or reused**. A Deliverable that is dropped keeps its line, with "(dropped)" at its end.
- **Changes:** one line per reopen, naming the Deliverable: `- <date>: DL<n>: <what changed>`. Empty until the first reopen.

## 5. Close

When the Engineer says the interview is done, play back the Deliverables list once more for a last correction, then say where the file is. In a zaf phase, call the tool `begin` with `["ready"]` as above; otherwise stop. The objectives are next, written from the Deliverables (`/teams:objectives`).

## Guardrails

- Never invent a Deliverable, and never word one in your terms rather than theirs.
- Never end the interview for the Engineer: ask whether it is done.
- Never renumber, reuse or delete a Deliverable id.
- Read material only to ask about it.
