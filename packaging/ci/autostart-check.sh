#!/bin/sh
# CI check for criterion 21 on Linux and macOS: setup installs autostart, the autostart command
# starts a daemon that reads the Claude config directory chosen at setup time, uninstall removes it.
# It changes the real user setup, so run it only on disposable CI runners.
set -eu
bin="$1"
work="$(mktemp -d)"
export CLAUDE_CONFIG_DIR="$work/custom claude"
mkdir -p "$CLAUDE_CONFIG_DIR/projects/-p"
case "$(uname -s)" in
  Linux)
    export DISCLAUDE_SYSTEMCTL=/bin/true
    export DISCLAUDE_PACKAGE_UNIT="$work/no-package-unit"
    ;;
esac

ts="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
printf '{"type":"assistant","requestId":"r","timestamp":"%s","message":{"id":"m","model":"claude-opus-5-5","usage":{"input_tokens":2,"output_tokens":3}}}\n' "$ts" \
  > "$CLAUDE_CONFIG_DIR/projects/-p/s.jsonl"

"$bin" setup --no-plugin

case "$(uname -s)" in
  Linux)
    unit="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/disclaude.service"
    systemd-analyze verify "$unit"
    command="$(sed -n 's/^ExecStart=//p' "$unit")"
    (env -u CLAUDE_CONFIG_DIR sh -c "exec $command" </dev/null >/dev/null 2>&1 &)
    ;;
  Darwin)
    plist="$HOME/Library/LaunchAgents/io.github.xsaitokung2x.disclaude.plist"
    plutil -lint "$plist"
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
[ -n "$ok" ] || { echo "the autostarted daemon did not read $CLAUDE_CONFIG_DIR"; "$bin" status || true; exit 1; }

"$bin" uninstall --keep-plugin
if "$bin" status >/dev/null 2>&1; then
  echo "the daemon still runs after uninstall"
  exit 1
fi
case "$(uname -s)" in
  Linux) [ ! -e "$unit" ] ;;
  Darwin) [ ! -e "$plist" ] ;;
esac
echo "autostart check passed"
