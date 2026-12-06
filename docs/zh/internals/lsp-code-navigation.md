# LSP 代码导航（Monaco 自带客户端实现）

> 状态：v3，已实现首个可运行版本（前端 LSP 客户端）
> 更新时间：2026-12-06
> 范围：桌面端（macOS / Windows / Linux）、Web；SSH pane 暂不支持
> 英文名：LSP Code Navigation
> 触发方：编辑器内用户操作（F12 / ⇧F12 / ⌘F12 / Alt+F12 / Ctrl+Click / 右键菜单）

## 0. 为什么改成前端实现

Monaco 0.55 自带一个完整的 LSP 客户端：`monaco.lsp.MonacoLspClient`（由 `monaco-editor/esm/vs/editor/editor.main.js` 导出，源码在 `esm/external/monaco-lsp-client/`）。它实现了 definition / declaration / typeDefinition / implementation / references / hover / documentSymbol / completion / diagnostics / semantic tokens 等整套 feature，并自带 `didOpen/didChange/didClose` 同步。

因此本版把 **LSP 会话放在浏览器**，后端只负责：

1. 找到语言服务器程序并启动进程；
2. 在 WebSocket JSON 消息与 stdio `Content-Length` 帧之间转译；
3. 路径 jail、方法白名单、服务端→客户端请求应答；
4. 进程生命周期与资源上限。

这比后端自写 LSP 客户端少写约 1500 行 Rust，也直接获得 Monaco 的全部 provider。代价是 LSP 会话不再跨客户端共享，见 §7。

## 1. 架构

```text
Monaco 内置 provider (monaco.lsp.MonacoLspClient)
  │  JSON-RPC over WebSocket
  ▼
GET /api/workspace/lsp/ws?pane_id=…&language=…
  │
  ▼
src/lsp/ws.rs
  1. 校验 pane / SSH / language / origin
  2. get_root(pane) → 解析语言服务器（src/lsp/registry.rs）
  3. 每个 (root, language) 只允许一个会话；最多 4 个
  4. spawn 进程：cwd=root、kill_on_drop、no_window_with_stdio、清理 DINOTTY_*/Claude 环境、PATH 合并
  5. WS ←→ stdio 双向转译（src/lsp/protocol.rs）
     - 改写 initialize：rootUri / rootPath / workspaceFolders / processId / capabilities
     - 校验 didOpen/didChange 的 textDocument.uri 必须落在 root 内
     - 拦截并本地应答 workspace/configuration、workspaceFolders、
       window/workDoneProgress/create、workspace/applyEdit、window/showDocument 等
     - 丢弃 window/logMessage、window/showMessage、$/progress、telemetry/event
     - 进程退出 → 关闭 WS
```

前端数据流：

```text
/api/workspace/meta 返回 uri
  │
  ▼
MonacoEditor 用 modelRegistry 创建/复用 file:// 模型
  │  mounted with fileUri
  ▼
ensureLsp(paneId, language)
  │  语言 → 会话（typescript/javascript 合并）
  ▼
new monaco.lsp.MonacoLspClient(transport)
  │
  ├─ 传输层补丁：修复 URI 大小写/编码、按语言过滤文档同步
  ├─ 导航结果预建 peek 模型（/lsp/read 未实现时用 /api/workspace/meta）
  └─ editor opener：/api/workspace/lsp/resolve → 工作区 tab
```

## 2. 后端

### 2.1 文件

| 文件 | 职责 |
| --- | --- |
| `src/lsp/uri.rs` | `Url::from_file_path` / `to_file_path`；服务器是路径 flavour 的唯一权威 |
| `src/lsp/protocol.rs` | `Content-Length` 帧读写；8 KiB 头部 / 64 MiB 帧上限 |
| `src/lsp/registry.rs` | 语言 → 候选程序；服务器进程自己的 PATH 优先，其次是登录 shell 的 PATH 与 nvm/fnm/volta/cargo 目录；拒绝工作区内二进制；提供子进程 PATH |
| `src/lsp/ws.rs` | WebSocket 处理器、进程桥、消息校验、服务端请求应答、会话计数 |
| `src/lsp/router.rs` | 共享路由表 `lsp::router()`，两个组合根各 `merge` 一次 |
| `src/lsp/tests.rs` | URI/帧/registry 单测 |

### 2.2 路由

两条路由只定义在 `src/lsp/router.rs` 的 `lsp::router()` 里，服务端与桌面端的组合根各 `.merge(lsp::router())` 一次，做法同 `docs/adr/0001-unified-router.md`：

