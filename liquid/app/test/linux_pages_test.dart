import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/sealed_engine.dart';
import 'package:liquid/src/browser/end_page.dart';
import 'package:liquid/src/browser/linux_pages.dart';
import 'package:webview_flutter/webview_flutter.dart';

void main() {
  const native = MethodChannel('liquid/pages');
  final messenger =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  LinuxPages.install();
  final calls = <MethodCall>[];
  setUp(() {
    calls.clear();
    messenger.setMockMethodCallHandler(native, (call) async {
      calls.add(call);
      return null;
    });
  });
  Future<void> tell(int id, String what, [String url = '']) =>
      messenger.handlePlatformMessage(
        native.name,
        native.codec.encodeMethodCall(MethodCall(what, {'id': id, 'url': url})),
        null,
      );

  test('only the preview that received the press can use it once', () async {
    final first = openPage();
    final other = openPage();
    await first.loadHtmlString('first');
    final pressed = calls.last.arguments['id'];
    await other.loadHtmlString('other');
    var available = true;
    messenger.setMockMethodCallHandler(native, (call) async {
      if (call.method != 'pressed' || call.arguments['id'] != pressed) {
        return false;
      }
      final answer = available;
      available = false;
      return answer;
    });
    expect(await wasPressed(other), isFalse);
    expect(await wasPressed(first), isTrue);
    expect(await wasPressed(first), isFalse);
    await endPage(first);
    await endPage(other);
  });

  testWidgets('a stopped page explains why it closed', (tester) async {
    for (final (why, message) in [
      ('crash', 'The web page stopped working.'),
      ('memory', 'Closed, because it used too much memory.'),
    ]) {
      final page = openPage();
      await page.loadHtmlString('example');
      final id = calls.last.arguments['id'];
      await messenger.handlePlatformMessage(
        native.name,
        native.codec.encodeMethodCall(
          MethodCall('gone', {'id': id, 'why': why}),
        ),
        null,
      );
      await tester.pumpWidget(
        Directionality(
          textDirection: TextDirection.ltr,
          child: WebViewWidget(controller: page),
        ),
      );
      expect(find.text(message), findsOneWidget);
    }
  });

  test(
    'a hidden preview runs only after load and hears only its own messages',
    () async {
      final heard = <Object?>[];
      final preview = SealedEngine.start(
        '<p>',
        onMessage: heard.add,
        onGone: heard.add,
      )..call('draw', [1]);
      await pumpEventQueue();
      expect(calls.map((c) => c.method), ['openSealed', 'loadHtml']);
      final args = calls.first.arguments as Map;
      expect(args['network'], false);
      expect(args['channel'], 'LiquidPreview');
      final id = args['id'] as int;
      await tell(id, 'loaded');
      await tell(id, 'may', 'about:blank#link-2');
      await tell(id, 'said', '{"type":"drawn"}');
      preview.close();
      await tell(id, 'said', '{"type":"late"}');
      expect(heard, [
        {'type': 'drawn'},
      ]);
      expect(calls.skip(2).map((c) => c.arguments['code']), [
        'engine.draw(1);undefined',
        'engine.follow(2);undefined',
        null,
      ]);
    },
  );

  test('refusal and closing during setup never send the document', () async {
    for (final refused in [true, false]) {
      final ready = Completer<void>();
      messenger.setMockMethodCallHandler(native, (call) async {
        calls.add(call);
        if (call.method == 'openSealed') await ready.future;
        return null;
      });
      final page = openPage();
      final load = page.loadHtmlString('private');
      if (refused) {
        ready.completeError(PlatformException(code: 'rules'));
      } else {
        await endPage(page);
        ready.complete();
      }
      await load;
      await endPage(page);
    }
    expect(calls.where((call) => call.method == 'loadHtml'), isEmpty);
  });

  test('six renders can run and closing one frees a place', () async {
    final pages = <WebViewController>[];
    Future<void> render() async {
      final page = openPage()
        ..addJavaScriptChannel('LiquidRenderSize', onMessageReceived: (_) {});
      pages.add(page);
      await keepEncrypted(page);
      await page.loadHtmlString('render');
    }

    for (var i = 0; i < 7; i++) {
      await render();
    }
    expect(calls.where((c) => c.method == 'loadHtml'), hasLength(6));
    await endPage(pages.removeAt(0));
    await render();
    final opens = calls.where((c) => c.method == 'openSealed');
    expect(opens, hasLength(7));
    expect(opens.every((c) => c.arguments['network'] == true), isTrue);
    for (final page in pages) {
      await endPage(page);
    }
  });
}
