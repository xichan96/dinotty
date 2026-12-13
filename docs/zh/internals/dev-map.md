# 开发地图与模块所有者

本页面向贡献者与编码 agent，是长期维护的架构导览。它说明主要职责落在哪
里、每个核心模块的 owner 是谁、应由谁做第二读者评审。请保持本页不含机器
特定路径与易变的行号；核心模块搬迁或换人时，在同一 PR 内更新 owner 表。

降低 bus factor 是路线图 I5 的目标。配套规则——核心模块的 PR 至少需要一名
非原作者评审——写在根目录
[CONTRIBUTING.md](https://github.com/xichan96/dinotty/blob/dev/CONTRIBUTING.md)。

## 运行形态

Dinotty 是一个终端与工作台应用：

- **服务端**（`src/`，crate `dinotty-server`）：axum HTTP/WS、PTY 与 SSH
  会话、终端 socket 与 sync socket、插件、设置、工作区文件、鉴权与 token。
- **桌面壳**（`src-tauri/`）：Tauri command、内嵌服务端的组合根、窗口、托
  盘、自启动与平台专属代码。
- **CLI**（`cli/`）：`dinotty` 命令行客户端。
- **前端**（`frontend/src/`）：Vue 3 + TypeScript + Pinia。tab 持有一棵递
  归的分屏布局树，叶子是 `terminal | plugin | files | web` 之一。

两个 HTTP 宿主都挂载 `src/` 里同一批领域路由 builder。桌面宿主只额外挂自己
的路由（静态资源、原生 handler）并显式覆盖少数接口；`tests/router_parity.rs`
与 `tests/openapi_parity.rs` 保证两个宿主与 `docs/openapi.yaml` 一致。

## 仓库布局

| 路径 | 职责 |
| --- | --- |
| `src/` | 服务端库与二进制：路由、会话、WebSocket、插件、设置、工作区、鉴权、token、持久化 |
| `src-tauri/` | 桌面壳：Tauri command、内嵌服务端组合根、窗口/托盘/自启动 |
| `cli/` | CLI 客户端 |
| `frontend/src/` | Vue 界面、composable、store、生成的 wire 类型 |
| `tests/` | 集成与契约测试（路由/OpenAPI parity、token scope、SSH 冒烟、终端 socket） |
| `docs/` | 中文（`docs/zh/`）与英文（`docs/en/`）文档；ADR 在 `docs/adr/` |
| `scripts/` | 类型生成、生成物校验、测试分层、覆盖率 |

## 核心模块与所有者

Owner 负责方向与最终评审。第二读者是预期能独立评审、并最终能独立改动该模块
的人。`待指定` 表示还没有分配第二读者——不要编造人名；有人真正承担后再填写。

| 模块 | 主要路径 | 职责 | Owner | 第二读者 |
| --- | --- | --- | --- | --- |
| 会话生命周期 | `src/session/` | `SessionManager` 组合、`SessionRegistry`、`LayoutRegistry`、`SyncFanout`、快照、恢复、锁序 | @xichan96 | 待指定 |
| WebSocket | `src/ws/` | 终端 socket、sync socket、消息类型与分发、Mission Control 广播 | @xichan96 | 待指定 |
| 插件 | `src/plugin/` | 安装/更新、执行、存储、托管进程、插件工作区 API | @xichan96 | 待指定 |
| 设置 | `src/settings/` | 设置读写与迁移、主题、语言包、远程服务器 | @xichan96 | 待指定 |
| 工作区 | `src/workspace/`、`src/workspace_mgmt/` | 文件浏览/编辑 API、上传、git、远程镜像、工作区注册表 | @xichan96 | 待指定 |
| 鉴权与 token | `src/auth/`、`src/token.rs` | 登录与会话鉴权、token capability 与路径 scope、中间件 | @xichan96 | 待指定 |
| 桌面 / Tauri | `src-tauri/src/` | Tauri command、内嵌服务端路由、自启动、窗口、托盘、平台代码 | @xichan96 | 待指定 |
| 前端终端 | `frontend/src/composables/terminal/`、`frontend/src/components/terminal/` | xterm 装配、输入/IME、尺寸所有权、写队列、触屏选区 | @xichan96 | 待指定 |
| 前端应用外壳 | `frontend/src/composables/`、`frontend/src/App.vue`、`frontend/src/stores/` | tab/pane 编排、预览、设置与插件 UI 接线 | @xichan96 | 待指定 |

[`.github/CODEOWNERS`](https://github.com/xichan96/dinotty/blob/dev/.github/CODEOWNERS)
镜像这些路径。某个模块有了第二读者后，在同一 PR 里同时更新本表与
`CODEOWNERS`。

## 改动通常落在哪里

| 改动 | 起点 | 同时要改 |
| --- | --- | --- |
| 新增 HTTP 路由 | `src/<domain>/router.rs` 的领域 router | 两个组合根会自动 merge；补 `tests/router_parity.rs` 与 `docs/openapi.yaml` |
| 新增 WS 消息 | `src/ws/types.rs` 与对应 socket handler | 跑 `scripts/gen-types.sh`；更新 `frontend/src/types/generated/` 与消费方 |
| 新增设置项 | Rust 设置类型并抬迁移/版本号 | `frontend/src/composables/settings/useSettings.ts`；若导出则重新生成类型 |
| 新增 pane 类型 | `src/session/pane_layout.rs` | `frontend/src/types/pane.ts`、`components/split/PaneContent.vue`、`useSplitPane` |
| 桌面专属 command | `src-tauri/src/commands/` | 保持 host-local 路由/handler 清单显式，parity 测试才能精确 |
| 会话或锁行为 | `src/session/` 与 [Session 注册表设计](./session-registry.md) | 改行为前先补并发与锁序测试 |

## 约定与坑

- **测试**：`cargo test --workspace --all-targets` 与
  `pnpm --dir frontend test`。用 pnpm，不用 npx。CI 使用 Node.js 20；本地
  更新的 Node 可能出现环境相关的 vitest 失败。
- **测试位置**：集成测试放 `tests/`；单元测试与被测代码同目录，命名
  `*_tests.rs`（模块根用 `tests.rs`），不要写成大段内联
  `#[cfg(test)] mod tests`。
- **生成类型**：提交 `scripts/gen-types.sh` 的输出。CI 会因任何重新生成
  差异失败，包括新增但未提交的文件。
- **契约**：改路由或消息后，parity 测试、生成类型与 `docs/openapi.yaml`
  三者一致才算完成。
- **Lint**：不新增整文件 `#![allow(...)]`；用带理由的条目级 `#[expect]`。
  平台专属代码以 CI 为准，不能只靠本机 macOS 构建。
- **隔离实例**：不要碰正在运行的 Dinotty 实例（包括 8999 端口）。使用
  `589xx` 端口与 `DINOTTY_CONFIG_SUFFIX`；见
  [CONTRIBUTING.md](https://github.com/xichan96/dinotty/blob/dev/CONTRIBUTING.md)。
- **文档**：保持 `docs/zh/` 与 `docs/en/` 页面集合一致；运行
  `node docs/scripts/check-bilingual-docs.mjs` 与 `pnpm docs:build`。
- **状态所有权**：新增状态前先确定由服务端、Pinia store 还是 composable
  持有，以及断线重连后如何恢复；见
  [ADR 0004](../../adr/0004-state-ownership.md)。
- **提交**：Conventional Commits，英文，不加助手署名。

## 相关文档

- [Session 注册表设计](./session-registry.md)
- [Event Bus](./event-bus.md)
- [Token 权限系统](./token-system.md)
- [测试、覆盖率与 flaky 测试](./testing.md)
- [持久化清单](./persistence-inventory.md)
- [架构优化路线图](./architecture-optimization-roadmap.md)