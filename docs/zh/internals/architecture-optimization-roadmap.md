# 架构优化路线图

| 项 | 内容 |
| --- | --- |
| 状态 | Draft（待评审） |
| 版本 | v0.16 |
| 更新日期 | 2026-12-10 |
| 适用版本 | 0.32.x |
| 范围 | `src/`（服务端）、`src-tauri/`（桌面壳）、`frontend/src/`、CI 与发布流程 |
| 目标读者 | 维护者、贡献者、后续接手的 agent |
| 关联文档 | [Event Bus](./event-bus.md)、[Token 权限系统](./token-system.md)、[审计与 Webhook](./audit-webhook.md)、[贡献指南](../getting-started/contributing.md) |
| 修订记录 | v0.2（2026-12-04）：按 dev 实测修正 B1（143 对 143、路径集合一致）与 F4（26 个整文件豁免，24 个非测试）基线。<br>v0.3（2026-12-04）：修正 F4 基线为 35 个整文件豁免（33 个非测试）——v0.2 的 grep 只匹配单行 `#![allow(...)]`，漏计 9 个多行写法；并记录 F4 三批清理已在 `opt/f4-proxy` 完成。<br>v0.4（2026-12-04）：F4 实际收尾——`attention/mod.rs`、`monitor.rs`、`notification/mod.rs` 的多行豁免清单里仍藏着 `expect_used`，v0.3 记录的“已达成 0”当时并不成立；现已移除并用条目级 `#[expect]` 收口，三个 crate 复核为 0。同时更正第二轮进度行里基于单行 grep 的“26 → 1”。<br>v0.5（2026-12-05）：记录供应链加固（F5）与 SSH 冒烟测试；待办 6 的前置条件已满足。<br>v0.6（2026-12-05）：记录剩余 14 条安全公告的清除，以及冒烟测试查出的 RSA 密钥登录缺陷。<br>v0.7（2026-12-05）：记录 SSH 的三处小缺陷，并按实测数字列出下一批要改的代码。<br>v0.8（2026-12-05）：记录终端 socket 的去重；更正清点里对同步 socket 的描述。<br>v0.9（2026-12-05）：记录前端的错误上报。<br>v0.10（2026-12-05）：记录 Dependabot 那批 PR 的处理、前端漏洞的清除，以及 CI 与 Dependabot 配置的调整。<br>v0.11（2026-12-06）：记录 B1 收尾（共享 builder 全部就位）与 D1 / D4 落地（前端改用生成类型），并更新待办 2、4。<br>v0.12（2026-12-09）：E1 第二季收尾（12 个目标文件全部 <1000，11 个 ≤800；useTerminal 972）；新增 C5 / E5，登记前端剩余 2 个、后端 3 个生产代码 >1000 的文件及收尾验收，并统一第 5 节的行数统计口径。<br>v0.13（2026-12-09）：E5 完成 #511–本批（StatusBar、ServerManagerDialog、EditorPane、TreeRows 等），前端 >1000 行文件清零，按实测刷新 E5 证据与第 5 节两行基线。<br>v0.14（2026-12-09）：E5 收尾——useTerminal、SshHostsPanel、ThemeManager、useSettings、useSplitPane、WorkspaceOverview 六个文件全部拆到 ≤800；实测前端非测试/非词条文件 >800 行为 0。并关闭待办第 9 条（sessions 私有化已由 #472 设计、#473/#474 落地）。<br>v0.15（2026-12-09）：C5 收尾——`session/manager.rs` 1676 → 95 行，Rust 生产代码 >1000 行文件清零；第 5 节与 C5 证据按实测刷新，关闭待办第 7 条（vitest 4 / plugin-vue 6，#519）。<br>v0.16（2026-12-10，审计 `dev` d4519b07）：复核待办 7/8/9 为已完成；C5 的六个目标文件与 `session/manager.rs` 均已拆分，生产代码 >800 行仅剩 `src-tauri/src/autostart.rs`（并行 PR 处理）；大内联测试块外移后，含测试总行数 >1000 的文件降到 1 个。I5 落地模块 owner 表、第二读者评审规则与 CODEOWNERS 补充；第 5 节按实测刷新并列出剩余项。<br>v0.17（2026-12-10，同步 `dev` d64ae58b）：记录架构治理收尾——文件规模全部 ≤800（#521–#528）、架构护栏 #535 接入 CI、状态所有权 ADR #533、覆盖率与基线刷新 #536、REST HTTP 响应体 8/8 类型化（#538/#540，inventory 结论）、SSH resize flaky 修复（#542）；第 5 节与待办第 4 条按实测更新。 |

---

## 目录