| 方法与路径 | 用途 |
| --- | --- |
| `GET /api/workspace/lsp/ws?pane_id&language` | WebSocket LSP 会话 |
| `GET /api/workspace/lsp/resolve?pane_id&uri` | 定义目标 `file://` URI → 工作区相对路径 |

`tests/router_parity.rs` 断言两端都 `merge` 了这个 builder，并禁止在组合根里再手挂这两条路径。鉴权沿用外层 `auth_middleware`；不加入 agent 白名单。

### 2.3 安全

- `pane_id` 必须存在且非 SSH；root 来自 `cwd_for_workspace`。
- 只接受相对路径经过 `get_root` / `canonicalize` / `path_must_be_under` 的请求文件。
- `didOpen` / `didChange` / 文本请求的 `textDocument.uri` 必须 canonicalize 后落在 root 内；`didClose` 不校验（文件可能已删除）。
- 方法白名单：`initialize`、`initialized`、`$/cancelRequest`、`workspace/didChangeConfiguration`、`workspace/didChangeWatchedFiles`、`textDocument/*`。`workspace/executeCommand`、`workspace/applyEdit`、文件重命名/创建/删除通知、`window/*` 一律拒绝。
- 服务端主动请求由桥本地应答：`workspace/configuration` → 等长 `null` 数组，`workspace/workspaceFolders` → 当前 root，`window/workDoneProgress/create` → `null`，`workspace/applyEdit` → `{applied:false}`，`window/showDocument` → `{success:false}`，其余 → `-32601`。`client/registerCapability` / `client/unregisterCapability` 交给 Monaco 客户端。
- 同一 `(root, language)` 只允许一个会话；最多 4 个并发会话。

### 2.4 进程

- `tokio::process::Command` + `no_window_with_stdio()` + `kill_on_drop(true)` + `current_dir(root)`。
- 环境清理：`claude_session_env_keys_to_strip()` + 所有 `DINOTTY_*`。
- 子进程 `PATH` 使用解析出的合并 PATH，保证 rust-analyzer 能找到 `cargo`、Node 系服务器能找到 `node`。
- 查找顺序：服务器进程自己的 `PATH` 最先。从终端启动的服务器带着为某个工具链定制的 PATH（按目录、按 shell 会话）时，用的是那一个，而不是登录 shell 里恰好有的同名程序。其次才是 macOS GUI 用 `direct_command_path()` 缓存的登录 shell PATH；另外探测 `~/.cargo/bin`、`~/.local/bin`、`.volta/bin`、nvm/fnm 目录、Homebrew。
- Windows 按 PATHEXT 解析 `.exe/.cmd/.bat`；`.cmd` shim 交给 Rust 的批处理转义。
- stderr 持续排空并写入 `dinotty::lsp` debug 日志；stdout 按帧解析。
- `initialize` 的两个关键点（两个都踩过）：
  - 客户端能力 `workspace.workspaceFolders` 必须是 **boolean**。写成 `{supported, changeNotifications}`（server capability 的形状）会让 rust-analyzer 直接以 `Failed to deserialize InitializeParams: invalid type: map, expected a boolean` 退出，Monaco 一个 provider 都注册不上。
  - rust-analyzer 默认会跑 build scripts、proc-macro server 和 flycheck。在 Dinotty 这种 500+ package 的仓库上，它们会让 hover/definition 连续几分钟返回 null。首版注入 navigation-first 默认值：`cargo.buildScripts.enable=false`、`procMacro.enable=false`、`check.onSave=false`；真实项目上仍需约 2–3 分钟完成首轮加载，小项目是秒级。后续用 settings 覆盖。

## 3. 前端

### 3.1 模型身份

`MonacoEditor` 之前用 `value` 创建匿名模型且从不 dispose。现在：

- `/api/workspace/meta` 为文本文件返回 `uri`（服务端 `Url::from_file_path` 生成）。
- `frontend/src/lsp/modelRegistry.ts` 以 URI 为键创建/复用模型，编辑器挂载时 ref++、卸载时 ref--；未被引用的模型按 LRU 32 个 / 4 MiB 淘汰。
- `FilePreviewContent.vue` 把 `meta.uri` 传给 `MonacoEditor`；截断文件不传（不把截断文本送给语言服务器）。
- `MonacoEditor` 用**一个合并 watcher** 处理 `fileUri/filePath/modelValue/language`：
  - 文件变化：先 `acquireModel(new)` → `editor.setModel(new)` → 再同步文本/语言 → 最后 `releaseModel(old)`；
  - 同文件文本变化：`setValue`（`ignoreChange`）；
  - 同文件语言变化：`setModelLanguage`；
  - 干净 tab（`preferModelContent`）切到已共享的模型时，以模型内容为准并 `emit('update:modelValue')`。
