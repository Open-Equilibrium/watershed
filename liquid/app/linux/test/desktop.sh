set -eu
export HOME=$1 XDG_CACHE_HOME=$1/.cache XDG_RUNTIME_DIR=$1 GDK_BACKEND=wayland LIBGL_ALWAYS_SOFTWARE=1
export WLR_BACKENDS=x11 WLR_RENDERER=pixman
mkdir -p "$HOME/.cache"
touch "$HOME/.cache/other"
printf 'output * mode 1024x768\ndefault_border none\n' > "$HOME/config"
sway -c "$HOME/config" >"$HOME/sway.log" 2>&1 &
compositor=$!
trap 'kill "$compositor" || true' EXIT
sleep 1
export WAYLAND_DISPLAY=$(basename "$(find "$HOME" -maxdepth 1 -name 'wayland-*' -type s -print -quit)")
test -S "$HOME/$WAYLAND_DISPLAY" || { cat "$HOME/sway.log"; exit 1; }
xdotool mousemove 60 60
xdotool windowfocus "$(xdotool getmouselocation --shell | sed -n 's/^WINDOW=//p')"
unset PULSE_SERVER
export PULSE_RUNTIME_PATH="$HOME/pulse"
pulseaudio --start --exit-idle-time=-1
export PULSE_SERVER="unix:$HOME/pulse/native"
trap 'pulseaudio -k || true; kill "$compositor" || true' EXIT
pactl load-module module-null-sink sink_name=preview
export PULSE_SINK=preview
gst-launch-1.0 -q webmmux name=mux ! filesink location="$HOME/sample.webm" \
  videotestsrc pattern=red num-buffers=60 ! video/x-raw,width=120,height=80 ! vp8enc ! mux. \
  audiotestsrc num-buffers=90 ! vorbisenc ! mux.
base64 -w0 "$HOME/sample.webm" > "$HOME/movie"
export GST_DEBUG_FILE="$HOME/.cache/debug" GST_DEBUG_DUMP_DOT_DIR="$HOME/.cache/dots"
exe=$2
check() {
  echo "Desktop: $1"
  LIQUID_WEB_TEST="$1" timeout 40s "$exe" "$PWD/../assets/web.json" "$1"
}
check mounts
check primary
for source in sound media; do
  : > "$HOME/output"
  parec -d preview.monitor --raw --format=s16le --channels=1 > "$HOME/output" &
  audio=$!
  timeout 20s sh -c 'until test -s "$1"; do sleep 0.1; done' - "$HOME/output"
  check "$source"
  kill "$audio"
  wait "$audio" || true
  python3 -c 'import array,sys; samples=array.array("h",sys.stdin.buffer.read()); print("Audio peak",max(samples)); assert max(samples)>1000' < "$HOME/output"
done
test -z "$(find "$HOME" -maxdepth 1 -name 'liquid-web-*' -print -quit)"
