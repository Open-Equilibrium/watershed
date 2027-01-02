#include "web.h"

#include <glib/gstdio.h>
#include <gdk/gdkwayland.h>

#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>

#include <filesystem>
#include <set>
#include <tuple>

bool wait_for_web_probe(GSubprocess* probe, guint milliseconds) {
  g_autoptr(GMainContext) context = g_main_context_new();
  g_autoptr(GCancellable) cancel = g_cancellable_new();
  g_autoptr(GSource) timer = g_timeout_source_new(milliseconds);
  g_source_set_callback(timer, [](gpointer data) -> gboolean {
    g_cancellable_cancel(G_CANCELLABLE(data));
    return G_SOURCE_REMOVE;
  }, cancel, nullptr);
  g_source_attach(timer, context);
  g_main_context_push_thread_default(context);
  GAsyncResult* result = nullptr;
  g_subprocess_wait_check_async(probe, cancel, [](GObject*, GAsyncResult* answer, gpointer data) {
    *static_cast<GAsyncResult**>(data) = G_ASYNC_RESULT(g_object_ref(answer));
  }, &result);
  while (!result) g_main_context_iteration(context, TRUE);
  g_main_context_pop_thread_default(context);
  g_source_destroy(timer);
  bool ok = g_subprocess_wait_check_finish(probe, result, nullptr);
  g_object_unref(result);
  if (g_cancellable_is_cancelled(cancel)) {
    g_subprocess_force_exit(probe);
    return false;
  }
  return ok;
}

namespace {
constexpr auto minimum = std::tuple{2u, 52u, 6u};

bool prepared = false;

bool sandbox() {
  if (!prepared || g_getenv("WEBKIT_INSPECTOR_SERVER") ||
      g_getenv("WEBKIT_ENABLE_DEBUG_PERMISSIONS_IN_SANDBOX") ||
      g_getenv("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"))
    return false;
  if (std::tuple{webkit_get_major_version(), webkit_get_minor_version(), webkit_get_micro_version()} <
      minimum)
    return false;
  if ((g_getenv("SNAP") && g_getenv("SNAP_NAME") && g_getenv("SNAP_REVISION")) ||
      g_file_test("/.flatpak-info", G_FILE_TEST_EXISTS))
    return false;
  g_autoptr(GSubprocess) probe =
      g_subprocess_launcher_spawn(Web::launcher().programs, nullptr, "/usr/bin/bwrap", "--ro-bind", "/", "/", "--proc",
                                  "/proc", "--dev", "/dev", "--unshare-all", "/usr/bin/true", nullptr);
  return probe && wait_for_web_probe(probe, 3000);
}

bool window_key(GdkEventKey* key) {
  auto modifiers = key->state & gtk_accelerator_get_default_mod_mask();
  auto value = gdk_keyval_to_lower(key->keyval);
  if (!modifiers) return value == GDK_KEY_F11;
  if (modifiers == (GDK_CONTROL_MASK | GDK_SHIFT_MASK))
    return value == GDK_KEY_ISO_Left_Tab || value == GDK_KEY_Tab || value == GDK_KEY_t;
  return modifiers == GDK_CONTROL_MASK &&
         (value == GDK_KEY_q || value == GDK_KEY_w || value == GDK_KEY_k || value == GDK_KEY_t ||
          value == GDK_KEY_Tab || value == GDK_KEY_Page_Down || value == GDK_KEY_Page_Up);
}

struct Page {
  Web& web;
  int64_t id;
  WebKitWebView* view;
  Page* root;
  GtkWidget* window = nullptr;
  std::set<Page*> children;
  std::shared_ptr<bool> live = std::make_shared<bool>(true);
  std::string shown, target;
  bool frames = false, interacted = false;
  bool sealed() const { return id < 0; }
  static void said(WebKitUserContentManager*, WebKitJavascriptResult*, Page*);
  gint64 escape = 0;
  guint32 began = 0, latest = 0;
  bool scrolls = false, stopped = true, outside = false, fresh = true, forwarding = false;

