import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import '../browser/end_page.dart';
import 'html_render.dart';
import 'sealed_navigation.dart';

const _sizeScript = '''
(function () {
  if (window.__liquidSize) return;
  window.__liquidSize = true;
  var post = function () {
    window.LiquidRenderSize.postMessage(String(Math.ceil(document.documentElement.scrollHeight)));
  };
  new ResizeObserver(post).observe(document.documentElement);
  post();
})();''';

const _canvasScript = '''
(function (css) {
  var style = document.getElementById('liquid-canvas');
  if (!style) {
    style = document.createElement('style');
    style.id = 'liquid-canvas';
    document.head.prepend(style);
  }
  style.textContent = css;
})''';

Future<void> loadRenderedPage(
  WebViewController controller,
  HtmlRenderPage page,
) async {
  await keepEncrypted(controller);
  await controller.loadHtmlString(page.html);
}

Widget webKitHtmlRenderView(HtmlRenderPage page) => drawsPages
    ? _WebKitHtmlRenderView(page: page)
    : PageNotDrawn(onHeight: page.onHeight);

class const _WebKitHtmlRenderView({required final HtmlRenderPage page})
    extends StatefulWidget {
  @override
  State<_WebKitHtmlRenderView> createState() => _WebKitHtmlRenderViewState();
}

class _WebKitHtmlRenderViewState() extends State<_WebKitHtmlRenderView> {
  var _loaded = false;
  late final WebViewController _controller = openPage()
    ..setJavaScriptMode(.unrestricted)
    ..addJavaScriptChannel('LiquidRenderSize', onMessageReceived: _size)
    ..setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) =>
            sealedNavigation(request.url, loaded: _loaded),
        onPageFinished: (_) {
          _loaded = true;
          unawaited(_dress());
        },
      ),
    );

  @override
  void initState() {
    super.initState();
    unawaited(loadRenderedPage(_controller, widget.page));
  }

  @override
  void didUpdateWidget(_WebKitHtmlRenderView old) {
    super.didUpdateWidget(old);
    if (_loaded &&
        (old.page.zoom != widget.page.zoom ||
            jsonEncode(old.page.theme) != jsonEncode(widget.page.theme))) {
      unawaited(_dress());
    }
  }

  void _size(JavaScriptMessage message) {
    final height = double.tryParse(message.message);
    if (height == null || !height.isFinite || height <= 0 || height > 1e6) {
      return;
    }
    widget.page.onHeight(height);
  }

  Future<void> _dress() async {
    final theme = widget.page.theme;
    final message = {
      'jsonrpc': '2.0',
      'method': 'ui/notifications/host-context-changed',
      'params': {
        'theme': theme['appearance'],
        'styles': {'variables': theme['variables']},
      },
    };
    final css = 'html,body{background:${_canvas(theme)}}';
    try {
      await _controller.runJavaScript(
        '$_sizeScript\n'
        'document.documentElement.style.zoom = "${widget.page.zoom}";\n'
        '$_canvasScript(${jsonEncode(css)});\n'
        'window.postMessage(${jsonEncode(message)}, "*");',
      );
    } on Object {
      return;
    }
  }

  @override
  void dispose() {
    unawaited(endPage(_controller));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => WebViewWidget(controller: _controller);
}

String _canvas(Map<String, Object> theme) =>
    (theme['variables']! as Map<String, Object>)['--background']! as String;
