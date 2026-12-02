# Plugins

The Discord presence is a built-in plugin. External plugins are programs in any language that the daemon starts and talks to over stdin and stdout with [JSON-RPC 2.0](https://www.jsonrpc.org/specification), one JSON object per line.

A plugin runs with your user rights, like any program you start. The daemon only starts plugins listed in `config.json`.

## Register a plugin

```json
{
  "plugins": [
    {
      "name": "hello",
      "command": "node",
      "args": ["/path/to/hello-ts/index.ts"],
      "enabled": true,
      "config": { "greeting": "hi" }
    }
  ]
}
```

`config` is passed to the plugin unchanged. Plugins are started when the daemon starts, so restart it after adding one (`disclaude setup` or stop and start the service). A working example is in [`examples/plugins/hello-ts`](../examples/plugins/hello-ts).

## Protocol (version 1)

The environment variable `DISCLAUDE_PLUGIN_PROTOCOL` holds the protocol version.

### `initialize` (daemon → plugin, request)

The first message, always with `id` 1:

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":1,"daemonVersion":"0.1.0","name":"hello","config":{"greeting":"hi"}}}
```

Answer within 5 seconds with any result:

```json
{"jsonrpc":"2.0","id":1,"result":{}}
```

Right after that the plugin receives the current state as the three notifications below.

### Notifications (daemon → plugin)

`state.changed`: the overall activity changed.

```json
{"jsonrpc":"2.0","method":"state.changed","params":{"activity":"coding","previous":"thinking","activeSince":1764670000000}}
```

`session.updated`: a session started, changed or was removed.

```json
{"jsonrpc":"2.0","method":"session.updated","params":{"session":{"id":"1a2b3c4d","activity":"coding","startedAt":1764669000000,"lastActivity":1764670000000,"subagents":0,"model":"Opus 5.5"},"removed":false}}
```

Session IDs are shortened to 8 characters. A removed session only carries its `id`.

`metrics.updated`: tokens, model, limits or counts changed.

```json
{"jsonrpc":"2.0","method":"metrics.updated","params":{"tokensToday":{"input":1200,"output":5300,"cacheCreation":0,"cacheRead":800000,"total":806500},"model":"Opus 5.5","limits":null,"sessionCount":1,"workingCount":1}}
```

`shutdown`: the daemon stops. The plugin should exit within a second.

### Requests (plugin → daemon)

| Method | Result |
|---|---|
| `state.snapshot` | the full snapshot: `activity`, `activeSince`, `sessionCount`, `workingCount`, `sessions`, `tokensToday`, `model`, `limits` |
| `ping` | `{}` |

Other methods get the error `-32601`.

Timestamps are milliseconds since the Unix epoch. Activities use the keys listed in [configuration.md](configuration.md#presence).

### What plugins never get

No prompts, tool input or output or paths, because the daemon never has them. No session names: the daemon removes them from every snapshot before it is sent. Daemon warnings, which can contain the Claude Code config path, are removed before a snapshot is sent.

## Limits

- Messages from the daemon are queued (256). If a plugin does not read its input, new notifications are dropped. After 30 seconds without reading, the plugin is restarted.
- Lines longer than 64 KB from the plugin are ignored.
- Output on stderr goes to the daemon log, at most 20 lines per 10 seconds.
- A plugin that crashes or hangs is restarted up to 3 times with a growing delay. The count starts again after a minute of stable running. The Discord presence and other plugins keep running.

## Built-in plugins in Rust

Inside the daemon a plugin implements the `Plugin` trait in `src/plugin/mod.rs`. It gets a `PluginContext` with the snapshot stream, the config stream, the shutdown signal and a way to show warnings. `src/discord/presence.rs` is the reference.
