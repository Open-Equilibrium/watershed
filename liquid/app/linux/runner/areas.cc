#include <algorithm>
#include <flutter_linux/flutter_linux.h>

#include "web.h"

namespace {
struct Area {
  GdkRectangle page, hole;
  bool covered;
};

struct Areas {
  GtkWidget *flutter, *events;
  GtkLayout* layout;
  FlMethodChannel *channel, *app_events;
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
      if (id < 0 && (!area.hole.width || !area.hole.height)) {
        gtk_layout_move(layout, view, gtk_widget_get_allocated_width(events) + 1, 0);
        gtk_widget_show(view);
        continue;
      }
      gtk_widget_set_size_request(view, box.width, box.height);
      gtk_layout_move(layout, view, box.x, box.y);
      gtk_widget_set_visible(view, area.hole.width > 0 && area.hole.height > 0);
    }
    shape();
  }

  void tell(const Event& e, Answer answer) {
    g_autoptr(FlValue) map = fl_value_new_map();
    fl_value_set_string_take(map, "id", fl_value_new_int(e.id));
    if (!e.url.empty()) fl_value_set_string_take(map, "url", fl_value_new_string(e.url.c_str()));
    if (!e.file.empty()) fl_value_set_string_take(map, "file", fl_value_new_string(e.file.c_str()));
    if (!e.why.empty()) fl_value_set_string_take(map, "why", fl_value_new_string(e.why.c_str()));
    if (e.what == "may") {
      fl_value_set_string_take(map, "main", fl_value_new_bool(e.main));
      fl_value_set_string_take(map, "pressed", fl_value_new_bool(e.pressed));
    }
    if (e.what == "at") fl_value_set_string_take(map, "back", fl_value_new_bool(e.back));
    GAsyncReadyCallback reply = [](GObject* object, GAsyncResult* result, gpointer data) {
      std::unique_ptr<Answer> answer(static_cast<Answer*>(data));
      g_autoptr(FlMethodResponse) response =
          fl_method_channel_invoke_method_finish(FL_METHOD_CHANNEL(object), result, nullptr);
      auto value = response ? fl_method_response_get_result(response, nullptr) : nullptr;
      (*answer)(value && fl_value_get_type(value) == FL_VALUE_TYPE_BOOL && fl_value_get_bool(value));
    };
    fl_method_channel_invoke_method(e.id < 0 ? app_events : channel, e.what.c_str(), map, nullptr,
                                    answer ? reply : nullptr,
                                    answer ? new Answer(answer) : nullptr);
  }
};

thread_local Areas* active;

GdkRectangle box(FlValue* args, const char* key) {
  auto value = fl_value_get_int32_list(fl_value_lookup_string(args, key));
  return {value[0], value[1], value[2], value[3]};
}

void snapshot(GObject* source, GAsyncResult* result, gpointer data) {
  auto call = FL_METHOD_CALL(data);
  auto image = webkit_web_view_get_snapshot_finish(WEBKIT_WEB_VIEW(source), result, nullptr);
  g_autoptr(FlValue) answer = nullptr;
  if (image && cairo_surface_get_type(image) == CAIRO_SURFACE_TYPE_IMAGE) {
    int width = cairo_image_surface_get_width(image);
    int height = cairo_image_surface_get_height(image);
    if (width > 1 && height > 1 && int64_t(width) * height <= 4000000) {
      auto frame = cairo_image_surface_create(CAIRO_FORMAT_ARGB32, width, height);
      auto brush = cairo_create(frame);
      cairo_set_source_surface(brush, image, 0, 0);
      cairo_paint(brush);
      cairo_destroy(brush);
      cairo_surface_flush(frame);
      answer = fl_value_new_map();
      fl_value_set_string_take(answer, "width", fl_value_new_int(width));
      fl_value_set_string_take(answer, "height", fl_value_new_int(height));
      fl_value_set_string_take(answer, "bytes", fl_value_new_uint8_list(
          cairo_image_surface_get_data(frame), cairo_image_surface_get_stride(frame) * height));
      cairo_surface_destroy(frame);
    }
  }
  if (image) cairo_surface_destroy(image);
  fl_method_call_respond_success(call, answer, nullptr);
  g_object_unref(call);
}

void called(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  auto self = static_cast<Areas*>(data);
  auto web = self->web;
  std::string method = fl_method_call_get_name(call);
  auto args = fl_method_call_get_args(call);
  auto key = fl_value_lookup_string(args, "id");
  int64_t id = key ? fl_value_get_int(key) : 0;
  if (method == "appOpen" && id < 0) {
    auto script = fl_value_get_string(fl_value_lookup_string(args, "script"));
    return web->open_app(id, script, [call](const char* error) {
      if (error)
        fl_method_call_respond_error(call, "app", error, nullptr, nullptr);
      else
        fl_method_call_respond_success(call, nullptr, nullptr);
    });
  }
  if (id >= 0 && (method == "open" || method == "clear")) {
    auto store = fl_value_get_string(fl_value_lookup_string(args, "store"));
    g_object_ref(call);
    Done done = [call, method](const char* error) {
      if (error)
        fl_method_call_respond_error(call, method == "open" ? "unavailable" : "web", error, nullptr, nullptr);
      else
        fl_method_call_respond_success(call, nullptr, nullptr);
      g_object_unref(call);
    };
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
    } else if (id < 0 && method == "appTell") {
      auto text = fl_value_get_string(fl_value_lookup_string(args, "text"));
      GVariantBuilder args_builder;
      g_variant_builder_init(&args_builder, G_VARIANT_TYPE_VARDICT);
      g_variant_builder_add(&args_builder, "{sv}", "message", g_variant_new_string(text));
      webkit_web_view_call_async_javascript_function(view, "surface.hear(message)", -1,
          g_variant_builder_end(&args_builder), nullptr, nullptr, nullptr, nullptr, nullptr);
    } else if (id < 0 && method == "appSize") {
      int width = fl_value_get_int(fl_value_lookup_string(args, "width"));
      int height = fl_value_get_int(fl_value_lookup_string(args, "height"));
      gtk_widget_set_size_request(GTK_WIDGET(view), width, std::min(height, 2048));
    } else if (id < 0 && method == "appPicture") {
      webkit_web_view_get_snapshot(view, WEBKIT_SNAPSHOT_REGION_VISIBLE,
          WEBKIT_SNAPSHOT_OPTIONS_TRANSPARENT_BACKGROUND, nullptr, snapshot, g_object_ref(call));
      return;
    } else if (id < 0 && method == "endRenderer") {
      webkit_web_view_terminate_web_process(view);
    } else if (id < 0 && method == "appBlur") {
      gtk_widget_grab_focus(self->flutter);
    } else if (id < 0 && method != "focus") {
      return (void)fl_method_call_respond_not_implemented(call, nullptr);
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
  self->app_events = fl_method_channel_new(fl_engine_get_binary_messenger(fl_view_get_engine(view)),
                                            "liquid/app-events", FL_METHOD_CODEC(codec));
  fl_method_channel_set_method_call_handler(self->channel, called, self, nullptr);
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
                     delete self->web;
                     g_object_unref(self->app_events);
                     g_object_unref(self->channel);
                     delete self;
                   }),
                   self);
  return overlay;
}
