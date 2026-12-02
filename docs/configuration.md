# Configuration

All settings live in one file, `config.json`. A missing file means defaults. The daemon reloads it within two seconds after you save it, also when you edit it by hand. If the file is invalid, the daemon keeps the last valid settings and shows the error in `disclaude doctor` and the dashboard.

| Platform | `config.json` | State (daemon info, token, logs) |
|---|---|---|
| Linux | `~/.config/disclaude/` | `~/.local/state/disclaude/` |
| macOS | `~/Library/Application Support/disclaude/` | `~/Library/Application Support/disclaude/` |
| Windows | `%APPDATA%\disclaude\` | `%LOCALAPPDATA%\disclaude\` |

`disclaude schema` prints the JSON schema, so editors can validate the file:

```json
{ "$schema": "./config.schema.json" }
```

The dashboard (`disclaude dashboard`, Settings) edits the `presence` and `states` sections. Everything else, such as plugins, paths, the port and the Discord ID, can only be changed in the file.

## Example

```json
{
  "discord": { "clientId": "123456789012345678" },
  "presence": {
    "rotationSecs": 30,
    "showRateLimits": true,
    "labels": { "coding": "Hacking away" },
    "images": { "idle": "https://example.com/sleepy.gif" }
  },
  "states": {
    "toolMap": { "mcp__github__*": "researching" },
    "idleAfterSecs": 900
  }
}
```

## Reference

### `discord`

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Turn the Discord presence off without uninstalling |
| `clientId` | none | Your Discord application ID, see [discord.md](discord.md) |

### `presence`

| Key | Default | Meaning |
|---|---|---|
| `name` | none | Name to show instead of the application name (2 to 32 characters, Discord may ignore it) |
| `rotationSecs` | `20` | How often the second line changes, 5 to 3600 |
| `showSessions` | `true` | Show "2 sessions · 1 working" |
| `showTokens` | `true` | Show "1.2M tokens today" |
| `showModel` | `true` | Show the model, for example "Opus 5.5" |
| `showRateLimits` | `false` | Show "5h limit 40% · 7d limit 12%", needs the [statusline](statusline.md) |
| `sessionNames` | `"off"` | Names of your sessions in Discord: `off`, `title` (only titles you set with `/rename`), `title+project` (the title, otherwise the project folder), `all` (also the title Claude Code generates and the Git branch). The dashboard switch sets `title+project`. Names are cleaned and cut at 32 characters |
| `animated` | `false` | Use the animated GIFs from `assets/mascot/gif` in this repository (loaded from `raw.githubusercontent.com`) instead of the uploaded images. Whether Discord plays them depends on Discord, see [discord.md](discord.md#animated-mascot). Entries in `images` still win |
| `labels` | | Text per activity, 2 to 64 characters |
| `images` | | Image per activity: an asset key (`a-z`, `0-9`, `-`, `_`, up to 32) or an `https://` URL |

Activity keys: `thinking`, `reading`, `coding`, `running`, `researching`, `delegating`, `usingTools`, `compacting`, `waitingApproval`, `waitingReply`, `idle`. The default image of each is `mascot-<key in lower case>`, for example `mascot-waitingapproval`.

### `states`

| Key | Default | Meaning |
|---|---|---|
| `toolMap` | see below | Tool name to activity. A name ending in `*` matches by prefix, the longest prefix wins. Unknown tools count as `thinking` |
| `interruptGraceSecs` | `90` | Without any event for this long, a working session counts as waiting for your reply |
| `openToolLimitSecs` | `600` | A tool call still counts as running for at most this long without new output |
| `idleAfterSecs` | `600` | A quiet session becomes idle |
| `removeAfterSecs` | `1800` | A quiet session is forgotten. Must be greater than `idleAfterSecs` |

Default tool map: `Read`, `Grep`, `Glob`, `LS`, `NotebookRead` → reading. `Edit`, `MultiEdit`, `Write`, `NotebookEdit` → coding. `Bash`, `BashOutput`, `KillShell`, `PowerShell` → running. `WebFetch`, `WebSearch` → researching. `Task`, `Agent` → delegating. `mcp__*` → usingTools.

### `claude`

| Key | Default | Meaning |
|---|---|---|
| `configDir` | `CLAUDE_CONFIG_DIR` or `~/.claude` | Which Claude Code configuration the daemon reads. `disclaude setup` writes it |

### `server`

| Key | Default | Meaning |
|---|---|---|
| `port` | `47821` | Port on `127.0.0.1`. If it is taken, the daemon picks a free one and writes it to its state directory |

### `plugins`

External plugins, see [plugins.md](plugins.md).

## States

| Activity | When |
|---|---|
| Thinking | after your prompt, between tools, while a tool without a mapping runs |
| Reading code, Writing code, Running commands, Researching, Using tools | while a tool of that kind runs |
| Directing agents | while subagents run |
| Compacting context | between `PreCompact` and the next event |
| Waiting for approval | Claude Code asks for permission |
| Waiting for reply | the turn ended, or Claude Code waits for input |
| Idle | nothing happened for `idleAfterSecs` |

Known limits:

- Pressing Esc does not send a hook event. disclaude notices the interruption in the transcript right away when Claude Code writes the interrupt marker, otherwise after `interruptGraceSecs`.
- Thinking for longer than `interruptGraceSecs` without any tool call or transcript write briefly shows "Waiting for reply".
- A session whose terminal was closed without `/exit` becomes idle and is forgotten after the timeouts above.

## Environment variables

| Variable | Meaning |
|---|---|
| `CLAUDE_CONFIG_DIR` | Claude Code's own variable. `disclaude setup` stores its value in `claude.configDir` |
| `DISCLAUDE_CONFIG_DIR` | Use another directory for `config.json` |
| `DISCLAUDE_STATE_DIR` | Use another state directory |
| `DISCLAUDE_LOG` | Log filter, for example `debug` or `disclaude=trace`. The daemon logs to `daemon.log` in the state directory, or to the terminal when run with `disclaude daemon` |
| `DISCLAUDE_CLAUDE_BIN` | Path of the `claude` CLI that `setup` and `doctor` use |
