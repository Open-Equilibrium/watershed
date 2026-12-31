#include <chrono>
#include "page_webview2.h"

#include <d3d11.h>
#include <dispatcherqueue.h>
#include <dxgi1_2.h>
#include <flutter/method_channel.h>
#include <flutter/standard_method_codec.h>
#include <flutter_windows.h>
#include <flutter_texture_registrar.h>
#include <shlwapi.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <wrl.h>

#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Foundation.Numerics.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <winrt/Windows.System.h>
#include <winrt/Windows.UI.Composition.h>

#include <map>
#include <memory>
#include <mutex>
#include <string>

#include "WebView2.h"
#include "WebView2EnvironmentOptions.h"
#include "nlohmann/json.hpp"


using json = nlohmann::json;
using Microsoft::WRL::Callback;
using Microsoft::WRL::ComPtr;
namespace wgc = winrt::Windows::Graphics::Capture;
namespace wgd = winrt::Windows::Graphics::DirectX;
namespace wuc = winrt::Windows::UI::Composition;

static std::wstring wide_of(const std::string& text) {
  int size = MultiByteToWideChar(CP_UTF8, 0, text.data(), int(text.size()), nullptr, 0);
  std::wstring made(size, 0);
  MultiByteToWideChar(CP_UTF8, 0, text.data(), int(text.size()), made.data(), size);
  return made;
}
static std::string plain_of(const wchar_t* text) {
  if (!text) return "";
  int size = WideCharToMultiByte(CP_UTF8, 0, text, -1, nullptr, 0, nullptr, nullptr);
  std::string made(size, 0);
  WideCharToMultiByte(CP_UTF8, 0, text, -1, made.data(), size, nullptr, nullptr);
  made.resize(size - 1);
  return made;
}
static std::string env_of(const char* name) {
  char text[512];
  DWORD size = GetEnvironmentVariableA(name, text, sizeof text);
  return std::string(text, size < sizeof text ? size : 0);
}
static FlutterDesktopTextureRegistrarRef textures = nullptr;
static flutter::MethodChannel<flutter::EncodableValue>* channel = nullptr;
static HWND window_ = nullptr;
static ComPtr<ID3D11Device> device;
static ComPtr<ID3D11DeviceContext> context;
static wgd::Direct3D11::IDirect3DDevice shared_device{nullptr};
static wuc::Compositor compositor{nullptr};
static winrt::Windows::System::DispatcherQueueController queue{nullptr};
static ComPtr<ICoreWebView2Environment3> environment;

static void tell(const json& words) {
  channel->InvokeMethod("heard", std::make_unique<flutter::EncodableValue>(words.dump(-1, ' ', false, json::error_handler_t::replace)));
}

static void mark(int id, const char* stage, int pid = 0) {
  const auto now = std::chrono::system_clock::now().time_since_epoch();
  tell({{"id", id}, {"stage", stage}, {"ms", std::chrono::duration<double, std::milli>(now).count()},
        {"pid", pid}, {"visible", bool(IsWindowVisible(window_))}, {"minimized", bool(IsIconic(window_))},
        {"foreground", GetForegroundWindow() == window_}});
}

struct Texture {
  std::mutex lock;
  ComPtr<ID3D11Texture2D> picture;
  FlutterDesktopGpuSurfaceDescriptor told = {};
  int64_t id = -1;
  bool sized(D3D11_TEXTURE2D_DESC desc) {
    if (picture && told.width == desc.Width && told.height == desc.Height) return true;
    desc.MiscFlags = D3D11_RESOURCE_MISC_SHARED, desc.BindFlags = D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET, desc.Usage = D3D11_USAGE_DEFAULT, desc.CPUAccessFlags = 0;
    picture.Reset();
    if (FAILED(device->CreateTexture2D(&desc, nullptr, &picture))) return false;
    ComPtr<IDXGIResource> resource;
    picture.As(&resource);
    HANDLE handle = nullptr;
    resource->GetSharedHandle(&handle);
    told = {sizeof(FlutterDesktopGpuSurfaceDescriptor), handle, desc.Width, desc.Height, desc.Width, desc.Height, kFlutterDesktopPixelFormatBGRA8888, nullptr, nullptr};
    return true;
  }

};
static std::map<int64_t, std::unique_ptr<Texture>> made_;