- [0. 摘要](#0-摘要)
- [1. 背景与目标](#1-背景与目标)
- [2. 评估方法与优先级](#2-评估方法与优先级)
- [3. 优化项清单](#3-优化项清单)
- [4. 分阶段路线图](#4-分阶段路线图)
- [5. 度量与验收](#5-度量与验收)
- [6. 风险与非目标](#6-风险与非目标)
- [7. 需要保留的现有设计](#7-需要保留的现有设计)
- [附录 A：证据索引](#附录-a证据索引)
- [附录 B：术语](#附录-b术语)

---

## 0. 摘要

当前架构的能力与纪律明显高于普通个人项目：pane 抽象、事件总线、token 路径级 scope、快照原子写、契约测试、多平台发布流水线都已就位。主要问题不在"缺少设计"，而在**设计没有被结构强制**：

1. **两个手写 Router 已经漂移**：`src/main.rs` 与 `src-tauri/src/embedded_server/router.rs` 各维护一份路由表，后者注释自认是拷贝；parity 测试只钉住子集。
2. **组合根中心化**：`AppState` 25+ 字段、34 个 `impl FromRef<AppState>`，大量 tuple extractor 把依赖关系藏进类型组合里。
3. **跨端契约靠人肉同步**：布局在 Rust 侧是 `serde_json::Value`，前端才是真相源；没有生成的 TS 类型或机器可读 API schema。
4. **质量门有缺口**：主 CI 不跑 ESLint、不跑前端单测、Rust 检查不含 `--workspace`；`unwrap_used` 在多个文件被整文件放行。
5. **前端缺少服务层边界**：152 个 composable、30 个手写 API 函数、11 处裸 `fetch`，巨型文件（最大 2552 行）持续增长。

本路线图的原则是**先加护栏、再做搬运**：每个阶段都产出可回滚的独立变更，不进行大爆炸式重写。

---

## 1. 背景与目标

### 1.1 现状基线

2026-12-10 按 `dev` d4519b07 实测：

| 指标 | 数值 |
| --- | --- |
| Rust 代码 | `src/` ≈ 66.4k 行，`src-tauri/src` ≈ 6.5k 行 |
| 前端代码 | `frontend/src` ≈ 160.8k 行 / 998 个 `.ts` + `.vue` 文件 |
| Rust 测试 | 1250 处 `#[test]` / `#[tokio::test]`，15 个集成测试文件 |
| 前端测试 | 337 个测试文件（vitest） |
| 提交 | 1912 次，10+ 贡献者；同一维护者的两个作者身份（`ChenXi` / `XiChan`）合计 1647 次 |
| 发布 | GitHub Actions 打包桌面端 + server deb，含签名/公证与 glibc 下限校验 |

### 1.2 目标

- **降低变更成本**：新增一个 API/面板时，需要理解和修改的位置可预期。
- **降低交接成本**：边界、所有权、契约能从代码和文档直接读出，而不是依赖作者记忆。
- **把已有纪律变成门禁**：测试、lint、契约校验进入 CI，而不是靠自觉。
- **不改产品行为**：本路线图不包含功能变更；所有重构以现有测试为安全网。

### 1.3 非目标

- 不重写服务端，不更换 axum / Vue / Pinia / Tauri。
- 不为了"看起来像大厂"引入抽象层；每项优化必须有可度量的收益。
- 不引入数据库（除非第 3.H 节的决策门槛被触发）。
- 不在本阶段做性能优化；当前优先正确性与可维护性。

---

## 2. 评估方法与优先级

### 2.1 证据来源

每个问题必须至少满足一项：有 `file:line` 证据、有 CI 配置证据、有可复现的漂移/失败。禁止仅凭"感觉不规范"立项。

### 2.2 优先级定义

| 级别 | 含义 | 处理时限 |
| --- | --- | --- |
| **P0** | 正确性/安全风险，或已发生结构性漂移 | 下个迭代内 |
| **P1** | 显著抬高变更成本，或质量门失效 | 1 个月内 |
| **P2** | 可维护性/可观测性改善 | 排期处理 |
| **P3** | 记录在案，暂不处理 | 无 |

### 2.3 工作量

`S` ≤ 1 天，`M` ≤ 3 天，`L` > 3 天（按单人估算）。

### 2.4 实施原则

1. **Strangler（绞杀者）**：新路径先与旧路径并存，用测试保证等价，再删除旧路径。
2. **护栏先行**：能写成测试/CI 检查的约束，优先写检查，再改代码。
3. **单向依赖**：`frontend → HTTP/WS 契约 → server`；不允许前端反向定义后端类型。
4. **每项独立可回滚**：一个 PR 只做一件事，禁止"顺手重构"。

---

## 3. 优化项清单

### A. 组合根与依赖注入

#### A1 · 用领域子状态替代 tuple extractor（P0 / M）

- **证据**：`src/app_state.rs:21` 的 `AppState` 有 25+ 字段；同文件有 34 个 `impl FromRef<AppState>`，其中大量 `(A, B)`、`(A, B, C)` tuple 实现（如 `(PluginManagerState, SettingsState, SubscriptionRegistry)`）。
- **影响**：handler 签名看不出真实依赖；新增字段会扩散到所有 tuple；任何人可取任意状态，模块边界失效。
- **方案**：
  1. 为每个领域定义具名上下文，如 `SessionCtx { manager, settings }`、`PluginCtx { plugins, settings, subscriptions }`。
  2. 保留单一 `AppState` 作为组合根，但 `FromRef` 只实现到具名结构体，删除 tuple 实现。
  3. handler 参数从 `State<(A, B)>` 改为 `State<SessionCtx>`。
- **验收**：`grep -c 'impl FromRef<AppState>'` 中 tuple 形式为 0；`cargo clippy --workspace --all-targets` 通过。
- **风险**：改动面广但机械，建议按模块分批（tabs → workspace → plugin → settings）。

#### A2 · workspace 级 lint 策略（P1 / S）

- **证据**：`Cargo.toml:95` 的 `[lints.clippy]` 只作用于根包 `dinotty-server`；没有 `[workspace.lints]`，`src-tauri` 与 `cli` 不继承 `pedantic` / `unwrap_used` / `expect_used`。
- **影响**：桌面壳与 CLI 的代码质量门弱于服务端；同一仓库两套标准。
- **方案**：迁移为 `[workspace.lints.clippy]`，各成员加 `[lints] workspace = true`；对历史违规用**定向** `#[allow]` 并附理由与 issue 链接，禁止整文件放行。
- **验收**：三个包均继承同一 lint 集；新增整文件 `allow` 需要 PR 说明。

### B. 路由与双端一致性

#### B1 · 统一后端 Router 构造（P0 / L）

- **证据**：`src/main.rs` 与 `src-tauri/src/embedded_server/router.rs:45` 各维护一份 **143 条** 的平铺路由表；2026-12-04 实测两份**路径集合完全一致**（差异为 0），但 handler 装配与两端 `AppState` 不同；`router.rs` 仍带 "Keep in sync with `src/main.rs`" 的注释，`tests/router_parity.rs:1-12` 里的 128/121 数字已过时。
- **影响**：主要成本是重复维护——新增路由要改两处，漏改没有编译错误；路径集合暂时一致不代表 HTTP 方法、中间件、body limit 一致，也没有机制阻止下一次漂移；parity 测试只覆盖白名单子集。
- **方案**：
  1. 在 `dinotty_server` 暴露按域拆分的 route-group builder（`tabs::router()`、`workspace::router()` 等），作为唯一路由真相源。
  2. 桌面壳只叠加 desktop-only 路由（静态资源、原生能力）并**显式覆盖**自有 handler（auth/token），不再复制整表。
  3. 两端 `AppState` 类型不同（server 的 `AppState` 在二进制 crate，desktop 在 `src-tauri`），先做 builder 的参数化/适配层，不急着合并 state。
  4. parity 测试改为断言同一 builder 的产物 + 显式 override 列表，而不是手工列表。
- **验收**：仓库中只有一处主路由表；`router.rs` 的整表拷贝删除；CI 有路由集合与 override 列表的一致性检查。
- **风险**：路径集合当前一致，机械去重风险低于原估计；主要成本在 handler 装配差异与两套 state，建议按域分批迁移，不做一次性替换。

#### B2 · 路由按域 `nest`，而不是平铺（P1 / M）

- **证据**：`src/main.rs` 中 0 个 `.nest(`，所有 `/api/tabs/*`、`/api/workspace/*`、`/api/auth/*` 混在同一张表里。
- **影响**：领域边界只在 URL 里，不在代码结构里；中间件无法按域施加。
- **方案**：`tabs::router()`、`workspace::router()`、`auth::router()` 各自返回子 Router，组合根只负责 `merge`/`nest`；鉴权、body limit、CORS 按域配置。
- **验收**：每个领域一个 `router()` 函数；组合根行数显著下降；路由行为由现有集成测试覆盖。

#### B3 · 路由契约测试扩展（P1 / S）

- **证据**：`tests/router_parity.rs` 目前是手工维护的 `SHARED` 列表。
- **方案**：B1 完成后改为基于 builder 的快照测试；未列入 shared 的路由必须显式标注 `desktop_only` / `server_only`。
- **验收**：新增路由若只挂一端，CI 失败并给出明确提示。

### C. 领域状态与会话核心

#### C1 · 拆分 `SessionManager`（P1 / L）

- **证据**：`src/session/manager.rs:86` 同时持有 `sessions`、`sync_clients`、`active_pane_id`、`tab_layouts`、`tab_workspaces`、`tab_order`、`pending_ssh_auth`、`event_bus`、快照通道，并依赖 `lifecycle` 锁的全局顺序维持一致性（`manager.rs:99-106` 注释）。
- **影响**：共享可变状态接近复杂度上限；任何新字段都要重新论证锁序；测试难以隔离。
- **方案**：按生命周期拆为 `SessionRegistry`（PTY/SSH 会话）、`TabLayoutStore`（布局与顺序）、`SyncHub`（WS 客户端）、`Snapshotter`；`SessionManager` 退化为组合与事务协调器。
- **验收**：每个子组件有独立单元测试；`lifecycle` 锁覆盖范围缩小并在文档中重新定义锁序。
- **风险**：高。必须先在 C2 完成布局类型化，且依赖 A1。

#### C2 · 布局从 `serde_json::Value` 改为强类型（P0 / M）

- **证据**：`src/session/snapshot.rs:54` 的 `TabSnapshot.layout: serde_json::Value`；后端 `src/` 中 161 处 `serde_json::Value`；布局的真实语义由 `frontend/src/types/pane.ts` 定义，前端另有一套历史迁移（`pane.ts:88` `migrateTab`、`:151` `migratePreviewToLeaf`）。
- **影响**：后端无法校验布局；前后端各写一套迁移；字段拼写错误只在运行时暴露。
- **方案**：
  1. 在 Rust 定义 `PaneLayout` tagged enum（`#[serde(tag = "type")]`），与 TS 类型一一对应。
  2. 反序列化时做版本迁移；未知字段/未知 kind 明确报错或降级。
  3. 通过 D1 生成 TS 类型，前端删除手写镜像。
- **验收**：布局字段在 Rust 侧强类型；`session.json` 旧数据可迁移；非法布局有明确错误。
- **风险**：与前端 `pane.ts` 的枚举必须逐字段对齐；先用快照样本做迁移测试。

#### C3 · 锁序与并发不变量测试（P2 / S）

- **证据**：`manager.rs:99-106` 已用注释记录"lifecycle 锁与 per-session 锁永不同时持有"。
- **方案**：把注释升级为 `debug_assert`/受 feature 控制的检查；对关键路径补并发测试（`snapshot_concurrency_tests.rs` 已是良好起点）。
- **验收**：锁序规则有可执行检查；新增并发测试覆盖快照与关闭竞态。

#### C4 · 持久化迁移机制统一（P1 / S）

- **证据**：settings 已有 `CURRENT_SETTINGS_VERSION` 与 `migrate_settings`（`src/settings/io.rs:102`），但 `session.json` 只有 `SNAPSHOT_VERSION = 1`（`src/session/snapshot.rs:23`），没有迁移分派结构。
- **方案**：抽出通用 `VersionedDocument` 读取流程：读版本 → 逐级迁移 → 校验 → 原子写；settings 与 snapshot 共用。
- **验收**：两个持久化文件都有显式迁移函数与旧版本测试样本。

#### C5 · 拆分其余后端大文件（P2 / M）

- **证据（2026-12-09，`main` 8ed0142e）**：Rust 共 9 个文件总行数 >1000——`src/session/manager.rs` 1676、`src/ws/sync.rs` 1223、`src-tauri/src/autostart.rs` 1195、`src/update_check.rs` 1177、`src/session/mod.rs` 1177、`src/proxy/relay.rs` 1169、`src-tauri/src/main.rs` 1102、`src/settings/themes.rs` 1085、`src/settings/locales.rs` 1059。按生产代码（首个 `#[cfg(test)] mod tests` 之前）计算，仍 >1000 的只有 3 个：`session/manager.rs` 1676、`session/mod.rs` 1177、`src-tauri/src/main.rs` 约 1047；其余文件的总行数主要由内联测试贡献（生产部分约 542–824 行）。
- **证据（2026-12-10 审计，`dev` d4519b07）**：C5 的六个目标文件与 `session/manager.rs` 均已拆分——`session/manager.rs` 1676 → 95（#521，其余职责拆到 `session/layout_registry.rs`、`sync_fanout.rs`、`snapshot_debouncer.rs` 与 `session/manager/*.rs`）；`session/mod.rs` 1177 → 236（#515）；`src-tauri/src/main.rs` 1102 → 396（#516，Tauri command 层已进 `src-tauri/src/commands/`）；`ws/sync.rs` 1223 → 543（Mission Control 分派拆到 `ws/sync_mc.rs`）；`workspace/handlers.rs` 811 → 621（写操作拆到 `workspace/mutations.rs`）；`auth/mod.rs` 808 → 442（来源校验拆到 `auth/origin.rs`；后三者同属 #525）；`plugin/manager.rs` 830 → 106（#524）。按生产代码口径，>1000 行为 **0**；>800 行只剩 `src-tauri/src/autostart.rs` 1046（另有并行 PR 处理）。纯测试文件中 >800 行的有 4 个（`auth/tests.rs` 903、`settings/tests/themes.rs` 833、`workspace/tests.rs` 821、`settings/tests/remote_servers.rs` 803），按口径不计入生产行数。大内联测试块外移（#522 / #523 / #526 / #527）后，含测试总行数 >1000 的文件从 9 个降到 **1** 个（`autostart.rs`）。
- **影响（拆分前）**：`session/mod.rs` 的 1177 行里约 950 行是单个 `impl Session` 块（`mod.rs:202-1151`），客户端接入、命令循环、生命周期与恢复都在其中；`src-tauri/main.rs` 主要是 Tauri command 层（PTY spawn/write/resize/claim/snapshot/kill、`tauri_fetch`、上传下载与文件选择、拖拽剪贴板）叠加启动装配。两者都是改动必经点，单文件过大让锁序与平台差异更难审查；`manager.rs` 的拆分由 C1 跟踪。
- **方案**：
  1. C1 仍优先；`manager.rs` 的拆分按 C1 的方案与依赖执行，不重复开项。
  2. `session/mod.rs`：补特征测试后，把 `impl Session` 按客户端接入/命令处理、生命周期与关闭、恢复与快照拆成子模块，`mod.rs` 保留类型定义与 re-export。
  3. `src-tauri/src/main.rs`：把 Tauri command 层按 PTY、文件/上传、网络与窗口命令拆成 `commands/*` 子模块，`main.rs` 只保留启动装配；平台专用代码以 CI 的 Windows/Linux job 为准。
  4. 大内联测试块（≥约 120 行）移入同目录独立测试文件；生产行数验收不变，外移不改变生产规模，但改善可维护性。总行数靠内联测试越线的文件（`ws/sync.rs`、`autostart.rs`、`update_check.rs`、`relay.rs`、`themes.rs`、`locales.rs`）已按此处理（见 2026-12-10 条目），不为凑指标拆生产代码。
  5. 每个文件一个 PR，先补特征测试再移动，行为零变化；`manager.rs` 必须等 C2 与 C3 的并发测试就位。
- **验收**：Rust 生产代码 >1000 与 >800 行的文件均为 0（#528 拆完 `autostart.rs` 后达成）；纯测试文件 >800 行与含测试总行数在文档中显式登记；`cargo clippy --workspace --all-targets` 与全量测试通过。
- **风险**：中高。`session/mod.rs` 触及锁序与恢复路径，`src-tauri/main.rs` 的平台分支在本机只编译一个平台，必须依赖 CI 的 Windows job；按文件分批，不做一次性搬迁。

### D. 跨端契约

#### D1 · Rust → TS 类型生成（P0 / M）

- **证据**：没有 `ts-rs`/`typeshare`/`schemars` 依赖；前端 `types/` 与后端 `types.rs` 手工镜像；`src/openapi.rs` 实际是"Open API（会话读写）"的 handler，不是 OpenAPI 规范。
- **影响**：契约变更靠人肉同步，是本项目最系统性的维护成本来源。
- **方案**：选 `ts-rs`（侵入小）为 `PaneLayout`、tab/session DTO、WS 消息派生 TS；生成物提交到 `frontend/src/types/generated/`，CI 校验"重新生成后无 diff"。
- **验收**：至少布局、tab、WS 三类消息由生成物定义；手写镜像删除；CI 有生成物一致性检查。

#### D2 · 统一 API 错误模型（P1 / M）

- **证据**：handler 普遍返回 `(StatusCode, Json<serde_json::Value>)`（如 `src/openapi.rs:15-22`）；仅少数模块有自定义错误枚举（`src/tabs/service.rs:19`、`src/workspace/viewer.rs:48`）。
- **影响**：错误码/错误体格式不统一；前端 `apiError.ts` 需做兼容分支；审计与日志难以聚合。
- **方案**：定义 `AppError`（含 code、message、details、status），实现 `IntoResponse`；新代码必须使用；旧 handler 按域逐步替换。不引入 `anyhow`（保持依赖轻量），可用 `thiserror` 派生。
- **验收**：错误响应有稳定 schema；前端只保留一个解析路径；新增错误类型不需要写响应拼装。

#### D3 · 机器可读 API 契约（P2 / M）

- **证据**：有 `src/openapi.rs` 但无 OpenAPI spec；API 文档为手写（`docs/zh/api/*`）。
- **方案**：用 `utoipa` 或手写 `openapi.json` 覆盖公开 API；文档站从 spec 渲染；`/api/sessions` 等公开接口优先。
- **验收**：公开 API 有 spec 且与路由 parity 测试联动；文档不再手工维护字段表。

#### D4 · WS 消息类型共享（P1 / S）

- **证据**：后端 `src/ws/types.rs`、`src/ws/sync.rs`（1201 行）与前端 `useSyncWebSocket.ts`（958 行）各自定义消息形状。
- **方案**：复用 D1 生成机制；消息加 `type` 判别字段与版本号；未知消息按"忽略并记录"处理。
- **验收**：WS 消息类型来自生成物；新增消息只需改 Rust 一处。

### E. 前端架构

#### E1 · 拆分巨型模块（P1 / L）

- **证据**（行数）：`useTerminal.ts` 2552、`OutlinePanel.vue` 1618、`GeneralTab.vue` 1573、`useAppCore.ts` 1556、`PluginsTab.vue` 1425、`TabBar.vue` 1276、`TerminalPane.vue` 1271。
- **影响**：单文件承担过多职责，改动冲突概率高，测试只能覆盖外层行为。
- **方案**：按职责拆分（如 terminal：输入编码 / 尺寸与 fit / 选区与剪贴板 / 链接处理 / 搜索）；每次拆一个文件，先补特征测试再移动代码；目标新增文件 ≤ 800 行。
- **验收**：存量 > 1000 行文件数量逐季度下降；拆分后原测试全绿。

#### E2 · 统一前端 API 服务层（P1 / M）

- **证据**：30 个 `export async function api*`，11 处裸 `fetch(`，基础封装仅在 `frontend/src/composables/apiBase.ts:341`。
- **影响**：鉴权、错误处理、超时、重试逻辑分散；换 base URL / 加 request id 需要全量搜索。
- **方案**：建立 `frontend/src/api/`：`client.ts`（唯一 fetch 出口）+ 按域模块（tabs/workspace/auth/plugin）；所有调用返回生成类型（依赖 D1）；禁止组件内裸 `fetch`，用 ESLint 规则约束。
- **验收**：`grep 'fetch(' frontend/src` 只命中 `api/client.ts`（插件运行时等明确例外需注释）。

#### E3 · 去重与共享工具（P2 / S）

- **证据**：`genPaneId` 在 `useAppCore.ts:629` 与 `useDetachedTab.ts:135` 各有一份；`apiPaneId` 推导逻辑在多个预览组件重复。
- **方案**：抽到 `utils/id.ts` / `utils/workspace.ts`；配合 E2 清理。
- **验收**：重复实现为 0；有单元测试。

#### E4 · 明确 Pinia 与 composable 的边界（P2 / S）

- **证据**：18 个 Pinia store 与 152 个 composable 并存，没有书面规则说明何时用哪个。
- **方案**：在贡献指南中约定：跨组件持久状态 → Pinia；组件生命周期内的行为/资源 → composable；服务端数据 → API 层 + query composable。
- **验收**：新增状态有明确归类；评审清单包含此项。

#### E5 · 前端大文件收尾（P2 / M）

- **证据（2026-12-09，已完成）**：E5 覆盖 #511–本批。前两批拆完 `StatusBar.vue` 1012 → 296、`ServerManagerDialog.vue` 1007 → 474、`EditorPane.vue` 911 → 756、`TreeRows.ts` 892 → 711，以及 `useNotification`、`CsvPreview`、`usePluginLoader`、`useSyncWebSocket`、`useDebugRecorder` 等 800–1000 行文件。本批收尾六个文件：`useTerminal.ts` 972 → 794（textarea/IME 处理、服务端消息分发、鼠标模式探测移到 `terminalTextareaHandlers.ts` / `terminalServerMsg.ts` / `terminalMouseMode.ts`）、`SshHostsPanel.vue` 891 → 552（样式移到 `SshHostsPanel.css`）、`ThemeManager.vue` 874 → 666（样式移到 `ThemeManager.css`）、`useSettings.ts` 863 → 635（类型与键盘默认值移到 `settingsTypes.ts`）、`useSplitPane.ts` 854 → 705（拖拽重排移到 `splitPaneReorder.ts`）、`WorkspaceOverview.vue` 816 → 697（resizer 移到 `useWorkspacePaneResizer.ts`）。脚本实测（排除 `__tests__`、`*.test.ts`、`*.spec.ts` 与 `composables/i18n/*`）前端 >800 行文件为 **0**，最大 `App.vue` 800。`i18n/en.ts` / `i18n/zh.ts` 是词条字典，不计入。
- **影响**：`StatusBar` 同时承担状态派生、通知角标与菜单；`ServerManagerDialog` 同时承担服务器增删改、凭据与中继配置。两处都是多特性交汇点，改动冲突概率高；800–1000 行区间里的 `useNotification`、`useSyncWebSocket`、`usePluginLoader` 也承担跨面板职责，值得优先观察。
- **方案**：
  1. 先把 `StatusBar.vue` 的状态派生/通知角标/菜单拆分，补齐现有外观与交互测试。
  2. 再拆 `ServerManagerDialog.vue` 的列表、表单、凭据与中继配置区块。
  3. 800–1000 行文件不批量处理，按改动频率与职责混杂度逐个拆；每次一个 PR，先补特征测试，新增文件 ≤800 行。
- **验收**：前端非测试、非词条文件 >800 行为 0；新增文件 ≤800 行；全量 vitest 与生产构建通过。

### F. 质量门

#### F1 · CI 增加 ESLint（P0 / S）

- **证据**：`frontend/eslint.config.js` 存在，`package.json` 有 `lint` 脚本，但所有 workflow 中都没有执行 ESLint。
- **方案**：主 CI 增加 `pnpm lint`；存量问题一次性修复或按目录加临时忽略，并记录退出计划。
- **验收**：PR 无法合入 lint 失败。

#### F2 · 前端单测进入 Linux 主 CI（P0 / S）

- **证据**：`pnpm test` 只出现在 `windows-ci.yml:100`（自托管 Windows）；`ci.yml` 只跑 `vue-tsc` 与 `build`。
- **影响**：PR 在 Linux/开源贡献者环境不跑 296 个测试文件；自托管 runner 不可用时门禁直接失效。
- **方案**：`ci.yml` 的 frontend job 增加 `pnpm test`；如需缩短时间，先按目录分片，不要跳过。
- **验收**：Linux CI 上 `pnpm test` 为必需检查。

#### F3 · Linux CI 的 Rust 检查覆盖整个 workspace（P0 / S）

- **证据**：`ci.yml:71` 为 `cargo clippy -- -D warnings`，`:74` 为 `cargo test --all-targets`，均未带 `--workspace`；Windows job 才使用 `--workspace --all-targets`。
- **影响**：`src-tauri`、`cli` 在 Linux PR 上未被 clippy/test 覆盖。
- **方案**：统一为 `cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace --all-targets`。
- **验收**：三个包在 Linux CI 中均被检查。

#### F4 · 收紧 `unwrap`/`expect` 豁免（P1 / M）

- **证据（v0.3 修正）**：`src` 中 **1428 处** `unwrap`/`expect`；**35 个文件**带整文件 `allow(clippy::unwrap_used, ...)`，其中 **33 个非测试文件**，覆盖 `src/` 167 个 Rust 文件的 21%。v0.2 的 26/24 只统计了单行 `#![allow(...)]`，漏计 9 个多行写法：`agent.rs`、`auth/mod.rs`、`events/bridge.rs`、`events/webhook.rs`、`mcp/{resources,server,tools}.rs`、`token.rs`、`ws/mod.rs`。按生产代码（`#[cfg(test)]` 之前）统计，实际 panic 点约 120 处，集中在 `proxy/relay.rs`（45，含测试）、`proxy/mod.rs`（25）、`proxy/external.rs`（22）、`proxy/rewrite.rs`（16）、`main.rs`（19）；`themes.rs`、`locales.rs`、`settings/mod.rs`、`mcp/*`、`token.rs`、`events/bus.rs`、`ws/mod.rs`、`plugin/crypto.rs`、`plugin/install_git.rs` 等文件的 `unwrap` 全部位于测试模块，其 allow 与 `lib.rs` 的 `cfg(test)` 豁免重复，可直接删除。
- **方案**：分三批清理——① 删除零违规文件与测试模块的冗余 allow；② proxy 模块（53 处）；③ settings/plugin/main/其余模块（约 67 处）。对不可失败的场景改用 `unwrap_or_else(PoisonError::into_inner)` 或带不变量说明的 `expect`，并用条目/函数级 `#[expect(clippy::expect_used, reason = "...")]` 收窄豁免；禁止新增大范围 allow。`rewrite.rs` 的固定正则字面量收敛到 `static_regex()` 单一 panic 点；bin target 使用自己的 `cfg_attr(test, allow(...))`，不依赖 `lib.rs`。
- **进展**：三批已在 `opt/f4-proxy` 完成（生产代码整文件 allow 为 0，测试专用豁免仅剩 `lib.rs` / `main.rs` 的 `#![cfg_attr(test, allow(...))]`）；改动只替换 panic 表达式与豁免范围，行为零变化。
- **验收**：生产代码整文件 allow 为 0；CI 对新增 `unwrap` 报警——`ci.yml` 已运行 `cargo clippy --workspace --all-targets -- -D warnings`，workspace lints 已将 `unwrap_used`/`expect_used` 设为 `warn`，二者叠加即为门禁，无需额外配置。

#### F5 · 依赖与供应链治理（P1 / S）

- **证据**：无 Dependabot/Renovate 配置，无 `cargo-deny`/`cargo-audit`；部分 action 已按 SHA 固定（良好），但仍混用 tag。
- **方案**：启用 Dependabot（cargo + npm + actions）；CI 增加 `cargo-deny`（advisories/licenses/bans）；GitHub Actions 全部固定到 SHA。
- **验收**：安全公告可在 CI 中发现；依赖升级有自动 PR。

#### F6 · 覆盖率基线（P2 / M）

**暂缓（2026-12-08，用户决定）**：本轮不投入，时间优先给 D3 完整 parity 与 sessions 私有化。

- **方案**：用 `cargo llvm-cov` 与 `vitest --coverage` 产出报告，先只报告不设门禁；稳定后对核心模块（session/token/workspace）设下限。
- **验收**：PR 可看到覆盖率变化；核心模块有基线数字。

#### F7 · 测试分层与 flaky 治理（P2 / M）

**暂缓（2026-12-08，用户决定）**：本轮不投入，时间优先给 D3 完整 parity 与 sessions 私有化。

- **证据**：测试数量充足，但集成测试与前端组件测试共用一个 `test` 命令，缺少快/慢分层；`scripts/repro-*.mjs` 显示曾出现难以复现的问题。
- **方案**：拆 `test:unit` / `test:integration`；对 flaky 测试打标签并单列；复现脚本沉淀为回归测试后删除。
- **验收**：主 CI 只跑稳定集；flaky 有 owner 与修复期限。

### G. 可观测性

#### G1 · 结构化请求追踪（P1 / S）

- **证据**：日志调用约 287 处，但没有统一的请求级 span/request id；`tower-http` 已引入，可加 `TraceLayer`。
- **方案**：为 HTTP/WS 加 `TraceLayer`，span 字段包含 `pane_id`、`tab_id`、`request_id`、`client_ip`；错误日志带同一 `request_id`。
- **验收**：一次请求的日志可串联；排障不再依赖时间戳猜测。

#### G2 · 指标端点（P2 / M）

- **证据**：无 metrics/prometheus/opentelemetry 依赖；`monitor.rs` 只做主机指标采集。
- **方案**：可选 feature 暴露 `/metrics`：活跃 PTY/SSH 会话数、WS 连接数（按角色）、事件总线丢弃计数、快照写入耗时、API 5xx 计数。
- **验收**：关键资源有 gauge/counter；可据此发现慢客户端与泄漏。

#### G3 · 健康检查分层（P2 / S）

- **方案**：区分 liveness（进程存活）与 readiness（配置可读、路由就绪）；发布脚本与 systemd 使用正确探针。
- **验收**：启动失败不会被误判为健康。

#### G4 · 前端错误上报统一（P2 / S）

- **方案**：统一 `window.onerror` / `unhandledrejection` / Vue `errorHandler` 出口，带上 app 版本与当前 pane 上下文；避免各组件自行 `console.error`。
- **验收**：前端异常有一个可查询的出口。

### H. 存储与状态边界

#### H1 · 持久化边界文档化（P2 / S）

- **证据**：settings 与 session snapshot 为 JSON 文件，使用原子写（`src/session/snapshot.rs:144` 等），但 `history`、`audit`、`tokens` 各有自己的读写方式。
- **方案**：写一份"持久化清单"：文件、schema 版本、迁移函数、原子写方式、损坏时的降级策略；统一实现。
- **验收**：新增持久化数据必须登记；损坏场景有测试。

#### H2 · 是否引入 SQLite 的决策记录（P2 / S）

- **触发条件**（满足任一才考虑）：历史/审计需要跨维度查询；单文件超过 100 MB 或启动读取超过 500 ms；需要事务级一致性。
- **方案**：先写 ADR 记录触发条件与候选方案，不提前实现。
- **验收**：ADR 存在；未触发前不引入新数据库依赖。

### I. 协作与治理

#### I1 · `CONTRIBUTING.md`（P1 / S）

- **证据**：仓库无 `CONTRIBUTING.md`；规范散落在 README、PR 模板与 `docs/en/internals/dev-map.md`。
- **内容**：分支模型（`dev` → `main`）、Conventional Commits、提交信息语言、测试/lint 要求、端口隔离约定（`589xx`）、禁止触碰用户运行实例。
- **验收**：新贡献者按文档可完成一次 PR。

#### I2 · ADR 目录与模板（P2 / S）

- **方案**：`docs/adr/NNNN-title.md`，模板含 Context / Decision / Consequences / Alternatives；首批记录：双 Router 统一、类型生成方案、SQLite 门槛。
- **验收**：重大架构决策可在仓库中追溯。

#### I3 · 文档双语 parity 检查（P2 / M）

- **证据**：`docs/zh/internals` 有 7 篇，`docs/en/internals` 有 6 篇（不含本文档）；本文档暂无英文镜像。
- **方案**：文档站构建时检查 zh/en 文件集合差异；允许显式 `translation-pending` 标记。
- **验收**：差异可见，不再靠人工记忆。

#### I4 · 评审清单与 CODEOWNERS（P2 / S）

- **方案**：PR 模板加入清单：契约是否生成、是否新增整文件 allow、是否跑前端测试、是否更新文档；添加 `CODEOWNERS`（即使当前只有一人，也固定责任边界）。
- **验收**：PR 模板可勾选；关键目录有 owner。

#### I5 · 降低 bus factor（P2 / 持续）

- **证据**：按作者名统计，1912 次提交中 `ChenXi` 1091 次、`XiChan` 556 次；这是同一维护者的两个本地身份，合计约 86%。
- **方案**：模块 owner 表 + "第二读者"评审；把 `dev-map.md` 从 worktree 临时简报升级为长期架构导览（去掉机器特定路径）。
- **进展（2026-12-10）**：`CONTRIBUTING.md` 的第二读者规则、PR 模板四项清单、`docs/en/internals/dev-map.md` 与 `docs/zh/internals/dev-map.md` 的模块 owner 表、`CODEOWNERS` 核心模块覆盖已落地。第二读者仍为“待指定”，需要有人实际承担后才算降低 bus factor。
- **验收**：每个核心模块至少有一名非原作者能独立改动并评审。

---

## 4. 分阶段路线图

> 每个阶段结束必须满足退出条件；未满足不进入下一阶段。

### Phase 0 · 护栏（约 2–3 天）

| 项 | 内容 |
| --- | --- |
| 包含 | F1、F2、F3、A2、I1 |
| 目标 | 让现有纪律变成 CI 门禁，不改业务代码 |
| 退出条件 | Linux CI 跑 ESLint + 前端单测 + workspace clippy/test；lint 策略统一；CONTRIBUTING 合并 |
| 风险 | 存量 lint 失败可能较多，先按目录临时忽略并登记退出计划 |

### Phase 1 · 契约与状态模型（约 1 周）

| 项 | 内容 |
| --- | --- |
| 包含 | C2、D1、D2、D4 |
| 目标 | 布局、tab、WS 消息成为强类型单一真相源；错误响应统一 |
| 退出条件 | 生成物进入仓库且 CI 校验无 diff；前端手写镜像删除；错误 schema 稳定 |
| 依赖 | 无（可与 Phase 0 并行） |

### Phase 2 · 组合根与路由收敛（约 2–3 周）

| 项 | 内容 |
| --- | --- |
| 包含 | A1、B1、B2、B3、C1、C4、F4 |
| 目标 | 一个路由真相源、具名依赖注入、SessionManager 拆分、unwrap 收口 |
| 退出条件 | 双 Router 合并；`build_router` 唯一；tuple extractor 为 0；`SessionManager` 拆出 `LayoutRegistry` / `SyncFanout` / `SnapshotDebouncer`，`sessions` 与 `active_pane_id` 作为聚合根留在原处（见待办第 9 条） |
| 依赖 | Phase 1 的强类型布局 |
| 风险 | 最高。B1 与 C1 必须分 PR、分批迁移；每批保持测试全绿 |

### Phase 3 · 前端结构（约 2–4 周，可与 Phase 2 并行）

| 项 | 内容 |
| --- | --- |
| 包含 | E1、E2、E3、E4 |
| 目标 | 服务层唯一出口；巨型文件下降；状态归类有规则 |
| 退出条件 | 裸 `fetch` 仅存在于 `api/client.ts`；E1 第二季已完成（12 个目标文件全部 <1000，11 个 ≤800）；新增文件 ≤800 行 |
| 依赖 | Phase 1 生成类型 |

### Phase 4 · 可观测性与治理（持续）

| 项 | 内容 |
| --- | --- |
| 包含 | G1–G4、H1–H2、I2–I5、F5–F7 |
| 目标 | 排障可追踪、依赖可治理、决策可追溯 |
| 退出条件 | 请求日志可串联；`/metrics` 可用；ADR 与文档 parity 检查上线 |

### Phase 5 · 大文件收尾（持续）

| 项 | 内容 |
| --- | --- |
| 包含 | C5、E5 |
| 目标 | 把 E1 之外的存量大文件降到可维护范围，避免指标只在前端达标 |
| 退出条件 | 前端非测试/非词条文件 >800 行为 0（已达成）；Rust 生产代码 >1000 与 >800 行为 0（已达成，#528 拆完 `autostart.rs`）；纯测试文件与含测试总行数已显式登记；新增文件 ≤800 行，由 `scripts/check_file_sizes.py` 在 CI 拦截 |
| 依赖 | C5 中 `manager.rs` 依赖 C2/C3；E5 无前置 |
| 风险 | `session/mod.rs` 触及并发与恢复，`src-tauri/main.rs` 只能靠 CI 覆盖多平台；逐文件分批，保持测试全绿 |

---

## 5. 度量与验收

| 指标 | 当前基线 | 目标 | 采集方式 |
| --- | --- | --- | --- |
| 后端 Router 表数量 | 2 份手工拷贝（路径集合当前一致，各 143 条） | 1 份 builder + 显式 override | 代码审查 + parity 测试 |
| tuple `FromRef` 数量 | 大量（34 个 impl 中含多个 tuple） | 0 | `grep` + clippy 自定义检查 |
| 布局类型 | `serde_json::Value` | 强类型枚举 + 版本迁移 | 代码审查 |
| 跨端类型来源 | 手写双份 | 生成物 + CI 无 diff | CI |
| 前端裸 `fetch` | 11 处 | 仅 `api/client.ts` | ESLint 规则 |
| ESLint 在 CI | 否 | 是（必需检查） | CI 配置 |
| 前端单测在 Linux CI | 否 | 是（必需检查） | CI 配置 |
| Rust workspace 检查 | Linux 仅根包 | `--workspace --all-targets` | CI 配置 |
| 整文件 `unwrap` allow | 35 个（33 个非测试；v0.3 修正，v0.2 漏计 9 个多行写法） | 0（测试除外；`opt/f4-proxy` 已达成） | `grep` + CI `-D warnings` |
| > 1000 行前端文件（不含词条与测试） | 0 个（E5 #511–本批已清零；E1 前为 7 个 / 最大 2552） | 0 | 脚本统计（口径见下） |
| > 800 行前端文件（不含词条与测试） | 0 个（2026-12-09 实测；最大 `App.vue` 800） | 0 | 脚本统计（口径见下） |
| > 1000 行 Rust 生产文件 | 0 个（2026-12-10 实测；C5 拆分前为 3 个） | 0（已达成） | 脚本统计（口径见下） |
| > 800 行 Rust 生产文件 | 0 个（2026-12-10 实测；`src-tauri/src/autostart.rs` 已由 #528 拆分为平台子模块） | 0 | 脚本统计（口径见下） |
| > 800 行纯测试文件 | 0 个（2026-12-10 实测；测试大块外移后 #522/#523/#526/#527/#531） | 0 | 脚本统计（口径见下） |
| > 1000 行 Rust 文件（含测试） | 0 个（测试外移前为 9 个） | 登记生产部分；不为指标外移测试 | 脚本统计（口径见下） |
| REST `json!` HTTP 响应体 | 0 处（基线 8 处，2026-12-10 全部类型化；#538 / #540） | 0 | [REST json! inventory](./rest-json-inventory.md) |
| Rust 行覆盖率 | 52.93%（2026-12-10，`cargo llvm-cov`） | 报告基线，不设门禁 | [测试与覆盖率](./testing.md) |
| 前端 Statements / Lines | 78.14%（2026-12-08） | 报告基线，不设门禁 | [测试与覆盖率](./testing.md) |
| 依赖安全扫描 | 无 | `cargo-deny` + Dependabot | CI |
| 请求可追踪 | 无 request id | 全链路 `request_id` | 日志抽查 |

**文件行数统计口径**（2026-12-10，`dev` d64ae58b 实测；CI 由 `scripts/check_file_sizes.py` 按同一 800 行上限执行）：

- Rust：`find src src-tauri/src cli/src -name '*.rs' -exec wc -l {} +`；生产行数取首个 `#[cfg(test)] mod tests` 之前。同目录的纯测试文件（`tests/` 目录、`tests.rs`、`*_tests.rs`）单独统计，不计入生产行数；测试文件位置约定见 [测试与覆盖率](./testing.md#测试文件位置)。
- 前端：`find frontend/src -type f \( -name '*.ts' -o -name '*.vue' \) -exec wc -l {} +`，排除 `src/test/**`、`__tests__/**`、`*.test.ts`、`*.spec.ts` 与 `composables/i18n/*.ts`。

---

## 6. 风险与非目标

| 风险 | 缓解 |
| --- | --- |
| 双 Router 合并引发桌面端回归 | 先迁移路由表到共享 builder，保留 desktop-only 叠加；每次只合并一个域；用 parity + 冒烟测试 |
| 类型生成增加构建复杂度 | 生成物提交仓库，CI 只做一致性校验；生成器升级单独 PR |
| SessionManager 拆分引入并发 bug | 先补并发测试与锁序检查（C3），再拆；按组件分批，不一次性移动 |
| 前端拆分产生大 diff | 只移动代码不改逻辑；先补特征测试；单个 PR 只拆一个文件 |
| 质量门一次性变严阻塞发布 | 存量按目录临时忽略并设退出日期；新代码立即生效 |

**非目标**：重写、换框架、引入数据库、为抽象而抽象、在本阶段做性能优化。

---

## 7. 需要保留的现有设计

以下设计已经在正确方向上，重构时不应回退：

- **pane 统一抽象与递归布局树**（`frontend/src/types/pane.ts`）：产品形态与前端实现一致。
- **事件总线的语义声明**（`docs/en/internals/event-bus.md:218`）：明确不保证投递/顺序、要求消费者幂等——比"假装可靠"更成熟。
- **token 的 capability + 路径级 scope**（`src/token.rs:77`、`check_path_scope`）。
- **原子写与"恢复失败不阻塞启动"**（`src/session/snapshot.rs` 文件头注释）。
- **契约型测试**：`tests/router_parity.rs`、`tests/token_scope.rs`、`tests/asset_hash_invariant.rs`。
- **settings 版本迁移框架**（`src/settings/io.rs:102`）：应作为其他持久化数据的模板。
- **发布流水线**：签名、公证、glibc 下限、架构校验、版本一致性校验。

---

## 8. 实施进展

> 本节记录已落地的变更，基线数字以 `dev` 实测为准；未列出的项目仍按第 3 节计划执行。

### 2026-12-10 · 架构治理收尾（`dev` d64ae58b）

状态审计之后的一天内，收尾批次把 C5 / E5 的剩余项、架构护栏与 REST 长尾一并落地：

| 项 | 结论 |
| --- | --- |
| 文件规模 | ✅ 所有生产文件 ≤800 行。测试大块外移到同目录测试文件（#522 / #523 / #526 / #527，#531 收尾）；`session/manager.rs` #521、`plugin/manager.rs` #524、`ws/sync.rs` / `workspace/handlers.rs` / `auth/mod.rs` #525 按域拆分；`src-tauri/src/autostart.rs` 1195 → 422，#528 拆成 `autostart/{linux,macos,windows,other}.rs` |
| 架构护栏 | ✅ #535：`scripts/check_file_sizes.py`（800 行 ratchet）与 `frontend/.dependency-cruiser.cjs`（循环/不可解析 import、composables 不引 components、api 不引 UI/composables）接入 `ci.yml` 的 frontend job；存量违规冻结在 `frontend/.dependency-cruiser-known-violations.json`，新违规直接失败 |
| 状态所有权 | ✅ #533：`docs/adr/0004-state-ownership.md` 记录状态归属决策，`CONTRIBUTING.md` 增加贡献者规则，双语言 `dev-map` 补入口 |
| 覆盖率 | ✅ #536：补 token / auth / workspace 测试并刷新 Rust 基线为工作区 52.93%、`token.rs` 48.18%、`auth` 84.32%、`workspace` 59.62%；数值以 [测试与覆盖率](./testing.md) 为准 |
| REST 响应类型 | ✅ #538 / #540：`docs/{zh,en}/internals/rest-json-inventory.md` 盘点 392 处 `json!`，其中 8 处 HTTP 响应体已全部类型化（workspace upload 4、health 3、info 1）；剩余 137 处生产 `json!` 属于协议帧、内部布局/状态、审计与 webhook 载荷，不是 REST 长尾 |
| SSH flaky | ✅ #542：Linux 冒烟测试的首次 resize 偶发未生效，根因是首个 window-change 在远端会话就绪前被 sshd 丢弃；SSH reader 在 resize 后 1 秒补发当前尺寸，回归测试 `ssh_shell_ends_at_the_claimed_size_after_the_remote_resets_it` 覆盖；flaky 行已从两语言测试页删除 |
| composables 分组 | ✅ terminal（#532）、workspace（#534）、layout（#537）、plugin / settings（#539）、remote / notification / sync（#541）已分组；`composables/` 根目录仍有 78 个 `*.ts`，app / keyboard / debug 与其余 UI 相关文件在推进中 |

`dev` d64ae58b 实测：Rust 生产文件、纯测试文件与前端非测试/非词条文件均无 >800 行；最大前端文件 `App.vue` 800 行。`scripts/check_file_sizes.py` 通过（316 个 Rust 文件、848 个前端文件）。

> 更正：此前 D1 / D4 记录里“其余 REST 请求与响应体……多数 handler 用 `json!` 手拼”的说法已被 inventory 推翻——当时没有逐处核对 call site；实际只有 8 处 HTTP 响应体，且均已类型化。

### 2026-12-10 · 路线图状态审计（`dev` d4519b07）

按 `dev` 实测复核第 3–5 节与待办：

| 项 | 结论 |
| --- | --- |
| 待办 7 | ✅ vitest 4 + `@vitejs/plugin-vue` 6 已由 #519 落地 |
| 待办 8 | ✅ portable-pty 0.9 已由 #520 落地（补 Windows ConPTY 的 DSR/CPR 回应） |
| 待办 9 | ✅ sessions 私有化：#472 设计、#473 / #474 实现；复核 `SessionRegistry` 的写接口仍为 crate-private，并 `debug_assert!` 调用方持有 lifecycle 锁 |
| C5 | ✅ 六个目标文件与 `session/manager.rs` 均已拆分；生产代码 >800 只剩 `src-tauri/src/autostart.rs`（并行 PR 处理） |
| E5 | ✅ 前端非测试/非词条文件 >800 行为 0，最大 `App.vue` 800 |
| I5 | 模块 owner 表、第二读者评审规则与 CODEOWNERS 已落地；第二读者仍为“待指定”，bus factor 尚未真正下降 |

`dev` 实测文件规模：

| 文件 | 拆分前 | 当前 | 提交 |
| --- | --- | --- | --- |
| `src/session/manager.rs` | 1676 | 95 | #521 |
| `src/session/mod.rs` | 1177 | 236 | #515 |
| `src-tauri/src/main.rs` | 1102 | 396 | #516 |
| `src/ws/sync.rs` | 1223 | 543 | #525（MC 分派到 `ws/sync_mc.rs`） |
| `src/workspace/handlers.rs` | 811 | 621 | #525（写操作到 `workspace/mutations.rs`） |
| `src/auth/mod.rs` | 808 | 442 | #525（来源校验到 `auth/origin.rs`） |
| `src/plugin/manager.rs` | 830 | 106 | #524 |
| `src-tauri/src/autostart.rs` | 1195 | 1046（测试外移后） | 并行 PR 处理中 |

**I5 产出**：`CONTRIBUTING.md` 增加“第二读者评审”与核心模块范围；PR 模板增加契约/生成物、测试、文档、第二读者四项；`docs/en/internals/dev-map.md` 与 `docs/zh/internals/dev-map.md` 升级为长期架构导览并加入模块 owner 表；`CODEOWNERS` 覆盖 session、ws、plugin、settings、workspace、auth/token、`src-tauri`、前端 terminal/composables。测试文件位置政策写入 [测试与覆盖率](./testing.md#测试文件位置)。

**剩余项**（截至本审计）：

1. **Tauri 2.13 桌面手工验收**（待办 6）：v0.32.5 已于 2026-12-09 发布，只剩桌面手工验收待补。
2. **I5 持续项**：规则与 owner 表已就位，但所有核心模块的第二读者仍是“待指定”。需要至少一名非原作者实际完成一次核心模块的评审或独立改动后回填；在此之前 bus factor 并未真正下降。
3. **settings / templates 类型生成**：wire 类型已由 ts-rs 生成（`frontend/src/types/generated/Settings.ts`、`Template.ts` 等，见 [类型生成设计](./type-generation-design.md) 5.2），不再是待办；其余未类型化的 REST 子集仍按待办第 4 条处理。
4. **下一次 patch 发版**：v0.32.5 之后的下一版，具体版本号按发布流程确定。
5. **`src-tauri/src/autostart.rs` >800 行**：由并行 PR 拆分，不在本分支范围内。

### 2026-12-07 · workspace_mgmt 的错误响应改用 AppError

workspace_mgmt 的 13 处手拼错误体改为 `AppError`：路径为空、非法路径、重复路径、工作区不存在、目录浏览失败等，HTTP 状态不变。错误体从 `{"error":"text"}` 变为 `{"error":{"code","message"}}`；前端 `apiError.ts` 两种都接受。`tests/error_contract.rs` 的 `"error":` 基线 100 → 87（`json_err(` 仍是 192）。

### 2026-12-07 · auth 的错误响应改用 AppError

`auth/handlers.rs` 的 17 处登录/验证码/token 错误与 `auth/mod.rs` 中间件的 6 处拒绝响应全部改为 `AppError`，新增稳定错误码（`no_token_configured`、`too_many_attempts`、`login_method_mismatch`、`verification_code_*`、`auto_token_local_only` 等），HTTP 状态不变。

`AppError` 增加了 `with_header` / `no_store`，用来保留这些响应原有的 `Cache-Control: no-store` 与 `Retry-After`。`auth_middleware` 不再需要 `expect(clippy::expect_used)` 豁免，因为拒绝路径不再手工构建 `Response`。

`tests/verification_code_login.rs` 的 5 处断言改为读 `error.message`；`src/api/clipboard.rs` 里一条中间件断言同步更新。`tests/error_contract.rs` 的 `"error":` 基线 87 → 64（`json_err(` 仍 192）。

> 更正：本条目最初写的是 87 → 77，那是变基时未实测的数字，导致 ratchet 上界偏松 13。实测 auth 移除 23 处，dev 为 64；settings 合并时一并降到 51。

### 2026-12-07 · plugin / templates / notification 的错误响应改用 AppError

三个域的 8 处手拼错误体改为 `AppError`，HTTP 状态不变：

- `plugin/helpers.rs::plugin_err`（93 个调用点共用）改为 `AppError::from_status`，调用点不必改动；`native_approval_response` 的 428 改为 `error.details.permissions`，原来的顶层 `permissions` 不再由新服务器发送（前端两种都读，见下）。
- `templates/handlers.rs` 与 `templates/apply.rs` 的 `err_response` 同样改用 `from_status`；`shell_err_response` 用 `AppError::new(status, error.code, error.detail)`，保留了前端依赖的稳定错误码（`wsl_timeout` 等）并补上人类可读的 message。
- `notification/handler.rs` 的 malformed 响应用 `malformed_notification` 错误码。
- `plugin/subscriptions.rs` 的 `event_name required` 用 `event_name_required`。

`AppError::from_status` 的状态码映射补上 `502 bad_gateway`、`428 precondition_required`、`504 gateway_timeout`——它们此前都落到泛化的 `error`。

前端：`apiError.ts` 新增 `errorPermissions()`，从 `error.details.permissions` 读 428 的权限清单，并兼容老服务器的顶层 `permissions`（远程实例可能仍是旧版本）；`useMarketplace` 与 `PluginsTab` 改用它。这一轮之前，`httpError.ts` 在 #425 里已经能读两种错误形状，所以 `plugin_err` 改信封不会让前端的 `describeHttpError` 丢消息。

`tests/error_contract.rs` 的 `"error":` 基线 51 → 43。

### 2026-12-07 · token 与 lsp/ws 的错误响应改用 AppError

`token.rs` 的 13 处 token 管理响应（`UNAUTHORIZED`、`CAPABILITY_DENIED`、`INVALID_REQUEST`、`NOT_FOUND`、`INTERNAL_ERROR`）原本就是信封形状，只是手拼；现在改走 `AppError`，**错误码保持大写、消息逐字不变**，`tests/token_scope.rs` 的断言不需要改。

`lsp/ws.rs` 的 `json_error` 改用 `AppError::from_status`；语言服务器缺失的 422 从 `{"error":"lsp_server_missing","language":…,"program":…}` 改为 `error.code = lsp_server_missing`、两个字段进 `error.details`（前端不读这个响应）。文件里另外两处 `"error":` 是 LSP 的 JSON-RPC 错误对象，属于协议，不属于 HTTP 错误体，保持原样。

`tests/error_contract.rs` 的 `"error":` 基线 43 → 28。
### 2026-12-07 · 剩余 `json_err` 迁完，`json_err` 删除

最后 69 处改为 `ws_err`，`json_err(` 调用点归零，函数本身删除：

- `plugin/workspace.rs` 的 32 处：路径/敏感目录沿用 workspace 核心的码；IO 失败按操作区分（`listing_failed`、`read_failed`、`write_failed`、`create_failed`、`delete_failed`、`rename_failed`、`move_failed`）。
- `workspace/remote/` 的 22 处：新增 `remote_exec_failed`、`remote_io_failed`、`permission_denied`；SFTP/SSH 的 502 保持。
- `workspace/git.rs` 与 `git_changes.rs` 的 15 处：`path_required`、`git_failed`、`git_apply_failed`、`git_unavailable`、`unsupported_base`。

`tests/error_contract.rs` 改为只守 `"error":` 字面量（基线 8：4 处协议帧 + 4 处测试字符串），`json_err(` 计数随函数一起删除。

### 2026-12-07 · workspace 上传的 `json_err` 改为带错误码

`workspace/upload.rs` 的 44 处改为 `ws_err`：上传目录校验（`upload_dir_unavailable`、`upload_dir_empty`、`upload_dir_invalid`、`upload_dir_not_managed`）、文件名（`invalid_filename`、`upload_name_exhausted`）、大小（`file_too_large`、`insufficient_storage`）、IO（`io_failed`）以及请求参数（`unsupported_parameter`、`invalid_path`）。消息与状态不变。`json_err(` 基线 113 → 69。

### 2026-12-07 · REST 响应类型：templates 与 workspace

D1 的尾巴：模板与 workspace 的 REST 响应改为 Rust 导出结构体，前端从生成物派生。

**templates**：`TemplateScope`、`Template`、`TemplateIndexEntry`、`TemplateIndex`、`PaneOverride`、四个请求体，以及新增的 `TemplateListResponse`、`CreateTemplateResponse`、`TemplateActionResponse`、`ApplyTemplateResult` 都带 `ts(export)`；handler 不再用 `json!` 拼响应。前端 `template.ts` 只保留 `LayoutTemplate` / `ApplyTemplateResult` 对 `layout` 的收窄（生成物里是 `unknown`，与所有 wire 布局一致）和 `TemplateIndexEntry` 的 `Pick`。

**workspace**：`DirEntry`、`ListResponse`、`MetaResponse`、`ResolveResponse`、`ResolveAbsResponse`、`PreviewTokenResponse`、`SearchMatch`、`SearchResponse`、上传的三个响应都导出；`u64` 的 `size` 标成 `number`。前端 `TreeRows` 的 `DirEntry`、`FileViewer` 的 `ViewerMeta`、`uploads.ts` 改为派生。

类型化暴露并修掉一处真实漂移：`useCursorPicker` 把服务器的 snake_case 搜索结果（`file_path`、`line_text`）直接当 camelCase 用，翻页选择器实际拿不到字段；现在显式映射，并顺带把它的裸读 `j.error` 改成 `errorDetail()`。
### 2026-12-08 · B2 结案：由 B1 的域 builder 满足

B2 原本设想把各域 builder 的绝对路径改成相对路径、在组合根按域 `nest`。B1 落地后这个目标已经没有收益：16 个域 builder 是唯一路由真相源，两个组合根只做 `merge`，各剩 17 条宿主本地路由；body limit 与 token 鉴权中间件已经放在对应 builder 内；宿主本地路由由 B3 的 `host_local_routes_are_exactly_the_documented_ones` 守着。把绝对路径改相对路径只会带来路由行为变化的风险。

**结论：B2 按已由 B1 满足结案。** 只有将来确实需要按域施加不同中间件时再重开，届时再评估 `nest`。

### 2026-12-08 · REST 响应类型：auth / token / notification

D 类收尾第一片：

- auth：新增 `AuthOkResponse`、`RequestCodeResponse`、`SessionsResponse`、`TokenValueResponse`、`TokenConfiguredResponse`；`SessionInfo` 导出（`IpAddr` 标成 `string`，时间戳标成 `number`）。登录、登出、会话列表/吊销、`/api/token`、`/api/token-configured` 不再手拼 `json!`。
- token：`AgentToken` 导出；新增 `CreateTokenResponse`、`TokenListResponse`；create/list/get/update 直接返回类型化结构。
- notification：新增 `NotifyAcceptedPaneResponse`（camelCase 的 `paneId`/`eventSeq`/`revision`）、`NotifyAcceptedNotifResponse`，以及带 `status` 判别字段的 `NotifyStatusResponse` 联合（conflict/retry/not_found/suppressed+reason）。

wire 形状逐字不变；前端 `apiBase.ts` 的 token-configured/request-code 解析保持不变（它转成客户端的 camelCase 视图）。
### 2026-12-08 · REST 响应类型：themes / locales / lsp

D 类收尾第二片：

- themes：`ThemeFile`、`RegistryTheme` 导出；新增 `ThemeInstallResponse`（安装/注册表安装）、`ThemeDeleteResponse`、`ThemeRegistryResponse`（未配置时只发 `configured`/`themes`，`url`/`schema` 可选）。
- locales：`LocaleFile`、`RegistryPack`、`RegistryListing` 导出（`minAppVersion` 保持 camelCase）；新增 `LocaleInstallResponse`、`LocaleDeleteResponse`。
- lsp：`GET /api/workspace/lsp/resolve` 的 `{path}` 改为 `LspResolveResponse`。

wire 形状不变；前端对注册表条目仍保留运行时校验（`isRegistryEntry`），因为它们是服务端拉取的外部数据。
### 2026-12-08 · REST 响应类型：session / workspace_mgmt / agent

D 类收尾第三片：

- 新增共享 `api::types::OkResponse`，tabs、panes、workspace_mgmt、openapi 的 `{"ok": true}` 统一用它。
- openapi/session：`OpenApiSessionsResponse` + `OpenApiSessionInfo` + `ScreenSize`（`GET /api/sessions`）、`ScreenResponse`、`ScrollbackResponse`；input/resize 用 `OkResponse`。
- workspace_mgmt：`WorkspaceListResponse`、`ListDirsResponse`；create/update 直接返回 `Workspace`。
- agent：`AgentSendResponse`；`AgentReadResponse`/`CursorInfo` 导出并直接返回结构体。

wire 形状不变。

### 2026-12-08 · REST 响应类型：插件工作区 / 存储 / 进程与远程镜像

D 类收尾第四片：

- 插件：`PluginDirEntry`/`PluginReadDirResponse`、`PluginReadFileResponse`、`StorageKeysResponse`/`StorageValueResponse`、`ProcessStartResponse`；`ProcessInfo`/`ProcessState` 导出；订阅接口用共享 `OkResponse`。
- workspace：新增 `RelResponse`、`OkRelResponse`、`WorkspaceCwdResponse` 与 `FileViewerDeliveryResponse`；本地与 SSH 远程镜像共用这几个类型；git 的三个 `{"ok":true}` 用 `OkResponse`。

wire 形状不变。
### 2026-12-08 · C2 第 6 步清理：删除 `ensure_leaf_kind`

`ensure_leaf_kind` 已无生产调用方（布局在写入与快照恢复时都已归一化），连同三条测试和 `session::` 的 re-export 一并删除。

第 6 步的前端部分（`normalizeDirection` / `ensureSplitId`）**暂不删除**：wire 类型仍允许分屏缺少 `id`（旧 localStorage / 旧快照），前端需要一个发布周期的只读兜底；等确认旧数据窗口过去后再删。第 5 步后半（消息里的 `layout` 强类型）仍受 `Unparsed` 旧布局约束，留待单独设计——消息必须能携带服务端原样保存的未知节点布局。
### 2026-12-08 · C4：session 快照的显式迁移

`session.json` 原来直接把字节反序列化成 `SessionSnapshot`，版本字段只写不读。现在读取路径显式经过 `migrate_snapshot`：

- v0/v1 升到 v2：布局本身由 `StoredTabLayout` 的宽松反序列化处理（旧 leaf 补 `kind: "terminal"`、旧方向读成轴），迁移只抬版本号。
- 比当前版本**更新**的文件不再按旧结构读取：隔离成 `.corrupt-<ts>` 并返回空快照，避免用旧形状覆盖新版本写入的数据。

新增两条测试：v1 文件经 `load()` 后版本为 2 且布局可解析；未来版本被隔离且原路径不复存在。两条都做过反向验证（去掉版本抬升 / 去掉未来版本检查会失败）。settings 侧已有 `migrate_settings`，无需改动。

### 2026-12-08 · C1 第一批：抽出 LayoutRegistry

SessionManager 的三个标签页字段（`tab_layouts`、`tab_workspaces`、`tab_order`）收进 `LayoutRegistry`，SessionManager 以 `tabs: LayoutRegistry` 持有；公开方法与锁序完全不变（`lifecycle` 仍在 SessionManager，所有方法仍是原来那些）。字段按无前缀命名（`layouts`/`workspaces`/`order`）以满足 clippy 的 `struct_field_names`。

这是 C1 拆分的第一步：只搬数据、不动行为，为后续把布局读写方法整体迁出做铺垫。Rust 1234 全绿、clippy、生成物校验通过。

### 2026-12-08 · C1 第二批：布局只读访问器移入 LayoutRegistry

`tab_layout_entry`、`has_tab`、`tab_count`、`tab_focus_pane`、`tab_title`、`tab_for_pane`、`tab_with_focus_pane` 与两个“任意 tab 含某 pane”的判断移进 `LayoutRegistry::*`；`SessionManager` 的同名方法保留为委托，公开 API 不变，锁序不变（`is_pane_in_any_tab` 仍在 manager 持 `lifecycle` 后调用 registry）。

新增 `layout_registry_tests::the_accessors_read_the_maps_the_registry_owns` 直接对 registry 断言计数/存在性/反查 tab/聚焦 pane。Rust 1237、clippy、生成物校验通过。

### 2026-12-08 · C1 第三批：布局 mutators 移入 LayoutRegistry

`store`（插入 tab + order 去重）、`remove`（layout/workspace/order 一起清）、`rename`、`reorder`、`set_workspace`、`clear_workspace_assignments` 移到 `LayoutRegistry`，**只改三张 map、不触发快照**；`SessionManager` 的同名方法继续持 `lifecycle`，按 registry 的返回值决定是否 `schedule_snapshot()`（该调用是非阻塞 channel send，与原行为一致，不引入锁内 I/O）。`active_pane_id` 仍留在 manager（`update_layout_locked` 要写它）。

先补了缺失的特征测试 `reorder_tabs_drops_unknown_ids_and_appends_missing_tabs`（未知 id 丢弃、重复 id 去重、未列出的 tab 保持相对顺序追加、无变化返回 None）；order 去重、remove 清理、rename、workspace 分配/清除/批量清除已有测试覆盖。Rust 1238、clippy、生成物校验通过。

### 2026-12-08 · C1 收尾：SyncFanout 与快照调度

C1 剩余两批合并在一个 PR 内，按两个独立 commit：

- `SyncFanout`：`sync_clients` 与全部 `broadcast_sync*` / `add_sync_client*`、事件总线镜像迁入 `SyncFanout`（`manager.sync.clients`）；`SessionManager` 保留同名委托。监控/历史/通知的接线改为 `manager.sync.clients`。
- `SnapshotDebouncer`：快照信号 channel 与 receiver 的“只交出一次”逻辑迁入 `SnapshotDebouncer`（`schedule()` / `take_receiver()`）；`start_snapshot_task` / `flush_snapshot_sync` 仍留在 manager，因为构建快照需要 sessions 与布局。
- 新增 `the_debouncer_hands_out_its_receiver_once` 测试。

验证：Rust 1239、`ssh_smoke` 7 条、clippy、生成物校验全部通过。

### 2026-12-08 · 前端基础设施批：E2 / E3 / E4

- **E3**：`genPaneId` 的两份实现删除，统一用 `utils/id.randomId`（已有 UUID v4 + 非安全上下文兜底）；新增 `utilsId.test.ts` 钉住 v4 形状与唯一性。
- **E2**：fetch 边界移到 `src/api/client.ts`；`composables/apiBase.ts` 变成一行 re-export shim，现有约 100 个 import 不用改。ESLint 新增 `no-restricted-globals: fetch`，只允许 `src/api/client.ts`（测试可 stub；CSV 预览的原始文件 URL 是带注释的显式例外）。领域模块拆分（tabs/workspace/auth/plugin）留到后续。
- **E4**：`docs/zh/getting-started/contributing.md` 增加「前端状态边界」：跨组件持久状态 → Pinia；组件生命周期内的行为/资源 → composable；服务端数据 → API 层 + 生成类型；展示派生 → computed。

**E1 未包含在本批**：拆 `OutlinePanel.vue`（1618 行）/ `GeneralTab.vue`（1573 行）这类组件需要先补特征测试再移动，和本批的基础设施改动风险不同，另开一批处理。

### 2026-12-08 · E1 第二刀：OutlinePanel 宽度与 GeneralTab 自动启动卡片

两个大文件各拆出一块，先写特征测试、一文件一 commit：

- `OutlinePanel.vue`（1618 → 1555）：可拖拽宽度（clamp、localStorage 持久化、指针跟踪、重置）移进 `useOutlineWidth`（`attach`/`detach` 管理 window 监听）；新增 `useOutlineWidth.test.ts` 覆盖默认值/越界值、重置持久化、拖动计算与 mobile 空操作。
- `GeneralTab.vue`（1573 → 1544）：自动启动卡片的状态映射（哪些状态禁用开关、支持/错误文案、隐藏的良性 warning、便携版的确认流程）移进 `useAutostartCard`；新增 `useAutostartCard.test.ts` 覆盖禁用矩阵、文案翻译、warning 过滤、开关回写与 AppImage 确认。

前端全量：309 文件（308 passed、1 skipped）、2885 条通过；vue-tsc 与 ESLint 干净。

### 2026-12-08 · G1 + C3：请求追踪与可执行的锁序

- **G1**：新增 `api::request_trace` 中间件（两个宿主的组合根都挂为最外层）。每个 HTTP 请求一个 `http` span，字段 `method`/`path`/`request_id`/`client_ip`；请求进行中 handler 的 `tracing` 事件都带同一组字段。`x-request-id` 会回写到响应；客户端传来的值只有在 1–128 个可打印 ASCII 字符时才被采纳，否则生成 UUID（防止伪造与日志注入）。响应若已自带该头则不覆盖。
- **C3**：`lifecycle` 换成 `LifecycleMutex`/`LifecycleGuard`，用 thread-local 标记持有线程；`Session::set_status`、`write_input_sync`、`resize_blocking`、`apply_and_broadcast_resize`、`add_client` 在取每会话状态前 `debug_assert` lifecycle 未持有——注释里的锁序规则变成每次 debug 测试都会执行的检查。新增测试：guard 标记/清除线程、锁的互斥性、以及“快照写入与 tab 删除并发时不会复活已删 tab”。
- Windows 冒烟新增一条断言：带 `x-request-id` 的请求会收到同值响应头。

验证：Rust 1245、clippy、生成物校验通过。

### 2026-12-08 · G3 健康检查分层 + G2 指标端点

两个运维入口放在同一个共享 builder（`src/health.rs`）里，两个宿主都 merge，route parity 清单加入 `health`，扫描前缀补上 `/healthz`、`/readyz`、`/metrics`。

- **G3**：`/healthz` 只证明 HTTP 栈还能应答；`/readyz` 另外检查 settings 锁可读，writer 持有（或锁中毒）时返回 `503 {"status":"not_ready","reason":"settings_unavailable"}`。两者免鉴权（编排器/systemd 在会话建立前探测，响应体不含配置或用户数据）；其余接口仍走原鉴权。
- **G2**：`metrics` feature（默认开启；需要时可用 `--no-default-features --features server` 关闭）在 `/metrics` 输出 Prometheus 文本。gauge：活跃会话总数、SSH 会话、终端 WS 客户端、sync 客户端（main / detached 分角色）；counter：HTTP 5xx、事件总线“无订阅者丢弃”、快照写入次数/失败次数/累计耗时。埋点在事件发生处（`request_trace` 完成时、`EventBus::publish` 无接收者时、快照 debounce 与同步 flush 写盘后），抓取时只聚合原子量与表长度。
- `/metrics` 保持鉴权：连接/会话数是运维数据，不公开。

测试：`/healthz`、`/readyz`（可读与 writer 持锁两种）、`/metrics` 的 content-type/内容；计数器与渲染格式；事件总线丢弃计数；快照写入计时。验证：Rust 1096、clippy、`ssh_smoke` 7 条、生成物校验通过。

### 2026-12-08 · F6 覆盖率基线 + F7 测试分层

- **F6**：新增 `scripts/coverage-rust.sh`（cargo-llvm-cov，缺工具时给出安装指令）与前端 `test:coverage`（`@vitest/coverage-v8`，v8 provider，排除测试与生成类型，输出目录已进 .gitignore）。本地实测基线：前端 statements/lines 78.14%、branches 79.45%、functions 63.80%；Rust 工作区行覆盖 58.89%，`session` 83.77%、`token.rs` 51.59%、`workspace` 43.64%。只报告不设门禁；数字与命令写进 `docs/zh|en/internals/testing.md`。
- **F7**：新增 `scripts/test-fast.sh`（`cargo test --workspace --lib`）与 `scripts/test-integration.sh`（`cargo test --workspace --tests` + 前端全量），全量命令保持 `--all-targets` + `pnpm test`。已知 flaky 的 SSH resize 冒烟登记了 owner（@xichan96）、复核期限（2026-12-31）与处理方式；文档同时说明 `scripts/repro-*.mjs` 在回归断言落地后删除。
- **未做（需 CI 授权/单独批次）**：覆盖率尚未在 PR 中自动展示，主 CI 也还没切换为“只跑稳定集”；本轮不动 `.github/workflows`。

### 2026-12-08 · CI：Windows 路径门与 docs parity

- **Windows CI**：`Windows tests (self-hosted)` 的 job 名与 required check 行为不变；新增第一步 `git diff` 路径门（`src/**`、`src-tauri/**`、`cli/**`、`tests/**`、`Cargo.toml`、`Cargo.lock`、`rust-toolchain*`、`scripts/**`、该 workflow 自身）。未触及时跳过 toolchain/安装/build/clippy/生成物/测试，job 仍成功秒过；触及才跑全量。取不到 base SHA 时 fail-safe 跑全量。删除与 Linux 重复的 `vue-tsc --noEmit` 与 `pnpm test`，保留 `pnpm install` 与 `pnpm run build`（Rust 测试需要 `frontend/dist`）。
- **I3**：新增独立的 `docs-ci.yml`（仅 `docs/**` 与该 workflow 触发）运行 `docs/scripts/check-bilingual-docs.mjs`。`ci.yml` 本身用 paths-ignore 跳 docs-only 改动，所以放进 frontend job 覆盖不到这种情况。
- **F6/F7**：曾按用户决定暂缓并关闭 #468，随后用户改主意恢复并合并（见上一节）；D3 完整 parity 与 sessions 私有化仍是主线优先项。
### 2026-12-08 · D3 完整 parity：OpenAPI 覆盖全部公开路由

`docs/openapi.yaml` 从会话域的 5 个接口扩到 **135 个路径 / 157 个操作**，覆盖 `/api/**`、`/ws*`、`/mcp/**` 以及 `/healthz`、`/readyz`、`/metrics`。外部代理网关 `/api/proxy` 是无形状的任意方法转发，按宿主管线排除；静态资源、relay、preview 也不在“公开 API”内。

新增 `tests/openapi_parity.rs`：从 17 个共享 builder 与两个组合根的 `.route(...)` 提取路径/方法（去掉 `#[cfg(test)]`、解析同文件 `const` 路径、把 `:id`/`*rest` 归一为 `{id}`/`{rest}`），与 spec 做**双向集合相等**断言——路由新增必须补 spec，spec 残留会被测出来。文档仍按“会话域完整 schema + 其余域路径/方法清单”组织；清单条目带 200/4XX 响应占位，参数按路径模板生成。`npx @redocly/cli lint` 校验通过（0 warning）。

### 2026-12-08 · C2 第 6 步：删除前端布局归一化兜底

先确认了两个权威边界都已在写入/读取时规范化：服务端 `PaneLayout::from_raw` 会填 split id 并把 `left/right/top/bottom` 归一为 axis，restore 重新序列化的是已解析的树；localStorage 则是此前唯一没被覆盖的输入。

- 新增 `composables/layout/tabsStorage.ts`：持久化 payload 带 `version`；读到旧版本（或尚未命名空间的全局 key）时，把整棵布局树归一（方向 + 缺失的 split id）后按当前版本写回，并删除已迁移的全局 key。之后读路径直接返回存储内容，不再逐次兜底。`useTabPersistence` 与 `useSyncWebSocket` 的保存/读取都走这个模块。
- `pane.ts` 删除 `normalizeDirection` / `normalizeSplitTree` / `ensureSplitId`；`ensureSplitRoot` 只负责把叶子包成根 split，split 原样返回。
- 回归测试：`tabsStorage.test.ts` 覆盖嵌套的 legacy 方向（top→vertical、right→horizontal）、缺失 id 的补全与二次读取稳定性、全局 key 迁移并删除、v2 payload 不重写、损坏数据、保存版本；`paneParseLayout`、`migratePreview`、`paneMru` 现有用例全绿。

前端全量：312 文件（311 passed、1 skipped）、2905 条通过。

### 2026-12-09 · sessions 私有化设计（实现第 1/3 批）

新增 `docs/zh|en/internals/session-registry.md`：把公开的 `DashMap` 收进 `SessionRegistry`，只暴露锁自由读（`get`/`contains`/`len`/`ids`/`snapshot`）与 `pub(crate)` 写方法（`insert_vacant`/`remove_if`，带 `debug_assert!(lifecycle_is_held())`）。文档固定五条不变量、锁序（`lifecycle → registry 分片 → reservations/unowned_since → 每会话锁`）与两批迁移：

1. 类型落地 + 核心读取点（manager、restore、snapshot、file_watcher、notification、ws/sync、所有 `iter()` key 扫描）；
2. 其余读取点（openapi/agent/mcp/tabs/workspace/src-tauri/cli/tests）迁移到 `manager.session()`，字段转私有、删除测试用插入口。

wire 与行为不变；两批各自独立 PR、每批前后跑全量 Rust 与 SSH 冒烟。

### 2026-12-09 · sessions 私有化实现（第 2-3/3 批）

- **第一批**：新增 `SessionRegistry`（私有 DashMap；读接口返回克隆句柄，写接口 `insert_vacant`/`remove_if` 为 crate-private 且 debug 断言 lifecycle 持锁）；manager 发布/移除路径与核心消费者（restore/snapshot/file_watcher/notification/ws_sync/metrics/openapi list/mcp/desktop shutdown）迁移到快照读；字段类型变更，wire/行为不变。
- **第二批**：其余读取点（agent/mcp/tabs/workspace/openapi/ws/templates/src-tauri/tests）改用 `manager.session()`/`session_exists()`/`session_count()`/`session_ids()`；`SessionManager.sessions` 转为私有，删除公开 map 形状与 `insert_for_test` 的公开入口（仅测试 helper）。验收 grep 只剩 `SessionManager` 内部、auth 的 `SessionStore` 与测试辅助。
- 验证：Rust 1097、clippy、`ssh_smoke` 7 条、生成物校验通过。

### 2026-12-09 · E1①：useTerminal 外观配置拆分

`useTerminal.attach` 里的 xterm 外观配置（字号/字体/行高/字距/滚动回看/光标/16 色主题与 CSS 变量回退）移进 `terminalAppearance.ts`：`buildTerminalAppearance(text, cssVar)` 与 `buildTerminalTheme` 为纯函数，字体解析 `resolveTerminalFontFamily` 同处导出。`useTerminal` 只保留 `...appearance` 与实例装配。新增 `terminalAppearance.test.ts` 覆盖主题映射/缺失色回退、文本设置透传、配置字体优先与 Linux Tauri 的 monospace 回退。

`useTerminal.ts` 2438 → 2406；前端 313 文件（312 passed、1 skipped）、2909 条通过。

### 2026-12-09 · E1②：OutlinePanel 与 GeneralTab 再各拆一块

- `OutlinePanel.vue`（1555 → 1494）：行的展示映射（kind 图标/徽章 class、筛选高亮分段、结构化/行号 meta）移进 `utils/outlinePresentation.ts` 纯函数；新增 `outlinePresentation.test.ts`。
- `GeneralTab.vue`（1544 → 1461）：语言包操作（导入/移除、按需加载 registry、installed/orphan 选项、错误与 toast）移进 `useLocalePackSettings`；组件只保留模板解构与启动项/外观等其他设置。新增 `useLocalePackSettings.test.ts` 覆盖过滤、orphan locale、导入成功/失败、registry 懒加载、安装与确认后移除。

前端 315 文件（314 passed、1 skipped）、2920 条通过。

### 2026-12-09 · E1③：useAppCore 与 App.vue 展示派生拆分

- `useAppCore.ts`（1543 → 1488）：可见 tab 列表（detached 过滤、插件直通、工作区匹配、默认工作区保留无归属 tab、按工作区重编号）、tab 通知聚合、通知 pane 标签、单 tab 工作区解析移进 `utils/appTabPresentation.ts`；新增 `appTabPresentation.test.ts`。
- `App.vue`（1170 → 1153）：预览工具栏的 visible/hidden 分组与本地化标题移进 `utils/previewToolbar.ts`，组件只保留模板解构；`previewToolbar.test.ts` 增加分组与标题用例。

前端 316 文件（315 passed、1 skipped）、2926 条通过。

### 2026-12-09 · E1④：PluginsTab / SettingsPanel / MobileKeyboard 各拆一块

- `PluginsTab.vue`（1386 → 1313）：每插件偏好（工具栏可见性、打开模式、浮动透明度、overlay 可见性）移进 `usePluginPrefs`，含默认 prefs、clamp 与持久化；新增 `usePluginPrefs.test.ts`。
- `SettingsPanel.vue`（1205 → 1142）：tab 选择/键盘左右切换/overflow 测量/`dinotty:open-settings-keyboard` 事件移进 `useSettingsTabs`；新增 `useSettingsTabs.test.ts`（循环、wrap、事件、overflow）。
- `MobileKeyboard.vue`（1082 → 1065）：删除按钮的选区/路径/逻辑行删除范围提取为 `utils/shell.textDeletionRange`；新增 `shellTextDeletion.test.ts`。

前端 319 文件（318 passed、1 skipped）、2943 条通过。

### 2026-12-09 · E1⑤：TerminalPane / TabBar / FilePreviewContent / IpynbPreview

- `TerminalPane.vue`（1271 → 1243）：粘贴的剪贴板回退链（Tauri → 浏览器 → host）移进 `utils/clipboardFallback.readClipboardWithFallback`；组件保留 focus/toast 与写入。
- `TabBar.vue`（1216 → 1218，含导入）：侧向菜单溢出判断移进 `utils/tabBarSideMenu.sideMenuOverflows`（纯几何，右/左停靠与 #tab-bar 容器）。
- `FilePreviewContent.vue`（1248 → 1224）：CSV/SVG/log/ipynb 与结构化格式判定合并为 `utils/previewFileKind.filePreviewKind`。
- `IpynbPreview.vue`（1073 → 995）：语言别名、HTML 转义、输出 key、图片/HTML 分类、显示文本与可展开阈值移进 `utils/ipynbOutput`。
- 新增 4 个测试文件；`tabPlacementCss` 改为断言几何 helper 仍以 `#tab-bar` 为容器。

前端 319 文件（318 passed、1 skipped）、2935 条通过。

### 2026-12-09 · E1 第二季①：useTerminal 焦点与输入装配模块

`useTerminal` 的模块级焦点/输入状态（active pane、可信手势窗口、sticky typing lock、系统 IME 授权、helper textarea 配置）移进 `terminalFocus.ts`；`useTerminal` 继续 re-export 公共符号，调用方不变。新增 `terminalFocus.test.ts`（active pane、textarea 锁、builtin/system/guarded touch 配置、全部 textarea 应用、可信手势窗口）。

`useTerminal.ts` 2406 → 2342。

### 2026-12-09 · E1 第二季②：useTerminal IME 229 状态机

keyCode 229 的 snapshot/diff 状态机（baseline、inputData、fallback timer、owner、tail replacement、flush 规则）移进 `terminalIme229.ts` 的 `TerminalIme229` 类，host 注入 textarea/composition/cursor-mode/空编辑丢弃/emit 回调；`useTerminal` 保留事件接线并懒加载实例（兼容测试里的 `Object.create` 构造）。新增 `terminalIme229.test.ts`（diff 提交、inputData 回退、空编辑丢弃、composition 清理、fallback、clear 与无 textarea）。

`useTerminal.ts` 2342 → 2271。

### 2026-12-09 · E1 第二季③：useTerminal 输出事务

DEC 2026 sync 与 replay 事务（深度计数、8 MiB 上限、watchdog、snapshot 请求/重试、hidden replay 丢弃、尺寸不匹配重发）移进 `terminalTransactions.ts`；host 注入写队列、settle/zero-size 调度、grid 应用、可见性、拟合格子、snapshot 发送与 owner 尺寸。测试改用 `term.tx` API，新增 `terminalTransactions.test.ts`（嵌套 flush、abort、hidden replay、snapshot 重试上限、watchdog、reset）。

`useTerminal.ts` 2271 → 2010。

### 2026-12-09 · E1 第二季④：useTerminal 写队列与视口跟随

xterm 写队列（64 块/4 MiB 上限、每帧 4 块、32 KiB 分片、1s watchdog、视口 pin/unpin）移进 `terminalWritePump.ts`；host 注入 write/atBottom/scroll/frame/markOp。旧测试的 `_enqueueWrite`/`_writePinnedToBottom` 通过兼容 shim 与 `pump` API 适配；新增 `terminalWritePump.test.ts`（顺序、上限、帧让出、pin 自愈、watchdog、reset）。

`useTerminal.ts` 2010 → 1883。

### 2026-12-09 · E1 第二季⑤：useTerminal 尺寸所有权

PTY 尺寸所有权状态机（手势触发安装、claim 去抖/排队、native 尺寸、owner/known grid、Reconnected 解析、peer 跟随）移进 `terminalOwnership.ts`；host 注入发送、settle 调度、事务忙检查、尺寸探针与可见性。测试改走 `term.own` API；队列化 claim 用 `maybeSendQueued` 保持 replay 后行为。

`useTerminal.ts` 1883 → 1685。

### 2026-12-09 · E1 第二季⑥：useTerminal 尺寸与 fit 控制器

本地 fit、owner-grid 采纳、settle 阶梯（rAF + 50/120/250/450/700ms）、0×0 重试、peer-follow 窗口、网格上限与重入序列化移进 `terminalGrid.ts`；host 注入 xterm/fitAddon/wrapper、ownership、transactions、pump、可见性/鼠标模式/发送 resize。组件保留 thin delegates 兼容既有测试。

`useTerminal.ts` 1685 → 1383。

### 2026-12-09 · E1 第二季⑦：useTerminal 输入管线

xterm onData 处理（IME 救援、WKWebView 重放去重、shift-symbol 配对）、mobile modifier 应用、以及“claim 随输入发送”的发送路径移进 `terminalInput.ts`；host 注入 IME 状态/wheel bypass/claim 消费/传输发送。`sendData` 保留原 `void | Promise<void>` 返回语义（键盘发送阈值依赖它）。

`useTerminal.ts` 1383 → 1325。

### 2026-12-09 · E1 第二季⑧：useTerminal 连接 / 键盘 / addons（达标）

- 连接生命周期（transport/WS 选择、消息分发单一入口、重连退避、onData 注册、干净关闭）移进 `terminalConnection.ts`；组件保留 `_dispatchServerMsg` 统一处理 server 消息。
- attach 的键盘/剪贴板处理（229 归属、原生粘贴透传、Ctrl+Shift+C/V、Windows/虚拟 Meta 复制粘贴、共享快捷键）移进 `terminalKeyboard.ts`。
- OSC 52 与 Unicode11/WebGL/Search addons 移进 `terminalAddons.ts`；同时清理不再使用的导入。

`useTerminal.ts` 1383 → 972（首次 <1000）；前端 327 文件（326 passed、1 skipped）、2987 条通过。

### 2026-12-09 · E1 第二季⑨：OutlinePanel 样式拆分

把 `OutlinePanel.vue` 的 scoped 样式（738 行）移到同目录 `OutlinePanel.css`，组件用 `<style scoped src>` 引入；保留文件末尾的全局 resizing 样式块。模板/脚本与既有测试不变，生产构建通过。

`OutlinePanel.vue` 1494 → 755（≤800）。

### 2026-12-09 · E1 第二季⑩：useAppCore 预览启动器

内置 files/web 预览的 split/float/native-window 选择、float content 注册、docking 与窗口拖入监听移进 `usePreviewLauncher.ts`；useAppCore 只接线。`useAppCore.ts` 1488 → 1346（后续继续拆 server switching / template dialogs 等）。

### 2026-12-09 · E1 第二季⑪：useAppCore 服务切换 / 键盘宿主 / 模板与关闭回调

- `useServerSwitchHooks.ts`：server 切换 teardown/reconnect 注册与 `waitForSyncOpen`。
- `useKeyboardHostState.ts`：键盘宿主 refs/computeds、provider 解析、active terminal leaf、term/files/web refs 与 SSH 回调占位。
- `useTemplateDialogs.ts`、`usePaneCloseActions.ts`、`usePluginActivePane.ts`、`useTerminalSendFocus.ts`、`useAppShellCallbacks.ts`、`utils/tabKey.ts`：模板弹窗、关闭确认、插件活动 pane、发送/焦点/字号、reload/login/settings 回调。
- 测试迁移：monitor mock 补齐 refs，键盘渲染 contract 改读新模块。

`useAppCore.ts` 1488 → 988（<1000）。

### 2026-12-09 · E1 第二季⑫：GeneralTab

- scoped 样式（357 行）移到 `GeneralTab.css`，`<style scoped src>` 引入。
- IP 白名单/代理/允许来源与登录方式切换（含验证码订阅者守卫）→ `useGeneralSecuritySettings.ts`。
- 工作区徽章、预览打开方式、shell 路径 → `useGeneralShellAppearance.ts`。

`GeneralTab.vue` 1461 → 991（<1000）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑬：PluginsTab 样式拆分

scoped 样式（557 行）移到 `PluginsTab.css`，组件用 `<style scoped src>` 引入；模板/脚本与测试不变。`PluginsTab.vue` 1313 → 755（≤800）。

### 2026-12-09 · E1 第二季⑭：TerminalPane

- 右键菜单状态/动作（选区感知、链接/文件 hover、粘贴回退、reveal、链接激活）→ `useTerminalContextMenu.ts`。
- 公共控制面（focus/blur/fit/input/modifiers/paste/search/字号）→ `useTerminalPaneControls.ts`。
- scoped 样式（111 行）→ `TerminalPane.css`。

`TerminalPane.vue` 1243 → 999（<1000）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑯：TabBar

- scoped 样式（349 行）→ `TabBar.css`。
- tab 重命名编辑状态/生命周期 → `useTabRename.ts`；侧向菜单开关/flip 状态 → `useTabBarMenuState.ts`；右键菜单项构造 → `utils/tabContextItems.ts`。
- `tabPlacementCss` 测试拆分 CSS 与模板来源。

`TabBar.vue` 1218 → 784（≤800）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑮：FilePreviewContent 样式拆分

scoped 样式（624 行）移到 `FilePreviewContent.css`，组件用 `<style scoped src>` 引入。`FilePreviewContent.vue` 1224 → 599（≤800）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑰：SettingsPanel 样式拆分

scoped 样式（964 行）移出组件：`SettingsPanel.css`（451 行）+ `SettingsPanel.parts.css`（513 行），主文件 `@import` 引入，二者均 ≤800。组件用 `<style src="./SettingsPanel.css">`（保持全局作用域）。`SettingsPanel.vue` 1142 → 177；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑲：MobileKeyboard

- 手机上传/剪贴板粘贴逻辑 → `useMobileKeyboardUpload.ts`；scoped 样式（50 行）→ `MobileKeyboard.css`。
- `MobileKeyboard.vue` 1065 → 964（<1000）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑳：FileWorkspacePreview

- tree watch 接线 → `useFileWorkspaceWatch.ts`；前进/后退导航 → `useFileWorkspaceNavigation.ts`；目录上传 → `useFileWorkspaceUpload.ts`；右键书签/侧开 → `useFileWorkspaceContextActions.ts`。
- `FileWorkspacePreview.vue` 1056 → 998（<1000）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季⑱：App.vue 样式拆分

全局样式块（162 行）移到 `App.css`，组件 `<style src>` 引入。`App.vue` 1153 → 990（<1000；脚本/模板仍为壳层编排，≤800 留待后续 pass）。

### 2026-12-09 · E1 第二季㉑：TerminalPane ≤800

触屏选择子系统（长按选词、拖动选区/手柄、边缘自动滚动、几何缓存、复制）移进 `useTerminalTouchSelection.ts`（665 行）；TerminalPane 仅保留模板与其余接线。

`TerminalPane.vue` 999 → 395（≤800）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季㉒：FileWorkspacePreview ≤800

- shell 接线（持久化、navigator、生命周期监听、拖放守卫、滑动操作、open/retry、路径/焦点）→ `useFileWorkspaceShell.ts`。
- 展示派生（错误文案、cwd 缩写、内联创建占位、树抽屉可见性、删除确认）→ `useFileWorkspaceDisplay.ts`；活动编辑器状态 → `useFileWorkspaceActiveEditor.ts`。
- `FileWorkspacePreview.vue` 998 → 798（≤800）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季㉓：GeneralTab ≤800

- 高级安全（IP 白名单、登录方式、锁定策略、允许来源/代理、外部预览）模板 → `AdvancedSecuritySection.vue`。
- 日志与诊断区块 → `GeneralDiagnosticsSection.vue`。
- `GeneralTab.vue` 991 → 774（≤800）；全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季㉔：App.vue ≤800

工作台 TabBar（含 toolbar-item 插槽、插件/预览更多菜单、溢出翻转）拆到 `AppTabBar.vue`；App 传入 `core` 与本地 `notif`/菜单动作，子组件代理 `scrollTabIntoView`/`hasTab`。`App.vue` 990 → 800（≤800）；appPaneClose 测试改为渲染真实 `AppTabBar`，全量 2987 tests 与生产构建通过。

### 2026-12-09 · E1 第二季㉕：useAppCore ≤800

- 标签/分屏拖拽编排 → `useAppTabDrag.ts`；pane 级事件（标题/shell 元数据、链接、文件点击、插入/运行代码）→ `useAppPaneActions.ts`。
- 服务器切换共享面（`activeServerIdRef`、picker 开关、`closeAllFloatWindows`）→ `serverPicker.ts`，`useAppCore` 原样 re-export 以保持既有 import。
- `useAppCore.ts` 988 → 759（≤800）；新增两个特征测试文件（26 tests），全量 3013 tests 与生产构建通过。

### 2026-12-09 · E1 第二季㉖：MobileKeyboard ≤800

- 视口/系统键盘检测（swipe 面板高度、visualViewport 订阅、iOS 关闭边沿、旋转基线、根 CSS 变量）→ `useMobileKeyboardViewport.ts`。
- 候选/历史/光标区间命令（清行、插入、删除逻辑行、文件选择）→ `useMobileKeyboardCommands.ts`。
- `MobileKeyboard.vue` 964 → 753（≤800）；新增视口状态机与命令特征测试（15 tests），全量 3002 tests 与生产构建通过。

### 2026-12-09 · C5：SessionManager 按职责拆分

`src/session/manager.rs` 1676 → 95 行，只保留 `SessionManager` 结构、字段、构造与子模块声明；其余按职责搬出，行为、公开 API、日志与锁序均未变，生命周期锁与 per-session 锁永不同时持有的约束保持不变。

- 既有 C1 抽出的自包含单元独立成文件：`session/layout_registry.rs`（195）、`session/sync_fanout.rs`（127）、`session/snapshot_debouncer.rs`（46）。
- 管理器方法按职责分片：`session/manager/tabs.rs`（435，tab/workspace/layout 与 `tab_list`）、`sessions.rs`（360，成员、`SessionReservation`、关闭与回收计划执行）、`notify.rs`（299，notifier/OSC、事件桥、unowned 回收）、`sync.rs`（81，`broadcast_sync*` 与布局变更广播）、`snapshot.rs`（76，防抖任务与 flush）、`lock_order.rs`（87，lifecycle 锁与线程标记，路径经 `manager::lifecycle_is_held` 原样 re-export）。
- 原 `manager.rs` 内联测试随被测代码移动到对应文件；`reap_tests` 进 `notify.rs`，lifecycle 断言进 `lock_order.rs`，debouncer 与 registry 访问器测试各自落位，没有删改断言。
- 验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets` 全部通过（lib 1106 通过 / 1 ignored，其余测试二进制全绿）；前端未改动。
- 实测行数：Rust 生产代码 >1000 行为 0，详见第 5 节与 C5 证据。

### 2026-12-09 · E5 收尾：六个 800–1000 行前端文件

- `useTerminal.ts` 972 → 794：textarea 组合/IME 与替换文本处理 → `terminalTextareaHandlers.ts`，服务端消息分发 → `terminalServerMsg.ts`，xterm 鼠标模式探测 → `terminalMouseMode.ts`。
- 样式外移（沿用既有 `<style scoped src>` 约定）：`SshHostsPanel.vue` 891 → 552（`SshHostsPanel.css`）、`ThemeManager.vue` 874 → 666（`ThemeManager.css`）。
- `useSettings.ts` 863 → 635：设置形状与键盘默认值 → `settingsTypes.ts`，并从原路径 re-export，调用方无需改 import。
- `useSplitPane.ts` 854 → 705：拖拽重排的树操作 → `splitPaneReorder.ts`。
- `WorkspaceOverview.vue` 816 → 697：分栏宽度状态与指针/键盘处理 → `useWorkspacePaneResizer.ts`。
- 脚本实测（排除 `__tests__`、`*.test.ts`、`*.spec.ts`、`composables/i18n/*`）前端 >800 行文件为 0，最大 `App.vue` 800；全量 3073 tests（336 文件）与生产构建通过。

### 2026-12-10 · 大内联测试块外移（C5）

把 10 个文件的内联 `#[cfg(test)] mod tests` 逐字移到同目录测试文件，生产代码不变：

| 生产文件 | 测试文件 | 测试行数 |
| --- | --- | --- |
| `src/workspace_mgmt/mod.rs` | `sensitive_tests.rs` | 27 |
| `src/proxy/relay.rs` | `relay_tests.rs` | 624 |
| `src/update_check.rs` | `update_check_tests.rs` | 574 |
| `src-tauri/src/autostart.rs` | `autostart_tests.rs` + `autostart/platform/{windows,macos,linux}_tests.rs` | 149 |
| `src/ws/sync.rs` | `sync_tests.rs` | 396 |
| `src/templates/apply.rs` | `apply_tests.rs` | 384 |
| `cli/src/args.rs` | `args_tests.rs` | 315 |
| `src/settings/themes.rs` | `themes_tests.rs` | 310 |
| `src/proxy/mod.rs` | `tests.rs` | 303 |
| `src/settings/locales.rs` | `locales_tests.rs` | 299 |

`autostart.rs` 的四个嵌套测试模块（windows / macos / linux platform 与根模块）各自保留 `cfg`，测试文件放在对应模块路径下。测试与断言数量迁移前后一致；生产行数不变，外移只改善可维护性与文件规模指标。

验证：`frontend build`、`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --all-targets`（macOS 本机全部通过，Windows / Linux 由 CI 覆盖）。

### 2026-12-08 · 文档批：H1 / H2 / I3 / D3（文档部分）

- **H1**：新增 `docs/zh|en/internals/persistence-inventory.md`，登记 settings、session 快照、token、workspaces、模板、主题、语言包、shell 历史、审计日志、插件存储与运行日志的位置、版本/迁移、写入方式与损坏行为；附“原子写只用于并发可读数据”“只有快照做损坏隔离”“新增带版本数据必须带迁移与旧样本测试”三条约定。
- **H2**：新增 `docs/adr/0003-no-sqlite-yet.md`（Proposed），写明三个触发条件（跨维查询、单文件 >100MB 或启动 >500ms、跨文件事务一致性）、候选方案顺序与后果，并进 ADR 索引。
- **I3**：新增 `docs/scripts/check-bilingual-docs.mjs`，对比 `docs/zh` 与 `docs/en` 的页面集合，允许在 `translation-pending.txt` 显式登记未翻译页；当前两边集合一致。**未接入 CI**（改 CI 需单独授权）。
- **D3（文档部分）**：新增 `docs/openapi.yaml`，覆盖 `openapi` 域的 5 个 HTTP 接口，schema 与 Rust 导出的响应类型一致；中英文 API 页都链接到它。机器可读规范的完整验收（与路由 parity 联动）仍待实现。

路线图 Phase 2 的退出条件修订与 sessions 后续项已在 E1 批合入。

### 2026-12-08 · E2 领域模块与 E1 第三刀

E2 的领域拆分完成：`api/tabs.ts`（18 个端点）、`api/workspaces.ts`（7 个）、`api/auth.ts`（登录/令牌 6 个）、`api/plugins.ts`（插件宿主的 exec/进程/存储/工作区/加密/资源读取）。原有 `useTabApi` / `useWorkspaceApi` 保留为一行 re-export，`apiBase` 继续聚合两个模块，现有约 100 个 import 与测试里的 apiBase mock 不用改。

- `client.ts` 仍是唯一 fetch 出口：登录端点需要的“发往 hub、未登录也要带 cookie”的请求收敛成 `hubFetch`，不再在四个函数里各写一遍 `credentials`。
- 插件模块使用 Rust 导出的响应类型；插件面向 API 比 wire 更窄的地方（`exitCode` 可选 vs `null`、`content` 为 `null`）在 loader 边界显式转换。
- 验收：`grep 'fetch(' frontend/src` 只剩 `api/client.ts`、CSV 预览的显式例外（带注释）与测试/注释。

E1 第三刀，两个大文件各拆一块，先写特征测试：

- `TabBar.vue`（1276 → 1216）：侧边栏宽度拖拽（指针跟踪、左右停靠镜像、拖拽期间全屏 overlay、结束时通知 fades、重置）移进 `useSidebarResize`；`useSidebarResize.test.ts` 覆盖左右测量、非垂直布局空操作、重复按下、松手后停止跟随、重置与卸载中断。
- `PluginsTab.vue`（1425 → 1386）：目录安装 / 压缩包更新 / 卸载的 HTTP 与 428 原生权限重试移进 `usePluginInstall`，组件只保留 busy/status/刷新与确认弹窗；`usePluginInstall.test.ts` 覆盖无需审批、428 后批准重试、拒绝不重试、HTTP/网络错误文案、FormData 更新与卸载。

前端全量：311 文件（310 passed、1 skipped）、2899 条通过；vue-tsc、ESLint、Prettier 干净。

### 2026-12-07 · REST 响应类型：settings

`Settings` 及其 35 个嵌套类型改为导出到 TypeScript。处理了几个特殊形状：

- `SensitiveString` 与 `MobileInputMode` 的 serde 都是自定义字符串，用 `ts(as = "String")` 让生成物与 wire 一致；`ThemeColors.ansi`（`[String; 16]`）用 `ts(as = "Vec<String>")`。
- `#[serde(skip)]` 的 `auth_token`、三个只读的旧版迁移字段用 `ts(skip)`；`client_settings_version` 是 PUT-only，标成可选。
- 所有 `u64` 字段（上传上限、会话 TTL、锁定秒数、`visited_at` 等）标 `ts(type = "number")`，避免 `bigint`。
- `skip_serializing_if` 的 `RemoteServer.token`、`ActionKey.auto_enter` 标 `ts(optional)`。

前端 `useSettings.ts` 的 `SettingsData` 改为 `Omit<Settings, …> & { … }`：只覆盖客户端真正更窄或只属于 UI 的部分——`ActionKey` 家族（带 `icon`）、`KeyBinding`（修饰键可选）、`preview_open_modes`、`preview.toolbar_items` 的 id 联合、`theme.custom`、`text.cursor_style`、`auth.login_method`、`plugin_prefs.open_modes`、`notification` 的声音来源联合，以及只在内存里的 `auth_token`。其余（bookmarks、monitor、log、openapi、mcp、ssh、custom_themes）直接来自生成物。

类型的收紧暴露了两处连带修正：默认 settings 字面量补上生成物要求为 `T | null` 的字段（原先靠本地可选字段省略）；`pluginMonitor.isVisible` 的 `userConfig` 接受 `boolean | undefined`（服务端把未设置的键序列化为 `null`/缺省）。
### 2026-12-07 · 插件接口的错误码

`plugin_err` 原来只按状态码派生 code（`bad_request`、`bad_gateway`…）。现在它要求显式错误码，92 个调用点按“哪一步失败”分类：

- 安装：`install_failed`、`invalid_manifest`、`manifest_missing`、`no_file`、`invalid_repo`、`download_failed`、`github_request_failed`、`invalid_path`、`not_a_directory`、`directory_conflict`
- 开发链接：`dev_link_failed`
- 更新/删除：`update_failed`、`delete_failed`
- 市场注册表：`registry_unreachable`、`registry_read_failed`、`registry_invalid`、`plugin_not_in_registry`、`readme_*`
- 执行：`no_cli_bin`、`invalid_args`、`invalid_options`、`exec_failed`、`spawn_failed`、`origin_not_allowed`
- 托管进程：`process_start_failed`、`process_stop_failed`、`process_stop_timeout`、`process_not_found`、`no_processes`、`process_already_exited`、`process_stop_pending`、`process_stop_dropped`、`process_id_unavailable`
- 加密与存储：`invalid_base64`、`unsupported_algorithm`、`crypto_failed`、`invalid_plugin_id`、`invalid_storage_key`、`key_not_found`、`storage_corrupt`、`storage_encode_failed`
- 资产与权限：`file_not_found`、`access_denied`

消息与 HTTP 状态不变。`process_start` 因每个调用多出 error code 参数越过 100 行，加了函数级 `allow(clippy::too_many_lines)`。
### 2026-12-07 · E1 第一刀：抽出终端链接提供器

`useTerminal.ts` 从 2552 行降到 2439 行：URL 与文件路径两个链接提供器（连同 `matchRange` 与回调类型，约 120 行）移到 `composables/terminalLinkProviders.ts`。它们是纯函数，原本就为可测试而单独设计（`readLine` 注入 + xterm buffer range 转换），搬走后 `useTerminal` 直接导入并继续 re-export，现有调用方与测试的 import 路径不变。

验证：`useTerminal.urllink` / `useTerminal.filelink` 13 条通过，全量 vitest 305 文件 2875 条通过，vue-tsc 干净。

### 2026-12-07 · B3：宿主本地路由必须是显式清单

router parity 原来只比较两个宿主的路径集合：**两端都手挂的同一条新路由**会被视为一致而通过。新增 `host_local_routes_are_exactly_the_documented_ones`：把每个宿主源码里仍然出现的 API/WS/MCP 路径与 `HANDLER_OVERRIDES` + `HOST_ONLY` 的并集做等值断言，多一条或少一条都失败。

补上此前漏记的 `/api/info` 覆盖（两端同名 `server_info`，但服务器的是 `main.rs` 里的本地函数、桌面端从 `static_handlers` 导入），另加一条测试钉住这个来源差异。反向验证：在 `main.rs` 手挂一条新路由、或从覆盖表删掉 `/api/info`，新测试都会失败。

### 2026-12-07 · A1：tuple extractor 换成具名上下文

`State<(A, B)>` 全部改为具名上下文，两个宿主只为上下文实现 `FromRef<AppState>`：

| 上下文 | 字段 | 使用处 |
| --- | --- | --- |
| `SessionCtx` | manager, settings | workspace 上传/OpenAPI/settings/tabs/ssh 等 18 处 |
| `WorkspacesCtx` | workspaces, manager | workspace_mgmt、tab 工作区分配 |
| `WorkspacesSettingsCtx` | workspaces, settings, manager | workspace 删除/更新 |
| `PluginCtx` | plugins, subscriptions | 事件订阅 |
| `PluginSettingsCtx` | plugins, settings, subscriptions | 卸载插件的登录方式守卫 |
| `PluginSessionCtx` | plugins, manager | 托管插件进程 |
| `TemplateApplyCtx` | plugins, manager, workspaces | 应用模板 |
| `SyncCtx` | manager, workspaces, settings | `/ws/sync` |
| `NotificationCtx` | notifier, manager | `/api/notify` |
| `FileWatchCtx` | manager, watcher | `/ws/watch` |

handler 用模式解构（`State(SessionCtx { manager, settings })`），函数体基本不动。域 builder 的 `FromRef` 约束同步改为上下文；测试里原先的 tuple state 改为上下文构造。`SessionCtx` 另外实现了单字段 `FromRef`，这样以它为 state 的测试 router 仍能提取 `SettingsState`。

验收：`impl FromRef<AppState> for (` 为 0，`State<(` 为 0，clippy 干净；Rust 1235 通过。

### 2026-12-07 · workspace 核心的 `json_err` 改为带错误码

`json_err` 已经返回统一信封，但 code 只是按状态码派生（`bad_request`、`not_found`……），客户端无法区分“路径越界”“不是目录”“已存在”。这一片处理 workspace 域的核心两文件：

- `workspace/handlers.rs` 的 66 处与 `workspace/util.rs` 辅助函数里的 13 处改为新的 `ws_err(status, code, message)`。消息逐字不变，HTTP 状态不变，只增加稳定错误码：`invalid_path`、`path_not_found`、`path_not_absolute`、`path_not_relative`、`outside_workspace`、`sensitive_path`、`not_a_file`、`not_a_directory`、`not_a_file_or_directory`、`is_directory`、`file_too_large`、`content_too_large`、`already_exists`、`pane_not_found`、`cwd_unavailable`、`unsupported_for_ssh`、`search_timeout`、`invalid_kind`、`invalid_name`，以及按操作命名的 IO 失败码（`listing_failed`、`search_failed`、`read_failed`、`write_failed`、`create_failed`、`delete_failed`、`rename_failed`、`move_failed`、`reveal_failed`）。
- `tests/error_contract.rs` 的 `json_err(` 基线 192 → 113。
- 三条既有测试补上错误码断言（`invalid_path`、`path_not_found`、`sensitive_path`），并做了反向验证。

剩下 113 处集中在 `workspace/upload.rs`（44）、`plugin/workspace.rs`（32）、`workspace/remote/`（22）、`git` 两文件（15）。

### 2026-12-07 · agent / clipboard / update_check / proxy / openapi 的错误响应改用 AppError

五处剩余 HTTP 错误体改为 `AppError`，HTTP 状态不变：

- `agent.rs` 的两个辅助函数（`error_response`、`error_response_with_headers`）不再手拼；后者改用 `with_header`，`Retry-After` 与信封都保留，同时删掉两份不再需要的 `expect` 豁免。为容纳 `AgentError` 的运行期错误码，`AppError` 的 code 从 `&'static str` 改为 `String`，构造函数与各快捷方法接受 `impl Into<String>`（现有调用点不变）。
- `api/clipboard.rs` 的 `error_response` 改用 `from_status` 并保留 `no-store`——顺带修掉旧实现用 `format!` 拼 JSON 的转义隐患。
- `update_check.rs` 的 503 改用 `update_check_unavailable` 错误码并保留 `no-store`。
- `proxy/mod.rs` 的 401 改用 `AppError::unauthorized`。
- `openapi.rs` 与 `ws/openapi.rs` 的 11 处改用 `AppError`（`open_api_disabled`、`pane_not_found`、`write_failed`、`invalid_size`、`resize_failed`、`no_active_pane`）。

前端 `useOpenApiTest` 之前直接读 `json.error`，迁移后会显示 `[object Object]`；改用 `errorDetail()` 并加测试。`agent.rs` 与 `lsp/ws.rs` 里剩下的 `"error":` 是 WS/JSON-RPC 协议帧，不属于 HTTP 错误体。

`tests/error_contract.rs` 的 `"error":` 基线 28 → 8。三片错误迁移（本片、plugin/templates/notification、token/lsp）都合并后，dev 上只剩 8 处：协议帧 4、测试里的字面量 4。

### 2026-12-07 · settings 的错误响应改用 AppError

settings 的三组路由（`remote_servers.rs`、`themes.rs`、`locales.rs`）里的 13 处手拼错误体改为 `AppError`：主题/语言包的安装、删除、校验，注册表不可达、过大、非法、schema 不支持，包的校验和与大小，远程服务器地址非法与保存失败等，HTTP 状态不变。错误码按情况区分（`invalid_theme_id`、`theme_checksum_mismatch`、`registry_unreachable`、`pack_url_private_address`、`invalid_remote_server_url` 等）。

`themes.rs` / `locales.rs` 里的 `bad_request` / `bad_gateway` / `server_error` / `refused` 辅助函数改为接收错误码并返回 `AppError` 的响应，调用点保持简洁；`remote_servers.rs` 的两处直接改写。`"error":` 基线 64 → 51。

前端顺带补上遗留的裸读：`apiError.ts` 新增 `errorDetail()`（同时接受 `{"error":"text"}` 与 `{"error":{code,message}}`），`useTabApi` 的 SSH 失败、`useLocalePacks` / `useThemePacks`、`useFileWorkspaceBoot`、`httpError.ts`、`FileViewer.vue` 全部改用它——之前这些位置在服务端迁移后会把错误体读成 `[object Object]` 或丢掉细节。新增测试覆盖两种形状，并做过反向验证。

### 2026-12-07 · tabs 的错误响应改用 AppError

tabs 域的 49 处手拼错误体全部改为 `AppError`：`handlers/tabs.rs`、`panes.rs`、`non_terminal.rs`、`ssh.rs` 里的 `(StatusCode, Json({"error": "..."}))` 换成带稳定错误码的 `AppError::bad_request / not_found / internal / ...`，HTTP 状态不变。`shell_error_response` 也改用 `AppError`，并把 `ShellResolveError` 的 `detail` 作为 `message` 发出（之前只发 code）。`insert_non_terminal_pane` 的错误类型从 `(StatusCode, Json<Value>)` 改为 `AppError`。

错误体从 `{"error":"text"}` 变为 `{"error":{"code","message"}}`；前端 `apiError.ts` 两种都接受。`tests/ssh_smoke.rs` 里读错误原因的辅助函数改为两种形状都读。

`tests/error_contract.rs` 的 `"error":` 基线随之从 149 降到 100（`json_err(` 仍是 192）。

### 2026-12-06 · tabs 的四个动作接口改为类型化响应

`POST /api/tabs`、`POST /api/tabs/:tab_id/pane`、`DELETE /api/tabs/:tab_id/pane/:pane_id`、`POST /api/tabs/plugin` 的响应原本由 `json!` 拼装，前端 `useTabApi.ts` 的四个 interface 是手写镜像。现在响应是导出到 TypeScript 的结构体（`CreateTabResponse`、`SplitPaneResponse`、`ClosePaneResponse`、`CreatePluginTabResponse`），前端从生成物派生。

类型化暴露了三处漂移：`ClosePaneResult` 声称有 `layout` / `active_pane_id`，服务端从不发送（那个 `if (result.layout)` 是死分支）；`CreateTabResult` 声称有 `connection_id` / `workspace_id`，`POST /api/tabs` 同样从不发送；`split_pane` 的 `layout` 是未校验 JSON，调用点改为经 `parsePaneLayout`。

顺带修正一处时序：关闭 pane 成功后，本地立即从布局中移除该叶子，不再等 sync 广播才更新树；广播随后仍会用服务端规范化的布局覆盖。两条 MRU 单测原先 mock 了响应里从不存在的 `layout`，现在走真实路径。SSH 创建接口的响应形状不同（带 `connection_id`，一个还带 `workspace_id`），留在下一片。

**SSH 创建接口（同一天）**：`POST /api/tabs/ssh/quick` 与 `POST /api/tabs/ssh` 的响应改为 `CreateSshQuickTabResponse`（`connection_id` 可空——快速连接没有 profile）与 `CreateSshTabResponse`（另带 `workspace_id`）。前端两个函数改用生成类型，`SshConnectResult` 变成两者的联合；读布局统一经 `parsePaneLayout`。同一天还把 plugin/files/web pane 创建（共用 `insert_non_terminal_pane`）的响应改为 `CreatePaneResponse`，前端 `CreatePaneResult` 从生成物派生。跨 tab 的 `move`（`MovePaneResponse`，`source_layout` 仅在 mode B 出现，`mode` 为 `"a" | "b"`）与 `extract`（`ExtractPaneResponse`，继承的 `cwd` / `connection_id` / `workspace_id` 总是发送、可为 `null`）也一并类型化。

### 2026-12-06 · B1 收尾与 D1 / D4 落地

路由与跨端契约两项收尾。只做搬运和类型收紧，wire 形状不变。

**路由（B1）**：`docs/adr/0001-unified-router.md` 的 Follow-up 里剩下的相同路径全部进了共享 builder，共 27 条。两个组合根的手挂路由从各 44 条降到各 17 条，剩下的按设计留在宿主本地：auth 与 token（两端 handler 不同）、`/api/settings`（PUT 不同）、`/api/info` 与静态资源（各用各的内嵌文件）。

| Builder | 路由 |
| --- | --- |
| `ws::router()` | `/ws`、`/ws/sync`、`/ws/watch`、插件工作区 watch |
| `events::router()` | `/api/notify`、`/api/events/emit` |
| `workspace_mgmt::router()` | 工作区增删改排序与 `/api/list-dirs` |
| `history::router()`、`update_check::router()`、`clipboard::router()`、`shells::router()` | 各 1 条 |
| `settings::router()` | 追加 `/api/remote-servers` 与其 `/probe` |
| `token::router()` | sessions run/send/read/viewer、`/ws/events`、tokens、MCP，连同 `sessions_token_middleware` |

三个实现上的坑：

- **组合根的状态类型要在起点钉住**：`Router::<AppState>::new()`。`ws::router()` 排在链首时，后面第一个只取 `State<Arc<SessionManager>>` 的 handler 会让 axum 的自反 `FromRef` 把整条链的状态推断成 `Arc<SessionManager>`，报出几十个互不相关的错误。
- **`token::router()` 接收宿主 state**：`token::router(state.clone())`。axum 0.7 的 `middleware::from_fn` 等价于 `from_fn_with_state((), f)`，中间件状态被钉成 `()`，泛型 builder 里取不到 `SessionsAuthState`。改为经 `FromRef` 派生，两端各加一个 impl，不再手工拼这个结构体；中间件拿到的仍是同样的三个句柄。这是第一个自带分层中间件的 builder，装的是这一组自己的鉴权，不是宿主中间件。
- **parity 测试**现在也扫描 `/ws` 与 `/mcp/` 路径。另有 5 条 auth / token 路由两端 handler 同名、但分别来自库里的 `auth::handlers` 和桌面端自己的 `handlers.rs`，已补进 `HANDLER_OVERRIDES`，并断言各自的导入来源（只看路由里的表达式，两端读起来一样）。

**跨端契约（D1 / D4）**

| 项 | 结果 |
| --- | --- |
| `SyncClientMsg` 及依赖（mark-read 请求、`McOp`、`NavDir`） | 已导出 |
| `ServerMsg<'a>` | spike 通过：ts-rs 10.1 接受生命周期，借用的 `&str` 映射为 `string`。只加 `cfg_attr` 标注，Rust 类型与输出路径不变 |
| 前端 `protocol.ts` | 540 行手写降到 182 行，不再有任何手写的消息结构，全部由生成类型派生；导出名不变，调用方不用改导入 |
| 生成物校验 | 见下 |

ts-rs 10.1 有两个行为要记住，否则生成物会悄悄出错：

- `#[serde(default)]` 只被解析用来消警告，对生成结果没有影响。可省略的字段要显式写 `#[ts(optional = nullable)]`。
- `u64` 默认生成 `bigint`。线上是 JSON number 的字段要写 `#[ts(type = "number")]`（`MarkReadRequest.v`）。

**生成物校验的两个漏洞**：旧脚本用 `git diff --quiet`，看不到未跟踪的文件，新导出的类型没提交也能过 CI；类型从 Rust 侧删掉后，旧文件不会被重写，成为无人报告的孤儿。现在 `check-generated-types.sh` 把一次全新的生成写到临时目录，再与已提交的目录做 `diff -r`，不改动工作区。`gen-types.sh` 同样先生成到临时目录，成功后才覆盖，编译失败不会清空已提交的文件。

**切换暴露的问题**。生成的类型比手写的严，`vue-tsc` 共报出 17 处：`protocol.ts` 自身 2 处写法问题，消费方 15 处。后者的处理如下：

| 差异 | 处理 |
| --- | --- |
| `layout` 由 `any` 变为 `unknown` | 新增 `parsePaneLayout`（`frontend/src/types/pane.ts`），在 sync handler 的入口检查树遍历函数会读的 `type`、`children`、`paneId`。能遍过的原样放行，其余按“布局缺失”的既有路径回退。之前畸形布局会在树遍历里抛错，被 socket 的 catch-all 接住后，这条消息剩余的处理全部丢失：`tab_list` 末尾的清理因此不执行，别的客户端关掉的 tab 留在界面上 |
| `session_exit` 是单元变体，不带 `pane_id`；终端 socket 上的 `ssh_auth_prompt` 手写联合里没有 | 生成后自动补齐。前端本就不读 `pane_id`（socket 按 pane 建立），无需改动；两个变体各有一条测试固定 wire 形状 |
| `tab_created.cwd`、`open_file_viewer.title` 总是发送，可为 `null` | 在消费点归一为 `undefined`（tab 模型与 prop 没有 `null`）；测试夹具补上服务端一定会发的字段 |
| 监控数据 | sync handler 的签名如实改为 `unknown`，断言只留在 `useMonitor`，紧挨着它自己的 `MonitorData` 形状 |
| `snapshot_request.claim` | 生成物要求必填，终端本来就每次都发 |

`frontend/src/types/pane.ts` 里的 `PaneLayout` 是前端的客户端模型（`kind` 是四个字面量、split 的 `id` 必填、方向已归一化），与线上类型不同，没有替换，仍属于 C2 第 5 步。

**第二批里已有生成类型的那部分**：`attentionReconcile.ts` 的四个 `…Wire` 接口，`useNotification.ts` 的 `NotificationType`、`MarkReadReason` 与 `bell` / `notify` / `mark_read` 消息，`types/workspace.ts` 的 `Workspace`，都改为从生成类型派生。`GET /api/tabs` 的响应原本由 `json!` 手拼、Rust 侧没有类型，现在是导出的 `TabListResponse`：JSON 值不变，只有键顺序不同（`json!` 在没有 `preserve_order` 时按键名排序，结构体与 sync 的 `tab_list` 一致，`tabs` 在前）。`useTabApi.ts` 的 `ListTabsResult` 随之派生。独立窗口与主窗口的 REST 兜底读 tab 列表时，布局同样经 `parsePaneLayout`。

其余 REST 请求与响应体没有动：多数 handler 用 `json!` 手拼，Rust 侧没有类型可导出，要逐个先定类型。

类型生成的决定补了一份 ADR：`docs/adr/0002-generate-typescript-wire-types.md`，状态 Proposed，按 `docs/adr/README.md` 的流程由维护者接受后再登记进索引。

**验证**：本机（macOS，前端用 Node 20）workspace 的 fmt、clippy、全部测试通过（Rust 1205 条），`check-generated-types.sh` 通过；前端 `pnpm build` 通过，`vue-tsc` 0 错误，ESLint 0 错误（warning 623 → 615），vitest 300 个文件、2857 条通过。畸形布局的几条测试在切换前的 handler 下全部失败。Linux 与 Windows 以 CI 为准。

**错误模型（D2）第一批**。`src/error.rs` 定义唯一的错误信封 `{"error":{"code","message","details"?}}`，`AppError` 实现 `IntoResponse`；`workspace::util::json_err` 与 `ViewerError` 改用这个信封（JSON 值从 `{"error":"text"}` 变为带 code 的对象，前端 `apiError.ts` 两种都接受）。`tests/error_contract.rs` 记录仍在手拼错误体的数量（`"error":` 字面量 149、`json_err(` 调用 192），只许下降；新增一处即失败。其余模块按域迁移，完成后删除 `json_err` 与本测试。

### 2026-12-05 · 处理 Dependabot 的 19 个 PR

Dependabot 一次开了 19 个 PR。逐个等 CI 再合并不可行：Windows 只有一台自托管 runner，一轮约 16 分钟，每个 PR 和每次推送 `dev` 各触发一次；`dev` 每变一次，Dependabot 还会把剩下的 PR 全部 rebase，再各排一轮。改成把能合并的在本地合并、只推一次 `dev`：19 个 PR 分两批推完，只用两轮 Windows。

| 处理 | PR | 说明 |
| --- | --- | --- |
| 合并 | #387–#395 | 文档依赖组和 8 个 GitHub Actions 大版本。核对了新版本仍接受工作流传入的参数、固定的提交与版本标签对应后，9 个本地合并、一次推送 |
| 修好后合并 | #396 | 前端 23 个小版本。DOMPurify 3.5 通过原生原型的 getter 读节点，happy-dom 不支持，而且在它之下是“放行”：`<script>`、`onerror`、`javascript:` 链接全部保留。涉及消毒的测试改在 jsdom 里跑 |
| 重建后合并 | #401 | cargo 小版本组（151 个 crate，含 Tauri 2.11.5 → 2.13.0 及其插件）。与 russh、zip 的升级在 `Cargo.lock` 上冲突，在 `dev` 上重新解析，连同托盘修复和重新生成的 schema 一起合入 |
| 合并 | #412 | 清掉剩余的前端漏洞，见下 |
| 合并 | #398、#400 | pinia 4、TypeScript 6 |
| 合并 | #402、#403、#405 | sha2 一族（sha1、md-5、hmac 随之到 digest 0.11）、sysinfo 0.40、lol_html 3，各一个提交，带代码适配 |
| 搁置 | #399 | @vitejs/plugin-vue 6.1.1。vitest 2 自带 Vite 5.4，它读其中一个不存在的属性，所有组件在测试里无法转换。先升 vitest |
| 搁置 | #404 | portable-pty 0.9。它在 macOS 和 Linux 上通过全部测试，但在 Windows 上 shell 退出不再被检测到（该 PR 自己的 Windows 检查在 `terminal_exit_regression` 失败）。它是每个本地终端的地基，要在能验证 Windows 的前提下单独立项 |

**前端生产依赖此前有 62 条已知漏洞，20 条高危，CI 里没有任何 npm 审计。** 来源：officeparser 6.1.1 锁定的 `@xmldom/xmldom` 0.9.10、`fflate` 0.8.2、`pdfjs-dist` 5.6.205（13 条），monaco-editor 锁定的 `dompurify` 3.4.17（2 条），其余由 #396 清掉。officeparser 升到 8.9.0、dompurify 用 override 统一到 3.5.0 之后为零，`pnpm audit` 作为 job 加进 `dependency-audit.yml`，与 cargo-deny 并列。代价是 officeparser 的浏览器构建从 224 KB 涨到 1.9 MB gzip，是一个只在打开 Office 文档时才加载的块。

officeparser 此前唯一的测试把它整个 mock 掉，库换了版本也不会有测试失败。`officeParser.test.ts` 用三个手工做的小样本文件驱动真实的解析器，固定两处读取依赖的节点形状；测试里把该库解析到它的浏览器构建，否则 Node 拿到的是另一个构建，拒绝应用传入的 `ArrayBuffer`。

**流水线与 Dependabot 配置**

- 两个 CI workflow 加了 `concurrency`：被新推送取代的运行自动取消，分支和 `dev` 都一样。纯文档改动和根目录的文档站清单不再触发 CI，没有测试读取它们。
- Dependabot：GitHub Actions 的全部更新合成一个 PR；cargo 和前端的 PR 上限降到 3；搁置的两个依赖写进 `ignore` 并注明原因。
- 处理以后的 Dependabot PR：能合并的本地合并、推一次 `dev`，让一轮 Windows 验证整批；合入后关闭对应的 PR 并删分支，否则每次推送 `dev` 都会触发一轮 rebase。

### 2026-12-05 · 前端的错误进了服务端日志

前端的未处理错误此前只写在浏览器的控制台里，在手机上等于没有。现在三处会被接住：逃出 Vue 组件的（应用的 `errorHandler`）、逃到 `window` 的、没人处理的 Promise。每一处照常写进控制台，并成批发给提供这个页面的那台 server，由它写进自己的日志（`POST /api/log/client`，日志里的 target 是 `dinotty_frontend`），与服务端自己的记录挨在一起。

两端都限流，一个坏掉的前端刷不出日志洪水：

| 位置 | 限制 |
| --- | --- |
| 页面 | 一小时最多报 60 条，超出的直接丢；一次请求最多带 10 条，攒 5 秒或页面离开时发出 |
| server | 全局每分钟最多写 120 条，超出的丢掉并记一行 |
| 内容 | 换行压成空格，一条上报伪造不出一行日志；消息 512 字符、调用栈 2048 字符 |

server 没有这个路由时（版本较旧），页面不再上报。`tests/client_log.rs` 验证一条上报确实落进日志、伪造的行被压平、格式不对的请求体返回 422；`errorReport.spec.ts` 覆盖批量、截断、限流、连接失败与停止上报。

### 2026-12-05 · 终端 socket 的重复循环

`handle_socket` 有 454 行。“加入已有会话”与“新建会话”两个分支各有一份转发器、输入写入任务、读循环和收尾，约 130 行重复两遍，协议每改一次要改两处。

现在连接的状态和为它服务的任务归一个 `Connection` 所有，循环只保留一份；处理函数剩下两个场景函数（`attach_to_session`、`start_session`），由 32 行的 `handle_socket` 负责选择。行为不变，只有两处日志不同：读不懂的客户端消息从 ERROR 降为 WARN 并带上 pane；任务日志不再标注是加入还是新建，这两种情况在连接建立时各有一行。

**先补的测试**：`tests/terminal_socket.rs` 固定了前端可以依赖的行为。

- 客户端能发的每种消息都生效：`resize`、`claim`、带 claim 的 `input`。
- 第二个前端加入同一终端时被带到最新状态；任一前端离开都不结束终端；回来的前端看到的是离开时的内容。
- 不是终端的 pane 报告会话已结束，而不是新建一个。
- 未知 pane 或带命令的请求在升级之前就被拒绝。

跑这些测试用的 server 与终端客户端夹具从 SSH 测试里抽到了 `tests/support`。三个 socket 测试套件各连跑 25 次全部通过。

### 2026-12-05 · SSH 的三处小缺陷

清点“还需要改代码的地方”时，在 SSH 里查出三处缺陷，各带回归测试：

| 位置 | 缺陷 | 修复 |
| --- | --- | --- |
| `host_key.rs`，保存 | 按行首的前缀删除“旧条目”。记录 `10.0.0.1` 会带走 `10.0.0.10` 的记录，该主机下次连接被当作首次连接，那一刻的密钥变更被直接接受 | 按解析出的地址比对 |
| `host_key.rs`，查找 | 22 端口的条目被用来匹配同一主机的所有端口，另一个端口上的服务被误报为中间人 | 只匹配相同的主机与端口 |
| `try_keyboard_interactive_auth` | 提示只在 7 个出口中的 2 个被清理；请求被客户端中断时也不清理。留下的条目让转发提示的任务每秒轮询 20 次，直到 server 重启。等待时间写死两分钟 | 用守卫在离开时清理；等待时间进 `SshTimeouts` |
| 远程 home 探测 | `echo $HOME` 的全部输出被当作路径，启动文件的输出会变成会话的工作目录 | 取最后一行绝对路径 |

**代码清点**（`dev` 实测，按建议顺序）：

1. `handle_socket` 的重复已消除，见“终端 socket 的重复循环”一节。`handle_sync_socket`（`src/ws/sync.rs`，420 行）是另一回事，此前记成“形状相同”并不对：它长是因为十几种消息在同一段里内联分派；两个 socket 之间真正重复的是 writer 与 ping 任务的搭建。
2. 前端的全局错误出口已补，见“前端的错误进了服务端日志”一节。前端仍有约 250 处吞掉异常的 `catch`，这是另一件事：它们不会到达任何全局出口。
3. 42 个函数超过 100 行（终端 socket 去重前是 43），其中 18 个靠 `#[allow(clippy::too_many_lines)]` 放行。本地分支 `opt/f4-rest` 里有 `plugin_spawn_ws` 的一份拆分，尚未合并。
4. 插件压缩包没有解压上限（zip 9 提供了 `with_size_limit`）；客户端发来格式错误的消息会打 ERROR 日志。
5. 没有 `[profile.release]`，没有请求级追踪，225 处 `Json(json!)`，生成的 TS 类型零引用，192 处锁中毒样板。

不单独立项，碰到相关代码时推进：`SessionManager`（1346 行）、`ws/sync.rs`、`proxy/relay.rs` 的拆分，组合根，无类型响应的迁移。

### 2026-12-05 · 清除剩余的安全公告

`deny.toml` 不再豁免任何公告，lockfile 里也没有 yanked 的包。三步，各自独立提交：

| 步骤 | 做法 | 结果 |
| --- | --- | --- |
| 删除未使用的 `russh-keys` | 代码里的密钥类型全部来自 `russh::keys`。这个预发布版 crate 无人引用，却带进了自己的旧加密栈：rsa 0.9、ed25519-dalek 2、curve25519-dalek 4、p256/p384/p521 0.13 | lockfile 少 67 个包，其余包的版本都不变；消除 2 条公告 |
| `russh` 0.62 → 0.66 | 0.66 把算法拆成 feature，并把默认的加密 provider 换成 aws-lc-rs。依赖里列出默认集合的全部 feature，只把 provider 换回 `ring`——rustls 已经在用它，所以没有新的原生代码进来 | 消除 russh 的 2 条、rsa 与 curve25519-dalek 各 1 条；rsa、ed25519-dalek 与 NIST 曲线都离开预发布版。russh 自己仍依赖预发布版的 ssh-key、ssh-cipher、ssh-encoding |
| `zip` 2 → 9 | 用 `deflate-flate2` 而不是 `deflate`：后者会带进只用于压缩的 zopfli，并把整个 workspace 的 flate2 后端换成 zlib-rs。插件包只读不写，继续走原有的 flate2 | 消除 6 条公告 |

接口变化只有两处。`check_server_key` 现在收到的是“公钥或证书”：证书按它所认证的那把密钥对待，与普通密钥一样，因为这里没有可以核对签发者的权威。`ZipFile::name` 现在返回 `Result`。

**冒烟测试查出的缺陷**（`4a633a1f`，与升级无关，v0.32.4 里就存在）：RSA 用户密钥一直用 `ssh-rsa`（SHA-1）签名，而 OpenSSH 自 8.8 起默认拒绝这种签名，密钥于是像填错了一样认证失败。原因是把哈希算法留给了 russh 自己选，它选了 SHA-1；要先问服务端（`best_supported_rsa_hash`）。补“各种类型的密钥都能登录”这条测试时，sshd 在日志里点名拒绝了 `ssh-rsa`，问题才暴露。

**验证**：本机（macOS）上 workspace 的 fmt、clippy、全部测试通过，7 个 SSH 冒烟测试连跑 25 次全部通过。与 OpenSSH 10.5 实际协商出的算法是 `mlkem768x25519-sha256` 与 `chacha20-poly1305@openssh.com`。Linux 与 Windows 以 CI 为准。

### 2026-12-05 · SSH 冒烟测试

SSH 是唯一没有集成测试的核心链路，而待办 6 的 SSH 栈升级要改动它用到的全部依赖，所以先补测试。

| 项 | 状态 | 证据 |
| --- | --- | --- |
| SSH 端到端冒烟测试 | 完成 | `tests/ssh_smoke.rs`：4 个用例，对真实 `sshd` 走前端的完整链路（HTTP 建会话 → WebSocket 输入与 resize → 退出通知）。本机 25 次连跑共 100 个用例全部通过，单轮约 0.3 秒，没有残留进程 |
| `known_hosts` 的算法名 | 已修复 | 此前写入的是 Rust 枚举名 `Ed25519`，而不是 OpenSSH 的 `ssh-ed25519`。测试第一次运行就在这里断言失败：`check_server_key` 用 `{:?}` 格式化算法。读取时不校验该字段，已有的条目照常生效 |
| CI | 完成 | 后端 job 安装 `openssh-server` 并创建 `/run/sshd`。测试在找不到 `sshd` 时跳过，所以这一步在 `sshd` 缺失时直接失败，测试不会静默通过 |
| 覆盖扩充 | 完成 | 随“清除剩余的安全公告”一轮补上 SFTP 上的文件读写与目录列举、三种用户密钥、三种主机密钥，现为 7 个用例 |

覆盖的行为：握手与首次信任、记录服务端公钥、公钥变更后拒绝且不覆盖记录、公钥认证（内联与文件）与密码认证、认证失败后的 keyboard-interactive 回退、PTY 与交互 shell、`initial_cwd` 的引号转义、输入、`window-change`、远程退出后的 tab 清理；SFTP 上的文件读写与目录列举；Ed25519、RSA、ECDSA 三种用户密钥与主机密钥。不覆盖：依赖 PAM 的键盘交互认证、`~/.ssh/config` 与 agent 转发。

隔离方式：`sshd` 以当前用户在回环地址的临时端口上运行，主机密钥与授权密钥都是临时生成的；被测 server 用临时 `HOME` 启动，它的 `known_hosts` 与会话账本都落在临时目录里。

### 2026-12-05 · 供应链加固

| 项 | 状态 | 证据 |
| --- | --- | --- |
| F5 GitHub Actions 固定到提交 | 完成 | 4 个 workflow 里 29 处按版本名的 `uses` 改为完整提交哈希并注明版本；新增的审计 workflow 同样如此 |
| F5 依赖安全公告检查 | 完成 | `deny.toml` + `.github/workflows/dependency-audit.yml`：依赖变更时检查，并每日定时检查（公告是针对未变的代码发布的） |
| F5 Dependabot | 完成 | `.github/dependabot.yml`：cargo、npm、GitHub Actions，小版本与补丁分组合并 |
| F5 验证 | 完成 | 用固定后的 Action 手动跑了一次 `Package`，macOS 签名公证、Windows、Linux 桌面包、两个 server deb 全部通过 |
| 依赖升级 | 11 条公告已消除 | 第一次扫描命中 25 条 RustSec 公告、13 个 crate；其中 10 个 crate 在兼容范围内有修复，已 `cargo update`（rustls、tokio、url、cookie、webpki-roots 等） |
| 剩余 14 条公告 | 已追踪，未修复 | 都需要大版本升级，逐条列在 `deny.toml` 的 `ignore` 里并写明修法。见下方待办 |

第一次扫描的结果与影响评估：

- **`zip 2.4.2`，6 条**。`src/plugin/helpers/archive.rs` 在校验条目名称后调用 `ZipArchive::extract`，正是这些公告所在。压缩包是用户选择从 git 地址安装插件时 GitHub 生成的仓库归档，所以需要用户主动安装一个带恶意归档的地址。打包的 server 以非特权用户运行并带有 `NoNewPrivileges`，因此不构成提权；剩余风险是该用户权限下的文件写入或进程崩溃。
- **SSH 加密栈，8 条**。全部来自 `russh 0.62`、`russh-keys 0.50.0-beta.7` 及其带进来的预发布版 `ssh-key`、`rsa`、`ed25519-dalek` 与曲线库。`russh` 自身两条中有一条针对客户端（`Handler` 回调为从未打开的通道执行），与本项目作为 SSH 客户端的用法相关。
- 以上 crate 在全部四个发布平台上都会被编进 server。

### 发布记录

| 版本 | 日期 | 内容 |
| --- | --- | --- |
| [v0.32.4](https://github.com/xichan96/dinotty/releases/tag/v0.32.4) | 2026-12-05 | 下面各轮的全部改动，经版本 PR #384 与晋升 PR #385 进入 `main`。定为 PATCH：没有面向用户的新功能；API 调用方会看到布局校验收紧、返回的布局归一化。发布流程中顺带修正了发布指南里不起作用的 lockfile 命令 |

### 2026-12-04 · 第一轮（Phase 0 + 设计预研）

| 项 | 状态 | 证据 |
| --- | --- | --- |
| F1 ESLint 进 CI | 完成 | `.github/workflows/ci.yml` 的 frontend job |
| F2 前端单测进 Linux CI | 完成（Node 20：295 files / 2824 tests） | 同上 |
| F3 Rust 检查覆盖 workspace | 完成 | `cargo clippy/test --workspace --all-targets` |
| A2 workspace lint 统一 | 完成 | `[workspace.lints]`，三包继承 |
| I1 / I2 / I4 治理文档 | 完成 | `CONTRIBUTING.md`、`CODEOWNERS`、`docs/adr/` |
| C2 / D1 设计 | 完成，待拍板 | `typed-pane-layout-design.md`、`type-generation-design.md` |

### 2026-12-04 · 第二轮（F4 + B1 第一刀）

| 项 | 状态 | 证据 |
| --- | --- | --- |
| F4 整文件 unwrap/expect 豁免 | **35 → 0**（生产代码，v0.4 更正） | 此行原记为“26 → 1”，是基于单行 grep 的少算；最终数字见下方“CI 回归修复”一节的复核结果 |
| F4 生产代码 lint | 通过 | `cargo clippy --workspace --all-targets -- -D warnings` |
| B1 ADR | Accepted（v0.4 更正，原记为 Proposed） | `docs/adr/0001-unified-router.md` |
| B1 tabs domain | 完成（16 条路由） | `src/tabs/router.rs`；两端 `.merge(tabs::router())` |
| B1 workspace domain | 完成（26 条路由，含 512 MiB / 2 GiB body limit） | `src/workspace/router.rs`；两端 `.merge(workspace::router())` |
| B1 settings domain | 完成（10 条路由；`/api/settings` 保持 host-local） | `src/settings/router.rs`；两端 `.merge(settings::router())` |
| B1 templates domain | 完成（3 条路由） | `src/templates/router.rs`；两端 `.merge(templates::router())` |
| B1 sessions domain | 完成（6 条路由，含 `/api/input`） | `src/openapi.rs`；两端 `.merge(openapi::router())` |
| B1 plugins domain | 完成（30 条路由，64 MiB 组保持嵌套） | `src/plugin/router.rs`；两端 `.merge(plugin::router())` |
| B1 proxy / preview / relay | 完成（8 条路由） | `src/proxy/router.rs`；两端 `.merge(proxy::router())` |
| B3 parity 测试 | 重写 | 断言共享 builder 与 `HOST_ONLY` / `HANDLER_OVERRIDES` |

### 2026-12-04 · 第三轮（C2 + D1 第一切片）

| 项 | 状态 | 证据 |
| --- | --- | --- |
| C2 强类型布局 | 第一切片完成 | `src/session/pane_layout.rs`；快照 v2；旧 v1 数据可读；未解析布局原样保留 |
| C2 损坏快照隔离 | 完成 | 解析失败改为 `session.json.corrupt-<ts>`，不再删除 |
| C2 写入入口校验 | 完成 | REST `PUT /api/tabs/:id/layout` 对无法解析的布局返回 400；WS `update_layout` / `create_tab` 忽略并记录。只校验结构，存储的仍是客户端提交的原始 JSON |
| C2 类型化树操作 | 已实现并经差分验证，调用点未切换 | `PaneLayout::{leaves, terminal_leaves, remove, insert_leaf, insert_subtree, …}`；12 个 golden 样本 + 434 次与旧 JSON 实现的并排比较。运行时行为未变 |
| C2 写操作切换到类型化 | 完成 | `layout.rs` 的 4 个写函数转发到 `PaneLayout`，调用点未改；解析不了的布局回退到保留的 JSON 写法。写接口返回的布局经过归一化（已写入 API 文档） |
| C2 `tab_layouts` 类型化 | 完成 | `DashMap<String, TabLayoutEntry>`，字段 crate 私有，外部读取全部经访问器；管理器里不再有字符串键取值。顺带修复：关闭 pane 不再丢失 tab 标题；`GET /api/sessions` 的 `tab_id` 不再恒为 `null` |
| D1 类型生成 | 完成 sync WS 契约 | `ts-rs` + `scripts/gen-types.sh`；已导出 `PaneLayout`、`TabInfo`、`ClientMsg`、`SizeClaim`、`SyncMsg` 及其依赖（`Workspace`、`Severity`、`StateDelta`、`Snapshot`、`MarkReadResult` 等）到 `frontend/src/types/generated/`；CI 校验重新生成无 diff |
| D1 生成目录 lint | 按决策关闭 | ESLint / Prettier 忽略 `src/types/generated` |
| D4 sync 套接字枚举缺口 | 完成 | `ssh_auth_prompt` 原先由 `src/ws/sync.rs` 手写 JSON 发送、不在 `SyncMsg` 内；已改为类型化变体，并用测试固定 wire 形状 |

#### D1 对比出的前端镜像漂移（`frontend/src/types/protocol.ts`）

生成物与手写镜像逐项对比的结果，是前端切换到生成物时的工作清单。下表各项已随 2026-12-06 的切换处理，见“B1 收尾与 D1 / D4 落地”一节；表中的“手写镜像”一列保留作对照。

| 漂移 | 手写镜像 | wire 事实（生成物） | 性质 |
| --- | --- | --- | --- |
| `process_exited`、`command_finished` | 未出现在 `SyncServerMsg` 联合中 | 服务端会广播这两个变体 | 类型缺失；前端当前忽略，无行为影响 |
| `notify.sourcePaneId` | 字段不存在 | `sourcePaneId?: string` | 类型缺失；归因字段无法被类型化消费 |
| `mission_control_toggled` / `selection_changed` / `mc_snapshot` 的 `selected_*` | `?: string` | `string \| null`（总是发送） | 类型偏松；前端 `!== undefined` 守卫恒真，行为正确 |
| `tab_created` 的 `layout`、`cwd` | `?: any`、`?: string` | 总是发送（`layout: unknown`、`cwd: string \| null`） | 类型偏松 |
| `open_file_viewer.title` | `?: string` | `string \| null` | 类型偏松 |
| `pane_delta.severity` | `string \| null` | `Severity \| null` | 类型偏松 |

### 待办

1. ✅ F4 已完成（v0.4 复核）：`src/`、`src-tauri/src`、`cli/src` 的生产代码整文件 `unwrap`/`expect` 豁免均为 0，仅剩 4 处限定在 `cfg(test)` 的豁免。复核方法见“CI 回归修复”一节；此前的“26 → 1 → 0”是单行 grep 的少算，曾两次被误报为完成。
2. ✅ B1 已完成（2026-12-06）：ADR 0001 Follow-up 里的相同路径全部进了共享 builder，两个组合根只剩 auth / token / `/api/settings` / `/api/info` 与静态资源，按设计保留 host-local。此后新增路由一律进对应域的 builder，两端各 `merge` 一次；parity 测试会拦住只挂一端或又手挂的写法。
3. ✅ C2 已完成（2026-12-09）：`src/ws/types.rs` 的 `layout` 改用 `PaneLayout`，snapshot 用 `StoredTabLayout`，`frontend/src/types/pane.ts` 已派生自 `types/generated`；第 5、6 步的强类型化与清理均已落地。设计见[强类型 PaneLayout 设计](./typed-pane-layout-design.md)第 7 节。
4. ✅ D1 / D4 已完成（2026-12-06）：两个 socket 的上、下行消息都由生成物定义，`ServerMsg<'a>` 的 spike 通过；前端 `protocol.ts` 以及第二批里已有生成类型的镜像（attention、notification、workspace、tabs 列表）都已切换并通过 `vue-tsc`；`frontend/src/types/pane.ts` 的客户端模型已随 C2 完成。设置与模板的 wire 类型此后也已由 ts-rs 生成（`frontend/src/types/generated/` 下的 `Settings.ts`、`Template.ts`、`TemplateListResponse.ts`、`ApplyTemplateBody.ts`、`CreateTemplateResponse.ts` 等），前端 `settingsTypes.ts` 的 `SettingsData` 已派生自生成的 `Settings`，因此这两块无需另立条目。D1 / D4 之外的 REST 长尾也已收敛：按 [REST json! inventory](./rest-json-inventory.md)，基线 8 处 HTTP 响应体已全部类型化（#538 / #540），其余生产 `json!` 都是协议帧、内部布局/状态、审计与 webhook 载荷，不是 REST 响应，不属本项范围。
5. ✅ `plugin_storage_set` 的序列化失败路径已由 panic 改为返回 500 `storage_encode_failed`（`src/plugin/storage.rs`），属已接受的失败路径行为变化。
6. **Tauri 2.13 桌面手工验收**：v0.32.5 已于 2026-12-09 发布（tag 与 GitHub release 均已存在），其余升级与修复均已包含；只剩 Tauri 2.13 的桌面手工验收待补。
7. ✅ vitest 已升到 4、`@vitejs/plugin-vue` 已升到 6（#519），前端全量测试与生产构建通过。
8. ✅ portable-pty 0.9 已完成（2026-12-10，#520）：0.9 给 `CreatePseudoConsole` 加了 `PSEUDOCONSOLE_INHERIT_CURSOR`，ConPTY 随即发出 DSR（`CSI 6 n`），在终端用 CPR（`CSI r;c R`）回应之前不处理任何输入。Dinotty 的 VT performer 原先不回应，Windows 上 shell 收不到键盘输入（包括 `exit`），所以退出永远不会被检测到。现在 performer 回应 DSR/CPR，reader 经 `drain_terminal_replies` 把结果写回 PTY；macOS/Linux 全部测试通过，Windows 由 CI 覆盖。
9. ✅ sessions 私有化 / 真封装已完成（#472 设计，#473/#474 实现）：`src/session/registry.rs` 的 `SessionRegistry` 把 `DashMap` 私有化，写接口 `insert_vacant` / `remove_if` 为 `pub(crate)` 并 `debug_assert!` 调用方持有 `lifecycle` 锁；C1 的 `LayoutRegistry` / `SyncFanout` / 快照调度也已落地。`manager.rs` 剩余行数只属于文件规模指标，不再代表未完成的不变量任务。

### 2026-12-04 · CI 回归修复

推送 `dev` 后 CI 失败。每修好一层就露出下一层，前后共七个问题，均已修复：

| 问题 | 成因 | 修复 |
| --- | --- | --- |
| Windows CI：`dinotty-desktop` 6 处 pedantic 错误 | A2 把 lint 策略扩到 `src-tauri`，但 `cfg(windows)` 代码在 macOS 开发机上不参与编译，本地验证覆盖不到 | `477106ef`：`autostart`、`pointer_state`、`window_actions`；其中 `window_actions` 的 `used_underscore_binding` 同样影响 Linux |
| Linux CI：前端 `vite build` 堆内存溢出（既有） | Mermaid 使模块图膨胀，默认约 2 GB 的 V8 堆不够；`windows-ci.yml` 与 `package.yml` 早已设置 `--max-old-space-size=4096`，仅 `ci.yml` 遗漏。至少自 2026-11-15 起在 `main`/`dev` 间歇出现，且会让后端 job 整体被跳过 | `394517fc`：`ci.yml` Build 步骤对齐 |
| F4 被误报为完成：仍有 3 个生产文件带整文件豁免 | `attention/mod.rs`、`monitor.rs`、`notification/mod.rs` 用多行 `#![allow(...)]`，`expect_used` 混在其他 lint 里；单行 grep 看不到。模块级豁免还掩护了子模块里的 9 处 `expect` | `eac966da`：移除豁免；9 处均为有说明的不变量，保留 panic 并改为条目级 `#[expect]`，行为零变化 |
| Linux CI：后端 job 在 `glib-sys` / `gobject-sys` 处构建失败 | F3 把检查扩到 `--workspace` 后包含 `dinotty-desktop`，它在 Linux 上需要 GTK/WebKit 开发包，托管 runner 没有。此前一直被 build OOM 挡住，没有机会暴露 | `23ec8a41`：后端 job 先安装依赖，清单是 `package.yml` 对应步骤的编译期子集 |
| Linux CI：`autostart.rs` 3 处 pedantic 错误 | Linux 专属代码：两处在纯 Linux 模块（`Result` 上用了 `.ok().is_some_and`），一处在 `cfg(any(target_os = "linux", test))` 函数里——macOS 只在测试构建中编译它，而测试构建豁免 `expect`，本机无法发现 | `06308c90`：改用 `is_ok_and`；绑定已校验的 `&str`，不可达分支返回同一错误 |
| 发布流水线里同一处堆内存溢出（既有，2026-12-05 发现） | 前面只修了 `ci.yml` 的 Build 步骤；`package.yml` 的 server deb job 有自己的前端构建步骤，从未设置堆上限，间歇性溢出。v0.32.4 发布时是碰巧通过的，打 tag 那次若溢出，发布会卡在半途 | `#406`：`NODE_OPTIONS` 提到 workflow 级别，四个 job 都继承。用修复后的 workflow 手动跑了一次 Package，7 个构建 job 全部通过 |
| 关闭一个 pane 会改写并广播所有其他 tab（`e46bbc6b` 引入） | 写操作转发到类型化实现后，无变化的移除也返回归一化布局；而清理逻辑靠比较输入与输出判断 tab 是否变化。CI 全绿，因为没有测试覆盖这个场景 | 无变化的写操作原样返回输入；三个测试在修复前失败、修复后通过，其中包括一个管理器层面的回归测试 |

**F4 最终数字**（多行感知的统计，范围 `src/`、`src-tauri/src`、`cli/src`）：

| | 生产代码整文件豁免 | 仅 `cfg(test)` |
| --- | --- | --- |
| 基线 `6cbc3d4b` | 35（全部在 `src/`） | 4 |
| 当前 `dev` | **0** | 4（三个 crate 的 `lib.rs` / `main.rs`） |

**验证边界**：本机为 macOS，没有 Windows MSVC 工具链，也没有 GTK/WebKit 与 musl 交叉编译所需的 C 工具链（`ring` 无法为 musl 构建），平台专属代码只能靠 CI 验证。macOS 上看不见三类代码：`cfg(windows)` 与 `cfg(target_os = "linux")` 的项整段不编译；`cfg(any(target_os = "linux", test))` 的项只在测试构建里编译，而测试构建豁免 `unwrap` / `expect`；模块级 `#![allow]` 会掩护整个子模块树。对 Linux 专属代码做过的人工审查漏掉了上述 3 处，人工审查不能替代 CI。

**结果**：Windows CI 在 `87f29d3b` 全部通过；Linux CI 在 `1f026f12` 全部通过（fmt、clippy、全 workspace 测试、类型生成物校验）。此后改动 lint 策略或平台专属代码，以这两个 workflow 的结果为准。

---

## 附录 A：证据索引

| 编号 | 证据 |
| --- | --- |
| A1 | `src/app_state.rs:21`（AppState）；34 个 `impl FromRef<AppState>` |
| A2 | `Cargo.toml:95`（`[lints.clippy]` 仅根包）；无 `[workspace.lints]` |
| B1 | `src/main.rs` 与 `src-tauri/src/embedded_server/router.rs:45`（各 143 条、路径集合一致）；`router.rs` 的 "Keep in sync" 注释；`tests/router_parity.rs:1-12`（128/121 已过时） |
| B2 | `src/main.rs` 中 `.nest(` 数量为 0 |
| C1 | `src/session/manager.rs:86`、`:103-106` |
| C2 | `src/session/snapshot.rs:54`；`frontend/src/types/pane.ts:88`、`:151`；`src/` 中 161 处 `serde_json::Value` |
| C4 | `src/settings/io.rs:102`；`src/session/snapshot.rs:23` |
| D1 | 无类型生成依赖；`src/openapi.rs` 为会话 handler，非 OpenAPI spec |
| D2 | `src/openapi.rs:17`；`src/tabs/service.rs:19`；`src/workspace/viewer.rs:48` |
| D4 | `src/ws/types.rs`；`src/ws/sync.rs`（1201 行）；`frontend/src/composables/sync/useSyncWebSocket.ts`（958 行） |
| E1 | `useTerminal.ts` 2552；`OutlinePanel.vue` 1618；`GeneralTab.vue` 1573；`useAppCore.ts` 1556；`PluginsTab.vue` 1425；`TabBar.vue` 1276；`TerminalPane.vue` 1271 |
| E2 | 30 个 `export async function api*`；11 处裸 `fetch(`；`frontend/src/composables/apiBase.ts:341` |
| E3 | `useAppCore.ts:629` 与 `useDetachedTab.ts:135` 重复 `genPaneId` |
| F1 | `frontend/eslint.config.js` 存在；workflow 中无 ESLint |
| F2 | `ci.yml:34-39` 仅 type check + build；`windows-ci.yml:100` 才跑 `pnpm test` |
| F3 | `ci.yml:71`、`:74` 未带 `--workspace` |
| F4 | `src/` 1428 处 `unwrap`/`expect`；基线 35 个生产文件带整文件 allow，另有 4 个仅测试文件（v0.4 多行感知复核；此前记为 26 是单行 grep 的少算）；热点：`proxy/relay.rs` 45、`proxy/mod.rs` 25、`proxy/external.rs` 22 |
| F5 | 无 Dependabot 配置；无 cargo-deny/cargo-audit |
| G1 | `tower-http` 已依赖；无 `TraceLayer` |
| G2 | 无 metrics 依赖；`src/monitor.rs` 仅主机指标 |
| I3 | 2026-12-10 实测：`docs/zh/internals` 14 篇 vs `docs/en/internals` 9 篇；差异由 `translation-pending.txt` 登记 |
| I5 | 1912 次提交中同一维护者的两个作者身份合计 1647 次（约 86%）；模块 owner 表见 `docs/en` 与 `docs/zh` 的 `internals/dev-map.md` |

## 附录 B：术语

| 术语 | 含义 |
| --- | --- |
| 组合根（Composition Root） | 应用启动时装配所有依赖的地方，本项目为 `src/main.rs` 与 `src-tauri/src/embedded_server/` |
| Strangler | 新旧实现并存、逐块替换、最后删除旧实现的迁移模式 |
| 契约测试 | 验证跨模块/跨端接口形状与不变量的测试，而非验证具体业务输出 |
| ADR | Architecture Decision Record，记录架构决策及其后果 |
| P0/P1/P2 | 本文件第 2.2 节定义的优先级 |
