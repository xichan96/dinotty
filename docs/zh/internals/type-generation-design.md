# Rust → TypeScript 类型生成设计

> 状态：已落地（第 1–5 步）。实测数字与落地过程中偏离本设计的地方见[架构优化路线图](./architecture-optimization-roadmap.md)第 8 节  
> 更新时间：2026-12-06  
> 范围：`src/`（Rust DTO）、`frontend/src/types/`、`.github/workflows/`  
> 对应路线图：`docs/zh/internals/architecture-optimization-roadmap.md` 的 D1（类型生成）与 D4（WS 消息共享）  
> 前置设计：[强类型 PaneLayout 设计](./typed-pane-layout-design.md)  
> 关联文档：[Event Bus](./event-bus.md)、[Tabs 与 Pane API](../api/tabs-panes-api.md)

---

## 1. 背景与目标

前端与后端之间目前有三份手写契约：

1. Rust serde 类型（`src/ws/types.rs`、`src/session/types.rs` 等）；
2. 前端镜像 `frontend/src/types/protocol.ts`（540 行）；
3. 散落在 composable 里的二次镜像（`useTabApi.ts`、`attentionReconcile.ts`、`useNotification.ts`、`types/workspace.ts`、`types/template.ts`）。

布局树更特殊：Rust 侧根本没有类型，唯一 schema 在前端 `frontend/src/types/pane.ts`（见 C2 设计）。这导致契约只能靠人肉同步，且已经出现可复现的漂移。

本设计要回答四个问题：

1. 选哪个生成工具，为什么；
2. 第一个切片覆盖哪些类型；
3. 生成物放哪、如何构建、CI 如何保证“重新生成无 diff”；
4. WS 消息（D4）如何借用同一机制，并处理未知消息与版本。

### 目标

- 至少 `PaneLayout`、`TabInfo`、Sync WS 消息由 Rust 单一真相源生成。
- 生成物提交仓库，前端构建与类型检查不依赖 Rust。
- CI 在 Linux 与 Windows 都能发现“忘记重新生成”。
- 不改变 wire 形状；类型生成只提供编译期约束。

### 非目标

- 不做运行时校验（JSON Schema/zod）；未知 WS 消息仍靠前端类型守卫忽略。
- 不生成 REST 请求体、模板、设置、`/ws/events`、Tauri IPC（后续可扩展）。
- 不引入 OpenAPI 规范（路线图 D3）。
- 本设计不实现代码；所有改动分步落地。

---

## 2. 现状与证据

### 2.1 没有任何生成基础设施

- 根 `Cargo.toml` 与 `Cargo.lock` 中没有 `ts-rs`、`typeshare`、`specta`、`schemars`（`schemars` 仅作为 Tauri 的传递依赖存在）、`utoipa`。
- `frontend/src/types/generated/` 不存在。
- `scripts/` 中没有 codegen；`build.rs`（根与 `src-tauri`）只监听 `frontend/dist`。
- CI 中没有任何生成或 diff 检查（`.github/workflows/ci.yml:48-74`）。

### 2.2 漂移实例

| # | 漂移 | 证据 |
| --- | --- | --- |
| 1 | `process_exited`、`command_finished` 由 Rust 发送，TS 联合类型完全没有 | `src/session/types.rs:68-80`；`frontend/src/types/protocol.ts:445-476` |
| 2 | `session_exit` 在 Rust 是 unit variant，不带 `pane_id`；TS 要求 `pane_id: string` | `src/ws/types.rs:158`；`protocol.ts:72-75` |
| 3 | `notify` 的 `sourcePaneId` 只在 Rust 侧发送，TS `SyncNotify` 没有 | `src/session/types.rs:145`；`protocol.ts:363-374` |
| 4 | Mission Control 的 `selected_*` 在 Rust 总是序列化 `null`/string；TS 写成可选 `?: string`，丢掉了“显式 null 表示清除”的语义 | `src/session/types.rs:203-226`；`protocol.ts:178-202` |
| 5 | `TabInfo` 的 `workspace_id` 总是序列化（含 `null`）；前端 `ListTabsResult` 写成 `workspace_id?: string \| null`，可空语义不完整 | `src/session/types.rs:251-256`；`useTabApi.ts:25-33` |
| 6 | Sync WS 的 `ssh_auth_prompt` 是 `serde_json::json!` 临时拼的，不在 `SyncMsg` 枚举里；TS 却有类型 | `src/ws/sync.rs:269-273`；`protocol.ts:227-231` |
| 7 | 设置版本：前端 `SETTINGS_SCHEMA_VERSION = 14`，Rust `CURRENT_SETTINGS_VERSION = 16` | `frontend/src/composables/settings/useSettings.ts:16`；`src/settings/types/mod.rs:23` |
| 8 | `Workspace` 在 TS 侧额外带客户端字段 `tab_badge`，与 Rust 同名类型不同形 | `frontend/src/types/workspace.ts:1-11`；`src/workspace_mgmt/mod.rs:27-40` |

