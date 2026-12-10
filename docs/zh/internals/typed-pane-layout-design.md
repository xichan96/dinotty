# 强类型 PaneLayout 设计

> 状态：主体完成——类型、快照、写入校验、类型化树操作和 `tab_layouts` 类型化均已落地；剩下清理（第 6 步）和前端改用生成类型（第 5 步后半），各步骤状态见第 7 节  
> 更新时间：2026-12-04  
> 范围：`src/session`、`src/tabs`、`src/ws`、`frontend/src/types`  
> 对应路线图：`docs/zh/internals/architecture-optimization-roadmap.md` 的 C2（布局强类型）  
> 关联文档：[Event Bus](./event-bus.md)、[Tabs 与 Pane API](../api/tabs-panes-api.md)、[文件大纲面板设计](./outline-panel-design.md)

---

## 1. 背景与目标

布局（tab 内的 pane 树）是 Dinotty 最核心的运行时状态之一：它决定分屏结构、PTY 生命周期、拖拽合并、模板应用和会话恢复。但目前**布局没有类型**：Rust 侧全部是 `serde_json::Value`，唯一的结构定义在前端 `frontend/src/types/pane.ts`，前端还独自维护了一套历史数据迁移。

本设计把布局提升为 Rust 的强类型模型，同时保证：

1. **wire 兼容**：序列化结果与现有 JSON 逐字段一致，旧客户端、旧 `session.json` 都能继续读。
2. **数据不丢**：未知字段、未知 `kind`、未知节点类型有明确降级策略，不因一次升级被静默删除。
3. **单一真相源**：布局语言由 Rust 定义，前端类型由 D1 生成（见 `type-generation-design.md`）。
4. **可回滚**：每一步只改类型与内部表示，不改 JSON 形状；任一提交可独立回退。

### 非目标

- 不改变布局的产品行为，不新增分屏/拖拽能力。
- 不处理编辑器内部的 `EditorPaneLayout`（`frontend/src/types/editorPane.ts`）。它是纯前端、独立的布局语言，不进入 `session.json`，也不属于本设计。
- 不在本阶段修复快照字段丢失问题（`custom_title`、`broadcast_mode`、`connection_id`），只在第 6 节登记。
- 不改 `Cargo.toml`；`ts-rs` 依赖由 D1 的独立 PR 引入。

---

## 2. 现状与问题

### 2.1 端到端数据流

| 环节 | 位置 | 表示 |
| --- | --- | --- |
| 内存中的 tab 表 | `src/session/manager.rs:90` `tab_layouts: DashMap<String, serde_json::Value>` | 包装对象 `{ "layout": <树>, "active_pane_id": "..." }`，`rename_tab` 还会加一个顶层 `"title"`（`manager.rs:441-451`） |
| 树操作 | `src/session/layout.rs`（441 行） | 全部按字符串键读写 `type` / `paneId` / `kind` / `children` / `ratios` / `direction` |
| 磁盘持久化 | `src/session/snapshot.rs:54` | `TabSnapshot.layout: serde_json::Value` |
| 会话恢复 | `src/session/restore.rs:52`、`:111` | 手写递归收集 terminal leaf 与 `cwd` |
| Sync WS 下行 | `src/session/types.rs:46`、`:61`、`:243` | `TabCreated.layout: Option<Value>`、`LayoutUpdated.layout: Value`、`TabInfo.layout: Option<Value>` |
| Sync WS 上行 | `src/ws/types.rs:63`、`:77` | `CreateTab.layout: Value`、`UpdateLayout.layout: Value` |
| REST 上行 | `src/tabs/types.rs:19-21` | `UpdateLayoutRequest.layout: Value` |
| REST 下行 | `src/tabs/service.rs:12-17`、`:127-130` | `CreateTabOutcome.layout: Value`、`SplitPaneOutcome.layout: Value` |
| 前端类型 | `frontend/src/types/pane.ts:5-38` | `PaneKind` / `LeafPane` / `SplitPane` / `PaneLayout` |
| 前端 REST 镜像 | `frontend/src/composables/layout/useTabApi.ts:7,15,21,28` | 8 处 `layout: any` |
| 前端设备缓存 | `frontend/src/composables/layout/useTabPersistence.ts:47` | `localStorage["dinotty_tabs"] = { tabs, activeIdx }` |

后端共 161 处 `serde_json::Value`，其中布局相关集中在上述 8 个模块。所有写入点都**不做 schema 校验**：`PUT /api/tabs/:tab_id/layout`（`src/tabs/handlers/panes.rs:492-518`）与 `SyncClientMsg::UpdateLayout`（`src/ws/sync.rs:530-550`）把客户端 JSON 原样存入并广播。

### 2.2 前后端双份迁移

前端在读取时做了一套“自愈”：

| 迁移 | 位置 | 处理内容 |
| --- | --- | --- |
| `migrateTab` | `frontend/src/types/pane.ts:88-144` | 旧 plugin tab → terminal tab + plugin leaf；旧 `paneId` 无 `layout` → 单 leaf |
| `migratePreviewToLeaf` | `pane.ts:151-196` | 旧 `previewVisible/previewAddress/previewUrl` 字段 → `files`/`web` leaf |
| `normalizeDirection` / `normalizeSplitTree` | `pane.ts:343-354` | `left/right/top/bottom` → `horizontal/vertical` |
| `ensureSplitId` | `pane.ts:357-361` | 补 split `id` |
| `ensureSplitRoot` | `pane.ts:364-373` | 单 leaf 根包一层 split，前端要求根是 split |

后端另有一套零散兼容：

- `src/session/layout.rs:127-129`：缺 `kind` 视为 `terminal`。
- `layout.rs:158-185` `ensure_leaf_kind`：读 `tab_list` 时递归补 `kind`（`manager.rs:834`）。
- `layout.rs:195-200` `normalize_split_direction`：写 split 时归一化。

同一语义在后端有三处、前端有五处，且规则并不完全一致。

### 2.3 具体漂移证据

这些不是“风格问题”，而是已经存在的双份实现分歧：

