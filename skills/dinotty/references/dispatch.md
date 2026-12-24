# Multi-tab parallel dispatch

Dispatch N independent tasks to N parallel agents. Each agent runs in its own
git worktree (its own branch, no interference) inside its own Dinotty tab. The
current session acts as the supervisor: event-driven approval and progress
tracking, no polling loops of its own.

## Prerequisites

- The Dinotty desktop app is running (default `http://127.0.0.1:8999`) and
  `dinotty tabs list` works.
- `dinotty` is on PATH. The `screen`, `input send`, and `wait` commands require
  **Settings → Open API**; `tabs` commands do not.
- The `claude` CLI (or codex/opencode) is installed.
- Tasks are independent enough to run in parallel; merge dependent ones into a
  single task.

## Architecture

```
Admin session (you)
  ├── dinotty tabs create ...        start one agent per tab
  ├── dinotty wait --until approval  background watcher (one-shot)
  │     wakes you on APPROVAL / CHANGE / IDLE / TIMEOUT
  └── dinotty input send ...         approve, answer, nudge
Agent i (worktree i, branch opt/<name>, tab i)
  └── changes only its own worktree; test instances use 589xx only
```

Everything goes through the `dinotty` CLI. The dispatch reference ships no
scripts.

**Why event-driven instead of a polling cron**: a background `dinotty wait`
process exits only when something happens, so your session stays idle between
events. Treat each wait as one-shot: after handling a wake, start a new one.

## 0. Plan and confirm before dispatching

You are the manager (the current conversation agent). Do not create worktrees,
tabs, or workers until the user confirms the plan:

- Present: task split, worker count, **worker agent(s)**, and repo/cwd.
- **Worker agent selection**: the default is the agent used in this
  conversation. To offer alternatives, run `dinotty skill status --json` and
  list only installed agents (Claude Code, Codex, opencode, etc.); the user may
  choose default or any installed agent, and may override it per worker.
- **Worktree ownership**: follow the user's preference. If the user prefers
  workers to create their own worktrees, put that instruction in each worker's
  brief and skip step 1; otherwise keep the Manager-created worktrees below.
- **Approval boundary**: the user approves the manager only. Handle worker
  approval prompts yourself under §7; escalate only questions that need the
  owner. Record decision-grade approvals with `workflow seq add` per §7.
- If the installed `dinotty` supports `workflow` commands (`dinotty workflow
  --help`), after confirmation call `dinotty workflow attach --pane
  "$DINOTTY_PANE_ID" --agent <claude|codex|opencode>` and record key events
  with `dinotty workflow seq add`. **Create every worker with `dinotty --json
  workflow worker add <run_id> --title <title> [--agent <id|default>]
  [--background]`** (workers open a new tab by default; pass `--background`
  only when the user explicitly asks for a headless worker) and capture each
  response's `worker.id` (`w1`, `w2`, …). Use only `user`, `manager`, or those
  worker ids as `--from`/`--to` actors in `seq add`; the server rejects other
  names with `unknown_actor`. If the server cannot execute the bare agent
  command (wrong `/opt/homebrew/bin` shim, binary under `~/.npm-global/bin` not
  on the server PATH), pass an explicit argv after `--`, for example
  `dinotty --json workflow worker add <run_id> --title <title> --agent claude --
  /absolute/path/to/claude --permission-mode acceptEdits "<brief>"`. If `worker
  add` still fails, report the error and retry with a corrected argv; do not
  silently fall back to unregistered `tabs create` (a tab opened that way is
  invisible to the sequence diagram). Only use the `tabs create` flow below
  when the `workflow` commands are not installed.

## 1. Create one worktree per task

```bash
git -C /path/to/dinotty fetch origin dev
git -C /path/to/dinotty worktree add .claude/worktrees/<name> -b opt/<name> origin/dev
```

`.claude/` is gitignored, so worktrees do not pollute the repository.

## 2. Write the task brief and open the tab

Each brief must include all of the following; missing one usually leaves the
agent stuck:

- **Context and file paths**: paths inside the worktree. A worktree may not
  contain `.claude/` or the root `CLAUDE.md`; point the agent at the project's
  main checkout for docs and contribution rules when needed.