struct Page {
  int id = 0, world = 0, frames = 0;
  double wide = 1, high = 1, scale = 1, left = 0, top = 0;
  bool loaded = false;
  Texture* texture = nullptr;
  std::string html, script;
  std::wstring home;
  ComPtr<ICoreWebView2CompositionController> hand;
  ComPtr<ICoreWebView2Controller> control;
  ComPtr<ICoreWebView2> view;
  wuc::ContainerVisual visual{nullptr};
  wgc::Direct3D11CaptureFramePool pool{nullptr};
  wgc::GraphicsCaptureSession session{nullptr};
  winrt::Windows::Graphics::SizeInt32 pooled = {};
  std::vector<json> waiting;

  void call(const char* method, const json& given, std::function<void(HRESULT, std::string)> done = nullptr) {
    view->CallDevToolsProtocolMethod(wide_of(method).c_str(), wide_of(given.dump()).c_str(), Callback<ICoreWebView2CallDevToolsProtocolMethodCompletedHandler>([done](HRESULT result, LPCWSTR text) {
      if (done) done(result, plain_of(text));
      return S_OK;
    }).Get());
  }
  void on(const wchar_t* event, std::function<void(const json&)> heard) {
    ComPtr<ICoreWebView2DevToolsProtocolEventReceiver> receiver;
    view->GetDevToolsProtocolEventReceiver(event, &receiver);
    EventRegistrationToken token;
    receiver->add_DevToolsProtocolEventReceived(Callback<ICoreWebView2DevToolsProtocolEventReceivedEventHandler>([heard](ICoreWebView2*, ICoreWebView2DevToolsProtocolEventReceivedEventArgs* args) {
      LPWSTR text = nullptr;
      args->get_ParameterObjectAsJson(&text);
      heard(json::parse(plain_of(text), nullptr, false));
      CoTaskMemFree(text);
      return S_OK;
    }).Get(), &token);
  }

  void size() {
    float w = float(int(wide * scale + 0.5)), h = float(int(high * scale + 0.5));
    if (visual) visual.Size({w, h});

    if (pool && (int(w) != pooled.Width || int(h) != pooled.Height)) session.Close(), pool.Close(), capture();
    if (!control) return;
    ComPtr<ICoreWebView2Controller3> third;
    if (SUCCEEDED(control.As(&third))) third->put_RasterizationScale(scale);
    LONG x = LONG(left * scale), y = LONG(top * scale);
    control->put_Bounds({x, y, x + LONG(w), y + LONG(h)});
  }

  void draw(const wgc::Direct3D11CaptureFrame& frame) {
    auto size = frame.ContentSize();
    ComPtr<ID3D11Texture2D> from;
    auto access = frame.Surface().as<Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
    if (FAILED(access->GetInterface(IID_PPV_ARGS(&from)))) return;
    D3D11_TEXTURE2D_DESC desc;
    from->GetDesc(&desc);
    if (size.Width != int(desc.Width) || size.Height != int(desc.Height)) return;
    {
      std::lock_guard<std::mutex> hold(texture->lock);
      if (!texture->sized(desc)) return tell({{"id", id}, {"note", "no shared texture"}});
      context->CopyResource(texture->picture.Get(), from.Get());
      context->Flush();
    }
    FlutterDesktopTextureRegistrarMarkExternalTextureFrameAvailable(textures, texture->id);
    if (!frames) mark(id, "first texture");
    tell({{"id", id}, {"frame", ++frames}});
  }

  void capture() {
    pooled = {int(wide * scale + 0.5), int(high * scale + 0.5)};
    auto item = wgc::GraphicsCaptureItem::CreateFromVisual(visual);
    pool = wgc::Direct3D11CaptureFramePool::Create(shared_device, wgd::DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, pooled);
    pool.FrameArrived([this](auto& from, auto&) {
      while (auto frame = from.TryGetNextFrame()) draw(frame);
    });
    session = pool.CreateCaptureSession(item);
    try { session.IsCursorCaptureEnabled(false); } catch (...) {}
    session.StartCapture();
  }

