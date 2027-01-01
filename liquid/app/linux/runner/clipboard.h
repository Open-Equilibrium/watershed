#pragma once

#include <gtk/gtk.h>

#include <functional>
#include <map>
#include <string>
#include <vector>

using Flavors = std::map<std::string, std::string>;

struct Paste {
  Flavors values;
  std::vector<std::string> files;
  int skipped = 0;
  gint64 change = 0;
  const char* error = nullptr;

  bool empty() const { return values.empty() && files.empty() && !skipped; }
};

void watch_clipboard(GtkClipboard* board);
using Answer = std::function<void(const Paste&)>;
void read_clipboard(GtkClipboard* board, Answer answer, guint seconds = 10);
bool write_clipboard(GtkClipboard* board, Flavors values);