这些不是“可能发生”，而是当前代码事实。生成类型不会自动修复语义，但会让第 1–5 条在编译期暴露，并阻止继续漂移。

### 2.3 已有的迁移/校验范式

- `src/settings/io.rs:102-199`：显式版本号 + 逐级 `if version < N` 迁移 + 幂等保存。
- `src/settings/tests/migrations.rs:5-28`：旧 JSON → 迁移 → 断言 → 再迁移幂等。
- `scripts/check-workspace-version.py` 在 `package.yml:108-116` 被调用，是“脚本化契约检查”的先例。

类型生成应沿用同样的思路：**生成物提交 + CI 重生成比对**，而不是每次构建都调用生成器。

---

## 3. 方案对比

### 3.1 对比表

| 维度 | ts-rs | typeshare | schemars + json-schema-to-typescript | utoipa |
| --- | --- | --- | --- | --- |
| 工作方式 | 在 Rust 类型上 `derive(TS)`，测试导出 `.ts` | 在类型上加 `#[typeshare]`，独立 CLI 生成 | `derive(JsonSchema)` → JSON Schema → Node 工具转 TS | 在 handler/DTO 上加 OpenAPI 注解，生成 spec |
| 额外工具链 | 无（Rust 测试即可） | 需要安装 `typeshare-cli` | 需要 Node + `json-schema-to-typescript` | 需要 OpenAPI 生成器 + 前端 `openapi-typescript` |
| 与 serde 兼容 | 默认 `serde-compat`，识别 `rename` / `rename_all` / `tag` / `skip` / `default` | 识别常用 serde 属性 | 需要同时维护 serde 与 schemars 两套注解 | 注解与 serde 分离，容易重复 |
| tagged enum 表达 | 原生支持内部 tag，生成判别联合 | 支持，但 `flatten` 限制较多 | JSON Schema `oneOf + const` 可表达，输出较冗长 | 面向 HTTP，不覆盖 WS |
| `flatten` | 支持（结构体/Map），spike 验证具体组合 | 已知不支持/支持不完整 | 通过 `allOf`，输出质量一般 | 不适用 |
| 借用类型（`&'a str`） | 需验证；TS 无生命周期 | 需 `'static` 或自持类型 | 同左 | 同左 |
| 精确控制（`string` 而非 `number`） | `#[ts(type = "string")]` | 有限 | 通过 schema 覆盖 | 有限 |
| 维护活跃度/依赖 | 低侵入、活跃 | 工具链重、更新慢 | 两个生态、维护面最大 | 偏 HTTP/文档 |
| 复用价值 | 仅 TS | TS/Swift/Kotlin | 可复用为 OpenAPI/D3 | 主要服务 D3 |
| 结论 | **采用** | 不采用 | 暂不采用 | 留给 D3 |

### 3.2 为什么选 ts-rs

1. **侵入最小**：一个 derive + 少量 `#[ts(...)]`；不需要新二进制、npm 包或构建脚本。
2. **生成时机可控**：`#[ts(export)]` 生成的测试只在 `cargo test` 时写文件；生产构建不写盘。配合 feature gate，默认构建完全不受影响。
3. **与现有 serde 一致**：项目已经在用 `#[serde(tag = "...", rename_all = "...")]`；ts-rs 的 `serde-compat` 能直接读取这些属性，避免维护第二套注解。
4. **CI 简单**：`cargo test --features typegen export_bindings` + `git status --porcelain`，不需要 Node。
5. **可精确修正 wire 事实**：`#[ts(type = "string")]` 能表达“u64 序列化成十进制字符串”这类 serde 自定义序列化。

### 3.3 不采用 typeshare 的理由

- 需要额外安装并固定 CLI 版本（`cargo install typeshare-cli` 或下载二进制），CI 与本地多一个工具。
- 对 `#[serde(flatten)]` 的支持不完整；本项目的 `SyncMsg::StateDelta/Snapshot/MarkReadResult` 和 `SyncClientMsg::MarkRead` 都依赖 flatten。
- 输出目标包含 Swift/Kotlin，但我们只需要 TS；引入的复杂度没有对应收益。

### 3.4 不采用 schemars + json-schema-to-typescript 的理由

- 需要为每个类型同时维护 serde 与 JsonSchema 两套 derive；对 `#[serde(with = "decimal_string")]` 这类自定义序列化，schema 仍要手写。
- 中间 JSON Schema 会丢失部分判别联合的表达力，生成结果通常是冗长的 `oneOf`，前端可读性差于 ts-rs 的直接联合类型。
- 需要 Node 工具链参与生成，CI 的“纯 Rust 校验”优势消失。
- 它的优势是能顺带产出 API schema；这属于 D3，届时可以单独评估，不影响本设计。

