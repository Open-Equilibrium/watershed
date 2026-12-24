import 'package:flutter/services.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

const _native = MethodChannel('liquid/pages');
final _open = <int>{};

int? _identifier(WebViewController controller) => switch (controller.platform) {
  final WebKitWebViewController page => page.webViewIdentifier,
  _ => null,
};

WebViewController openPage() {
  final controller = WebViewController();
  if (_identifier(controller) case final id?) _open.add(id);
  return controller;
}

Future<void> keepEncrypted(WebViewController controller) async {
  final id = _identifier(controller);
  if (id != null) await _native.invokeMethod<void>('encrypt', {'id': id});
}

Future<void> endPage(WebViewController controller) async {
  final id = _identifier(controller);
  if (id == null) return;
  _open.remove(id);
  await _native.invokeMethod<void>('end', {'id': id, 'open': _open.toList()});
}
