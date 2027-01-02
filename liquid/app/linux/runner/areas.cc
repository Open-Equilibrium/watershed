#include <flutter_linux/flutter_linux.h>

#include "key_order.h"
#include "web.h"

namespace {
struct Area {
  GdkRectangle page, hole;
  bool covered;
};

struct Areas {
  GtkWidget *flutter, *events;
  GtkLayout* layout;
  FlMethodChannel *channel, *previews;
  Web* web;
  std::map<int64_t, Area> areas;
  guint color = 0;
  guint tick = 0;
  guint waiting = 0;
  gint64 last = 0;

  void hold() {
    if (!gtk_widget_get_mapped(events)) return;
    auto now = g_get_monotonic_time();
    auto gap = now - last;
    last = now;
    if (waiting || gap < 50000) return;
    gint64 interval;
    gdk_frame_clock_get_refresh_info(gtk_widget_get_frame_clock(events), now, &interval, nullptr);
    gdk_window_freeze_updates(gtk_widget_get_window(events));
    waiting = g_timeout_add_full(
        G_PRIORITY_HIGH, interval / 1000,
        [](gpointer data) -> gboolean {
          static_cast<Areas*>(data)->release();
          return G_SOURCE_REMOVE;
        },
        this, nullptr);
  }

  void release() {
    if (!waiting) return;
    g_clear_handle_id(&waiting, g_source_remove);
    gdk_window_thaw_updates(gtk_widget_get_window(events));
  }

  void schedule() {
    if (tick) return;
    tick = gtk_widget_add_tick_callback(
        events,
        [](GtkWidget*, GdkFrameClock*, gpointer data) -> gboolean {
          auto self = static_cast<Areas*>(data);
          self->tick = 0;
          self->place();
          self->release();
          return G_SOURCE_REMOVE;
        },
        this, nullptr);
  }

  void shape() {
    GdkRectangle all{0, 0, gtk_widget_get_allocated_width(events), gtk_widget_get_allocated_height(events)};
    auto input = cairo_region_create_rectangle(&all);
    for (auto& pair : areas)
      if (!pair.second.covered) cairo_region_subtract_rectangle(input, &pair.second.hole);
    gtk_widget_input_shape_combine_region(events, input);
    cairo_region_destroy(input);
  }

  void place() {
    for (auto& [id, area] : areas) {
      auto view = GTK_WIDGET(web->pages.at(id));
      auto box = area.page;
      gtk_widget_set_size_request(view, box.width, box.height);
      gtk_layout_move(layout, view, box.x, box.y);
      gtk_widget_set_visible(view, area.hole.width > 0 && area.hole.height > 0);
    }
    shape();
  }