| # | 证据 | 后果 |
| --- | --- | --- |
| 1 | `src/session/layout.rs:356` 的 `insert_pane_into_layout_inner` 直接写 `"direction": direction`（可能是 `left/right/top/bottom`）；同文件 `insert_subtree_into_layout:246` 却调用 `normalize_split_direction` | 同一服务端产生的数据有两种 `direction` 方言，靠前端 `normalizeDirection` 兜底 |
| 2 | `src/session/snapshot.rs:250-258`：`SessionSnapshot::default()` 的 `version` 是 `0`；磁盘写入总是 `1`；`load()`（`:104`）从不检查 `version` | 版本号存在但没有迁移语义 |
| 3 | `src/session/snapshot.rs:104-110`：任何解析错误都会删除 `session.json` | 未来版本写入的新形状被旧版本读到会直接丢文件，而不是保留 |
| 4 | `src/session/snapshot.rs:182-191`：`custom_title`、`broadcast_mode`、`connection_id` 永远写 `None`；`rename_tab` 写在包装层顶部的 `"title"` 也不会进入快照 | 用户重命名、SSH 标记在重启后丢失；文档与实现不一致 |
| 5 | 模板写入 `startup_command` / `plugin_options` / `load_error`（`src/templates/handlers.rs:74-140`、`src/templates/apply.rs`），但前端 `LeafPane`（`pane.ts:8-27`）没有这些字段 | 前端只能以 `any` 透传；生成类型时会直接暴露这个缺口 |
| 6 | 后端会在快照时向 terminal leaf 注入 `cwd`（`snapshot.rs:211-239`），前端 `LeafPane` 也没有 `cwd` | 类型不完整，`cwd` 只能靠隐式约定 |
| 7 | 前端 `LeafPane.ratio`、`zoomed` 是必填（`pane.ts:15-16`），但 `src/session/layout.rs` 的多个构造点不写 `zoomed`（如 `insert_pane_into_layout_with_info`）；`remove_pane_from_layout:63-77` 只改 split `ratios`，不改子节点 `ratio` | 冗余字段长期不同步，没有不变量约束 |
| 8 | 同一份 layout 既可以是 leaf 根（`src/tabs/service.rs:78-86`、`ssh.rs:31-38`、`manager.rs:307-314`），也可以是 split 根（`src/templates/store.rs:262-285`） | 类型必须同时接受两种根；前端 `ensureSplitRoot` 是目前唯一统一点 |

### 2.4 为什么现在做

- 路线图 C1（拆分 `SessionManager`）要求先完成布局类型化，否则 `TabLayoutStore` 无法独立测试。
- D1 的生成器需要一个 Rust 源类型；`PaneLayout` 是第一个切片。
- 每次新增 pane 类型或字段，都要同时改 Rust 字符串键、前端 interface、迁移函数和测试，成本已经可度量（本设计盘点出 30+ 读写点）。

---

## 3. 设计原则

1. **wire 形状不变**：类型化只改 Rust 的内存表示，不改 JSON 的字段名、大小写和默认值。
2. **读时归一化，写时规范化**：入口（快照、REST、WS）统一调用 `PaneLayout::from_raw`，出口序列化即合法布局。
3. **宽松读取、严格写入**：旧数据尽量修；新数据必须满足不变量。
4. **未知内容保留**：未知字段进 `extra`，未知 `kind` 进 `PaneKind::Other`，未知节点进 `Unparsed`；宁可不可渲染，也不静默删除。
5. **单层 tag**：现有 wire 只有 `type: "leaf" | "split"` 一个判别字段，`kind` 是 leaf 的**载荷字段**，不是第二层 tag。类型模型必须尊重这一点，避免把一个 `type` 同时用于两种判别。

---

## 4. Rust 类型设计

新增模块：`src/session/pane_layout.rs`，由 `src/session/mod.rs` 导出。不修改 `Cargo.toml`。

### 4.1 类型总览

```text
PaneLayout
├── Leaf(LeafPane)        // wire: {"type":"leaf", ...}
│     └── kind: Option<PaneKind>   // terminal(缺省) | plugin | files | web | Other(String)
└── Split(SplitPane)      // wire: {"type":"split", ...}
      └── direction: SplitDirection  // horizontal | vertical（读时接受 left/right/top/bottom）
```

`PaneKind` 是 leaf 的载荷，不是第二个 tagged enum；这样与 `{"type":"leaf","kind":"plugin"}` 的 wire 形状一一对应，也避免 `type` 与 `kind` 双 tag 冲突。

### 4.2 核心类型

```rust
// src/session/pane_layout.rs
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneKind {
    Terminal,
    Plugin,
    Files,
    Web,
    /// 向前兼容：未知 kind 原样保留。服务端按“无 PTY”处理。
    Other(String),
}

impl PaneKind {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Terminal => "terminal",
            Self::Plugin => "plugin",
            Self::Files => "files",
            Self::Web => "web",
            Self::Other(raw) => raw,
        }
    }

    #[must_use]
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Terminal)
    }
}

impl Serialize for PaneKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PaneKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "terminal" => Self::Terminal,
            "plugin" => Self::Plugin,
            "files" => Self::Files,
            "web" => Self::Web,
            other => Self::Other(other.to_owned()),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PaneLayout {
    Leaf(LeafPane),
    Split(SplitPane),
}
```

> 实现注意：`#[serde(tag = "type")]` 的内部 tag + newtype variant（`Leaf(LeafPane)`）是 serde 支持的组合。`LeafPane` 内的 `#[serde(flatten)] extra` 对该组合在反序列化时依赖 serde 的 buffered map；第 8 节第 0 步先用一个最小 spike 验证。如果当前 serde 版本不接受该组合，则退回手写 `Serialize`/`Deserialize`（约 30 行，形状不变）。

### 4.3 LeafPane

```rust
fn unit_ratio() -> f64 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LeafPane {
    /// 缺省 = terminal。归一化后总是 `Some(Terminal)`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<PaneKind>,

    #[serde(rename = "paneId")]
    pub pane_id: String,

    #[serde(default)]
    pub title: String,

    /// `"ssh"` 或本地 shell 名称。沿用 snake_case，与 TS 一致。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell_type: Option<String>,

    #[serde(default = "unit_ratio")]
    pub ratio: f64,

    #[serde(default)]
    pub zoomed: bool,

    #[serde(rename = "pluginId", default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,

    #[serde(rename = "sourcePaneId", default, skip_serializing_if = "Option::is_none")]
    pub source_pane_id: Option<String>,

    /// 服务端在写快照时注入（`snapshot.rs:211-239`）。前端类型此前缺失。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,

    /// 模板字段（`startup_command` / `plugin_options` / `load_error`）及未来字段。
    /// 保留而不是丢弃，是降级策略的一部分。
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
```

