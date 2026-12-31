set -eu
cd "$(dirname "$0")/.."
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
g++ -std=c++17 -Wall -Werror test/clipboard.cc runner/clipboard.cc runner/image_fit.cc \
  -o "$home/clipboard" $(pkg-config --cflags --libs gtk+-3.0)
timeout 30s xvfb-run -a dbus-run-session "$home/clipboard"
g++ -std=c++17 -Wall -Werror -DAPPLICATION_ID='"org.openequilibrium.liquid"' test/notifications.cc \
  -o "$home/notifications" $(pkg-config --cflags --libs gio-2.0)
timeout 10s dbus-run-session "$home/notifications"
g++ -std=c++17 -Wall -Werror test/spelling.cc runner/spelling.cc -o "$home/spelling" $(pkg-config --cflags --libs enchant-2 glib-2.0)
HOME="$home" XDG_CONFIG_HOME="$home/.config" LANGUAGE=de_DE:en_US timeout 15s "$home/spelling"
exe="$home/web-test"
g++ -std=c++17 -Wall -Werror test/web.cc runner/web.cc -o "$exe" $(pkg-config --cflags --libs webkit2gtk-4.1)
if [ "${GITHUB_ACTIONS:-}" = true ] && [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo install -D "$exe" /opt/liquid-test/liquid
  exe=/opt/liquid-test/liquid
  sed 's@profile liquid /opt/liquid/@profile liquid-test /opt/liquid-test/@' package/opt.liquid.liquid | sudo apparmor_parser -r
fi
for test in navigation keys stores windows memory; do
  mkdir "$home/$test"
  HOME="$home/$test" timeout 60s xvfb-run -a dbus-run-session "$exe" "$PWD/../assets/web.json" "$test"
done
