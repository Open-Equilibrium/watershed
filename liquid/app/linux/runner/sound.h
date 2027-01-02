#pragma once

#include <dlfcn.h>
#include <gtk/gtk.h>

#include <cmath>

inline bool play_tone() {
  static auto library = dlopen("libpulse-simple.so.0", RTLD_NOW | RTLD_LOCAL);
  if (!library) return false;
  struct SampleSpec {
    int format;
    guint32 rate;
    guint8 channels;
  };
  using Open = void* (*)(const char*, const char*, int, const char*, const char*, const SampleSpec*,
                         const void*, const void*, int*);
  using Write = int (*)(void*, const void*, size_t, int*);
  auto open = reinterpret_cast<Open>(dlsym(library, "pa_simple_new"));
  auto write = reinterpret_cast<Write>(dlsym(library, "pa_simple_write"));
  auto drain = reinterpret_cast<int (*)(void*, int*)>(dlsym(library, "pa_simple_drain"));
  auto close = reinterpret_cast<void (*)(void*)>(dlsym(library, "pa_simple_free"));
  if (!open || !write || !drain || !close) return false;
  constexpr int playback = 1, unsigned8 = 0;
  constexpr SampleSpec mono{unsigned8, 24000, 1};
  auto stream = open(nullptr, "Liquid", playback, nullptr, "Notification", &mono, nullptr, nullptr, nullptr);
  if (!stream) return false;
  guint8 samples[4800];
  for (size_t i = 0; i < sizeof samples; ++i) {
    double t = double(i) / mono.rate;
    samples[i] = std::round(128 + 36 * std::sin(2 * G_PI * 880 * t) * (1 - std::exp(-500 * t)) * std::exp(-22 * t));
  }
  bool played = write(stream, samples, sizeof samples, nullptr) == 0 && drain(stream, nullptr) == 0;
  close(stream);
  return played;
}

inline void play_sound() {
  static bool playing = false;
  if (playing) return;
  playing = true;
  g_autoptr(GTask) task = g_task_new(nullptr, nullptr, [](GObject*, GAsyncResult* result, gpointer) {
    playing = false;
    if (!g_task_propagate_boolean(G_TASK(result), nullptr)) gdk_display_beep(gdk_display_get_default());
  }, nullptr);
  g_task_run_in_thread(task, [](GTask* task, gpointer, gpointer, GCancellable*) {
    g_task_return_boolean(task, play_tone());
  });
}
