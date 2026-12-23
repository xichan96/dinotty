# 时序图插件设计（简化版）

> 状态：Draft，2026-12-22
> 原型：`docs/mockups/agent-workflow-center.html`
> 相关：`skills/dinotty/`、`docs/en/internals/notification-driven-supervision.md`

## 1. 定位

插件只做一件事：**显示协作时序图，点击时序图最上方节点跳转到对应 Agent 的 tab。**

- 不提供新建运行向导、预设卡片、任务/worker 数量选择；
- 不提供独立的聊天/审批面板，不在插件里内嵌终端；
- 不做模式选择菜单、任务拆解或编排引擎；
- 对话、审批、任务拆解都发生在左侧 **Manager 真实终端** 里，由 `/dinotty` skill + Manager agent 负责。

## 2. 核心决策

| 决策 | 说明 |
| --- | --- |
| 使用 `/dinotty` skill 即自动创建时序图 | skill 第一步调用幂等 `dinotty workflow attach --pane $DINOTTY_PANE_ID`，核心在 Manager 右侧插入时序图插件 pane 并创建 run |
| 左侧就是 Dinotty 终端，右侧时序图 | 左侧复用现有 terminal pane，不需要任何额外开发；右侧只是只读时序图插件，通过已有 plugin pane 能力插入到右侧 |
| 时序由 Manager 记录 | Manager 在关键节点调用 `dinotty workflow seq add` 追加事件；插件只渲染，不猜测屏幕内容 |
| 任务由 Manager 讨论后创建 | 用户只给初始想法；Manager 推断模式、给出方案、用户确认后再创建 worker 任务（`dinotty workflow worker add`） |
| Worker Agent 由用户选择，默认当前对话 Agent | Manager 固定为当前对话的 agent；worker 可选用本机已安装的 Claude Code / Codex / opencode / 自定义命令（复用 `dinotty skill status` 的检测），用户选择“默认”时使用当前对话的 agent；插件不提供选择界面，选择发生在 Manager 讨论确认中 |
| 用户只审批 Manager | worker 审批由 Manager 处理；审批对话在 Manager 终端进行 |
| 点击顶部节点跳转 tab | 点击时序图最上方参与者（Manager / worker-N），核心 focus-pane / tabs activate 到对应 tab |
| 不管理 git | worker 自行创建 worktree / 分支；Dinotty 不提供 git 管理或宿主目标 |

## 3. 插件职责（最小）

- 根据绑定的 run / manager pane 读取 manifest 的 `sequence`；
- 渲染时序图（参与者生命线 + 消息箭头 + 时间）；
- 点击最上方参与者节点：调用 `focus-pane` action，跳转对应 Agent tab；
- 点击消息箭头/文字：高亮并显示完整文本（可选）；
- 展开/收起或纵向滚动长时序（只显示最近 N 条 + 可加载更多）；
- 竖屏：横向滚动时序图；
- 空态：`使用 /dinotty skill 后会自动生成时序图`。

不包含：运行看板卡片、注意力收件箱操作按钮、消息输入框、审批按钮、设置页、新建向导。

## 4. 左侧就是 Dinotty 终端（无需额外开发）

- **左侧不做任何新开发**：就是用户原本运行 agent 的普通 Dinotty terminal pane/tab，不新增 Manager 标题、卡片、聊天面板、标签或内嵌终端组件；
- `workflow attach` 只是在当前 tab 的现有 Manager pane 右侧插入时序图插件 pane，不改动左侧终端本身；
- Manager 就是当前对话的 agent（例如 Claude Code），不需要额外指定；
- Manager agent 使用 `/dinotty` skill：
  - 根据之前的对话上下文自动推断模式（单任务 / 并行派发 / 长跑监督 / 展示文件）；
  - 输出执行计划并向用户确认，计划中说明 worker 使用哪个 agent：
    - 默认：与当前对话相同的 agent；
    - 用户可从本机已安装的 agent 中选择（Claude Code / Codex / opencode 等，通过 `dinotty skill status --json` / agent profile 检测），也可按 worker 分别指定；
  - 确认后创建 worker（`workflow worker add --agent <id|default>`），并把过程写入时序（`workflow seq add`）。

## 5. 自动创建时序图流程

1. 用户在任意 agent tab 中使用 `/dinotty` skill；
2. skill 第一步执行：

```bash
dinotty workflow attach --pane "$DINOTTY_PANE_ID"
```

3. 核心：
   - 以当前 pane 作为 Manager，复用或创建 run manifest（`status: discussing | running`，记录 manager `pane_id` / `tab_id` / `agent`）；
   - 若该 tab 已有 workflow 时序图插件 pane，则聚焦它；否则通过 `POST /api/tabs/:tab_id/pane/plugin` 在 Manager pane 右侧插入 `plugin_id=sequence-diagram`，`plugin_options={ run_id, manager_pane_id }`；
   - 广播 `workflow.updated`；
4. 右侧插件 pane 渲染时序图；
5. Manager 在关键节点追加时序事件：
   - 收到用户想法 / 讨论 / 审批对话：`kind: user | message | approval | attention`
   - 派发 worker：`kind: dispatch`
   - worker 完成汇报：`kind: report`
   - 收尾完成：`kind: ok`
