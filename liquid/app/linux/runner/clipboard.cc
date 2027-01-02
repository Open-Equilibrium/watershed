#include "clipboard.h"

#include <algorithm>
#include <cstring>
#include <utility>

namespace {
constexpr char cells[] = "application/vnd.openequilibrium.liquid.cells";
gint64 change = 0;

struct Target {
  const char* type;
  const char* key;
};

constexpr Target targets[] = {
    {"application/vnd.portal.filetransfer", "portal"},
    {"application/vnd.portal.files", "portal"},
    {"x-special/gnome-copied-files", "files"},
    {"text/uri-list", "files"},
    {"UTF8_STRING", "text"},
    {"text/plain;charset=utf-8", "text"},
    {"text/plain", "text"},
    {"COMPOUND_TEXT", "text"},
    {"STRING", "text"},
    {"text/html", "html"},
    {"text/html;charset=utf-8", "html"},
    {"text/html;charset=UTF-8", "html"},
    {"text/x-moz-url", "link"},
    {"vscode-editor-data", "vscode"},
    {"application/vnd.code.copyMetadata", "vscode"},
    {cells, "cells"},
    {"application/vnd.openequilibrium.liquid.copy", "copyId"},
    {"image/png", "image"},
};

void serve(GtkClipboard*, GtkSelectionData* selection, guint index, gpointer data) {
  const auto& value = static_cast<Flavors*>(data)->at(targets[index].key);
  if (!strcmp(targets[index].key, "text")) {
    gtk_selection_data_set_text(selection, value.data(), value.size());
  } else {
    gtk_selection_data_set(selection, gtk_selection_data_get_target(selection), 8,
                           reinterpret_cast<const guchar*>(value.data()), value.size());
  }
}

struct Read;
Read* active = nullptr;

struct Read {
  GtkClipboard* board;
  std::vector<Answer> answers;
  guint wait = 0;
  int tries = 3;
  Paste paste, once;
  std::vector<std::pair<GdkAtom, std::string>> pending;
  std::string portal;

  static gboolean begin(gpointer data) {
    auto read = static_cast<Read*>(data);
    if (read->abandoned()) return G_SOURCE_REMOVE;
    read->paste = {};
    read->paste.change = change;
    read->pending.clear();
    read->portal.clear();
    gtk_clipboard_request_targets(read->board, offered, data);
    return G_SOURCE_REMOVE;
  }

  bool abandoned() {
    if (!answers.empty()) return false;
    delete this;
    return true;
  }

  static gboolean expired(gpointer data) {
    auto read = static_cast<Read*>(data);
    read->wait = 0;
    read->paste.error = "unavailable";
    read->respond();
    return G_SOURCE_REMOVE;
  }

  void respond() {
    if (paste.empty() && !once.empty()) paste = std::move(once);
    if (paste.change != change)
      paste.error = "changed";
    else if (!paste.empty())
      paste.error = nullptr;
    if (wait) g_source_remove(wait);
    active = nullptr;
    for (auto& answer : std::exchange(answers, {})) answer(paste);
  }

  void skip(const std::string& key) {
    pending.erase(std::remove_if(pending.begin(), pending.end(),
                                 [&](auto& target) { return target.second == key; }),
                  pending.end());
  }

  static void retrieved(GObject* source, GAsyncResult* result, gpointer data) {
    auto read = static_cast<Read*>(data);
    g_autoptr(GVariant) reply =
        g_dbus_connection_call_finish(G_DBUS_CONNECTION(source), result, nullptr);
    if (read->abandoned()) return;
    if (reply) {
      g_autoptr(GVariant) paths = g_variant_get_child_value(reply, 0);
      GVariantIter iter;
      g_variant_iter_init(&iter, paths);
      const char* path;
      while (g_variant_iter_next(&iter, "&s", &path)) {
        if (g_path_is_absolute(path)) read->paste.files.emplace_back(path);
      }
    }
    if (read->paste.files.empty()) read->paste.error = "unavailable";
    read->next();
  }

  static void connected(GObject*, GAsyncResult* result, gpointer data) {
    auto read = static_cast<Read*>(data);
    g_autoptr(GDBusConnection) bus = g_bus_get_finish(result, nullptr);
    if (read->abandoned()) return;
    if (!bus) return read->next();
    g_dbus_connection_call(
        bus, "org.freedesktop.portal.Documents", "/org/freedesktop/portal/documents",
        "org.freedesktop.portal.FileTransfer", "RetrieveFiles",
        g_variant_new("(sa{sv})", read->portal.c_str(), nullptr),
        G_VARIANT_TYPE("(as)"), G_DBUS_CALL_FLAGS_NONE, 3000, nullptr, retrieved, data);
  }

  void files(const char* list) {
    g_auto(GStrv) uris = g_uri_list_extract_uris(list);
    for (auto uri = uris; *uri; ++uri) {
      g_autofree char* host = nullptr;
      g_autofree char* path = g_filename_from_uri(*uri, &host, nullptr);
      if (!path || (host && g_ascii_strcasecmp(host, "localhost"))) continue;
      if (g_utf8_validate(path, -1, nullptr))
        paste.files.emplace_back(path);
      else
        ++paste.skipped;
    }
  }