  Page(Web& web, int64_t id, WebKitWebView* view, Page* opener = nullptr);
  void end();
  gboolean scroll(GdkEventScroll* event) {
    auto events = web.events;
    int x = 0, y = 0;
    gtk_widget_translate_coordinates(GTK_WIDGET(view), events, int(event->x), int(event->y), &x, &y);
    auto moved = gdk_event_copy(reinterpret_cast<GdkEvent*>(event));
    g_set_object(&moved->scroll.window, gtk_widget_get_window(events));
    moved->scroll.x = x;
    moved->scroll.y = y;
    gboolean handled = FALSE;
    g_signal_emit_by_name(events, "scroll-event", &moved->scroll, &handled);
    gdk_event_free(moved);
    return TRUE;
  }
  void refused(WebKitPolicyDecision* decision) {
    auto alive = live;
    webkit_policy_decision_ignore(decision);
    if (*alive && window && (shown.empty() || shown == "about:blank")) end();
  }
  void at(const char* uri, bool committed = false);
  void moved();
  void out(const char* url, const char* file = "") {
    if (url && *file && (g_str_has_prefix(url, "blob:") || g_str_has_prefix(url, "data:")))
      url = shown.c_str();
    if (!sealed() && url &&
        (g_str_has_prefix(url, "https://") || g_str_has_prefix(url, "http://") ||
         g_str_has_prefix(url, "mailto:")))
      web.tell({id, "out", url, "", file}, {});
  }
  static gboolean decide(WebKitWebView*, WebKitPolicyDecision*, WebKitPolicyDecisionType, Page*);
};

void Page::end() {
  *live = false;
  g_object_set_data(G_OBJECT(view), "page", nullptr);
  g_signal_handlers_disconnect_by_data(view, this);
  g_signal_handlers_disconnect_by_data(webkit_web_view_get_user_content_manager(view), this);
  g_signal_handlers_disconnect_by_data(webkit_web_view_get_back_forward_list(view), this);
  if (!window && gtk_widget_is_focus(GTK_WIDGET(view))) gtk_widget_grab_focus(web.flutter);
  if (window) {
    root->children.erase(this);
    g_signal_handlers_disconnect_by_data(window, this);
    gtk_widget_destroy(window);
  } else {
    while (!children.empty()) (*children.begin())->end();
    webkit_web_view_terminate_web_process(view);
    gtk_widget_destroy(GTK_WIDGET(view));
  }
  delete this;
}

std::string host_of(const char* uri) {
  g_autoptr(GUri) address =
      g_uri_parse(uri, GUriFlags(G_URI_FLAGS_ENCODED | G_URI_FLAGS_PARSE_RELAXED), nullptr);
  auto host = address ? g_uri_get_host(address) : nullptr;
  return host ? host : "";
}

void Page::moved() {
  auto item = webkit_back_forward_list_get_current_item(webkit_web_view_get_back_forward_list(view));
  auto uri = item ? webkit_back_forward_list_item_get_uri(item) : nullptr;
  if (uri && !shown.empty() && host_of(uri) == host_of(shown.c_str())) at(uri);
}

void Page::at(const char* uri, bool committed) {
  shown = uri;
  if (!window) {
    Event e{id, "at", shown};
    e.committed = committed;
    e.back = webkit_web_view_can_go_back(view);
    return web.tell(e, {});
  }
  g_autofree char* ascii = g_hostname_to_ascii(host_of(uri).c_str());
  std::string host = ascii && *ascii ? ascii : "Unknown website";
  if (host.size() > 40) host = "…" + host.substr(host.size() - 39);
  gtk_window_set_title(GTK_WINDOW(window), host.c_str());
}

gboolean Page::decide(WebKitWebView*, WebKitPolicyDecision* decision, WebKitPolicyDecisionType type,
                      Page* page) {
  if (type == WEBKIT_POLICY_DECISION_TYPE_RESPONSE) {
    auto response = WEBKIT_RESPONSE_POLICY_DECISION(decision);
    auto info = webkit_response_policy_decision_get_response(response);
    auto headers = webkit_uri_response_get_http_headers(info);
    auto disposition = headers ? soup_message_headers_get_one(headers, "Content-Disposition") : nullptr;
    if (webkit_response_policy_decision_is_mime_type_supported(response) &&
        (!disposition || g_ascii_strncasecmp(disposition, "attachment", 10)))
      return FALSE;
    auto file = webkit_uri_response_get_suggested_filename(info);
    page->out(webkit_uri_response_get_uri(info), file && *file ? file : "Download");
  } else {
    auto action =
        webkit_navigation_policy_decision_get_navigation_action(WEBKIT_NAVIGATION_POLICY_DECISION(decision));
    auto url = webkit_uri_request_get_uri(webkit_navigation_action_get_request(action));
    bool pressed = webkit_navigation_action_is_user_gesture(action);
    if (page->sealed()) {
      if (type == WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION &&
          ((!strcmp(url, "about:blank") && page->fresh) || (page->frames && !strcmp(url, "about:srcdoc"))))
        return FALSE;
      if (g_str_has_prefix(url, "about:blank#link-") && strlen(url) <= 26)
        page->web.tell({page->id, "may", url}, {});
    } else if (g_str_has_prefix(url, "blob:") || g_str_has_prefix(url, "data:")) {
      page->out(url, "Download");
    } else if (g_str_has_prefix(url, "mailto:")) {
      if (pressed) page->out(url);
    } else if (type == WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION) {
      if (pressed) return FALSE;
    } else if (!strcmp(url, "about:srcdoc") || (page->window && page->fresh && !strcmp(url, "about:blank"))) {
      return FALSE;
    } else if (g_str_has_prefix(url, "https://") || g_str_has_prefix(url, "http://")) {
      Event e{page->id, "may", url};
      e.main = !page->window && page->fresh;
      e.pressed = pressed;
      e.reload = !page->window && page->shown == url &&
                 webkit_navigation_action_get_navigation_type(action) == WEBKIT_NAVIGATION_TYPE_RELOAD;
      g_object_ref(decision);
      page->web.tell(e, [decision, page, live = page->live](bool yes, const char*) {
        if (!*live)
          webkit_policy_decision_ignore(decision);
        else if (yes)
          webkit_policy_decision_use(decision);
        else
          page->refused(decision);
        g_object_unref(decision);
      });
      return TRUE;
    }
  }
  page->refused(decision);
  return TRUE;
}

static std::string limited(const char* text) {
  if (!text) return "";
  g_autofree char* part = g_utf8_substring(text, 0, g_utf8_strlen(text, 4096));
  return part;
}

static gboolean question(WebKitWebView*, WebKitScriptDialog* dialog, Page* p) {
  auto type = webkit_script_dialog_get_dialog_type(dialog);
  if (type == WEBKIT_SCRIPT_DIALOG_BEFORE_UNLOAD_CONFIRM) {
    webkit_script_dialog_confirm_set_confirmed(dialog, TRUE);
    return TRUE;
  }
  if (p->sealed() || p->window || p->shown.empty()) return TRUE;
  Event e{p->id, "dialog", p->shown, limited(webkit_script_dialog_get_message(dialog))};
  e.kind = type == WEBKIT_SCRIPT_DIALOG_PROMPT ? "prompt" :
           type == WEBKIT_SCRIPT_DIALOG_CONFIRM ? "confirm" : "alert";
  if (type == WEBKIT_SCRIPT_DIALOG_PROMPT)
    e.before = limited(webkit_script_dialog_prompt_get_default_text(dialog));
  e.pressed = p->interacted;
  p->interacted = false;
  webkit_script_dialog_ref(dialog);
  p->web.tell(e, [dialog, type, live = p->live](bool, const char* text) {
    if (*live && text) {
      if (type == WEBKIT_SCRIPT_DIALOG_CONFIRM) webkit_script_dialog_confirm_set_confirmed(dialog, TRUE);
      if (type == WEBKIT_SCRIPT_DIALOG_PROMPT) webkit_script_dialog_prompt_set_text(dialog, text);
    }
    webkit_script_dialog_close(dialog);
    webkit_script_dialog_unref(dialog);
  });
  return TRUE;
}

Page::Page(Web& web, int64_t id, WebKitWebView* view, Page* opener)
    : web(web), id(id), view(view), root(opener ? opener->root : this) {
  g_object_set_data(G_OBJECT(view), "page", this);
  auto settings = webkit_web_view_get_settings(view);
  webkit_settings_set_enable_developer_extras(settings, FALSE);
  webkit_settings_set_enable_fullscreen(settings, FALSE);
  webkit_settings_set_media_playback_requires_user_gesture(settings, TRUE);
  webkit_settings_set_javascript_can_open_windows_automatically(settings, FALSE);
  webkit_settings_set_hardware_acceleration_policy(settings, WEBKIT_HARDWARE_ACCELERATION_POLICY_NEVER);
  gtk_drag_dest_unset(GTK_WIDGET(view));
  g_signal_connect(view, "decide-policy", G_CALLBACK(decide), this);
  g_signal_connect(view, "permission-request",
                   G_CALLBACK(+[](WebKitWebView*, WebKitPermissionRequest* r, Page*) -> gboolean {
                     webkit_permission_request_deny(r);
                     return TRUE;
                   }),
                   this);
  g_signal_connect(view, "authenticate",
                   G_CALLBACK(+[](WebKitWebView*, WebKitAuthenticationRequest* r, Page*) -> gboolean {
                     webkit_authentication_request_authenticate(r, nullptr);
                     return TRUE;
                   }),
                   this);
  g_signal_connect(view, "print",
                   G_CALLBACK(+[](WebKitWebView*, WebKitPrintOperation*, Page*) -> gboolean { return TRUE; }),
                   this);
  g_signal_connect(view, "script-dialog", G_CALLBACK(question), this);
  g_signal_connect(view, "run-file-chooser",
                   G_CALLBACK(+[](WebKitWebView*, WebKitFileChooserRequest* r, Page* p) -> gboolean {
                     webkit_file_chooser_request_cancel(r);
                     if (!p->sealed()) p->web.tell({p->id, "upload", p->shown}, {});
                     return TRUE;
                   }),
                   this);
  g_signal_connect(view, "context-menu",
                   G_CALLBACK(+[](WebKitWebView*, WebKitContextMenu*, GdkEvent*, WebKitHitTestResult*,
                                  Page*) -> gboolean { return TRUE; }),
                   this);
  g_signal_connect(view, "load-changed", G_CALLBACK(+[](WebKitWebView* v, WebKitLoadEvent e, Page* p) {
                     if (e == WEBKIT_LOAD_COMMITTED) {
                       p->fresh = false;
                       if (!p->sealed()) p->at(webkit_web_view_get_uri(v), true);
                     } else if (p->sealed() && e == WEBKIT_LOAD_FINISHED) {
                       p->web.tell({p->id, "loaded"}, {});
                     }
                   }),
                   this);
  g_signal_connect(
      webkit_web_view_get_back_forward_list(view), "changed",
      G_CALLBACK(+[](WebKitBackForwardList*, WebKitBackForwardListItem*, GList*, Page* p) { p->moved(); }),
      this);
  g_signal_connect(
      view, "load-failed",
      G_CALLBACK(+[](WebKitWebView*, WebKitLoadEvent, const char*, GError* error, Page* p) -> gboolean {
        if (!p->window && !g_error_matches(error, WEBKIT_NETWORK_ERROR, WEBKIT_NETWORK_ERROR_CANCELLED) &&
            !g_error_matches(error, WEBKIT_POLICY_ERROR,
                             WEBKIT_POLICY_ERROR_FRAME_LOAD_INTERRUPTED_BY_POLICY_CHANGE)) {
          bool offline = error->domain == G_RESOLVER_ERROR || error->domain == G_IO_ERROR ||
                         error->domain == WEBKIT_NETWORK_ERROR;
          p->web.tell({p->id, offline ? "offline" : "gone", "", error->message}, {});
        }
        return TRUE;
      }),
      this);
  g_signal_connect(
      view, "web-process-terminated",
      G_CALLBACK(+[](WebKitWebView*, WebKitWebProcessTerminationReason reason, Page* p) {
        if (p->window) return p->end();
        p->web.tell(
            {p->id, "gone", "", reason == WEBKIT_WEB_PROCESS_EXCEEDED_MEMORY_LIMIT ? "memory" : "crash"}, {});
      }),
      this);
  g_signal_connect(
      view, "create",
      G_CALLBACK(+[](WebKitWebView* from, WebKitNavigationAction* action, Page* p) -> GtkWidget* {
        if (p->sealed() || !webkit_navigation_action_is_user_gesture(action) || p->root->children.size() >= 3)
          return nullptr;
        auto child = webkit_web_view_new_with_related_view(from);
        if (!allow_selection(WEBKIT_WEB_VIEW(child))) {
          g_object_unref(g_object_ref_sink(child));
          return nullptr;
        }
        auto popup = new Page(p->web, p->id, WEBKIT_WEB_VIEW(child), p);
        popup->target = webkit_uri_request_get_uri(webkit_navigation_action_get_request(action));
        return child;
      }),
      this);
  if (!opener) {
    gtk_widget_set_can_focus(GTK_WIDGET(view), FALSE);
    g_signal_connect(view, "event", G_CALLBACK(+[](GtkWidget* view, GdkEvent* event, Page* p) -> gboolean {
                       bool press = event->type == GDK_BUTTON_PRESS && event->button.button == 1;
                       if (event->type == GDK_TOUCH_BEGIN) press = !event->touch.send_event;
                       if (event->type == GDK_KEY_PRESS) {
                         auto at = gdk_event_get_time(event);
                         press = guint32(p->web.noted - at) >= 86400000;
                         if (press) p->web.noted = at;
                       }
                       if (press) {
                         p->interacted = true;
                         p->web.pressed = p->id;
                         p->web.until = g_get_monotonic_time() + 5 * G_TIME_SPAN_SECOND;
                       }
                       if (event->type == GDK_BUTTON_PRESS || event->type == GDK_TOUCH_BEGIN)
                         gtk_widget_set_can_focus(view, TRUE);
                       return FALSE;
                     }),
                     this);
    g_signal_connect(view, "focus-in-event", G_CALLBACK(+[](GtkWidget*, GdkEventFocus*, Page* p) -> gboolean {
                       p->web.tell({p->id, "entered"}, {});
                       return FALSE;
                     }),
                     this);
    g_signal_connect(view, "focus-out-event",
                     G_CALLBACK(+[](GtkWidget* view, GdkEventFocus*, Page* p) -> gboolean {
                       if (p->web.pressed == p->id) p->web.pressed = 0;
                       p->escape = 0;
                       p->stopped = true;
                       if (!gtk_window_has_toplevel_focus(GTK_WINDOW(gtk_widget_get_toplevel(view))))
                         return FALSE;
                       gtk_widget_set_can_focus(view, FALSE);
                       g_autoptr(GdkEvent) now = gtk_get_current_event();
                       if (!p->forwarding && (!now || now->type != GDK_BUTTON_PRESS))
                         p->web.tell({p->id, "left"}, {});
                       return FALSE;
                     }),
                     this);
    g_signal_connect(view, "hide", G_CALLBACK(+[](GtkWidget* view, Page* p) {
                       if (!gtk_window_get_focus(GTK_WINDOW(gtk_widget_get_toplevel(view))))
                         gtk_widget_grab_focus(p->web.flutter);
                     }),
                     this);
    g_signal_connect(view, "key-press-event",
                     G_CALLBACK(+[](GtkWidget*, GdkEventKey* key, Page* p) -> gboolean {
                       if (window_key(key)) {
                         p->forwarding = true;
                         gtk_widget_grab_focus(p->web.flutter);
                         p->forwarding = false;
                         gtk_widget_event(p->web.flutter, reinterpret_cast<GdkEvent*>(key));
                         return TRUE;
                       }
                       if (key->keyval != GDK_KEY_Escape) return FALSE;
                       auto now = g_get_monotonic_time();
                       if (p->escape && now - p->escape < G_TIME_SPAN_SECOND) {
                         gtk_widget_grab_focus(p->web.flutter);
                         return TRUE;
                       }
                       p->escape = now;
                       return FALSE;
                     }),
                     this);
    g_signal_connect(view, "scroll-event",
                     G_CALLBACK(+[](GtkWidget* view, GdkEventScroll* event, Page* p) -> gboolean {
                       if (!p->scrolls && !gtk_widget_has_focus(view)) return p->scroll(event);
                       if (!p->latest || gint32(event->time - p->latest) > 0) {
                         auto source = gdk_event_get_source_device(reinterpret_cast<GdkEvent*>(event));
                         bool pad = source && gdk_device_get_source(source) == GDK_SOURCE_TOUCHPAD;
                         if (p->stopped || (!pad && event->time - p->latest > 150)) {
                           p->began = event->time;
                           p->outside = false;
                         }
                         p->latest = event->time;
                         p->stopped = event->is_stop;
                       }
                       return FALSE;
                     }),
                     this);
    g_signal_connect_after(view, "scroll-event",
                           G_CALLBACK(+[](GtkWidget*, GdkEventScroll* event, Page* p) -> gboolean {
                             if (event->time == p->began) p->outside = true;
                             if (p->outside && gint32(event->time - p->began) >= 0) return p->scroll(event);
                             return TRUE;
                           }),
                           this);
    return;
  }

  root->children.insert(this);
  window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  gtk_window_set_title(GTK_WINDOW(window), "Unknown website");
  gtk_window_set_transient_for(GTK_WINDOW(window),
                               GTK_WINDOW(gtk_widget_get_toplevel(GTK_WIDGET(root->view))));
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(view));
  g_signal_connect(window, "delete-event", G_CALLBACK(+[](GtkWidget*, GdkEvent*, Page* p) -> gboolean {
                     p->end();
                     return TRUE;
                   }),
                   this);
  g_signal_connect(view, "close", G_CALLBACK(+[](WebKitWebView*, Page* p) { p->end(); }), this);
  g_signal_connect(view, "ready-to-show", G_CALLBACK(+[](WebKitWebView* v, Page* p) {
                     GdkRectangle size;
                     webkit_window_properties_get_geometry(webkit_web_view_get_window_properties(v), &size);
                     int width;
                     int height;
                     gtk_window_get_size(gtk_window_get_transient_for(GTK_WINDOW(p->window)), &width,
                                         &height);
                     if ((!size.width || size.width == width) && (!size.height || size.height == height)) {
                       p->out(p->target.c_str());
                       return p->end();
                     }
                     gtk_window_set_default_size(GTK_WINDOW(p->window), CLAMP(size.width, 420, 1200),
                                                 CLAMP(size.height, 300, 900));
                     gtk_window_set_position(GTK_WINDOW(p->window), GTK_WIN_POS_CENTER_ON_PARENT);
                     gtk_widget_show_all(p->window);
                   }),
                   this);
}
}