6. 点击时序图最上方参与者节点：
   - 节点携带 `pane_id`；
   - 插件调用 `POST /api/workflows/runs/:id/actions { type: "focus-pane", pane_id }`；
   - 核心调用现有 `PUT /api/tabs/:tab_id/pane/:pane_id/activate`（或 `dinotty tabs activate`）聚焦/激活对应 tab。

## 6. 数据契约（run manifest 的 sequence 字段）

```json
{
  "run_id": "run-20261222-01",
  "manager": { "pane_id": "pane-mgr", "tab_id": "tab-mgr", "agent": "claude" },
  "workers": [
    { "id": "w1", "pane_id": "pane-w1", "agent": "claude", "title": "修复 TUI 行间距", "state": "working" },
    { "id": "w2", "pane_id": "pane-w2", "agent": "codex", "title": "补 iTerm2 图片测试", "state": "needs_approval" }
  ],
  "sequence": [
    { "seq": 1, "from": "user", "to": "manager", "kind": "user", "text": "并行处理两件事（初始想法）", "at": "2026-12-22T09:28:00Z" },
    { "seq": 2, "from": "manager", "to": "user", "kind": "message", "text": "建议拆成 2 个任务：… 可以开始吗？", "at": "2026-12-22T09:29:00Z" },
    { "seq": 3, "from": "user", "to": "manager", "kind": "user", "text": "可以，按这个来", "at": "2026-12-22T09:30:00Z" },
    { "seq": 4, "from": "manager", "to": "user", "kind": "ok", "text": "好的，创建 2 个 worker 并派发任务", "at": "2026-12-22T09:30:10Z" },
    { "seq": 5, "from": "manager", "to": "w1", "kind": "dispatch", "text": "派发：修复 TUI 行间距", "at": "2026-12-22T09:31:00Z" },
    { "seq": 6, "from": "w2", "to": "manager", "kind": "approval", "text": "请求审批：pnpm --dir frontend test", "at": "2026-12-22T09:41:00Z" },
    { "seq": 7, "from": "manager", "to": "user", "kind": "attention", "text": "需要确认：允许 worker-2 运行测试？", "at": "2026-12-22T09:41:05Z" }
  ]
}
```

- 参与者：`user`、`manager`、`w1`、`w2`…（从 `workers` 动态获取）；
- `kind` 决定颜色：`user` 蓝色、`approval/attention` 黄色、`ok/report` 绿色、其他灰色；
- 插件按 `sequence` 顺序渲染，不解析终端屏幕；只显示最近 N 条（如 50 条），更早历史可折叠。

## 7. 与左侧终端的分屏关系

- 直接复用 Dinotty 现有分屏：在当前 tab 的原有 terminal pane 右侧插入 `plugin(sequence-diagram)`，左侧终端不改一行代码；
- 不做插件内嵌终端代理，也不做额外的 Manager 聊天/终端界面（避免 xterm 输入输出、resize、IME、重连双份维护）；
- 竖屏：上下分屏（终端在上、时序图在下，可折叠/切换）；
- 用户手动关闭时序图 pane 后，只在下次使用 `/dinotty` skill 时重新打开或按设置提示，不反复自动弹出。

## 8. 需要的核心能力

1. `dinotty workflow attach --pane <pane_id>`（幂等）：创建/复用 run，插入或聚焦时序图 pane；
2. `dinotty workflow seq add <run_id> --from <actor> --to <actor> --kind <kind> --text <text>`；
3. `dinotty workflow worker add <run_id> --title <title> [--agent <profile|default>] [--background]`（Manager 讨论确认后调用；默认新开 worker tab，`--background` 才以后台 PTY 方式运行；缺省 `default` 使用当前对话的 Manager agent；`<profile>` 来自本机已安装检测的 Claude Code / Codex / opencode / 自定义）；
4. `POST /api/workflows/runs/:id/actions { type: "focus-pane", pane_id }`（调用 tabs activate）；
5. 插件 pane 支持 `plugin_options` 传入 `run_id` / `manager_pane_id`，并能读取 run manifest / 订阅 `workflow.updated`；
6. 插件权限：只读 run 状态 / 时序 + 触发 focus-pane；不需要终端写入或审批权限；
7. agent 检测复用现有 `dinotty skill status --json`（返回各 agent 是否安装及 skill 状态），用于计划确认时列出可选的已安装 agent。

## 9. 分阶段

- **Phase 0（原型）**：静态时序图 + 点击顶部节点跳转提示 + 左侧 Manager 终端示意；
- **Phase 1（核心）**：`workflow attach` / `seq add` / `worker add` / `focus-pane`；分屏自动插入时序图 pane；skill 接入 `attach` 与模式推断/确认；
- **Phase 2**：时序图点击消息详情、历史折叠/加载、长跑运行按阶段折叠；权限与多端同步。

## 10. 非目标

- 不做工作流中心/看板/预设向导/设置页作为必需入口；
- 不提供用户直接创建任务或 worker 的界面；
- 不在时序图插件里增加 worker agent 选择器（选择发生在 Manager 讨论确认中，由 skill/CLI 记录到 manifest）；
- 不做插件内嵌终端；
- 不管理 git / worktree / PR / CI；
- 不做自动审批默认策略。
