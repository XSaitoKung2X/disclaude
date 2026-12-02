# Privacy

disclaude runs only on your computer. It has no server, no telemetry and no account.

## What the daemon receives

From the Claude Code hooks, only these fields: event name, time, disclaude version, Claude Code config path, session ID, transcript path, tool name, tool call ID, notification type, subagent ID and type, prompt ID, and whether a tool call was interrupted.

Prompts, tool input and output, messages and the working directory are dropped by `disclaude hook` before anything is sent.

From the transcripts of today, only the token counts, the model and the time of each assistant message, and whether a turn was interrupted. The text of the conversation is not kept.

With the statusline integration, only the fields listed in [statusline.md](statusline.md#what-is-forwarded).

## What is stored

- Nothing about your sessions is written to disk. Sessions and token counts live in memory and are gone when the daemon stops.
- The transcript path stays in memory only and never appears in logs, files, the dashboard API, plugins or Discord.
- The state directory holds the daemon's port and PID, a random access token, logs without content, and, with the statusline integration, your previous `statusLine` value.

## What Discord sees

The activity, the number of sessions, tokens today, the model and, if you enable it, your plan limits. No project names, file names or paths. Discord shows this to people who can see your profile, so turn off what you do not want to share in the settings.

## What plugins see

The same as Discord, without warnings. See [plugins.md](plugins.md#what-plugins-never-get).
