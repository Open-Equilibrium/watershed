#include <flutter_linux/flutter_linux.h>
#include <glib/gstdio.h>
#include <malloc.h>

#include <memory>

#include "spelling.h"

namespace {
using Labels = std::map<std::string, std::string>;

Labels language_names() {
  Labels labels;
  g_autofree char* data = nullptr;
  if (!g_file_get_contents("/usr/share/xml/iso-codes/iso_639.xml", &data, nullptr, nullptr))
    return labels;
  GMarkupParser parser{};
  parser.start_element = [](GMarkupParseContext*, const char*, const char** keys,
                             const char** values, gpointer result, GError**) {
    const char *code = nullptr, *name = nullptr;
    for (int i = 0; keys[i]; ++i) {
      if (g_str_equal(keys[i], "iso_639_1_code")) code = values[i];
      if (g_str_equal(keys[i], "name")) name = values[i];
    }
    if (code && name) (*static_cast<Labels*>(result))[code] = name;
  };
  g_autoptr(GMarkupParseContext) context =
      g_markup_parse_context_new(&parser, GMarkupParseFlags{}, &labels, nullptr);
  g_markup_parse_context_parse(context, data, -1, nullptr);
  return labels;
}

struct Request {
  FlMethodCall* call;
  std::string method, text, language;
  bool enabled = false;
  FlValue* result = nullptr;
};

void answer(Request& request, std::unique_ptr<Spelling>& spelling) {
  g_autofree char* folder = g_build_filename(g_get_user_config_dir(), "liquid", nullptr);
  g_autofree char* off = g_build_filename(folder, "spelling-off", nullptr);
  auto& result = request.result;
  if (request.method == "settings") {
    if (spelling) spelling->refresh();
    else spelling = std::make_unique<Spelling>();
    result = fl_value_new_map();
    auto names = fl_value_new_map();
    static const auto labels = language_names();
    for (const auto& language : spelling->languages()) {
      auto base = language.substr(0, language.find_first_of("_-"));
      auto name = labels.find(base);
      std::string label = name == labels.end() ? language : name->second + " (" + language + ")";
      fl_value_set_string_take(names, language.c_str(), fl_value_new_string(label.c_str()));
    }
    fl_value_set_string_take(result, "languages", names);
    fl_value_set_string_take(result, "enabled", fl_value_new_bool(!g_file_test(off, G_FILE_TEST_EXISTS)));
    fl_value_set_string_take(result, "learnByLanguage", fl_value_new_bool(true));
    fl_value_set_string_take(result, "install", fl_value_new_string(
        "No dictionaries. Install hunspell-en-us or hunspell-de-de."));
  } else if (request.method == "enable") {
    if (request.enabled) g_unlink(off);
    else if (!g_mkdir_with_parents(folder, 0700)) g_file_set_contents(off, "", 0, nullptr);
  } else if (spelling && request.method == "learn") {
    spelling->learn(request.text, request.language);
  } else if (spelling && request.method == "check") {
    result = fl_value_new_list();
    for (const auto& [start, end, language] : spelling->check(request.text, request.language)) {
      auto hit = fl_value_new_list();
      fl_value_append_take(hit, fl_value_new_int(start));
      fl_value_append_take(hit, fl_value_new_int(end));
      fl_value_append_take(hit, fl_value_new_string(language.c_str()));
      fl_value_append_take(result, hit);
    }
  } else if (spelling && request.method == "guesses") {
    result = fl_value_new_list();
    for (const auto& guess : spelling->guesses(request.text, request.language))
      fl_value_append_take(result, fl_value_new_string(guess.c_str()));
  }
}

gpointer run(gpointer data) {
  auto queue = static_cast<GAsyncQueue*>(data);
  std::unique_ptr<Spelling> spelling;
  for (bool used = false;;) {
    auto item = used ? g_async_queue_timeout_pop(queue, 60 * G_USEC_PER_SEC) : g_async_queue_pop(queue);
    if (item == queue) break;
    used = item;
    if (!used) {
      if (spelling) spelling->clear();
      malloc_trim(0);
      continue;
    }
    answer(*static_cast<Request*>(item), spelling);
    g_idle_add([](gpointer data) -> gboolean {
      std::unique_ptr<Request> request(static_cast<Request*>(data));
      fl_method_call_respond_success(request->call, request->result, nullptr);
      if (request->result) fl_value_unref(request->result);
      g_object_unref(request->call);
      return G_SOURCE_REMOVE;
    }, item);
  }
  g_async_queue_unref(queue);
  return nullptr;
}

void enqueue(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  auto request = new Request{FL_METHOD_CALL(g_object_ref(call)), fl_method_call_get_name(call), {}, {}};
  auto args = fl_method_call_get_args(call);
  if (args && fl_value_get_type(args) == FL_VALUE_TYPE_BOOL) request->enabled = fl_value_get_bool(args);
  if (args && fl_value_get_type(args) == FL_VALUE_TYPE_MAP) {
    auto text = fl_value_lookup_string(args, "text");
    auto language = fl_value_lookup_string(args, "language");
    if (text && fl_value_get_type(text) == FL_VALUE_TYPE_STRING) request->text = fl_value_get_string(text);
    if (language && fl_value_get_type(language) == FL_VALUE_TYPE_STRING)
      request->language = fl_value_get_string(language);
  }
  g_async_queue_push(static_cast<GAsyncQueue*>(data), request);
}
}

void register_spelling(FlMethodChannel* channel) {
  auto queue = g_async_queue_new();
  g_thread_unref(g_thread_new("spelling", run, queue));
  fl_method_channel_set_method_call_handler(channel, enqueue, queue, [](gpointer queue) {
    g_async_queue_push(static_cast<GAsyncQueue*>(queue), queue);
  });
}
