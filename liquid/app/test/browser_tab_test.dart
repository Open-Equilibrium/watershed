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
    bool motion = false,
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
      motion: motion,
    );
  }

  RotationTransition refreshGlyph(WidgetTester tester) =>
      tester.widget<RotationTransition>(
        find.descendant(
          of: find.byKey(const Key('browser refresh')),
          matching: find.byType(RotationTransition),
        ),
      );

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
    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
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

  testWidgets('a loopback page reopens its thread relay before it loads again, '
      'when the thread is returned to and on Refresh', (tester) async {
    final first = FakeSession();
    await show(tester, remote: true, relay: first);
    await typeAddress(tester, 'localhost:3000');
    final other = BrowserPage((report) => FakeBrowserEngine(report));
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: other,
          remote: true,
          relay: FakeSession(id: 'thread-2'),
          onError: errors.add,
          onOpenInBrowser: opened.add,
        ),
      ),
    );
    final back = FakeSession();
    await pumpApp(
      tester,
      Scaffold(
        body: BrowserTab(
          page: page,
          remote: true,
          relay: back,
          onError: errors.add,
          onOpenInBrowser: opened.add,
        ),
      ),
    );
    expect(back.calls, ['preview open 3000']);
    expect(engine.loads, hasLength(2));

    engine.navigated(BrowserStatus(url: Uri.parse('http://localhost:3000')));
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(back.calls, ['preview open 3000', 'preview open 3000']);
    expect(engine.loads, hasLength(3));
  });

  testWidgets('while a page loads, Refresh becomes Stop under a progress line, '
      'and Stop ends the load', (tester) async {
    await show(tester);
    await typeAddress(tester, 'example.com');
    expectOne(find.byTooltip('Stop'));
    expectOne(find.byKey(const Key('browser progress')));
    await tap(tester, find.byKey(const Key('browser refresh')));
    expect(engine.stops, 1);
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
    await tester.pumpAndSettle();
    expectOne(find.byTooltip('Refresh'));
    expectNone(find.byKey(const Key('browser progress')));
  });

  testWidgets('while a page loads, the refresh glyph turns', (tester) async {
    await show(tester, motion: true);
    await page.load(Uri.parse('https://example.com'));
    await tester.pump();
    final start = refreshGlyph(tester).turns.value;
    await tester.pump(const Duration(milliseconds: 300));
    expect(refreshGlyph(tester).turns.value, isNot(start));
  });

  testWidgets('under reduced motion the refresh glyph and the progress line '
      'hold still while a page loads', (tester) async {
    await show(tester);
    await page.load(Uri.parse('https://example.com'));
    await tester.pump();
    final start = refreshGlyph(tester).turns.value;
    await tester.pump(const Duration(milliseconds: 300));
    expect(refreshGlyph(tester).turns.value, start);
    expect(
      tester
          .widget<LinearProgressIndicator>(
            find.byKey(const Key('browser progress')),
          )
          .value,
      0.9,
    );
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