  void ready() {
    ComPtr<ICoreWebView2Controller2> second;
    ComPtr<ICoreWebView2Controller3> third;
    if (SUCCEEDED(control.As(&second))) second->put_DefaultBackgroundColor({0, 0, 0, 0});
    if (SUCCEEDED(control.As(&third))) third->put_ShouldDetectMonitorScaleChanges(FALSE), third->put_BoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS);
    ComPtr<ICoreWebView2Settings> settings;
    view->get_Settings(&settings);
    settings->put_AreDefaultContextMenusEnabled(FALSE);
    settings->put_AreDevToolsEnabled(FALSE);
    settings->put_AreDefaultScriptDialogsEnabled(FALSE);
    settings->put_IsStatusBarEnabled(FALSE);
    settings->put_IsWebMessageEnabled(FALSE);
    settings->put_AreHostObjectsAllowed(FALSE);
    settings->put_IsZoomControlEnabled(FALSE);
    ComPtr<ICoreWebView2Settings3> keys;
    if (SUCCEEDED(settings.As(&keys))) keys->put_AreBrowserAcceleratorKeysEnabled(FALSE);
    EventRegistrationToken token;
    view->add_NavigationStarting(Callback<ICoreWebView2NavigationStartingEventHandler>([this](ICoreWebView2*, ICoreWebView2NavigationStartingEventArgs* args) {
      LPWSTR to = nullptr;
      args->get_Uri(&to);
      if (loaded || home != to) args->put_Cancel(TRUE), tell({{"id", id}, {"note", "refused " + plain_of(to)}});
      CoTaskMemFree(to);
      return S_OK;
    }).Get(), &token);
    view->add_FrameNavigationStarting(Callback<ICoreWebView2NavigationStartingEventHandler>([this](ICoreWebView2*, ICoreWebView2NavigationStartingEventArgs* args) {
      args->put_Cancel(TRUE);
      tell({{"id", id}, {"note", "refused a frame"}});
      return S_OK;
    }).Get(), &token);
    view->add_NewWindowRequested(Callback<ICoreWebView2NewWindowRequestedEventHandler>([this](ICoreWebView2*, ICoreWebView2NewWindowRequestedEventArgs* args) {
      args->put_Handled(TRUE);
      tell({{"id", id}, {"note", "refused a window"}});
      return S_OK;
    }).Get(), &token);
    view->add_PermissionRequested(Callback<ICoreWebView2PermissionRequestedEventHandler>([](ICoreWebView2*, ICoreWebView2PermissionRequestedEventArgs* args) {
      return args->put_State(COREWEBVIEW2_PERMISSION_STATE_DENY);
    }).Get(), &token);
    ComPtr<ICoreWebView2_4> fourth;
    if (SUCCEEDED(view.As(&fourth))) fourth->add_DownloadStarting(Callback<ICoreWebView2DownloadStartingEventHandler>([this](ICoreWebView2*, ICoreWebView2DownloadStartingEventArgs* args) {
      args->put_Cancel(TRUE), args->put_Handled(TRUE);
      tell({{"id", id}, {"note", "refused a download"}});
      return S_OK;
    }).Get(), &token);
    view->add_ProcessFailed(Callback<ICoreWebView2ProcessFailedEventHandler>([this](ICoreWebView2*, ICoreWebView2ProcessFailedEventArgs* args) {
      COREWEBVIEW2_PROCESS_FAILED_KIND kind;
      args->get_ProcessFailedKind(&kind);
      if (kind == COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED) return S_OK;
      tell({{"id", id}, {"ended", int(kind)}});
      return S_OK;
    }).Get(), &token);
    view->AddWebResourceRequestedFilter(L"*", COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL);
    view->add_WebResourceRequested(Callback<ICoreWebView2WebResourceRequestedEventHandler>([this](ICoreWebView2*, ICoreWebView2WebResourceRequestedEventArgs* args) {
      ComPtr<ICoreWebView2WebResourceRequest> ask;
      args->get_Request(&ask);
      LPWSTR uri = nullptr;
      ask->get_Uri(&uri);
      std::wstring to = uri;
      CoTaskMemFree(uri);
      ComPtr<ICoreWebView2WebResourceResponse> answer;
      if (to == home) {
        ComPtr<IStream> body;
        body.Attach(SHCreateMemStream(reinterpret_cast<const BYTE*>(html.data()), UINT(html.size())));
        environment->CreateWebResourceResponse(body.Get(), 200, L"OK", L"Content-Type: text/html\nPermissions-Policy: camera=(), microphone=(), geolocation=(), clipboard-read=()\nX-DNS-Prefetch-Control: off", &answer);
      } else if (to.rfind(L"blob:", 0) != 0 && to.rfind(L"data:", 0) != 0) {
        tell({{"id", id}, {"note", std::string("blocked ") + plain_of(to.c_str())}});
        environment->CreateWebResourceResponse(nullptr, 403, L"Forbidden", L"", &answer);
      }
      return answer ? args->put_Response(answer.Get()) : S_OK;
    }).Get(), &token);
    view->add_NavigationCompleted(Callback<ICoreWebView2NavigationCompletedEventHandler>([this](ICoreWebView2*, ICoreWebView2NavigationCompletedEventArgs*) {
      if (loaded) return S_OK;
      mark(id, "navigation finished");
      loaded = true;
      tell({{"id", id}, {"said", "{\"type\":\"loaded\"}"}});
      return S_OK;
    }).Get(), &token);

