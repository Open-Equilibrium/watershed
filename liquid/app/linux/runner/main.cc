#include <epoxy/egl.h>
#include <epoxy/gl.h>
#include <flutter_linux/flutter_linux.h>
#include <glib/gstdio.h>
#include <gtk/gtk.h>

#include "flutter/generated_plugin_registrant.h"
#include "opening.h"
#include "session.h"
#include "web.h"
#include "window_size.h"

GtkWidget* web_areas(FlView* view);
void install_clipboard(FlView* view, FlMethodChannel* clipboard, FlMethodChannel* image);
void desktop_notifications(GtkWindow* window, FlMethodChannel* channel);
void desktop_network(FlMethodChannel* channel);
void register_spelling(FlMethodChannel* channel);

static void answer_shown_file(GObject* bus, GAsyncResult* result, gpointer data) {
  g_autoptr(FlMethodCall) call = FL_METHOD_CALL(data);
  g_autoptr(GError) error = nullptr;
  g_autoptr(GVariant) reply =
      g_dbus_connection_call_finish(G_DBUS_CONNECTION(bus), result, &error);
  const gboolean starting = g_error_matches(error, G_IO_ERROR, G_IO_ERROR_TIMED_OUT);
  g_autoptr(FlValue) shown = fl_value_new_bool(reply != nullptr || starting);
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

static void open_target(FlMethodCall* call) {
  g_autoptr(GError) error = nullptr;
  auto target = fl_value_get_string(fl_method_call_get_args(call));
  g_autoptr(GSubprocess) child =
      g_subprocess_launcher_spawn(Web::launcher().programs, &error, "xdg-open", target, nullptr);
  if (!child) {
    fl_method_call_respond_error(call, "open", error->message, nullptr, nullptr);
    return;
  }
  g_object_ref(call);
  Opening::follow(child, [call](int status, const char* message) {
    g_autoptr(FlMethodCall) held = call;
    g_autoptr(FlValue) reply = fl_value_new_list();
    fl_value_append_take(reply, fl_value_new_int(status));
    fl_value_append_take(reply, fl_value_new_string(message));
    fl_method_call_respond_success(held, reply, nullptr);
  });
}

static void answer_window_call(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  GtkWindow* window = GTK_WINDOW(data);
  const gchar* name = fl_method_call_get_name(call);
  if (g_strcmp0(name, "open") == 0) return open_target(call);
  if (g_strcmp0(name, "showFile") == 0) return show_file(window, call);
  if (g_strcmp0(name, "saveLocation") == 0) {
    auto dialog = gtk_file_chooser_native_new("Save", window, GTK_FILE_CHOOSER_ACTION_SAVE, nullptr, nullptr);
    auto chooser = GTK_FILE_CHOOSER(dialog);
    gtk_file_chooser_set_current_name(chooser, fl_value_get_string(fl_method_call_get_args(call)));
    gtk_file_chooser_set_do_overwrite_confirmation(chooser, TRUE);
    gtk_native_dialog_set_modal(GTK_NATIVE_DIALOG(dialog), TRUE);
    g_signal_connect(dialog, "response", G_CALLBACK(+[](GtkNativeDialog* dialog, gint response, FlMethodCall* call) {
      g_autofree char* path = response == GTK_RESPONSE_ACCEPT
                                  ? gtk_file_chooser_get_filename(GTK_FILE_CHOOSER(dialog))
                                  : nullptr;
      g_autoptr(FlValue) result = path ? fl_value_new_string(path) : nullptr;
      fl_method_call_respond_success(call, result, nullptr);
      g_object_unref(call);
      g_object_unref(dialog);
    }), g_object_ref(call));
    gtk_native_dialog_show(GTK_NATIVE_DIALOG(dialog));
    return;
  }
  if (g_strcmp0(name, "printPage") == 0) {
    const gchar* path = fl_value_get_string(fl_method_call_get_args(call));
    g_autoptr(GAppInfo) browser = g_app_info_get_default_for_uri_scheme("https");
    g_autoptr(GFile) file = g_file_new_for_path(path);
    GList files = {file, nullptr, nullptr};
    g_autoptr(FlValue) opened = fl_value_new_bool(
        browser && g_str_has_suffix(path, ".html") &&
        g_app_info_launch(browser, &files, Web::launcher().applications, nullptr));
    fl_method_call_respond_success(call, opened, nullptr);
    return;
  }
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

static gboolean before_preedit(GSignalInvocationHint* hint, guint, const GValue* values, gpointer) {
  static GQuark kShows = g_quark_from_static_string("liquid-shows-preedit");
  static GQuark kHeld = g_quark_from_static_string("liquid-holds-preedit");
  GObject* input = G_OBJECT(g_value_get_object(values));
  if (!GTK_IS_IM_MULTICONTEXT(input)) return TRUE;
  g_autofree gchar* text = nullptr;
  gtk_im_context_get_preedit_string(GTK_IM_CONTEXT(input), &text, nullptr, nullptr);
  const gboolean shows = text && *text;
  const gboolean holds = !shows && !g_object_get_qdata(input, kShows);
  g_object_set_qdata(input, kShows, GINT_TO_POINTER(shows));
  if (holds == (g_object_get_qdata(input, kHeld) != nullptr)) return TRUE;
  g_object_set_qdata(input, kHeld, GINT_TO_POINTER(holds));
  (holds ? g_signal_handlers_block_matched : g_signal_handlers_unblock_matched)(
      input, G_SIGNAL_MATCH_ID, hint->signal_id, 0, nullptr, nullptr, nullptr);
  return TRUE;
}

static void show_first_frame(FlView*, gpointer window) {
  gtk_widget_show(GTK_WIDGET(window));
}

static gboolean spare_gtk_the_window(GtkWidget* drawn, cairo_t* cr, gpointer data) {
  auto context = gdk_gl_context_get_current();
  if (!context) return FALSE;
  auto parent = gtk_widget_get_parent(GTK_WIDGET(data));
  if (GTK_IS_OVERLAY(parent)) {
    auto base = gtk_bin_get_child(GTK_BIN(parent));
    if (!GTK_IS_LAYOUT(base)) return FALSE;
    g_autoptr(GList) pages = gtk_container_get_children(GTK_CONTAINER(base));
    if (pages) return FALSE;
  } else if (!GTK_IS_WINDOW(parent)) {
    return FALSE;
  }

  struct Background {
    GLuint texture;
    int width, height;
  };
  auto black = static_cast<Background*>(g_object_get_data(G_OBJECT(context), "liquid-background"));
  if (!black) {
    black = g_new0(Background, 1);
    g_object_set_data_full(G_OBJECT(context), "liquid-background", black, g_free);
    glGenTextures(1, &black->texture);
  }
  int width = gtk_widget_get_allocated_width(drawn);
  int height = gtk_widget_get_allocated_height(drawn);
  if (width > black->width || height > black->height) {
    int w = (width + 127) & ~127;
    int h = (height + 127) & ~127;
    GLint limit = 0;
    glGetIntegerv(GL_MAX_TEXTURE_SIZE, &limit);
    if (w > limit || h > limit) return FALSE;
    g_autofree gpointer pixels = g_try_malloc0_n(w, h * 3);
    if (!pixels) return FALSE;
    glBindTexture(GL_TEXTURE_2D, black->texture);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 4);
    if (epoxy_gl_version() >= 30) glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGB, w, h, 0, GL_RGB, GL_UNSIGNED_BYTE, pixels);
    if (glGetError() != GL_NO_ERROR) return FALSE;
    black->width = w;
    black->height = h;
  }
  gdk_cairo_draw_from_gl(cr, gtk_widget_get_window(drawn), black->texture, GL_TEXTURE, 1,
                         0, 0, width, height);
  return FALSE;
}