- **Process discipline**: read the project's CONTRIBUTING/docs first;
  reproduce before changing; test after each step.
- **Environment specifics**: use the target project's package manager and test
  runtime. The tab PATH may omit tool directories such as `~/.local/bin`, so
  resolve absolute paths rather than relying on bare names or `find`. Example
  from a Dinotty checkout: `pnpm` at `<tool-bin>/pnpm`, `gh` at
  `<tool-bin>/gh`, and frontend tests on Node 20 via
  `export PATH=<node20>/bin:<tool-bin>:$PATH` before
  `pnpm --dir frontend test` (not `npx`; Node 26 has a fixed failure baseline).
  A fresh worktree needs `pnpm --dir frontend install --frozen-lockfile` and
  `pnpm --dir frontend build` to produce `dist` before Rust compiles. Adjust
  these placeholders to the project before dispatching.
- **Port isolation**: for Dinotty test instances use
  `DINOTTY_CONFIG_SUFFIX=-<name> DINOTTY_TOKEN=<token> ./target/debug/dinotty-server --port 589xx`.
  **Never touch 8999**; the user's desktop app is running there.
- **Commit discipline**: Conventional Commits; commit messages and PR titles or
  bodies in English; no Co-Authored-By; **do not push** in short-task approval
  mode. If you switch to `supervisor.md` long-run mode, explicitly
  authorize push/PR/CI/merge in that brief.
- **Completion signal**: the worker's final step before its summary is to
  write its result file and emit the reserved OSC notification so the manager
  wakes immediately (no CLI or token needed; note the command itself may ask
  for Bash approval, which the manager handles):

  ```sh
  p=$$; t=; i=0
  while [ $i -lt 6 ]; do
    p=$(ps -o ppid= -p "$p" 2>/dev/null | tr -d ' '); [ -z "$p" ] && break
    t=$(ps -o tty= -p "$p" 2>/dev/null | tr -d ' ')
    case "$t" in ""|"??"|"?") t=;; *) break;; esac
    i=$((i+1))
  done
  [ -n "$t" ] || exit 1
  printf '\033]777;notifysend;dinotty:worker;done: <one-line summary>\007' > "/dev/$t"
  ```

  Use `question: <question>` when a user decision is needed instead of `done`.
  Without a writable tty (Windows/sandbox) run `dinotty signal done --note
  "<summary>"` inside the tab (pane defaults to `DINOTTY_PANE_ID`; on a remote
  non-loopback server pass a token via `/usr/bin/env DINOTTY_TOKEN=...`).

Create the tab with the CLI (no hand-built JSON, no curl):

```bash
dinotty --json tabs create --cwd /path/to/worktree --title "agent-1" -- \
  /opt/homebrew/bin/claude --permission-mode acceptEdits "<self-contained brief>"
```

The response contains `tab_id` and `pane_id`; record both.

## 3. Choose the agent, provider, and model per tab

The server's `POST /api/tabs` has no env field. `tabs create --env KEY=VALUE`
prefixes the argv with `/usr/bin/env KEY=VALUE …` (POSIX only), which is the
supported way to give a tab its own provider:

```bash
dinotty tabs create --cwd /path/to/worktree --title "codex-1" \
  --env OPENAI_BASE_URL=https://api.example.com \
  --env OPENAI_API_KEY=sk-... \
  -- /absolute/path/to/codex --model <model> "<brief>"
```

Provider env conventions:

| Agent | Provider env keys | Model selection |
|---|---|---|
| claude | `ANTHROPIC_BASE_URL`, `ANTHROPIC_AUTH_TOKEN` | `ANTHROPIC_MODEL` env |
| codex | `OPENAI_BASE_URL`, `OPENAI_API_KEY` | `--model` flag |
| opencode | `OPENAI_BASE_URL`, `OPENAI_API_KEY` | `--model` flag |

Limits:

- Provider settings are fixed when the process starts. `/model` can only switch
  between models of the same provider; changing providers means recreating the
  tab.
- `--env` is POSIX-only. Windows has no `/usr/bin/env` until the API grows an
  env field.
