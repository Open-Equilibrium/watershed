set -euo pipefail
export PYTHONUTF8=1 CARGO_TERM_COLOR=never CARGO_PROFILE_DEV_DEBUG=0
mkdir -p observations
platform=$1
if [[ "$2" = *-focus-* ]]; then export ONLY_FOCUS=1; fi
if [[ "$2" = *-openings-* ]]; then export ONLY_OPENINGS=1; fi
git rev-parse HEAD > observations/machine.txt
if [[ $platform = windows ]]; then
  pwsh -NoProfile -Command 'Get-ChildItem C:\Windows\Fonts -File | Sort-Object Name | Select-Object -ExpandProperty Name' > observations/fonts.txt
  pwsh -NoProfile -Command 'Get-CimInstance Win32_Processor | Select-Object Name,NumberOfLogicalProcessors; Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion | Format-List' >> observations/machine.txt
else
  if [[ $platform = linux ]]; then
    bash draw/fonts.sh before
    bash draw/fonts.sh desktop
    if [[ -f draw/subset ]]; then python draw/affected.py; fi
  fi
  lscpu | grep -E '^Model name|^CPU\(s\):' >> observations/machine.txt
  nproc >> observations/machine.txt
  pkg-config --modversion webkit2gtk-4.1 >> observations/machine.txt
fi
if [[ -d draw/public ]]; then
  [[ $platform != windows ]]
  export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
fi
case "$2" in
  *-paired-*) ways=AB;;
  *-system-*) ways=B;;
  *) ways=A;;
esac
python draw/scenes.py
if [[ $platform != linux ]]; then
  flutter create --no-pub --project-name drawtrial --platforms="$platform" draw/shell
fi
python draw/prepare.py "$platform"
features=worker
case "$platform" in
  linux)
    library=libliquid_app_layout.so
    shell=linux/x64/profile/bundle
    rustc +stable --edition 2024 --test liquid/liquid-app-runtime/src/linux.rs -o "$RUNNER_TEMP/check"
    "$RUNNER_TEMP/check";;
  windows)
    library=liquid_app_layout.dll
    shell=windows/x64/runner/Profile
    features=worker,unconfined-for-tests
    python draw/win-trial.py
    bash draw/windows/setup.sh;;
  android)
    library=libliquid_app_layout.so
    curl -fsSL --retry 3 https://dl.google.com/dl/android/maven2/androidx/webkit/webkit/1.18.0/webkit-1.18.0.aar -o liquid/app/android/app/webkit.aar
    echo "f15a0bd7d51f4bb8dffdd3a2cf5829f9a7de9ad4ba2682fa85d619032050581f  liquid/app/android/app/webkit.aar" | sha256sum -c
    rustup target add x86_64-linux-android
    ndk=$(ls -d "$ANDROID_HOME"/ndk/*/toolchains/llvm/prebuilt/linux-x86_64/bin | sort -V | tail -1)
    export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$ndk/x86_64-linux-android28-clang";;
esac
if [[ $platform = android ]]; then
  cargo rustc --release --target x86_64-linux-android --locked -q -p liquid-app-layout --lib --crate-type cdylib
  cp target/x86_64-linux-android/release/"$library" liquid/app/
  (cd liquid/app && flutter pub get && flutter build apk --profile --target-platform android-x64 -t tool/measure.dart)
else
  cargo rustc --release --locked -q -p liquid-app-layout --lib --crate-type cdylib
  cp target/release/"$library" liquid/app/
  (cd liquid/app && flutter pub get && flutter build "$platform" --profile --no-pub -t tool/measure.dart)
  cp -R "liquid/app/build/$shell" display
fi
cargo build --release -q --locked -p liquid-core --example app_lab
cargo build --release -q --locked -p liquid-app-runtime --features "$features" --bin liquid-app-worker
mkdir -p target/release/examples/fixtures
cp -R draw/{quiet,marked,blink,big,compact,motion,controls,t[0-9]*} target/release/examples/fixtures/
if [[ -d draw/public ]]; then node draw/public.mjs; fi
case "$platform" in
  linux)
    sudo cp -R display /opt/liquid
    sudo apparmor_parser -r liquid/app/linux/package/opt.liquid.liquid
    dbus-run-session -- xvfb-run -a -s '-screen 0 1600x1000x24' python -u draw/measure.py linux "$ways";;
  windows) python -u draw/measure.py windows "$ways";;
  android) bash draw/emulator.sh "$ways";;
esac
