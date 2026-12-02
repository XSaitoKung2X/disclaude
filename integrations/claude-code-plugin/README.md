# disclaude Claude Code plugin

Registers asynchronous hooks that call `disclaude hook`. The hook forwards a small whitelist of fields (event name, session ID, tool name, IDs) to the local disclaude daemon. Prompts, tool inputs and outputs, and working directories are never forwarded.

Requires the `disclaude` binary on your `PATH`. See the [main README](../../README.md).

Install it from Claude Code:

```
/plugin marketplace add XSaitoKung2X/disclaude
/plugin install disclaude@disclaude
```

`disclaude setup` does the same through the `claude` CLI.
