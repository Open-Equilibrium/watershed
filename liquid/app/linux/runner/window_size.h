#pragma once

#include <gtk/gtk.h>

static gboolean resized(GtkWindow* w, GdkEventConfigure*, GKeyFile* file) {
  auto state = gdk_window_get_state(gtk_widget_get_window(GTK_WIDGET(w)));
  if (!(state & (GDK_WINDOW_STATE_MAXIMIZED | GDK_WINDOW_STATE_FULLSCREEN))) {
    int width, height;
    gtk_window_get_size(w, &width, &height);
    g_key_file_set_integer(file, "window", "width", width);
    g_key_file_set_integer(file, "window", "height", height);
  }
  return FALSE;
}

static gboolean save_size(GtkWindow* w, GdkEvent*, GKeyFile* file) {
  g_key_file_set_boolean(file, "window", "maximized", gtk_window_is_maximized(w));
  g_autofree char* dir = g_build_filename(g_get_user_config_dir(), "liquid", nullptr);
  g_autofree char* name = g_build_filename(dir, "window.ini", nullptr);
  if (!g_mkdir_with_parents(dir, 0700)) g_key_file_save_to_file(file, name, nullptr);
  return FALSE;
}

static void window_size(GtkWindow* window) {
  g_autofree char* folder = g_build_filename(g_get_user_config_dir(), "liquid", nullptr);
  g_autofree char* path = g_build_filename(folder, "window.ini", nullptr);
  GKeyFile* size = g_key_file_new();
  g_key_file_load_from_file(size, path, G_KEY_FILE_NONE, nullptr);
  auto dimension = [size](const char* key, int fallback) {
    int value = g_key_file_get_integer(size, "window", key, nullptr);
    return value > 0 && value <= 32768 ? value : fallback;
  };
  gtk_window_set_default_size(window, dimension("width", 1280), dimension("height", 800));
  if (g_key_file_get_boolean(size, "window", "maximized", nullptr)) gtk_window_maximize(window);
  g_object_set_data_full(G_OBJECT(window), "window-size", size, reinterpret_cast<GDestroyNotify>(g_key_file_unref));
  g_signal_connect(window, "configure-event", G_CALLBACK(resized), size);
  g_signal_connect(window, "delete-event", G_CALLBACK(save_size), size);
}
