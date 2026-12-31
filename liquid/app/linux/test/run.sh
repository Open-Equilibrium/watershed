set -eu
cd "$(dirname "$0")/.."
home=$(mktemp -d)
trap 'rm -rf "$home"' EXIT
exe="$home/web-test"
g++ -std=c++17 -Wall -Werror test/web.cc runner/web.cc -o "$exe" $(pkg-config --cflags --libs webkit2gtk-4.1)
if [ "${GITHUB_ACTIONS:-}" = true ] && [ -e /proc/sys/kernel/apparmor_restrict_unprivileged_userns ]; then
  sudo install -D "$exe" /opt/liquid-test/liquid
  exe=/opt/liquid-test/liquid
  sed 's@profile liquid /opt/liquid/@profile liquid-test /opt/liquid-test/@' package/opt.liquid.liquid | sudo apparmor_parser -r
fi
for test in fractions controls apps navigation keys stores windows memory; do
  mkdir "$home/$test"
  HOME="$home/$test" timeout 60s xvfb-run -a dbus-run-session "$exe" "$PWD/../assets/web.json" "$test"
done
