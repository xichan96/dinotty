# Long-run Dinotty agent supervision

Manage one (or a few) **long-running agents that open their own PRs**. You
observe, instruct, and decide; you do not edit code yourself.

Difference from `dispatch.md`: that skill dispatches N short tasks
with per-command approval; this one supervises 1–N long-run agents with merge
cadence, a CI queue, and cross-hour fallback.

## Roles and authorization boundaries (read first)

- **User = owner; you = observer/manager; the agent in the tab = worker.**
- When the user says "you are the observer/manager, don't do it yourself": do
  not edit code, do not run `gh pr merge`; send actions to the worker as
  instructions. New work means a new worktree and a new tab.
- **Merge authorization**: approve merges only when the user names it ("merge",
  "handle these PRs") or explicitly delegates ("approve on my behalf", "direct
  it for me"). "Continue" or "whatever you can do" does not count. Delegation
  is session-scoped and covers only the tabs/batches assigned to you.
- Still ask before tagging a release, changing CI/release pipelines, deploying,
  `rm -rf`, or killing processes you did not start.
- Operate only on tabs **you created** or the user explicitly handed to you.
  The user's own tabs are read-only.
- **The manager does not do the work**: no tests/build/fmt/clippy, no code
  edits, no push, no PR, no `gh pr merge`. Put those in the worker brief.
  Manager duties are screen reading, approvals, instructions, opening/closing
  tabs, worktree/branch cleanup, and reporting.
- "Full approval authority" or "approve for me" usually authorizes **approval**
  only, not hands-on code changes. Repository housekeeping (closing your own
  tabs, removing worktrees/local branches, stopping watchers) is manager work
  and is allowed.

## Plan and confirm before starting

Before creating worker tabs or worktrees, confirm the plan with the user:

- Present: task split, worker count, **worker agent(s)**, worktree/branch
  ownership, and merge/CI cadence.
- **Worker agent selection**: the default is the agent used in this
  conversation. Run `dinotty skill status --json` to list agents installed on
  this machine (Claude Code, Codex, opencode, etc.); let the user choose the
  default or any installed agent, optionally per worker.
- **Approval boundary**: the user approves the manager only. Handle worker
  approval prompts yourself; escalate only decisions that need the owner.
- If the installed `dinotty` supports `workflow` commands (`dinotty workflow
  --help`), after confirmation call `dinotty workflow attach --pane
  "$DINOTTY_PANE_ID" --agent <claude|codex|opencode>` and record key events
  with `dinotty workflow seq add`. Create each worker with `dinotty --json
  workflow worker add <run_id> --title <title> [--agent <id|default>]
  [--background]` (workers open a new tab by default; pass `--background` only
  when the user explicitly asks for a headless worker) and use only `user`,
  `manager`, or the returned `worker.id` values in `seq add`
  `--from`/`--to`. If the agent command is not executable from the server
  PATH, pass an explicit argv after `--` (`-- /absolute/path/to/agent [args...]`);
  if `worker add` fails, report and retry instead of silently opening an
  unregistered `tabs create` tab. Only use the normal `tabs create` flow when
  the `workflow` commands are not installed.

## 0. Locate the target

```bash
dinotty tabs list
dinotty sessions list
dinotty screen <pane_id>
```

- `dinotty` may not be on PATH: run `command -v dinotty`; otherwise use the
  repository build (for example `target/release/dinotty`) or ask the user to run
  `! which dinotty`.
- `screen` and `input send` require **Settings → Open API**; `wait` needs it
  only for `--until approval` (the `/api/attention` reconcile); `tabs list`,
  `signal`, and `wait --until worker_done|change|idle` do not.
- Record a baseline: `gh pr list --state open`,
  `gh pr checks <n> --json name,state`,
  `git log origin/dev --oneline -5`,
  `gh run list --limit 20 --json status,headBranch`.

## 1. Read the screen

| Screen signature | State |
|---|---|
| `esc to interrupt` at the bottom, or a tool call is running | working |
| no `esc`, empty `❯`, `1 shell still running` | waiting on CI (normal) |
| asks the user a question (not a permission prompt), or reports "waiting for your go" | needs the user — relay it, do not answer |
| unchanged for a long time with no background shell | possibly stalled — nudge it |

**Idle ≠ done.** Check the final summary, task list, and whether the PRs were
actually merged.

## 2. Give the worker executable instructions

Write an action sequence plus merge discipline in one message; do not just say
"continue":

- Example: "#436–#438 are approved. In order: merge #435 once green; rebase
  #436 and #437 onto the new dev in order (CONFLICTING just means dev moved),
  squash-merge and delete each branch once CI is green; then #438. Start new
  branches only after this batch is drained."
- If the worker believes "merges need the user to name them", say explicitly
  that the user delegated this batch.
- If it is blocked on a decision (for example the scope of B2), give the
  decision and the reason; do not leave it on a multiple-choice screen.

Send:

```bash
dinotty input send <pane_id> 'single-line instruction'
dinotty input send <pane_id> $'\r'          # Enter is a separate write
dinotty input send --force <pane_id> $'1\r' # approve a prompt (after reading it)
```

- Read the screen afterwards: `Thinking…`, `esc to interrupt`, or a tool call
  means it was accepted.
- Text sitting at `❯` means the composer queued it; send another `\r`.
- Multi-line text becomes multiple submissions; keep the instruction on one
  line, separated by semicolons.
- **Prompt guard**: while the pane's visible tail is an approval prompt or the
  queued-message editor, automated writes return `409 pane_needs_attention`.
  Read the screen, pick the option by text, then resend with `--force`; never
  use `--force` blind. Human typing in the UI is unaffected.
- **Approval option numbers vary** (3- and 4-option prompts both occur, and
  "switch to auto mode" is sometimes 2 and sometimes 3). Select by text, never
  by a hard-coded number, and send a real carriage return with
  `$'N\r'` (with `--force`). Confirm the screen shows the approval took
  effect.

**Record approval decisions in the sequence diagram** (kind `approval` /
`attention` renders yellow; one event per decision):

- Manager decides: `dinotty workflow seq add <run_id> --from manager --to w1
  --kind approval --text "已批准：<action>"`; for a denial use
  `已拒绝：<action>`.
- Escalated to the user: first `dinotty workflow seq add <run_id> --from w1
  --to manager --kind approval --text "请求审批：<action>"`, then
  `dinotty workflow seq add <run_id> --from manager --to user --kind attention
  --text "需要确认：<question>"`. After the user answers, add
  `dinotty workflow seq add <run_id> --from user --to manager --kind approval
  --text "批准：<action>"` (or `拒绝：<action>`), unless the reply is already
  recorded as a normal `user` event.
- Record denials, escalations, and approvals outside the routine allow list.
  Do not record routine allow-list approvals, pure screen polls, or repeated
  prompts for the same action (for example auto mode re-prompting after an
  instant classifier rejection); collapse a repeated prompt into the single
  decision event.

Example:

```bash
dinotty workflow seq add <run_id> --from manager --to w1 --kind approval \
  --text "已批准：pnpm --dir frontend test"
```

## 3. Event-driven observation (primary)

A background waiter exits when something happens, and its exit notification
wakes you. It is one-shot: start a new one after every wake.

**Dinotty events** (approval, worker signal, idle, screen change):

```bash
dinotty --json wait --until approval --until worker_done --run <run_id> \
  --after-seq <max_seq> --until idle --idle-for 5m --timeout 60m \
  <pane_1> [<pane_2> ...]
```

Run it with `run_in_background: true` and do not redirect output to
`/dev/null`; the notification is the wake mechanism. `wait` subscribes to
`/ws/events` (no screen polling); startup and reconnect reconcile once via
`/api/attention` and the run sequence. It exits 0 for both events and timeouts.
Use `--json` for a stable shape:
`{"reason":"approval","pane_id":"...","kind":"...","marker":"..."}`,
`{"reason":"worker_done","pane_id":"...","kind":"done","text":"...","run_id":"...","worker_id":"w1","seq":N}`,
`{"reason":"idle","pane_id":"...","idle_seconds":N}`,
`{"reason":"pane_closed","pane_id":"...","exit_code":...}`, or
`{"reason":"timeout","waited_seconds":N}`. Worker signals come from the
reserved OSC `dinotty:worker` sequence (or `dinotty signal`); after every wake,
raise `--after-seq` to the highest `seq` you have seen so the same worker does
not wake you again. `worker_done` requires `--run` or a pane list; keep
`--until idle --idle-for` as the fallback when a worker cannot signal.

After each approval decision, record it with `workflow seq add` as described
in §2 (denials, escalations, and non-routine approvals only; not pure screen
polls or repeated prompts for the same action).

`dinotty wait` does not watch git or PRs. After every wake, also run
`git -C <worktree> log -1 --format=%H`, `git status --short`, and
`gh pr checks`. A new commit is a review point.

**CI/PR events**: the Dinotty skill ships `scripts/watch_prs.sh` because GitHub
checks are outside Dinotty. `<skill-dir>` below is the directory containing
`SKILL.md`:

```bash
# run_in_background: true
bash <skill-dir>/scripts/watch_prs.sh <owner>/<repo> <pane_id> [max_minutes]
```

Exit conditions:

1. an open PR has a check in `FAILURE/CANCELLED/ERROR`;
2. the pane has been idle for ≥5 ticks and every open PR's checks are terminal;
3. there are no open PRs;
4. timeout.

**Terminal-state checks must use JSON** (`gh pr checks <n> --json state`) and
treat unknown/failed lookups as "still running". Instantaneous `gh` failures
have been misread as terminal in the past. States are
`SUCCESS/FAILURE/SKIPPED/CANCELLED/ERROR/QUEUED/IN_PROGRESS`; only the last two
are non-terminal.

**Do not decide "idle" from the absence of `esc to interrupt`**: long commands
such as `cargo check/test` hide it. Require "all checks terminal" or rely on
the scheduled fallback.

## 4. Hourly fallback (durable schedule, cross-session)

Background waiters die with the session; a durable scheduled job is the only
cross-restart fallback.

If your host exposes durable scheduled tasks, create one hourly job (avoid the
top of the hour). In Claude Code that looks like:

```text
CronCreate:
  cron: "7 * * * *"        # avoid the top of the hour
  durable: true
  recurring: true
  prompt: |
    [Hourly fallback check] You are the manager for the agent in <tab/pane>.
    1) dinotty screen; 2) gh pr list/checks for terminal states;
    3) if green and idle, instruct it to merge and continue;
    4) if idle with nothing pending, push the next queued item;
    5) if failed/conflicting/off-plan, diagnose and instruct;
    6) report only real progress or anomalies.
    [Exit condition] When everything is done: delete this scheduled job,
    stop the background waiters, and report the wrap-up.
```

Hosts without a scheduled-task tool can use either fallback:

- run `bash scripts/watch_prs.sh` in a dedicated Dinotty tab (it survives as long as
  the tab and Dinotty do), or
- use the OS scheduler (`launchd` on macOS, systemd timers/cron on Linux, Task
  Scheduler on Windows) to invoke a small script that runs `dinotty screen` and
  `gh pr checks <n> --json state` and reports anomalies.

- Hard-code **tab_id / pane_id and absolute paths to dinotty and gh** in the
  prompt or script; PATH outside the tab may differ.
- Durable jobs often expire (Claude Code cron: 7 days by default). If work
  remains, recreate the job before expiry and tell the user.
- **Change tabs ⇒ change the schedule**: delete the old job and recreate it
  with the new pane/worktree. Delete it when the last tab closes.
- If the user says "stop the fallback once everything is done", make deleting
  the job, stopping the waiters, and reporting the wrap-up the exit condition.

## 5. CI queue reality (single Windows runner)

- The self-hosted Windows runner is **serial**: one round is roughly 22–25
  minutes; Linux-hosted runners are much faster.
- **Parallelism limits**: frontend-only PRs take the Windows fast path
  (~25s–1min), so 2–3 can run together. Each Rust/backend PR occupies a 20+
  minute Windows slot, so run **one at a time**; queue the rest. Schedule mixed
  batches as "frontend parallel + backend serial".
- `gh run list --json status,headBranch,createdAt` shows the queue;
  `gh run view <id> --json jobs` shows one run's jobs.
- **Do not open too many parallel branches**: each needs a Windows round, and
  every dev advance forces every other PR to rebase and queue again. Tell the
  worker "start new branches only after this batch is drained".
- Order merges by dependency/conflict surface; rebase → rerun CI → merge each.
- **Distinguish stale results from real failures**: check `headRefOid` and the
  run's `createdAt`. An old red on `CONFLICTING DIRTY` is usually fixed by
  rebasing and rerunning; still red after rebase is real.
- Generated artifacts (ts-rs etc.) must be regenerated and committed after
  dependency upgrades, otherwise `Check generated TypeScript types` fails
  repo-wide.
- The Windows artifact check misreports stale output when **non-ASCII comments**
  decode differently under PowerShell 5.1; keep comments ASCII/English.
- PRs that modify workflow files must be pushed over an **SSH remote** (the gh
  token may lack the `workflow` scope).

## 6. Delegate new work: new worktree + new tab

```bash
git -C <repo> fetch origin dev
git -C <repo> worktree add .claude/worktrees/<name> -b <branch> origin/dev
dinotty tabs create --cwd <worktree> --title "<short title>" -- \
  /absolute/path/to/claude "<self-contained brief>"
```

The brief must include (missing one usually stalls the worker):

- **Scope**: which PRs/files, and the acceptance criteria.
- **Known blockers**: reproduce/confirm locally first (for example cargo-deny
  red because of an advisory, or a major upgrade that needs a prerequisite).
- **Environment**: use the target project's package manager and test runtime.
  For a Dinotty checkout, `pnpm --dir frontend install` and
  `pnpm --dir frontend build` must produce `dist` before Rust compiles;
  frontend tests use Node 20 (Node 26 has a fixed failure baseline); `pnpm` and
  `gh` should be given absolute paths because the tab PATH may omit their
  directories.
- **Verification commands**: fmt/clippy/test/lint/build/artifact checks, listed
  explicitly.
- **Discipline**: batch locally, **push dev only once**, no force push; commit
  messages and PR titles/bodies in English; no Claude/Co-Authored-By.
- **Done criteria**: which PRs to close/delete branches, how to note deferred
  items, what the final report contains.
- **Completion signal**: write the report/result file and emit the reserved
  OSC `dinotty:worker` notification at the end (`done: <summary>`, or
  `question: <question>` when blocked on a user decision; the ancestor-tty
  snippet is in `dispatch.md` §2). On Windows/sandboxed workers without a
  writable tty run `dinotty signal done --note "<summary>"` inside the tab.
  The signal command itself may prompt for Bash approval; the manager handles
  that approval.
- **PATH caveat**: tools such as `gh` may be absent from the tab PATH; give
  absolute paths or `export PATH=...`.

### Default authorization template for a long-run worker

Unless the user says otherwise, authorize the worker's full lifecycle in the
brief:

1. Code/test/docs changes; update roadmap baselines and checklist state in the
   same PR when needed (as a separate docs commit).
2. Full verification (frontend vitest/vue-tsc/lint/build; Rust
   fmt/clippy/test/artifact checks).
3. `git push -u origin <branch>`.
4. `gh pr create --base dev ...`.
5. Poll `gh pr checks`; when green, `gh pr merge --squash --delete-branch`.
6. Report PR number, merge commit, verification, and CI results.

Also state the boundaries: the worker must **not** close tabs or delete
worktrees/local branches; the manager cleans up after merging. Resolve tool
paths on the target machine instead of copying examples: `gh` and `pnpm` may be
outside the tab PATH, so use absolute paths or `export PATH=...`; Node 20 may
need an explicit `PATH` prefix. Do not use `find` to locate binaries.

### Documentation hygiene

- Roadmap "TODO" sections drift behind the code: verify with grep/PRs before
  assigning work; do not copy stale items. In one session, session
  privatization (TODO 9) was already done but still listed as open.
- Have the same worker batch refresh roadmap baselines/metrics/completed items
  to reduce drift.
- When the user points out stale docs, make "verify and correct" an extra worker
  task; do not edit repository files yourself.

Dependabot batches:

- Merge locally what can be merged; **close blocked ones with a note** (for
  example plugin-vue 6 needs vitest, and jsdom majors need a Node upgrade).
- Do not leave reverted PRs as misleading MERGED entries: comment that the work
  is deferred and dev stays on the old version, and consider a dependabot
  `ignore`.
- After merging, close the PR and delete the remote branch; trigger only one
  Windows round.

## 7. Context and handoff

- When the worker approaches its context limit (status bar
  `/clear to save <n>k tokens`), have it write queue state, next steps, and
  environment pitfalls into the roadmap/handoff notes/memory **before**
  clearing; otherwise the next session starts blind.
- Maintain your own heartbeat: dev head, open PRs, who is running, next step.

## 8. Reporting cadence

- One line when nothing changed; expand only for progress or anomalies.
- Structure: **merged / in flight / red with cause and fix / next / decisions
  needed from the user**.
- For HTML reports, use `viewer.md`; never open a local browser.

## 9. Wrap-up

Clean up **immediately** after a merge (the user expects "clean up worktrees and
branches as soon as branches merge"):

1. `gh pr view <n> --json state,mergeCommit` and confirm `MERGED`.
2. `git -C <repo> fetch origin && git -C <repo> pull --ff-only` (confirm the
   main checkout is on `dev`).
3. `dinotty tabs close <tab_id>` for tabs you created.
4. `git -C <repo> worktree remove <path>`;
   `git -C <repo> branch -D <branch>` (squash merges change the SHA, so `-d`
   refuses).
5. The remote branch is usually deleted by `gh pr merge --delete-branch`;
   verify with `ls-remote`.
6. Remove that pane from the next `dinotty wait` invocation. When the last tab
   closes, stop the waiters and delete the scheduled fallback job. There is no
   watcher config file to edit.
7. Update the handoff memory/roadmap with the new dev head and remaining items.

- Close tabs only after the user says "done, you can close it"; a standing
  "clean up after merge" authorization covers it.
- Give the user a final summary: merged PRs/commits, deferred items and why, and
  what remains.

## Common pitfalls

1. Text sitting at `❯` means the composer queued it; send another `\r`.
2. Long commands hide `esc to interrupt`; do not infer idle from that.
3. Waiters die with the session; only a durable scheduled job survives a restart.
4. A transient `gh pr checks` failure is not "terminal"; treat unknown as
   running.
5. Old CI results ≠ current head; check run time and `headRefOid`.
6. Opening too many PRs floods the single runner; drain before starting more.
7. Stale generated artifacts after dependency upgrades are the top red flag.
8. Non-ASCII comments make the Windows artifact check misreport.
9. Merge authorization ≠ "continue"; the user must name it or delegate.
10. Do not send input into the user's own tabs; only your own or delegated
    tabs.
11. Approval option counts vary (2/3/4 have all been seen); select by text.
    Approving writes require `input send --force`; without it the prompt guard
    answers `409 pane_needs_attention`.
12. Worker signals: send `done`/`question` even when the worker is not using
    the workflow CLI; `working` never wakes `worker_done`. Raise `--after-seq`
    after every wake. `pane_closed` means the pane disappeared — handle it
    rather than waiting for idle.
12. A worker keeping its worktree/tab after merging is expected; the manager
    cleans up. Do not mark it incomplete.
13. Roadmap TODOs can be stale: verify first, then have the worker update them.
14. Scheduling: 2–3 frontend PRs in parallel; Rust/backend strictly serial on
    the single Windows runner.

## Related

- `sessions.md` (screen reading and input), `tabs.md` (create, close,
  split), `dispatch.md` (multi-tab short-task dispatch),
  `cli.md` (commands and error codes).