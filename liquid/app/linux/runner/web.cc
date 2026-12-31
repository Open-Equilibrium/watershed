#include "web.h"

#include <glib/gstdio.h>

#include <set>
#include <tuple>

namespace {
constexpr auto minimum = std::tuple{2u, 52u, 6u};

bool sandbox() {
  int status;
  bool snap = g_getenv("SNAP") && g_getenv("SNAP_NAME") && g_getenv("SNAP_REVISION");
  return !snap && !g_file_test("/.flatpak-info", G_FILE_TEST_EXISTS) &&
         g_spawn_command_line_sync(
             "/usr/bin/bwrap --ro-bind / / --proc /proc --dev /dev --unshare-all /usr/bin/true", nullptr,
             nullptr, &status, nullptr) &&
         g_spawn_check_wait_status(status, nullptr);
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
  gint64 escape = 0;
  guint32 began = 0, latest = 0;
  bool stopped = true, outside = false, fresh = true;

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
  void at(const char* uri);
  void moved();
  void out(const char* url, const char* file = "") {
    if (url && (g_str_has_prefix(url, "https://") || g_str_has_prefix(url, "http://") ||
                g_str_has_prefix(url, "mailto:")))
      web.tell({id, "out", url, "", file}, {});
  }
  static gboolean decide(WebKitWebView*, WebKitPolicyDecision*, WebKitPolicyDecisionType, Page*);
};

void Page::end() {
  *live = false;
  if (id < 0) g_signal_handlers_disconnect_by_data(webkit_web_view_get_user_content_manager(view), this);
  g_object_set_data(G_OBJECT(view), "page", nullptr);
  g_signal_handlers_disconnect_by_data(view, this);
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

void Page::at(const char* uri) {
  shown = uri;
  if (!window) {
    Event e{id, "at", shown};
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
  if (page->id < 0) {
    if (type == WEBKIT_POLICY_DECISION_TYPE_RESPONSE) return FALSE;
    auto action = webkit_navigation_policy_decision_get_navigation_action(WEBKIT_NAVIGATION_POLICY_DECISION(decision));
    auto url = webkit_uri_request_get_uri(webkit_navigation_action_get_request(action));
    if (page->fresh && type == WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION &&
        !g_strcmp0(url, "about:blank")) return FALSE;
    webkit_policy_decision_ignore(decision);
    return TRUE;
  }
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
    if (g_str_has_prefix(url, "mailto:")) {
      if (pressed) page->out(url);
    } else if (type == WEBKIT_POLICY_DECISION_TYPE_NEW_WINDOW_ACTION) {
      if (pressed) return FALSE;
    } else if (!strcmp(url, "about:srcdoc") || (page->window && page->fresh && !strcmp(url, "about:blank"))) {
      return FALSE;
    } else if (g_str_has_prefix(url, "https://") || g_str_has_prefix(url, "http://")) {
      Event e{page->id, "may", url};
      e.main = !page->window && page->fresh;
      e.pressed = pressed;
      g_object_ref(decision);
      page->web.tell(e, [decision, page, live = page->live](bool yes) {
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
  g_signal_connect(view, "script-dialog",
                   G_CALLBACK(+[](WebKitWebView*, WebKitScriptDialog* d, Page*) -> gboolean {
                     auto type = webkit_script_dialog_get_dialog_type(d);
                     if (type == WEBKIT_SCRIPT_DIALOG_BEFORE_UNLOAD_CONFIRM)
                       webkit_script_dialog_confirm_set_confirmed(d, TRUE);
                     return TRUE;
                   }),
                   this);
  g_signal_connect(view, "run-file-chooser",
                   G_CALLBACK(+[](WebKitWebView*, WebKitFileChooserRequest* r, Page* p) -> gboolean {
                     webkit_file_chooser_request_cancel(r);
                     p->web.tell({p->id, "upload", p->shown}, {});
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
                       p->at(webkit_web_view_get_uri(v));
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
                             WEBKIT_POLICY_ERROR_FRAME_LOAD_INTERRUPTED_BY_POLICY_CHANGE))
          p->web.tell({p->id, "gone", "", error->message}, {});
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
        if (p->id < 0 || !webkit_navigation_action_is_user_gesture(action) || p->root->children.size() >= 3)
          return nullptr;
        auto child = webkit_web_view_new_with_related_view(from);
        auto popup = new Page(p->web, p->id, WEBKIT_WEB_VIEW(child), p);
        popup->target = webkit_uri_request_get_uri(webkit_navigation_action_get_request(action));
        return child;
      }),
      this);
  if (!opener) {
    gtk_widget_set_can_focus(GTK_WIDGET(view), FALSE);
    g_signal_connect(view, "event", G_CALLBACK(+[](GtkWidget* view, GdkEvent* event, Page*) -> gboolean {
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
                       p->escape = 0;
                       p->stopped = true;
                       if (!gtk_window_has_toplevel_focus(GTK_WINDOW(gtk_widget_get_toplevel(view))))
                         return FALSE;
                       gtk_widget_set_can_focus(view, FALSE);
                       g_autoptr(GdkEvent) now = gtk_get_current_event();
                       if (!now || now->type != GDK_BUTTON_PRESS) p->web.tell({p->id, "left"}, {});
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
                         gtk_widget_grab_focus(p->web.flutter);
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
                       if (!gtk_widget_has_focus(view)) return p->scroll(event);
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
                             if (p->outside && gint32(event->time - p->began) >= 0)
                               return p->scroll(event);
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

Web::Web(GtkLayout* layout, std::string rules, Tell tell, guint limit)
    : layout(layout), rules(rules), tell(tell), limit(limit) {}

Web::~Web() {
  *alive = false;
  while (!pages.empty()) close(pages.begin()->first);
  for (auto& pair : stores) g_object_unref(pair.second);
}

WebKitWebContext* Web::context(const std::string& name) {
  if (!g_uuid_string_is_valid(name.c_str()) || name.find("6C697175-6964-7765-") != 0) return nullptr;
  if (std::tuple{webkit_get_major_version(), webkit_get_minor_version(), webkit_get_micro_version()} <
      minimum)
    return nullptr;
  if (!sandbox()) return nullptr;
  if (stores.count(name)) return stores.at(name);
  g_autofree char* folder =
      g_build_filename(g_get_home_dir(), ".local/share/liquid/web", name.c_str(), nullptr);
  if (g_mkdir_with_parents(folder, 0700) || g_chmod(folder, 0700)) return nullptr;
  g_autofree char* cache = g_build_filename(folder, "cache", nullptr);
  g_autofree char* cookies = g_build_filename(folder, "cookies.sqlite", nullptr);
  g_autoptr(WebKitWebsiteDataManager) data =
      webkit_website_data_manager_new("base-data-directory", folder, "base-cache-directory", cache, nullptr);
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
  webkit_cookie_manager_set_persistent_storage(webkit_web_context_get_cookie_manager(context), cookies,
                                               WEBKIT_COOKIE_PERSISTENT_STORAGE_SQLITE);
  g_signal_connect(context, "download-started",
                   G_CALLBACK(+[](WebKitWebContext*, WebKitDownload* d, gpointer) {
                     auto view = webkit_download_get_web_view(d);
                     auto p = view ? static_cast<Page*>(g_object_get_data(G_OBJECT(view), "page")) : nullptr;
                     if (p) p->out(webkit_uri_request_get_uri(webkit_download_get_request(d)), "Download");
                     webkit_download_cancel(d);
                   }),
                   nullptr);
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

void Web::open(int64_t id, const std::string& name, Done done) {
  auto store = context(name);
  if (!store || pages.count(id)) {
    auto [major, minor, micro] = minimum;
    g_autofree char* message = g_strdup_printf(
        "Websites here need WebKitGTK %u.%u.%u or later and its process sandbox.", major, minor, micro);
    return done(message);
  }
  g_autoptr(GMappedFile) mapped = g_mapped_file_new(rules.c_str(), FALSE, nullptr);
  g_autoptr(GBytes) source = mapped ? g_mapped_file_get_bytes(mapped) : nullptr;
  if (!source) return done("The web rules are missing.");
  g_autofree char* dir = g_build_filename(g_get_home_dir(), ".local/share/liquid/filters", nullptr);
  g_autoptr(WebKitUserContentFilterStore) filters = webkit_user_content_filter_store_new(dir);
  pages[id] = nullptr;
  using Ready = std::function<void(WebKitUserContentFilter*)>;
  auto ready = new Ready([this, id, life = alive, store, done](WebKitUserContentFilter* filter) {
    if (!*life || !pages.count(id)) return done("Closed.");
    if (!filter) {
      pages.erase(id);
      return done("The web rules failed.");
    }
    auto view = WEBKIT_WEB_VIEW(webkit_web_view_new_with_context(store));
    webkit_user_content_manager_add_filter(webkit_web_view_get_user_content_manager(view), filter);
    new Page(*this, id, view);
    pages[id] = view;
    gtk_layout_put(layout, GTK_WIDGET(view), 0, 0);
    done(nullptr);
  });
  webkit_user_content_filter_store_save(
      filters, "web", source, nullptr,
      [](GObject* filters, GAsyncResult* result, gpointer user) {
        std::unique_ptr<Ready> ready(static_cast<Ready*>(user));
        auto filter = webkit_user_content_filter_store_save_finish(WEBKIT_USER_CONTENT_FILTER_STORE(filters),
                                                                   result, nullptr);
        (*ready)(filter);
        if (filter) webkit_user_content_filter_unref(filter);
      },
      ready);
}

void Web::open_app(int64_t id, const std::string& script, Done done) {
  if (id >= 0 || pages.count(id) || !sandbox() ||
      std::tuple{webkit_get_major_version(), webkit_get_minor_version(), webkit_get_micro_version()} <
          minimum)
    return done("No sandboxed App surface");
  g_autoptr(WebKitWebContext) context = webkit_web_context_new_ephemeral();
  webkit_web_context_set_sandbox_enabled(context, TRUE);
  if (!webkit_web_context_is_ephemeral(context) || !webkit_web_context_get_sandbox_enabled(context))
    return done("No temporary App context");
  auto manager = webkit_web_context_get_website_data_manager(context);
  auto proxy = webkit_network_proxy_settings_new("http://127.0.0.1:0", nullptr);
  webkit_website_data_manager_set_network_proxy_settings(manager, WEBKIT_NETWORK_PROXY_MODE_CUSTOM, proxy);
  webkit_network_proxy_settings_free(proxy);
  auto view = WEBKIT_WEB_VIEW(webkit_web_view_new_with_context(context));
  auto settings = webkit_web_view_get_settings(view);
  auto features = webkit_settings_get_all_features();
  for (guint i = 0; i < webkit_feature_list_get_length(features); ++i) {
    auto feature = webkit_feature_list_get(features, i);
    const auto name = webkit_feature_get_identifier(feature);
    if (!g_strcmp0(name, "VerticalFormControls") || !g_strcmp0(name, "SubpixelInlineLayout"))
      webkit_settings_set_feature_enabled(settings, feature, TRUE);
  }
  webkit_feature_list_unref(features);
  webkit_settings_set_allow_file_access_from_file_urls(settings, FALSE);
  webkit_settings_set_allow_universal_access_from_file_urls(settings, FALSE);
  webkit_settings_set_enable_html5_local_storage(settings, FALSE);
  webkit_settings_set_enable_page_cache(settings, FALSE);
  auto content = webkit_web_view_get_user_content_manager(view);
  if (!webkit_user_content_manager_register_script_message_handler(content, "liquid")) {
    gtk_widget_destroy(GTK_WIDGET(view));
    return done("No App message channel");
  }
  auto page = new Page(*this, id, view);
  g_signal_connect(content, "script-message-received::liquid",
                   G_CALLBACK(+[](WebKitUserContentManager*, WebKitJavascriptResult* result, Page* p) {
                     auto value = webkit_javascript_result_get_js_value(result);
                     g_autofree char* text = jsc_value_to_json(value, 0);
                     if (text) p->web.tell({p->id, "app", text}, {});
                   }),
                   page);
  std::string boot = script +
      "\nglobalThis.surface = appSurface(value => webkit.messageHandlers.liquid.postMessage(value));"
      "webkit.messageHandlers.liquid.postMessage({type:'loaded'});";
  auto code = webkit_user_script_new(boot.c_str(), WEBKIT_USER_CONTENT_INJECT_TOP_FRAME,
                                    WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_END, nullptr, nullptr);
  webkit_user_content_manager_add_script(content, code);
  webkit_user_script_unref(code);
  pages[id] = view;
  gtk_layout_put(layout, GTK_WIDGET(view), 0, 0);
  webkit_web_view_load_html(view,
      R"html(<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'none'; style-src 'unsafe-inline'; img-src blob: data:; font-src blob: data:; form-action 'none'; base-uri 'none'"><meta http-equiv="x-dns-prefetch-control" content="off"><body></body>)html",
      nullptr);
  done(nullptr);
}

void Web::close(int64_t id) {
  auto found = pages.find(id);
  if (found == pages.end()) return;
  auto view = found->second;
  pages.erase(found);
  if (view) static_cast<Page*>(g_object_get_data(G_OBJECT(view), "page"))->end();
}
