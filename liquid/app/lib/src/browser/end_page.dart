import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

import '../after_build.dart';
import '../text.dart';
import '../theme/theme.dart';
import '../theme/tokens.g.dart';
import 'linux_pages.dart';

const _native = MethodChannel('liquid/pages');
final _open = <int>{};

bool get drawsPages => WebViewPlatform.instance != null;

class const PageNotDrawn({super.key, final ValueChanged<double>? onHeight})
    extends StatefulWidget {
  @override
  State<PageNotDrawn> createState() => _PageNotDrawnState();
}

class _PageNotDrawnState() extends State<PageNotDrawn> {
  @override
  void initState() {
    super.initState();
    afterBuild(() => widget.onHeight?.call(1));
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const .all(WsMetrics.space3),
    child: Text(notOnLinux, style: smallStyle(context.ws.textMuted)),
  );
}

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
  if (controller.platform case final LinuxPage page) {
    return page.keepEncrypted();
  }
  if (id == null) throw StateError('The page has no network rules.');
  await _native.invokeMethod<void>('encrypt', {'id': id});
}

Future<bool> wasPressed(WebViewController controller) async {
  if (controller.platform case final LinuxPage page) return page.pressed();
  final id = _identifier(controller);
  if (id == null) return false;
  return await _native.invokeMethod<bool>('pressed', {'id': id}) ?? false;
}

Future<void> endPage(WebViewController controller) async {
  final id = _identifier(controller);
  if (controller.platform case final LinuxPage page) return page.close();
  if (id == null) return;
  _open.remove(id);
  await _native.invokeMethod<void>('end', {'id': id, 'open': _open.toList()});
}
