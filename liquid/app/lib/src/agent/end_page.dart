import 'package:flutter/services.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

const _native = MethodChannel('liquid/browser');

Future<void> endPage(WebViewController controller) async {
  if (controller.platform case final WebKitWebViewController page) {
    await _native.invokeMethod<void>('end', {'id': page.webViewIdentifier});
  }
}
