#include "../runner/web.h"

#include <algorithm>
#include <vector>

static std::vector<std::string> events, requests;
static std::string base;
static const char* store = "6C697175-6964-7765-abcd-0123456789ab";
static const char* other = "6C697175-6964-7765-abcd-0123456789ac";
static Answer pending;

static void serve(SoupServer*, SoupServerMessage* msg, const char* path, GHashTable*, gpointer) {
  requests.push_back(path);
  std::string url(path);
  if (url == "/start" || url == "/frame") {
    soup_server_message_set_redirect(msg, 302, url == "/start" ? "/home" : "/blocked");
    return;
  }
  std::string html = "<b>here</b>";
  if (url == "/home") {
    std::string inside = "http://localhost:" + base.substr(base.rfind(':') + 1);
    html = "<iframe src=/frame></iframe><img src=" + inside +
           "image>"
           "<script>fetch('" +
           inside +
           "fetch',{mode:'no-cors'});"
           "open('/unasked','u','width=400');open('/unasked');"
           "onkeydown=e=>{e.preventDefault();document.title=e.key}</script>";
  }
  if (url == "/file")
    soup_message_headers_append(soup_server_message_get_response_headers(msg), "Content-Disposition",
                                "attachment; filename=rows.csv");
  soup_server_message_set_status(msg, 200, nullptr);
  soup_server_message_set_response(msg, "text/html", SOUP_MEMORY_COPY, html.data(), html.size());
}

template <typename F>
static void wait_for(F done, int line) {
  auto end = g_get_monotonic_time() + 15 * G_TIME_SPAN_SECOND;
  while (!done()) {
    if (g_get_monotonic_time() > end) g_error("Timed out at line %d", line);
    g_main_context_iteration(nullptr, FALSE);
    g_usleep(1000);
  }
}
#define WAIT(test) wait_for([&] { return (test); }, __LINE__)

static void pause_ms(int ms) {
  auto end = g_get_monotonic_time() + ms * 1000;
  WAIT(g_get_monotonic_time() > end);
}

static bool saw(std::string event) { return std::find(events.begin(), events.end(), event) != events.end(); }

static void tell(const Event& e, Answer answer) {
  auto event = e.what + " " + e.url + e.file + e.why;
  g_print("%ld %s%s\n", e.id, e.main ? "main " : "", event.c_str());
  events.push_back(event);
  if (!answer) return;
  if (e.id == 1) g_assert(e.main == (e.url != base + "frame" && e.url != base + "blocked"));
  if (e.url == base + "late")
    pending = answer;
  else
    answer(e.url != base + "blocked");
}

static WebKitWebView* open(Web& web, int id, const char* name, const char* path) {
  bool ready = false;
  web.open(id, name, [&](const char* error) {
    if (error) g_error("%s", error);
    ready = true;
  });
  WAIT(ready);
  auto page = web.pages.at(id);
  g_assert(webkit_web_context_get_sandbox_enabled(webkit_web_view_get_context(page)));
  gtk_widget_set_size_request(GTK_WIDGET(page), 480, 300);
  gtk_widget_show(GTK_WIDGET(page));
  webkit_web_view_load_uri(page, (base + path).c_str());
  if (strcmp(path, "late")) WAIT(!webkit_web_view_is_loading(page) && webkit_web_view_get_uri(page));
  return page;
}

static std::string script(WebKitWebView* page, const char* code) {
  std::string answer;
  webkit_web_view_evaluate_javascript(
      page, code, -1, nullptr, nullptr, nullptr,
      [](GObject* object, GAsyncResult* result, gpointer user) {
        g_autoptr(GError) error = nullptr;
        g_autoptr(JSCValue) value =
            webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(object), result, &error);
        if (error) g_error("%s", error->message);
        g_autofree char* text = jsc_value_to_string(value);
        *static_cast<std::string*>(user) = text;
      },
      &answer);
  WAIT(!answer.empty());
  g_print("script: %s\n", answer.c_str());
  return answer;
}

static std::vector<GtkWidget*> windows(GtkWidget* parent) {
  std::vector<GtkWidget*> result;
  g_autoptr(GList) list = gtk_window_list_toplevels();
  for (auto item = list; item; item = item->next) {
    auto window = GTK_WINDOW(item->data);
    if (gtk_window_get_transient_for(window) == GTK_WINDOW(parent) &&
        gtk_widget_get_visible(GTK_WIDGET(window)))
      result.push_back(GTK_WIDGET(window));
  }
  return result;
}

