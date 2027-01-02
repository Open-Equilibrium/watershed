#pragma once

#include <glib-unix.h>
#include <gtk/gtk.h>
#include <unistd.h>

static void end_session(GtkApplication* app, bool logout) {
  if (g_object_get_data(G_OBJECT(app), "ending")) return;
  g_object_set_data(G_OBJECT(app), "ending", GINT_TO_POINTER(1));
  alarm(3);
  if (logout) gtk_application_inhibit(app, nullptr, GTK_APPLICATION_INHIBIT_LOGOUT, "Saving changes");
  g_timeout_add(2000, [](gpointer data) -> gboolean {
    g_application_quit(G_APPLICATION(data));
    return G_SOURCE_REMOVE;
  }, app);
  if (auto window = gtk_application_get_active_window(app))
    gtk_window_close(window);
  else
    g_application_quit(G_APPLICATION(app));
}

static void save_on_exit(GtkApplication* app) {
  g_object_set(app, "register-session", TRUE, nullptr);
  g_signal_connect(app, "query-end", G_CALLBACK(+[](GtkApplication* app, gpointer) {
    end_session(app, true);
  }), nullptr);
  g_unix_signal_add(SIGTERM, [](gpointer data) -> gboolean {
    end_session(GTK_APPLICATION(data), false);
    return G_SOURCE_CONTINUE;
  }, app);
}
