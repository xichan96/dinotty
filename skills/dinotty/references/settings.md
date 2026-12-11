# Dinotty settings and notifications

Dinotty has two settings layers:

1. **Server settings** — the shared settings object behind
   `GET/PUT /api/settings`. The CLI exposes all of it through
   `dinotty settings`. These settings sync to every connected UI.
2. **Per-device presentation settings** — notification DND/quiet hours/popup/
   sounds and text-size overrides, stored by the UI in browser `localStorage`.
   They are **not** in `/api/settings`; the CLI cannot change them. Change them
   in **Settings** on that device.

## Commands

```bash
dinotty settings get [<path>] [--reveal]
dinotty settings set <path> <value>
dinotty settings patch <json|-> 
dinotty notify <body> [--title <title>] [--type info|success|warning|error|urgent]
```

- `settings get` prints JSON. With a path, prints just that subtree/value.
  Passwords, passphrases, private keys, and tokens are shown as
  `<redacted>` unless `--reveal` is passed.
- `settings set` reads the current settings, changes one path, and writes the
  whole object back. The value is parsed as JSON when possible, otherwise used
  as a string. Use `--` before a value that starts with `-`.
- `settings patch` applies an RFC 7386 merge patch: objects merge recursively,
  `null` deletes a key, arrays and scalars replace. Pass `-` to read the JSON
  from stdin.
- `notify` POSTs `/api/notify`. `--pane` (or `DINOTTY_PANE_ID`) targets a pane;
  without it the notification is not pane-bound.

`settings` and `notify` use the normal server token. They do **not** require
Open API. The `settings get` redaction is a CLI safety default, not a server
guarantee: `--reveal` prints SSH passwords, passphrases, and inline keys.

## Paths

Dot-separated keys; numeric segments index arrays:

```text
notification.enabled
notification.keyword_match.0.pattern
text.font_size
ssh_profiles.0.name
```

The path must exist. `settings set` does not create new keys or append to
arrays; use `settings patch` to add array entries or whole objects.

## Common operations

```bash
# Inspect everything / one area
dinotty settings get
dinotty settings get notification
dinotty settings get notification.enabled

# Toggles and values (values are JSON when possible, otherwise strings)
dinotty settings set notification.enabled false
dinotty settings set notification.bell.debounce_ms 500
dinotty settings set text.font_size 15
dinotty settings set theme.preset dark
dinotty settings set locale zh
dinotty settings set confirm_before_close_tab false

# Several settings at once (merge patch; null deletes)
dinotty settings patch '{
  "notification": {
    "enabled": true,
    "idle_reminder": true,
    "keyword_match": [
      {"pattern": "error", "notification_type": "error", "case_sensitive": false}
    ]
  },
  "text": {"font_size": 15}
}'

# Patch from a file
dinotty settings patch - < settings.json
```

`settings set`/`settings patch` preserve the rest of the settings object:
the CLI does GET → modify → PUT, and the server preserves server-owned fields
such as `active_workspace_id` and remote-server tokens.

## Settings areas (server-side)

The UI tabs map onto top-level keys roughly like this. `settings get` is the
authoritative list; some keys are bookmarks/history/legacy fields that no tab
shows.

| UI tab | Top-level keys |
|---|---|
| General | `shell`, `shell_path`, `wsl_distro`, `default_base_dir`, `default_workspace_*`, `default_workspace_root`, `upload_dir`, `confirm_before_close_tab`, `restore_session_on_startup`, `inherit_cwd_for_new_tab`, `space_confirms_dialogs`, `show_virtual_keyboard`, `locale`, `auto_check_updates`, `open_api`, `mcp`, `auth`, `remote_servers`, `monitor.enabled`, `preview_open_modes` |
| Appearance | `theme`, `background`, `text`, `panel_position`, `workspace_badge_mode`, `toolbar_quick_keys`, `preview`, `custom_themes`, `hidden_builtins` |
| Keyboard | `keybindings`, `action_keyboard`, `action_keyboard_user_default`, `system_keyboard`, `system_keyboard_user_default`, `system_toolbar_mode`, `keyboard_sound`, `quick_send_threshold`, `mobile_input_mode`, `keyboard_guard_mode`, `ime_keyboard_overlap_px`, `windows_alt_as_cmd` |
| Monitor | `monitor` (`enabled`, `cpu`, `memory`, `disk`, `network`, `gpu`, `plugin_series`) |
| Notification | `notification` (see below) |
| Advanced | `upload_cap_mb`, `upload_cap_count`, `upload_file_cap_mb`, `log`, `ip_whitelist`, `plugin_prefs`, `preview_open_modes`, `hidden_builtins` |
| About | no persisted settings (version/update info) |