static void key(WebKitWebView* page, guint value, guint state = 0) {
  auto widget = GTK_WIDGET(page);
  auto event = gdk_event_new(GDK_KEY_PRESS);
  event->key.window = GDK_WINDOW(g_object_ref(gtk_widget_get_window(widget)));
  event->key.keyval = value;
  event->key.state = state;
  event->key.hardware_keycode = 9;
  auto seat = gdk_display_get_default_seat(gtk_widget_get_display(widget));
  gdk_event_set_device(event, gdk_seat_get_keyboard(seat));
  gtk_widget_event(widget, event);
  gdk_event_free(event);
}

int main(int argc, char** argv) {
  gtk_init(&argc, &argv);
  auto server = soup_server_new(nullptr, nullptr);
  soup_server_add_handler(server, nullptr, serve, nullptr, nullptr);
  g_assert(soup_server_listen_local(server, 0, SOUP_SERVER_LISTEN_IPV4_ONLY, nullptr));
  base = g_uri_to_string((GUri*)soup_server_get_uris(server)->data);
  auto window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  auto layout = GTK_LAYOUT(gtk_layout_new(nullptr, nullptr));
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(layout));
  gtk_widget_show_all(window);
  gtk_window_resize(GTK_WINDOW(window), 800, 600);
  gtk_window_present(GTK_WINDOW(window));
  Web web(layout, argv[1], tell);
  web.flutter = GTK_WIDGET(layout);
  gtk_widget_set_can_focus(web.flutter, TRUE);
  std::string test = argv[2];
  if (test == "fractions") {
    g_autofree char* page = nullptr;
    g_assert(g_file_get_contents("../assets/previews/app_page.js", &page, nullptr, nullptr));
    std::string source = std::string(page) + R"js(
      const CONTROLS = '';
      function dressControls() {}
      const app = appPage({height: 300, around: {theme: {}}}, () => {});
      const number = value => ({type: 'mn', children: [value]});
      app.take({tree: {type: 'div', css: {version: 1, sheets: [
        'article{display:flow-root}article>div{height:240vh}section{margin-block-start:-220vh;height:80px}'
      ]}, children: [
        {type: 'math', children: [{type: 'mfrac', children: [number('3'), number('8')]}]},
        {type: 'article', children: [{type: 'div'}, {type: 'section'}]}
      ]}});
      document.title = 'ready';
    )js";
    web.open_app(-1, source, [](const char* error) { g_assert_null(error); });
    auto view = web.pages.at(-1);
    gtk_widget_set_size_request(GTK_WIDGET(view), 480, 540);
    gtk_widget_show(GTK_WIDGET(view));
    WAIT(!g_strcmp0(webkit_web_view_get_title(view), "ready"));
    g_assert(script(view, R"js(
      (() => {
        const [top, bottom] = document.querySelectorAll('mfrac > mn');
        return !!bottom && top.textContent === '3' && bottom.textContent === '8' &&
          top.getBoundingClientRect().bottom <= bottom.getBoundingClientRect().top;
      })()
    )js") == "true");
    g_assert(script(view, "document.querySelector('article').offsetHeight") == "140");
    return 0;
  }
  if (test == "controls") {
    g_autofree char* controls = nullptr;
    g_assert(g_file_get_contents("../assets/previews/app_controls_linux.js", &controls, nullptr, nullptr));
    std::string source = std::string(controls) + R"js(
      function mendSheets() {}
      function appSurface() {
        document.body.innerHTML = '<input type="week" value="2026-W15"><input type="range" style="writing-mode:vertical-lr;direction:rtl;width:28px;height:130px">';
        dressControls(document.body);
        document.title = 'ready';
      }
    )js";
    web.open_app(-1, source, [](const char* error) { g_assert_null(error); });
    auto view = web.pages.at(-1);
    gtk_widget_set_size_request(GTK_WIDGET(view), 480, 300);
    gtk_widget_show(GTK_WIDGET(view));
    WAIT(!g_strcmp0(webkit_web_view_get_title(view), "ready"));
    g_assert(script(view, "document.querySelector('input').offsetWidth >= 90") == "true");
    g_assert(script(view, R"js(
      (() => {
        const input = document.querySelector('input');
        input.focus();
        input.select();
        return input.value === '2026-W15' && input.selectionStart === 0 && input.selectionEnd === 8;
      })()
    )js") == "true");
    g_assert(script(view, R"js(
      [0,50,100].every(n => {
        const input = document.querySelector('[type=range]');
        input.value = n;
        input.dispatchEvent(new Event('input'));
        const fill = getComputedStyle(input).backgroundImage;
        return fill.includes('to top') && fill.includes(n + '%');
      })
    )js") == "true");
    g_assert(script(view, R"js(
      (() => {
        const probe = document.body.appendChild(document.createElement('div'));
        probe.style.cssText = 'font: 16px/20.5px serif';
        probe.innerHTML = 'x<br>'.repeat(20);
        return Math.abs(probe.getBoundingClientRect().height - 410) < 1;
      })()
    )js") == "true");
    return 0;
  }
  if (test == "apps") {
    auto site = open(web, 1, store, "home-page");
    std::string source = "function appSurface(tell){document.title='ready';return {}}";
    for (int id : {-1, -2}) {
      web.open_app(id, source, [](const char* error) { g_assert_null(error); });
      auto view = web.pages.at(id);
      g_assert(webkit_web_view_is_ephemeral(view));
      auto context = webkit_web_view_get_context(view);
      g_assert(webkit_web_context_get_sandbox_enabled(context));
      g_assert(context != webkit_web_view_get_context(site));
      if (id == -2) g_assert(context != webkit_web_view_get_context(web.pages.at(-1)));
      WAIT(!g_strcmp0(webkit_web_view_get_title(view), "ready"));
      script(view, ("new Image().src='" + base + "picture';location.href='" + base + "page';0").c_str());
    }
    pause_ms(400);
    g_assert(requests == std::vector<std::string>{"/home-page"});
    webkit_web_view_terminate_web_process(web.pages.at(-1));
    WAIT(saw("gone crash"));
    web.close(-1);
    g_assert(script(web.pages.at(-2), "document.title") == "ready");
    web.close(-2);
    g_assert(web.pages.size() == 1 && web.stores.size() == 1);
    return 0;
  }
  if (test == "memory") {
    Web small(layout, argv[1], tell, 1);
    open(small, 6, "6C697175-6964-7765-abcd-0123456789ad", "memory");
    auto start = g_get_monotonic_time();
    WAIT(saw("gone memory"));
    g_assert(g_get_monotonic_time() - start < 2 * G_TIME_SPAN_SECOND);
    return 0;
  }
  if (test == "windows") {
    auto page = open(web, 4, store, "cleared");
    script(page,
           "let file=document.createElement('input'); file.type='file'; document.body.append(file); "
           "file.click();0");
    WAIT(saw("upload " + base + "cleared"));
    script(page, "location.href='/file';0");
    WAIT(saw("out " + base + "filerows.csv"));
    script(page, "open('/outside','_blank');0");
    WAIT(saw("out " + base + "outside"));
    g_assert(std::find(requests.begin(), requests.end(), "/outside") == requests.end());
    script(page, "open('/blocked','first','width=430,height=400');0");
    WAIT(saw("may " + base + "blocked"));
    WAIT(windows(window).empty());
    script(page, "w=open('/login','login','width=430,height=400');0");
    WAIT(windows(window).size() == 1 &&
         !g_strcmp0(gtk_window_get_title(GTK_WINDOW(windows(window).front())), "127.0.0.1"));
    script(page, "w.location='about:blank';0");
    pause_ms(250);
    g_assert(script(page, "w.location.pathname") == "/login");
    for (int i = 0; i < 4; i++) script(page, "open('/login','_blank','width=420,height=300');0");
    pause_ms(500);
    g_assert(windows(window).size() == 3);
    web.close(4);
    g_assert(windows(window).empty());
    return 0;
  }
  if (test == "stores") {
    auto page = open(web, 1, store, "first");
    script(page, "document.cookie='signed=in;max-age=9999';localStorage.kept='yes';0");
    const char* read = "'data:'+document.cookie+(localStorage.kept ?? '')";
    auto second = open(web, 2, other, "second");
    g_assert(script(second, read) == "data:");
    script(second, "document.cookie='other=yes;max-age=9999';0");
    web.close(1);
    page = open(web, 3, store, "again");
    g_assert(script(page, read) == "data:signed=inyes");
    script(page, "location.href='/%ff';0");
    WAIT(saw("at " + base + "%ff"));
    web.close(3);
    bool done = false;
    web.clear(store, [&](const char* error) {
      g_assert_null(error);
      done = true;
    });
    WAIT(done);
    page = open(web, 4, store, "cleared");
    g_assert(script(page, read) == "data:" && script(second, read) == "data:other=yes");
    auto hung = open(web, 5, other, "hang");
    webkit_web_view_evaluate_javascript(hung, "while(true){}", -1, nullptr, nullptr, nullptr, nullptr,
                                        nullptr);
    pause_ms(200);
    web.close(5);
    g_assert(script(second, read) == "data:other=yes");
    webkit_web_view_terminate_web_process(second);
    WAIT(saw("gone crash"));
    web.close(2);
    return 0;
  }
  g_assert(!web.context("6C697175-6964-7765-../../x"));
  bool cancelled = false;
  web.open(9, store, [&](const char* error) { cancelled = error != nullptr; });
  web.close(9);
  WAIT(cancelled);
  open(web, 8, store, "late");
  WAIT(bool(pending));
  web.close(8);
  pending(true);
  auto page = open(web, 1, store, "start");
  pause_ms(250);
  g_assert((requests == std::vector<std::string>{"/start", "/home", "/frame"}));
  for (auto path : {"start", "home", "frame", "blocked"}) g_assert(saw("may " + base + path));
  g_assert(saw("at " + base + "home") && !saw("at " + base + "blocked"));
  g_assert(windows(window).empty() && !saw("out " + base + "unasked"));
  if (test == "navigation") {
    g_assert(script(page,
                    "alert('none'); "
                    "[confirm('no'),document.fullscreenEnabled??document.webkitFullscreenEnabled??false, "
                    "Object.keys(window.webkit?.messageHandlers??{}).length].join()") == "false,false,0");
    g_signal_connect(page, "permission-request",
                     G_CALLBACK(+[](WebKitWebView*, WebKitPermissionRequest*, gpointer) -> gboolean {
                       g_error("unexpected permission");
                     }),
                     nullptr);
    script(page,
           "navigator.geolocation.getCurrentPosition(()=>document.title='yes',()=>document.title='no');0");
    WAIT(!g_strcmp0(webkit_web_view_get_title(page), "no"));
    return 0;
  }
  script(page,
         "let f=document.createElement('iframe'), a=document.createElement('a'); f.name=a.target='f'; "
         "a.href='/frame'; document.body.append(f,a); a.click(); print();0");
  pause_ms(500);
  g_assert(!gtk_widget_has_focus(GTK_WIDGET(page)) && windows(window).empty());
  gtk_widget_set_can_focus(GTK_WIDGET(page), TRUE);
  gtk_widget_grab_focus(GTK_WIDGET(page));
  WAIT(saw("entered "));
  web.events = gtk_event_box_new();
  gtk_layout_put(layout, web.events, 500, 300);
  gtk_widget_show(web.events);
  int outside = 0;
  g_signal_connect(web.events, "scroll-event",
                   G_CALLBACK(+[](GtkWidget*, GdkEventScroll*, int* count) -> gboolean {
                     ++*count;
                     return TRUE;
                   }),
                   &outside);
  auto wheel = [&](guint time, GdkScrollDirection direction = GDK_SCROLL_DOWN, bool stop = false) {
    auto widget = GTK_WIDGET(page);
    auto event = gdk_event_new(GDK_SCROLL);
    event->scroll.window = GDK_WINDOW(g_object_ref(gtk_widget_get_window(widget)));
    event->scroll.direction = direction;
    event->scroll.is_stop = stop;
    event->scroll.delta_y = stop ? 0 : 1;
    event->scroll.time = time;
    event->scroll.x = event->scroll.y = 25;
    auto seat = gdk_display_get_default_seat(gtk_widget_get_display(widget));
    gdk_event_set_device(event, gdk_seat_get_pointer(seat));
    gtk_widget_event(widget, event);
    gdk_event_free(event);
    pause_ms(350);
  };
  script(page,
         "document.body.style.height='800px';"
         "scrollTo(0,document.scrollingElement.scrollHeight-innerHeight-5);0");
  wheel(1000);
  g_assert(script(page, "scrollY+innerHeight==document.scrollingElement.scrollHeight") == "true");
  wheel(1030);
  g_assert_cmpint(outside, ==, 0);
  wheel(1800);
  g_assert_cmpint(outside, ==, 1);
  wheel(1830);
  g_assert_cmpint(outside, ==, 2);
  script(page, "scrollBy(0,-5);0");
  wheel(2500, GDK_SCROLL_SMOOTH);
  wheel(2515, GDK_SCROLL_SMOOTH);
  wheel(2530, GDK_SCROLL_SMOOTH, true);
  g_assert_cmpint(outside, ==, 2);
  wheel(2600, GDK_SCROLL_SMOOTH);
  g_assert_cmpint(outside, ==, 3);
  wheel(2615, GDK_SCROLL_SMOOTH, true);
  g_assert_cmpint(outside, ==, 4);
  guint received = 0;
  g_signal_connect(web.flutter, "key-press-event",
                   G_CALLBACK(+[](GtkWidget*, GdkEventKey* event, guint* received) -> gboolean {
                     *received = event->keyval;
                     return TRUE;
                   }),
                   &received);
  key(page, GDK_KEY_c, GDK_CONTROL_MASK);
  g_assert(gtk_widget_has_focus(GTK_WIDGET(page)) && !received);
  for (guint value : {GDK_KEY_q, GDK_KEY_w, GDK_KEY_k, GDK_KEY_t, GDK_KEY_Tab, GDK_KEY_ISO_Left_Tab,
                      GDK_KEY_Page_Down, GDK_KEY_Page_Up, GDK_KEY_F11}) {
    gtk_widget_set_can_focus(GTK_WIDGET(page), TRUE);
    gtk_widget_grab_focus(GTK_WIDGET(page));
    guint state = value == GDK_KEY_F11 ? 0 : GDK_CONTROL_MASK;
    if (value == GDK_KEY_ISO_Left_Tab) state |= GDK_SHIFT_MASK;
    key(page, value, state);
    g_assert_cmpuint(received, ==, value);
    g_assert(gtk_widget_has_focus(web.flutter));
  }
  gtk_widget_set_can_focus(GTK_WIDGET(page), TRUE);
  gtk_widget_grab_focus(GTK_WIDGET(page));
  events.clear();
  key(page, GDK_KEY_Escape);
  WAIT(!g_strcmp0(webkit_web_view_get_title(page), "Escape"));
  g_assert(gtk_widget_has_focus(GTK_WIDGET(page)));
  key(page, GDK_KEY_Escape);
  WAIT(saw("left ") && !gtk_widget_has_focus(GTK_WIDGET(page)));
  auto enter = [&] {
    gtk_widget_set_can_focus(GTK_WIDGET(page), TRUE);
    gtk_widget_grab_focus(GTK_WIDGET(page));
    g_assert(gtk_widget_has_focus(GTK_WIDGET(page)));
    events.clear();
  };
  enter();
  g_signal_connect(web.flutter, "button-press-event",
                   G_CALLBACK(+[](GtkWidget* outside, GdkEvent*, gpointer) -> gboolean {
                     gtk_widget_grab_focus(outside);
                     return TRUE;
                   }),
                   nullptr);
  auto press = gdk_event_new(GDK_BUTTON_PRESS);
  press->button.window = GDK_WINDOW(g_object_ref(gtk_widget_get_window(web.flutter)));
  auto seat = gdk_display_get_default_seat(gtk_widget_get_display(web.flutter));
  gdk_event_set_device(press, gdk_seat_get_pointer(seat));
  gtk_main_do_event(press);
  gdk_event_free(press);
  g_assert(gtk_widget_has_focus(web.flutter) && !gtk_widget_get_can_focus(GTK_WIDGET(page)));
  g_print("a press outside: %s\n", saw("left ") ? "told left" : "quiet");
  bool quiet = !saw("left ");
  enter();
  gtk_widget_hide(GTK_WIDGET(page));
  g_print("a hidden page: %s\n", gtk_widget_has_focus(web.flutter) ? "keys go on" : "keys go nowhere");
  g_assert(quiet && gtk_widget_has_focus(web.flutter));
}
