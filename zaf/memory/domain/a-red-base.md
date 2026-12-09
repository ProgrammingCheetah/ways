---
title: A red base
type: note
tags:
- domain
- check
permalink: zaf/domain/a-red-base
---

# A red base

`zaf check pr` exits 3 (`BaseFails`) when a failure is the base's and not the slice's (0.6.3 design D13).

## Observations

- [fact] gh's `Forge::checks_at` ignores the commit it is given, so the base's checks are read with `Forge::branch_checks` on the integration branch #forge
- [fact] Forgejo ends a check's name with its event, `(pull_request)` or `(push)`; names are compared without it #forge
- [limit] The base is the integration branch's head at the time of the check, found through `ZAF_VERSION`; with no version no base is known #check
- [fact] A `review` that exited 3 raises the `Red base:` question on the epic, once per epic and integration head, read back from the question's marker and stored nowhere #scheduler

## Relations

- part_of [[zaf overview]]
