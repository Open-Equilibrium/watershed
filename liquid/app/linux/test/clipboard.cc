#include "../runner/clipboard.h"

#include "../runner/image_fit.h"

#include <cassert>
#include <cstring>

static Paste read(GtkClipboard* board, guint seconds = 10) {
  Paste result;
  bool done = false;
  read_clipboard(
      board,
      [&](Paste paste) {
        result = std::move(paste);
        done = true;
      },
      seconds);
  while (!done) g_main_context_iteration(nullptr, TRUE);
  return result;
}

using Offers = std::vector<std::pair<std::string, std::string>>;

static void offer(GtkClipboard* board, Offers& offers) {
  std::vector<GtkTargetEntry> entries;
  for (auto& [type, data] : offers) entries.push_back({type.data(), 0, guint(entries.size())});
  gtk_clipboard_set_with_data(
      board, entries.data(), entries.size(),
      [](GtkClipboard*, GtkSelectionData* selection, guint index, gpointer value) {
        auto& [type, bytes] = static_cast<Offers*>(value)->at(index);
        if (bytes == "late") g_usleep(3 * G_USEC_PER_SEC);
        if (bytes == "file:///once")
          gtk_clipboard_clear(gtk_clipboard_get(GDK_SELECTION_CLIPBOARD));
        gtk_selection_data_set(selection, gtk_selection_data_get_target(selection), 8,
                               reinterpret_cast<const guchar*>(bytes.data()), bytes.size());
      },
      nullptr, &offers);
}

static Paste from(GtkClipboard* board, Offers offers) {
  offer(board, offers);
  auto paste = read(board);
  gtk_clipboard_clear(board);
  return paste;
}

int main(int argc, char** argv) {
  gtk_init(&argc, &argv);
  auto board = gtk_clipboard_get(GDK_SELECTION_CLIPBOARD);
  if (argc > 1) {
    Offers offers{{"UTF8_STRING", "slow"}, {"text/html", "late"}};
    if (!strcmp(argv[1], "once")) offers = {{"text/uri-list", "file:///once"}};
    offer(board, offers);
    gtk_main();
  }
  watch_clipboard(board);
  auto start = [&](const char* kind) {
    char* command[] = {argv[0], const_cast<char*>(kind), nullptr};
    assert(g_spawn_async(nullptr, command, nullptr, G_SPAWN_DEFAULT, nullptr, nullptr, nullptr,
                         nullptr));
  };
  Paste slow, once;
  start("late");
  while (slow.values["text"] != "slow") slow = read(board, 1);
  assert(!slow.error && !slow.values.count("html"));
  start("once");
  while (once.files.empty()) once = read(board);
  assert(!once.error);

  std::string list = "cut\nfile:///tmp/a%20b\nfile://remote/etc/test\nhttps://example.org/a";
  auto files = from(board, {{"application/vnd.portal.filetransfer", "unknown"},
                            {"x-special/gnome-copied-files", list}});
  assert(files.files == std::vector<std::string>{"/tmp/a b"});
  auto unnamed = from(board, {{"x-special/gnome-copied-files", "copy\nfile:///tmp/%FF"},
                              {"text/uri-list", "file:///tmp/%FF"},
                              {"UTF8_STRING", "file:///tmp/%FF"}});
  assert(!unnamed.error && unnamed.skipped == 1);
  assert(unnamed.files.empty() && unnamed.values.empty());
  auto mixed = from(board, {{"text/uri-list", "file:///tmp/%FF\r\nfile:///tmp/a"}});
  assert(mixed.skipped == 1 && mixed.files == std::vector<std::string>{"/tmp/a"});
  auto link = from(board, {{"text/x-moz-url", std::string("h\0t\0t\0p\0:\0/\0/\0a\0\n\0A\0", 20)}});
  assert(link.values["text"] == "http://a" && link.values["urlName"] == "A");
  std::string huge(10 * 1024 * 1024 + 1, 'a');
  auto part = from(board, {{"UTF8_STRING", "short"}, {"text/html", huge}});
  assert(!part.error && part.values["text"] == "short");
  assert(!g_strcmp0(from(board, {{"text/html", huge}}).error, "tooLarge"));
  std::string table = "<table><tr><td>12</td></tr></table>";
  assert(write_clipboard(board, {{"html", table}, {"text", "12"}, {"cells", "typed"}}));
  auto paste = read(board);
  while (g_main_context_iteration(nullptr, FALSE)) {
  }
  assert(read(board).change == paste.change);
  assert(paste.values["html"] == table && paste.values["cells"] == "typed");
  g_autofree char* text = gtk_clipboard_wait_for_text(board);
  assert(g_strcmp0(text, "12") == 0);
  gtk_clipboard_set_text(board, "12", -1);
  auto plain = read(board);
  assert(plain.values["text"] == "12" && plain.values.count("cells") == 0);
  assert(plain.change != paste.change);

  g_autoptr(GdkPixbuf) pixels = gdk_pixbuf_new(GDK_COLORSPACE_RGB, TRUE, 8, 3000, 1500);
  gdk_pixbuf_fill(pixels, 0x11223388);
  g_autofree char* data = nullptr;
  gsize size = 0;
  assert(gdk_pixbuf_save_to_buffer(pixels, &data, &size, "png", nullptr, nullptr));
  std::string png(data, size);
  assert(write_clipboard(board, {{"image", png}}));
  assert(read(board).values["image"] == png);
  const uint8_t pixel[] = {123, 80, 5, 255};
  auto printed = print_jpeg(pixel, sizeof pixel, 1, 1);
  assert(printed.jpeg && printed.bytes.compare(0, 2, "\xff\xd8") == 0);
  assert(print_jpeg(pixel, sizeof pixel, 2, 1).bytes.empty());
  auto fit = fit_image(png, true, 2000, 10485760);
  assert(!fit.error && !fit.jpeg && !fit.bytes.empty());
  g_autoptr(GInputStream) stream =
      g_memory_input_stream_new_from_data(fit.bytes.data(), fit.bytes.size(), nullptr);
  g_autoptr(GdkPixbuf) image = gdk_pixbuf_new_from_stream(stream, nullptr, nullptr);
  assert(gdk_pixbuf_get_width(image) == 2000 && gdk_pixbuf_get_height(image) == 1000);
  auto kept = fit_image(png, false, 2000, 10485760);
  assert(!kept.error && kept.bytes.empty());
  std::string vast("\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0N \0\0N \x08\6\0\0\0\xe3pF9\0\0\0\1IDATx", 42);
  assert(g_strcmp0(fit_image(vast, true, 2000, 10).error, "tooLarge") == 0);
  assert(g_strcmp0(fit_image(png, true, 2000, 100).error, "tooLarge") == 0);
  assert(g_strcmp0(fit_image("bad", true, 2000, 100).error, "unreadable") == 0);
}
