import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'html_render.dart';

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

Widget webKitHtmlRenderView(HtmlRenderPage page) =>
    _WebKitHtmlRenderView(page: page);

class _WebKitHtmlRenderView extends StatefulWidget {
  const _WebKitHtmlRenderView({required this.page});

  final HtmlRenderPage page;

  @override
  State<_WebKitHtmlRenderView> createState() => _WebKitHtmlRenderViewState();
}

class _WebKitHtmlRenderViewState extends State<_WebKitHtmlRenderView> {
  var _loaded = false;
  late final WebViewController _controller = WebViewController()
    ..setJavaScriptMode(JavaScriptMode.unrestricted)
    ..addJavaScriptChannel('LiquidRenderSize', onMessageReceived: _size)
    ..setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (request) =>
            !_loaded && request.url == 'about:blank'
            ? NavigationDecision.navigate
            : NavigationDecision.prevent,
        onPageFinished: (_) {
          _loaded = true;
          unawaited(_dress());
        },
      ),
    );

  @override
  void initState() {
    super.initState();
    unawaited(
      _controller.loadHtmlString(
        htmlWithBackground(widget.page.html, _canvas(widget.page.theme)),
      ),
    );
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
    try {
      await _controller.runJavaScript(
        '$_sizeScript\n'
        'document.documentElement.style.zoom = "${widget.page.zoom}";\n'
        'document.documentElement.style.background = '
        '${jsonEncode(_canvas(widget.page.theme))};\n'
        'window.postMessage(${jsonEncode(message)}, "*");',
      );
    } on Object {
      return;
    }
  }

  @override
  Widget build(BuildContext context) => WebViewWidget(controller: _controller);
}

String _canvas(Map<String, Object> theme) =>
    (theme['variables']! as Map<String, Object>)['--background']! as String;