Also present at the top level: `settings_version`, `bookmarks`,
`workspace_bookmarks`, `web_bookmarks`, `recent_files`, `recent_urls`,
`action_keyboard*`, `system_keyboard*`, `ssh_profiles`, `active_workspace_id`,
`plugin_prefs`.

## Notification settings

### Server-side (`/api/settings` → `notification`)

| Path | Type | Meaning |
|---|---|---|
| `notification.enabled` | bool | Master switch for the notification system |
| `notification.bell.enabled` | bool | React to terminal BEL |
| `notification.bell.debounce_ms` | number | BEL debounce window |
| `notification.osc_notify` | bool | React to OSC 9/777 notifications |
| `notification.osc_notify_debounce_ms` | number | OSC debounce window |
| `notification.idle_reminder` | bool | Notify when a pane goes idle |
| `notification.command_complete.enabled` | bool | Notify when a long command finishes |
| `notification.command_complete.threshold_seconds` | number | Minimum command duration |
| `notification.keyword_match` | array | Rules: `{pattern, notification_type, case_sensitive}` |
| `notification.hooks` | array | Commands run on notifications: `{enabled, notification_type|null, command}` |
| `notification.channels` | object | Legacy server-side channel flags: `sound`, `vibration`, `panel`, `tab_indicator` |
| `notification.sounds` | object | Legacy server-side sound config: `{info,success,warning,error,urgent} → {source, value, volume}` |

The current UI treats presentation channels/sounds as **per-device** (next
section) and hides the legacy `notification.channels`/`notification.sounds`
fields. They remain in the settings object for compatibility and migration.

### Per-device presentation (localStorage, not `/api/settings`)

| Key | Values |
|---|---|
| `presentation_enabled` | bool |
| `channels.sound`, `channels.vibration`, `channels.popup`, `channels.tab_indicator` | bool |
| `sounds.{info,success,warning,error,urgent}` | `{source, value, volume}` |
| `dnd_level` | `normal`, `dot_sound`, `silent` |
| `ignore_current_tab` | bool |
| `quiet_hours.start` / `quiet_hours.end` | `HH:MM` |
| `coalesce_window_ms` | number |

Storage keys:

- Desktop: `dinotty_notification_presentation_tauri_v1`
- Web: `dinotty_notification_presentation_web_v1`
- Migration marker: `<key>_migrated`

Device text overrides (font size/family, line height, letter spacing) live
under `dinotty_device_text_overrides_v1`.

These are per-device by design. To change them, use **Settings → Notifications**
(or Appearance for text overrides) in that UI. Do not claim the server API can
change them.

### Send a test notification

```bash
dinotty notify "Build finished" --title "CI" --type success
dinotty notify "Needs approval" --pane "$DINOTTY_PANE_ID" --type warning
```

The response is accepted JSON (`notif_id`/`pane_id`, `event_seq`, `revision`)
or `{"status":"suppressed","reason":...}` when a policy suppresses it. A pane
that no longer exists returns 404. Use this to verify notification settings
after changing them.

## Safety

- `settings get --reveal` prints SSH credentials. Do not paste it into chat,
  logs, commits, or reports. Prefer the redacted output.
- `settings set`/`patch` write the whole settings object. Use them only for
  explicit user requests; a wrong path fails rather than silently creating a
  key, but a wrong value type can still be accepted by the server.
- Do not change `auth_token`, `ip_whitelist`, or `remote_servers` on your own
  initiative; those affect access and connectivity.
- `active_workspace_id` is server-owned and preserved on PUT; do not try to set
  it with `settings set`.
- Settings apply to the server's in-memory state immediately and sync to
  connected UIs. Some changes (shell, MCP, logging) may only affect new panes
  or require a restart; do not promise live behavior without checking.

## Errors

| Code | Meaning |
|---|---|
| `PATH_NOT_FOUND` | Settings path or array index does not exist |
| `UNAUTHORIZED` / `FORBIDDEN` | Check the token |
| `NOT_FOUND` | `notify` target pane no longer exists |
| `REQUEST_FAILED` | Dinotty is not running or `--url` is wrong |
| `USAGE` | Invalid JSON patch, empty path, or bad `--type` |