#include <flutter_linux/flutter_linux.h>
#include <glib/gstdio.h>
#include <gtk/gtk.h>
#ifdef GDK_WINDOWING_WAYLAND
#include <gdk/gdkwayland.h>
#endif

#include "flutter/generated_plugin_registrant.h"

static void answer_shown_file(GObject* bus, GAsyncResult* result, gpointer data) {
  g_autoptr(FlMethodCall) call = FL_METHOD_CALL(data);
  g_autoptr(GVariant) reply =
      g_dbus_connection_call_finish(G_DBUS_CONNECTION(bus), result, nullptr);
  g_autoptr(FlValue) shown = fl_value_new_bool(reply != nullptr);
  fl_method_call_respond_success(call, shown, nullptr);
}

static void show_file(GtkWindow* window, FlMethodCall* call) {
  GDBusConnection* bus =
      g_application_get_dbus_connection(G_APPLICATION(gtk_window_get_application(window)));
  g_autofree gchar* uri =
      g_filename_to_uri(fl_value_get_string(fl_method_call_get_args(call)), nullptr, nullptr);
  const gchar* uris[] = {uri, nullptr};
  constexpr char kFiles[] = "org.freedesktop.FileManager1";
  if (!bus || !uri) return (void)fl_method_call_respond_not_implemented(call, nullptr);
  g_dbus_connection_call(bus, kFiles, "/org/freedesktop/FileManager1", kFiles, "ShowItems",
                         g_variant_new("(^ass)", uris, ""), nullptr, G_DBUS_CALL_FLAGS_NONE, 5000,
                         nullptr, answer_shown_file, g_object_ref(call));
}

static void answer_window_call(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  GtkWindow* window = GTK_WINDOW(data);
  const gchar* name = fl_method_call_get_name(call);
  if (g_strcmp0(name, "showFile") == 0) return show_file(window, call);
  const gboolean closes = g_strcmp0(name, "close") == 0;
  const gboolean fills = g_strcmp0(name, "fullScreen") == 0;
  g_autoptr(GError) error = nullptr;
  const gboolean answered = closes || fills
                                ? fl_method_call_respond_success(call, nullptr, &error)
                                : fl_method_call_respond_not_implemented(call, &error);
  if (!answered) g_warning("The window did not answer Liquid: %s", error->message);
  if (closes) gtk_window_close(window);
  if (!fills) return;
  GdkWindow* shown = gtk_widget_get_window(GTK_WIDGET(window));
  if (gdk_window_get_state(shown) & GDK_WINDOW_STATE_FULLSCREEN) {
    gtk_window_unfullscreen(window);
  } else {
    gtk_window_fullscreen(window);
  }
}

static void choose_input_method(GDBusConnection* bus) {
  if (g_getenv("GTK_IM_MODULE")) return;
  constexpr const gchar* kDaemons[] = {"org.freedesktop.IBus", "org.fcitx.Fcitx5"};
  for (const gchar* name : kDaemons) {
    if (!bus) break;
    g_autoptr(GVariant) reply = g_dbus_connection_call_sync(
        bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
        "NameHasOwner", g_variant_new("(s)", name), G_VARIANT_TYPE("(b)"),
        G_DBUS_CALL_FLAGS_NONE, 1000, nullptr, nullptr);
    gboolean runs = TRUE;
    if (reply) g_variant_get(reply, "(b)", &runs);
    if (runs) return;
  }
  gboolean wayland = FALSE;
#ifdef GDK_WINDOWING_WAYLAND
  wayland = GDK_IS_WAYLAND_DISPLAY(gdk_display_get_default());
#endif
  g_object_set(gtk_settings_get_default(), "gtk-im-module",
               wayland ? "wayland:gtk-im-context-simple" : "gtk-im-context-simple", nullptr);
}

static void show_first_frame(FlView*, gpointer window) {
  gtk_widget_show(GTK_WIDGET(window));
}

static void open_window(GApplication* application, gpointer) {
  if (GtkWindow* shown = gtk_application_get_active_window(GTK_APPLICATION(application))) {
    return gtk_window_present(shown);
  }
  choose_input_method(g_application_get_dbus_connection(application));
  GtkWidget* window = gtk_application_window_new(GTK_APPLICATION(application));
  gtk_window_set_title(GTK_WINDOW(window), "Liquid");
  gtk_window_set_icon_name(GTK_WINDOW(window), APPLICATION_ID);
  gtk_window_set_default_size(GTK_WINDOW(window), 1280, 800);

  g_autoptr(FlDartProject) project = fl_dart_project_new();
  FlView* view = fl_view_new(project);
  gtk_widget_set_size_request(GTK_WIDGET(view), 940, 640);
  gtk_widget_show(GTK_WIDGET(view));
  gtk_container_add(GTK_CONTAINER(window), GTK_WIDGET(view));
  g_signal_connect(view, "first-frame", G_CALLBACK(show_first_frame), window);
  gtk_widget_realize(GTK_WIDGET(view));
  fl_register_plugins(FL_PLUGIN_REGISTRY(view));

  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  FlMethodChannel* channel =
      fl_method_channel_new(fl_engine_get_binary_messenger(fl_view_get_engine(view)),
                            "liquid/window", FL_METHOD_CODEC(codec));
  fl_method_channel_set_method_call_handler(channel, answer_window_call, window, nullptr);
  g_object_set_data_full(G_OBJECT(window), "liquid-window", channel, g_object_unref);

  gtk_widget_grab_focus(GTK_WIDGET(view));
}

int main(int argc, char** argv) {
  g_set_prgname(APPLICATION_ID);
  g_autofree gchar* kept = g_build_filename(g_get_home_dir(), ".local/share/liquid", nullptr);
  if (g_mkdir_with_parents(kept, 0700) != 0 || g_chmod(kept, 0700) != 0) {
    g_warning("%s could not be closed to other accounts", kept);
  }
  g_autoptr(GtkApplication) application =
      gtk_application_new(APPLICATION_ID, static_cast<GApplicationFlags>(0));
  g_signal_connect(application, "activate", G_CALLBACK(open_window), nullptr);
  return g_application_run(G_APPLICATION(application), argc, argv);
}
