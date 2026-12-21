# 内联图片（iTerm2 协议）

Dinotty 终端内置 iTerm2 内联图片协议（iTerm Inline Image Protocol，OSC 1337），可以在终端里直接显示图片。适用于 `chafa`、`viu`、`timg` 以及任何输出 OSC 1337 序列的程序。

## 支持范围

| 项目 | 状态 |
|------|------|
| 协议 | iTerm2 IIP（OSC 1337） |
| 图片格式 | PNG / JPEG / GIF（仅静态图，不播放动画） |
| SIXEL | 未启用 |
| 单张图片限制 | 载荷不超过 20,000,000 字节，像素不超过 16,777,216（约 4096×4096） |
| 图片缓存 | 每个终端 128 MB，超出后按先进先出回收旧图并显示占位图案 |
| 尺寸查询 | 响应 CSI 14 t / 16 t / 18 t |

## 环境变量

Dinotty 启动每个终端时会自动注入以下环境变量：

| 变量 | 值 | 说明 |
|------|----|------|
| `TERM` | `xterm-256color` | 终端类型 |
| `COLORTERM` | `truecolor` | 24 位真彩色 |
| `TERM_PROGRAM` | `dinotty` | Dinotty 终端标识 |
| `TERM_PROGRAM_VERSION` | 当前 Dinotty 版本 | |
| `DINOTTY_IMAGE_PROTOCOL` | `iterm2` | Dinotty 自定义能力声明 |
| `LC_TERMINAL` | `iTerm2` | 兼容标准探测：认识 iTerm2 的工具会据此启用内联图片 |

## 使用方法

`chafa`、`viu` 等工具会通过 `LC_TERMINAL` 自动识别 iTerm2 图片协议；也可以显式指定协议：

```sh
viu --protocol iterm image.png
timg -p iterm2 image.png
```

部分工具只认 `TERM_PROGRAM=iTerm.app`、`ITERM_SESSION_ID` 或终端版本查询（CSI `> q`），这些工具需要手动指定 iTerm2 协议，或通过自身配置启用。

也可以直接输出 OSC 1337 序列验证：

```sh
printf '\033]1337;File=inline=1;width=auto:%s\a' "$(base64 < image.png | tr -d '\n')"
```

::: tip tmux / SSH
- 在 tmux（3.3+）里需要放行透传，例如 `set -g allow-passthrough on`，并且内部程序需要以透传方式发送图片序列。
- 通过 SSH 登录远程主机时，终端环境变量默认不会转发到远端；可在远端 shell 配置里设置 `LC_TERMINAL=iTerm2`，或使用工具参数指定协议。
:::

## 限制

- 图片绘制在终端单元格之上，不进入文本流：无法通过搜索、复制或 AI 屏幕读取获取图片内容。
- 断开重连、刷新页面或触发会话快照回放时，服务端只回放文本单元格，已有图片会消失，需要重新执行显示命令。
- 不播放 GIF 动画，也不支持 SIXEL 协议。
- 当前没有开关，所有终端默认启用。

## 下一步

- [Tab 与分屏管理](tabs-and-panes) - 终端 pane 的布局与操作
- [SSH 远程与 SFTP](ssh-sftp) - 远程会话
- [多端同步与 Mission Control](multi-device-sync) - 服务端虚拟终端与会话恢复