字段对齐说明：

- `paneId`、`pluginId`、`sourcePaneId` 是 camelCase；`shell_type` 是 snake_case；其余单词字段同名。这是现有 wire 事实，不做统一，避免破坏兼容。
- `kind` 在归一化后写回 `"terminal"`。这会改变旧数据的字节（补一个字段），但 `ensure_leaf_kind` 现在已经在 `tab_list` 出口做同样的事，前端也把缺省当 terminal，语义一致。
- `title` 用 `String` + `#[serde(default)]`，与 TS 的必填 `string` 对齐；旧数据缺标题时保持空串，由 UI 决定回退文案（不擅自改写用户标题）。
- `extra` 会捕获 `startup_command`、`plugin_options`、`load_error` 以及任何未来客户端装饰字段。

### 4.4 SplitPane 与方向

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitDirection {
    Horizontal,
    Vertical,
}

impl<'de> Deserialize<'de> for SplitDirection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "vertical" | "top" | "bottom" => Self::Vertical,
            "horizontal" | "left" | "right" => Self::Horizontal,
            // 与现有 `normalize_split_direction` 一致：未知值降级为 horizontal。
            _ => Self::Horizontal,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitPane {
    /// 旧数据可能没有 id；归一化时补 uuid。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,

    pub direction: SplitDirection,

    pub children: Vec<PaneLayout>,

    /// 旧数据可能缺失或长度不匹配；归一化时按 children 数量平分。
    #[serde(default)]
    pub ratios: Vec<f64>,

    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
```

设计要点：

- `direction` 在**反序列化**时就把 `left/right/top/bottom` 吃掉，序列化只输出 `horizontal|vertical`。这一条同时消除 `layout.rs:356` 与前端 `normalizeDirection` 的分歧。
- `id` 用 `Option<String>` 而不是 `String`，因为旧快照和 `layout_tests` 的样本里存在无 id 的 split；归一化后内部不变量保证是 `Some`。
- `ratios` 与 leaf 的 `ratio` 是历史冗余。本设计保留两者（wire 兼容），但把 **split.ratios 作为权威**；归一化时同步 leaf.ratio，后续若要删除 `leaf.ratio` 需单独走版本升级。

### 4.5 入口、归一化与不变量

```rust
#[derive(Clone, Debug, PartialEq)]
pub enum StoredTabLayout {
    Parsed(PaneLayout),
    /// 未知节点类型或校验失败：保留原始 JSON，不参与运行时，但写快照时原样写回。
    Unparsed {
        raw: serde_json::Value,
        error: LayoutError,
    },
}

// Serialize 时 `Parsed` 写布局，`Unparsed` 写回 `raw`；保证降级不丢数据。
impl Serialize for StoredTabLayout { /* ... */ }

#[derive(Clone, Debug, PartialEq)]
pub enum LayoutError {
    Parse(String),
    UnsupportedNode { node_type: Option<String> },
    EmptyRoot,
    DuplicatePaneId(String),
    InvalidRatio,
    MultipleZoomed,
    UnsupportedVersion { found: u32, supported: u32 },
}

impl PaneLayout {
    /// 唯一入口：解析 + 归一化。所有快照、REST、WS 读取都必须经过它。
    pub fn from_raw(raw: serde_json::Value) -> Result<Self, LayoutError> {
        let mut layout: Self =
            serde_json::from_value(raw).map_err(|e| LayoutError::Parse(e.to_string()))?;
        layout.normalize();
        layout.validate()?;
        Ok(layout)
    }

    /// 幂等修复：补 kind / split id / 合法 ratios / 单 zoomed。
    pub fn normalize(&mut self) {
        match self {
            Self::Leaf(leaf) => {
                if leaf.kind.is_none() {
                    leaf.kind = Some(PaneKind::Terminal);
                }
                if !leaf.ratio.is_finite() || leaf.ratio <= 0.0 {
                    leaf.ratio = 1.0;
                }
            }
            Self::Split(split) => {
                if split.id.as_deref().is_none_or(str::is_empty) {
                    split.id = Some(uuid::Uuid::new_v4().to_string());
                }
                for child in &mut split.children {
                    child.normalize();
                }
                let repaired = split.ratios.len() != split.children.len()
                    || split.ratios.iter().any(|r| !r.is_finite() || *r <= 0.0);
                if repaired {
                    let ratio = 1.0 / split.children.len() as f64;
                    split.ratios = vec![ratio; split.children.len()];
                    for child in &mut split.children {
                        if let Self::Leaf(leaf) = child {
                            leaf.ratio = ratio;
                        }
                    }
                }
            }
        }
    }

    /// 返回结构性问题；调用方决定是拒绝（新写入）还是保留原文（旧快照）。
    pub fn validate(&self) -> Result<(), LayoutError> {
        let mut pane_ids = std::collections::HashSet::new();
        let mut zoomed = 0;
        self.walk(&mut |node| match node {
            Self::Leaf(leaf) => {
                if !pane_ids.insert(leaf.pane_id.clone()) {
                    return Err(LayoutError::DuplicatePaneId(leaf.pane_id.clone()));
                }
                if leaf.zoomed {
                    zoomed += 1;
                }
            }
            Self::Split(split) => {
                if split.children.is_empty() {
                    return Err(LayoutError::EmptyRoot);
                }
                if split.ratios.len() != split.children.len() {
                    return Err(LayoutError::InvalidRatio);
                }
            }
        })?;
        if zoomed > 1 {
            return Err(LayoutError::MultipleZoomed);
        }
        Ok(())
    }
}
```

配套的只读/可变遍历与树操作（替换 `src/session/layout.rs`）：

```rust
impl PaneLayout {
    pub fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Self) -> Result<(), LayoutError>) -> Result<(), LayoutError>;
    pub fn leaves(&self) -> impl Iterator<Item = &LeafPane>;
    pub fn terminal_leaves(&self) -> impl Iterator<Item = &LeafPane>; // kind == terminal
    pub fn first_leaf_id(&self) -> Option<&str>;
    pub fn find(&self, pane_id: &str) -> Option<&LeafPane>;
    pub fn find_mut(&mut self, pane_id: &str) -> Option<&mut LeafPane>;
    pub fn remove(&mut self, pane_id: &str) -> Option<LeafPane>;
    pub fn extract(&mut self, pane_id: &str) -> Option<PaneLayout>;
    pub fn insert_leaf(
        &mut self,
        target_pane_id: &str,
        direction: SplitDirection,
        side: InsertSide,
        leaf: LeafPane,
    ) -> bool;
    pub fn insert_subtree(
        &mut self,
        target_pane_id: &str,
        direction: SplitDirection,
        side: InsertSide,
        subtree: PaneLayout,
    ) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertSide {
    Before, // left / top
    After,  // right / bottom
}
```

把现有 `direction: &str` 一参数编码“轴 + 方位”的接口拆成 `SplitDirection + InsertSide`：现有 `insert_subtree_into_layout` 已经用 `left|top` 决定顺序（`layout.rs:239-242`），拆开后语义显式，前端 drop zone 的映射也更直接。

### 4.6 与现有 JSON 的兼容性

归一化后的输出与现有一致：

```json
{
  "type": "split",
  "id": "4b1e...",
  "direction": "horizontal",
  "children": [
    {
      "type": "leaf",
      "kind": "terminal",
      "paneId": "p1",
      "title": "Terminal",
      "shell_type": "zsh",
      "ratio": 0.5,
      "zoomed": false,
      "cwd": "/Users/me/project"
    },
    {
      "type": "leaf",
      "kind": "web",
      "paneId": "p2",
      "title": "Preview",
      "ratio": 0.5,
      "zoomed": false,
      "url": "http://localhost:5173",
      "sourcePaneId": "p1"
    }
  ],
  "ratios": [0.5, 0.5]
}
```

字段对照：

| JSON 字段 | Rust 字段 | 读默认 | 写行为 |
| --- | --- | --- | --- |
| `type` | enum tag | 必填；非 `leaf/split` → `Unparsed` | 由 enum 写入 |
| `kind` | `kind` | 缺省 = terminal | 归一化后总是写 |
| `paneId` | `pane_id` | 必填 | 总是写 |
| `title` | `title` | `""` | 总是写 |
| `shell_type` | `shell_type` | `None` | 有值才写 |
| `ratio` | `ratio` | `1.0` | 总是写 |
| `zoomed` | `zoomed` | `false` | 总是写 |
| `pluginId` | `plugin_id` | `None` | 有值才写 |
| `path` / `url` | 同名 | `None` | 有值才写 |
| `sourcePaneId` | `source_pane_id` | `None` | 有值才写 |
| `cwd` | `cwd` | `None` | 有值才写 |
| `id`（split） | `id` | `None` → 补 uuid | 总是写 |
| `direction` | `direction` | 未知 → horizontal | 只写轴 |
| `children` | `children` | 必填 | 总是写 |
| `ratios` | `ratios` | 缺失 → 平分 | 总是写 |
| 其他 | `extra` | 保留 | 原样写回 |

### 4.7 未知内容的降级策略

| 情况 | 解析结果 | 运行时 | 持久化 | 日志 |
| --- | --- | --- | --- | --- |
| 未知 leaf `kind`（如未来 `kind:"terminal-v2"`） | `PaneKind::Other(_)` | 视作无 PTY；不 spawn、不参与终端计数 | 原样写回 | `warn!` 一次/kind |
| 未知 leaf 字段（`startup_command` 等） | `extra` | 不解释 | 原样写回 | 无 |
| 未知节点 `type`（如 `type:"grid"`） | `StoredTabLayout::Unparsed` | 跳过该 tab（不恢复 PTY），不阻塞其他 tab | **原始 JSON 原样写回** | `warn!` 带 tab_id |
| 重复 `paneId` / 空 children / 非法 ratios | `Unparsed` | 跳过该 tab | 原样写回 | `warn!` |
| 未来 `layout_version` | `Unparsed` | 跳过 | 原样写回 | `warn!` |

关键点：**解析失败不会删除数据**。这与当前 `SessionSnapshotStore::load`（`snapshot.rs:104-110`）的“解析失败即删文件”相反；第 5.4 节把删除改为隔离。

---

## 5. 版本化与迁移

### 5.1 版本载体

布局本身是递归结构，不适合在每个节点插版本号；版本放在**文档封装层**，与 `settings.json` 的 `settings_version` 范式一致（`src/settings/io.rs:102-199`）。

| 载体 | 现状 | 目标 |
| --- | --- | --- |
| `session.json` | `SessionSnapshot.version: u32`，写 1，读不校验（`snapshot.rs:23,104`） | 写 2；接受 0/1/2；`TabSnapshot` 增加 `layout_version` |
| `TabSnapshot` | 无 | `#[serde(default)] pub layout_version: u32`（0 = 未类型化） |
| 浏览器 `dinotty_tabs` | `{ tabs, activeIdx }` | `{ v: 1, tabs, activeIdx }`；无 `v` 视为 0 |
| WS / REST | 无版本 | 不新增 per-message 版本；协议版本走 `sync_hello`（D4） |

