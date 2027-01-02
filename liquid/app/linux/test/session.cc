#include "../runner/session.h"

#include <csignal>

static int closes;

int main(int argc, char** argv) {
  g_autoptr(GtkApplication) app = gtk_application_new(nullptr, G_APPLICATION_NON_UNIQUE);
  save_on_exit(app);
  g_signal_connect(app, "activate", G_CALLBACK(+[](GtkApplication* app, const char* mode) {
    auto window = gtk_application_window_new(app);
    g_signal_connect(window, "delete-event", G_CALLBACK(+[](GtkWidget*, GdkEvent*, gpointer) -> gboolean {
      ++closes;
      return TRUE;
    }), nullptr);
    gtk_widget_show(window);
    if (g_str_equal(mode, "term"))
      raise(SIGTERM);
    else
      g_signal_emit_by_name(app, "query-end");
  }), argv[1]);
  g_application_run(G_APPLICATION(app), 1, argv);
  g_assert_cmpint(closes, ==, 1);
}
