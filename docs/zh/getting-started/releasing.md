# 发布指南

本文面向 Dinotty 仓库维护者，说明如何准备版本、将 `dev` 晋升到 `main`，以及通过 Git tag 触发正式发布。安装和部署产物的方法见[部署指南](deployment.md)，普通代码贡献流程见[贡献指南](contributing.md)。

## 发布模型

Dinotty Server 和 Desktop 共用一个应用版本。根 `Cargo.toml` 的 `[workspace.package].version` 是唯一版本来源：

```toml
[workspace.package]
version = "0.19.0"
```

以下位置自动继承或读取该版本，不应单独修改：

- 根 package 和 `src-tauri/Cargo.toml` 使用 `version.workspace = true`；
- Tauri、Rust 运行时、插件宿主、deb metadata 和 portable 文件名读取 Cargo 解析后的版本；
- `Cargo.lock` 记录 workspace packages 的解析版本；
- Android 使用独立版本线，不随根 workspace 版本发布。

正式发布由 `main` 历史上的 `vMAJOR.MINOR.PATCH` tag 触发。Package workflow 会先验证 workspace 版本、lockfile、tag 名称和 tag 所在分支，再开始平台构建。版本号目前只接受稳定的 `MAJOR.MINOR.PATCH`，不接受 `-alpha`、`-rc` 或 build metadata。

## 1. 选择版本号

