import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'browser_address.dart';
import 'browser_engine.dart';

BrowserEngine webKitBrowserEngine(BrowserReport report) =>
    WebKitBrowserEngine(report);

class WebKitBrowserEngine implements BrowserEngine {
  WebKitBrowserEngine(this._report) {
    unawaited(_controller.setJavaScriptMode(JavaScriptMode.unrestricted));
    unawaited(
      _controller.setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: _decide,
          onPageStarted: (url) => _changed(url: url, loading: true),
          onPageFinished: (url) => _changed(url: url),
          onUrlChange: (change) => _changed(url: change.url),
        ),
      ),
    );
  }

  static NavigationDecision _decide(NavigationRequest request) {
    final uri = Uri.tryParse(request.url);
    return uri != null && browserMayShow(uri)
        ? NavigationDecision.navigate
        : NavigationDecision.prevent;
  }

  final BrowserReport _report;
  final _controller = WebViewController();

  @override
  Widget get view => WebViewWidget(controller: _controller);

  @override
  Future<void> load(Uri url) => _controller.loadRequest(url);

  @override
  Future<void> reload() => _controller.reload();

  @override
  Future<void> stop() async {
    await _controller.runJavaScript('window.stop()');
    await _changed();
  }

  @override
  Future<void> back() => _controller.goBack();

  @override
  Future<void> forward() => _controller.goForward();

  @override
  Future<void> zoom(double factor) => _controller.runJavaScript(
    'document.documentElement.style.zoom = "$factor"',
  );

  @override
  void dispose() {}

  Future<void> _changed({String? url, bool loading = false}) async {
    final canGoBack = await _controller.canGoBack();
    final canGoForward = await _controller.canGoForward();
    final address = url ?? await _controller.currentUrl();
    _report(
      BrowserStatus(
        url: address == null ? null : Uri.tryParse(address),
        loading: loading,
        canGoBack: canGoBack,
        canGoForward: canGoForward,
      ),
    );
  }
}
