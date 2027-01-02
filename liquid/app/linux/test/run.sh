set -eu
cd "$(dirname "$0")/.."
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
g++ -std=c++17 -Wall -Werror test/session.cc -o "$home/session" $(pkg-config --cflags --libs gtk+-3.0)
for mode in term logout; do xvfb-run -a dbus-run-session timeout -k 2 8 "$home/session" "$mode"; done
g++ -std=c++17 -Wall -Werror test/key_order.cc runner/key_order.cc -ldl -o "$home/key_order" $(pkg-config --cflags --libs gtk+-3.0)
timeout 10s xvfb-run -a "$home/key_order"
g++ -std=c++17 -Wall -Werror test/clipboard.cc runner/clipboard.cc runner/image_fit.cc \
  -o "$home/clipboard" $(pkg-config --cflags --libs gtk+-3.0)
timeout 30s xvfb-run -a dbus-run-session "$home/clipboard"
g++ -std=c++17 -Wall -Werror -DAPPLICATION_ID='"org.openequilibrium.liquid"' test/notifications.cc \
  -o "$home/notifications" $(pkg-config --cflags --libs gio-2.0)
timeout 10s dbus-run-session "$home/notifications"
g++ -std=c++17 -Wall -Werror test/opening.cc -o "$home/opening" $(pkg-config --cflags --libs gio-2.0)
timeout 15s "$home/opening"
g++ -std=c++17 -Wall -Werror test/spelling.cc runner/spelling.cc -o "$home/spelling" $(pkg-config --cflags --libs enchant-2 glib-2.0)
HOME="$home" XDG_CONFIG_HOME="$home/.config" LANGUAGE=de_DE:en_US timeout 15s "$home/spelling"
exe="$home/web-test"
g++ -DLIQUID_WEB_TEST -std=c++17 -Wall -Werror test/web.cc runner/web.cc runner/selection.cc -ldl -Wl,--wrap=webkit_get_minor_version -o "$exe" $(pkg-config --cflags --libs webkit2gtk-4.1)
if [ "${GITHUB_ACTIONS:-}" = true ] && [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo install -D "$exe" /opt/liquid-test/liquid
  exe=/opt/liquid-test/liquid
  sed 's@profile liquid /opt/liquid/@profile liquid-test /opt/liquid-test/@' package/opt.liquid.liquid | sudo apparmor_parser -r
fi
mkdir "$home/desktop"
mkdir "$home/liquid-web-abcdef"
dead=$(XDG_RUNTIME_DIR="$home" "$exe" - crash || :)
test -d "$dead"
env -u MESA_SHADER_CACHE_DIR -u GST_REGISTRY_1_0 XDG_RUNTIME_DIR="$home" HOME="$home" XDG_CACHE_HOME="$home/cache" GST_REGISTRY="$home/registry" \
  GST_DEBUG_FILE= GST_PLUGIN_PATH="$home/plugins" timeout 8 "$exe" - environment
test ! -e "$dead"
test -d "$home/liquid-web-abcdef"
xvfb-run -a dbus-run-session -- sh test/desktop.sh "$home/desktop" "$exe"
mkdir "$home/book" "$home/office"
python3 test/files.py "$home"
for test in navigation keys stores windows memory refused; do
  mkdir -p "$home/$test"
  GDK_BACKEND=x11 LIQUID_WEB_TEST="$test" HOME="$home/$test" timeout 60s xvfb-run -a dbus-run-session "$exe" "$PWD/../assets/web.json" "$test"
done
export XDG_RUNTIME_DIR="$home" GDK_BACKEND=wayland WAYLAND_DISPLAY=wayland-0 LIBGL_ALWAYS_SOFTWARE=1
weston --socket="$WAYLAND_DISPLAY" --backend=headless-backend.so --use-pixman --idle-time=0 &
weston=$!
trap 'kill "$weston" || true; rm -rf "$home"' EXIT
timeout 10s sh -c 'until [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]; do sleep 0.1; done'
check() {
  echo "Wayland: $1"
  mkdir -p "$home/$1"
  LIQUID_WEB_TEST="$1" HOME="$home/$1" timeout 60s dbus-run-session "$exe" "$PWD/../assets/web.json" "${2:-$1}"
}
SNAP=/snap/liquid check snap refused
FLATPAK_ID=app.liquid check flatpak refused
WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 check sandbox refused
check old refused
for test in storage limits sealed policy filter proxy book diagram office pdf render; do
  check "$test"
done
