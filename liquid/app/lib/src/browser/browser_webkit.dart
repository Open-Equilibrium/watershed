import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

import '../rust/api/browser.dart';
import 'browser_address.dart';
import 'browser_engine.dart';
import 'browser_failure.dart';
import 'browser_pick.dart';
import 'browser_pick_script.dart';

BrowserEngine webKitBrowserEngine(BrowserReport report) =>
    WebKitBrowserEngine(report);

const _findScript = r'''(function (query, step) {
  var state = window.__liquidFind;
  if (!state || state.query !== query || step === 0) {
    state = window.__liquidFind = { query: query, ranges: [], index: 0 };
    if (query) {
      var pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi');
      var walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
      for (var node = walker.nextNode(); node; node = walker.nextNode()) {
        if (node.parentNode && /^(SCRIPT|STYLE)$/.test(node.parentNode.nodeName)) continue;
        for (var match = pattern.exec(node.data); match; match = pattern.exec(node.data)) {
          var range = document.createRange();
          range.setStart(node, match.index);
          range.setEnd(node, match.index + match[0].length);
          state.ranges.push(range);
        }
      }
    }
  } else if (state.ranges.length) {
    state.index = (state.index + step + state.ranges.length) % state.ranges.length;
  }
  var total = state.ranges.length;
  if (total) {
    var selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(state.ranges[state.index]);
    var element = state.ranges[state.index].startContainer.parentElement;
    if (element) element.scrollIntoView({ block: 'center' });
  }
  return JSON.stringify([total ? state.index + 1 : 0, total]);
})''';

const _clearFindScript = r'''(function () {
  window.__liquidFind = null;
  window.getSelection().removeAllRanges();
})()''';

const shortcutScript = r'''(function () {
  if (window.__liquidShortcuts) return;
  window.__liquidShortcuts = true;
  window.addEventListener('keydown', function (event) {
    if (event.defaultPrevented || event.repeat || !event.metaKey || event.ctrlKey || event.altKey || !window.LiquidKeys) return;
    var message = null;
    if (event.key === '=' || event.key === '+') message = 'zoom-in';
    else if (event.key === '-' && !event.shiftKey) message = 'zoom-out';
    else if (event.key === '0' && !event.shiftKey) message = 'reset-zoom';
    else if (event.key === 'f' && !event.shiftKey) message = 'find';
    else if (event.key === 'r' && !event.shiftKey) message = 'reload';
    else if (event.key === 'l' && !event.shiftKey) message = 'address';
    if (!message) return;
    event.preventDefault();
    window.LiquidKeys.postMessage(message);
  });
})()''';

NavigationDecision browserNavigation(NavigationRequest request) {
  final uri = Uri.tryParse(request.url);
  return uri != null && browserMayShow(uri)
      ? NavigationDecision.navigate
      : NavigationDecision.prevent;
}

class WebKitBrowserEngine implements BrowserEngine {
  WebKitBrowserEngine(this._report) {
    unawaited(_controller.setJavaScriptMode(JavaScriptMode.unrestricted));
    _guarded = _controller
        .setNavigationDelegate(
          NavigationDelegate(
            onNavigationRequest: browserNavigation,
            onPageStarted: (url) {
              _failure = null;
              unawaited(_changed(url: url, loading: true));
            },
            onPageFinished: (url) {
              unawaited(_controller.runJavaScript(shortcutScript));
              unawaited(_changed(url: url, loading: false, finished: true));
            },
            onWebResourceError: (error) {
              if (error.isForMainFrame ?? false) {
                final failure = browserFailureOf(
                  error.errorCode,
                  error.description,
                );
                _failure = failure;
                unawaited(
                  _changed(
                    url: failure == null ? null : error.url,
                    loading: false,
                    finished: true,
                  ),
                );
              }
            },
            onUrlChange: (change) => _changed(url: change.url),
          ),
        )
        .then((_) => _guard());
    _guarded.ignore();
    unawaited(
      _controller.addJavaScriptChannel(
        'LiquidKeys',
        onMessageReceived: (message) {
          if (!_pageMessages.isClosed) _pageMessages.add(message.message);
        },
      ),
    );
    unawaited(
      _controller.addJavaScriptChannel(
        'LiquidPick',
        onMessageReceived: (message) {
          if (!_pickMessages.isClosed) _pickMessages.add(message.message);
        },
      ),
    );
  }

