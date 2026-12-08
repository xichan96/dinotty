# 持久化清单

这里登记 Dinotty 落盘的每份数据：位置、schema 版本、迁移入口、写入方式与损坏时的行为。**新增持久化数据必须在这里加一行**；路线图 H1 的验收就是这张表。

所有路径都在 `config_dir()` 下（`$XDG_CONFIG_HOME/dinotty`、macOS 的 `~/Library/Application Support/dinotty`、Windows 的 `%APPDATA%\dinotty`），除非另注。

| 数据 | 文件 / 目录 | 版本与迁移 | 写入方式 | 损坏时 |
| --- | --- | --- | --- | --- |
| 设置 | `settings.json` | `CURRENT_SETTINGS_VERSION = 16`；`settings::io::migrate_settings` 逐级迁移 | 直接 `fs::write`（非原子） | 解析失败记 error 后用默认设置；旧文件留在原处，下一次保存覆盖 |
| 会话快照 | `session.json` | `SNAPSHOT_VERSION = 2`；`SessionSnapshot::migrate_snapshot`（v0/v1 抬版本号，布局由 `StoredTabLayout` 宽松解析） | 原子写：同目录 `NamedTempFile` + `persist` | 解析失败隔离为 `.corrupt-<ts>` 并返回空快照；版本高于本程序同样隔离，不覆盖 |
| Agent token | `tokens.json` | 无版本号；字段用 serde 默认值兼容 | 直接 `fs::write` | 解析失败记 error，内存中为空列表；文件保留 |
| 工作区列表 | `workspaces.json` | 无版本号；`migrate_colors` 就地迁移 | 直接 `fs::write` | 解析失败记 error 并返回空列表；文件保留 |
| 布局模板 | `templates/`（全局与按 workspace） | 无版本号，模板含 `layout`（同 tab 布局 schema） | 原子写：同目录 `NamedTempFile` + `persist`；索引 `index.json` 同目录 | 单个模板读失败时跳过并在下次保存时重建索引 |
| 主题文件 | `themes/*.json` / `*.conf` | 无版本号 | 先写 `.<id>.json.tmp` 再 `rename`（同目录原子） | 列表时跳过不可读/非法文件；安装时先校验后写 |
| 语言包 | `locales/*.json` | 无版本号 | 先写 `.<tag>.json.tmp` 再 `rename` | 列表时跳过不可读/超大文件；安装时先校验后写 |
| Shell 历史 | `$HISTFILE` / `~/.zsh_history` / `~/.bash_history` 等（由 shell 决定） | 由 shell 管理 | 由 shell 管理；Dinotty 只读、并在提交命令时追加到同一文件 | 读失败记 warning，历史建议功能退化为空 |
| 审计日志 | `audit.log` | 无版本号，JSONL 追加 | `OpenOptions::append` | 单行解析失败跳过；文件不可写只记 error |
| 插件存储 | `plugins/` 旁的数据目录，按插件 id / key 分为 `*.json` | 由插件自己定义 | `tokio::fs::write`（非原子） | 读失败或 JSON 损坏返回 `storage_corrupt`（500），不覆盖原文件 |
| 运行日志 | `logs/dinotty.log`（`LogConfig` 可改路径） | 无版本号 | tracing appender，按 `max_size_mb` 滚动 | 不可写时退化为 stderr/关闭文件日志 |

## 约定

- **原子写**只用于"读方可能并发读到"的数据（快照、模板、主题、语言包）。设置、token、工作区是单写者、读时容忍默认值，因此直接写。
- **损坏隔离 vs 重置**：只有会话快照会隔离原文件（`.corrupt-<ts>`），因为丢失它意味着丢失整次会话的布局；其余数据损坏时按默认值继续，原文件保留待人工检查。
- **版本字段**：只有 `settings.json` 与 `session.json` 带显式版本与迁移入口。新增带版本的数据时，必须同时提供迁移函数与旧版本样本测试（见 `src/session/snapshot.rs` 的 v1 测试）。