常量：

```rust
// src/session/pane_layout.rs
/// 布局语言版本。只在不兼容的语义变化时递增；新增字段用 serde default。
pub const PANE_LAYOUT_VERSION: u32 = 1;

// src/session/snapshot.rs
const SNAPSHOT_VERSION: u32 = 2;
```

### 5.2 迁移函数

```rust
/// 把任意历史布局迁移到当前版本。幂等：同一输入重复调用结果相同。
pub fn migrate_layout(raw: serde_json::Value, from: u32) -> Result<PaneLayout, LayoutError> {
    match from {
        // 0 = 无版本（旧 localStorage / 旧测试样本）
        // 1 = 强类型前的 session.json
        0 | 1 => PaneLayout::from_raw(raw),
        found => Err(LayoutError::UnsupportedVersion {
            found,
            supported: PANE_LAYOUT_VERSION,
        }),
    }
}
```

v0 → v1 的“迁移”实际上是一次归一化，不做破坏性重写：

1. 缺 `kind` → `terminal`（与 `ensure_leaf_kind` 一致）。
2. `direction` 的 `left/right/top/bottom` → 轴（与前端 `normalizeDirection` 一致）。
3. 缺 split `id` → uuid（与前端 `ensureSplitId` 一致）。
4. 缺失/错长的 `ratios` → 平分（与 `layout.rs` 现有行为一致）。
5. 多 `zoomed` → 保留先序第一个，其余清零。
6. 根 leaf 保持为 leaf；**不在 Rust 侧强包 split**。前端仍需 `ensureSplitRoot` 作为渲染前提（现有行为），但服务端不再依赖它。