- Always use absolute paths for agents. Dinotty's PATH injection covers only
  `/opt/homebrew/bin` and `/usr/local/bin`; bare names installed under nvm may
  fail to spawn.
- Everything after `--` belongs to the argv, **including `--json`**. Put global
  options before the separator:
  `dinotty --json tabs create --cwd /tmp -- /bin/sh -c 'sleep 60'`.
- codex/opencode interactive vs non-interactive flags differ (`codex exec`,
  `opencode run`); the examples above start an interactive session. Confirm the
  mode in the tab before you start approving.

## 4. Watch with `dinotty wait` (background)

```bash
dinotty --json wait --until approval --until idle --idle-for 5m --timeout 30m \
  <pane_1> <pane_2> <pane_3>
```

Run it with `run_in_background: true`. Do **not** redirect its output to
`/dev/null`: the exit notification is the wake signal. `wait` subscribes to
`/ws/events`; it does not poll screens (only `approval` reconciliation calls
`GET /api/attention`, which needs Open API).

- It exits **0** for both an event and a timeout. Use `--json` for a stable
  shape: `{"reason":"approval","pane_id":"...","kind":"approval","marker":"..."}`,
  `{"reason":"change",...}`, `{"reason":"idle","pane_id":"...","idle_seconds":N}`,
  `{"reason":"pane_closed","pane_id":"...","exit_code":...}`, or
  `{"reason":"timeout","waited_seconds":N}`.
- With `workflow` commands, add `--until worker_done --run <run_id>
  [--after-seq <n>]`: the worker's OSC/`signal` completion event wakes you
  immediately, `--after-seq` replays missed run sequence events at startup
  (worker signals carry `seq`), and `--run` filters to that run. After every
  wake, pass the highest `seq` you have seen as the next `--after-seq` so an
  already-handled worker does not wake you again. `worker_done` requires
  `--run` or a pane list.
- Add `--until idle --idle-for 15m` to also wake when a pane stops changing,
  and `--until change` to wake on any streamed screen change (noisy for long
  tasks). `--until` is repeatable (OR semantics). `--interval` is ignored.
- `--timeout 0` waits forever; the default is 1h. Startup and reconnect
  reconcile once via `/api/attention` and the run sequence.
- `dinotty wait` does **not** observe git. After a wake, check
  `git -C <worktree> log -1 --format=%H` and `git -C <worktree> status --short`
  yourself; a new commit is a review point even if the screen still looks idle.

After handling a wake, read the screen, act, then start a new wait. The old
process has exited.

## 5. Read state and send input

```bash
dinotty screen <pane_id>
dinotty input send <pane_id> 'text'
dinotty input send <pane_id> $'\r'          # Enter
dinotty input send <pane_id> $'\x03'        # Ctrl-C
dinotty input send --force <pane_id> $'1\r' # approve a prompt (after reading it)
dinotty input send --force <pane_id> $'\x1b[A' # Up arrow while on a prompt
```

**Prompt guard**: `input send` (and `/input`, `/api/input`, agent `/run`
`/send`, MCP tools) returns `409 pane_needs_attention` while the pane's visible
tail is an approval prompt or the queued-message editor. Read the screen, pick
the option by text, then resend with `--force`. Never use `--force` blind.

Reading hints: `to proceed?` / `Do you want to…` are approval prompts;
`Bash(`/`Read(`/`Edit(` means work is in progress; `✻ Churned/Cooked for 0s`
means idle. Idle is not completion: check the task list and final summary.
Input can be queued (`Press up to edit queued messages`); send another `\r`.

## 6. Switch model or provider mid-run

Two cases: adjust the model inside the same provider (send keys), or use up the
provider quota and switch providers (recreate the tab; provider env is fixed at
spawn).

To switch the model without losing context:

1. Send `/model` + Enter to open the picker.
2. Select the target by number + Enter, using a real carriage return:
   `dinotty input send <pane> $'2\r'`.
3. A `Switch model?` confirmation appears with the cursor on
   `1. Yes, switch to <model>`; send Enter.
4. Send "Continue the previous task from where it was interrupted" + Enter, and
   confirm the screen enters a working state without an API error.

Notes:

- Choosing `Default` does **not** override a model the session pinned
  explicitly; pick the specific model name (e.g. `deepseek-v4-flash`).