const Web::Launchers& Web::launcher() {
  static const auto desktop = [] {
    auto applications = g_app_launch_context_new();
    g_auto(GStrv) env = g_app_launch_context_get_environment(applications);
    auto programs = g_subprocess_launcher_new(
        GSubprocessFlags(G_SUBPROCESS_FLAGS_STDOUT_SILENCE | G_SUBPROCESS_FLAGS_STDERR_PIPE));
    g_subprocess_launcher_set_environ(programs, env);
    return Launchers{programs, applications};
  }();
  return desktop;
}

static constexpr auto marker = ".liquid-web-cache-v1";

static int lock_cache(const char* path) {
  int fd = open(path, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC);
  if (fd < 0) return -1;
  struct stat info;
  if (!fstat(fd, &info) && info.st_uid == geteuid() && (info.st_mode & 0777) == 0700 &&
      !flock(fd, LOCK_EX | LOCK_NB))
    return fd;
  close(fd);
  return -1;
}

static void clean_caches(const char* runtime) {
  std::error_code error;
  for (std::filesystem::directory_iterator it(runtime, error), end; !error && it != end; it.increment(error)) {
    const auto& path = it->path();
    auto name = path.filename().string();
    if (name.size() != sizeof("liquid-web-XXXXXX") - 1 || name.compare(0, 11, "liquid-web-")) continue;
    int fd = lock_cache(path.c_str());
    if (fd < 0) continue;
    struct stat info;
    if (!fstatat(fd, marker, &info, AT_SYMLINK_NOFOLLOW) && S_ISDIR(info.st_mode) && info.st_uid == geteuid())
      std::filesystem::remove_all(path, error);
    close(fd);
    error.clear();
  }
}

