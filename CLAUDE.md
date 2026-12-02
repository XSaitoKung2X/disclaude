# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

disclaude shows Claude Code activity as Discord Rich Presence. It is one Rust crate (no workspace) with two binaries, `disclaude` and `disclaudew` (Windows GUI-subsystem launcher used by the Start menu entry and autostart), plus a TypeScript dashboard in `web/` that is embedded into the binary.

## Commands

```sh
npm --prefix web ci && npm --prefix web run build   # web/dist is embedded via rust-embed; without it the dashboard shows a hint
cargo build
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                          # unit + integration tests
cargo test --lib store::tests::resumed              # one unit test (path filter)
cargo test --test setup statusline_round_trip       # one integration test file + filter
cargo test --release --test perf -- --ignored --test-threads=1 --nocapture   # hook latency, 2 GB transcript start, RSS

npm --prefix web run lint        # biome
npm --prefix web run typecheck   # tsc
npm --prefix web test            # vitest
npm --prefix web run render:mascot   # regenerates assets/mascot/{svg,png,gif,avatar} from web/src/mascot.ts (deterministic)
```

If `~/.cargo` is read-only in your environment, set `CARGO_HOME=$HOME/.cache/cargo`.

Packages: `cargo deb --no-build --no-strip --target <t>` and `cargo generate-rpm --target <t>` use the metadata in `Cargo.toml`. Release builds for Linux are musl (`cross`), see `.github/workflows/release.yml`.

## Architecture

Data flow: Claude Code hooks → `disclaude hook` (short-lived process) → HTTP on 127.0.0.1 → daemon → snapshot → plugins (built-in Discord presence, external JSON-RPC plugins) and the dashboard.

- **Hook path (`src/cli/hook.rs`, `src/claude/hook.rs`)**: must stay fast and never fail. It reads stdin, keeps only a field whitelist (`filter_payload`), stamps `ts`, and POSTs to `/v1/events` with a 300 ms timeout. It always exits 0. It only sends the token when `instance::is_running` (the lock is held); otherwise it spawns a detached daemon (setsid / DETACHED_PROCESS) and returns. Integration hooks are declared in `integrations/claude-code-plugin/hooks/hooks.json` (all `async`).
- **Daemon (`src/daemon/mod.rs`)**: single instance via `File::try_lock` on `daemon.lock` (exit code 3 if already running). Holds `Shared`: the `Store`, config and snapshot as `tokio::sync::watch` channels, a `dirty` notify. Tasks: snapshot publisher, transcript watcher, config file watcher (hot reload, invalid file keeps old config + warning), HTTP server, plugins.
- **State machine (`src/core/session.rs`, `src/core/store.rs`)**: hook events arrive out of order and duplicated, so events are sorted by `(ts, rank)` and deduplicated. Activity is derived lazily at snapshot time from time-based rules (`StatesConfig`: interrupt grace, open-tool limit, idle, remove). Esc sends no hook, so interrupts come from the transcript marker `[Request interrupted by user` and `PostToolUseFailure.is_interrupt`. Ended session IDs are blocked only for events older than the end (sessions can be resumed with the same ID). Multiple sessions: highest `Activity::priority` wins.
- **Transcripts (`src/claude/transcript.rs`, `watcher.rs`)**: `<claude-config>/projects/<slug>/<session>.jsonl` plus `<session>/subagents/agent-*.jsonl`. Only files modified today are read at start, then incrementally by byte offset in bounded chunks (oversized lines skipped). Token usage is deduplicated per `message.id:requestId` with field-wise max. `transcript_path` from hooks is only accepted after canonicalizing under `projects/` with `.jsonl`.
- **HTTP (`src/server/`)**: every route checks `Host`. `/v1/*` = Bearer token, no `Origin`, JSON only, ≤16 KB. Dashboard: one-time code (`/auth?code=`) → HttpOnly SameSite=Strict cookie scoped to `/api`; writes need `X-Disclaude-CSRF` and `Origin` exactly equal to `http://<Host>`. `PUT /api/config` only accepts the `presence` and `states` sections (`EditableConfig`).
- **Plugins (`src/plugin/`)**: `Plugin` trait with a `PluginContext` (snapshot/config watch, shutdown, `set_warning`). The Discord presence (`src/discord/presence.rs`) is a built-in plugin; `pacer.rs` enforces first update immediately, then ≤1 per 15 s, clear after 60 s. External plugins: JSON-RPC 2.0 over stdio (`external.rs`, protocol in `docs/plugins.md`), bounded queue, restarts with backoff. Warnings are stripped from snapshots sent to plugins.
- **Setup (`src/setup/`)**: `claude_plugin.rs` drives the `claude` CLI; `statusline.rs` edits `<claude-config>/settings.json` (backup, stores the whole previous `statusLine`, restores only if still ours, preserves key order with `shift_remove`) and runs the previous statusline command for pass-through; `app_entry.rs` adds the app menu entry per OS (desktop entry + icon, `~/Applications/disclaude.app`, Start menu `.lnk`), all running `disclaude app`; `autostart.rs` is opt-in and only a login start running `disclaude start` (XDG autostart, LaunchAgent without KeepAlive, HKCU Run → `disclaudew.exe start`), never a service, and migrates the systemd unit of 0.1.0 away. `setup` asks once per question when stdin and stdout are a TTY and stores the answers in `state/setup.json`. `setup` writes the resolved Claude config dir into `config.json` because the app entry and autostart don't inherit `CLAUDE_CONFIG_DIR`.
- **App lifecycle**: disclaude is either running or closed. Quit (dashboard `POST /api/quit`, `disclaude quit`, `POST /v1/quit`) writes the marker `state/quit` and shuts down; `hook::deliver` then never spawns a daemon (also for `statusline`). `app`, `start`, `disclaudew start` and `setup` clear the marker; `disclaude daemon` ignores it.
- **Shared types**: `Snapshot` (`src/core/snapshot.rs`, camelCase JSON) is the contract for `/v1/status`, `/api/snapshot`, the CLI and plugins; `web/src/types.ts` mirrors it. `Config` (`src/core/config.rs`) uses `deny_unknown_fields` and `validate()` returns per-field errors; `web/src/validate.ts` mirrors those rules, so change both together.

