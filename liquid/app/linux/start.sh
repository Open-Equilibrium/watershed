#!/bin/sh
set -eu
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "Starts Liquid with a keyring of its own, so it runs only on GitHub's machines" >&2; exit 2; }
if [ "${2:-}" != inside ]; then
  env -u DISPLAY -u WAYLAND_DISPLAY GDK_BACKEND=x11 timeout 10 "$1/liquid" --render-app |
    grep -q 'Wayland or X11'
  home=$(mktemp -d)
  trap 'rm -rf "$home"' EXIT
  env -u XDG_CONFIG_HOME -u XDG_DATA_HOME HOME="$home" XDG_RUNTIME_DIR="$home" LIBGL_ALWAYS_SOFTWARE=1 \
    dbus-run-session -- xvfb-run -s '-screen 0 1400x900x24' sh "$0" "$1" inside
  exit
fi
printf key | gnome-keyring-daemon --unlock --components=secrets
"$1/liquid" liquid://thread/example/first &
app=$!
trap 'kill -9 "$app" 2>/dev/null || true' EXIT
seen=
for _ in $(seq 120); do
  kill -0 "$app" || { echo "Liquid ended early"; exit 1; }
  xwininfo -root -tree | grep -q '"Liquid": ("' && seen=1 && break
  sleep 0.5
done
[ "$seen" ] || { echo "Liquid shows no window"; exit 1; }
timeout 10 "$1/liquid" liquid://thread/example/second
sleep 5
kill -0 "$app"
test -s "$HOME/.local/share/liquid/Workspace/replica.db"
