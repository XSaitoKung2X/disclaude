# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - unreleased

### Added

- Daemon that derives the activity of every Claude Code session from hooks and transcripts, with tokens of today, model and session count.
- Discord Rich Presence with mascot images, rotating details, throttling and reconnect. Linux (native, Flatpak, Snap, and clients with their own Rich Presence socket such as Vesktop, Equibop and Legcord), macOS and Windows.
- Opaque mascot avatar for the icon of the Discord application.
- Animated mascot GIFs with the motion of the dashboard, used in Discord with `presence.animated`.
- Claude Code plugin with asynchronous hooks that forward only a whitelist of fields.
- Local dashboard with sessions, metrics, plan limits and a settings editor, opened with a one-time link.
- Optional statusline integration for plan limits and context usage, with backup and exact restore of the previous statusline.
- `setup`, `uninstall`, `doctor`, `status` and `dashboard` commands.
- App menu entry on Linux, macOS and Windows that starts disclaude and opens the dashboard; Quit in the dashboard closes it until it is opened again.
- Optional start at login (XDG autostart, LaunchAgent, Windows Run key), asked once by `setup` and switchable in the dashboard. No background service.
- External plugins over JSON-RPC on stdin and stdout, with a TypeScript example.
- Session names from `/rename`, the generated title, the project folder and the Git branch in the dashboard; in Discord only when turned on (`presence.sessionNames`, asked once by `setup`).
- Install scripts with checksum verification, `.deb` and `.rpm` packages and an AUR package.
