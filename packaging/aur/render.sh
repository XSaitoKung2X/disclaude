#!/bin/sh
# Renders the AUR PKGBUILD and .SRCINFO for a release.
#   render.sh <version> <SHA256SUMS file> <output dir> [source base URL]
set -eu
version="$1"
sums="$2"
out="$3"
base="${4:-https://github.com/XSaitoKung2X/disclaude/releases/download/v$version}"
here="$(cd "$(dirname "$0")" && pwd)"

sum_of() {
  awk -v name="$1" '$2 == name || $2 == "*" name { print $1 }' "$sums"
}
x86="$(sum_of disclaude-x86_64-unknown-linux-musl.tar.gz)"
arm="$(sum_of disclaude-aarch64-unknown-linux-musl.tar.gz)"
[ -n "$x86" ] && [ -n "$arm" ] || { echo "render.sh: missing checksums in $sums" >&2; exit 1; }

mkdir -p "$out"
sed -e "s|@VERSION@|$version|g" \
    -e "s|@SOURCE_BASE@|$base|g" \
    -e "s|@SHA256_X86_64@|$x86|g" \
    -e "s|@SHA256_AARCH64@|$arm|g" \
    "$here/disclaude-bin/PKGBUILD" > "$out/PKGBUILD"

cat > "$out/.SRCINFO" <<SRCINFO
pkgbase = disclaude-bin
	pkgdesc = Discord Rich Presence for Claude Code
	pkgver = $version
	pkgrel = 1
	url = https://github.com/XSaitoKung2X/disclaude
	arch = x86_64
	arch = aarch64
	license = MIT
	provides = disclaude
	conflicts = disclaude
	options = !strip
	options = !debug
	source_x86_64 = disclaude-x86_64-$version.tar.gz::$base/disclaude-x86_64-unknown-linux-musl.tar.gz
	sha256sums_x86_64 = $x86
	source_aarch64 = disclaude-aarch64-$version.tar.gz::$base/disclaude-aarch64-unknown-linux-musl.tar.gz
	sha256sums_aarch64 = $arm

pkgname = disclaude-bin
SRCINFO
