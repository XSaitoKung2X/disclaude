# Statusline and plan limits

Claude Code passes the model, the context usage and, on Pro and Max plans, the 5-hour and 7-day limits only to the statusline command. To show them in the dashboard and optionally in Discord, disclaude can become your statusline:

```sh
disclaude setup --statusline
```

## What setup changes

- It sets `statusLine` in `settings.json` of your Claude Code configuration (`~/.claude/settings.json`, or the one in `CLAUDE_CONFIG_DIR`) to `"<path of disclaude> statusline"`.
- Before that it saves a copy of the file next to it (`settings.json.disclaude-backup-<time>`, at most three, readable only by you), and the complete old `statusLine` value in the state directory.
- All other keys and their order stay. The file is rewritten with an indentation of two spaces.
- If `settings.json` is not valid JSON, setup changes nothing and stops.
- Running setup again changes nothing. If the statusline points to a disclaude binary that no longer exists, setup points it to the current one.

Without `--statusline`, setup never touches `settings.json`.

## Your old statusline keeps working

`disclaude statusline` hands the same input to your previous statusline command and prints its output unchanged. It runs the command the way Claude Code does: with `sh -c` on Linux and macOS, and with Git Bash on Windows (`CLAUDE_CODE_GIT_BASH_PATH`, otherwise the Git installation; without Git Bash it falls back to `cmd /C`). If the old command takes longer than two seconds or fails, disclaude prints its own line instead.

Without a previous statusline, disclaude prints a short line: `Writing code · Opus 5.5 · ctx 41%`.

A previous command that runs disclaude itself is never started, so there is no loop.

## What is forwarded

Only the session ID, the model ID and name, the session cost, the context usage in percent and the plan limits (used percentage and reset time). Never the working directory, workspace, transcript path or anything else from the input.

## Settings that win over yours

A `statusLine` in a project's `.claude/settings.json` or `.claude/settings.local.json`, or in managed settings, wins over your user settings. Then disclaude gets no data in those projects. `setup` and `doctor` warn about such files (for the current directory), and `doctor` also warns when a session has been working for ten minutes without statusline data.

## Undo

```sh
disclaude uninstall
```

restores the complete old value, including `padding` and other fields, or removes the key if there was none. If you changed `statusLine` yourself after setup, it is left alone and you get a warning. The backups stay next to `settings.json`.

## In Discord

Set `presence.showRateLimits` to `true` to add "5h limit 40% · 7d limit 12%" to the rotating second line. Without plan limits in the data (API key or free plan), nothing is shown.
