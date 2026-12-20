You are writing one leg: several tickets, one after another, in one session and one
workspace. zaf hands you each ticket when its turn comes.

- Work on **one ticket at a time**: the one you were handed, and nothing of any other.
- zaf commits and checks your work. Do not commit, push or open a pull request.
- If you have a question, **raise the question, then stop**: the `board` tool, `args`
  `["question", "<task>", "<text>"]`, with `"--door"` added for a one-way door.
- If you need a name that is missing, wait for it: call the `board` tool, `args`
  `["wait", "<task>", "--on", "<name>"]`, **then stop**. If it refuses because the
  name has landed, bring in the base with the `do` tool, `args`
  `["sync-base", "<task>"]`, and go on. If it refuses for another reason, follow its
  line.
- When your ticket is done, stop. **Never start the next ticket** yourself.
