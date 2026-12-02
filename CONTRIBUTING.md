# Contributing

Thanks for helping. Issues and pull requests are welcome.

## Setup

You need Rust (stable, edition 2024) and Node.js 22.18 or newer.

```sh
npm --prefix web ci
npm --prefix web run build     # the dashboard is embedded into the binary
cargo build
```

Without `web/dist` the binary still builds and the dashboard shows a hint instead.

## Checks

Run these before you open a pull request. CI runs them on Linux, macOS and Windows.

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
npm --prefix web run lint
npm --prefix web run typecheck
npm --prefix web test
npm --prefix web run build
```

Performance checks (hook latency, start with large transcripts) run separately:

```sh
cargo test --release --test perf -- --ignored --test-threads=1 --nocapture
```

## Layout

| Path | Contents |
|---|---|
| `src/core/` | paths, config, events, session state machine, token usage, snapshot |
| `src/claude/` | hook and statusline field whitelists, transcript parser and watcher |
| `src/daemon/` | daemon start, single instance lock, config reload |
| `src/server/` | local HTTP server, authentication, embedded dashboard |
| `src/discord/` | Discord IPC client, socket discovery, presence plugin |
| `src/plugin/` | `Plugin` trait and the JSON-RPC host for external plugins |
| `src/setup/` | `setup` and `uninstall`: Claude Code plugin, statusline, app menu entry, autostart |
| `src/cli/` | the commands |
| `web/` | dashboard (TypeScript, Vite, Biome, Vitest) and the mascot renderer |
| `integrations/claude-code-plugin/` | the Claude Code plugin with `hooks.json` |
| `packaging/` | install scripts, Linux desktop entry, AUR files, CI helpers |
| `tests/` | integration tests with a fake Discord server and a mocked `claude` CLI |

## Tests never touch your real setup

Integration tests run the binary with temporary directories. These variables exist for that and are not meant for users:

| Variable | Effect |
|---|---|
| `DISCLAUDE_CONFIG_DIR`, `DISCLAUDE_STATE_DIR`, `CLAUDE_CONFIG_DIR` | config, state and Claude Code directories |
| `DISCLAUDE_DISCORD_IPC_DIR`, `DISCLAUDE_DISCORD_PIPE_PREFIX` | where to look for Discord |
| `DISCLAUDE_CLAUDE_BIN` | the `claude` CLI used by setup and doctor |
| `DISCLAUDE_SYSTEMCTL`, `DISCLAUDE_PACKAGE_UNIT` | `systemctl` and the packaged unit path used by setup on Linux |
| `DISCLAUDE_PRESENCE_MIN_INTERVAL_MS`, `DISCLAUDE_PRESENCE_CLEAR_GRACE_MS`, `DISCLAUDE_PRESENCE_HEARTBEAT_MS` | presence timing |
| `DISCLAUDE_PLUGIN_INIT_MS`, `DISCLAUDE_PLUGIN_HANG_MS` | plugin timeouts |

The `packaging/ci/autostart-check.*` scripts change the real user setup and are meant for CI runners only.

## The mascot

Dis is drawn in code in `web/src/mascot.ts`. `npm --prefix web run render:mascot` writes the SVG and PNG files in `assets/mascot/`. Do not use the Claude logo, Anthropic's brand colors as a brand look, or the official Claude Code mascot.

## Style

- English for code, comments, docs and commit messages.
- Few comments: explain why, not what.
- Keep the privacy promise: no prompts, tool data, paths or project names in logs, files, the API, plugins or Discord.