**不迁移**的两类历史数据属于前端设备缓存，继续由前端迁移函数处理，直到 D1 生成类型后逐步删除：

- `type:"plugin"` 的旧 tab（`pane.ts:88-110`）；
- 有 `paneId` 但无 `layout` 的旧 tab（`pane.ts:111-136`）；
- `previewVisible/previewAddress/previewUrl/previewKind`（`pane.ts:151-196`）。

理由：这些字段从未进入 `session.json`，服务端迁移无意义；把它们迁进 Rust 只会扩大范围。

### 5.3 旧 `session.json` 样本

```json
{
  "version": 1,
  "saved_at": 1730000000000,
  "active_pane_id": "p1",
  "tab_order": ["t1"],
  "tabs": [{
    "tab_id": "t1",
    "pane_id": "p1",
    "layout": {
      "type": "split",
      "direction": "top",
      "children": [
        { "type": "leaf", "paneId": "p1", "title": "Terminal", "ratio": 0.5, "zoomed": false },
        { "type": "leaf", "kind": "plugin", "paneId": "p2", "title": "Git",
          "ratio": 0.5, "zoomed": false, "pluginId": "git-panel" }
      ],
      "ratios": [0.5, 0.5]
    },
    "active_pane_id": "p1"
  }]
}
```

迁移结果：

- split 补 `id`，`direction` 变 `"vertical"`；
- 第一个 leaf 补 `"kind":"terminal"`；
- 其余字段不变。

### 5.4 读取失败策略

当前 `load()` 在解析失败时 `remove_file`（`snapshot.rs:104-110`）。类型化后，解析失败可能只是“未来版本写了新节点”，删除等于丢数据。建议改为隔离：

```rust
Err(e) => {
    let quarantine = path.with_extension(format!("json.corrupt-{saved_at}"));
    warn!("session snapshot unreadable ({}), moved to {}", e, quarantine.display());
    let _ = std::fs::rename(&path, &quarantine);
    SessionSnapshot::default()
}
```

- 真正的 JSON 损坏也保留现场，便于排障。
- 隔离文件不会被下次 `save` 覆盖。
- 启动仍然不被阻塞，保持“恢复失败不阻塞启动”的既有原则。

### 5.5 版本升级纪律

| 变更 | 是否升 `PANE_LAYOUT_VERSION` | 处理 |
| --- | --- | --- |
| 新增可选字段 | 否 | `#[serde(default)]`；旧数据直接可读 |
| 新增 `PaneKind` 变体 | 否 | 用 `Other` 兜底旧服务端；前端按未知渲染 |
| 删除字段 | 是 | 先停写一个版本，再删除；迁移函数丢弃 |
| 改字段语义 / 改嵌套结构 | 是 | 写迁移步骤 + 旧样本测试 |
| 改 tag 或判别值 | 是 | 必须同时更新生成类型与 CI 契约测试 |

---

## 6. 所有权边界

### 6.1 权威矩阵

| 数据 | 权威方 | 持久化位置 | 说明 |
| --- | --- | --- | --- |
| tab 集合与顺序 | 服务端 | `tab_layouts` / `tab_order` → `session.json` | 前端 `tab_list` 以服务端为准，并剪除已关闭 tab（`useSyncWebSocket.ts:500-514`） |
| 布局拓扑（leaf 集合、kind、split 结构） | 服务端运行时；客户端通过 `update_layout` 写入 | `tab_layouts` → `session.json` | 服务端必须先 `from_raw` 再存；非法写入返回 400 |
| split 比例 / leaf ratio | 客户端交互期间，写入后服务端持有 | `tab_layouts` → `session.json` | 重连时服务端只在 leaf 集合变化时替换本地布局，比例保持本地（`useSyncWebSocket.ts:376-397`） |
| `active_pane_id` | 服务端（全局 + 每 tab） | `session.json` | `update_layout` 可带 `activate=false` 避免抢焦点（`ws/types.rs:79-84`） |
| `paneMru` | 客户端 | **不持久化**（`useTabPersistence.ts:24-45` 不写） | 纯运行时 |
| `broadcastMode` / `broadcastActivity` | 客户端 | 仅 `localStorage` | 服务端快照字段存在但永远 `None`（`snapshot.rs:190-191`） |
| `customTitle` | 客户端 | 仅 `localStorage` | 服务端 `tab_layouts` 包装层的 `"title"` 不进入快照（`snapshot.rs:182-191`） |
| `workspaceId` | 服务端显式分配（`tab_workspaces`）+ 前端派生 | `session.json` | `workspace_id` 总是序列化，`null` 表示清除（`session/types.rs:251-256`） |
| `cwd` | 服务端（PTY 嗅探） | 快照写入时注入 leaf | 前端只读展示 |
| `connectionId` | 服务端 | `session.json`（当前写入有缺陷，见 6.3） | SSH tab 标记 |

### 6.2 冲突规则

保留现有重连规则，并把它写进类型层：

1. **拓扑冲突以服务端为准**：`tab_list` 中 leaf 集合与本地不同 → 采用服务端布局（`useSyncWebSocket.ts:375-397`）。
2. **装饰字段以本地为准**：比例、`shell_type`、`cwd` 展示值在 leaf 集合未变时不覆盖。
3. **显式清除 vs 未提供**：`workspace_id: null` 表示清除；字段缺失表示“未变化”（`session/types.rs:251-256`、`useSyncWebSocket.ts:420-427`）。生成类型时必须保留 `| null`，不能写成可选。
4. **服务端不猜测客户端运行时字段**：`paneMru`、`broadcastMode` 永远不进入 `session.json`。

### 6.3 已登记但不在本设计修复的问题

| 问题 | 证据 | 建议归属 |
| --- | --- | --- |
| `connection_id` 永远写 `None`，SSH tab 会被当成本地 tab 恢复 | `snapshot.rs:187`、`restore.rs:28-29` | C2 后续小 PR（行为修复） |
| 重命名标题不持久化 | `manager.rs:441-451`、`snapshot.rs:182-191` | 同上 |
| `broadcast_mode`、`custom_title` 字段存在但永不写入 | `snapshot.rs:60-63`、`:190-191` | 明确为前端状态，或删除字段（需版本） |
| 前端 `SETTINGS_SCHEMA_VERSION = 14` 与 Rust 16 漂移 | `frontend/src/composables/settings/useSettings.ts:16`、`src/settings/types/mod.rs:23` | D1 生成类型的旁证；单独修 |