按照 [Semantic Versioning](https://semver.org/) 选择下一个版本：

| 变更 | 版本 | 示例 |
|------|------|------|
| 不兼容的破坏性变更 | MAJOR | `0.19.0` → `1.0.0` |
| 向后兼容的新功能 | MINOR | `0.19.0` → `0.20.0` |
| 向后兼容的 Bug 修复或小改动 | PATCH | `0.19.0` → `0.19.1` |

发布前确认该版本尚未被使用。正式 tag 首次推送后即视为占用；不要删除、移动或强制覆盖正式 tag 来替换已发布代码。

## 2. 准备版本 PR

从最新 `dev` 创建 `chore/` 分支：

```bash
git switch dev
git pull --ff-only origin dev
git switch -c chore/bump-version-0.19.0
```

只修改根 `Cargo.toml` 中的 `[workspace.package].version`。然后让 Cargo 更新 lockfile，并运行统一版本检查：

```bash
cargo metadata --offline --format-version 1 > /dev/null
cargo metadata --locked --format-version 1 > /dev/null
python3 scripts/check-workspace-version.py
git diff --stat
```

Windows PowerShell：

```powershell
cargo metadata --offline --format-version 1 | Out-Null
cargo metadata --locked --format-version 1 | Out-Null
python scripts/check-workspace-version.py
git diff --stat
```

脚本应只输出不带 `v` 的版本号，例如 `0.19.0`，`git diff --stat` 应显示 `Cargo.toml` 改了 1 行、`Cargo.lock` 改了 3 行，即三个 workspace 包的版本。正常版本 PR 只应包含这些版本变化；不要顺带升级依赖，也不要修改 `src-tauri/Cargo.toml` 或 `src-tauri/tauri.conf.json` 来重复声明版本。

> **更新 lockfile 时不要带 `--no-deps`。** 带上它，`cargo metadata` 根本不会写 `Cargo.lock`。版本脚本照样通过（它也用了 `--no-deps`），随后第一次完整的 `cargo metadata --locked` 会因为 lockfile 过期而失败，发布构建就卡在那里。`--offline` 让解析不访问网络，因此不会改动任何依赖。

按照贡献规范完成全部检查：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
bash scripts/check-generated-types.sh
cd frontend
pnpm lint
pnpm exec vue-tsc --noEmit
pnpm test
```

提交并向 `dev` 创建 PR：

```bash
git add Cargo.toml Cargo.lock
git commit -m "chore: bump version to 0.19.0"
git push -u origin chore/bump-version-0.19.0
```

版本 PR 必须先合入 `dev` 并通过完整 CI。普通贡献 PR 仍然只能以 `dev` 为目标分支。

## 3. 晋升到 main

版本 PR 合入且计划纳入本次发布的改动全部验证完成后，由维护者按照仓库保护规则将 `dev` 晋升到 `main`。不要直接在 `main` 上修改版本，也不要在晋升完成前创建正式 tag。

晋升后确认：

- `main` 的 CI 已通过；
- `main` 包含预期的版本 PR 和全部计划发布的 commit；
- `dev` 中没有尚未验证但被意外带入的改动；
- `python3 scripts/check-workspace-version.py`（Windows 使用 `python`）输出预期版本。

如需在正式发布前检查安装包，可从 GitHub Actions 手动运行 `Package`，将 `target_branch` 设为 `dev` 或 `main`。手动运行会构建并上传保留 14 天的 Actions artifacts，但不会创建 GitHub Release，也不需要 Git tag。

改动 `.github/workflows/package.yml` 之后（例如升级其中用到的 Action），合并前先这样手动运行一次。打 tag 是唯一会自动触发它的时机，不要等到正式发布才发现问题。

## 4. 创建正式 tag

同步并检出远端 `main`，再次确认版本：

```bash
git fetch origin main --tags
git switch main
git pull --ff-only origin main
VERSION=$(python3 scripts/check-workspace-version.py)
git log -1 --oneline
git tag -a "v${VERSION}" -m "Dinotty v${VERSION}"
git push origin "v${VERSION}"
```

Windows PowerShell：

```powershell
git fetch origin main --tags
git switch main
git pull --ff-only origin main
$Version = python scripts/check-workspace-version.py
if ($LASTEXITCODE -ne 0) { throw 'Workspace version validation failed' }
git log -1 --oneline
git tag -a "v$Version" -m "Dinotty v$Version"
git push origin "v$Version"
```

推送前应确认 tag 名称是 `v{workspace_version}`，且当前 `HEAD` 正是要发布的 `main` commit。不要使用 `git push --force` 发布正式 tag。

## 5. 配置 macOS 签名和公证

仓库管理员需要在 GitHub 仓库的 Actions secrets 中配置以下值；证书和私钥文件不得提交到 Git：

| Secret | 内容 |
|--------|------|
| `APPLE_CERTIFICATE` | Developer ID Application `.p12` 文件的 Base64 单行文本，例如 `base64 -i certificate.p12 \| tr -d '\n'` |
| `APPLE_CERTIFICATE_PASSWORD` | 导出 `.p12` 时设置的密码；无密码证书配置为空值 |
| `APPLE_API_KEY_CONTENT` | App Store Connect API `AuthKey_*.p8` 文件的完整文本 |
| `APPLE_API_KEY` | App Store Connect API Key ID |
| `APPLE_API_ISSUER` | App Store Connect API Issuer ID |

macOS job 缺少证书或任一公证凭据时会立即失败，不会生成未签名或未公证的发布产物。Tauri 使用 Developer ID Application 证书签名并公证应用；workflow 随后单独提交、装订并验证最终 `.dmg`。可用 `gh secret set SECRET_NAME` 从标准输入安全配置 secrets。

## 6. 监控 Package workflow

tag push 会触发 `.github/workflows/package.yml`：

1. `prepare` 确认 tag commit 位于 `origin/main` 历史；
2. `scripts/check-workspace-version.py` 校验唯一版本源、Cargo packages 和 lockfile；
3. workflow 确认 tag 等于 `v{workspace_version}`；
4. macOS job 签名并公证应用和 `.dmg`，全部平台 jobs 构建并上传产物；
5. 全部平台 jobs 成功后，`publish-release` 创建 GitHub Release、生成 release notes 并附加产物。

预期产物如下：

| Artifact | 内容 |
|----------|------|
| `dinotty-macos` | `.dmg` |
| `dinotty-linux` | Desktop `.deb` / `.AppImage`、Server `dinotty-server_*.deb` |
| `dinotty-windows` | NSIS 安装包、portable `.exe` |

资产的确切文件名很重要：应用内的更新功能就是靠匹配这些名字来挑选当前平台的安装包，所以在 CI 里改名会让该平台静默失去应用内下载能力。

| 平台 / 架构 | 资产文件名 |
|-------------|-----------|
| macOS arm64 | `Dinotty_{version}_aarch64.dmg` |
| macOS x64 | `Dinotty_{version}_x64.dmg`（目前还没有对应的 job，Intel Mac 无应用内下载） |
| Linux amd64 | `Dinotty_{version}_amd64.AppImage`、`Dinotty_{version}_amd64.deb` |
| Linux arm64 | `Dinotty_{version}_aarch64.AppImage`、`Dinotty_{version}_arm64.deb` |
| Windows x64 | `Dinotty_{version}_x64-setup.exe`、`Dinotty_{version}_x64-portable.exe` |
| Server（不在应用内提供） | `dinotty-server_{version}-1_{amd64,arm64}.deb` |

注意架构拼写并不统一：arm 构建在 AppImage 和 `.dmg` 里写作 `aarch64`，在 `.deb` 里却写作 `arm64`，Windows 则用 `x64`。`src/update_check.rs` 里的 `select_assets` 精确编码了这张表。

发布完成后检查 GitHub Release 的 tag、标题和资产版本一致，并至少对所支持平台的安装包做基本启动验证。同时对照上表核对资产文件名；如果确实要改名，需在同一次变更中同步更新 `src/update_check.rs` 里的 `AssetKind`。

## 7. 撤回有问题的 Release

Dinotty 没有提示缓冲期：Release 一经发布，客户端下一次检查更新时就会提示该版本。因此撤回只对尚未检查过的客户端有效。

发现严重问题时，在 GitHub Release 页面选择 **Delete this release**，或执行：

```bash
gh release delete "v0.20.0" --repo xichan96/dinotty --yes
```

只删除 Release，保留对应 Git tag；不要移动或复用该 tag。随后在 `dev` 修复问题、提升 PATCH 版本，并按正常流程发布新版本。

删除后 GitHub 的 `releases/latest` 会回退到上一个版本，客户端在下一次检查时不再提示该问题版本；但已经显示过的提示无法追回，后端最长 6 小时的成功缓存也可能让客户端继续读到旧结果，因此发现严重问题时必须立即删除 Release 并尽快发布修复版本。

## 失败处理

- **临时 CI 或基础设施故障**：rerun 原 workflow；tag 和 commit 保持不变。
- **tag 名称与 workspace 版本不一致**：workflow 会在 `prepare` 阶段停止，不会启动平台构建。若 tag 尚未作为正式版本发布，由仓库管理员处理错误 tag，再从正确的 `main` commit 创建正确版本；不要把强制移动 tag 当作正常发布步骤。
- **tag 不在 `main` 历史**：workflow 会跳过打包和发布。在版本改动按流程进入 `main` 后，使用尚未占用的新版本发布。
- **tagged commit 的代码需要修复**：在 `dev` 上修复并提升 PATCH 版本，重新走版本 PR、晋升和新 tag 流程。
- **Release 已创建或产物已分发**：不要复用版本号；发布新的 PATCH 版本修复。

> **强制 tag 提醒**：Git 允许仓库管理员在显式使用 force push 时移动远端 tag。GitHub 接受强制更新后，新的 tag push 仍可触发 Package workflow；只要新目标位于 `main` 历史且版本校验通过，打包和发布 jobs 就可能再次运行。这会让同一版本指向不同代码，并可能替换或混合已有 Release 资产，因此只应用于隔离的 CI/CD 测试仓库或经过审计的管理员应急处理，绝不能作为正式仓库的常规发布、修复或重试方式。
