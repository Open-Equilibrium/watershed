set -euo pipefail
flutter create --platforms android --empty round_test
cp draw/platforms.dart round_test/lib/main.dart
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
manifest=round_test/android/app/src/main/AndroidManifest.xml
cp "$manifest" original.xml
for backend in vulkan opengles; do
  sed '/<activity$/i\        <meta-data android:name="io.flutter.embedding.android.ImpellerBackend" android:value="'"$backend"'" />' original.xml > "$manifest"
  grep ImpellerBackend "$manifest"
  (cd round_test && flutter build apk --debug --target-platform android-x64)
  adb install -r round_test/build/app/outputs/flutter-apk/app-debug.apk
  adb shell am start -n com.example.round_test/.MainActivity
  pid=$(timeout 20 adb shell pidof -s com.example.round_test | tr -d '\r' || true)
  if [ -z "$pid" ]; then sleep 2; pid=$(adb shell pidof -s com.example.round_test | tr -d '\r'); fi
  for i in {1..120}; do
    adb logcat -d --pid="$pid" -s flutter | grep -E 'probe width=|Impeller|drawn samples|Unhandled Exception' > "android-$backend.txt" || true
    if grep -q 'drawn samples' "android-$backend.txt"; then break; fi
    sleep 1
  done
  cat "android-$backend.txt"
  sleep 1
  adb exec-out screencap -p > "android-$backend.png"
  adb shell am force-stop com.example.round_test
done
grep 'drawn samples' android-vulkan.txt
grep 'drawn samples' android-opengles.txt
