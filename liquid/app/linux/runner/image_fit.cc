#include "image_fit.h"

#include <gdk-pixbuf/gdk-pixbuf.h>

#include <algorithm>
#include <cmath>
#include <cstring>

namespace {
struct Size {
  bool jpeg, resize, fits;
  int edge;
  int longest = 0;
  bool refused = false, keep = false;

  static void ready(GdkPixbufLoader* loader, int width, int height, gpointer data) {
    auto& size = *static_cast<Size*>(data);
    size.longest = std::max(width, height);
    size.keep = size.fits && (!size.resize || size.longest <= size.edge);
    double pixels = double(width) * height;
    size.refused = pixels > (size.jpeg ? 200000000 : 64000000);
    double ratio = std::min(1.0, std::sqrt(64000000 / pixels));
    if (size.resize) ratio = std::min(ratio, double(size.edge) / size.longest);
    if (size.keep || size.refused) return gdk_pixbuf_loader_set_size(loader, 0, 0);
    gdk_pixbuf_loader_set_size(loader, std::max(1, int(width * ratio)),
                               std::max(1, int(height * ratio)));
  }
};

Fitted encode(GdkPixbuf* image, const char* quality) {
  g_autofree char* data = nullptr;
  gsize size;
  bool ok = quality ? gdk_pixbuf_save_to_buffer(image, &data, &size, "jpeg", nullptr, "quality",
                                                quality, nullptr)
                    : gdk_pixbuf_save_to_buffer(image, &data, &size, "png", nullptr, nullptr);
  if (!ok) return {{}, false, "unreadable"};
  return {std::string(data, size), quality != nullptr};
}
}

Fitted fit_image(const std::string& data, bool resize, int edge, size_t limit) {
  const bool jpeg = data.compare(0, 2, "\xff\xd8") == 0;
  const bool png = data.compare(0, 8, "\x89PNG\r\n\x1a\n") == 0;
  if (!jpeg && !png) {
    if (data.compare(0, 4, "GIF8") == 0 || (data.size() >= 12 && data.compare(8, 4, "WEBP") == 0))
      return data.size() <= limit ? Fitted{} : Fitted{{}, false, "tooLarge"};
    return {{}, false, "unreadable"};
  }
  Size size{jpeg, resize, data.size() <= limit, edge};
  g_autoptr(GdkPixbufLoader) loader =
      gdk_pixbuf_loader_new_with_type(jpeg ? "jpeg" : "png", nullptr);
  if (!loader) return {{}, false, "unreadable"};
  g_signal_connect(loader, "size-prepared", G_CALLBACK(Size::ready), &size);
  auto bytes = reinterpret_cast<const guchar*>(data.data());
  bool ok = true;
  for (size_t i = 0; i < data.size() && ok && !size.keep && !size.refused; i += 4096)
    ok = gdk_pixbuf_loader_write(loader, bytes + i, std::min<size_t>(4096, data.size() - i),
                                 nullptr);
  ok = gdk_pixbuf_loader_close(loader, nullptr) && ok;
  if (size.keep) return {};
  if (size.refused) return {{}, false, "tooLarge"};
  auto pixels = gdk_pixbuf_loader_get_pixbuf(loader);
  if (!pixels || !ok) return {{}, false, "unreadable"};
  g_autoptr(GdkPixbuf) source = gdk_pixbuf_apply_embedded_orientation(pixels);
  int width = gdk_pixbuf_get_width(source), height = gdk_pixbuf_get_height(source);
  if (png && resize && size.longest > edge) {
    auto result = encode(source, nullptr);
    if (result.bytes.size() <= limit) return result;
  }
  if (gdk_pixbuf_get_has_alpha(source)) {
    auto flat = gdk_pixbuf_composite_color_simple(source, width, height, GDK_INTERP_NEAREST, 255, 8,
                                                  0xffffff, 0xffffff);
    g_object_unref(source);
    source = flat;
  }
  int longest = std::max(width, height);
  int last = longest + 1;
  for (int base : {longest, edge}) {
    for (double step : {1., 0.75, 0.55}) {
      int side = std::max(1, int(std::round(base * step)));
      if (side >= last) continue;
      last = side;
      double ratio = double(side) / longest;
      g_autoptr(GdkPixbuf) smaller =
          side == longest
              ? nullptr
              : gdk_pixbuf_scale_simple(source, std::max(1, int(width * ratio)),
                                        std::max(1, int(height * ratio)), GDK_INTERP_BILINEAR);
      for (auto quality : {"92", "85", "78", "68"}) {
        auto result = encode(smaller ? smaller : source, quality);
        if (result.bytes.size() <= limit) return result;
      }
    }
    if (resize || longest <= edge) break;
  }
  return {{}, false, "tooLarge"};
}

Fitted print_jpeg(const uint8_t* pixels, size_t size, int64_t width, int64_t height) {
  if (width < 1 || height < 1 || width > 4000 || height > 4000 ||
      size != static_cast<size_t>(width * height * 4))
    return {};
  g_autoptr(GdkPixbuf) image =
      gdk_pixbuf_new_from_data(pixels, GDK_COLORSPACE_RGB, TRUE, 8, width, height, width * 4, nullptr, nullptr);
  return encode(image, "88");
}
