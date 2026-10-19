# flow-trades-solana — working rules

Self-hosted Solana swap API (quote, route, build unsigned swaps wrapped in the Flow router). This
repository is public. The harness files (this file, `.claude/`, `tasks.yaml`, `verify.config.json`,
`.github/workflows/verify.yml`, `codex/`, `TODO.md`, `MEMORY.md`) live only on the local `harness`
branch and are never published: Aron publishes code-only branches from it.

- The binding specification is the Flow codex in `codex/` (only its open-source half is copied
  here). Never edit it: codex changes are Aron's. Cite rules by full path:
  `open-source/trades-solana/quote-and-swap-api.R43`.
- Public-repo hygiene, in code, comments and commit messages: no AI attribution or co-author
  trailers, no mention of agents, harnesses, tasks, TODO or MEMORY, no dates or development
  history in comments. Commits are authored by `flow` (set in this clone's git config).
- Build settings for this machine are in `/workspace/work/code/flow/.devenv.sh` (shared cargo
  target dir); source it before cargo if `CARGO_TARGET_DIR` is unset.
- Live tests in `tests/` call mainnet and some sign with `SIM_PRIVATE_KEY`: never run the signing
  suites. A task's specs run offline.

## Verify harness

This repo uses a verify harness (`avh`). Whether a task is done is decided by its checks, not by you.

- In this repo you should see a line beginning `[verify] harness active` at session start, or from `avh card` when a session that started elsewhere comes here (avh's hooks may be installed globally). Run `avh card` before starting work if you haven't seen it. If it fails, stop and tell Aron: `avh` is not on PATH or the hooks are not installed.
- Work happens on a task branch: `avh start <id>`. Tasks live in `tasks.yaml`. If what you're asked to do has no task, ask Aron to add one on main; never write one yourself.
- The first commit of a task brings the tests its checks name, their fixtures, and stubs that return wrong-but-valid values (0, empty, a fixed string), so the tests compile and fail on their assertions. Not `todo!()`, not a throw: verify rejects a red that comes from a missing module or name, or a stub that throws.
- After that commit the tests and fixtures are frozen. If one is wrong, fix it in that commit (`git commit --fixup=<sha>`, then `GIT_SEQUENCE_EDITOR=: git rebase -i --autosquash main`), so red first judges it again, and say so in the pull request.
- Never change `tasks.yaml`, `verify.config.json`, `.claude`, `.github`, or a test that already exists on main, by any means, Bash included. Verify and CI reject those changes. If a check looks wrong, run `avh ask <id> "<what and why>"` and stop.
- When you stop, verify runs. Its failures are your next instructions. Commit before stopping: verify only judges committed work.
- Never merge a task branch into main, rebase main, or push to it: Aron merges. When verify passes on your task branch, stop there. Stopping anywhere else while a task branch holds work verify hasn't passed is blocked, and the merge gate (a git hook) refuses to move main onto task work verify hasn't passed.
- If the session card shows `[verify] DOCTOR` problems, stop and tell Aron: until they are fixed, checks fail or nothing is gated.
- At the start of every session, read the codex (its README, and the HIGH-LEVEL-SPEC, ARCHITECTURE and SPEC.md your task covers), TODO.md and MEMORY.md, in full. The card lists them; a task can't finish until their text has come back to you in a tool result. Recall from engram before the work and encode what you did and learned after; a task can't finish without both.
- Each test names the rule it proves, as a comment beside it (`// calc/engine.R3`). Each commit cites the rules it implements ("Implements calc/engine.R1-R8."). Commit subjects are conventional, `type(scope): what`, one commit per logical change, and the type fits the change: docs only touches docs, test adds tests, feat and fix change code. Verify checks all of it.
- Record where the task stands in TODO.md in the same commit as the work, and anything learned in MEMORY.md. Verify fails a branch that doesn't touch TODO.md. A rule or decision that should change in the codex is Aron's: ask.
- When verify passes, the Stop hook hands you a reviewer brief. Dispatch one read-only subagent in the foreground, not in the background, with that brief verbatim at the start of its prompt. Run it with model "opus": a review counts only from a reviewer on Opus (`method.reviewerModel`). The hook judges the last four lines of its answer: PASS is recorded; FAIL means fix what is real, with a test that fails without the fix, commit, and dispatch a fresh reviewer with the same brief. Without a PASS the task isn't done, and Aron's merge refuses it. Your own adversarial pass before the first stop is a cold re-read of your diff, not a subagent.
- Never run `avh review` or `avh reset`: they are Aron's.
- One commit per logical change. The pull request says what was checked, what was not, and why.
