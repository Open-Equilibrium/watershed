#include <flutter_linux/flutter_linux.h>
#include <gtk/gtk.h>

#include "notifications.h"

namespace {
Target target(FlValue* args) {
  return {fl_value_get_string(fl_value_lookup_string(args, "environment")),
          fl_value_get_string(fl_value_lookup_string(args, "thread"))};
}

void notify(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  auto window = GTK_WINDOW(data);
  auto notices = static_cast<std::shared_ptr<Notifications>*>(g_object_get_data(G_OBJECT(window), "notices"));
  auto args = fl_method_call_get_args(call);
  std::string name = fl_method_call_get_name(call);
  if (name == "ask" || name == "show") {
    g_object_ref(call);
    auto answer = [call, ask = name == "ask"](bool ok) {
      g_autoptr(FlValue) allowed = ask ? fl_value_new_bool(ok) : nullptr;
      if (ok)
        fl_method_call_respond_success(call, allowed, nullptr);
      else
        fl_method_call_respond_error(call, "unavailable", nullptr, nullptr, nullptr);
      g_object_unref(call);
    };
    if (name == "ask") return (*notices)->ask(answer);
    return (*notices)->show(target(args), fl_value_get_string(fl_value_lookup_string(args, "title")),
                            fl_value_get_string(fl_value_lookup_string(args, "body")), answer);
  }
  if (name == "withdraw") {
    for (size_t i = 0; i < fl_value_get_length(args); i++)
      (*notices)->withdraw(target(fl_value_get_list_value(args, i)));
  } else if (name == "play") {
    gdk_display_beep(gtk_widget_get_display(GTK_WIDGET(window)));
  } else if (name == "badge") {
    auto bus = g_application_get_dbus_connection(G_APPLICATION(gtk_window_get_application(window)));
    if (bus) {
      GVariantBuilder hints;
      g_variant_builder_init(&hints, G_VARIANT_TYPE_VARDICT);
      auto count = fl_value_get_int(args);
      g_variant_builder_add(&hints, "{sv}", "count", g_variant_new_int64(count));
      g_variant_builder_add(&hints, "{sv}", "count-visible", g_variant_new_boolean(count > 0));
      g_dbus_connection_emit_signal(bus, nullptr, "/org/openequilibrium/liquid", "com.canonical.Unity.LauncherEntry",
                                    "Update", g_variant_new("(sa{sv})", "application://" APPLICATION_ID ".desktop",
                                                            &hints), nullptr);
    }
  } else {
    return (void)fl_method_call_respond_not_implemented(call, nullptr);
  }
  fl_method_call_respond_success(call, nullptr, nullptr);
}
}

void desktop_notifications(GtkWindow* window, FlMethodChannel* channel) {
  auto bus = g_application_get_dbus_connection(G_APPLICATION(gtk_window_get_application(window)));
  auto notices = std::make_shared<Notifications>(bus, [window, channel](const Target& target, const std::string& token) {
    g_autoptr(FlValue) args = fl_value_new_map();
    fl_value_set_string_take(args, "environment", fl_value_new_string(target.first.c_str()));
    fl_value_set_string_take(args, "thread", fl_value_new_string(target.second.c_str()));
    fl_method_channel_invoke_method(channel, "open", args, nullptr, nullptr, nullptr);
    if (!token.empty()) gtk_window_set_startup_id(window, token.c_str());
    gtk_window_present(window);
  });
  using Owner = std::shared_ptr<Notifications>;
  g_object_set_data_full(G_OBJECT(window), "notices", new Owner(notices),
                         [](gpointer p) { delete static_cast<Owner*>(p); });
  fl_method_channel_set_method_call_handler(channel, notify, window, nullptr);
  g_object_set_data_full(G_OBJECT(window), "notifications", channel, g_object_unref);
}

static void changed(FlMethodChannel* channel) {
  fl_method_channel_invoke_method(channel, "changed", nullptr, nullptr, nullptr, nullptr);
}

static void watch_sleep(GObject*, GAsyncResult* result, gpointer data) {
  g_autoptr(FlMethodChannel) channel = FL_METHOD_CHANNEL(data);
  auto proxy = g_dbus_proxy_new_for_bus_finish(result, nullptr);
  if (!proxy) return;
  g_signal_connect_object(
      proxy, "g-signal",
      G_CALLBACK(+[](GDBusProxy*, const char*, const char* name, GVariant* args, FlMethodChannel* channel) {
        if (!g_str_equal(name, "PrepareForSleep") || !g_variant_is_of_type(args, G_VARIANT_TYPE("(b)"))) return;
        gboolean sleeping;
        g_variant_get(args, "(b)", &sleeping);
        if (!sleeping) changed(channel);
      }),
      channel, static_cast<GConnectFlags>(0));
  g_object_set_data_full(G_OBJECT(channel), "sleep", proxy, g_object_unref);
}

void desktop_network(GtkWindow* window, FlMethodChannel* channel) {
  g_signal_connect_object(g_network_monitor_get_default(), "network-changed",
                          G_CALLBACK(+[](GNetworkMonitor*, gboolean available, FlMethodChannel* channel) {
                            if (available) changed(channel);
                          }),
                          channel, static_cast<GConnectFlags>(0));
  g_dbus_proxy_new_for_bus(G_BUS_TYPE_SYSTEM, G_DBUS_PROXY_FLAGS_DO_NOT_LOAD_PROPERTIES, nullptr,
                           "org.freedesktop.login1", "/org/freedesktop/login1",
                           "org.freedesktop.login1.Manager", nullptr, watch_sleep, g_object_ref(channel));
  g_object_set_data_full(G_OBJECT(window), "network", channel, g_object_unref);
}
