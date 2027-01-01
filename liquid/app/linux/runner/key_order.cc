#include "key_order.h"

#include <dlfcn.h>

namespace {
constexpr guint taken = 1u << 24, forwarded = 1u << 25;

struct KeyOrder {
  GtkWidget *view, *surface;
  KeyEcho echo;
  GQueue events = G_QUEUE_INIT;
  GSource* waiting = nullptr;
  GdkEvent* sent = nullptr;
  GdkEventKey last{};
  GtkIMContext* input = nullptr;
  gint64 deadline = 0;
  bool echoed = false, draining = false;

  static thread_local KeyOrder* current;

  ~KeyOrder() {
    if (current == this) current = nullptr;
    if (waiting) g_source_destroy(waiting);
    g_queue_clear_full(&events, reinterpret_cast<GDestroyNotify>(gdk_event_free));
  }

  bool matches(const GdkEventKey& key) const {
    return last.time == key.time && last.hardware_keycode == key.hardware_keycode &&
           last.type == key.type;
  }

  static void changed(GtkIMContext* context, gpointer) {
    if (!current || current->input != context) return;
    current->deadline = 0;
    if (current->echoed && current->waiting) g_source_set_ready_time(current->waiting, 0);
  }

  static bool key(GdkEvent* event) {
    return event->type == GDK_KEY_PRESS || event->type == GDK_KEY_RELEASE;
  }

  static gboolean receive(GtkWidget* widget, GdkEvent* event, KeyOrder* self) {
    if (self->draining) return FALSE;
    if (key(event)) {
      if (widget != self->view) return FALSE;
      auto& press = event->key;
      if (self->matches(press) && press.time) {
        if (!(press.state & forwarded) || !self->deadline) return FALSE;
        if (self->waiting) g_source_destroy(self->waiting);
        self->waiting = nullptr;
      }
      if (!self->waiting && !self->sent) {
        self->sent = event;
        self->last = press;
        self->deadline = 0;
        self->input = nullptr;
        self->echoed = false;
        current = self;
        return FALSE;
      }
    } else if (widget != self->surface || (!self->waiting && !self->sent) ||
               (event->type != GDK_BUTTON_PRESS && event->type != GDK_BUTTON_RELEASE &&
                event->type != GDK_MOTION_NOTIFY)) {
      return FALSE;
    }
    g_queue_push_tail(&self->events, gdk_event_copy(event));
    return TRUE;
  }

  void watch(guint milliseconds) {
    waiting = g_timeout_source_new(milliseconds);
    g_source_set_callback(waiting, resume, this, nullptr);
    g_source_attach(waiting, nullptr);
    g_source_unref(waiting);
  }

  static void after(GtkWidget* view, GdkEvent* event, KeyOrder* self) {
    if (event != self->sent) return;
    self->sent = nullptr;
    self->watch(1000);
    self->echo(view, self->waiting);
  }

  static gboolean resume(gpointer data) {
    auto self = static_cast<KeyOrder*>(data);
    const bool lost = !self->echoed && g_source_get_ready_time(self->waiting) != 0;
    self->waiting = nullptr;
    if (!lost && !self->echoed && !g_queue_is_empty(&self->events) &&
        self->deadline > g_get_monotonic_time()) {
      self->echoed = true;
      self->watch(30);
      g_source_set_ready_time(self->waiting, self->deadline);
      return G_SOURCE_REMOVE;
    }
    current = nullptr;
    g_autoptr(GtkWidget) view = GTK_WIDGET(g_object_ref(self->view));
    self->draining = lost;
    while (!self->waiting && !g_queue_is_empty(&self->events)) {
      auto event = static_cast<GdkEvent*>(g_queue_pop_head(&self->events));
      if (gtk_widget_get_realized(view)) gtk_widget_event(key(event) ? view : self->surface, event);
      gdk_event_free(event);
    }
    self->draining = false;
    return G_SOURCE_REMOVE;
  }
};

thread_local KeyOrder* KeyOrder::current;
}

extern "C" __attribute__((visibility("default"))) gboolean gtk_im_context_filter_keypress(
    GtkIMContext* input, GdkEventKey* key) {
  static auto filter = reinterpret_cast<decltype(&gtk_im_context_filter_keypress)>(
      dlsym(RTLD_NEXT, "gtk_im_context_filter_keypress"));
  auto order = KeyOrder::current;
  if (!order || !order->matches(*key) || (key->state & (taken | forwarded)))
    return filter(input, key);
  if (!g_object_get_data(G_OBJECT(input), "key-order")) {
    g_object_set_data(G_OBJECT(input), "key-order", GINT_TO_POINTER(1));
    g_signal_connect(input, "preedit-changed", G_CALLBACK(KeyOrder::changed), nullptr);
    g_signal_connect(input, "commit", G_CALLBACK(+[](GtkIMContext* context, const char*, gpointer) {
                       KeyOrder::changed(context, nullptr);
                     }), nullptr);
  }
  order->input = input;
  order->deadline = g_get_monotonic_time() + 30000;
  const auto handled = filter(input, key);
  if (order == KeyOrder::current && !(key->state & taken)) order->deadline = 0;
  return handled;
}

void order_keys(GtkWidget* view, GtkWidget* surface, KeyEcho echo) {
  auto self = new KeyOrder{view, surface, echo};
  g_object_set_data_full(G_OBJECT(view), "key-order", self,
                         [](gpointer data) { delete static_cast<KeyOrder*>(data); });
  g_signal_connect(view, "event", G_CALLBACK(KeyOrder::receive), self);
  g_signal_connect(view, "event-after", G_CALLBACK(KeyOrder::after), self);
  g_signal_connect(surface, "event", G_CALLBACK(KeyOrder::receive), self);
}
