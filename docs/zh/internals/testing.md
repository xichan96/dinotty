# 测试分层、覆盖率与 flaky

本页记录测试怎么分层跑、覆盖率基线在哪里看，以及已知不稳定测试的归属。数字是本地实测的**报告基线**，不是门禁；门禁目前仍是 CI 的 `cargo test --workspace --all-targets` 与 `pnpm test`。

## 分层

| 层 | 命令 | 内容 | 何时跑 |
| --- | --- | --- | --- |
| 快速（单元） | `scripts/test-fast.sh` | `cargo test --workspace --lib`，不启动集成二进制 | 编辑循环 |
| 集成 | `scripts/test-integration.sh` | `cargo test --workspace --tests` + `pnpm --dir frontend test` | 提交前 |
| 全量 | `cargo test --workspace --all-targets` + `pnpm --dir frontend test` | 两层之和 | CI / 合并前 |

前端测试全部是组件/组合式函数级，按上面的“集成”层一起跑；`pnpm --dir frontend test` 是唯一入口，避免两套配置漂移。

## 覆盖率

覆盖率只报告、不设门禁。两个命令都会在本地生成报告，PR 作者应把变化写进描述（等 CI 接线后再自动展示）。

- Rust：`scripts/coverage-rust.sh`（需要 `rustup component add llvm-tools-preview` 与 `cargo install cargo-llvm-cov --locked`）。
- 前端：`pnpm --dir frontend run test:coverage`，配置在 `frontend/vitest.config.ts`（v8 provider，排除 `src/test/**` 与生成类型）。

### 基线（2026-12-08）

| 范围 | 指标 | 基线 |
| --- | --- | --- |
| 前端 | Statements / Lines | 78.14% |
| 前端 | Branches | 79.45% |
| 前端 | Functions | 63.80% |
| Rust 工作区 | 行覆盖 | 58.89%（31600 行） |
| `session` 模块 | 行覆盖 | 83.77%（3246/3875） |
| `token.rs` | 行覆盖 | 51.59%（260/504） |
| `workspace` 模块 | 行覆盖 | 43.64%（1648/3776） |

基线数字随代码变化，更新本表时在 PR 里同时贴出前后两次命令输出。

## Flaky 测试

已知不稳定项登记在这里，必须有 owner 与复核期限；修复后删除对应行并把回归断言留在正常测试里。

| 测试 | 症状 | Owner | 复核期限 | 处理 |
| --- | --- | --- | --- | --- |
| `ssh_smoke::ssh_shell_takes_input_and_resizes_and_reports_its_exit`（Linux） | resize 事件偶发未到达远端，断言超时 | @xichan96 | 2026-12-31 | 先 `gh run rerun --failed`；连续失败再按缺陷处理。本机连跑 5 次稳定 |

`scripts/repro-*.mjs` 是历史复现脚本；对应的回归断言进入测试后应删除脚本，删除时在 PR 里注明替代的测试文件。
