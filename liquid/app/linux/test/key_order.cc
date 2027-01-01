#include "../runner/key_order.h"

#include <cassert>
#include <string>

static std::string text;
static bool responding = true;

static gboolean key(GtkWidget*, GdkEventKey* event, gpointer) {
  if (event->keyval == GDK_KEY_Return) {
    text += '\n';
  } else {
    g_idle_add_full(G_PRIORITY_DEFAULT, [](gpointer) -> gboolean {
      text += '.';
      return G_SOURCE_REMOVE;
    }, nullptr, nullptr);
  }
  return TRUE;
}

int main(int argc, char** argv) {
  gtk_init(&argc, &argv);
  auto view = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  auto surface = gtk_event_box_new();
  gtk_container_add(GTK_CONTAINER(view), surface);
  gtk_widget_show_all(view);
  g_signal_connect(view, "key-press-event", G_CALLBACK(key), nullptr);
  g_signal_connect(surface, "button-press-event",
                   G_CALLBACK(+[](GtkWidget*, GdkEventButton*, gpointer) -> gboolean {
                     text += '|';
                     return TRUE;
                   }), nullptr);
  order_keys(view, surface, [](GtkWidget*, GSource* reply) {
    if (!responding) return;
    g_idle_add_full(G_PRIORITY_DEFAULT, [](gpointer data) -> gboolean {
      g_source_set_ready_time(static_cast<GSource*>(data), 0);
      return G_SOURCE_REMOVE;
    }, g_source_ref(reply), reinterpret_cast<GDestroyNotify>(g_source_unref));
  });
  auto send = [](GtkWidget* widget, GdkEventType type, guint value) {
    auto event = gdk_event_new(type);
    event->any.window = GDK_WINDOW(g_object_ref(gtk_widget_get_window(widget)));
    if (type == GDK_KEY_PRESS) event->key.keyval = value;
    gtk_widget_event(widget, event);
    gdk_event_free(event);
  };
  send(view, GDK_KEY_PRESS, GDK_KEY_period);
  send(view, GDK_KEY_PRESS, GDK_KEY_Return);
  send(view, GDK_KEY_PRESS, GDK_KEY_period);
  send(surface, GDK_BUTTON_PRESS, 0);
  while (text.size() < 4) g_main_context_iteration(nullptr, TRUE);
  assert(text == ".\n.|");
  responding = false;
  send(view, GDK_KEY_PRESS, GDK_KEY_Return);
  send(surface, GDK_BUTTON_PRESS, 0);
  while (text.size() < 6) g_main_context_iteration(nullptr, TRUE);
  assert(text == ".\n.|\n|");
  gtk_widget_destroy(view);
}
