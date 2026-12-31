import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

import '../text.dart';
import '../web_linux.dart';

const _native = MethodChannel('liquid/pages');
const _unavailable = 'Could not isolate this preview.';
final _pages = <int, LinuxPage>{};
var _last = 0;

class LinuxPages() extends WebViewPlatform {
  static void install() {
    WebViewPlatform.instance = LinuxPages();
    _native.setMethodCallHandler((call) async {
      final args = call.arguments as Map;
      final page = _pages[args['id']];
      if (page == null) return;
      final navigation = page._navigation;
      switch (call.method) {
        case 'loaded':
          navigation?.finished?.call('about:blank');
        case 'said':
          page._channel?.onMessageReceived(
            JavaScriptMessage(message: args['url'] as String),
          );
        case 'may':
          await navigation?.request?.call(
            NavigationRequest(url: args['url'] as String, isMainFrame: false),
          );
        case 'gone':
          page._fail(args['why'] as String? ?? _unavailable);
      }
    });
  }

  @override
  PlatformWebViewController createPlatformWebViewController(params) =>
      LinuxPage(params);

  @override
  PlatformNavigationDelegate createPlatformNavigationDelegate(params) =>
      _Navigation(params);

  @override
  PlatformWebViewWidget createPlatformWebViewWidget(params) => _View(params);
}

class _Navigation(super.params) extends PlatformNavigationDelegate {
  this : super.implementation();

  NavigationRequestCallback? request;
  PageEventCallback? finished;
  WebResourceErrorCallback? error;

  @override
  Future<void> setOnNavigationRequest(
    NavigationRequestCallback callback,
  ) async => request = callback;
  @override
  Future<void> setOnPageFinished(PageEventCallback callback) async =>
      finished = callback;
  @override
  Future<void> setOnWebResourceError(WebResourceErrorCallback callback) async =>
      error = callback;
}

class _View(super.params) extends PlatformWebViewWidget {
  this : super.implementation();

  @override
  Widget build(BuildContext context) {
    final page = params.controller as LinuxPage;
    return ValueListenableBuilder<String?>(
      valueListenable: page._state,
      builder: (_, state, _) => switch (state) {
        null => const SizedBox.shrink(),
        '' => LinuxWebView(page._id, key: ValueKey(page._id)),
        _ => Text(state),
      },
    );
  }
}

class LinuxPage(super.params) extends PlatformWebViewController {
  this : super.implementation();

  final _state = ValueNotifier<String?>(null);
  final _id = --_last;
  _Navigation? _navigation;
  JavaScriptChannelParams? _channel;
  bool _network = false;
  bool _scripts = false;
  bool _closed = false;
  Future<void>? _opening;

  Future<T?> _call<T>(String method, [Map<String, Object?> args = const {}]) =>
      _native.invokeMethod<T>(method, {'id': _id, ...args});

  @override
  Future<void> setJavaScriptMode(JavaScriptMode javaScriptMode) async =>
      _scripts = javaScriptMode == JavaScriptMode.unrestricted;
  @override
  Future<void> setPlatformNavigationDelegate(
    PlatformNavigationDelegate handler,
  ) async => _navigation = handler as _Navigation;
  @override
  Future<void> addJavaScriptChannel(
    JavaScriptChannelParams javaScriptChannelParams,
  ) async => _channel = javaScriptChannelParams;

  Future<bool> pressed() async =>
      !_closed && (await _call<bool>('pressed') ?? false);

  void keepEncrypted() {
    if (_opening != null || _channel?.name != 'LiquidRenderSize') {
      throw StateError(_unavailable);
    }
    _network = true;
  }

  Future<void> _open() async {
    if (_network && _pages.values.where((page) => page._network).length >= 6) {
      return _fail('Close an HTML render first. Six can run at a time.');
    }
    _pages[_id] = this;
    try {
      await _call<void>('openSealed', {
        'network': _network,
        'scripts': _scripts,
        'channel': _channel?.name ?? '',
      });
      if (!_closed) _state.value = '';
    } on PlatformException catch (error) {
      _fail(error.message ?? _unavailable);
    } on MissingPluginException {
      _fail(_unavailable);
    }
  }

  void _fail(String reason) {
    if (_closed) return;
    unawaited(close());
    _state.value = reason == 'wayland'
        ? waylandRequired
        : webStopped(reason) ?? reason;
    _navigation?.error?.call(
      WebResourceError(
        errorCode: -1,
        description: reason,
        errorType: .webContentProcessTerminated,
      ),
    );
  }

  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async {
    if (_closed) return;
    if (baseUrl != null) throw StateError(_unavailable);
    await (_opening ??= _open());
    if (!_closed) await _call<void>('loadHtml', {'html': html});
  }

  @override
  Future<void> runJavaScript(String javaScript) async {
    if (_closed) return;
    await _call<void>('run', {'code': javaScript, 'result': false});
  }

  @override
  Future<Object> runJavaScriptReturningResult(String javaScript) async {
    if (_closed) throw StateError('Closed.');
    return (await _call<double>('run', {'code': javaScript, 'result': true}))!;
  }

  Future<void> close() async {
    _closed = true;
    if (_pages.remove(_id) != null) {
      try {
        await _call<void>('close');
      } on MissingPluginException {
        return;
      }
    }
  }
}
