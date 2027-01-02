#include "../runner/sound.h"
#include "../runner/web.h"

#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <regex>
#include <sstream>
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
  if (e.reload) events.push_back("reload " + e.url);
  if (e.committed) events.push_back("commit " + e.url);
  if (!answer) return;
  if (e.what == "dialog") {
    g_assert(e.url == base + "home");
    if (e.kind == "prompt") g_assert(e.before == "start");
    g_idle_add([](gpointer data) -> gboolean {
      std::unique_ptr<Answer> reply(static_cast<Answer*>(data));
      (*reply)(false, "typed");
      return G_SOURCE_REMOVE;
    }, new Answer(answer));
    return;
  }
  if (e.id == 1) g_assert(e.main == (e.url != base + "frame" && e.url != base + "blocked"));
  if (e.url == base + "late")
    pending = answer;
  else
    answer(e.url != base + "blocked", nullptr);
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

static std::string script(WebKitWebView* page, const std::string& code) {
  std::string answer;
  webkit_web_view_evaluate_javascript(
      page, code.c_str(), -1, nullptr, nullptr, nullptr,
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
  static guint32 time = 0;
  auto event = gdk_event_new(GDK_KEY_PRESS);
  event->key.time = ++time;
  event->key.window = GDK_WINDOW(g_object_ref(gtk_widget_get_window(widget)));
  event->key.keyval = value;
  event->key.state = state;
  event->key.hardware_keycode = 9;
  auto seat = gdk_display_get_default_seat(gtk_widget_get_display(widget));
  gdk_event_set_device(event, gdk_seat_get_keyboard(seat));
  gtk_widget_event(widget, event);
  gdk_event_free(event);
}

#include "sealed.h"
#include "desktop.h"

int main(int argc, char** argv) {
  Web::prepare();
  if (!strcmp(argv[2], "crash")) {
    g_print("%s", g_get_user_cache_dir());
    std::fflush(stdout);
    std::_Exit(1);
  }
  if (!strcmp(argv[2], "environment")) {
    g_autoptr(GSubprocess) slow =
        g_subprocess_new(G_SUBPROCESS_FLAGS_NONE, nullptr, "/bin/sleep", "30", nullptr);
    g_assert(slow && !wait_for_web_probe(slow, 50));
    g_assert(g_subprocess_wait(slow, nullptr, nullptr) && g_subprocess_get_if_signaled(slow));
    g_auto(GStrv) env = g_app_launch_context_get_environment(Web::launcher().applications);
    g_autofree char* cache = g_build_filename(g_get_home_dir(), "cache", nullptr);
    g_assert_cmpstr(g_environ_getenv(env, "XDG_CACHE_HOME"), ==, cache);
    g_assert_cmpstr(g_getenv("MESA_SHADER_CACHE_DIR"), ==, cache);
    g_assert_null(g_environ_getenv(env, "MESA_SHADER_CACHE_DIR"));
    g_assert_null(g_environ_getenv(env, "GST_REGISTRY_1_0"));
    g_assert_cmpstr(g_environ_getenv(env, "GST_DEBUG_FILE"), ==, "");
    g_autoptr(GSubprocess) child = g_subprocess_launcher_spawn(Web::launcher().programs, nullptr, "/bin/sh", "-ec",
                                                               R"(test "$XDG_CACHE_HOME" = "$HOME/cache"
           test "$GST_REGISTRY" = "$HOME/registry"
           test "${GST_REGISTRY_1_0-unset}" = unset
           test "${GST_DEBUG_FILE-unset}" = ""
           test "$GST_PLUGIN_PATH" = "$HOME/plugins")",
                                                               nullptr);
    g_assert(child && g_subprocess_wait_check(child, nullptr, nullptr));
    return 0;
  }
  gtk_init(&argc, &argv);
  if (!strcmp(argv[2], "sound")) {
    g_assert(play_tone());
    return 0;
  }
  auto server = soup_server_new(nullptr, nullptr);
  soup_server_add_handler(server, nullptr, serve, nullptr, nullptr);
  g_assert(soup_server_listen_local(server, 0, SOUP_SERVER_LISTEN_IPV4_ONLY, nullptr));
  base = g_uri_to_string((GUri*)soup_server_get_uris(server)->data);
  if (!strcmp(argv[2], "render")) {
    g_autoptr(GInetAddress) other = g_inet_address_new_from_string("127.0.0.2");
    g_autoptr(GSocketAddress) address =
        g_inet_socket_address_new(other, std::stoi(base.substr(base.rfind(':') + 1)));
    g_assert(soup_server_listen(server, address, static_cast<SoupServerListenOptions>(0), nullptr));
  }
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
  if (test != "memory" && test != "navigation" && test != "keys" && test != "stores" && test != "windows") {
    if (test == "mounts" || test == "media" || test == "primary")
      desktop(web, test);
    else
      check_sealed(web, test);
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
    events.clear();
    webkit_web_view_reload(page);
    WAIT(saw("reload " + base + "cleared") && saw("commit " + base + "cleared") &&
         !webkit_web_view_is_loading(page));
    script(page,
           "let file=document.createElement('input'); file.type='file'; document.body.append(file); "
           "file.click();0");
    WAIT(saw("upload " + base + "cleared"));
    for (auto source : {"'data:text/plain,x'", "URL.createObjectURL(new Blob(['x']))"}) {
      events.clear();
      script(page, std::string("{let a=document.createElement('a');a.download='x';a.href=") +
                       source + ";document.body.append(a);a.click()}0");
      WAIT(saw("out " + base + "clearedDownload"));
    }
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
    script(page, "localStorage.kept='yes';0");
    web.close(4);
    for (int attempt = 0; attempt < 2; ++attempt) {
      done = false;
      web.remove(store, [&](const char* error) {
        g_assert_null(error);
        done = true;
      });
      WAIT(done);
    }
    page = open(web, 4, store, "empty");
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
  pending(true, nullptr);
  auto page = open(web, 1, store, "start");
  pause_ms(250);
  g_assert((requests == std::vector<std::string>{"/start", "/home", "/frame"}));
  for (auto path : {"start", "home", "frame", "blocked"}) g_assert(saw("may " + base + path));
  g_assert(saw("at " + base + "home") && !saw("at " + base + "blocked"));
  g_assert(windows(window).empty() && !saw("out " + base + "unasked"));
  if (test == "navigation") {
    g_assert(script(page,
                    "alert('notice'); "
                    "[confirm('yes'),prompt('value','start'),"
                    "document.fullscreenEnabled??document.webkitFullscreenEnabled??false, "
                    "Object.keys(window.webkit?.messageHandlers??{}).length].join()") == "true,typed,false,0");
    g_assert(saw("dialog " + base + "homenotice"));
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
    events.clear();
    key(page, value, state);
    g_assert_cmpuint(received, ==, value);
    g_assert(gtk_widget_has_focus(web.flutter));
    g_assert(!saw("left ") && !web.pressed);
  }
  gtk_widget_set_can_focus(GTK_WIDGET(page), TRUE);
  gtk_widget_grab_focus(GTK_WIDGET(page));
  script(page, "var before=onkeydown;onkeydown=null;0");
  key(page, GDK_KEY_b);
  g_assert(web.pressed);
  web.pressed = 0;
  WAIT(received == GDK_KEY_b);
  g_assert(!web.pressed);
  script(page, "dispatchEvent(new Event('touchstart'));0");
  g_assert(!web.pressed);
  auto touch = gdk_event_new(GDK_TOUCH_BEGIN);
  auto stop = g_signal_connect(page, "event",
                               G_CALLBACK(+[](GtkWidget*, GdkEvent*, gpointer) -> gboolean { return TRUE; }),
                               nullptr);
  gboolean handled = FALSE;
  touch->touch.send_event = TRUE;
  g_signal_emit_by_name(page, "event", touch, &handled);
  g_assert(!web.pressed);
  touch->touch.send_event = FALSE;
  g_signal_emit_by_name(page, "event", touch, &handled);
  g_assert(web.pressed == 1);
  web.pressed = 0;
  g_signal_handler_disconnect(page, stop);
  gdk_event_free(touch);
  script(page, "onkeydown=before;0");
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