这些修复会改变持久化行为，不应混在“只换类型”的迁移 PR 里。

---

## 7. 分步迁移计划（Strangler）

每个 PR 独立可回滚，前一步不依赖后一步的运行时行为。

### 实施状态（2026-12-04）

已拍板的决策：损坏快照隔离为 `.corrupt-<ts>`；读取旧布局时补全 `kind: "terminal"`；REST 写入无法解析的布局返回 400、WS 忽略并记录；生成的 TS 目录不参与 lint/format。

| 步骤 | 状态 | 说明 |
| --- | --- | --- |
| 第 0 步：样本与类型 | 完成 | `src/session/pane_layout.rs`；12 个 golden 样本在 `src/session/testdata/layouts/` |
| 第 1 步：入口影子校验 | 被决策取代 | 写入入口直接拒绝（REST 400、WS 忽略），不再只是“解析并记录” |
| 第 2 步：快照强类型 + v2 | 完成 | `StoredTabLayout`、快照 v2、损坏隔离已落地；`restore.rs` 对可解析的布局直接读 `terminal_leaves()`，JSON 遍历只作为无法解析布局的回退 |
| 第 3 步：树操作替换 | 写操作已切换 | `layout.rs` 的 4 个写函数转发到类型化操作，45 个调用点未改；解析不了的布局回退到文件底部保留的 JSON 写法。`layout.rs` 的读操作仍是 JSON 实现，供无法解析的布局和仍以 JSON 交互的 handler 使用 |
| 第 4 步：`tab_layouts` 包装类型化 | 完成 | `DashMap<String, TabLayoutEntry>`，字段 crate 私有，读取一律经 `tab_layout_entry` 等访问器。条目在保存时解析，所以读到的布局是归一化后的；解析不了的布局以原样保存并照常参与读取 |
| 第 5 步：WS/REST 强类型 | 部分完成 | 入口校验已做；消息与请求里的 `layout` 字段仍是 `serde_json::Value` |
| 第 6 步：清理 | 未开始 | |

第 3 步切换调用点时的约束：

- **等价性是验证出来的**：`src/session/pane_layout_tests.rs` 对每个干净样本的每个叶子，并排运行旧 JSON 实现与类型化实现——31 次移除、31 次提取、124 次插入叶子、248 次插入子树——只屏蔽归一化允许的差异。切换调用点前后都必须保持这组测试通过。
- **旧实现有三处看起来像意外的行为，被有意保留**，各自的修复要单独成 PR：移除时重分 `ratios` 但不同步叶子的 `ratio`，且嵌套分屏塌缩时父节点的 `ratios` 不变；插入时目标命中之后的同轴兄弟分屏即使没动过也会被摊平；插入时每个子节点都会被写入 `ratio`，分屏节点上因此多出一个键。
- **`extract_leaf` 必须返回带 `type` 标签的节点**：`LeafPane` 结构体本身没有 `type`，单独序列化会得到客户端无法识别的节点。
- **`tab_layouts` 里可能存在无法解析的布局**：从快照恢复时，未知的节点类型会原样进入 `tab_layouts`。这类布局保存在 `StoredTabLayout::Unparsed` 里，读取走 JSON 实现，移除走保留的 JSON 写法，所以它们既不丢失也不被改写。
- **差分测试的参照物是 `layout.rs` 里保留的 JSON 写法**（`legacy_*`）：公开的写函数已经转发到类型化实现，测试不能再拿它们当参照。`the_public_writers_agree_with_the_json_ones` 另外验证转发函数本身。
- **写操作的输出会归一化**：分屏、插入、移动、提取、关闭 Pane 的接口返回并广播的布局都补全 `kind`、把 `direction` 存成轴。这是对外可见的变化，已写入 API 文档。
- **没有改动树的写操作必须原样返回输入**：`purge_pane_from_layouts_locked` 靠比较“存的是什么”和“移除返回什么”来判断一个 tab 有没有变化。无变化的移除若返回归一化布局，客户端原始布局（没有 `kind`、`ratio` 是整数）就会被判为已修改——未触碰的 tab 被改写并丢掉 `title`，还会向所有客户端广播。写操作转发（`e46bbc6b`）引入过这个问题，测试套件当时没有覆盖；现在由 `closing_a_pane_leaves_the_other_tabs_alone` 守住。

### 第 0 步：样本与 spike（0.5–1 天）

- 新增 `src/session/pane_layout.rs` 的类型定义、`normalize`、`validate`，**不接入任何生产路径**。
- 建立 golden 样本目录 `src/session/testdata/layouts/`：
  - `leaf_terminal.json`、`leaf_plugin.json`、`leaf_files.json`、`leaf_web.json`
  - `split_nested.json`、`split_legacy_direction.json`、`split_missing_id.json`
  - `unknown_kind.json`、`unknown_node_type.json`、`template_extra_fields.json`
- 测试：serde round-trip 与原始 JSON 的语义等价（归一化前后差异有显式断言）。
- **spike 验证**：内部 tag + newtype variant + `flatten` + `Option<PaneKind>` 的组合在当前 serde 版本可编译；若不可，切手写 `Deserialize`。
- 验收：`cargo test pane_layout` 全绿；生产代码零改动。

### 第 1 步：入口影子校验（1 天）

- 在 4 个入口增加“解析但不替换”的校验与日志：
  - `SessionSnapshotStore::load`
  - `PUT /api/tabs/:tab_id/layout`（`src/tabs/handlers/panes.rs:492`）
  - `SyncClientMsg::UpdateLayout`（`src/ws/sync.rs:530`）
  - `SyncClientMsg::CreateTab`（`src/ws/sync.rs:320`）
- 仍存 `Value`，但非法输入记录 `warn!` 并附带 pane/tab id。
- 验收：现有集成测试全绿；用测试夹具确认 `Unparsed` 不会被记成成功。

### 第 2 步：快照强类型 + v2 迁移（1 天）

- `TabSnapshot.layout` 改为 `StoredTabLayout`（或 `PaneLayout` + 旁路 raw）。
- `SNAPSHOT_VERSION = 2`；读取 v1 走 `migrate_layout`。
- `build_snapshot` 从 `tab_layouts` 读出后统一 `from_raw`；失败则保留原文。
- `restore.rs` 改用 `PaneLayout::terminal_leaves()`，删除手写递归 `collect_terminal_leaves_with_cwd`。
- 读取失败改为隔离而非删除（5.4）。
- 验收：
  - 旧 v1 样本可恢复；
  - 新写入文件 `version: 2`，JSON 形状与 v1 一致（除补 `kind`/`id`）；
  - 未知节点样本可加载（该 tab 跳过），文件不被删除。

