#!/bin/sh
set -eu

fail() {
    printf '%s\n' "meta-install: $1" >&2
    exit 1
}

case "$(uname -s):$(uname -m)" in
    Darwin:arm64) platform=darwin-arm64 ;;
    Linux:x86_64) platform=linux-x64 ;;
    *) fail "no Meta-Harness build for $(uname -s) $(uname -m)" ;;
esac
case "$0" in
    */*) directory=${0%/*} ;;
    *) directory=. ;;
esac
bundle=$(CDPATH= cd "${directory:-/}" && pwd) || fail 'cannot open the download folder'
[ -f "$bundle/bundle-info" ] || fail 'missing bundle-info; run install.sh from an unpacked download'
target=$(sed -n 2p "$bundle/bundle-info")
[ "$target" = "$platform" ] || fail "download is for $target, not $platform"
exec "$bundle/bin/meta" install "$@"
