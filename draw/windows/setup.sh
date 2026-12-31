set -euo pipefail
runner=liquid/app/windows/runner
third=$runner/third
mkdir -p "$third/nlohmann"
get() {
  curl -fsSL --retry 3 "$1" -o "$2"
  echo "$3  $2" | sha256sum -c
}
get https://raw.githubusercontent.com/nlohmann/json/v3.12.0/single_include/nlohmann/json.hpp "$third/nlohmann/json.hpp" aaf127c04cb31c406e5b04a63f1ae89369fccde6d8fa7cdda1ed4f32dfc5de63
get https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.4443.33/microsoft.web.webview2.1.0.4443.33.nupkg webview2.zip a570cb0767db31c525040c4f889aa32cedbd71ff92d5fc2e0e98b85f9530d44b
7z x -owebview2 -y webview2.zip > /dev/null
cp webview2/build/native/include/*.h webview2/build/native/x64/WebView2LoaderStatic.lib "$third/"
cp draw/windows/page_webview2.* "$runner/"
cat draw/windows/app.cmake >> "$runner/CMakeLists.txt"
sed -i '/#include "flutter_window.h"/a #include "page_webview2.h"' "$runner/flutter_window.cpp"
sed -i '/RegisterPlugins(flutter_controller_->engine());/a\  page_webview2_register(flutter_controller_->engine()->GetRegistrarForPlugin("Pages"), flutter_controller_->engine()->messenger(), GetHandle());' "$runner/flutter_window.cpp"
