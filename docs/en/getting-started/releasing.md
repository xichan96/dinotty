# Release Guide

This guide is for Dinotty repository maintainers. It explains how to prepare a version, promote `dev` to `main`, and trigger an official release with a Git tag. See the [Deployment Guide](deployment.md) for installing and deploying artifacts, and [Contributing](contributing.md) for the regular contribution workflow.

## Release Model

Dinotty Server and Desktop share one application version. `[workspace.package].version` in the root `Cargo.toml` is the single source of truth:

```toml
[workspace.package]
version = "0.19.0"
```

The following locations inherit or read that version and must not be updated independently:

- The root package and `src-tauri/Cargo.toml` use `version.workspace = true`.
- Tauri, the Rust runtime, plugin host, deb metadata, and portable filename read Cargo's resolved version.
- `Cargo.lock` records the resolved workspace package versions.
- Android has an independent version line and is not released with the root workspace version.

Official releases are triggered by a `vMAJOR.MINOR.PATCH` tag whose commit is in `main` history. The Package workflow validates the workspace version, lockfile, tag name, and tag branch before starting platform builds. Versions currently must be stable `MAJOR.MINOR.PATCH` values; prerelease suffixes such as `-alpha` or `-rc` and build metadata are not accepted.

## 1. Choose the Version