    control->add_GotFocus(Callback<ICoreWebView2FocusChangedEventHandler>([](ICoreWebView2Controller*, IUnknown*) {
      SetFocus(FindWindowExW(window_, nullptr, L"FLUTTERVIEW", nullptr));
      return S_OK;
    }).Get(), &token);
    hand->add_CursorChanged(Callback<ICoreWebView2CursorChangedEventHandler>([this](ICoreWebView2CompositionController* from, IUnknown*) {
      UINT32 cursor = 0;
      from->get_SystemCursorId(&cursor);
      tell({{"id", id}, {"cursor", cursor == 32649 ? "pointer" : cursor == 32513 ? "text" : "default"}});
      return S_OK;
    }).Get(), &token);
    on(L"Runtime.bindingCalled", [this](const json& given) { tell({{"id", id}, {"said", given["payload"]}}); });
    on(L"Runtime.executionContextCreated", [this](const json& given) {
      if (given["context"]["name"] == "liquid") world = given["context"]["id"];

    });
    call("Page.enable", json::object());
    call("Runtime.enable", json::object());
    call("Runtime.addBinding", {{"name", "liquidTell"}, {"executionContextName", "liquid"}});
    call("Emulation.setFocusEmulationEnabled", {{"enabled", true}});
    std::string without = "for (const one of ['RTCPeerConnection', 'webkitRTCPeerConnection']) delete globalThis[one];\n";
    if (!without.empty()) call("Page.addScriptToEvaluateOnNewDocument", {{"source", without}});
    call("Page.addScriptToEvaluateOnNewDocument", {{"source", without + "addEventListener('DOMContentLoaded', () => { const tell = text => liquidTell(text);\n" + script + "\n});"}, {"worldName", "liquid"}},
         [this](HRESULT, std::string) { mark(id, "navigate"); view->Navigate(home.c_str()); });
    size();
    capture();
    auto asked = std::move(waiting);
    for (auto& ask : asked) act(ask);
  }

  void run(const json& ask) {
    std::string names;
    json values = json::parse(ask["values"].get<std::string>());
    for (auto& [name, _] : values.items()) names += (names.empty() ? "" : ", ") + name;
    std::string body = "async function(given) { const {" + names + "} = JSON.parse(given); const done = await (async () => { " + ask["code"].get<std::string>() + " })(); return JSON.stringify(done ?? null); }";
    json arguments = json::array({json{{"value", ask["values"]}}});
    call("Runtime.callFunctionOn", {{"functionDeclaration", body}, {"executionContextId", world}, {"arguments", arguments}, {"awaitPromise", true}, {"returnByValue", true}}, [this, seq = ask["seq"]](HRESULT good, std::string text) {
      json said = {{"id", id}, {"seq", seq}}, result = json::parse(text, nullptr, false);
      if (FAILED(good) || !result.is_object() || result.contains("exceptionDetails")) said["fault"] = text.substr(0, 500) + " " + std::to_string(good);
      else said["value"] = result["result"].value("value", json(nullptr));
      tell(said);
    });
  }

  void act(const json& ask) {
    if (!view) return waiting.push_back(ask);
    std::string op = ask["op"], kind = ask.value("kind", "");
    int mods = ask.value("mods", 0), held = (mods & 1 ? 8 : 0) | (mods & 2 ? 2 : 0) | (mods & 4 ? 1 : 0);
    double x = ask.value("x", 0.0), y = ask.value("y", 0.0);
    if (op == "run") return run(ask);
    if (op == "tell") {
      json arguments = json::array({json{{"value", ask["text"]}}});
      return call("Runtime.callFunctionOn", {{"functionDeclaration", "text => { surface.hear(text) }"}, {"executionContextId", world}, {"arguments", arguments}}, [this](HRESULT good, std::string text) {
        if (FAILED(good) || text.find("exceptionDetails") != std::string::npos) tell({{"id", id}, {"note", "tell: " + text.substr(0, 600)}});
      });
    }
    if (op == "place") {
      left = x, top = y;
      size();
    } else if (op == "size") {
      wide = ask["w"], high = ask["h"], scale = ask["scale"];
      size();
    } else if (op == "pointer") {
      static int pressed = 1, count = 0;
      static double lx = -99, ly = -99;
      static ULONGLONG when = 0;
      ULONGLONG now = GetTickCount64();
      if (kind == "down") {
        int button = ask.value("button", 1);
        count = now - when < 400 && abs(x - lx) < 5 && abs(y - ly) < 5 && button == pressed ? count % 3 + 1 : 1;
        pressed = button, when = now, lx = x, ly = y;
      }
      bool click = kind == "down" || kind == "up";
      if (kind == "leave") x = y = -1;

      call("Input.dispatchMouseEvent", {{"type", kind == "down" ? "mousePressed" : kind == "up" ? "mouseReleased" : "mouseMoved"}, {"x", x}, {"y", y}, {"modifiers", held}, {"clickCount", click ? count : 0},
                                        {"button", click ? (pressed == 3 ? "right" : pressed == 2 ? "middle" : "left") : ask.value("buttons", 0) & 1 ? "left" : "none"}, {"buttons", ask.value("buttons", 0) & 7}});
    } else if (op == "wheel") {
      call("Input.dispatchMouseEvent", {{"type", "mouseWheel"}, {"x", x}, {"y", y}, {"deltaX", ask.value("dx", 0.0)}, {"deltaY", ask.value("dy", 0.0)}, {"modifiers", held}});
    } else if (op == "touch") {
      json points = json::array();
      if (kind != "up") points.push_back({{"x", x}, {"y", y}});
      call("Input.dispatchTouchEvent", {{"type", kind == "down" ? "touchStart" : kind == "move" ? "touchMove" : "touchEnd"}, {"touchPoints", points}, {"modifiers", held}});
    } else if (op == "key") {
      std::string text = ask["text"];
      if (text.empty() && ask["vk"] == 13) text = "\r";
      json key = {{"type", !ask["down"].get<bool>() ? "keyUp" : text.empty() ? "rawKeyDown" : "keyDown"}, {"windowsVirtualKeyCode", ask["vk"]}, {"nativeVirtualKeyCode", ask["vk"]}, {"modifiers", held}, {"key", ask.value("name", text)}, {"autoRepeat", ask.value("repeat", false)}};
      if (ask["down"] && !text.empty()) key["text"] = key["unmodifiedText"] = text;
      call("Input.dispatchKeyEvent", key);
    } else if (op == "text") {
      call("Input.insertText", {{"text", ask["text"]}});
    } else if (op == "mark") {
      call("Input.imeSetComposition", {{"text", ask["text"]}, {"selectionStart", ask["at"]}, {"selectionEnd", ask["at"]}});
    } else if (op == "kill") {
      call("Page.crash", json::object());
    }
  }

  ~Page() {
    if (session) session.Close();
    if (pool) pool.Close();
    if (control) control->Close();
  }
};
static std::map<int, std::unique_ptr<Page>> pages;
static std::vector<int> early;