  void link(const std::string& value) {
    auto split = value.find('\n');
    auto url = value.substr(0, split);
    if (!url.empty() && url.back() == '\r') url.pop_back();
    auto text = paste.values.emplace("text", url).first;
    if (split != std::string::npos && text->second == url)
      paste.values["urlName"] = value.substr(split + 1);
  }

  void take(GtkSelectionData* selection, const std::string& key) {
    int length;
    auto bytes =
        reinterpret_cast<const char*>(gtk_selection_data_get_data_with_length(selection, &length));
    if (!bytes || length <= 0) return;
    if (length > (key == "image" ? 50 : 10) * 1024 * 1024) {
      paste.error = "tooLarge";
      return skip(key);
    }
    if (key == "image") {
      paste.values[key].assign(bytes, length);
      return;
    }
    g_autofree char* decoded = nullptr;
    if (key == "text") {
      decoded = reinterpret_cast<char*>(gtk_selection_data_get_text(selection));
      if (decoded && g_utf8_validate(decoded, -1, nullptr)) paste.values[key] = decoded;
      return;
    }
    const bool bom =
        length >= 2 && (!memcmp(bytes, "\xff\xfe", 2) || !memcmp(bytes, "\xfe\xff", 2));
    if (bom || ((key == "link" || key == "html") && memchr(bytes, 0, length - 1))) {
      gsize written;
      decoded = g_convert(bytes, length, "UTF-8", bom ? "UTF-16" : "UTF-16LE", nullptr, &written,
                          nullptr);
      if (!decoded) return;
      bytes = decoded;
      length = written;
    }
    while (length && !bytes[length - 1]) --length;
    if (!length || !g_utf8_validate(bytes, length, nullptr)) return;
    std::string value(bytes, length);
    if (key == "files")
      files(value.c_str());
    else if (key == "portal")
      portal = value;
    else if (key == "link")
      link(value);
    else
      paste.values[key] = std::move(value);
  }

  static void received(GtkClipboard*, GtkSelectionData* selection, gpointer data) {
    auto read = static_cast<Read*>(data);
    if (read->abandoned()) return;
    auto key = read->pending.back().second;
    read->pending.pop_back();
    read->take(selection, key);
    if (key != "portal" || read->portal.empty()) return read->next();
    read->skip(key);
    g_bus_get(G_BUS_TYPE_SESSION, nullptr, connected, data);
  }

  bool wanted(const std::string& key) {
    if (paste.values.count(key)) return false;
    if (!paste.files.empty()) return key == "text";
    if (paste.skipped) return false;
    auto text = paste.values.find("text");
    return key != "image" || text == paste.values.end() || text->second.size() < 8192;
  }

  void next() {
    while (!pending.empty() && paste.change == change) {
      const auto& target = pending.back();
      if (wanted(target.second))
        return gtk_clipboard_request_contents(board, target.first, received, this);
      pending.pop_back();
    }
    if (paste.change != change && --tries) {
      if (!paste.empty()) once = std::move(paste);
      once.values.erase("copyId");
      once.change = change;
      return (void)begin(this);
    }
    respond();
    delete this;
  }

  static void offered(GtkClipboard*, GdkAtom* atoms, gint count, gpointer data) {
    auto read = static_cast<Read*>(data);
    if (read->abandoned()) return;
    for (const auto& target : targets) {
      auto atom = gdk_atom_intern_static_string(target.type);
      if (count > 0 && std::find(atoms, atoms + count, atom) != atoms + count)
        read->pending.emplace_back(atom, target.key);
    }
    std::reverse(read->pending.begin(), read->pending.end());
    read->next();
  }
};
}

void watch_clipboard(GtkClipboard* board) {
  g_signal_connect(board, "owner-change",
                   G_CALLBACK(+[](GtkClipboard*, GdkEventOwnerChange*, gpointer) { ++change; }),
                   nullptr);
}

void read_clipboard(GtkClipboard* board, Answer answer, guint seconds) {
  if (active) return active->answers.push_back(std::move(answer));
  gdk_display_sync(gtk_clipboard_get_display(board));
  active = new Read{board, {std::move(answer)}};
  active->wait = g_timeout_add_seconds(seconds, Read::expired, active);
  g_idle_add_full(G_PRIORITY_HIGH_IDLE, Read::begin, active, nullptr);
}

bool write_clipboard(GtkClipboard* board, Flavors values) {
  std::vector<GtkTargetEntry> entries;
  for (guint i = 0; i < G_N_ELEMENTS(targets); ++i) {
    const auto& target = targets[i];
    if (values.count(target.key)) entries.push_back({const_cast<char*>(target.type), 0, i});
  }
  if (entries.empty()) return false;
  auto copy = new Flavors(std::move(values));
  if (!gtk_clipboard_set_with_data(
          board, entries.data(), entries.size(), serve,
          [](GtkClipboard*, gpointer data) { delete static_cast<Flavors*>(data); }, copy)) {
    delete copy;
    return false;
  }
  gtk_clipboard_set_can_store(board, nullptr, 0);
  return true;
}
