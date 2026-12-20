# Inline Images (iTerm2 Protocol)

Dinotty terminals implement the iTerm2 Inline Image Protocol (IIP, OSC 1337), so images can be displayed directly in the terminal. This works with tools such as `chafa`, `viu`, `timg`, and any program that emits OSC 1337 sequences.

## Support Matrix

| Item | Status |
|------|--------|
| Protocol | iTerm2 IIP (OSC 1337) |
| Image formats | PNG / JPEG / GIF (static frame only, no animation) |
| SIXEL | Disabled |
| Per-image limits | Payload <= 20,000,000 bytes, pixels <= 16,777,216 (about 4096x4096) |
| Image cache | 128 MB per terminal; evicted images show a placeholder pattern |
| Size queries | Responds to CSI 14 t / 16 t / 18 t |

## Environment Variables

Dinotty injects these variables when launching each terminal:

| Variable | Value | Description |
|----------|-------|-------------|
| `TERM` | `xterm-256color` | Terminal type |
| `COLORTERM` | `truecolor` | 24-bit color |
| `TERM_PROGRAM` | `dinotty` | Dinotty terminal identifier |
| `TERM_PROGRAM_VERSION` | Current Dinotty version | |
| `DINOTTY_IMAGE_PROTOCOL` | `iterm2` | Dinotty capability signal |
| `LC_TERMINAL` | `iTerm2` | Standard detection variable; tools that know iTerm2 enable inline images automatically |

## Usage

Tools such as `chafa` and `viu` detect the iTerm2 protocol automatically through `LC_TERMINAL`. You can also pick the protocol explicitly:

```sh
viu --protocol iterm image.png
timg -p iterm2 image.png
```

Some tools only check `TERM_PROGRAM=iTerm.app`, `ITERM_SESSION_ID`, or answer to a terminal version query (CSI `> q`). Those tools need the iTerm2 protocol selected explicitly or through their own configuration.

You can also verify support by emitting an OSC 1337 sequence directly:

```sh
printf '\033]1337;File=inline=1;width=auto:%s\a' "$(base64 < image.png | tr -d '\n')"
```

::: tip tmux / SSH
- Inside tmux (3.3+) passthrough must be allowed, e.g. `set -g allow-passthrough on`, and the program must wrap image sequences for passthrough.
- Terminal environment variables are not forwarded by default over SSH; set `LC_TERMINAL=iTerm2` in the remote shell configuration or pass the protocol flag to the tool.
:::

## Limitations

- Images are drawn over terminal cells and do not enter the text stream: search, copy, and AI screen reading cannot see image content.
- After reconnecting, refreshing the page, or a session snapshot replay, the server replays text cells only, so existing images disappear and must be redrawn.
- Animated GIFs and SIXEL are not supported.
- There is currently no toggle; inline images are enabled for every terminal.

## Next Steps

- [Tabs & Panes](tabs-and-panes) - terminal pane layout and operations
- [SSH & SFTP](ssh-sftp) - remote sessions
- [Multi-device Sync & Mission Control](multi-device-sync) - server-side virtual terminal and session recovery