static void prepare_background(FlView* view) {
  g_autoptr(GList) children = gtk_container_get_children(GTK_CONTAINER(view));
  if (!children || children->next || !GTK_IS_EVENT_BOX(children->data)) return;
  auto drawn = gtk_bin_get_child(GTK_BIN(children->data));
  if (GTK_IS_DRAWING_AREA(drawn))
    g_signal_connect(drawn, "draw", G_CALLBACK(spare_gtk_the_window), view);
}

static FlView* new_view(GtkWidget* window, char** args) {
  g_autoptr(FlDartProject) project = fl_dart_project_new();
  if (args) fl_dart_project_set_dart_entrypoint_arguments(project, args);
  if (g_strcmp0(g_getenv("FLUTTER_LINUX_RENDERER"), "software") != 0) {
    gtk_widget_realize(window);
    g_autoptr(GdkGLContext) gl = gdk_window_create_gl_context(gtk_widget_get_window(window), nullptr);
    if (!gl || !gdk_gl_context_realize(gl, nullptr) || !eglBindAPI(EGL_OPENGL_ES_API))
      g_setenv("FLUTTER_LINUX_RENDERER", "software", TRUE);
  }
  const bool software = g_strcmp0(g_getenv("FLUTTER_LINUX_RENDERER"), "software") == 0;
  if (software) fl_dart_project_set_enable_impeller(project, FALSE);
  FlView* view = fl_view_new(project);
  if (!software) prepare_background(view);
  return view;
}

static int draw_hidden(char** args) {
  g_setenv("NO_AT_BRIDGE", "1", TRUE);
  if (!gtk_init_check(nullptr, nullptr)) {
    g_print("{\"error\":\"Liquid needs a Wayland or X11 display to draw the App.\"}\n");
    return 1;
  }
  GtkWidget* window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
  GtkWidget* view = GTK_WIDGET(new_view(window, args));
  GtkAllocation bounds = {0, 0, 2100, 1000};
  gtk_widget_set_size_request(view, bounds.width, bounds.height);
  gtk_container_add(GTK_CONTAINER(window), view);
  gtk_widget_show(view);
  gtk_widget_realize(view);
  gtk_widget_size_allocate(view, &bounds);
  gtk_main();
  return 0;
}