- 语言一变就注册该语言的内置补全（`registerLanguageCompletions`），无论是同一文件换了语言，还是切到了另一种语言的文件。合并成单个 watcher 时这一点容易丢：没有语言服务器（未安装，或独立查看器里 `enableLsp=false`）时，内置补全是唯一的补全来源。

### 3.2 连接

`frontend/src/lsp/client.ts`：

- `ensureLsp(paneId, language)` 幂等；`typescript` 与 `javascript` 合并为一个会话（同一个 vtsls）。
- 先等 WebSocket `open`，再构造 `monaco.lsp.MonacoLspClient`。
- 每个语言只建一个会话；第二个 root 不连接（Monaco provider 是语言级全局的，两个客户端会合并彼此结果）。
- 会话断开后标记 `dead` 并保留，不再为同一语言注册第二套 provider（upstream 客户端没有 `dispose()`）。

### 3.3 传输层补丁

`MonacoLspClient` 有几个 upstream 假设需要绕开：

| 问题 | 处理 |
| --- | --- |
| 所有 URI `.toLowerCase()` | 传输层维护 `lower(uri) → 模型 URI` 映射，出站还原真实大小写 |
| `uri.toString(true)` 不做 percent 编码 | 出站改写为 `uri.toString()`；导航结果同样用编码形式，保证与模型 URI 相等 |
| `rootUri: null`、无 `workspaceFolders` | 后端 `initialize` 改写 |
| 未实现 `workspace/configuration` 等服务端请求 | 后端桥本地应答 |
| 同步所有模型，不管语言 | 出站 `didOpen/didChange/didClose` 按模型语言过滤；桥再按 root 校验 |
| hover/diagnostics 用 lower(raw) 反查模型 | 非导航响应与 `publishDiagnostics` 改写为 raw URI |
| 无 `dispose()` | 断线后保留会话；重启需要刷新页面（后续可替换/修补） |

### 3.4 跳转与 peek

- `editorOpener.ts`：`source` 编辑器 → `useEditorRegistry` 的 `{paneId, leafId}` → `/lsp/resolve` 得到相对路径 → `workspaceNavigator.openFile(rel, line, column)`（内部复用 `onSearchOpenFile` + `revealFileAt`）。工作区外目标暂不打开。
- `workspaceNavigator.ts`：`FileWorkspacePreview` 在 `apiPaneId` 就绪时注册，卸载/换 pane 时注销。
- `client.ts` 拦截导航响应：对工作区内目标批量请求 `/api/workspace/meta`（≤30 个 / 4 MiB），`ensureModel` 预建模型后把响应交给 Monaco，保证 Alt+F12/多结果 F12 的 peek 不撞 "Model not found"。

## 4. 跨平台

- **URI 权威在服务端**：前端不把 `file://` 解码成本地 OS 路径；`/lsp/resolve` 负责 URI → 相对路径。macOS 浏览器连 Windows/Linux 服务端时不会猜错路径 flavour。
- 前端模型键是服务端返回的 URI；大小写/NFD/UNC/盘符编码由服务端统一。
- 语言服务器只从服务端 PATH 解析；不随应用打包。安装提示按服务端环境显示（后续）。
- Node 系服务器（vtsls/pyright/typescript-language-server）需要服务端安装 Node；macOS GUI 通过登录 shell PATH + nvm/fnm/volta 探测。
- Windows 的 `.cmd` shim、PATHEXT、长路径、UNC 仍需真实机器验收；进程树回收目前依赖 `kill_on_drop`，Windows 标为 beta。
- SSH pane 不支持：WS 直接 400。

## 5. 排障

- **Cmd+Click 没反应，先确认服务器真的装了**。`~/.cargo/bin/rust-analyzer` 可能只是 rustup 的 shim；`rust-analyzer --version` 若报 `Unknown binary 'rust-analyzer'`，执行 `rustup component add rust-analyzer`。
- 服务端日志 target 是 `dinotty::lsp`（`RUST_LOG=dinotty::lsp=debug`）。`InitializeParams` 反序列化错误、spawn 失败、服务器 stderr 都在这里。
- 大型仓库首轮加载需要时间；加载完成前 definition 返回 `null` 是正常的。小项目可用来区分“没装/初始化失败”和“还在索引”。
- 工作区外目标（`std`、`~/.cargo/registry`、`node_modules`）目前不会跳转，只读浮层尚未实现。