  void tell(const Event& e, Answer answer) {
    g_autoptr(FlValue) map = fl_value_new_map();
    fl_value_set_string_take(map, "id", fl_value_new_int(e.id));
    if (e.what == "said" || !e.url.empty())
      fl_value_set_string_take(map, "url", fl_value_new_string(e.url.c_str()));
    if (!e.file.empty()) fl_value_set_string_take(map, "file", fl_value_new_string(e.file.c_str()));
    if (e.what == "dialog") {
      fl_value_set_string_take(map, "kind", fl_value_new_string(e.kind.c_str()));
      fl_value_set_string_take(map, "message", fl_value_new_string(e.why.c_str()));
      fl_value_set_string_take(map, "before", fl_value_new_string(e.before.c_str()));
    } else if (!e.why.empty()) {
      fl_value_set_string_take(map, "why", fl_value_new_string(e.why.c_str()));
    }
    if (e.what == "may" || e.what == "dialog")
      fl_value_set_string_take(map, "pressed", fl_value_new_bool(e.pressed));
    if (e.what == "may") {
      fl_value_set_string_take(map, "reload", fl_value_new_bool(e.reload));
      fl_value_set_string_take(map, "main", fl_value_new_bool(e.main));
    }
    if (e.what == "at") {
      fl_value_set_string_take(map, "back", fl_value_new_bool(e.back));
      fl_value_set_string_take(map, "committed", fl_value_new_bool(e.committed));
    }
    GAsyncReadyCallback reply = [](GObject* object, GAsyncResult* result, gpointer data) {
      std::unique_ptr<Answer> answer(static_cast<Answer*>(data));
      g_autoptr(FlMethodResponse) response =
          fl_method_channel_invoke_method_finish(FL_METHOD_CHANNEL(object), result, nullptr);
      auto value = response ? fl_method_response_get_result(response, nullptr) : nullptr;
      (*answer)(value && fl_value_get_type(value) == FL_VALUE_TYPE_BOOL && fl_value_get_bool(value),
                value && fl_value_get_type(value) == FL_VALUE_TYPE_STRING ? fl_value_get_string(value) : nullptr);
    };
    fl_method_channel_invoke_method(e.id < 0 ? previews : channel, e.what.c_str(), map, nullptr,
                                    answer ? reply : nullptr, answer ? new Answer(answer) : nullptr);
  }
};

thread_local Areas* active;

GdkRectangle box(FlValue* args, const char* key) {
  auto value = fl_value_get_int32_list(fl_value_lookup_string(args, key));
  return {value[0], value[1], value[2], value[3]};
}

void called(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  auto self = static_cast<Areas*>(data);
  auto web = self->web;
  std::string method = fl_method_call_get_name(call);
  auto args = fl_method_call_get_args(call);
  auto key = fl_value_lookup_string(args, "id");
  int64_t id = key ? fl_value_get_int(key) : 0;
  if (method == "open" || method == "clear" || method == "remove" || method == "openSealed") {
    g_object_ref(call);
    Done done = [call, method](const char* error) {
      if (error)
        fl_method_call_respond_error(call, method == "open" ? "unavailable" : "web", error, nullptr, nullptr);
      else
        fl_method_call_respond_success(call, nullptr, nullptr);
      g_object_unref(call);
    };
    if (method == "openSealed")
      return web->sealed(id, fl_value_get_bool(fl_value_lookup_string(args, "network")),
                         fl_value_get_bool(fl_value_lookup_string(args, "scripts")),
                         fl_value_get_string(fl_value_lookup_string(args, "channel")), done);
    auto store = fl_value_get_string(fl_value_lookup_string(args, "store"));
    if (method == "remove") return web->remove(store, done);
    return method == "open" ? web->open(id, store, done) : web->clear(store, done);
  }
  if (method == "close") {
    self->areas.erase(id);
    web->close(id);
    if (self->areas.empty()) self->release();
    self->shape();
  } else if (web->pages.count(id) && web->pages.at(id)) {
    auto view = web->pages.at(id);
    if (method == "place") {
      self->areas[id] = {box(args, "page"), box(args, "hole"),
                         fl_value_get_bool(fl_value_lookup_string(args, "covered"))};
      self->color = fl_value_get_int(fl_value_lookup_string(args, "color"));
      self->schedule();
    } else if (id < 0) {
      if (method == "pressed") {
        g_autoptr(FlValue) answer = fl_value_new_bool(web->takePress(id));
        fl_method_call_respond_success(call, answer, nullptr);
        return;
      }
      if (method == "loadHtml")
        web->loadHtml(id, fl_value_get_string(fl_value_lookup_string(args, "html")));
      else if (method == "run") {
        auto code = fl_value_get_string(fl_value_lookup_string(args, "code"));
        if (fl_value_get_bool(fl_value_lookup_string(args, "result"))) {
          g_object_ref(call);
          return webkit_web_view_evaluate_javascript(
              view, code, -1, nullptr, nullptr, nullptr,
              [](GObject* object, GAsyncResult* result, gpointer data) {
                auto call = FL_METHOD_CALL(data);
                g_autoptr(JSCValue) value =
                    webkit_web_view_evaluate_javascript_finish(WEBKIT_WEB_VIEW(object), result, nullptr);
                if (value && jsc_value_is_number(value)) {
                  g_autoptr(FlValue) number = fl_value_new_float(jsc_value_to_double(value));
                  fl_method_call_respond_success(call, number, nullptr);
                } else
                  fl_method_call_respond_error(call, "script", "No page height.", nullptr, nullptr);
                g_object_unref(call);
              },
              call);
        }
        webkit_web_view_evaluate_javascript(view, code, -1, nullptr, nullptr, nullptr, nullptr, nullptr);
      }
    } else if (method == "load") {
      webkit_web_view_load_uri(view, fl_value_get_string(fl_value_lookup_string(args, "url")));
    } else if (method == "back")
      webkit_web_view_go_back(view);
    else if (method == "reload")
      webkit_web_view_reload(view);
    else if (method == "focus") {
      gtk_widget_set_can_focus(GTK_WIDGET(view), TRUE);
      gtk_widget_grab_focus(GTK_WIDGET(view));
    }
  }
  fl_method_call_respond_success(call, nullptr, nullptr);
}
}

extern "C" void liquid_web_hold() {
  if (active) active->hold();
}