static void open_page(int id) {
  if (!environment) return early.push_back(id);
  ComPtr<ICoreWebView2Environment10> tenth;
  ComPtr<ICoreWebView2ControllerOptions> options;
  if (FAILED(environment.As(&tenth)) ||
      FAILED(tenth->CreateCoreWebView2ControllerOptions(&options)) ||
      FAILED(options->put_IsInPrivateModeEnabled(TRUE)) ||
      FAILED(options->put_ProfileName((L"app" + std::to_wstring(id)).c_str())))
    return tell({{"id", id}, {"ended", "no private profile"}});
  mark(id, "request controller");
  tenth->CreateCoreWebView2CompositionControllerWithOptions(window_, options.Get(), Callback<ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler>([id](HRESULT result, ICoreWebView2CompositionController* hand) {
    auto found = pages.find(id);
    if (found == pages.end()) return S_OK;
    Page* page = found->second.get();
    if (FAILED(result)) return tell({{"id", id}, {"ended", "no controller " + std::to_string(result)}}), S_OK;
    page->hand = hand;
    page->hand.As(&page->control);
    page->control->get_CoreWebView2(&page->view);
    UINT32 process = 0;
    page->view->get_BrowserProcessId(&process);
    mark(id, "controller ready", int(process));
    page->visual = compositor.CreateContainerVisual();
    page->visual.IsVisible(true);
    hand->put_RootVisualTarget(reinterpret_cast<IUnknown*>(winrt::get_abi(page->visual)));
    page->ready();
    return S_OK;
  }).Get());
}

