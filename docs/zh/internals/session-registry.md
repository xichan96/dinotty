# Session 注册表：私有 map 设计

状态：设计已定，分两批实现（wire/行为不变）。

## 现状

`SessionManager.sessions` 是一个公开的 `DashMap<String, Arc<Session>>`。约 119 处直接访问（`src/` 为主，`src-tauri/`、`cli/`、`tests/` 少量），读写混用：

- 读：`get` / `contains_key` / `iter` / `len` / `is_empty`（约 60 处）。
- 写：`insert`（发布与测试）、`entry`（spawn 预留的发布）、`remove`（关闭）。

公开 map 的问题不是线程安全（DashMap 本身没问题），而是**不变量无法强制执行**：任何持有 `&SessionManager` 的代码都能插入/删除，绕过 `lifecycle`、`session_reservations`、`unowned_since` 与 layout 清理。C3 已把“每会话锁不得与 lifecycle 共持”做成 debug 断言；成员表的同类规则目前只靠约定。

## 不变量

1. **成员资格只经预留/发布/移除路径改变**：`reserve_session` → `SessionReservation::publish` → `insert_session`；移除只经 `remove_session_locked`（带期望 `Arc` 身份校验）。
2. **lifecycle 串行化复合变更**：成员、tab layouts、`active_pane_id`、预留集合、`unowned_since` 在同一临界区；锁内不做 I/O、不广播。
3. **读取不取 lifecycle**：探针/路由的 `get` 是锁自由的；需要“读到的成员仍然有效”的路径用已有的 `session_for_attach` / `is_current_session`（它们持 lifecycle 复核）。
4. **不跨 await 持有 DashMap guard**：`get` 返回克隆后的 `Arc`，不是 guard。
5. **移除按身份**：`remove` 只移除与期望 `Arc` 相同的成员，防止旧 generation 的关闭误删新会话。

## 目标结构

```rust
pub struct SessionRegistry {
    sessions: DashMap<String, Arc<Session>>, // 私有
}

impl SessionRegistry {
    pub fn get(&self, pane_id: &str) -> Option<SessionRef>; // Arc 的轻包装，可 Deref 到 Session
    pub fn contains(&self, pane_id: &str) -> bool;
    pub fn len(&self) -> usize;
    pub fn is_empty(&self) -> bool;
    pub fn ids(&self) -> Vec<String>;            // 快照；替代 iter 的 key 扫描
    pub fn snapshot(&self) -> Vec<Arc<Session>>; // 快照；替代 iter 的 value 扫描

    pub(crate) fn insert_vacant(&self, pane_id: String, session: Arc<Session>) -> bool;
    pub(crate) fn remove_if(&self, pane_id: &str, expected: Option<&Arc<Session>>) -> Option<Arc<Session>>;
}
```

- 写方法 `pub(crate)`，且 `debug_assert!(lifecycle_is_held())`；外部 crate 无法插入/删除。
- `SessionManager` 暴露读方法：`session(pane_id)`、`session_exists`、`session_count`、`session_ids`、`sessions_snapshot`。与 `session_for_attach` 的区别写在文档注释里：前者锁自由探针，后者持 lifecycle 复核成员资格。
- 不实现 `Deref<Target = DashMap<..>>`，也不把 map 字段暴露出去。

### 锁序

```
lifecycle → SessionRegistry 分片 → session_reservations / unowned_since → 每会话锁
```

- 任何已持 registry guard 的代码不得再取 lifecycle（`get` 返回克隆，不存在跨路径 guard）。
- 每会话锁（`status`/`exited`/`backend`）与 lifecycle 永不共持（C3 断言）。
- `ids()`/`snapshot()` 只在调用内持有分片锁，返回后即可进入 I/O 或广播。

## 迁移顺序

### 第一批：类型落地 + 核心读取点

- 新增 `session/registry.rs`，`SessionManager.sessions` 改成 `SessionRegistry`（字段仍为 `pub`，类型已不可变）。
- 适配 Manager 内部：`entry` → `insert_vacant`，`remove` → `remove_if`，`.get().map(|r| Arc::clone(r.value()))` 保留（`SessionRef::value()`）。
- 迁移核心消费者：`restore`、`snapshot`、`file_watcher`、`notification`、`ws/sync`，以及所有 `iter()` 的 key 扫描改为 `ids()`（`src-tauri/shutdown.rs`、`mcp/tools.rs`、`ws/openapi.rs`、`agent.rs`）。
- 测试里的 `sessions.insert(...)` 改用 `#[doc(hidden)] insert_for_test`（不带 lifecycle 断言，仅测试构建使用）。
- 特征测试：发布幂等、按身份移除、`ids()` 快照与并发插入、预留阻止重复发布；现有 manager/session 测试全绿。

### 第二批：剩余读取点 + 收口

- 逐个把 `manager.sessions.get(...)` 改为 `manager.session(...)`，`iter` 改为 `session_ids()`：`openapi`、`agent`、`mcp`、`tabs`、`workspace`、`src-tauri`、`cli`、tests。
- 字段改成私有，删除 `SessionRef` 的 map 形状兼容（`get` 直接返回 `Option<Arc<Session>>`），删除 `insert_for_test`，用 `#[cfg(test)]` 构造器或 manager 测试辅助代替。
- 验收：`rg '\.sessions\b' src src-tauri cli` 只命中 `SessionManager` 内部、`SessionStore`（auth，另一个类型）与文件内测试辅助；wire 与行为不变。

## 非目标

- 不拆 `sessions` 与 `active_pane_id`/预留/layout 的临界区（聚合根仍留 `SessionManager`）。
- 不改 DashMap 选型或并发模型；不改变会话关闭/回收语义。
- 不做 `Deref` 包装（无法阻止插入/删除，没有收益）。

## 风险

- 第一批的 `iter` 迁移容易漏掉 `.next()` 的语义（“任意一个会话”）；逐处改为 `ids().into_iter().next()` 并保持原有顺序不保证的语义。
- 测试直接构造 `SessionManager` 的地方较多；`insert_for_test` 只用于第一批，第二批收口时统一替换。
- 读 API 改名会让 diff 较大，但每步都可编译；两批之间不改变任何对外 JSON/WS 行为。