static void listen_links(FlMethodChannel* channel, FlMethodCall* call, gpointer) {
  if (g_strcmp0(fl_method_call_get_name(call), "listen") != 0)
    return (void)fl_method_call_respond_not_implemented(call, nullptr);
  g_object_set_data(G_OBJECT(channel), "ready", GINT_TO_POINTER(1));
  g_autoptr(FlValue) waiting = static_cast<FlValue*>(g_object_steal_data(G_OBJECT(channel), "waiting"));
  fl_method_call_respond_success(call, waiting, nullptr);
}

static int launch(GApplication* app, GApplicationCommandLine* command, gpointer) {
  g_application_activate(app);
  g_auto(GStrv) args = g_application_command_line_get_arguments(command, nullptr);
  if (!args[1] || g_ascii_strncasecmp(args[1], "liquid:", 7) != 0) return 0;
  auto window = gtk_application_get_active_window(GTK_APPLICATION(app));
  auto links = FL_METHOD_CHANNEL(g_object_get_data(G_OBJECT(window), "liquid/links"));
  auto raw = args[1];
  g_autoptr(FlValue) link =
      fl_value_new_string(strlen(raw) <= 1024 && g_utf8_validate(raw, -1, nullptr) ? raw : "");
  if (g_object_get_data(G_OBJECT(links), "ready"))
    fl_method_channel_invoke_method(links, "open", link, nullptr, nullptr, nullptr);
  else
    g_object_set_data_full(G_OBJECT(links), "waiting", fl_value_ref(link),
                           reinterpret_cast<GDestroyNotify>(fl_value_unref));
  return 0;
}

static void open_window(GApplication* application, gpointer) {
  if (GtkWindow* shown = gtk_application_get_active_window(GTK_APPLICATION(application))) {
    return gtk_window_present(shown);
  }
  GtkWidget* window = gtk_application_window_new(GTK_APPLICATION(application));
  gtk_window_set_title(GTK_WINDOW(window), "Liquid");
  gtk_window_set_icon_name(GTK_WINDOW(window), APPLICATION_ID);
  window_size(GTK_WINDOW(window));

  FlView* view = new_view(window, nullptr);
  gtk_widget_set_size_request(window, 400, 360);
  gtk_widget_show(GTK_WIDGET(view));
  gtk_container_add(GTK_CONTAINER(window), web_areas(view));
  g_signal_connect(view, "first-frame", G_CALLBACK(show_first_frame), window);
  gtk_widget_realize(GTK_WIDGET(view));
  fl_register_plugins(FL_PLUGIN_REGISTRY(view));

  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  auto make = [&](const char* name) {
    auto channel = fl_method_channel_new(fl_engine_get_binary_messenger(fl_view_get_engine(view)), name,
                                         FL_METHOD_CODEC(codec));
    g_object_set_data_full(G_OBJECT(window), name, channel, g_object_unref);
    return channel;
  };
  install_clipboard(view, make("liquid/clipboard"), make("liquid/image"));
  register_spelling(make("liquid/spelling"));
  auto channel = make("liquid/window");
  fl_method_channel_set_method_call_handler(channel, answer_window_call, window, nullptr);

  desktop_notifications(GTK_WINDOW(window), make("liquid/notifications"));
  desktop_network(make("liquid/network"));
  auto links = make("liquid/links");
  fl_method_channel_set_method_call_handler(links, listen_links, nullptr, nullptr);
  gtk_widget_grab_focus(GTK_WIDGET(view));
}

int main(int argc, char** argv) {
  Web::prepare();
  g_set_prgname(APPLICATION_ID);
  if (argc == 2 && g_strcmp0(argv[1], "--render-app") == 0) return draw_hidden(argv + 1);
  g_autofree gchar* kept = g_build_filename(g_get_home_dir(), ".local/share/liquid", nullptr);
  if (g_mkdir_with_parents(kept, 0700) != 0 || g_chmod(kept, 0700) != 0) {
    g_warning("%s could not be closed to other accounts", kept);
  }
  g_autoptr(GtkApplication) application =
      gtk_application_new(APPLICATION_ID, G_APPLICATION_HANDLES_COMMAND_LINE);
  save_on_exit(application);
  g_type_class_ref(GTK_TYPE_IM_CONTEXT);
  g_signal_add_emission_hook(g_signal_lookup("preedit-changed", GTK_TYPE_IM_CONTEXT), 0,
                             before_preedit, nullptr, nullptr);
  g_signal_connect(application, "command-line", G_CALLBACK(launch), nullptr);
  g_signal_connect(application, "activate", G_CALLBACK(open_window), nullptr);
  return g_application_run(G_APPLICATION(application), argc, argv);
}
