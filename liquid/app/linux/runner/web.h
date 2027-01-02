#pragma once

#include <webkit2/webkit2.h>

#include <functional>
#include <map>
#include <memory>
#include <string>

using Answer = std::function<void(bool, const char*)>;
using Done = std::function<void(const char*)>;

struct Event {
  int64_t id;
  std::string what, url = "", why = "", file = "";
  std::string kind = "", before = "";
  bool main = false, pressed = false, back = false, committed = false, reload = false;
};

using Tell = std::function<void(const Event&, Answer)>;

bool wait_for_web_probe(GSubprocess* probe, guint milliseconds);
bool allow_selection(WebKitWebView* view);

struct Web {
  static void prepare();
  struct Launchers {
    GSubprocessLauncher* programs;
    GAppLaunchContext* applications;
  };
  static const Launchers& launcher();
  Web(GtkLayout* layout, std::string rules, Tell tell, guint limit = 2048);
  ~Web();
  void open(int64_t id, const std::string& store, Done done);
  void sealed(int64_t id, bool network, bool scripts, std::string channel, Done done);
  int64_t pressed = 0;
  gint64 until = 0;
  guint32 noted = 0;
  bool takePress(int64_t id);
  void loadHtml(int64_t id, const char* html);
  void remove(const std::string& store, Done done);
  void clear(const std::string& store, Done done);
  void close(int64_t id);
  std::map<int64_t, WebKitWebView*> pages;
  GtkLayout* layout;
  GtkWidget *flutter = nullptr, *events = nullptr;
  std::string rules;
  Tell tell;
  guint limit;
  std::map<std::string, WebKitWebContext*> stores;
  std::shared_ptr<bool> alive = std::make_shared<bool>(true);
  WebKitWebContext* context(const std::string& name);
};