  final BrowserReport _report;
  late final Future<void> _guarded;
  final _requests = StreamController<BrowserRequest>.broadcast();
  final _controller = WebViewController();
  final _pageMessages = StreamController<String>.broadcast();
  final _pickMessages = StreamController<String>.broadcast();
  var _loading = false;
  BrowserFailure? _failure;

  @override
  Widget get view => WebViewWidget(controller: _controller);

  @override
  Future<void> load(Uri url) async {
    await _guarded;
    await _controller.loadRequest(url);
  }

  @override
  Stream<BrowserRequest> get requests => _requests.stream;

  @override
  Future<void> download(Uri url) =>
      _native.invokeMethod<void>('download', {'id': _id, 'url': '$url'});

  @override
  Future<void> focus() => _native.invokeMethod<void>('focus', {'id': _id});

  static final _engines = <int, WeakReference<WebKitBrowserEngine>>{};

  Future<void> _guard() async {
    final id = _id;
    _native.setMethodCallHandler(_fromNative);
    _engines[id] = WeakReference(this);
    await _native.invokeMethod<void>('guard', {'id': id});
  }

  static Future<void> _asked(Map<Object?, Object?> asked) async {
    if (await _endOf(asked) case final end?) return BrowserDownloads.end(end);
    final request = _requestOf(asked);
    final engine = _engines[asked['id']]?.target;
    if (request == null || engine == null || engine._requests.isClosed) return;
    engine._requests.add(request);
  }

  static BrowserRequest? _requestOf(Map<Object?, Object?> asked) {
    switch (asked) {
      case {'kind': 'popup', 'url': final String url}:
        return BrowserPopup(Uri.parse(url));
      case {
        'kind': 'offer',
        'url': final String url,
        'name': final String name,
      }:
        return BrowserOffer(Uri.parse(url), browserDownloadName(name: name));
      default:
        return null;
    }
  }

  static Future<BrowserDownloadEnd?> _endOf(Map<Object?, Object?> asked) async {
    switch (asked) {
      case {
        'kind': 'failed',
        'name': final String name,
        'message': final String message,
      }:
        return BrowserSaveFailed(browserDownloadName(name: name), message);
      case {
        'kind': 'downloaded',
        'file': final String file,
        'name': final String name,
      }:
        try {
          return BrowserSaved(
            await browserKeepDownload(file: file, name: name),
          );
        } on Object catch (error) {
          return BrowserSaveFailed(browserDownloadName(name: name), '$error');
        }
      default:
        return null;
    }
  }

  @override
  Future<void> reload() => _controller.reload();