### 第 3 步：树操作替换（1–2 天）

- 用 `PaneLayout::insert_leaf/insert_subtree/remove/extract` 替换 `src/session/layout.rs` 的实现。
- 暂时保留旧函数作为 `#[deprecated]` 或 `pub(crate)` 转发，逐个迁移调用点：
  - `src/tabs/service.rs`、`ssh.rs`
  - `src/tabs/handlers/panes.rs`、`non_terminal.rs`
  - `src/templates/apply.rs`、`handlers.rs`
  - `src/ws/sync.rs`
  - `src/session/manager.rs`
- 每迁一个模块跑对应测试；`layout_tests.rs` 的 435 行样本是等价性基准。
- 验收：`layout.rs` 中不再有字符串键遍历；旧函数删除；`cargo test` 全绿。

### 第 4 步：`tab_layouts` 包装类型化（1–2 天）

- 新增 `TabLayoutEntry { layout: PaneLayout, active_pane_id: Option<String>, title: Option<String> }`。
- `DashMap<String, serde_json::Value>` → `DashMap<String, TabLayoutEntry>`；`insert_tab`/`update_layout`/`rename_tab` 改签名。
- 保留 JSON 包装的序列化/反序列化（`From<Value>`），供仍以 `Value` 交互的 handler 过渡。
- 注意锁序：继续遵守“克隆后立即释放 DashMap Ref，再写回”的模式（`non_terminal.rs:26-29` 注释）。
- 验收：`manager.rs` 中不再出现 `get("layout")`；`tab_list` 构造 `TabInfo` 走类型字段。

### 第 5 步：WS/REST 强类型（与 D1 合并）

- `SyncMsg::TabCreated.layout`、`TabInfo.layout`、`UpdateLayoutRequest.layout` 等改为 `PaneLayout`（或用生成的同名 TS 类型对应）。
- 非法布局返回 400 `invalid_layout`（REST）或忽略并 `warn!`（WS，保持连接）。
- 前端删除 `pane.ts` 中与生成类型重复的 `LeafPane`/`SplitPane`，保留运行时函数与旧 localStorage 迁移。
- 验收：`grep -rn 'layout: serde_json::Value' src` 只允许出现在 `extra`、`Unparsed` 和明确的边界适配层。

### 第 6 步：清理（0.5 天）

- 删除 `ensure_leaf_kind`（归一化已覆盖）。
- 删除前端 `normalizeDirection` / `ensureSplitId`（生成类型 + 服务端归一化已覆盖），保留一个发布周期的只读兜底。
- 更新 `docs/zh/api/tabs-panes-api.md` 的布局字段说明。
- 验收：见第 10 节。

---

## 8. 测试计划

### 8.1 单元测试（Rust）

| 测试 | 内容 |
| --- | --- |
| `pane_layout::roundtrip_*` | 每种 leaf / split / 嵌套结构序列化后再反序列化相等 |
| `pane_layout::legacy_direction_*` | `left/right/top/bottom` 读成轴，写回只有轴 |
| `pane_layout::normalize_idempotent` | `normalize` 两次结果相同 |
| `pane_layout::normalize_ratios` | 缺失/错长/NaN/负数比例被修复为平分 |
| `pane_layout::unknown_kind_preserved` | `kind:"future"` 原样读写 |
| `pane_layout::unknown_node_is_unparsed` | `type:"grid"` 得到 `Unparsed` 且 raw 相等 |
| `pane_layout::extra_fields_preserved` | `startup_command` / `plugin_options` 不丢 |
| `pane_layout::duplicate_pane_id_rejected` | `validate` 返回错误 |
| `migrate_layout::v0_to_v1` | 旧样本迁移且幂等（参考 `src/settings/tests/migrations.rs:5-28`） |
| `migrate_layout::future_version_rejected` | `from=99` 返回 `UnsupportedVersion` |
| `snapshot::v1_file_loads` | 旧 `session.json` 样本可读，写出为 v2 |
| `snapshot::unknown_tab_preserved` | 不可解析 tab 原样写回 |
| `snapshot::corrupt_quarantined` | 损坏文件被改名而非删除 |

### 8.2 等价性测试（迁移安全网）

以 `src/session/layout_tests.rs` 的 `leaf()` / `split()` 辅助函数为基线，对每个旧函数与新方法做“同输入 → 同输出”的断言：

```rust
#[test]
fn insert_matches_legacy_json_shape() {
    let legacy = insert_subtree_into_layout(&json!(...), "p2", "right", json!(...)).unwrap();
    let mut typed = PaneLayout::from_raw(json!(...)).unwrap();
    typed.insert_subtree("p2", SplitDirection::Horizontal, InsertSide::After, subtree);
    assert_eq!(serde_json::to_value(&typed).unwrap(), legacy);
}
```

覆盖 `insert_pane_into_layout_inner` 与 `insert_subtree_into_layout` 的 flatten 行为、`remove_pane_from_layout` 的单子节点折叠与比例重算。

### 8.3 跨端契约测试

- 仓库提交 golden JSON：`src/session/testdata/layouts/*.json`。
- Rust 测试断言 `serde_json::to_value(PaneLayout::from_raw(sample)) == sample`（允许归一化差异时用单独期望文件）。
- 前端 Vitest：读取同一批 JSON，把它当作 `PaneLayout`（D1 生成类型）并跑 `getAllLeaves` / `findLeaf` / `removeLeaf` 的回归测试。
- 这样 Rust 与 TS 共享同一份样本，字段名漂移会在两侧之一失败。

### 8.4 前端测试

现有 `frontend/src/test/migratePreview.test.ts`、`paneMru.test.ts`、`useSplitPaneMru.test.ts` 保持全绿；新增：

- `localStorage` v0 → v1 迁移（旧 `{tabs, activeIdx}`）；
- 未知 `kind` 渲染占位且不丢 tab；
- 服务端下发 `direction:"left"` 时前端仍能渲染（兼容期兜底）。

### 8.5 集成测试

- `tests/mcp_stdio.rs:215-255`：split 后布局仍含两个 pane（已有断言，迁移后保持）。
- `src/tabs/tests.rs:268-333`：`PUT /layout` 的合法/非法输入。
- 新增：`PUT /layout` 提交 `type:"grid"` 返回 400 且不改变现有布局。
- 新增：WS `update_layout` 提交未知节点 → 连接不断开、布局不变、服务端有日志。

