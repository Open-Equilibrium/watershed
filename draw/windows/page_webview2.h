#pragma once
#include <flutter/binary_messenger.h>
#include <flutter_plugin_registrar.h>
#include <windows.h>

void page_webview2_register(FlutterDesktopPluginRegistrarRef registrar, flutter::BinaryMessenger* messenger, HWND window);