static void heard(const json& ask) {
  std::string op = ask["op"];
  int id = ask.value("id", 0);
  if (op == "open") {
    auto made = std::make_unique<Page>();
    mark(id, "open view");
    made->id = id, made->wide = ask["w"], made->high = ask["h"], made->scale = ask["scale"], made->html = ask["html"], made->script = ask["script"];
    made->texture = made_[ask["texture"].get<int64_t>()].get();
    made->home = L"https://app-" + std::to_wstring(id) + L".invalid/";
    pages[id] = std::move(made);
    return open_page(id);
  }
  auto found = pages.find(id);
  if (found == pages.end()) return;
  if (op == "close") pages.erase(found);
  else found->second->act(ask);
}

static bool begin() {
  if (compositor) return true;
  mark(0, "begin graphics");
  DispatcherQueueOptions options = {sizeof options, DQTYPE_THREAD_CURRENT, DQTAT_COM_NONE};
  if (!winrt::Windows::System::DispatcherQueue::GetForCurrentThread())
    CreateDispatcherQueueController(options, reinterpret_cast<ABI::Windows::System::IDispatcherQueueController**>(winrt::put_abi(queue)));
  compositor = wuc::Compositor();
  HRESULT made = E_FAIL;
  for (auto kind : {D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP}) {
    made = D3D11CreateDevice(nullptr, kind, nullptr, D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0,
                             D3D11_SDK_VERSION, &device, nullptr, &context);
    if (SUCCEEDED(made)) {
      tell({{"driver", kind == D3D_DRIVER_TYPE_WARP ? "WARP" : "hardware"}});
      break;
    }
  }
  if (FAILED(made)) return false;
  ComPtr<IDXGIDevice> dxgi;
  device.As(&dxgi);
  winrt::com_ptr<::IInspectable> inspectable;
  CreateDirect3D11DeviceFromDXGIDevice(dxgi.Get(), inspectable.put());
  shared_device = inspectable.as<wgd::Direct3D11::IDirect3DDevice>();

  auto with = Microsoft::WRL::Make<CoreWebView2EnvironmentOptions>();
  std::wstring flags = L"--disable-background-networking --disable-component-update --disable-domain-reliability --no-pings --disable-sync --disable-extensions";
  flags += L" --host-resolver-rules=\"MAP * ~NOTFOUND\" --proxy-server=socks5://127.0.0.1:1 --proxy-bypass-list=<-loopback> --force-webrtc-ip-handling-policy=disable_non_proxied_udp";
  with->put_AdditionalBrowserArguments(flags.c_str());
  std::wstring folder = wide_of(env_of("PAGE_CACHE"));
  if (folder.empty()) return false;
  mark(0, "request environment");
  CreateCoreWebView2EnvironmentWithOptions(nullptr, folder.c_str(), with.Get(), Callback<ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler>([](HRESULT result, ICoreWebView2Environment* made) {
    if (FAILED(result)) return fprintf(stderr, "no WebView2: %lx\n", result), S_OK;
    mark(0, "environment ready");
    made->QueryInterface(IID_PPV_ARGS(&environment));
    LPWSTR version = nullptr;
    made->get_BrowserVersionString(&version);
    tell({{"runtime",plain_of(version)}});
    CoTaskMemFree(version);
    for (int id : early) open_page(id);
    early.clear();
    return S_OK;
  }).Get());
  mark(0, "request returned");
  return true;
}

