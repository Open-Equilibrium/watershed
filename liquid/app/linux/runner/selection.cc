#include "web.h"

#include <dlfcn.h>

extern "C" gboolean gtk_clipboard_set_with_data(GtkClipboard* clipboard, const GtkTargetEntry* targets,
                                                guint count, GtkClipboardGetFunc get,
                                                GtkClipboardClearFunc clear, gpointer data) {
  if (gtk_clipboard_get_selection(clipboard) == GDK_SELECTION_PRIMARY) return FALSE;
  static auto set = reinterpret_cast<decltype(&gtk_clipboard_set_with_data)>(
      dlsym(RTLD_NEXT, "gtk_clipboard_set_with_data"));
  return set(clipboard, targets, count, get, clear, data);
}

extern "C" void gtk_clipboard_clear(GtkClipboard* clipboard) {
  if (gtk_clipboard_get_selection(clipboard) == GDK_SELECTION_PRIMARY) return;
  static auto clear =
      reinterpret_cast<decltype(&gtk_clipboard_clear)>(dlsym(RTLD_NEXT, "gtk_clipboard_clear"));
  clear(clipboard);
}

bool allow_selection(WebKitWebView* view) {
  if (dlsym(RTLD_DEFAULT, "gtk_clipboard_set_with_data") !=
          reinterpret_cast<void*>(&gtk_clipboard_set_with_data) ||
      dlsym(RTLD_DEFAULT, "gtk_clipboard_clear") != reinterpret_cast<void*>(&gtk_clipboard_clear))
    return false;
  auto manager = webkit_web_view_get_user_content_manager(view);
  if (g_object_get_data(G_OBJECT(manager), "selection")) return true;
  constexpr auto code = R"JS((()=>{
    const selected=()=>{
      const field=document.activeElement;
      if(field instanceof HTMLInputElement && field.type==='password') return;
      return (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) &&
        field.selectionStart!=null ? field.value.slice(field.selectionStart,field.selectionEnd) : String(getSelection());
    };
    const send=before=>{
      const text=selected();
      if(text && text!==before && text.length<=16777216) webkit.messageHandlers.primary.postMessage(text);
    };
    let mouse, key;
    addEventListener('mousedown',e=>{if(e.isTrusted && !e.button) mouse={before:selected()}},true);
    addEventListener('mouseup',e=>{
      if(!e.isTrusted || e.button || !mouse) return;
      send(mouse.before);
      mouse=undefined;
    },true);
    addEventListener('keydown',e=>{
      if(e.isTrusted && !e.repeat && ((e.ctrlKey && e.key.toLowerCase()==='a') ||
        (e.shiftKey && /^(Arrow|Home|End|Page)/.test(e.key)))) key={code:e.code,before:selected()};
    },true);
    addEventListener('keyup',e=>{
      if(!e.isTrusted || key?.code!==e.code) return;
      send(key.before);
      key=undefined;
    },true);
    addEventListener('blur',()=>{mouse=key=undefined});
  })())JS";
  constexpr auto world = "LiquidSelection";
  if (!webkit_user_content_manager_register_script_message_handler_in_world(manager, "primary", world))
    return false;
  auto script =
      webkit_user_script_new_for_world(code, WEBKIT_USER_CONTENT_INJECT_ALL_FRAMES,
                                       WEBKIT_USER_SCRIPT_INJECT_AT_DOCUMENT_START, world, nullptr, nullptr);
  if (!script) return false;
  g_signal_connect(manager, "script-message-received::primary",
                   G_CALLBACK(+[](WebKitUserContentManager*, WebKitJavascriptResult* result, gpointer) {
                     auto value = webkit_javascript_result_get_js_value(result);
                     if (!jsc_value_is_string(value)) return;
                     g_autofree char* text = jsc_value_to_string(value);
                     if (text && *text)
                       gtk_clipboard_set_text(gtk_clipboard_get(GDK_SELECTION_PRIMARY), text, -1);
                   }),
                   nullptr);
  webkit_user_content_manager_add_script(manager, script);
  webkit_user_script_unref(script);
  g_object_set_data(G_OBJECT(manager), "selection", manager);
  return true;
}