GtkWidget* web_areas(FlView* view) {
  auto overlay = gtk_overlay_new();
  auto self = new Areas{};
  active = self;
  self->flutter = GTK_WIDGET(view);
  GdkRGBA clear{};
  fl_view_set_background_color(view, &clear);
  auto children = gtk_container_get_children(GTK_CONTAINER(view));
  self->events = GTK_WIDGET(children->data);
  g_list_free(children);
  order_keys(self->flutter, self->events, [](GtkWidget* widget, GSource* reply) {
    auto messenger = fl_engine_get_binary_messenger(fl_view_get_engine(FL_VIEW(widget)));
    g_autoptr(GBytes) message = g_bytes_new(nullptr, 0);
    fl_binary_messenger_send_on_channel(
        messenger, "liquid/key", message, nullptr,
        [](GObject*, GAsyncResult*, gpointer data) {
          auto source = static_cast<GSource*>(data);
          if (!g_source_is_destroyed(source)) g_source_set_ready_time(source, 0);
          g_source_unref(source);
        },
        g_source_ref(reply));
  });
  self->layout = GTK_LAYOUT(gtk_layout_new(nullptr, nullptr));
  g_signal_connect(self->layout, "key-press-event",
                   G_CALLBACK(+[](GtkWidget*, GdkEventKey* key, Areas* self) -> gboolean {
                     if (key->keyval != GDK_KEY_Escape) return FALSE;
                     gtk_widget_grab_focus(self->flutter);
                     return TRUE;
                   }),
                   self);
  g_signal_connect(self->layout, "draw", G_CALLBACK(+[](GtkWidget*, cairo_t* cr, Areas* self) -> gboolean {
                     auto color = self->color;
                     cairo_set_source_rgb(cr, ((color >> 16) & 255) / 255., ((color >> 8) & 255) / 255.,
                                          (color & 255) / 255.);
                     cairo_paint(cr);
                     return FALSE;
                   }),
                   self);
  gtk_container_add(GTK_CONTAINER(overlay), GTK_WIDGET(self->layout));
  gtk_overlay_add_overlay(GTK_OVERLAY(overlay), self->flutter);
  gtk_overlay_set_overlay_pass_through(GTK_OVERLAY(overlay), self->flutter, TRUE);
  gtk_widget_show(GTK_WIDGET(self->layout));
  gtk_widget_show(overlay);
  g_signal_connect(self->events, "unmap",
                   G_CALLBACK(+[](GtkWidget*, Areas* self) { self->release(); }), self);
  g_signal_connect_after(self->events, "size-allocate",
                         G_CALLBACK(+[](GtkWidget*, GdkRectangle*, Areas* self) { self->shape(); }), self);
  g_signal_connect(self->events, "event",
                   G_CALLBACK(+[](GtkWidget*, GdkEvent* event, Areas* self) -> gboolean {
                     if (event->type == GDK_BUTTON_PRESS && !gtk_widget_has_focus(self->flutter))
                       gtk_widget_grab_focus(self->flutter);
                     return FALSE;
                   }),
                   self);
  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  self->channel = fl_method_channel_new(fl_engine_get_binary_messenger(fl_view_get_engine(view)),
                                        "liquid/web", FL_METHOD_CODEC(codec));
  fl_method_channel_set_method_call_handler(self->channel, called, self, nullptr);
  self->previews = fl_method_channel_new(fl_engine_get_binary_messenger(fl_view_get_engine(view)),
                                         "liquid/pages", FL_METHOD_CODEC(codec));
  fl_method_channel_set_method_call_handler(self->previews, called, self, nullptr);
  g_autofree char* path = g_file_read_link("/proc/self/exe", nullptr);
  g_autofree char* dir = g_path_get_dirname(path);
  g_autofree char* rules = g_build_filename(dir, "data/web.json", nullptr);
  self->web = new Web(self->layout, rules, [self](const Event& e, Answer answer) { self->tell(e, answer); });
  self->web->flutter = self->flutter;
  self->web->events = self->events;
  g_signal_connect(overlay, "destroy", G_CALLBACK(+[](GtkWidget*, Areas* self) {
                     active = nullptr;
                     self->release();
                     if (self->tick) gtk_widget_remove_tick_callback(self->events, self->tick);
                     g_signal_handlers_disconnect_by_data(self->events, self);
                     g_signal_handlers_disconnect_by_data(self->layout, self);
                     fl_method_channel_set_method_call_handler(self->channel, nullptr, nullptr, nullptr);
                     fl_method_channel_set_method_call_handler(self->previews, nullptr, nullptr, nullptr);
                     delete self->web;
                     g_object_unref(self->previews);
                     g_object_unref(self->channel);
                     delete self;
                   }),
                   self);
  return overlay;
}