static flutter::EncodableValue picture_of(Texture* texture) {
  std::lock_guard<std::mutex> hold(texture->lock);
  if (!texture->picture) return {};
  D3D11_TEXTURE2D_DESC desc;
  texture->picture->GetDesc(&desc);
  desc.Usage = D3D11_USAGE_STAGING, desc.BindFlags = 0, desc.MiscFlags = 0, desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
  ComPtr<ID3D11Texture2D> copy;
  if (FAILED(device->CreateTexture2D(&desc, nullptr, &copy))) return {};
  context->CopyResource(copy.Get(), texture->picture.Get());
  D3D11_MAPPED_SUBRESOURCE at;
  if (FAILED(context->Map(copy.Get(), 0, D3D11_MAP_READ, 0, &at))) return {};
  std::vector<uint8_t> bytes(size_t(desc.Width) * desc.Height * 4);
  for (UINT row = 0; row < desc.Height; row++) memcpy(bytes.data() + size_t(row) * desc.Width * 4, static_cast<uint8_t*>(at.pData) + size_t(row) * at.RowPitch, size_t(desc.Width) * 4);
  context->Unmap(copy.Get(), 0);
  return flutter::EncodableMap{{"width", int(desc.Width)}, {"height", int(desc.Height)}, {"bytes", std::move(bytes)}};
}

void page_webview2_register(FlutterDesktopPluginRegistrarRef registrar, flutter::BinaryMessenger* messenger, HWND window) {
  window_ = window;
  textures = FlutterDesktopRegistrarGetTextureRegistrar(registrar);
  channel = new flutter::MethodChannel<flutter::EncodableValue>(messenger, "trial/texture", &flutter::StandardMethodCodec::GetInstance());
  channel->SetMethodCallHandler([](const flutter::MethodCall<flutter::EncodableValue>& call, std::unique_ptr<flutter::MethodResult<flutter::EncodableValue>> answer) {
    const std::string& method = call.method_name();
    auto number = [&] { return std::get<flutter::EncodableMap>(*call.arguments()).at(flutter::EncodableValue("texture")).LongValue(); };
    if (method == "tell") {
      heard(json::parse(std::get<std::string>(*call.arguments())));
      answer->Success();
    } else if (method == "create") {
      if (!begin()) return answer->Error("no graphics");
      auto made = std::make_unique<Texture>();
      FlutterDesktopTextureInfo info = {};
      info.type = kFlutterDesktopGpuSurfaceTexture;
      info.gpu_surface_config = {sizeof(FlutterDesktopGpuSurfaceTextureConfig), kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle, [](size_t, size_t, void* user) -> const FlutterDesktopGpuSurfaceDescriptor* {
        auto* texture = static_cast<Texture*>(user);
        std::lock_guard<std::mutex> hold(texture->lock);
        return texture->picture ? &texture->told : nullptr;
      }, made.get()};
      int64_t id = made->id = FlutterDesktopTextureRegistrarRegisterExternalTexture(textures, &info);
      made_[id] = std::move(made);
      answer->Success(id);
    } else if (method == "picture") {
      auto found = made_.find(number());
      answer->Success(found == made_.end() ? flutter::EncodableValue() : picture_of(found->second.get()));
    } else if (method == "drop") {
      int64_t id = number();
      FlutterDesktopTextureRegistrarUnregisterExternalTexture(textures, id, [](void* user) { delete static_cast<Texture*>(user); }, made_[id].release());
      made_.erase(id);
      answer->Success();
    } else {
      answer->NotImplemented();
    }
  });
}