### 3.5 不采用 utoipa 的理由

- utoipa 面向 HTTP handler 与 OpenAPI 文档，无法覆盖 Sync WS 的内部消息与持久化布局。
- 需要给每个 handler 增加注解，改动面远大于 D1 的收益。
- 若做 D3，utoipa 是候选；与 D1 不冲突。

---

## 4. 方案设计（ts-rs）

### 4.1 依赖与 feature

根 `Cargo.toml`：

```toml
[features]
default = ["server"]
server = []
# 仅生成 TypeScript 绑定时启用；生产二进制不包含导出代码。
typegen = ["dep:ts-rs"]

[dependencies]
ts-rs = { version = "10", optional = true }
```

说明：

- 先用 spike 锁定一个精确版本（写入 `Cargo.lock`）；升级 ts-rs 作为独立 PR，避免生成物与依赖升级混在一起。
- `ts-rs` 的 `serde-compat` 默认开启；若 spike 发现需要显式开启，则在 features 中写明。
- `src-tauri` 与 `cli` 不需要该 feature；workspace 统一构建时保持关闭。

### 4.2 标注方式

```rust
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export))]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PaneLayout {
    Leaf(LeafPane),
    Split(SplitPane),
}
```

```rust
#[cfg_attr(feature = "typegen", derive(ts_rs::TS))]
#[cfg_attr(feature = "typegen", ts(export))]
#[derive(Serialize, Clone)]
pub struct TabInfo {
    pub tab_id: String,
    pub pane_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub layout: Option<PaneLayout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub active_pane_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub connection_id: Option<String>,
    /// 总是序列化（含 null），因此 **不能** 加 `ts(optional)`。
    pub workspace_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typegen", ts(optional))]
    pub title: Option<String>,
}
```

两条规则：

1. `#[serde(skip_serializing_if = "Option::is_none")]` ↔ `#[ts(optional)]`。前者表示字段可能缺席，TS 必须生成 `field?: T`。
2. 没有 skip 的 `Option<T>` 保持 `T | null`，对应“显式 null 表示清除”的语义（`workspace_id`、`selected_*`）。

### 4.3 已知映射与需要的显式注解

| serde 现状 | ts-rs 默认 | 处理 |
| --- | --- | --- |
| `#[serde(rename = "paneId")]` | 识别，生成 `paneId` | 无需额外注解 |
| `#[serde(rename_all = "camelCase")]` | 识别 | 无需额外注解 |
| `#[serde(tag = "type")]` | 生成判别联合 | 无需额外注解 |
| `#[serde(flatten)]` | 生成交叉类型（spike 验证） | 若失败，对该字段用 `#[ts(type = "...")]` 手写 |
| `Option<T>` + `skip_serializing_if` | 默认可能生成 `T \| null` | 加 `#[ts(optional)]` |
| `Option<T>` 无 skip | `T \| null` | 保持，用于“显式 null” |
| `#[serde(with = "decimal_string")] u64` | `number`（错） | 加 `#[ts(type = "string")]` |
| `serde_json::Value` | `any` | 若该字段语义可控，改为 `unknown`；或在生成物中加 `#[ts(type = "unknown")]` |
| `usize` / `u64`（数值语义） | `number` | 可接受；超过 2^53 的语义值应改成字符串字段 |
| `#[serde(untagged)]` enum | 支持有限 | `AttentionTarget` 用 `#[ts(type = "{ paneId: string } \| { notifId: string }")]` |
| 借用字段 `&'a str` | 预期 `string`（spike 验证） | 若失败，见 4.4 |
| `&'static str` 常量 | `string` | 可接受 |

本项目必须显式处理的字段（来自 `src/attention/types.rs` 与 `src/notification/types.rs`）：

```rust
#[cfg_attr(feature = "typegen", ts(type = "string"))]
#[serde(with = "decimal_string")]
pub revision: u64,

#[cfg_attr(feature = "typegen", ts(type = "string | null"))]
#[serde(with = "optional_decimal_string", default)]
pub latest_event_seq: Option<u64>,
```

涉及：`StateDelta.revision`、`Snapshot.revision`、`PaneDelta.latest_event_seq`、`PaneDelta.read_through_seq`、`MarkReadResult.applied_at_revision`。这些字段在 wire 上是十进制字符串，生成成 `number` 会让前端写错比较逻辑。

### 4.4 `ServerMsg<'a>` 的借用问题

`src/ws/types.rs:119-164`：

```rust
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg<'a> {
    Output { data: &'a str },
    ShellInfo { shell_type: &'a str },
    ...
}
```

这是终端输出热路径，不能为了生成类型把 `&'a str` 改成 `String`（每个 64KB chunk 多一次拷贝）。

处理顺序：

