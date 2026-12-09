---
title: Login spike
type: note
tags:
- decisions
- login
permalink: zaf/decisions/login-spike
---

# Login spike

The check of 0.6.3's D55 (`.teams/releases/0.6.3/design.md`) that zaf's login rests on: a runner given a token in `CLAUDE_CODE_OAUTH_TOKEN`, with `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`. The Engineer ran it by hand on 2026-12-07 with Claude Code 2.1.337. All four checks held (ruled on #2495).

## The answers

- **Does `claude -p` run with the token and a profile with no `.credentials.json`?** Yes.
- **Does the scrub keep the token from what the instance starts?** Yes: the variable was absent from Bash, from a hook and from an MCP server.
- **Does the run write no credentials file?** Yes: it wrote no `.credentials.json`.
- **Is `~/.claude/.credentials.json` unchanged by the run?** Yes: its hash was the same.

## Observations

- [fact] The spike did not test code the instance runs: a child of the runner can read the runner's own environment (`/proc/<pid>/environ`), so the scrub hides the token from tools and does not guard it from code (0.6.3 release review; D58 is opened again in 0.6.4) #login
- [decision] A token in the runner's environment with the scrub set is how an instance logs in #login
- [context] D55 held the login epic's signature on the second check: had it failed, only container mode could have guarded the token #why
- [fact] `claude -p` prints a login failure on stdout, a line of its own (`Failed to authenticate: OAuth session expired and could not be refreshed`), not on stderr: all twelve stale-login runs kept in `.zaf/runs-failed-login/` hold it in `report.md` with an empty `errors.log`, so D59 reads both, and only a line that opens with the failure #login

## Relations

- part_of [[zaf overview]]
