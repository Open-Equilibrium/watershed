#pragma once

#include <cstdint>
#include <string>

struct Fitted {
  std::string bytes;
  bool jpeg = false;
  const char* error = nullptr;
};

Fitted fit_image(const std::string& data, bool resize, int edge, size_t limit);
Fitted print_jpeg(const uint8_t* pixels, size_t size, int64_t width, int64_t height);
