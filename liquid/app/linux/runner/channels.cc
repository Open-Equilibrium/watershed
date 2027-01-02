#include <flutter_linux/flutter_linux.h>

#include "clipboard.h"
#include "image_fit.h"

namespace {
FlValue* bytes(const std::string& value) {
  return fl_value_new_uint8_list(reinterpret_cast<const uint8_t*>(value.data()), value.size());
}

std::string binary(FlValue* value) {
  return {reinterpret_cast<const char*>(fl_value_get_uint8_list(value)),
          fl_value_get_length(value)};
}

void clipboard_call(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  auto board = GTK_CLIPBOARD(data);
  std::string method = fl_method_call_get_name(call);
  if (method == "read") {
    g_object_ref(call);
    return read_clipboard(board, [call](const Paste& paste) {
      [[maybe_unused]] g_autoptr(FlMethodCall) held = call;
      if (paste.error) {
        fl_method_call_respond_error(call, paste.error, "Could not read the clipboard.", nullptr,
                                     nullptr);
        return;
      }
      g_autoptr(FlValue) result = fl_value_new_map();
      fl_value_set_string_take(result, "change", fl_value_new_int(paste.change));
      for (auto& [key, value] : paste.values)
        fl_value_set_string_take(
            result, key.c_str(),
            key == "image" ? bytes(value) : fl_value_new_string(value.c_str()));
      if (paste.skipped)
        fl_value_set_string_take(result, "skipped", fl_value_new_int(paste.skipped));
      if (!paste.files.empty()) {
        auto files = fl_value_new_list();
        for (auto& path : paste.files)
          fl_value_append_take(files, fl_value_new_string(path.c_str()));
        fl_value_set_string_take(result, "files", files);
      }
      fl_method_call_respond_success(call, result, nullptr);
    });
  }
  if (method != "write") return (void)fl_method_call_respond_not_implemented(call, nullptr);
  auto args = fl_method_call_get_args(call);
  Flavors values;
  for (auto key : {"text", "html", "cells", "copyId"}) {
    auto value = fl_value_lookup_string(args, key);
    if (value && fl_value_get_type(value) == FL_VALUE_TYPE_STRING)
      values[key] = fl_value_get_string(value);
  }
  auto image = fl_value_lookup_string(args, "image");
  if (image && fl_value_get_type(image) == FL_VALUE_TYPE_UINT8_LIST)
    values["image"] = binary(image);
  if (write_clipboard(board, std::move(values)))
    fl_method_call_respond_success(call, nullptr, nullptr);
  else
    fl_method_call_respond_error(call, "unwritten", "The clipboard did not take the copy.", nullptr,
                                 nullptr);
}

void fit(GTask* task, gpointer source, gpointer, GCancellable*) {
  static GMutex mutex;
  [[maybe_unused]] g_autoptr(GMutexLocker) lock = g_mutex_locker_new(&mutex);
  auto args = fl_method_call_get_args(FL_METHOD_CALL(source));
  auto data = fl_value_lookup_string(args, "bytes");
  auto result = g_str_equal(fl_method_call_get_name(FL_METHOD_CALL(source)), "printJpeg")
                    ? print_jpeg(fl_value_get_uint8_list(data), fl_value_get_length(data),
                                 fl_value_get_int(fl_value_lookup_string(args, "width")),
                                 fl_value_get_int(fl_value_lookup_string(args, "height")))
                    : fit_image(binary(data), fl_value_get_bool(fl_value_lookup_string(args, "resize")),
                                fl_value_get_int(fl_value_lookup_string(args, "maxEdge")),
                                fl_value_get_int(fl_value_lookup_string(args, "maxBytes")));
  g_task_return_pointer(task, new Fitted(std::move(result)), nullptr);
}

void fitted(GObject* source, GAsyncResult* task, gpointer) {
  auto call = FL_METHOD_CALL(source);
  auto result = static_cast<Fitted*>(g_task_propagate_pointer(G_TASK(task), nullptr));
  if (g_str_equal(fl_method_call_get_name(call), "printJpeg")) {
    g_autoptr(FlValue) jpeg = result->bytes.empty() ? fl_value_new_null() : bytes(result->bytes);
    fl_method_call_respond_success(call, jpeg, nullptr);
  } else if (result->error) {
    fl_method_call_respond_error(call, result->error, nullptr, nullptr, nullptr);
  } else {
    g_autoptr(FlValue) answer = nullptr;
    if (!result->bytes.empty()) {
      answer = fl_value_new_map();
      fl_value_set_string_take(answer, "bytes", bytes(result->bytes));
      fl_value_set_string_take(answer, "jpeg", fl_value_new_bool(result->jpeg));
    }
    fl_method_call_respond_success(call, answer, nullptr);
  }
  delete result;
}

void image_call(FlMethodChannel*, FlMethodCall* call, gpointer) {
  auto name = fl_method_call_get_name(call);
  if (!g_str_equal(name, "fit") && !g_str_equal(name, "printJpeg"))
    return (void)fl_method_call_respond_not_implemented(call, nullptr);
  g_autoptr(GTask) task = g_task_new(call, nullptr, fitted, nullptr);
  g_task_run_in_thread(task, fit);
}
}

void install_clipboard(FlView* view, FlMethodChannel* clipboard, FlMethodChannel* image) {
  auto board = gtk_widget_get_clipboard(GTK_WIDGET(view), GDK_SELECTION_CLIPBOARD);
  watch_clipboard(board);
  fl_method_channel_set_method_call_handler(clipboard, clipboard_call, board, nullptr);
  fl_method_channel_set_method_call_handler(image, image_call, nullptr, nullptr);
}
