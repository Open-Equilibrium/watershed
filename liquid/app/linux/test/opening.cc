#include "../runner/opening.h"

#include <cassert>

struct Result {
  int answers = 0, status = 0;
  std::string message;
  GSubprocess* child;
};

static void launch(Result& result, const char* script, guint wait) {
  result.child = g_subprocess_new(G_SUBPROCESS_FLAGS_STDERR_PIPE, nullptr, "/bin/sh", "-c", script, nullptr);
  assert(result.child);
  Opening::follow(result.child, [&result](int status, const char* message) {
    ++result.answers;
    result.status = status;
    result.message = message;
  }, wait);
  while (!result.answers) g_main_context_iteration(nullptr, TRUE);
}

int main() {
  Result failed;
  launch(failed, "echo 'no browser' >&2; exit 3", 60000);
  assert(failed.status == 3 && failed.message == "no browser\n");

  Result handed;
  launch(handed, "sleep 20 & exit 0", 60000);
  assert(handed.status == 0);

  Result held;
  launch(held, "sleep 1; head -c 1000000 /dev/zero >&2 || exit 4; exit 3", 200);
  assert(held.status == 0);
  bool over = false;
  g_subprocess_wait_async(held.child, nullptr, [](GObject*, GAsyncResult*, gpointer over) {
    *static_cast<bool*>(over) = true;
  }, &over);
  while (!over) g_main_context_iteration(nullptr, TRUE);
  while (g_main_context_iteration(nullptr, FALSE)) {
  }
  assert(g_subprocess_get_exit_status(held.child) == 3);
  assert(failed.answers == 1 && handed.answers == 1 && held.answers == 1);
}
