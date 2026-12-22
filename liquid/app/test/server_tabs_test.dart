import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/browser_viewport.dart';
import 'package:liquid/src/browser/server_tabs.dart';
import 'package:liquid/src/rust/api/browser.dart';

import 'fake_backend.dart';

void main() {
  test('a server tab is titled by its page, then its host, then Browser', () {
    expect(serverTabTitle(browserTabOf('a', title: 'Dev')), 'Dev');
    expect(
      serverTabTitle(browserTabOf('a', url: 'http://localhost:3000/x')),
      'localhost:3000',
    );
    expect(serverTabTitle(browserTabOf('a')), 'Browser');
  });

  test('a device viewport keeps its T3 preset across both browsers', () {
    final pixel = devicePresets[4];
    final server = serverViewport((
      width: pixel.width,
      height: pixel.height,
      preset: pixel,
      aspectRatio: null,
    ));
    expect(
      (server.kind, server.preset),
      (BridgeBrowserViewportKind.preset, 'pixel-7'),
    );
    expect(deviceViewport(server)?.preset, pixel);
    expect(
      serverViewport((width: 500, height: 400, preset: null, aspectRatio: null))
          .kind,
      BridgeBrowserViewportKind.freeform,
    );
    expect(serverViewport(null).kind, BridgeBrowserViewportKind.fill);
    expect(deviceViewport(fillViewport), isNull);
  });

  test('tabs an agent keeps hidden stay out of the list', () async {
    final session = FakeSession()
      ..browserTabList = [
        browserTabOf('shown'),
        browserTabOf('agent', agent: true, hidden: true),
      ];
    final tabs = ServerTabs(session, onReveal: (_) {}, onError: (_) {});
    addTearDown(tabs.dispose);
    await tabs.start();
    expect(tabs.tabs.map((tab) => tab.tab), ['shown']);
  });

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

  test(
    'a new reveal request reveals its tab once, the first list never',
    () async {
      final reveals = <ServerReveal>[];
      final session = FakeSession()
        ..browserTabList = [browserTabOf('old', reveal: 'r0')];
      final tabs = ServerTabs(session, onReveal: reveals.add, onError: (_) {});
      addTearDown(tabs.dispose);
      await tabs.start();

      session.browserTabUpdates.add([
        browserTabOf('old', reveal: 'r0'),
        browserTabOf('agent', agent: true, hidden: true),
      ]);
      await pumpEventQueue();
      session.browserTabUpdates.add([
        browserTabOf('old', reveal: 'r1', revealForce: true),
        browserTabOf('agent', agent: true, reveal: 'r2'),
      ]);
      await pumpEventQueue();
      session.browserTabUpdates.add([
        browserTabOf('old', reveal: 'r1', revealForce: true),
        browserTabOf('agent', agent: true, reveal: 'r2'),
      ]);
      await pumpEventQueue();

      expect(
        reveals.map((reveal) => (reveal.tab, reveal.force, reveal.listed)),
        [('old', true, true), ('agent', false, false)],
      );
      expect(tabs.tabs.map((tab) => tab.tab), ['old', 'agent']);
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

    await tabs.close('t1', failure: serverMoveFailed);
    expect(tabs.tabs.map((tab) => tab.tab), ['t1']);
    expect(errors, ['Unable to move the browser tab: gone']);
  });

  test('opening a page here adds its tab before T3 lists it', () async {
    final session = FakeSession();
    final tabs = ServerTabs(session, onReveal: (_) {}, onError: (_) {});
    addTearDown(tabs.dispose);
    await tabs.start();
    final opened = await tabs.open(
      url: 'https://a.dev/',
      viewport: const BridgeBrowserViewport(
        kind: BridgeBrowserViewportKind.freeform,
        width: 800,
        height: 600,
      ),
    );
    expect(opened?.tab, 'opened');
    expect(tabs.tabs.map((tab) => tab.tab), ['opened']);
    expect(session.calls, ['browser open https://a.dev/ freeform 800x600']);
  });
}
