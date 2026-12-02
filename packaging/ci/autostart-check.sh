#!/bin/sh
# CI check on Linux and macOS: setup --autostart writes a login entry and an app entry, the login start
# undoes a quit and starts a daemon that reads the Claude config directory chosen at setup time,
# uninstall removes everything. It changes the real user setup, so run it only on disposable CI runners.
set -eu
bin="$1"
work="$(mktemp -d)"
export CLAUDE_CONFIG_DIR="$work/custom claude"
mkdir -p "$CLAUDE_CONFIG_DIR/projects/-p"

ts="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
printf '{"type":"assistant","requestId":"r","timestamp":"%s","message":{"id":"m","model":"claude-opus-5-5","usage":{"input_tokens":2,"output_tokens":3}}}\n' "$ts" \
  > "$CLAUDE_CONFIG_DIR/projects/-p/s.jsonl"

"$bin" setup --no-plugin --autostart
"$bin" quit

case "$(uname -s)" in
  Linux)
    entry="${XDG_CONFIG_HOME:-$HOME/.config}/autostart/disclaude.desktop"
    app="${XDG_DATA_HOME:-$HOME/.local/share}/applications/disclaude.desktop"
    if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$entry" "$app"; fi
    command="$(sed -n 's/^Exec=//p' "$entry" | sed 's/\\\\/\\/g')"
    (env -u CLAUDE_CONFIG_DIR sh -c "exec $command" </dev/null >/dev/null 2>&1 &)
    ;;
  Darwin)
    entry="$HOME/Library/LaunchAgents/io.github.xsaitokung2x.disclaude.plist"
    app="$HOME/Applications/disclaude.app"
    plutil -lint "$entry" "$app/Contents/Info.plist"
    first="$(/usr/libexec/PlistBuddy -c 'Print :ProgramArguments:0' "$entry")"
    second="$(/usr/libexec/PlistBuddy -c 'Print :ProgramArguments:1' "$entry")"
    (env -u CLAUDE_CONFIG_DIR "$first" "$second" </dev/null >/dev/null 2>&1 &)
    ;;
esac

ok=""
for _ in $(seq 1 50); do
  if env -u CLAUDE_CONFIG_DIR "$bin" status --json 2>/dev/null | grep -q '"total": 5'; then
    ok=1
    break
  fi
  sleep 0.2
done
[ -n "$ok" ] || { echo "the login start did not run a daemon that reads $CLAUDE_CONFIG_DIR"; "$bin" status || true; exit 1; }

"$bin" uninstall --keep-plugin
if "$bin" status >/dev/null 2>&1; then
  echo "the daemon still runs after uninstall"
  exit 1
fi
[ ! -e "$entry" ] && [ ! -e "$app" ]
echo "autostart check passed"