## 6. 测试

已实现：

- Rust 单测 11 个：URI 往返（空格/`#`/非 ASCII）、帧半包/多包/缺 Content-Length、initialize 改写、服务端请求应答、方法白名单、URI 越界拒绝、registry 语言映射。
- 集成测试 `tests/lsp_socket.rs`（6 个用例，`cargo test --test lsp_socket`）：真实的 `dinotty-server` 加一个脚本化的假语言服务器（`tests/fixtures/fake-language-server.sh`，它把收到的每条消息记下来，测试据此分辨哪些消息被放行、哪些被桥拦下或代答）。取代了最初只在本地跑过的端到端脚本。固定下来的行为：
  - `initialize` 到达服务器时带的是 pane 的根：`rootUri`、`rootPath`、`workspaceFolders`、`processId`，客户端能力是布尔值；
  - 服务器主动发出的 `workspace/configuration` 由桥本地应答（每项一个 `null`），客户端看不到；
  - `textDocument/definition` 往返；
  - `workspace/executeCommand` 被拒（`-32601`，`method not allowed`），工作区外的文档被拒（`outside workspace`），只有被允许的消息到达服务器；
  - 同一 `(root, language)` 的第二个会话得到 409，前一个关闭后名额释放；
  - `/api/workspace/lsp/resolve` 把 `main.rs` 的 URI 解析回 `main.rs`，工作区外的目标被拒；`/api/workspace/meta` 给出的 URI 与之相同；
  - 不支持的语言、不存在的 pane 在升级之前就被拒绝，也不会启动服务器。
  只在 Unix 上运行（假服务器是一个 sh 脚本）。
- 前端 `MonacoEditor.fileSwitch.test.ts`：合并 watcher 在切换文件时换到新文件的模型、为新文件启动会话，并为新文件的语言注册内置补全。
- 前端 `vue-tsc` 通过；`vite build` 通过，产物包含 `lspLanguageFeatures`。
- 现有 `FilePreviewContent` 定向测试 24 个通过。

仍需补：

- `modelRegistry` / `ensureLsp` / 传输层补丁的 vitest（mock monaco）。
- Windows 真机：盘符、空格、中文、UNC、`.cmd` shim、进程树。
- 真实 rust-analyzer / vtsls / pyright / gopls 手工 E2E。
- 多窗口（主窗口 + 预览窗口）与 409 行为。
- 外部目标（registry/stdlib/node_modules）的只读浮层。

## 7. 当前限制（首个版本）

1. **一个语言一个 root**：同一语言在第二个 pane/root 打开时不会连接；该 root 的导航没有结果。Monaco provider 是语言级全局的，暂无法按 root 分流。
2. **崩溃后需刷新**：upstream 客户端没有 `dispose()`，重连会重复注册 provider；当前断线后保留 dead 会话，不自动重连。
3. **工作区外目标不打开**：`~/.cargo/registry`、标准库、`node_modules` 的定义目标没有只读浮层；opener 返回 false。
4. **peek 只保证工作区内目标**：外部目标没有预建模型，多结果/peek 可能提示 "Model not found"。
5. **无设置开关**：没有 `lsp.enabled` / `servers` 覆盖；打开支持的语言文件就会启动服务器。后续需要按原设计的 settings 覆盖保护补齐。
6. **服务器请求应答是通用值**：`workspace/configuration` 返回 null；pyright 可能选不到项目 venv。
7. **诊断/补全等能力**：由服务器 capabilities 决定，Monaco 内置客户端会自动注册；当前没有定制 UI，也可能与 `useSyntaxCheck` 的标记重复。
8. **多窗口**：先连接的窗口持有会话，其他窗口对同一 `(root, language)` 得到 409。
9. **SSH / 远程语言服务器**：不支持。

## 8. 后续优先级

1. `lsp.enabled` + `servers` 设置与热更新（含 `settings_version` 保护）。
2. 状态徽标与断线/409 提示（基于 `/ws/sync` 或 WS 控制消息）。
3. 工作区外只读浮层 + 外部 URI 允许表。
4. 会话重启：修补/替换 `MonacoLspClient` 以暴露 dispose，或改为自写轻量 TS 客户端。
5. pyright 解释器配置、逐 root 会话切换（如果多 root 是常见场景）。
6. Windows 真机验收与进程组/job object 回收。
7. 真实语言服务器 nightly E2E。