1. **spike 先验证** ts-rs 是否接受带生命周期参数的导出类型。若接受（预期映射为 `string`），直接使用。
2. 若 ts-rs 拒绝，则**不把 `ServerMsg` 放进第一个切片**；先在 D4 范围内生成 `ClientMsg`、`SyncMsg`、`SyncClientMsg`（都是 owned 类型）。`ServerMsg` 继续使用手写 TS，直到确认无性能损失的方案（例如仅 `feature = "typegen"` 时编译一个 owned 镜像，并用穷尽性测试保证两个枚举变体一致）。
3. 不采用“全量改 owned”作为默认方案；如果确实需要，必须附一次终端输出基准（`bench/` 已有基础设施）。

**Spike 结果（2026-12-06，ts-rs 10.1.0）**：接受。ts-rs 接受带生命周期参数的 `ServerMsg<'a>`，`&'a str` 字段直接生成 `string`，不需要 `#[ts(as = "…")]`。已按第 1 条导出：只加了 `cfg_attr` 标注，Rust 类型与输出路径都没有改，所以第 3 条的基准不适用。

### 4.5 生成物示例

`TS_RS_EXPORT_DIR=frontend/src/types/generated`，每个类型一个文件：

`frontend/src/types/generated/TabInfo.ts`（示意）：

```ts
// This file was generated by ts-rs. Do not edit manually.
import type { PaneLayout } from "./PaneLayout";

export type TabInfo = {
  tab_id: string;
  pane_id: string;
  layout?: PaneLayout;
  active_pane_id?: string;
  cwd?: string;
  connection_id?: string;
  workspace_id: string | null;
  title?: string;
};
```

`frontend/src/types/generated/PaneLayout.ts`（示意）：

```ts
import type { LeafPane } from "./LeafPane";
import type { SplitPane } from "./SplitPane";

export type PaneLayout = { type: "leaf" } & LeafPane | { type: "split" } & SplitPane;
```

（实际输出形式以 spike 为准；判别联合应保留 `type` 字面量。）

### 4.6 目录与导入

```text
frontend/src/types/generated/
├── index.ts            # 手写 barrel，只做 re-export
├── PaneLayout.ts
├── LeafPane.ts
├── SplitPane.ts
├── TabInfo.ts
├── SyncMsg.ts
├── SyncClientMsg.ts
├── ClientMsg.ts
├── Workspace.ts
├── Severity.ts
├── StateDelta.ts
├── PaneDelta.ts
├── NotifDelta.ts
├── Snapshot.ts
├── MarkReadResult.ts
├── MarkReadRequest.ts
├── McOp.ts
├── NavDir.ts
└── ...
```

- `index.ts` 是**手写**文件，内容只有 `export type { ... } from "./X"`；ts-rs 不生成 barrel。它不参与生成器 diff（内容稳定）。
- 生成文件带 `// This file was generated by ts-rs. Do not edit manually.` 头（ts-rs 默认生成类似提示）。
- 前端继续使用相对导入（仓库现状：188 处相对导入，仅 1 处 `@/`），如 `import type { TabInfo } from '../types/generated'`。
- `frontend/src/types/generated/` 加入 `.prettierignore` 与 ESLint ignore：生成物格式由 ts-rs 决定，避免格式化工具制造二次 diff。`vue-tsc` 仍会检查它。

---

## 5. 首个切片范围

### 5.1 纳入

| 组 | 类型 | 定义位置 | 说明 |
| --- | --- | --- | --- |
| 布局 | `PaneLayout`、`LeafPane`、`SplitPane`、`PaneKind`、`SplitDirection` | 新 `src/session/pane_layout.rs` | 依赖 C2 第 0 步；这是 D1 的第一个类型 |
| Tab DTO | `TabInfo` | `src/session/types.rs:238` | `tab_list` 与 REST 共用 |
| 工作区 | `Workspace` | `src/workspace_mgmt/mod.rs:27` | `SyncMsg::Workspace*` 的嵌套类型 |
| Sync 下行 | `SyncMsg`（含全部变体） | `src/session/types.rs:36` | `tab_list`、`layout_updated` 等 |
| Sync 上行 | `SyncClientMsg` | `src/ws/types.rs:56` | `update_layout`、`create_tab` 等 |
| 终端上行 | `ClientMsg`、`SizeClaim` | `src/ws/types.rs:10-54` | owned，无生命周期问题 |
| 嵌套 | `Severity`、`StateDelta`、`PaneDelta`、`NotifDelta`、`Snapshot`、`MarkReadResult`、`TargetResult`、`AttentionTarget`、`TargetStatus` | `src/attention/types.rs` | 需要十进制字符串注解 |
| 嵌套 | `MarkReadRequest`、`MarkReadReason`、`MarkReadPane`、`MarkReadNotif` | `src/notification/types.rs` | 被 `SyncClientMsg::MarkRead` flatten |
| 嵌套 | `McOp`、`NavDir` | `src/mission_control/mod.rs` | 前端已有手写镜像 |
| 嵌套 | `SuggestionItem` | `src/history.rs:28` | — |
| 嵌套 | `SshAuthPrompt` | `src/session/backend.rs:47` | — |
| 终端下行（条件） | `ServerMsg` | `src/ws/types.rs:119` | 仅当 spike 证明生命周期可用 |

