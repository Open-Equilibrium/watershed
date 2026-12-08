import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/browser/browser_engine.dart';

import 'fake_backend.dart';
import 'fake_browser.dart';
import 'focus_kit.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<String> errors;
  late List<Uri> opened;

  Future<void> show(
    WidgetTester tester, {
    bool remote = false,
    FakeSession? relay,
  }) async {
    await tester.binding.setSurfaceSize(const Size(900, 600));
    errors = [];
    opened = [];
    page = BrowserPage((report) => engine = FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: remote,
          relay: relay,
          onError: errors.add,
          onOpenInBrowser: opened.add,
        ),
      ),
    );
  }

  Future<void> typeAddress(WidgetTester tester, String text) async {
    await tap(tester, find.byKey(const Key('browser address')));
    await tester.enterText(find.byKey(const Key('browser address')), text);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
  }

  testWidgets('a refused address is a notice and loads nothing', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'javascript:alert(1)');
    expect(engine.loads, isEmpty);
    expect(errors, hasLength(1));
  });

  testWidgets('switching to another thread closes the relay of the first', (
    tester,
  ) async {
    final first = FakeSession();
    final second = FakeSession(id: 'thread-2');
    await show(tester, remote: true, relay: first);
    await typeAddress(tester, 'localhost:3000');
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: true,
          relay: second,
          onError: errors.add,
          onOpenInBrowser: opened.add,
        ),
      ),
    );
    expect(first.calls, ['preview open 3000', 'preview close']);
    expect(second.calls, isEmpty);
  });

  testWidgets('Back and Forward work only with history, and Refresh reloads '
      'the page', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    await tap(tester, find.byKey(const Key('browser back')));
    expect(engine.backs, 0);

    engine.navigated(
      BrowserStatus(url: Uri.parse('https://example.com'), canGoBack: true),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser back')));
    expect(engine.backs, 1);
    await tap(tester, find.byKey(const Key('browser forward')));
    expect(engine.forwards, 0);
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(engine.reloads, 1);
  });
}
