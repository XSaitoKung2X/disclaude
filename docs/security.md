# Security model

## The local server

The daemon listens on `127.0.0.1` only (port 47821 or a free one).

- Every request must have a `Host` header of `127.0.0.1:<port>` or `localhost:<port>`. This blocks DNS rebinding.
- `/v1/*` is for the hook, the statusline and the CLI. It needs `Authorization: Bearer <token>`, refuses requests with an `Origin` header, accepts only `application/json` bodies up to 16 KB and validates them.
- The dashboard signs in with a one-time code from `disclaude dashboard`. The code is valid for 60 seconds and works once. It is exchanged for a cookie (HttpOnly, SameSite=Strict, only for `/api`).
- Changing settings, switching autostart and quitting from the dashboard also need a CSRF token in the `X-Disclaude-CSRF` header and an `Origin` that matches the `Host` of the same request exactly. Pages on other ports or sites cannot pass this, and the server sends no CORS headers. The autostart switch only takes `{"enabled": true|false}` and always points the login entry at the running binary, never at a path or command from the request.
- Responses carry a strict Content Security Policy, `X-Frame-Options: DENY` and `Cache-Control: no-store`.

## Files

The token and the state directory are readable only by you (0600 and 0700 on Linux and macOS, `%LOCALAPPDATA%` on Windows). Backups of `settings.json` are private too.

## The hook

`disclaude hook` sends its token only to a daemon that holds the instance lock. It waits at most 300 ms and always exits with 0, so it can never block or break Claude Code.

## Discord

On Linux and macOS a Discord socket is only used if it is owned by your user. Frames from Discord are limited to 1 MB.

## Plugins

External plugins run as you and are only started from `config.json`. Treat adding one like installing any program.

## Out of scope

Other programs running as your user can read your files, including the token. disclaude does not protect against them. See [SECURITY.md](../SECURITY.md) for how to report a problem.
