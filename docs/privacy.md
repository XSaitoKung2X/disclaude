# Privacy

disclaude runs only on your computer. It has no server, no telemetry and no account.

## What the daemon receives

From the Claude Code hooks, only these fields: event name, time, disclaude version, Claude Code config path, session ID, transcript path, tool name, tool call ID, notification type, subagent ID and type, prompt ID, and whether a tool call was interrupted.

Prompts, tool input and output, messages and the working directory are dropped by `disclaude hook` before anything is sent.

From the transcripts of today, only the token counts, the model and the time of each assistant message, whether a turn was interrupted, and the names of a session: the title you set with `/rename`, the title Claude Code generates, the last folder of the working directory (never your home folder) and the Git branch. The text of the conversation is not kept, and the full working directory is dropped right after its last folder is taken.

With the statusline integration, only the fields listed in [statusline.md](statusline.md#what-is-forwarded).

## What is stored

- Nothing about your sessions is written to disk. Sessions and token counts live in memory and are gone when the daemon stops.
- The transcript path stays in memory only and never appears in logs, files, the dashboard API, plugins or Discord.
- Session names stay in memory and are never logged. The dashboard and `disclaude status --json` show them, because they only run on your computer.
- The state directory holds the daemon's port and PID, a random access token, logs without content, and, with the statusline integration, your previous `statusLine` value.

## What Discord sees

The activity, the number of sessions, tokens today, the model and, if you enable it, your plan limits. No file names or paths. Session names only if you turn on "Show session names in Discord" (`presence.sessionNames`); it is off unless you say yes. Discord shows this to people who can see your profile, so turn off what you do not want to share in the settings.

## What plugins see

The same as Discord, without warnings and without session names, whatever the Discord setting is. See [plugins.md](plugins.md#what-plugins-never-get).
