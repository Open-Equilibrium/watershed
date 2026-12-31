#include "../runner/notifications.h"

#include <cassert>

int main() {
  auto bus = g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, nullptr);
  assert(bus);
  auto loop = g_main_loop_new(nullptr, false);
  auto service = g_dbus_node_info_new_for_xml(
      "<node><interface name='org.freedesktop.Notifications'>"
      "<method name='Notify'><arg type='s'/><arg type='u'/><arg type='s'/><arg type='s'/>"
      "<arg type='s'/><arg type='as'/><arg type='a{sv}'/><arg type='i'/><arg type='u' direction='out'/></method>"
      "<method name='CloseNotification'><arg type='u'/></method>"
      "<method name='GetCapabilities'><arg type='as' direction='out'/></method></interface></node>", nullptr);
  static guint count, closed;
  static bool clicked;
  static const GDBusInterfaceVTable handlers = {
    [](GDBusConnection* bus, const char*, const char* path, const char* iface, const char* name,
       GVariant* args, GDBusMethodInvocation* inv, gpointer loop) {
      if (!strcmp(name, "GetCapabilities"))
        return g_dbus_method_invocation_return_value(inv, g_variant_new("(@as)", g_variant_new_strv(nullptr, 0)));
      if (!strcmp(name, "Notify")) {
        const char* text;
        g_variant_get_child(args, 4, "&s", &text);
        assert(!strcmp(text, "&lt;title&gt;"));
        g_dbus_method_invocation_return_value(inv, g_variant_new("(u)", ++count));
        if (count == 2) {
          g_dbus_connection_emit_signal(bus, nullptr, path, iface, "ActivationToken",
                                        g_variant_new("(us)", count, "token"), nullptr);
          g_dbus_connection_emit_signal(bus, nullptr, path, iface, "ActionInvoked",
                                        g_variant_new("(us)", count, "default"), nullptr);
        }
      } else {
        guint id;
        g_variant_get(args, "(u)", &id);
        assert(id == ++closed);
        g_dbus_method_invocation_return_value(inv, nullptr);
        if (closed == 2) g_main_loop_quit(static_cast<GMainLoop*>(loop));
      }
    }};
  auto post = std::make_shared<Notifications>(bus, [&](const Target& target, const std::string& token) {
    clicked = target == Target("right", "one") && token == "token";
  });
  g_bus_own_name_on_connection(bus, "org.freedesktop.Notifications", G_BUS_NAME_OWNER_FLAGS_NONE,
                               nullptr, nullptr, nullptr, nullptr);
  assert(g_dbus_connection_register_object(bus, "/org/freedesktop/Notifications", service->interfaces[0],
                                           &handlers, loop, nullptr, nullptr));
  post->ask([&](bool ok) {
    assert(ok);
    post->show({"wrong", "one"}, "Input needed", "<title>", [](bool ok) { assert(ok); });
    post->withdraw({"wrong", "one"});
    post->show({"right", "one"}, "Input needed", "<title>", [](bool ok) { assert(ok); });
  });
  g_main_loop_run(loop);
  assert(clicked);
}
