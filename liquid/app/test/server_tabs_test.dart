import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_viewport.dart';
import 'package:liquid/src/browser/server_tabs.dart';

import 'fake_backend.dart';

void main() {
  testWidgets(
    'a popup is shown once its tab is listed, and not after a while',
    (tester) async {
      final session = FakeSession();
      final tabs = ServerTabs(session, onReveal: (_) {}, onError: (_) {});
      addTearDown(tabs.dispose);
      await tabs.start();
      final shown = <String>[];
      void ask(String tab) => tabs.whenListed(tab, () => shown.add(tab));
      ask('p1');
      expect(shown, isEmpty);
      session.browserTabUpdates.add([browserTabOf('p1')]);
      await tester.pump();
      ask('p1');
      expect(shown, ['p1', 'p1']);
      ask('p2');
      await tester.pump(const Duration(seconds: 6));
      session.browserTabUpdates.add([browserTabOf('p1'), browserTabOf('p2')]);
      await tester.pump();
      expect(shown, ['p1', 'p1']);
    },
  );

  test('closing a tab hides it at once and asks T3 to close it', () async {
    final session = FakeSession()..browserTabList = [browserTabOf('t1')];
    final tabs = ServerTabs(session, onReveal: (_) {}, onError: (_) {});
    addTearDown(tabs.dispose);
    await tabs.start();

    final closing = tabs.close('t1');
    expect(tabs.tabs, isEmpty);
    await closing;
    expect(session.calls, ['browser close t1']);
  });

  test('a close T3 refuses shows the tab again and reports it', () async {
    final errors = <String>[];
    final session = FakeSession()
      ..browserTabList = [browserTabOf('t1')]
      ..browserError = 'gone';
    final tabs = ServerTabs(session, onReveal: (_) {}, onError: errors.add);
    addTearDown(tabs.dispose);
    await tabs.start();

    await tabs.close('t1');
    expect(tabs.tabs.map((tab) => tab.tab), ['t1']);
    expect(errors, ['Unable to close the browser tab: gone']);
  });

  test('a device viewport opens its page at its size and keeps its '
      'preset', () async {
    final pixel = devicePresets[4];
    final viewport = serverViewport((
      width: pixel.width,
      height: pixel.height,
      preset: pixel,
      aspectRatio: null,
    ));
    final session = FakeSession();
    final tabs = ServerTabs(session, onReveal: (_) {}, onError: (_) {});
    addTearDown(tabs.dispose);
    await tabs.open(url: 'https://a.dev/', viewport: viewport);
    expect(session.calls, [
      'browser open https://a.dev/ preset ${pixel.width}x${pixel.height}',
    ]);
    expect(deviceViewport(viewport)?.preset, pixel);
  });

  test('a close T3 refuses shows the tab again', () async {
    final session = FakeSession()..browserError = 'gone';
    final reveals = <ServerReveal>[];
    final tabs = ServerTabs(session, onReveal: reveals.add, onError: (_) {});
    addTearDown(tabs.dispose);
    await tabs.start();
    session.browserTabUpdates.add([browserTabOf('t1')]);
    await pumpEventQueue();

    await tabs.close('t1');
    expect(tabs.tabs.map((tab) => tab.tab), ['t1']);
    for (var told = 0; told < 2; told++) {
      session.browserTabUpdates.add([browserTabOf('t1', reveal: 'r1')]);
      await pumpEventQueue();
    }
    expect(reveals, [(tab: 't1', force: false, listed: true)]);
  });
}
