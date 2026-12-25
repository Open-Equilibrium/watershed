import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_mini_player.dart';
import 'package:liquid/src/browser/browser_engine.dart';

import 'fake_browser.dart';
import 'focus_kit.dart';
import 'shared_state.dart';

void main() {
  late BrowserPage page;
  late FakeBrowserEngine engine;
  late int docks;
  late int closes;
  late List<String> errors;

  Future<void> show(WidgetTester tester) async {
    await sizeWindow(tester, const Size(900, 700));
    page = BrowserPage((report, _) => engine = FakeBrowserEngine(report));
    addTearDown(page.dispose);
    docks = 0;
    closes = 0;
    errors = [];
    await pumpApp(
      tester,
      Scaffold(
        body: Stack(
          children: [
            BrowserMiniPlayer(
              page: page,
              onDock: () => docks++,
              onClose: () => closes++,
              onError: errors.add,
            ),
          ],
        ),
      ),
    );
  }

  Rect frame(WidgetTester tester) =>
      tester.getRect(find.byKey(const Key('browser mini player')));

  testWidgets('the floating preview starts within 320 by 320 at the page\'s '
      'shape in the bottom-right corner and docks or closes', (tester) async {
    await show(tester);
    expect(find.byKey(const Key('browser view')), findsOneWidget);
    expect(
      frame(tester),
      const Rect.fromLTWH(900 - 12 - 320, 700 - 12 - 200, 320, 200),
    );
    expect(engine.layouts.last, 1280);
    await tap(tester, find.byTooltip('Open preview in right panel'));
    expect(docks, 1);
    await tap(tester, find.byTooltip('Close floating preview'));
    expect(closes, 1);
  });

  testWidgets('Pop into separate window moves the floating page into its '
      'own window, and Close separate window brings it back', (tester) async {
    await show(tester);
    engine.navigated(BrowserStatus(url: Uri.parse('https://example.com')));
    await tester.pump();
    await tap(tester, find.byTooltip('Pop into separate window'));
    expect(engine.separates, [(true, null)]);
    expect(find.byKey(const Key('browser view')), findsNothing);
    await tap(tester, find.byTooltip('Close separate window'));
    expect(engine.separates.last, (false, null));
    expect(find.byKey(const Key('browser view')), findsOneWidget);
  });

  testWidgets('a floating page that cannot load says why and loads again', (
    tester,
  ) async {
    await show(tester);
    final url = Uri.parse('http://localhost:3000');
    engine.failed(url, code: -1004);
    await tester.pumpAndSettle();
    expectOne(find.text('This site can’t be reached'));
    await tester.ensureVisible(find.text('Reload'));
    await tap(tester, find.text('Reload'));
    expect(engine.loads, [url]);
    expect(engine.byPerson, [true]);
  });

  testWidgets('the floating preview moves by its handle and resizes no '
      'smaller than 240 by 150', (tester) async {
    await show(tester);
    await tester.drag(
      find.byKey(const Key('browser mini player move')),
      const Offset(-200, -100),
    );
    await tester.pumpAndSettle();
    expect(
      frame(tester).topLeft,
      const Offset(900 - 12 - 320 - 200, 700 - 12 - 200 - 100),
    );
    await tester.drag(
      find.byKey(const Key('browser mini player resize southeast')),
      const Offset(-500, -500),
    );
    await tester.pumpAndSettle();
    expect(frame(tester).size, const Size(240, 150));
  });

  testWidgets('the floating preview is scaled from the size its page had, and '
      'every edge keeps that shape', (tester) async {
    await show(tester);
    page.shownAt(const Size(600, 800));
    page.setViewport(null);
    await page.zoomIn();
    await tester.pumpAndSettle();
    expect(frame(tester).size, const Size(240, 320));
    expect(engine.layouts.last, 600);
    final before = frame(tester);
    await tester.drag(
      find.byKey(const Key('browser mini player resize northwest')),
      const Offset(-60, -80),
    );
    await tester.pumpAndSettle();
    final larger = frame(tester);
    expect(larger.size, const Size(300, 400));
    expect(larger.bottomRight, before.bottomRight);
    page.setViewport((
      width: 400,
      height: 400,
      preset: null,
      aspectRatio: null,
    ));
    await tester.pumpAndSettle();
    expect(frame(tester).size.aspectRatio, 1);
    expect(engine.layouts.last, closeTo(400 * page.zoom, 0.001));
  });

  testWidgets('a floating page reports its failures', (tester) async {
    await show(tester);
    engine.snapshotError = StateError('gone');
    await page.capture();
    await tester.pumpAndSettle();
    expect(errors.single, startsWith('Could not capture a screenshot'));
  });
}
