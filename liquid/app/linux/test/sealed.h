extern "C" guint __real_webkit_get_minor_version();
extern "C" guint __wrap_webkit_get_minor_version() {
  return g_strcmp0(g_getenv("LIQUID_WEB_TEST"), "old") ? __real_webkit_get_minor_version() : 50;
}

static WebKitWebView* sealed(Web& web, bool network = false, bool scripts = true,
                             const char* channel = "LiquidPreview") {
  events.clear();
  bool ready = false;
  web.sealed(-1, network, scripts, channel, [&](const char* error) {
    if (error) g_error("%s", error);
    ready = true;
  });
  WAIT(ready);
  auto page = web.pages.at(-1);
  g_assert(webkit_web_view_is_ephemeral(page));
  g_assert(webkit_web_context_get_sandbox_enabled(webkit_web_view_get_context(page)));
  return page;
}

static void load(WebKitWebView* page, const std::string& html) {
  webkit_web_view_load_html(page, html.c_str(), nullptr);
  WAIT(saw("loaded "));
}

static std::string read_file(const std::string& path) {
  g_autofree char* text = nullptr;
  gsize size;
  g_assert(g_file_get_contents(path.c_str(), &text, &size, nullptr));
  return {text, size};
}

static void check_sealed(Web& web, const std::string& test) {
  if (test == "refused") {
    std::string reason;
    web.sealed(-1, false, true, "LiquidPreview", [&](const char* why) {
      if (why) reason = why;
    });
    g_assert(web.pages.empty() && !reason.empty());
    g_assert((reason == "wayland") == !g_strcmp0(g_getenv("LIQUID_WEB_TEST"), "refused"));
    return;
  }
  if (test == "render") {
    auto page = sealed(web, true, true, "LiquidRenderSize");
    auto port = base.substr(base.rfind(':'));
    load(page, "<script>LiquidRenderSize.postMessage('80')</script><img src=" + base +
                   "a><img src=http://localhost" + port + "b><img src=http://127.0.0.2" + port + "c>");
    WAIT(saw("said 80"));
    std::sort(requests.begin(), requests.end());
    g_assert((requests == std::vector<std::string>{"/a", "/b"}));
    script(page, "location.href='" + base + "leave';0");
    pause_ms(200);
    g_assert(requests.size() == 2);
    return;
  }
  if (test == "limits") {
    auto page = sealed(web);
    web.loadHtml(-1, "<script>LiquidPreview.postMessage('x'.repeat(16777217))</script>");
    WAIT(saw("gone preview-too-large"));
    web.close(-1);
    page = sealed(web);
    bool ended = false;
    g_signal_connect(page, "web-process-terminated",
                     G_CALLBACK(+[](WebKitWebView*, WebKitWebProcessTerminationReason reason, bool* ended) {
                       *ended = reason == WEBKIT_WEB_PROCESS_TERMINATED_BY_API;
                     }),
                     &ended);
    webkit_web_view_load_html(page, "<script>LiquidPreview.postMessage('begun');while(true){}</script>",
                              nullptr);
    WAIT(saw("said begun"));
    web.close(-1);
    WAIT(ended);
    return;
  }
  if (test == "storage") {
    auto page = sealed(web);
    load(page, R"(<script>
      let failures=0;
      for(const check of [()=>localStorage.length,()=>indexedDB.open('db'),()=>sessionStorage.length])
        try{check()}catch(e){if(e.name==='SecurityError')failures++}
      const report=s=>LiquidPreview.postMessage(s);
      alert('test');
      if(!confirm('test') && prompt('test')===null && !open('about:blank'))report('dismissed');
      if(!navigator.geolocation)report('denied');
      else navigator.geolocation.getCurrentPosition(()=>report('allowed'),e=>report(e.code===1?'denied':'error'));
      report([origin,document.cookie,failures,typeof RTCPeerConnection].join(':'))
      </script>)");
    WAIT(saw("said null::3:undefined") && saw("said dismissed") && saw("said denied"));
    script(page, "const f=document.createElement('input');f.type='file';f.click();"
                 "const a=document.createElement('a');a.href='data:text/plain,test';a.download='note.txt';a.click();0");
    pause_ms(200);
    g_assert(windows(gtk_widget_get_toplevel(GTK_WIDGET(page))).empty());
    for (auto& event : events) g_assert(event.find("out ") != 0 && event.find("upload ") != 0);
    g_assert(!web.takePress(-1));
    gtk_widget_show(GTK_WIDGET(page));
    WAIT(gtk_widget_get_mapped(GTK_WIDGET(page)));
    key(page, GDK_KEY_a);
    g_assert(!web.takePress(-2));
    g_assert(web.takePress(-1));
    g_assert(!web.takePress(-1));
    web.close(-1);
    page = sealed(web, false, false, "");
    load(page, "<title>safe</title><script>document.title='unsafe'</script>");
    g_assert(script(page, "document.title") == "safe");
    events.clear();
    web.loadHtml(-1, "<title>next</title>");
    WAIT(saw("loaded "));
    g_assert(script(page, "document.title") == "next");
    return;
  }
  int connections = 0;
  g_autoptr(GSocketService) listener = g_socket_service_new();
  g_signal_connect(listener, "incoming",
                   G_CALLBACK(+[](GSocketService*, GSocketConnection*, GObject*, int* count) -> gboolean {
                     ++*count;
                     return TRUE;
                   }),
                   &connections);
  g_autoptr(GInetAddress) loopback = g_inet_address_new_loopback(G_SOCKET_FAMILY_IPV4);
  g_autoptr(GSocketAddress) address = g_inet_socket_address_new(loopback, 0);
  g_autoptr(GSocketAddress) bound = nullptr;
  g_assert(g_socket_listener_add_address(G_SOCKET_LISTENER(listener), address, G_SOCKET_TYPE_STREAM,
                                         G_SOCKET_PROTOCOL_TCP, nullptr, &bound, nullptr));
  auto port = g_inet_socket_address_get_port(G_INET_SOCKET_ADDRESS(bound));
  g_assert(port);
  auto page = sealed(web);
  std::string html = "<!doctype html><body><script>const away='http://127.0.0.1:" + std::to_string(port) +
                     "/';const report=s=>LiquidPreview.postMessage(s);";
  bool packed = test == "office" || test == "pdf";
  if (packed || test == "book" || test == "diagram") {
    std::string sources = packed ? " blob: 'wasm-unsafe-eval'" : "";
    html = "<!doctype html><meta http-equiv=Content-Security-Policy content=\"default-src 'none'; "
           "script-src 'nonce-YWJj'" + sources + "; style-src 'unsafe-inline'; img-src blob: data:; "
           "font-src blob: data:; worker-src " + (packed ? "blob:" : "'none'") +
           "; base-uri 'none'; form-action 'none'\"><body><script nonce=YWJj>const report=s=>LiquidPreview.postMessage(s);";
    std::string files = test == "office"
                            ? "crypt xml external_url workbook word_parts office_lock office_archive office"
                        : test == "pdf"  ? "office pdf"
                        : test == "book" ? "image_size epub_media epub reader"
                                         : "pele mermaid";
    std::istringstream names("seal unpack " + files);
    for (std::string name; names >> name;) html += read_file("../assets/previews/" + name + ".js") + "\n";
    if (test == "pdf") {
      html += "const port=" + std::to_string(port) + ";";
    } else if (test != "diagram") {
      gtk_widget_set_size_request(GTK_WIDGET(page), 640, 480);
      gtk_widget_show(GTK_WIDGET(page));
      html += "const bytes=fromBase64('" + read_file(std::string(g_get_home_dir()) + "/file") + "');";
    }
    html += "sealPage(\"" + sources + "\");" + read_file("test/" + test + ".js");
    load(page, html + "</script>");
    if (packed) {
      size_t at = 0;
      WAIT(([&] {
        while (at < events.size()) {
          auto event = events[at++];
          if (event.find("said part:") != 0) continue;
          auto path = event.substr(10);
          g_assert(test == "pdf" ? path == "previews/pdf.pack" : std::regex_match(
              path, std::regex("(viewer/[a-z_]+\\.js|engine/docx\\.pack|fonts/"
                               "[a-zA-Z0-9_-]+\\.[ot]tf\\.zst|previews/(external_url|image_size)\\.js)")));
          auto bytes = read_file("../assets/" + (path.find("previews/") == 0 ? path : "office/" + path));
          g_autofree char* encoded =
              g_base64_encode(reinterpret_cast<const guchar*>(bytes.data()), bytes.size());
          auto call = "engine.part('" + path + "','" + encoded + "');";
          webkit_web_view_evaluate_javascript(page, call.c_str(), -1, nullptr, nullptr, nullptr, nullptr,
                                              nullptr);
        }
        return saw(test == "pdf" ? "said read" : "said pages:1");
      })());
    } else if (test == "book") {
      WAIT(saw("said clean") && saw("may about:blank#link-0"));
    } else {
      WAIT(saw("said drawn"));
    }
  } else {
    load(page, html + R"JS(
      async function reach(url) {
        const ws=new Promise(done=>{
          try{const socket=new WebSocket(url.replace('http','ws'));socket.onerror=()=>done(false);socket.onopen=()=>done(true)}
          catch{done(false)}
        });
        const ok=()=>true, blocked=()=>false;
        return [await fetch(url).then(ok,blocked),await import(url+'a.js').then(ok,blocked),await ws].join(',');
      }
      const worker=new Worker(URL.createObjectURL(new Blob(['('+reach+')("'+away+'").then(postMessage.bind(self))'],{type:'text/javascript'})));
      worker.onmessage=e=>report('worker '+e.data);
      reach(away).then(s=>report('page '+s))
      </script>)JS");
    WAIT(saw("said page false,false,false") && saw("said worker false,false,false"));
  }
  pause_ms(200);
  g_assert_cmpint(connections, ==, 0);
  g_print("%s: %d connections\n", test.c_str(), connections);
  web.close(-1);
  page = sealed(web, true, true, "LiquidRenderSize");
  load(page, "<img src=http://127.0.0.1:" + std::to_string(port) + "/>");
  WAIT(connections > 0);
  g_print("Positive control connected\n");
}