### 5.2 不纳入（及理由）

| 类型 | 理由 |
| --- | --- |
| REST 请求体（`SplitPaneRequest`、`CreateTabRequest` 等，`src/tabs/types.rs`） | 与前端 `useTabApi.ts` 的改动面大，留待第二批 |
| `SessionSnapshot` / `TabSnapshot` | 服务端持久化格式，不是前端契约 |
| `MonitorData` / `MonitorHistory` | 字段随系统变化，前端目前按 `Record<string, unknown>` 处理 |
| `/ws/events`（`BusEvent`）与 `/ws/watch`（`WatchMessage`） | 独立协议，不属于 Sync/终端契约 |
| Tauri IPC payload（`src-tauri/src/main.rs`） | 与 WS 不同传输；后续可复用同一生成器 |
| 插件 `index.d.ts` | 插件作者 API，独立版本策略 |

原表中列出的“模板类型”与“设置”已纳入生成：`src/templates/types.rs` 与 `src/settings/types/` 的 wire 类型都带 `#[ts(export)]`，生成物位于 `frontend/src/types/generated/`，代表性文件有 `Template.ts`、`TemplateListResponse.ts`、`ApplyTemplateBody.ts`、`CreateTemplateResponse.ts`、`Settings.ts` 等。前端 `frontend/src/composables/settings/settingsTypes.ts` 的 `SettingsData` 已从生成的 `Settings` 派生，服务端新增字段不需要在客户端手写镜像。

设置的服务端持久化版本（`CURRENT_SETTINGS_VERSION = 16`）与前端 `SETTINGS_SCHEMA_VERSION = 14` 是两套不同的契约：前者决定 `settings.json` 的迁移，后者只是客户端向服务端申报的 legacy-preservation 版本（`src/settings/handlers.rs` 的 `preserve_current_settings_on_legacy_put` 按 `<12` / `<13` / `<14` 决定是否保留旧客户端不认识的字段）。两者数值不同不是生成漂移。

---

## 6. 构建集成

### 6.1 生成命令

ts-rs 的 `#[ts(export)]` 会为每个类型生成一个测试。生成物写入 `TS_RS_EXPORT_DIR`：

```bash
# scripts/gen-types.sh
#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"
export TS_RS_EXPORT_DIR="$repo_root/frontend/src/types/generated"
cargo test --quiet --features typegen export_bindings
```

`cargo test ... export_bindings` 只运行导出测试，不跑其余测试；输出目录由环境变量决定，避免依赖开发者当前工作目录。

### 6.2 “重新生成无 diff”检查

```bash
# scripts/check-generated-types.sh
#!/usr/bin/env bash
set -euo pipefail
repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"
./scripts/gen-types.sh
if [ -n "$(git status --porcelain -- frontend/src/types/generated)" ]; then
  echo "ERROR: generated TypeScript bindings are stale." >&2
  git status --porcelain -- frontend/src/types/generated >&2
  echo "Run scripts/gen-types.sh and commit the result." >&2
  exit 1
fi
```

使用 `git status --porcelain` 而不是 `git diff --exit-code`，因为后者漏掉新生成但未跟踪的文件。

### 6.3 CI 插入点

三个位置，全部**只需要 Rust**：

**`.github/workflows/ci.yml`，`backend` job**（Rust 已安装）：

```yaml
      - name: Check generated TypeScript bindings
        run: ./scripts/check-generated-types.sh
```

放在 `Check formatting` 之前或之后均可；建议紧跟 `Swatinem/rust-cache@v2`，在任何依赖生成物的构建之前失败。

**`.github/workflows/windows-ci.yml`**（PowerShell，`Type-check frontend` 之后）：

```powershell
$env:TS_RS_EXPORT_DIR = Join-Path $PWD 'frontend/src/types/generated'
cargo test --quiet --features typegen export_bindings
if (git status --porcelain -- frontend/src/types/generated) {
  throw "generated TypeScript bindings are stale"
}
```

**`.github/workflows/package.yml`，`prepare` job**（发布门禁，Rust 已安装、无需 Node）：

```yaml
      - name: Check generated TypeScript bindings
        run: ./scripts/check-generated-types.sh
```

说明：

