#pragma once

#include <gio/gio.h>

#include <functional>
#include <map>
#include <memory>
#include <string>

using Target = std::pair<std::string, std::string>;

class Notifications : public std::enable_shared_from_this<Notifications> {
  using Result = std::function<void(bool)>;
  using Reply = std::function<void(GVariant*)>;
  static constexpr auto service = "org.freedesktop.Notifications";
  static constexpr auto path = "/org/freedesktop/Notifications";
  GDBusConnection* bus;
  std::function<void(const Target&, const std::string&)> open;
  std::map<Target, guint> shown;
  std::map<Target, guint> pending;
  std::pair<guint, std::string> token;
  guint serial = 0, signals = 0, owner = 0;

  void call(const char* method, GVariant* args, const GVariantType* type, Reply answer) {
    g_dbus_connection_call(
        bus, service, path, service, method, args, type, G_DBUS_CALL_FLAGS_NONE, 5000, nullptr,
        [](GObject* bus, GAsyncResult* result, gpointer data) {
          std::unique_ptr<Reply> answer(static_cast<Reply*>(data));
          g_autoptr(GVariant) value = g_dbus_connection_call_finish(G_DBUS_CONNECTION(bus), result, nullptr);
          (*answer)(value);
        },
        new Reply(answer));
  }

  static void close(GDBusConnection* bus, guint id) {
    g_dbus_connection_call(bus, service, path, service, "CloseNotification", g_variant_new("(u)", id),
                           nullptr, G_DBUS_CALL_FLAGS_NO_AUTO_START, 5000, nullptr, nullptr, nullptr);
  }

  void receive(const char* name, GVariant* args) {
    guint id;
    const char* text;
    bool clicked = g_str_equal(name, "ActionInvoked");
    if (g_str_equal(name, "ActivationToken") && g_variant_is_of_type(args, G_VARIANT_TYPE("(us)"))) {
      g_variant_get(args, "(u&s)", &id, &text);
      token = {id, text};
      return;
    }
    if (clicked && g_variant_is_of_type(args, G_VARIANT_TYPE("(us)"))) {
      g_variant_get(args, "(u&s)", &id, &text);
      if (!g_str_equal(text, "default")) return;
    } else if (g_str_equal(name, "NotificationClosed") && g_variant_is_of_type(args, G_VARIANT_TYPE("(uu)"))) {
      g_variant_get_child(args, 0, "u", &id);
    } else {
      return;
    }
    for (auto it = shown.begin(); it != shown.end(); ++it) {
      if (it->second != id) continue;
      Target target = it->first;
      shown.erase(it);
      if (clicked) {
        close(bus, id);
        open(target, token.first == id ? token.second : "");
      }
      return;
    }
  }

 public:
  Notifications(GDBusConnection* bus, std::function<void(const Target&, const std::string&)> open) : bus(bus), open(open) {
    if (!bus) return;
    signals = g_dbus_connection_signal_subscribe(
        bus, service, service, nullptr, path, nullptr, G_DBUS_SIGNAL_FLAGS_NONE,
        [](GDBusConnection*, const char*, const char*, const char*, const char* name, GVariant* args,
           gpointer data) { static_cast<Notifications*>(data)->receive(name, args); },
        this, nullptr);
    owner = g_bus_watch_name_on_connection(
        bus, service, G_BUS_NAME_WATCHER_FLAGS_NONE, nullptr,
        [](GDBusConnection*, const char*, gpointer data) { static_cast<Notifications*>(data)->shown.clear(); },
        this, nullptr);
  }

  ~Notifications() {
    if (owner) g_bus_unwatch_name(owner);
    if (signals) g_dbus_connection_signal_unsubscribe(bus, signals);
    for (const auto& entry : shown) close(bus, entry.second);
  }

  void ask(Result done) {
    if (!bus) return done(false);
    call("GetCapabilities", nullptr, G_VARIANT_TYPE("(as)"), [done](GVariant* reply) { done(reply); });
  }

  void withdraw(const Target& target) {
    pending.erase(target);
    auto it = shown.find(target);
    if (it == shown.end()) return;
    close(bus, it->second);
    shown.erase(it);
  }

  void show(Target target, const char* title, const char* body, Result done) {
    if (!bus) return done(false);
    withdraw(target);
    auto request = pending[target] = ++serial;
    const char* actions[] = {"default", "Open", nullptr};
    GVariantBuilder hints;
    g_variant_builder_init(&hints, G_VARIANT_TYPE_VARDICT);
    g_variant_builder_add(&hints, "{sv}", "desktop-entry", g_variant_new_string(APPLICATION_ID));
    g_variant_builder_add(&hints, "{sv}", "suppress-sound", g_variant_new_boolean(TRUE));
    g_autofree char* text = g_markup_escape_text(body, -1);
    auto args = g_variant_new("(susss^asa{sv}i)", "Liquid", 0u, APPLICATION_ID, title, text, actions, &hints, -1);
    call("Notify", args, G_VARIANT_TYPE("(u)"),
         [weak = weak_from_this(), bus = bus, target, request, done](GVariant* reply) {
           guint id = 0;
           if (reply) g_variant_get(reply, "(u)", &id);
           auto self = weak.lock();
           if (self && self->pending.count(target) && self->pending.at(target) == request) {
             self->pending.erase(target);
             if (id) self->shown[target] = id;
           } else if (id) {
             close(bus, id);
           }
           done(id != 0);
         });
  }
};