void Web::prepare() {
  launcher();
  for (auto name : {"GST_DEBUG_FILE", "GST_DEBUG_DUMP_DOT_DIR", "GST_PLUGIN_PATH", "GST_PLUGIN_PATH_1_0",
                    "GST_PLUGIN_SYSTEM_PATH", "GST_PLUGIN_SYSTEM_PATH_1_0", "GST_PRESET_PATH",
                    "GST_PLUGIN_SCANNER", "GST_INSTALL_PLUGINS_HELPER", "GST_PTP_HELPER", "WEBKIT_EXEC_PATH"})
    g_unsetenv(name);
  for (auto name : {"PULSE_CLIENTCONFIG", "XAUTHORITY"}) {
    auto path = g_getenv(name);
    if (path && g_file_test(path, G_FILE_TEST_IS_DIR)) return;
  }
  auto pulse = g_getenv("PULSE_SERVER");
  if (pulse && g_str_has_prefix(pulse, "unix:") && g_file_test(pulse + 5, G_FILE_TEST_IS_DIR)) return;
  auto runtime = g_getenv("XDG_RUNTIME_DIR");
  if (!runtime || !g_path_is_absolute(runtime)) runtime = g_get_tmp_dir();
  clean_caches(runtime);
  static auto cache = g_build_filename(runtime, "liquid-web-XXXXXX", nullptr);
  if (!g_mkdtemp(cache)) return;
  std::atexit([] {
    std::error_code error;
    std::filesystem::remove_all(cache, error);
    g_free(cache);
  });
  static int lock = lock_cache(cache);
  if (lock >= 0) mkdirat(lock, marker, 0700);
  g_autofree char* media = g_build_filename(cache, "gstreamer", nullptr);
  g_autofree char* fonts = g_build_filename(cache, "fontconfig", nullptr);
  if (g_mkdir(media, 0700) || g_mkdir(fonts, 0700)) return;
  g_autofree char* registry = g_build_filename(media, "registry.bin", nullptr);
  auto original = g_getenv("XDG_CACHE_HOME");
  g_autofree char* fallback = g_build_filename(g_get_home_dir(), ".cache", nullptr);
  g_setenv("MESA_SHADER_CACHE_DIR", original && g_path_is_absolute(original) ? original : fallback, FALSE);
  prepared = g_setenv("GST_REGISTRY", registry, TRUE) && g_setenv("GST_REGISTRY_1_0", registry, TRUE) &&
             g_setenv("XDG_CACHE_HOME", cache, TRUE) && !g_strcmp0(g_get_user_cache_dir(), cache);
}

