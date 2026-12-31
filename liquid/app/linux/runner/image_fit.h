#pragma once

#include <string>

struct Fitted {
  std::string bytes;
  bool jpeg = false;
  const char* error = nullptr;
};

Fitted fit_image(const std::string& data, bool resize, int edge, size_t limit);