- 不把生成步骤塞进 `frontend-build` job，因为那里没有 Rust；生成物必须提交，前端构建只依赖提交后的文件。
- 不把生成器放进 `build.rs`：会让每次 `cargo build` 都可能改工作区，且与“生成物提交、CI 校验”的策略冲突。
- 不默认在 `cargo test --all-targets` 中启用 `typegen`：否则测试会写文件，产生隐式副作用。

### 6.4 本地工作流

1. 修改 Rust DTO。
2. 运行 `scripts/gen-types.sh`。
3. 在 diff 中审查生成的 TS。
4. 与 Rust 改动一起提交。
5. 忘记执行时，CI 的 `check-generated-types.sh` 会给出明确的“stale”提示。

### 6.5 确定性要求

- 锁定 ts-rs 精确版本（`Cargo.lock`），升级单独 PR。
- 生成物不包含时间戳、随机 id、绝对路径。
- 字段顺序由声明顺序决定；不依赖 `HashMap` 遍历顺序（生成的是结构体字段，不是 map）。
- 生成目录固定为 `frontend/src/types/generated/`，不在 `dist/`、`seed/` 或 Tauri 生成的忽略目录中。

---

## 7. D4：WS 消息共享与未知消息

### 7.1 协议版本

当前 `sync_hello` 只有 `client_id`（`src/session/types.rs:110-112`），没有版本。建议：

```rust
/// 服务端在连接建立后第一条消息中声明协议版本。
pub const SYNC_PROTOCOL_VERSION: u32 = 1;

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SyncMsg {
    // ...
    SyncHello {
        client_id: String,
        protocol_version: u32,
    },
}
```

前端在收到后记录版本；未知版本只记录日志，不主动断开（与“忽略未知消息”一致）。这一步是 additive 的，旧前端会忽略新字段。

### 7.2 未知消息策略

现状：`useSyncWebSocket.ts` 的 `msg.type` 链式判断（`:322-909`）没有 `else` 分支，未知类型自然被忽略；但没有日志，也不存在穷尽性检查。

目标：

1. 生成 `SyncServerMsg` / `SyncClientMsg` 判别联合后，前端保留 `KNOWN_SYNC_TYPES` 常量，用 `Record<SyncServerMsg["type"], true>` 强制覆盖所有变体：

```ts
import type { SyncServerMsg } from '../types/generated'

/** 编译期穷尽性：新增 Rust 变体但忘记登记时，vue-tsc 失败。 */
const KNOWN_SYNC_TYPES: Record<SyncServerMsg['type'], true> = {
  tab_list: true,
  tab_created: true,
  // ...
}

const warnedUnknown = new Set<string>()

export function handleSyncMessage(raw: unknown): SyncServerMsg | null {
  if (typeof raw !== 'object' || raw === null || !('type' in raw)) return null
  const type = (raw as { type: string }).type
  if (!Object.hasOwn(KNOWN_SYNC_TYPES, type)) {
    if (!warnedUnknown.has(type)) {
      warnedUnknown.add(type)
      console.warn(`[sync] ignoring unknown message type: ${type}`)
    }
    return null
  }
  return raw as SyncServerMsg
}
```

2. 服务端对未知上行消息：`src/ws/sync.rs:299-301` 使用 `if let Ok(sync_msg) = serde_json::from_str::<SyncClientMsg>(&text)`，解析失败会被静默跳过。建议改为 `match` 并记录 `warn!("unknown sync message: {e}")`，连接保持不变；这与“未知即忽略”一致，只是增加可观测性。

3. 不引入“未知消息必须转发”的兼容层；WS 不是可扩展 RPC，未知即忽略。

### 7.3 首批修复的漂移

生成类型后，以下不一致必须一起修，否则生成物反而固化错误：

| 项 | 修法 |
| --- | --- |
| `process_exited` / `command_finished` 缺 TS | 生成后自动补齐；前端明确忽略或处理（先忽略，保留类型） |
| `session_exit.pane_id` | 前端实际未使用该字段（终端 socket 已知 pane）；建议从 TS 类型移除 `pane_id`，或在 Rust 变体中补上。需在 PR 中二选一并加测试 |
| `notify.sourcePaneId` | 生成后自动出现；前端按需要读取 |
| MC `selected_*` 可空 | 生成物应为 `string \| null`；前端把 `?:` 改为 `\| null` |
| `ssh_auth_prompt` 不在枚举 | 把 `src/ws/sync.rs:269-273` 的 `json!` 改成 `SyncMsg` 变体（D4 范围内的小重构） |
| `Workspace.tab_badge` | 保持客户端组合类型：`type UiWorkspace = Workspace & { tab_badge?: ... }`，不要污染生成类型 |

---

## 8. 分步落地计划

### 第 0 步：spike（1–2 天）

目标：用最小样例验证 ts-rs 对以下组合的行为，并记录结论：