Web::Web(GtkLayout* layout, std::string rules, Tell tell, guint limit)
    : layout(layout), rules(rules), tell(tell), limit(limit) {}

Web::~Web() {
  *alive = false;
  while (!pages.empty()) close(pages.begin()->first);
  for (auto& pair : stores) g_object_unref(pair.second);
}

static WebKitWebContext* isolated(WebKitWebsiteDataManager* data, guint limit) {
  webkit_website_data_manager_set_persistent_credential_storage_enabled(data, FALSE);
  auto memory = webkit_memory_pressure_settings_new();
  webkit_memory_pressure_settings_set_memory_limit(memory, limit);
  webkit_memory_pressure_settings_set_kill_threshold(memory, 1);
  webkit_memory_pressure_settings_set_poll_interval(memory, 0.1);
  auto context = WEBKIT_WEB_CONTEXT(g_object_new(WEBKIT_TYPE_WEB_CONTEXT, "website-data-manager", data,
                                                 "memory-pressure-settings", memory, nullptr));
  webkit_memory_pressure_settings_free(memory);
  webkit_web_context_set_sandbox_enabled(context, TRUE);
  if (!webkit_web_context_get_sandbox_enabled(context)) {
    g_object_unref(context);
    return nullptr;
  }
  g_signal_connect(context, "download-started",
                   G_CALLBACK(+[](WebKitWebContext*, WebKitDownload* d, gpointer) {
                     auto view = webkit_download_get_web_view(d);
                     auto p = view ? static_cast<Page*>(g_object_get_data(G_OBJECT(view), "page")) : nullptr;
                     if (p) p->out(webkit_uri_request_get_uri(webkit_download_get_request(d)), "Download");
                     webkit_download_cancel(d);
                   }),
                   nullptr);
  return context;
}

