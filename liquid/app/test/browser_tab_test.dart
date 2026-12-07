import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_tab.dart';
import 'package:liquid/src/browser/browser_engine.dart';

import 'fake_browser.dart';
import 'focus_kit.dart';

void main() {
  late FakeBrowserEngine engine;
  late BrowserPage page;
  late List<String> errors;
  late List<Uri> opened;

  Future<void> show(WidgetTester tester, {bool remote = false}) async {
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

  testWidgets('the tab loads the typed address, as http for localhost and as '
      'https for a host', (tester) async {
    await show(tester);
    expectOne(find.text('No preview yet'));
    await typeAddress(tester, 'localhost:5173');
    expect(engine.loads, [Uri.parse('http://localhost:5173')]);
    expectOne(find.byKey(const Key('browser view')));
    await typeAddress(tester, 'example.com');
    expect(engine.loads.last, Uri.parse('https://example.com'));
  });

  testWidgets('a refused address is a notice and loads nothing', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'javascript:alert(1)');
    expect(engine.loads, isEmpty);
    expect(errors, hasLength(1));
  });

  testWidgets('a localhost address on another agent host is a notice and '
      'loads nothing', (tester) async {
    await show(tester, remote: true);
    await typeAddress(tester, 'localhost:3000');
    expect(engine.loads, isEmpty);
    expect(errors.single, contains('another agent host'));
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

  testWidgets('Open in system browser opens the page\'s address', (
    tester,
  ) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com/docs')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser open')));
    expect(opened, [Uri.parse('https://example.com/docs')]);
  });
}
