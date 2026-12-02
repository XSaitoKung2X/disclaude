#!/bin/sh
# Packs a release archive: archive.sh <target> <binary dir> <out dir>
set -eu
target="$1"
bin_dir="$2"
out="$3"
root="$(cd "$(dirname "$0")/../.." && pwd)"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
cp "$bin_dir/disclaude" "$stage/disclaude"
chmod 755 "$stage/disclaude"
cp "$root/LICENSE" "$root/README.md" "$root/packaging/systemd/disclaude.service" "$stage/"
mkdir -p "$out"
tar -czf "$out/disclaude-$target.tar.gz" -C "$stage" disclaude LICENSE README.md disclaude.service
echo "$out/disclaude-$target.tar.gz"
