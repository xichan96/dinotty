# 测试分层、覆盖率与 flaky

本页记录测试怎么分层跑、覆盖率基线在哪里看，以及已知不稳定测试的归属。数字是本地实测的**报告基线**，不是门禁；门禁目前仍是 CI 的 `cargo test --workspace --all-targets` 与 `pnpm test`。

## 分层

| 层 | 命令 | 内容 | 何时跑 |
| --- | --- | --- | --- |
| 快速（单元） | `scripts/test-fast.sh` | `cargo test --workspace --lib`，不启动集成二进制 | 编辑循环 |
| 集成 | `scripts/test-integration.sh` | `cargo test --workspace --tests` + `pnpm --dir frontend test` | 提交前 |
| 全量 | `cargo test --workspace --all-targets` + `pnpm --dir frontend test` | 两层之和 | CI / 合并前 |

前端测试全部是组件/组合式函数级，按上面的“集成”层一起跑；`pnpm --dir frontend test` 是唯一入口，避免两套配置漂移。

## 测试文件位置

Rust 单元测试与被测代码同目录，放在独立文件里，不写成大段内联
`#[cfg(test)] mod tests`：

- 模块级测试：`src/<module>/tests.rs`。
- 单文件测试：`src/<module>/<file>_tests.rs`，在 `<file>.rs` 中用
  `#[cfg(test)] #[path = "<file>_tests.rs"] mod tests;`（或等价的模块路径）
  声明。
- 跨模块公开边界的测试（路由 parity、token scope、SSH 冒烟、OpenAPI
  parity）留在 `tests/`。

测试放在同目录独立文件里，生产代码行数才有意义，单个生产文件的大小也才可
审查。外移测试不得改动断言；移动前后各跑一次受影响的测试。仍然较小的内联
测试模块可以保留，等文件下次改动时再移。

## 覆盖率

覆盖率只报告、不设门禁。两个命令都会在本地生成报告，PR 作者应把变化写进描述（等 CI 接线后再自动展示）。

- Rust：`scripts/coverage-rust.sh`（需要 `rustup component add llvm-tools-preview` 与 `cargo install cargo-llvm-cov --locked`）。
- 前端：`pnpm --dir frontend run test:coverage`，配置在 `frontend/vitest.config.ts`（v8 provider，排除 `src/test/**` 与生成类型）。

### 基线（2026-12-08；Rust 于 2026-12-10 重新测量）

| 范围 | 指标 | 基线 |
| --- | --- | --- |
| 前端 | Statements / Lines | 78.14% |
| 前端 | Branches | 79.45% |
| 前端 | Functions | 63.80% |
| Rust 工作区 | 行覆盖 | 52.93%（16819/31773） |
| `session` 模块 | 行覆盖 | 82.31%（2867/3483） |
| `token.rs` | 行覆盖 | 48.18%（212/440） |
| `auth` 模块 | 行覆盖 | 84.32%（925/1097） |
| `workspace` 模块 | 行覆盖 | 59.62%（2228/3737） |

Rust 行数据来自 `cargo llvm-cov --workspace --all-targets --json --summary-only`；
前端行沿用 2026-12-08 的结果。基线数字随代码变化，更新本表时在 PR 里同时贴出前后两次命令输出。

## Flaky 测试

已知不稳定项登记在这里，必须有 owner 与复核期限；修复后删除对应行并把回归断言留在正常测试里。

当前没有已知的 flaky 测试。

`ssh_smoke::ssh_shell_takes_input_and_resizes_and_reports_its_exit` 在 2026-12-10 之前登记在本表中：远端 `sshd` 在会话尚未就绪时会丢掉第一次 resize；现在 SSH 会话在会话启动后补发一次尺寸，`ssh_smoke::ssh_shell_ends_at_the_claimed_size_after_the_remote_resets_it` 覆盖该行为。

`scripts/repro-*.mjs` 是历史复现脚本；对应的回归断言进入测试后应删除脚本，删除时在 PR 里注明替代的测试文件。
