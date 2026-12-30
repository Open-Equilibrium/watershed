import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sealed_engine.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

class _Page(super.params) extends WebKitWebViewController {
  final ran = <String>[];

  @override
  Future<void> setJavaScriptMode(JavaScriptMode javaScriptMode) async {}

  @override
  Future<void> addJavaScriptChannel(params) async {}

  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async {}

  @override
  Future<void> runJavaScript(String javaScript) async => ran.add(javaScript);
}

class _Navigation(super.params) extends WebKitNavigationDelegate {
  late PageEventCallback finished;

  @override
  Future<void> setOnPageFinished(PageEventCallback onPageFinished) async =>
      finished = onPageFinished;
}

class _Platform() extends WebKitWebViewPlatform {
  late _Page page;
  late _Navigation navigation;

  @override
  WebKitWebViewController createPlatformWebViewController(params) =>
      page = _Page(params);

  @override
  WebKitNavigationDelegate createPlatformNavigationDelegate(params) =>
      navigation = _Navigation(params);
}

void main() {
  testWidgets('calls made while the page loads reach it in order', (
    tester,
  ) async {
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (_, _, _) async =>
        const StandardMessageCodec().encodeMessage([null]);
    addTearDown(() => messenger.allMessagesHandler = null);
    final platform = _Platform();
    final before = WebViewPlatform.instance;
    WebViewPlatform.instance = platform;
    addTearDown(() {
      if (before != null) WebViewPlatform.instance = before;
    });
    final engine = SealedEngine.start('<p>', onMessage: (_) {}, onGone: (_) {})
      ..call('draw', ['first'])
      ..call('zoom', [2]);
    platform.navigation.finished('about:blank');
    await tester.pump();
    expect(platform.page.ran, [
      'engine.draw("first");undefined',
      'engine.zoom(2);undefined',
    ]);

    final stayOpen = <Object?>[];
    messenger.allMessagesHandler = (channel, _, message) async {
      if (channel != 'liquid/pages') {
        return const StandardMessageCodec().encodeMessage([null]);
      }
      const codec = StandardMethodCodec();
      final call = codec.decodeMethodCall(message);
      stayOpen.add((call.arguments as Map)['open']);
      return codec.encodeSuccessEnvelope(null);
    };
    engine.close();
    await tester.pump();
    expect(stayOpen, [isEmpty]);
  }, variant: TargetPlatformVariant.only(.macOS));
}