## Rules that are easy to break

- Privacy: prompts, tool input/output, `cwd` and paths must never reach logs, files, the API, plugins or Discord. New hook or statusline fields go through the whitelists in `src/claude/hook.rs` / `src/claude/statusline.rs`. Session names (`src/core/names.rs`: `/rename` title, AI title, last `cwd` folder, Git branch, all cleaned) are the one exception: local snapshot only, never logged, stripped in `plugin::protocol::sanitized`, and in Discord only per `presence.sessionNames` (default `off`).
- Tests never touch the real user setup. Integration tests (`tests/common/mod.rs::TestEnv`) run the binary with env overrides: `DISCLAUDE_CONFIG_DIR`, `DISCLAUDE_STATE_DIR`, `CLAUDE_CONFIG_DIR`, `DISCLAUDE_DISCORD_IPC_DIR`, `DISCLAUDE_DISCORD_PIPE_PREFIX`, `DISCLAUDE_CLAUDE_BIN`, `DISCLAUDE_SYSTEMCTL`, `DISCLAUDE_PACKAGE_UNIT`, `DISCLAUDE_PACKAGE_DESKTOP`, `XDG_DATA_HOME`, `DISCLAUDE_ASSUME_TTY` (answers setup questions from stdin), plus timing knobs `DISCLAUDE_PRESENCE_*_MS` and `DISCLAUDE_PLUGIN_{INIT,HANG}_MS`. Keep new external effects injectable the same way. `packaging/ci/autostart-check.*` modify the real user setup and are for CI runners only.
- `setup`/`uninstall` must stay idempotent, and without `--statusline` `settings.json` must stay byte-identical.
- The mascot is original (`web/src/mascot.ts`); do not use the Claude logo, Anthropic brand colors or the official Claude Code mascot. PNG names are the Discord asset keys (`mascot-<activity lowercase>`, `status-*`).
- English for code, docs and commits, few comments, almost no emojis. README keeps the AI:W badge and the trademark disclaimer.