static char* store_folder(const std::string& name) {
  if (!g_uuid_string_is_valid(name.c_str()) || name.find("6C697175-6964-7765-") != 0) return nullptr;
  return g_build_filename(g_get_home_dir(), ".local/share/liquid/web", name.c_str(), nullptr);
}

WebKitWebContext* Web::context(const std::string& name) {
  g_autofree char* folder = store_folder(name);
  if (!folder) return nullptr;
  if (!sandbox()) return nullptr;
  if (stores.count(name)) return stores.at(name);
  if (g_mkdir_with_parents(folder, 0700) || g_chmod(folder, 0700)) return nullptr;
  g_autofree char* cache = g_build_filename(folder, "cache", nullptr);
  g_autofree char* cookies = g_build_filename(folder, "cookies.sqlite", nullptr);
  g_autoptr(WebKitWebsiteDataManager) data =
      webkit_website_data_manager_new("base-data-directory", folder, "base-cache-directory", cache, nullptr);
  auto context = isolated(data, limit);
  if (!context) return nullptr;
  webkit_cookie_manager_set_persistent_storage(webkit_web_context_get_cookie_manager(context), cookies,
                                               WEBKIT_COOKIE_PERSISTENT_STORAGE_SQLITE);
  return stores[name] = context;
}

void Web::clear(const std::string& name, Done done) {
  auto store = context(name);
  if (!store) return done("The website store is unavailable.");
  webkit_website_data_manager_clear(
      webkit_web_context_get_website_data_manager(store), WEBKIT_WEBSITE_DATA_ALL, 0, nullptr,
      [](GObject* data, GAsyncResult* result, gpointer user) {
        std::unique_ptr<Done> done(static_cast<Done*>(user));
        g_autoptr(GError) error = nullptr;
        webkit_website_data_manager_clear_finish(WEBKIT_WEBSITE_DATA_MANAGER(data), result, &error);
        (*done)(error ? error->message : nullptr);
      },
      new Done(done));
}

void Web::remove(const std::string& name, Done done) {
  g_autofree char* folder = store_folder(name);
  if (!folder) return done("Invalid website store.");
  auto erase = [this, life = alive, name, path = std::string(folder), done](const char* error) {
    if (error || !*life) return done(error ? error : "Closed.");
    if (auto held = stores.extract(name); !held.empty()) g_object_unref(held.mapped());
    g_autoptr(GTask) task = g_task_new(
        nullptr, nullptr,
        [](GObject*, GAsyncResult* result, gpointer user) {
          std::unique_ptr<Done> done(static_cast<Done*>(user));
          g_autoptr(GError) failure = nullptr;
          g_task_propagate_boolean(G_TASK(result), &failure);
          (*done)(failure ? failure->message : nullptr);
        },
        new Done(done));
    g_task_set_task_data(task, g_strdup(path.c_str()), g_free);
    g_task_run_in_thread(task, [](GTask* job, gpointer, gpointer data, GCancellable*) {
      std::error_code failure;
      std::filesystem::remove_all(static_cast<const char*>(data), failure);
      if (failure) {
        g_task_return_new_error(job, G_IO_ERROR, G_IO_ERROR_FAILED, "%s", failure.message().c_str());
      } else {
        g_task_return_boolean(job, true);
      }
    });
  };
  if (!stores.count(name)) return erase(nullptr);
  clear(name, erase);
}

using Ready = std::function<void(WebKitUserContentFilter*)>;

