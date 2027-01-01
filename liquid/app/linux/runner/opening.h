#pragma once

#include <gio/gio.h>

#include <functional>
#include <memory>
#include <string>
#include <utility>

using Opened = std::function<void(int status, const char* message)>;

class Opening {
 public:
  static void follow(GSubprocess* child, Opened opened, guint wait = 2000) {
    Owner opening(new Opening(child, std::move(opened)));
    read(opening);
    g_subprocess_wait_async(child, nullptr, ended, new Owner(opening));
    g_timeout_add_full(G_PRIORITY_DEFAULT, wait, late, new Owner(opening),
                       [](gpointer data) { delete static_cast<Owner*>(data); });
  }

  ~Opening() { g_object_unref(child); }
  Opening(const Opening&) = delete;

 private:
  using Owner = std::shared_ptr<Opening>;
  static constexpr size_t kMostSaid = 8192;

  Opening(GSubprocess* child, Opened opened)
      : child(G_SUBPROCESS(g_object_ref(child))), opened(std::move(opened)) {}

  void answer() {
    if (!opened) return;
    auto tell = std::exchange(opened, nullptr);
    auto text = std::exchange(said, {});
    g_autofree char* message = g_utf8_make_valid(text.data(), text.size());
    tell(status, message);
  }

  static void read(const Owner& opening) {
    g_input_stream_read_async(g_subprocess_get_stderr_pipe(opening->child), opening->part,
                              sizeof opening->part, G_PRIORITY_DEFAULT_IDLE, nullptr, heard,
                              new Owner(opening));
  }

  static void heard(GObject* pipe, GAsyncResult* result, gpointer data) {
    std::unique_ptr<Owner> owner(static_cast<Owner*>(data));
    auto& opening = **owner;
    auto length = g_input_stream_read_finish(G_INPUT_STREAM(pipe), result, nullptr);
    if (length > 0) {
      if (opening.opened && opening.said.size() < kMostSaid)
        opening.said.append(opening.part, length);
      return read(*owner);
    }
    opening.silent = true;
    if (opening.over) opening.answer();
  }

  static void ended(GObject*, GAsyncResult* result, gpointer data) {
    std::unique_ptr<Owner> owner(static_cast<Owner*>(data));
    auto& opening = **owner;
    g_subprocess_wait_finish(opening.child, result, nullptr);
    opening.status = g_subprocess_get_if_exited(opening.child)
                         ? g_subprocess_get_exit_status(opening.child)
                         : -g_subprocess_get_term_sig(opening.child);
    opening.over = true;
    if (!opening.status || opening.silent) opening.answer();
  }

  static gboolean late(gpointer data) {
    (*static_cast<Owner*>(data))->answer();
    return G_SOURCE_REMOVE;
  }

  GSubprocess* child;
  Opened opened;
  std::string said;
  char part[4096];
  int status = 0;
  bool over = false, silent = false;
};
