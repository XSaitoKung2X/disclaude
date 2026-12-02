<p align="center">
  <img src="assets/mascot/png/mascot-coding.png" width="128" alt="Dis, the disclaude mascot">
</p>

# disclaude

Shows what Claude Code is doing as Discord Rich Presence.

[![CI](https://github.com/XSaitoKung2X/disclaude/actions/workflows/ci.yml/badge.svg)](https://github.com/XSaitoKung2X/disclaude/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
<a href="https://0rwx.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://0rwx.com/static/AI-W-dark.svg"><img src="https://0rwx.com/static/AI-W-light.svg" alt="AI:W" height="20"></picture></a>

- **Live activity:** thinking, reading, writing code, running commands, researching, directing agents, using MCP tools, compacting, waiting for approval, waiting for your reply, idle.
- **Metrics:** number of sessions, tokens used today (input, output, cache write, cache read), model, and optionally your plan limits.
- **Local dashboard** with the same numbers and a settings editor.
- **Runs everywhere:** Linux (Ubuntu, Debian, Fedora, Arch and others), macOS and Windows. One small binary, no runtime needed.
- **Extensible:** the presence itself is a plugin, and external plugins in any language get events over JSON-RPC.
- **Private by default:** prompts, code, file paths and project names never leave your machine.

## Install

Linux and macOS:

```sh
curl -fsSL https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.ps1 | iex
```

Both scripts check the release checksums and install nothing if they do not match. Packages for Debian/Ubuntu (`.deb`), Fedora (`.rpm`) and Arch (`disclaude-bin` in the AUR) are listed in [docs/install.md](docs/install.md).

Then run:

```sh
disclaude setup              # Claude Code plugin, autostart, starts the daemon
disclaude setup --statusline # optional: also read plan limits and context usage
```

`setup` installs the Claude Code plugin with the `claude` CLI. Without it, run `/plugin marketplace add XSaitoKung2X/disclaude` and `/plugin install disclaude@disclaude` inside Claude Code.

Discord needs an application ID once. [docs/discord.md](docs/discord.md) shows how to create it in two minutes and where to put it.

## Commands

| Command | What it does |
|---|---|
| `disclaude setup` | Installs the Claude Code plugin and autostart, starts the daemon. `--statusline`, `--no-autostart`, `--no-plugin` |
| `disclaude uninstall` | Stops the daemon, removes autostart and the plugin, restores your old statusline |
| `disclaude status` | Shows what the daemon sees right now (`--json` for the raw snapshot) |
| `disclaude dashboard` | Opens the local dashboard (`--print` prints the one-time link) |
| `disclaude doctor` | Checks the installation and explains problems |
| `disclaude daemon` | Runs the daemon in the foreground |
| `disclaude schema` | Prints the JSON schema of `config.json` |

`disclaude hook` and `disclaude statusline` are called by Claude Code, not by you.

## How it works

Claude Code runs `disclaude hook` for its hook events (session start, prompt, tool use, permission requests, stop and more). The hook keeps only a short list of fields, such as the event name, session ID and tool name, and sends them to a small daemon on `127.0.0.1`. The daemon also reads the token usage from the Claude Code transcripts of today. From both it derives the activity of every session and shows the most important one in Discord.

```
Claude Code ──hooks──▶ disclaude hook ──127.0.0.1 + token──▶ disclaude daemon ──IPC──▶ Discord
transcripts (today) ───────────────────── token usage ──────▶       │
                                                                    └──▶ dashboard, plugins
```

More: [states and timing](docs/configuration.md#states), [privacy](docs/privacy.md), [security](docs/security.md).

## Documentation

- [Installation per OS and distribution](docs/install.md)
- [Discord setup, Flatpak, Snap and the browser](docs/discord.md)
- [Configuration](docs/configuration.md)
- [Statusline and plan limits](docs/statusline.md)
- [Plugins](docs/plugins.md)
- [Privacy](docs/privacy.md) and [security](docs/security.md)
- [Contributing](CONTRIBUTING.md)

## Built with AI

<a href="https://0rwx.com"><picture><source media="(prefers-color-scheme: dark)" srcset="https://0rwx.com/static/AI-W-dark.svg"><img src="https://0rwx.com/static/AI-W-light.svg" alt="AI:W" height="48"></picture></a>

The code in this repository is written with AI. A human reads and checks it.

## Trademarks

Not affiliated with Anthropic or Discord. Claude and Claude Code are trademarks of Anthropic. Discord is a trademark of Discord Inc. The mascot "Dis" is an original character of this project.

## License

[MIT](LICENSE)
