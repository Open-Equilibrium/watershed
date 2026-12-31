set -euo pipefail
python draw/phone.py &
host=$!
export APP_HOST_PID=$host
trap 'kill "$host"' EXIT
tools="$ANDROID_HOME/cmdline-tools/latest/bin"
export PATH="$ANDROID_HOME/platform-tools:$PATH"
image='system-images;android-36;google_apis;x86_64'
"$tools/sdkmanager" "$image" emulator platform-tools >/dev/null
export ANDROID_AVD_HOME="$RUNNER_TEMP/avd"
test -f "$ANDROID_HOME/system-images/android-36/google_apis/x86_64/system.img"
mkdir -p "$ANDROID_AVD_HOME/draw.avd"
printf 'avd.ini.encoding=UTF-8\npath=%s\ntarget=android-36\n' "$ANDROID_AVD_HOME/draw.avd" > "$ANDROID_AVD_HOME/draw.ini"
printf '%s\n' abi.type=x86_64 hw.cpu.arch=x86_64 hw.cpu.ncore=4 image.sysdir.1=system-images/android-36/google_apis/x86_64/ tag.id=google_apis hw.lcd.density=320 hw.lcd.width=800 hw.lcd.height=1600 hw.ramSize=4096 hw.keyboard=yes hw.gpu.enabled=yes hw.gpu.mode=swiftshader_indirect disk.dataPartition.size=6G PlayStore.enabled=no > "$ANDROID_AVD_HOME/draw.avd/config.ini"
sudo setfacl -m u:"$USER":rw /dev/kvm
"$ANDROID_HOME/emulator/emulator" -list-avds | grep -Fx draw
"$ANDROID_HOME/emulator/emulator" -avd draw -no-window -gpu swiftshader_indirect -no-snapshot -noaudio -no-boot-anim -no-metrics > /tmp/emu.log 2>&1 &
emu=$!
for i in {1..120}; do
  kill -0 "$emu" || { tail -15 /tmp/emu.log; exit 1; }
  if [ "$(timeout 5 adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r' || true)" = 1 ]; then break; fi
  sleep 2
done
adb shell getprop sys.boot_completed | grep 1
adb shell getprop ro.build.version.release
adb shell dumpsys webviewupdate | grep 'Current WebView'
adb reverse tcp:43453 tcp:43453
adb install liquid/app/build/app/outputs/flutter-apk/app-profile.apk
wc -c liquid/app/build/app/outputs/flutter-apk/app-profile.apk
apk=$(adb shell pm path com.example.drawtrial | tr -d '\r' | sed -n 's/^package://p' | head -1)
adb shell stat -c %s "$apk" || true
adb reverse tcp:43454 tcp:43454
adb shell settings put system screen_off_timeout 1800000
adb shell input keyevent 82
adb shell svc power stayon true
adb shell dumpsys webviewupdate | grep 'Current WebView package' > observations/runtime.txt
if ! python -u draw/measure.py android "$1"; then
  adb logcat -d -s flutter:E AndroidRuntime:E libc:F LiquidApp:I | grep -E 'Exception|Error|Fatal|LiquidApp|com.example.drawtrial' | head -80 > observations/errors.txt || true
  cat observations/errors.txt
  exit 1
fi
adb logcat -d -s LiquidApp:I | tail -80 > observations/profiles.txt
