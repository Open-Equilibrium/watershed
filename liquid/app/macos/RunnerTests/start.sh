#!/bin/sh
set -eu
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "Starts Liquid with this account's keychain, so it runs only on GitHub's machines" >&2; exit 2; }
home=$(mktemp -d)
HOME=$home CFFIXED_USER_HOME=$home "$1/Contents/MacOS/Liquid" &
app=$!
trap 'kill -9 "$app" 2>/dev/null || true; rm -rf "$home" || true' EXIT
xcrun swift - "$app" <<'SWIFT'
import CoreGraphics
import Foundation

let app = Int32(CommandLine.arguments[1])!
let end = Date().addingTimeInterval(60)
while kill(app, 0) == 0, Date() < end {
  let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
  if windows.contains(where: { $0["kCGWindowOwnerPID"] as? Int32 == app && $0["kCGWindowLayer"] as? Int == 0 }) { exit(0) }
  Thread.sleep(forTimeInterval: 0.5)
}
print(kill(app, 0) == 0 ? "Liquid shows no window" : "Liquid ended early")
exit(1)
SWIFT
sleep 5
kill -0 "$app"