static void compile_filter(const char* name, GBytes* source, Ready ready) {
  g_autofree char* dir = g_build_filename(g_get_home_dir(), ".local/share/liquid/filters", nullptr);
  g_autoptr(WebKitUserContentFilterStore) filters = webkit_user_content_filter_store_new(dir);
  webkit_user_content_filter_store_save(
      filters, name, source, nullptr,
      [](GObject* filters, GAsyncResult* result, gpointer user) {
        std::unique_ptr<Ready> ready(static_cast<Ready*>(user));
        auto filter = webkit_user_content_filter_store_save_finish(WEBKIT_USER_CONTENT_FILTER_STORE(filters),
                                                                   result, nullptr);
        (*ready)(filter);
        if (filter) webkit_user_content_filter_unref(filter);
      },
      new Ready(ready));
}

void Web::open(int64_t id, const std::string& name, Done done) {
  auto store = context(name);
  if (id <= 0 || !store || pages.count(id)) {
    auto [major, minor, micro] = minimum;
    g_autofree char* message = g_strdup_printf(
        "Websites here need WebKitGTK %u.%u.%u or later and its process sandbox.", major, minor, micro);
    return done(message);
  }
  g_autoptr(GMappedFile) mapped = g_mapped_file_new(rules.c_str(), FALSE, nullptr);
  g_autoptr(GBytes) source = mapped ? g_mapped_file_get_bytes(mapped) : nullptr;
  if (!source) return done("The web rules are missing.");
  pages[id] = nullptr;
  compile_filter("web", source, [this, id, life = alive, store, done](WebKitUserContentFilter* filter) {
    if (!*life || !pages.count(id)) return done("Closed.");
    if (!filter) {
      pages.erase(id);
      return done("The web rules failed.");
    }
    auto view = WEBKIT_WEB_VIEW(webkit_web_view_new_with_context(store));
    if (!allow_selection(view)) {
      pages.erase(id);
      g_object_unref(g_object_ref_sink(view));
      return done("Could not isolate this website.");
    }
    webkit_user_content_manager_add_filter(webkit_web_view_get_user_content_manager(view), filter);
    new Page(*this, id, view);
    pages[id] = view;
    gtk_layout_put(layout, GTK_WIDGET(view), 0, 0);
    done(nullptr);
  });
}

bool Web::takePress(int64_t id) {
  if (id >= 0 || pressed != id || g_get_monotonic_time() >= until) return false;
  pressed = 0;
  return true;
}

void Web::loadHtml(int64_t id, const char* html) {
  if (pressed == id) pressed = 0;
  auto view = pages.at(id);
  auto page = static_cast<Page*>(g_object_get_data(G_OBJECT(view), "page"));
  if (!page->sealed()) return;
  page->fresh = true;
  webkit_web_view_load_html(view, html, nullptr);
}

void Web::close(int64_t id) {
  auto found = pages.find(id);
  if (found == pages.end()) return;
  auto view = found->second;
  pages.erase(found);
  if (view) static_cast<Page*>(g_object_get_data(G_OBJECT(view), "page"))->end();
}

namespace {
constexpr char offline[] = R"([{"trigger":{"url-filter":".*"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^blob:"},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^about:"},"action":{"type":"ignore-previous-rules"}}])";
constexpr char encrypted[] = R"([{"trigger":{"url-filter":"^http://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^ws://"},"action":{"type":"block"}},
{"trigger":{"url-filter":"^[a-z]+://localhost/"},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^[a-z]+://localhost:[0-9]+/"},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^[a-z]+://127\\.0\\.0\\.1/"},"action":{"type":"ignore-previous-rules"}},
{"trigger":{"url-filter":"^[a-z]+://127\\.0\\.0\\.1:[0-9]+/"},"action":{"type":"ignore-previous-rules"}}])";
constexpr char policy[] =
    "default-src 'none'; script-src 'unsafe-inline' blob: 'wasm-unsafe-eval'; "
    "worker-src blob:; style-src 'unsafe-inline'; img-src blob: data:; font-src blob: data:; "
    "media-src blob: data:; base-uri 'none'; form-action 'none'";

bool dead_proxy(WebKitWebsiteDataManager* data) {
  g_autoptr(GSocket) socket =
      g_socket_new(G_SOCKET_FAMILY_IPV4, G_SOCKET_TYPE_STREAM, G_SOCKET_PROTOCOL_TCP, nullptr);
  g_autoptr(GInetAddress) loopback = g_inet_address_new_loopback(G_SOCKET_FAMILY_IPV4);
  g_autoptr(GSocketAddress) address = g_inet_socket_address_new(loopback, 0);
  if (!socket || !g_socket_bind(socket, address, FALSE, nullptr)) return false;
  g_autoptr(GSocketAddress) held = g_socket_get_local_address(socket, nullptr);
  if (!held) return false;
  auto port = g_inet_socket_address_get_port(G_INET_SOCKET_ADDRESS(held));
  if (!port) return false;
  auto proxy =
      webkit_network_proxy_settings_new(("http://127.0.0.1:" + std::to_string(port)).c_str(), nullptr);
  if (!proxy) return false;
  webkit_website_data_manager_set_network_proxy_settings(data, WEBKIT_NETWORK_PROXY_MODE_CUSTOM, proxy);
  webkit_network_proxy_settings_free(proxy);
  g_object_set_data_full(G_OBJECT(data), "proxy", g_steal_pointer(&socket), g_object_unref);
  return true;
}

