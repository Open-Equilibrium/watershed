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
  _Platform pages(WidgetTester tester, [List<String>? ended]) {
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.allMessagesHandler = (channel, _, message) async {
      if (channel != 'liquid/pages') {
        return const StandardMessageCodec().encodeMessage([null]);
      }
      const codec = StandardMethodCodec();
      final call = codec.decodeMethodCall(message);
      final told = call.arguments as Map;
      ended?.add('${call.method} ${told['id']} ${told['open']}');
      return codec.encodeSuccessEnvelope(null);
    };
    addTearDown(() => messenger.allMessagesHandler = null);
    final platform = _Platform();
    final before = WebViewPlatform.instance;
    WebViewPlatform.instance = platform;
    addTearDown(() {
      if (before != null) WebViewPlatform.instance = before;
    });
    return platform;
  }

  testWidgets('a closed page is ended and names the pages that stay open', (
    tester,
  ) async {
    final ended = <String>[];
    final platform = pages(tester, ended);
    final first = SealedEngine.start('1', onMessage: (_) {}, onGone: (_) {});
    final one = platform.page.webViewIdentifier;
    final second = SealedEngine.start('2', onMessage: (_) {}, onGone: (_) {});
    final two = platform.page.webViewIdentifier;
    first.close();
    second.close();
    await tester.pump();
    expect(ended, ['end $one [$two]', 'end $two []']);
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('a call made while the page loads reaches it once it is there, '
      'in order', (tester) async {
    final platform = pages(tester);
    final engine = SealedEngine.start('<p>', onMessage: (_) {}, onGone: (_) {})
      ..call('draw', ['first'])
      ..call('zoom', [2]);
    await tester.pump();
    expect(platform.page.ran, isEmpty);

    platform.navigation.finished('about:blank');
    engine.call('draw', ['last']);
    await tester.pump();
    expect(platform.page.ran, [
      'engine.draw("first");undefined',
      'engine.zoom(2);undefined',
      'engine.draw("last");undefined',
    ]);
  }, variant: TargetPlatformVariant.only(.macOS));
}