Choose the next version according to [Semantic Versioning](https://semver.org/):

| Change | Version | Example |
|--------|---------|---------|
| Incompatible breaking change | MAJOR | `0.19.0` → `1.0.0` |
| Backward-compatible feature | MINOR | `0.19.0` → `0.20.0` |
| Backward-compatible bug fix or small change | PATCH | `0.19.0` → `0.19.1` |

Confirm that the version has not been used. An official tag is considered occupied after its first push; do not delete, move, or force-update an official tag to replace released code.

## 2. Prepare the Version PR

Create a `chore/` branch from the latest `dev`:

```bash
git switch dev
git pull --ff-only origin dev
git switch -c chore/bump-version-0.19.0
```

Only change `[workspace.package].version` in the root `Cargo.toml`. Then let Cargo update the lockfile and run the unified version check:

```bash
cargo metadata --offline --format-version 1 > /dev/null
cargo metadata --locked --format-version 1 > /dev/null
python3 scripts/check-workspace-version.py
git diff --stat
```

Windows PowerShell:

```powershell
cargo metadata --offline --format-version 1 | Out-Null
cargo metadata --locked --format-version 1 | Out-Null
python scripts/check-workspace-version.py
git diff --stat
```

The script must print only the version without the `v` prefix, for example `0.19.0`, and `git diff --stat` should show one line changed in `Cargo.toml` and three in `Cargo.lock`: the versions of the three workspace packages. A normal version PR should contain only those version changes. Do not upgrade dependencies at the same time, and do not add duplicate versions to `src-tauri/Cargo.toml` or `src-tauri/tauri.conf.json`.

> **Leave `--no-deps` out of the lockfile step.** With it, `cargo metadata` never writes `Cargo.lock`. The version script still passes, because it uses `--no-deps` as well, and the first full `cargo metadata --locked` then fails on the stale lockfile, which is where a release build stops. `--offline` keeps the resolve off the network, so no dependency moves.

Run all checks required by the contribution guide:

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

Commit the change and open a PR targeting `dev`:

```bash
git add Cargo.toml Cargo.lock
git commit -m "chore: bump version to 0.19.0"
git push -u origin chore/bump-version-0.19.0
```

The version PR must be merged into `dev` and pass the complete CI suite. Regular contribution PRs still target `dev` only.

## 3. Promote to main

After the version PR is merged and all changes planned for the release have been validated, a maintainer promotes `dev` to `main` according to the repository protection rules. Do not edit the version directly on `main`, and do not create the official tag before promotion is complete.

After promotion, confirm that:

- CI passes on `main`.
- `main` contains the expected version PR and every commit planned for the release.
- `dev` did not bring in unvalidated changes by accident.
- `python3 scripts/check-workspace-version.py` (`python` on Windows) prints the expected version.

To inspect installers before the official release, manually run `Package` in GitHub Actions with `target_branch` set to `dev` or `main`. A manual run builds and uploads Actions artifacts retained for 14 days, but it does not create a GitHub Release and does not require a Git tag.

After changing `.github/workflows/package.yml` (for example when bumping one of the actions it uses), run it manually like this before you rely on it again. A tag push is the only thing that triggers it automatically, and a release is the wrong moment to find out.

## 4. Create the Official Tag

Synchronize and check out the remote `main`, then validate the version again:

```bash
git fetch origin main --tags
git switch main
git pull --ff-only origin main
VERSION=$(python3 scripts/check-workspace-version.py)
git log -1 --oneline
git tag -a "v${VERSION}" -m "Dinotty v${VERSION}"
git push origin "v${VERSION}"
```

Windows PowerShell:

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

Before pushing, verify that the tag is exactly `v{workspace_version}` and that the current `HEAD` is the intended `main` commit. Do not use `git push --force` for an official tag.

## 5. Configure macOS Signing and Notarization

A repository administrator must configure the following GitHub Actions secrets. Never commit certificates or private key files to Git:

| Secret | Value |
|--------|-------|
| `APPLE_CERTIFICATE` | Single-line Base64 of the Developer ID Application `.p12`, for example `base64 -i certificate.p12 \| tr -d '\n'` |
| `APPLE_CERTIFICATE_PASSWORD` | Password selected when exporting the `.p12`; use an empty value for a passwordless certificate |
| `APPLE_API_KEY_CONTENT` | Complete contents of the App Store Connect API `AuthKey_*.p8` file |
| `APPLE_API_KEY` | App Store Connect API Key ID |
| `APPLE_API_ISSUER` | App Store Connect API Issuer ID |

The macOS job fails immediately when the certificate or any notarization credential is missing, so it cannot publish an unsigned or unnotarized artifact. Tauri signs and notarizes the application with the Developer ID Application certificate; the workflow then submits, staples, and validates the final `.dmg` separately. Secrets can be set safely from standard input with `gh secret set SECRET_NAME`.

## 6. Monitor the Package Workflow

Pushing the tag triggers `.github/workflows/package.yml`:

1. `prepare` confirms that the tag commit is in `origin/main` history.
2. `scripts/check-workspace-version.py` validates the single version source, Cargo packages, and lockfile.
3. The workflow confirms that the tag equals `v{workspace_version}`.
4. The macOS job signs and notarizes the application and `.dmg`, while all platform jobs build and upload artifacts.
5. After every platform job succeeds, `publish-release` creates the GitHub Release, generates release notes, and attaches the artifacts.

Expected artifacts:

| Artifact | Contents |
|----------|----------|
| `dinotty-macos` | `.dmg` |
| `dinotty-linux` | Desktop `.deb` / `.AppImage`, Server `dinotty-server_*.deb` |
| `dinotty-windows` | NSIS installer, portable `.exe` |

The exact asset filenames matter: the in-app updater picks the file for the
running platform by matching these names, so renaming a bundle in CI silently
removes in-app download for that platform.

| Platform / arch | Asset filename |
|-----------------|----------------|
| macOS arm64 | `Dinotty_{version}_aarch64.dmg` |
| macOS x64 | `Dinotty_{version}_x64.dmg` (no such job yet — Intel Macs have no in-app download) |
| Linux amd64 | `Dinotty_{version}_amd64.AppImage`, `Dinotty_{version}_amd64.deb` |
| Linux arm64 | `Dinotty_{version}_aarch64.AppImage`, `Dinotty_{version}_arm64.deb` |
| Windows x64 | `Dinotty_{version}_x64-setup.exe`, `Dinotty_{version}_x64-portable.exe` |
| Server (not offered in-app) | `dinotty-server_{version}-1_{amd64,arm64}.deb` |

Note that the arch token is not uniform: the arm build is spelled `aarch64` for
the AppImage and `.dmg` but `arm64` for the `.deb`, and Windows uses `x64`.
`select_assets` in `src/update_check.rs` encodes exactly this table.

After publishing, verify that the GitHub Release tag, title, and asset versions match. Perform at least a basic install and startup check for the supported platforms. Check the asset names against the table above, and if a rename was intended, update `AssetKind` in `src/update_check.rs` in the same change.

## 7. Withdraw a Broken Release

Dinotty has no notification delay: once a Release is published, clients are notified about it on their next update check. Withdrawing therefore only helps clients that have not checked yet.

For a serious issue, select **Delete this release** on the GitHub Release page, or run:

```bash
gh release delete "v0.20.0" --repo xichan96/dinotty --yes
```

Delete only the Release and keep its Git tag; never move or reuse that tag. Fix the issue on `dev`, increment the PATCH version, and publish the replacement through the normal flow.

After the deletion, GitHub's `releases/latest` falls back to the previous version, so clients stop being notified about the withdrawn version on their next check. A prompt already shown cannot be revoked, and the backend's successful cache of up to six hours may keep serving the old result, so delete the Release immediately and publish the fixed version promptly.

## Failure Handling

- **Temporary CI or infrastructure failure**: rerun the original workflow; keep the tag and commit unchanged.
- **Tag does not match the workspace version**: platform builds stop during `prepare`. If the tag has not become an official release, a repository administrator should handle the incorrect tag and create the correct version from the correct `main` commit; do not treat force-moving tags as a normal release step.
- **Tag is not in `main` history**: the workflow skips packaging and publishing. After the version change follows the normal path into `main`, publish an unused new version.
- **The tagged commit needs a code fix**: fix it on `dev`, increment the PATCH version, and repeat the version PR, promotion, and new-tag flow.
- **A Release exists or artifacts were distributed**: do not reuse the version; publish a new PATCH release.

> **Forced-tag warning**: Git allows a repository administrator to move a remote tag with an explicit force push. After GitHub accepts the forced update, the new tag push can still trigger the Package workflow; if the new target is in `main` history and passes version validation, the packaging and publishing jobs may run again. This makes one version refer to different code and may replace or mix existing Release assets. Use it only in an isolated CI/CD test repository or as an audited administrator emergency action, never as the normal release, fix, or retry procedure for the official repository.
