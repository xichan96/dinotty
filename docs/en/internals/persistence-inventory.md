# Persistence inventory

Every piece of data Dinotty writes to disk: where it lives, its schema version, its migration entry point, how it is written, and what happens when it is corrupt. **New persistent data must add a row here** — that table is the acceptance criterion of roadmap item H1.

All paths are under `config_dir()` (`$XDG_CONFIG_HOME/dinotty`, `~/Library/Application Support/dinotty` on macOS, `%APPDATA%\dinotty` on Windows) unless noted.

| Data | File / directory | Version and migration | Write | On corruption |
| --- | --- | --- | --- | --- |
| Settings | `settings.json` | `CURRENT_SETTINGS_VERSION = 16`; `settings::io::migrate_settings` | plain `fs::write` (not atomic) | parse error logs and falls back to defaults; the old file stays until the next save overwrites it |
| Session snapshot | `session.json` | `SNAPSHOT_VERSION = 2`; `SessionSnapshot::migrate_snapshot` (v0/v1 lift the version; layouts parse leniently through `StoredTabLayout`) | atomic: same-directory `NamedTempFile` + `persist` | parse failure is quarantined as `.corrupt-<ts>` and an empty snapshot is returned; a file from a newer build is quarantined too, never overwritten |
| Agent tokens | `tokens.json` | no version; serde defaults | plain `fs::write` | parse failure logs and leaves an empty list; the file stays |
| Workspaces | `workspaces.json` | no version; `migrate_colors` in place | plain `fs::write` | parse failure logs and returns an empty list; the file stays |
| Layout templates | `templates/` (global and per workspace) | no version; `layout` follows the tab layout schema | atomic: same-directory `NamedTempFile` + `persist`; `index.json` likewise | an unreadable template is skipped and the index is rebuilt on the next save |
| Theme files | `themes/*.json` / `*.conf` | no version | write `.<id>.json.tmp`, then `rename` (atomic in the same directory) | listings skip unreadable/invalid files; installs validate before writing |
| Language packs | `locales/*.json` | no version | write `.<tag>.json.tmp`, then `rename` | listings skip unreadable/oversized files; installs validate before writing |
| Shell history | `$HISTFILE` / `~/.zsh_history` / `~/.bash_history`, decided by the shell | owned by the shell | owned by the shell; Dinotty reads it and appends submitted commands | read failure logs a warning; suggestions degrade to empty |
| Audit log | `audit.log` | no version; JSONL append | `OpenOptions::append` | an unparsable line is skipped; a write failure only logs |
| Plugin storage | data directory beside `plugins/`, `*.json` per plugin id / key | defined by each plugin | `tokio::fs::write` (not atomic) | read/JSON failure returns `storage_corrupt` (500) and does not overwrite the file |
| Runtime log | `logs/dinotty.log` (`LogConfig` can move it) | no version | tracing appender, rotated at `max_size_mb` | falls back to stderr/disables the file appender when unwritable |

## Conventions

- **Atomic writes** are used only for data a reader can observe concurrently (snapshot, templates, themes, locale packs). Settings, tokens and workspaces have a single writer and tolerate defaults on read, so they write directly.
- **Quarantine vs reset**: only the session snapshot quarantines the file (`.corrupt-<ts>`), because losing it means losing the whole session's layout. Other data falls back to defaults and keeps the original for inspection.
- **Version fields**: only `settings.json` and `session.json` carry an explicit version and migration entry point. New versioned data must ship a migration function and an old-sample test (see the v1 test in `src/session/snapshot.rs`).