---

## 9. 回滚方案

| 阶段 | 回滚动作 | 数据影响 |
| --- | --- | --- |
| 第 0 步（仅新增模块） | revert 提交 | 无 |
| 第 1 步（影子校验） | revert 提交 | 无 |
| 第 2 步（快照 v2） | revert 后旧版本写 v1；v2 文件被旧代码读取 | 需保证 v2 的 JSON 形状与 v1 兼容（本设计要求），旧代码可读；未知字段被忽略，但 `kind`/`id` 是旧代码可接受的字段 |
| 第 3–4 步（内部表示） | revert 提交 | 磁盘格式不变，无影响 |
| 第 5 步（WS/REST 强类型） | 回退 handler 签名 | 若已写入非法布局，需要清理；因此第 1 步起就记录非法输入 |

关键保证：**任何阶段都不改变 wire 形状**。因此回滚不需要数据迁移；唯一需要验证的是“旧代码读新文件”。第 2 步的验收必须包含一次“用 dev 分支的二进制读取 v2 文件”的手工/集成验证。

---

## 10. 验收标准

- [ ] `src/session/pane_layout.rs` 提供 `PaneLayout`、`LeafPane`、`SplitPane`、`PaneKind`、`SplitDirection`，且 `PaneLayout` 是唯一的布局树类型。
- [ ] `src/session/snapshot.rs` 的 `TabSnapshot.layout` 不再直接暴露 `serde_json::Value`；v1 文件可读，写出 v2。
- [ ] 布局相关模块（`src/session/layout.rs`、`restore.rs`、`snapshot.rs`、`manager.rs`、`src/tabs/*`）中不再出现按 `"paneId"` / `"children"` / `"kind"` 字符串键的遍历；边界适配层与 `extra` 除外。
- [ ] 非法布局：REST 返回 400；旧快照跳过该 tab 但保留原文；进程不崩溃。
- [ ] 未知 `kind`、未知字段、未知节点类型均有测试覆盖，且不会被静默删除。
- [ ] 旧 `session.json` 样本、旧 `localStorage` 样本、模板布局样本全部通过迁移测试。
- [ ] `cargo test`、`cargo clippy -- -D warnings`、前端 `pnpm test`、`pnpm exec vue-tsc --noEmit` 全绿（Node 26 基线失败除外）。
- [ ] 回滚演练：用第 2 步之后的二进制写出的 `session.json`，可被回退后的代码读取（手工 + 集成各一次）。
- [ ] 文档更新：`docs/zh/api/tabs-panes-api.md` 的布局字段表与本设计一致。

---

## 11. 风险与未决问题

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| serde 内部 tag + newtype + flatten 组合行为不符合预期 | 第 0 步阻塞 | spike 先行；备选手写 impl |
| 模板的 `startup_command` / `plugin_options` 语义未完全盘点 | `extra` 保留但不解释 | 第 0 步增加模板样本；这些字段不进入强类型字段，保持透传 |
| `remove_pane_from_layout` 只改 `ratios` 不改 `ratio` 的旧行为被“修正” | 前端显示比例变化 | 等价性测试明确选择：迁移阶段保持旧行为，修复另开 PR |
| 前端 `ensureSplitRoot` 与后端 leaf 根并存 | 类型允许两种根，测试需覆盖 | 明确“根 leaf 合法”；前端继续包装用于渲染，不改 wire |
| 快照隔离文件名与并发写冲突 | 极端情况下丢失隔离副本 | 用时间戳后缀；隔离失败仅记录日志，不阻塞启动 |
| 范围蔓延到修复 `connection_id` / 标题持久化 | PR 变大、回滚困难 | 6.3 明确另立 PR |

需要用户拍板的问题：

1. **快照损坏时删除还是隔离？** 本设计推荐隔离（`session.json.corrupt-<ts>`），但这会改变现有“删除后重写”的行为，且需要新增一个测试。若希望保持现状，可只对“未来版本”隔离，对纯损坏继续删除。
2. **归一化是否补 `kind:"terminal"`？** 本设计推荐补，以消除三处缺省逻辑；代价是旧文件首次保存后字节变化。若要求“旧文件字节零变化”，则保留 `None` 并在所有访问点使用 `kind_or_terminal()`。
3. **`leaf.ratio` 是否最终删除？** 本设计保留（wire 兼容），只把 `split.ratios` 作为权威。彻底删除需要独立版本升级。
4. **未知节点类型在 REST 写入时是 400 还是 200+忽略？** 本设计推荐 400（新写入应严格），WS 则忽略并记录（保持连接）。

---

## 12. 附录：证据索引

| 编号 | 证据 |
| --- | --- |
| A | `src/session/manager.rs:90` `tab_layouts: DashMap<String, serde_json::Value>` |
| B | `src/session/snapshot.rs:23` `SNAPSHOT_VERSION`；`:54` `layout: Value`；`:104-110` 解析失败删除；`:182-191` 三个字段恒为 `None` |
| C | `src/session/layout.rs:2-440` 全部按字符串键操作；`:356` direction 未归一化；`:63-77` 只改 `ratios` |
| D | `src/session/restore.rs:52`、`:111-139` 手写 leaf 收集 |
| E | `src/session/types.rs:46`、`:61`、`:243` 布局字段为 `Value` |
| F | `src/ws/types.rs:63`、`:77` 上行布局为 `Value` |
| G | `src/tabs/types.rs:19-26` `UpdateLayoutRequest`；`src/tabs/service.rs:12-17,127-130` 输出 `Value` |
| H | `frontend/src/types/pane.ts:5-38` 唯一类型定义；`:88-196` 迁移；`:343-373` 归一化 |
| I | `frontend/src/composables/layout/useTabPersistence.ts:24-47` 设备缓存字段与 key |
| J | `frontend/src/composables/sync/useSyncWebSocket.ts:375-397` 重连拓扑规则 |
| K | `src/settings/io.rs:102-199` 版本迁移模板；`src/settings/tests/migrations.rs:5-28` 迁移测试模板 |
| L | `src/templates/handlers.rs:74-140`、`src/templates/apply.rs` 模板写入额外 leaf 字段 |
| M | `src/session/layout_tests.rs:5-35` 布局测试样本辅助函数 |
