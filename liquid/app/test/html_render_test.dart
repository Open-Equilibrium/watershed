import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/html_render.dart';
import 'package:liquid/src/agent/html_render_webkit.dart';
import 'package:liquid/src/agent/notebook_html_webkit.dart';
import 'package:liquid/src/agent/sealed_navigation.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart'
    show PlatformWebViewController;
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

import 'focus_kit.dart';

const sales = BridgeHtmlRender(
  attachmentId: 'thread-1-abc-html',
  title: 'Sales chart',
  height: 400,
  heights: [
    BridgeRenderHeight(width: 320, height: 900),
    BridgeRenderHeight(width: 728, height: 500),
    BridgeRenderHeight(width: 1000, height: 450),
  ],
);

class _WebKitPage() implements WebKitWebViewController {
  @override
  int get webViewIdentifier => 7;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Unknown() implements PlatformWebViewController {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _LoadedPage() implements WebViewController {
  @override
  PlatformWebViewController platform = _WebKitPage();
  String? html;
  final gate = Completer<void>();

  @override
  Future<void> setJavaScriptMode(JavaScriptMode mode) async {
    await gate.future;
  }

  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async {
    this.html = html;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'a page whose head start tag is omitted loads exactly as sent, so its '
    'doctype stays first, and only once it can reach nothing unencrypted',
    () async {
      const source = '<!doctype html><html><body>b</body></html>';
      const channel = MethodChannel('liquid/pages');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final page = HtmlRenderPage(
        html: source,
        theme: const {},
        zoom: 1,
        onHeight: (_) {},
      );
      final unknown = _LoadedPage()..platform = _Unknown();
      await expectLater(loadRenderedPage(unknown, page), throwsStateError);
      expect(unknown.html, isNull);

      final loaded = _LoadedPage();
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'encrypt');
        expect(call.arguments, {'id': 7});
        expect(loaded.html, isNull);
        return null;
      });
      await loadRenderedPage(loaded, page);
      expect(loaded.html, source);

      final open = _LoadedPage();
      messenger.setMockMethodCallHandler(
        channel,
        (_) => throw PlatformException(code: 'rules'),
      );
      await expectLater(loadRenderedPage(open, page), throwsException);
      expect(open.html, isNull);
    },
  );

  test('a notebook page loads only once its scripts are off', () async {
    final page = _LoadedPage();
    unawaited(loadNotebookHtml(page, '<p>Cell output</p>'));
    await pumpEventQueue();
    expect(page.html, isNull);
  });

  test('a frame inside a sealed page loads only the document written for it, '
      'and its links are numbers', () {
    for (final (url, decision) in [
      ('about:srcdoc', NavigationDecision.navigate),
      ('about:srcdoc#x', NavigationDecision.prevent),
      ('https://example.com', NavigationDecision.prevent),
      ('data:text/html,x', NavigationDecision.prevent),
    ]) {
      expect(
        sealedNavigation(url, loaded: true, inner: true),
        decision,
        reason: url,
      );
    }
    expect(
      sealedNavigation('about:srcdoc', loaded: true),
      NavigationDecision.prevent,
    );
    expect(followedLink('about:blank#link-12'), 12);
    for (final url in [
      'about:blank',
      'about:blank#link-',
      'about:blank#link-1);evil(',
      'https://example.com/#link-1',
    ]) {
      expect(followedLink(url), isNull, reason: url);
    }
  });

  group('HtmlRenderRow', () {
    late List<String> shown;
    late ValueChanged<double> reportHeight;

    Widget view(HtmlRenderPage page) {
      shown.add(page.html);
      reportHeight = page.onHeight;
      return Text(page.html, key: const Key('render page'));
    }

    Future<void> show(
      WidgetTester tester,
      Future<String> Function() load,
    ) async {
      shown = [];
      await pumpApp(
        tester,
        Scaffold(
          body: SingleChildScrollView(
            child: SizedBox(
              width: 728,
              child: HtmlRenderRow(render: sales, load: load, view: view),
            ),
          ),
        ),
      );
    }

    double frameHeight(WidgetTester tester) =>
        tester.getSize(find.byKey(const Key('html render frame'))).height;

    testWidgets(
      'a render shows its page at the measured height, then at the height '
      'the page reports',
      (tester) async {
        final page = Completer<String>();
        await show(tester, () => page.future);
        expect(frameHeight(tester), 400);
        page.complete('<p>Q1</p>');
        await tester.pumpAndSettle();
        expect(shown.last, '<p>Q1</p>');
        reportHeight(640);
        await tester.pumpAndSettle();
        expect(frameHeight(tester), 640);
      },
    );
  });
}