- Old `API Error: 400 …` lines can remain in scrollback; look at the bottom of
  the screen for the new thinking state.
- If input queues, send another Enter.

## 7. Approval policy (the supervisor's core job)

After a wake, read the event and the screen, then:

**Allow** (select by **text**, never by a hard-coded number — prompt option
counts vary, and auto mode is sometimes 2 and sometimes 3; use
`$'N\r'` or `$'\r'` for a Yes/No prompt):

- read-only git: log/show/diff/grep/blame
- `cargo build/test/clippy/fmt`, `pnpm --dir frontend test`
- `sed -n`/`cat`/`ls`/`find`/`grep` reads (editing files inside the agent's own
  worktree is fine)
- `curl` to 589xx; killing a 589xx instance the agent started
- reading the main checkout for docs
- `git add` of specific files and `git commit` on the agent's own branch

Do **not** approve blanket rules such as `git add *` or
`git commit -m ' *`. Approve each specific command instead.

**Deny and report to the user**:

- `git push` in any form (unless long-run supervisor mode explicitly authorized
  it in the brief)
- killing/restarting 8999 or any process the agent did not start
- `rm -rf`, force operations, changes under `/Applications`

**Do not answer user questions**: when an agent asks the user a question (not
a permission prompt), relay it; do not decide for them.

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

Approve with `dinotty input send --force <pane_id> $'N\r'` (select by text;
pass `--force` because the prompt guard refuses blind writes). After
approving, `sleep 3`, confirm with `dinotty screen`, then start a new wait
(carrying the latest `--after-seq` when using `--run`).

## 8. Wrap-up and closing tabs

- Review each new commit (`git -C <worktree> log/diff` / `workspace git
  status`) and update the task list.
- Close a finished tab only when the agent is done (commits + idle + final
  summary) and the user authorized closing it:
  1. `dinotty tabs list` to find the `tab_id` by title/cwd/pane.
  2. `dinotty tabs close <tab_id>`.
  3. Remove that pane from the next `dinotty wait` invocation. There is no
     watcher config file to edit anymore.
- When all tabs are done, stop starting waits and summarize each branch's
  changes and test results.
- Merge/PR/abandon decisions belong to the user; do not delete worktrees on
  your own. If the user has a standing "clean up after merge" authorization,
  confirm `gh pr view --json state` is `MERGED`, then close the tab, run
  `git worktree remove`, and `git branch -D` (squash merges change the SHA).

An agent is **done** when the task list is fully checked (or only wrap-up
remains) and it produced a final summary: what changed, test results, and any
decisions left to the user.

## Common pitfalls

1. **Approval prompts queue.** One wake may expose several pending prompts;
   handle one, then start the next wait.
2. **Do not start a wait before the UI settles.** Screen rendering lags; after
   approving, sleep and confirm with `screen`.
3. **Do not treat "no `esc to interrupt`" as idle during long commands.**
   `cargo test` hides it; combine conditions or use `--until idle`.
4. **Idle is not completion.** Check the task list and final summary; a 429/400
   API error also leaves the screen idle.
5. **`/model` is two steps** and `Default` does not override a pinned model.
6. **Composer queueing**: `Press up to edit queued messages` means send another
   Enter.
7. **Multi-line text becomes multiple submissions.** Keep instructions on one
   line, separated by semicolons.
8. **Approval option numbers change.** Select by text; automated writes to a
   prompt need `input send --force` (otherwise `409 pane_needs_attention`).
   **Worker completion** arrives as the reserved OSC `dinotty:worker` signal
   (or `dinotty signal`); `working` is not a completion wake. Keep
   `--until idle`/`--timeout` as the fallback when a worker cannot signal.
9. **Worktree prompts need the main checkout for docs**; `.claude/` is absent
   inside the worktree.
10. **Port isolation**: only kill 589xx processes you started; never 8999.
11. **Closing a tab**: remove its pane from the next wait command, or that wait
    fails with `UNKNOWN_PANE`.

Related: `cli.md` (commands and error codes), `tabs.md` (tab and
split management), `sessions.md` (screen reading and input),
`supervisor.md` (long-run supervision mode).