- `#[serde(tag = "type")]` + newtype variant（`PaneLayout`）；
- `#[serde(flatten)]`（`SyncMsg::StateDelta`、`SyncClientMsg::MarkRead`）；
- `Option<T>` + `skip_serializing_if` vs `#[ts(optional)]`；
- `#[serde(with = "decimal_string")]` + `#[ts(type = "string")]`；
- `#[serde(untagged)]` + `#[ts(type = "...")]`（`AttentionTarget`）；
- `ServerMsg<'a>` 的生命周期；
- 多类型同名冲突（检查 `Snapshot`、`Workspace` 等是否重名）。

产物：`docs/zh/internals/type-generation-spike.md`（临时，可合并回本设计）或 PR 描述中的结论表。spike 不合并生产代码。

### 第 1 步：生成 `PaneLayout`（依赖 C2 第 0 步）

- 加 feature 与依赖。
- 给 `PaneLayout` 家族加 `cfg_attr` 标注。
- 运行生成脚本，提交 `frontend/src/types/generated/PaneLayout.ts` 等。
- 前端 `pane.ts` 改为：

```ts
import type { LeafPane, SplitPane, PaneLayout, PaneKind } from './generated'
export type { LeafPane, SplitPane, PaneLayout, PaneKind }
// 运行时函数（migrateTab / ensureSplitRoot / findLeaf ...）保留
```

- 验收：`vue-tsc` 通过；`pane.ts` 不再重复定义 interface；布局相关测试全绿。

### 第 2 步：生成 `TabInfo` / `Workspace`

- 给两个类型加标注；`SyncTabList.tabs` 改为 `TabInfo[]`。
- `ListTabsResult.tabs` 改用 `TabInfo`。
- `Workspace.tab_badge` 改为客户端组合类型。
- 验收：`protocol.ts` 中不再有内联的 tab/workspace 对象字面量。

### 第 3 步：生成 Sync WS 消息

- 标注 `SyncMsg`、`SyncClientMsg` 及其嵌套类型。
- `frontend/src/types/protocol.ts` 变为 re-export shim（strangler）：旧名字继续导出，实现改为生成类型；调用方零改动。
- 修复第 7.3 节的漂移。
- 验收：`protocol.ts` 中 `Sync*` interface 的数量降为 0（保留别名与工具类型）。

### 第 4 步：终端 WS

- 标注 `ClientMsg`、`SizeClaim`；`ServerMsg` 按 spike 结论决定是否纳入。
- `useTransport.ts` / `useTerminal.ts` 改为导入生成类型。
- 验收：`ServerMsg` 若纳入，必须附一次 `bench/` 输出路径基准，确认无性能回退；否则保持手写并在文档中登记。

### 第 5 步：清理与门禁

- 删除重复的手写 interface；保留 UI 运行时类型（`TerminalTab`、`PluginTab`）作为组合类型。
- 在 `ci.yml`、`windows-ci.yml`、`package.yml` 增加检查。
- 验收：`grep -rn "layout: any" frontend/src` 归零（或仅剩明确的适配层）。

### 回滚

| 步骤 | 回滚方式 | 影响 |
| --- | --- | --- |
| 第 0 步 | 删除 spike 分支 | 无 |
| 第 1–2 步 | 回退提交；生成文件可保留（仍是合法 TS） | 前端可继续用生成类型，或改回手写 |
| 第 3–4 步 | 恢复 `protocol.ts` 手写实现 | wire 不变 |
| 第 5 步 | 移除 CI 步骤 | 无运行时影响 |

因为生成物是普通 TS 文件，回滚生成器不会破坏前端构建；这是“提交生成物”策略的优点。

---

## 9. 风险与缓解

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| ts-rs 对 `flatten` / 内部 tag 的支持与预期不符 | 第 0 步阻塞 | spike 先行；逐类型降级到 `#[ts(type = "...")]` 手写字段 |
| 生成物在 ts-rs 升级后大面积变化 | diff 噪音、审查困难 | 锁定精确版本；升级单独 PR，并只允许“无类型语义变化”的 diff |
| feature gate 被遗忘，CI 未真正编译导出路径 | 生成物悄悄过期 | `check-generated-types.sh` 显式 `--features typegen`；Windows 单独步骤 |
| `serde_json::Value` 映射为 `any`，类型收益打折 | 关键载荷仍无约束 | 首个切片中把 `Event.data`、`MonitorData.data` 标注为 `unknown`；后续逐个替换为具体 DTO |
| 生成类型只是编译期约束，运行时仍可能收到非法 JSON | 前端可能崩溃 | 保留第 7.2 节的类型守卫；未来可引入 zod（独立提案） |
| 生成目录被 Prettier/ESLint 改写 | CI diff 不稳定 | `.prettierignore` + ESLint ignore；生成器输出即仓库格式 |
| 同名类型跨模块冲突 | 文件覆盖或导入歧义 | 生成前检查类型名；必要时加模块前缀（如 `AttentionSnapshot`） |
| `ServerMsg` 借用类型无法生成 | 终端契约仍手写 | 按 4.4 节处理；不牺牲热路径性能 |
| 前端 `protocol.ts` 作为 shim 长期存在 | 形成第二层间接 | 第 5 步删除 shim，直接导入 `types/generated` |