void Page::said(WebKitUserContentManager*, WebKitJavascriptResult* result, Page* p) {
  auto value = webkit_javascript_result_get_js_value(result);
  if (!jsc_value_is_string(value)) return;
  g_autoptr(GBytes) bytes = jsc_value_to_string_as_bytes(value);
  gsize size;
  auto text = static_cast<const char*>(g_bytes_get_data(bytes, &size));
  constexpr size_t limit = 16 * 1024 * 1024;
  size_t units = size;
  if (size > limit && size <= limit * 3) {
    units = 0;
    for (size_t i = 0; i < size && units <= limit; ++i) {
      auto c = static_cast<unsigned char>(text[i]);
      if ((c & 0xc0) != 0x80) units += c >= 0xf0 ? 2 : 1;
    }
  }
  if (units > limit) {
    p->web.tell({p->id, "gone", "", "preview-too-large"}, {});
    webkit_web_view_terminate_web_process(p->view);
    return;
  }
  if (size && !g_utf8_validate(text, size, nullptr)) return;
  p->web.tell({p->id, "said", size ? std::string(text, size) : ""}, {});
}

WebKitWebView* make_page(guint limit, bool network, bool scripts, const std::string& channel,
                         WebKitUserContentFilter* filter) {
  bool proxy = !network;
  const char* csp = network ? nullptr : policy;
#ifdef LIQUID_WEB_TEST
#ifdef NDEBUG
#error Test settings cannot be enabled in release builds
#endif
  std::string test = g_getenv("LIQUID_WEB_TEST");
  if (test == "policy" || test == "filter") proxy = false;
  if (test == "proxy" || test == "filter") csp = nullptr;
  if (test == "proxy" || test == "policy") filter = nullptr;
#endif
  g_autoptr(WebKitWebsiteDataManager) data = webkit_website_data_manager_new_ephemeral();
  if (!data || (proxy && !dead_proxy(data))) return nullptr;
  g_autoptr(WebKitWebContext) context = isolated(data, limit);
  if (!context || !webkit_web_context_is_ephemeral(context)) return nullptr;
  g_autoptr(WebKitSettings) settings = webkit_settings_new();
  webkit_settings_set_enable_webrtc(settings, FALSE);
  webkit_settings_set_enable_media_stream(settings, FALSE);
  webkit_settings_set_enable_javascript_markup(settings, scripts);
  if (webkit_settings_get_enable_webrtc(settings) || webkit_settings_get_enable_media_stream(settings) ||
      webkit_settings_get_enable_javascript_markup(settings) != scripts)
    return nullptr;
  g_autoptr(WebKitUserContentManager) manager = webkit_user_content_manager_new();
  if (filter) webkit_user_content_manager_add_filter(manager, filter);
  if (!channel.empty()) {
    if (!webkit_user_content_manager_register_script_message_handler(manager, channel.c_str()))
      return nullptr;
    auto bind = "window." + channel + "=window.webkit.messageHandlers." + channel;
    auto script = webkit_user_script_new(bind.c_str(), WEBKIT_USER_CONTENT_INJECT_TOP_FRAME,
                                         WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, nullptr, nullptr);
    if (!script) return nullptr;
    webkit_user_content_manager_add_script(manager, script);
    webkit_user_script_unref(script);
  }
  auto view = WEBKIT_WEB_VIEW(g_object_new(WEBKIT_TYPE_WEB_VIEW, "web-context", context, "settings", settings,
                                           "user-content-manager", manager, "default-content-security-policy",
                                           csp, nullptr));
  if (!allow_selection(view) || !webkit_web_view_is_ephemeral(view) ||
      (csp && g_strcmp0(webkit_web_view_get_default_content_security_policy(view), csp))) {
    g_object_ref_sink(view);
    gtk_widget_destroy(GTK_WIDGET(view));
    g_object_unref(view);
    return nullptr;
  }
  return view;
}
}

void Web::sealed(int64_t id, bool network, bool scripts, std::string channel, Done done) {
  if (!GDK_IS_WAYLAND_DISPLAY(gdk_display_get_default())) return done("wayland");
  if (g_file_test("/run/.containerenv", G_FILE_TEST_EXISTS) || g_getenv("SNAP") || g_getenv("FLATPAK_ID") ||
      !sandbox())
    return done(
        "This preview needs WebKitGTK 2.52.6 or later with its process sandbox outside Snap and Flatpak.");
  if (id >= 0 || pages.count(id) ||
      (network ? channel != "LiquidRenderSize"
               : !channel.empty() && channel != "LiquidPreview" && channel != "LiquidPageFailure"))
    return done("Invalid preview.");
  const char* rules = network ? encrypted : offline;
  g_autoptr(GBytes) source = g_bytes_new_static(rules, strlen(rules));
  pages[id] = nullptr;
  compile_filter(network ? "encrypted" : "offline", source,
                 [this, id, life = alive, done, network, scripts, channel](WebKitUserContentFilter* filter) {
                   if (!*life || !pages.count(id)) return done("Closed.");
                   auto view = filter ? make_page(limit, network, scripts, channel, filter) : nullptr;
                   if (!view) {
                     pages.erase(id);
                     return done("Could not isolate this preview.");
                   }
                   auto page = new Page(*this, id, view);
                   page->scrolls = channel == "LiquidPreview";
                   page->frames = scripts && (channel.empty() || channel == "LiquidPreview");
                   if (!channel.empty())
                     g_signal_connect(webkit_web_view_get_user_content_manager(view),
                                      ("script-message-received::" + channel).c_str(), G_CALLBACK(Page::said),
                                      page);
                   pages[id] = view;
                   gtk_layout_put(layout, GTK_WIDGET(view), 0, 0);
                   done(nullptr);
                 });
}
