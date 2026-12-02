#!/bin/sh
# Installs the disclaude binary from a GitHub release after checking SHA256SUMS.
#   curl -fsSL https://raw.githubusercontent.com/XSaitoKung2X/disclaude/main/packaging/install.sh | sh
# Environment:
#   DISCLAUDE_VERSION      release tag such as v0.1.0 (default: latest)
#   DISCLAUDE_INSTALL_DIR  target directory (default: ~/.local/bin)
#   DISCLAUDE_RELEASE_URL  base URL of the releases (default: GitHub)
set -eu

repo_url="${DISCLAUDE_RELEASE_URL:-https://github.com/XSaitoKung2X/disclaude/releases}"
version="${DISCLAUDE_VERSION:-latest}"
install_dir="${DISCLAUDE_INSTALL_DIR:-$HOME/.local/bin}"

fail() {
  echo "disclaude install: $*" >&2
  exit 1
}

case "$(uname -s)" in
  Linux) os=unknown-linux-musl ;;
  Darwin) os=apple-darwin ;;
  *) fail "unsupported system $(uname -s). On Windows use install.ps1." ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) fail "unsupported CPU $(uname -m)" ;;
esac
asset="disclaude-$arch-$os.tar.gz"

if [ "$version" = latest ]; then
  base="$repo_url/latest/download"
else
  base="$repo_url/download/$version"
fi

download() {
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL --proto '=https,file' -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$2" "$1"
  else
    fail "curl or wget is required"
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | cut -d' ' -f1
  else
    fail "sha256sum or shasum is required"
  fi
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM

echo "Downloading $asset ($version)"
download "$base/$asset" "$tmp/$asset" || fail "cannot download $base/$asset"
download "$base/SHA256SUMS" "$tmp/SHA256SUMS" || fail "cannot download $base/SHA256SUMS"

expected="$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1 }' "$tmp/SHA256SUMS")"
[ -n "$expected" ] || fail "SHA256SUMS has no entry for $asset"
actual="$(sha256 "$tmp/$asset")"
[ "$expected" = "$actual" ] || fail "checksum mismatch for $asset, nothing was installed"

mkdir -p "$tmp/extract"
tar -xzf "$tmp/$asset" -C "$tmp/extract"
[ -f "$tmp/extract/disclaude" ] || fail "the archive does not contain disclaude"

mkdir -p "$install_dir"
cp "$tmp/extract/disclaude" "$install_dir/.disclaude.new"
chmod 755 "$install_dir/.disclaude.new"
mv -f "$install_dir/.disclaude.new" "$install_dir/disclaude"
echo "Installed $install_dir/disclaude"

case ":$PATH:" in
  *":$install_dir:"*) ;;
  *) echo "Add $install_dir to your PATH, the Claude Code hooks call disclaude from there." ;;
esac
echo "Next: run 'disclaude setup' (add --statusline for plan limits)."