---

## 10. 验收标准

> 勾选状态为 2026-12-06 的实测；未勾选的两项在条目后写明差在哪。

- [x] `Cargo.toml` 有 `typegen` feature；默认构建不依赖 ts-rs，`cargo build` 行为不变。
- [x] `PaneLayout`、`TabInfo`、`SyncMsg`、`SyncClientMsg` 由 Rust 生成 TS；生成物提交在 `frontend/src/types/generated/`。
- [ ] `frontend/src/types/pane.ts`、`protocol.ts` 不再手写这些类型的结构，只保留别名、运行时函数与 UI 组合类型。`protocol.ts` 已完成；`pane.ts` 里的 `LeafPane` / `SplitPane` / `PaneLayout` 是前端的客户端模型，与线上类型不同，未替换（并入强类型 PaneLayout 设计的第 5 步后半）。
- [ ] `scripts/gen-types.sh` 与 `scripts/check-generated-types.sh` 可在本地和 CI 运行；Linux、Windows、发布门禁三处都有检查。目前只有 Linux CI（`ci.yml`）运行它。
- [x] 故意修改 Rust 字段但不重新生成时，CI 在“重新生成无 diff”步骤失败，并打印 stale 文件列表。未提交的新文件与孤儿文件同样会被发现。
- [x] 第 7.3 节的 6 项漂移全部处理，并有对应测试或类型断言。`Workspace` 由生成类型与客户端字段 `tab_badge` 组合而成（`frontend/src/types/workspace.ts`）。
- [x] `ServerMsg` 若未纳入生成，文档中明确记录原因、性能约束和后续方案。已纳入生成：spike 通过，见 4.4。
- [x] `vue-tsc --noEmit`、`pnpm build`、`cargo test`、`cargo clippy -- -D warnings` 全绿（本机 macOS；Linux 与 Windows 以 CI 为准）。
- [x] 生成物不含时间戳、绝对路径；同一输入重复生成字节一致。

---

## 11. 需要用户决策的事项

1. **`ServerMsg<'a>` 是否为了生成改成 owned？** 本设计建议不改：先验证 ts-rs 对生命周期的支持；不支持则首个切片不纳入终端下行，避免在每 64KB 输出 chunk 上增加一次拷贝。若接受少量性能成本换取覆盖完整，可在 spike 后单独评估。
2. **`session_exit` 的 `pane_id` 修哪边？** 从 TS 类型删除（前端未使用）成本最低；给 Rust 变体补字段更一致但改变 wire。本设计倾向“删除 TS 字段 + 注释说明 pane 来自 socket”，需要确认没有外部消费者。
3. **生成物是否也纳入 `frontend/src/types/template.ts` 等 REST 镜像？** 本设计把它们留到第二批；若希望一次覆盖更多契约，可在第 3 步后追加。
4. **是否允许在生成目录上关闭 ESLint/Prettier？** 本设计建议关闭，以保证生成器输出与仓库一致。若团队要求所有 TS 都过 lint，则生成脚本需要追加格式化步骤，并接受 CI 依赖 Node。

---

## 12. 附录：相关文件索引

| 类别 | 文件 |
| --- | --- |
| Rust WS 类型 | `src/ws/types.rs`、`src/session/types.rs` |
| Rust 嵌套 DTO | `src/attention/types.rs`、`src/notification/types.rs`、`src/mission_control/mod.rs`、`src/workspace_mgmt/mod.rs`、`src/history.rs`、`src/session/backend.rs` |
| 布局（本设计前置） | `src/session/pane_layout.rs`（新）、`frontend/src/types/pane.ts` |
| 前端镜像 | `frontend/src/types/protocol.ts`、`frontend/src/types/workspace.ts`、`frontend/src/composables/layout/useTabApi.ts`、`frontend/src/composables/notification/attentionReconcile.ts`、`frontend/src/composables/notification/useNotification.ts` |
| 生成物 | `frontend/src/types/generated/`（新） |
| 构建/CI | `Cargo.toml`、`frontend/tsconfig.json`、`frontend/eslint.config.js`、`frontend/.prettierignore`、`.github/workflows/ci.yml`、`.github/workflows/windows-ci.yml`、`.github/workflows/package.yml` |
| 脚本 | `scripts/gen-types.sh`（新）、`scripts/check-generated-types.sh`（新）、既有范式 `scripts/check-workspace-version.py` |
| 迁移范式 | `src/settings/io.rs:102-199`、`src/settings/tests/migrations.rs:5-28` |
