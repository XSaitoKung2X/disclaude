<p align="center">
  <img src="assets/mascot/png/mascot-coding.png" width="128" alt="Dis, the disclaude mascot">
</p>

# disclaude

Shows what Claude Code is doing as Discord Rich Presence.

[![CI](https://github.com/XSaitoKung2X/disclaude/actions/workflows/ci.yml/badge.svg)](https://github.com/XSaitoKung2X/disclaude/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![AI:W](https://img.shields.io/badge/AI%3AW-read%2Fwrite-7c3aed)](https://0rwx.com)

- **Live activity:** thinking, reading, writing code, running commands, researching, directing agents, using MCP tools, compacting, waiting for approval, waiting for your reply, idle.
- **Metrics:** number of sessions, tokens used today (input, output, cache write, cache read), model, and optionally your plan limits.
- **Local dashboard** with the same numbers and a settings editor.
- **Runs everywhere:** Linux (Ubuntu, Debian, Fedora, Arch and others), macOS and Windows. One small binary, no runtime needed.
- **Extensible:** the presence itself is a plugin, and external plugins in any language get events over JSON-RPC.
- **Private by default:** prompts, code and file paths never leave your machine. Session names (your `/rename` title or the project folder) reach Discord only if you turn them on.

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
disclaude setup              # Claude Code plugin, app menu entry, starts disclaude
disclaude setup --statusline # optional: also read plan limits and context usage
```

`setup` asks whether disclaude should start at login and whether Discord may show session names. Both are off unless you say yes, and both can be switched in the dashboard later.

After that you use disclaude like an app: open it from your app menu (Start menu on Windows, `~/Applications` on macOS). That starts it and opens the dashboard. **Quit disclaude** in the dashboard closes it, and it stays closed until you open it again. Without activity for 10 minutes Discord shows you as idle.

`setup` installs the Claude Code plugin with the `claude` CLI. Without it, run `/plugin marketplace add XSaitoKung2X/disclaude` and `/plugin install disclaude@disclaude` inside Claude Code.

Discord needs an application ID once. [docs/discord.md](docs/discord.md) shows how to create it in two minutes and where to put it.

## Commands

| Command | What it does |
|---|---|
| `disclaude setup` | Installs the Claude Code plugin and the app menu entry, starts disclaude. `--statusline`, `--autostart`/`--no-autostart`, `--session-names`/`--no-session-names`, `--no-plugin` |
| `disclaude uninstall` | Closes disclaude, removes the app menu entry, autostart and the plugin, restores your old statusline |
| `disclaude status` | Shows what the daemon sees right now (`--json` for the raw snapshot) |
| `disclaude dashboard` | Opens the local dashboard (`--print` prints the one-time link) |
| `disclaude doctor` | Checks the installation and explains problems |
| `disclaude app`, `start`, `quit` | What the app menu entry, the login start and the Quit button do |
| `disclaude autostart on\|off\|status` | Same as the switch in the dashboard |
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

[![AI:W](https://img.shields.io/badge/AI%3AW-read%2Fwrite-7c3aed)](https://0rwx.com)

The code in this repository is written with AI. A human reads and checks it.

## Trademarks

Not affiliated with Anthropic or Discord. Claude and Claude Code are trademarks of Anthropic. Discord is a trademark of Discord Inc. The mascot "Dis" is an original character of this project.

## License

[MIT](LICENSE)
