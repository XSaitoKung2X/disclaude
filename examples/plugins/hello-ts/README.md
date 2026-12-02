# hello-ts

A minimal external disclaude plugin in TypeScript. It logs activity changes and token totals to stderr, which the daemon writes to its log.

Requires Node.js 22.18 or newer (runs TypeScript without a build step).

Add it to `config.json` and restart the daemon:

```json
{
  "plugins": [
    {
      "name": "hello",
      "command": "node",
      "args": ["/path/to/disclaude/examples/plugins/hello-ts/index.ts"],
      "config": { "greeting": "hi" }
    }
  ]
}
```

See [docs/plugins.md](../../../docs/plugins.md) for the protocol.