  @override
  Future<void> stop() async {
    await _controller.runJavaScript('window.stop()');
    await _changed(loading: false);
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
  Future<BrowserFind> find(String query, BrowserFindStep step) async {
    final result = await _controller.runJavaScriptReturningResult(
      '($_findScript)(${jsonEncode(query)}, ${step.delta})',
    );
    return browserFindOf('$result');
  }

  @override
  Future<void> clearFind() => _controller.runJavaScript(_clearFindScript);

  @override
  Future<void> clearCache() => _controller.clearCache();

  @override
  Future<void> clearCookies() => WebViewCookieManager().clearCookies();

  @override
  Future<void> inspect() async {
    if (_controller.platform case final WebKitWebViewController webKit) {
      await webKit.setInspectable(true);
    }
  }

  @override
  Stream<String> get pageMessages => _pageMessages.stream;

  @override
  Future<void> startPick(BrowserPickPalette palette) =>
      _controller.runJavaScript('($pickScript)(${jsonEncode(_css(palette))})');

  @override
  Future<void> stopPick() => _controller.runJavaScript(stopPickScript);

  @override
  Future<void> pickStyle(String property, String value) =>
      _controller.runJavaScript(pickStyleScript(property, value));

  @override
  Future<void> pickTool(BrowserPickTool tool) =>
      _controller.runJavaScript(pickToolScript(tool));

  @override
  Stream<String> get pickMessages => _pickMessages.stream;

  static const _native = MethodChannel('liquid/browser');

  int get _id => switch (_controller.platform) {
    final WebKitWebViewController webKit => webKit.webViewIdentifier,
    _ => throw UnsupportedError('This browser has no WebKit view.'),
  };

  @override
  Future<void> appearance(BrowserAppearance appearance) => _native
      .invokeMethod<void>('appearance', {'id': _id, 'scheme': appearance.name});

  final _audible = StreamController<bool>.broadcast();

  @override
  Stream<bool> get audible => _audible.stream;

  @override
  Future<void> mute({required bool on}) =>
      _native.invokeMethod<void>('mute', {'id': _id, 'on': on});

  @override
  Future<Uint8List> snapshot([Rect? crop]) async {
    final png = await _native.invokeMethod<Uint8List>('snapshot', {
      'id': _id,
      if (crop != null) 'rect': [crop.left, crop.top, crop.width, crop.height],
    });
    if (png == null) throw StateError('WebKit returned no picture.');
    return png;
  }

  static final _separated = <int, WebKitBrowserEngine>{};
  final _separateClosed = StreamController<void>.broadcast();

  @override
  Stream<void> get separateClosed => _separateClosed.stream;

  @override
  Future<void> separate({required bool open, String? title}) async {
    final id = _id;
    if (open) {
      _separated[id] = this;
    } else {
      _separated.remove(id);
    }
    try {
      await _native.invokeMethod<void>('separate', {
        'id': id,
        'open': open,
        'title': ?title,
      });
    } on Object {
      if (open) _separated.remove(id);
      rethrow;
    }
  }

  static Future<void> _fromNative(MethodCall call) async {
    if (call.method == 'request' && call.arguments is Map) {
      return _asked(call.arguments as Map<Object?, Object?>);
    }
    if (call.method == 'audible') {
      if (call.arguments case {'id': final int id, 'on': final bool on}) {
        final engine = _engines[id]?.target;
        if (engine != null && !engine._audible.isClosed) {
          engine._audible.add(on);
        }
      }
      return;
    }
    if (call.method != 'separateClosed') return;
    if (call.arguments case {'id': final int id}) {
      _separated.remove(id)?._separateClosed.add(null);
    }
  }

  @override
  void dispose() {
    _separated.removeWhere((_, engine) => identical(engine, this));
    _engines.removeWhere((_, engine) => engine.target == this);
    unawaited(_requests.close());
    unawaited(_pageMessages.close());
    unawaited(_pickMessages.close());
    unawaited(_separateClosed.close());
    unawaited(_audible.close());
  }

  static Map<String, String> _css(BrowserPickPalette palette) => {
    'accent': _rgba(palette.accent),
    'onAccent': _rgba(palette.onAccent),
  };

  static String _rgba(Color color) =>
      'rgba(${(color.r * 255).round()}, ${(color.g * 255).round()}, '
      '${(color.b * 255).round()}, ${color.a.toStringAsFixed(3)})';

  Future<void> _changed({
    String? url,
    bool? loading,
    bool finished = false,
  }) async {
    _loading = loading ?? _loading;
    final canGoBack = await _controller.canGoBack();
    final canGoForward = await _controller.canGoForward();
    final address = url ?? await _controller.currentUrl();
    final title = finished && _failure == null
        ? await _controller.getTitle()
        : null;
    _report(
      BrowserStatus(
        url: address == null ? null : Uri.tryParse(address),
        loading: _loading,
        canGoBack: canGoBack,
        canGoForward: canGoForward,
        title: title == null || title.isEmpty ? null : title,
        failure: _failure,
      ),
      finished: finished,
    );
  }
}
