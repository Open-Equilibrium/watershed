import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/server_browser_tab.dart';
import 'package:liquid/src/rust/api/browser.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeBrowserViewItem message(Map<String, Object?> json) =>
    BridgeBrowserViewItem(
      kind: BridgeBrowserViewKind.message,
      frame: Uint8List(0),
      message: jsonEncode(json),
      code: 0,
    );

Map<String, Object?> control(String controller) => {
  'type': 'control',
  'canOperate': true,
  'controller': controller,
  'generation': 1,
  'dialog': null,
};

void main() {
  late FakeSession session;
  late int movedHere;
  ui.Image? image;

  Future<void> show(WidgetTester tester, BridgeServerBrowserTab tab) async {
    session = FakeSession();
    movedHere = 0;
    image ??= await tester.runAsync(
      () => createTestImage(width: 800, height: 600),
    );
    await pumpApp(
      tester,
      Scaffold(
        body: ServerBrowserTab(
          session: session,
          tab: tab,
          onMoveHere: () => movedHere++,
          onError: (_) {},
          decode: (_) async => image!.clone(),
        ),
      ),
      size: const Size(1000, 800),
    );
    await tester.pump(const Duration(milliseconds: 200));
  }

  Future<void> hear(
    WidgetTester tester,
    List<BridgeBrowserViewItem> items,
  ) async {
    final view = session.browserViews.values.last;
    items.forEach(view.add);
    await tester.pumpAndSettle();
  }

  bool enabled(WidgetTester tester, String key) =>
      tester.widget<TextField>(find.byKey(Key(key))).enabled ?? true;

  testWidgets('a server tab says who controls it, and the toolbar works only '
      'after the person takes control', (tester) async {
    await show(
      tester,
      browserTabOf('t1', url: 'https://a.dev/', canGoBack: true),
    );
    expect(find.text('Connecting...'), findsOneWidget);
    await hear(tester, [message(control('agent'))]);
    expect(find.text('Agent has control'), findsOneWidget);
    expect(enabled(tester, 'server browser address'), isFalse);
    await tap(tester, find.byKey(const Key('server browser back')));
    expect(session.browserInputs, isEmpty);

    await tap(tester, find.text('Take control'));
    expect(session.browserInputs.single['type'], 'takeControl');
    await hear(tester, [message(control('you'))]);
    expect(find.text('You have control'), findsOneWidget);
    expect(find.text('Release control'), findsOneWidget);
    await tap(tester, find.byKey(const Key('server browser back')));
    await tester.enterText(
      find.byKey(const Key('server browser address')),
      'example.com',
    );
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
    expect(session.browserInputs.where((input) => input['type'] != 'resize'), [
      {'type': 'takeControl'},
      {'type': 'history', 'delta': -1},
      {'type': 'navigate', 'url': 'https://example.com'},
    ]);
  });

  testWidgets('the agent cursor shows where the agent acts until the person '
      'takes control', (tester) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [
      message({'type': 'viewport', 'width': 800, 'height': 600}),
      BridgeBrowserViewItem(
        kind: BridgeBrowserViewKind.frame,
        frame: Uint8List.fromList([1]),
        message: '',
        code: 0,
      ),
      message(control('agent')),
      message({
        'type': 'pointer',
        'phase': 'move',
        'x': 400,
        'y': 300,
        'sequence': 1,
      }),
    ]);
    expect(find.byKey(const Key('agent cursor')), findsOneWidget);
    await hear(tester, [message(control('you'))]);
    expect(find.byKey(const Key('agent cursor')), findsNothing);
  });

  testWidgets('the floating view keeps T3\'s viewport and passes a trackpad '
      'scroll to the page as a wheel', (tester) async {
    session = FakeSession();
    await pumpApp(
      tester,
      ServerFloatingView(
        session: session,
        tab: 't1',
        decode: (_) async => image!.clone(),
      ),
      size: const Size(400, 300),
    );
    await tester.pump(const Duration(milliseconds: 200));
    await hear(tester, [
      message({'type': 'viewport', 'width': 800, 'height': 600}),
      BridgeBrowserViewItem(
        kind: BridgeBrowserViewKind.frame,
        frame: Uint8List.fromList([1]),
        message: '',
        code: 0,
      ),
      message(control('agent')),
    ]);
    await tap(tester, find.text('Take control'));
    await hear(tester, [message(control('you'))]);
    final center = tester.getCenter(
      find.byKey(const Key('server browser frame')),
    );
    final trackpad = TestPointer(2, PointerDeviceKind.trackpad);
    await tester.sendEventToBinding(trackpad.panZoomStart(center));
    await tester.sendEventToBinding(
      trackpad.panZoomUpdate(center, pan: const Offset(0, -30)),
    );
    await tester.pumpAndSettle();
    expect(session.browserInputs.map((input) => input['type']), [
      'takeControl',
      'wheel',
    ]);
    expect(session.browserInputs.last['deltaY'], greaterThan(0));
  });

  testWidgets(
    'a drag released over the letterbox still lets go of the page, and a '
    'click there reaches no page',
    (tester) async {
      await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
      await hear(tester, [
        message({'type': 'viewport', 'width': 800, 'height': 600}),
        BridgeBrowserViewItem(
          kind: BridgeBrowserViewKind.frame,
          frame: Uint8List.fromList([1]),
          message: '',
          code: 0,
        ),
        message(control('you')),
      ]);
      final frame = find.byKey(const Key('server browser frame'));
      final drag = await tester.startGesture(tester.getCenter(frame));
      await drag.moveTo(tester.getTopLeft(frame) + const Offset(1, 1));
      await drag.up();
      await tester.pumpAndSettle();
      final mouse = session.browserInputs.where(
        (input) => input['type'] == 'mouse',
      );
      expect(mouse.map((input) => input['action']), ['down', 'move', 'up']);

      session.browserInputs.clear();
      await tester.tapAt(tester.getTopLeft(frame) + const Offset(1, 1));
      await tester.pumpAndSettle();
      expect(
        session.browserInputs.where((input) => input['action'] == 'down'),
        isEmpty,
      );
    },
  );

  testWidgets('typing on the page sends keys while the person has control', (
    tester,
  ) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [message(control('you'))]);
    await tester.tap(find.byKey(const Key('server browser frame')));
    await tester.sendKeyEvent(LogicalKeyboardKey.keyQ);
    await tester.pumpAndSettle();
    final keys = session.browserInputs.where((input) => input['type'] == 'key');
    expect(keys.map((key) => (key['action'], key['code'])), [
      ('down', 'KeyQ'),
      ('up', 'KeyQ'),
    ]);
  });

  testWidgets('the … menu changes T3\'s tab and opens it on this computer', (
    tester,
  ) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    Future<void> pick(String label) async {
      await tap(tester, find.byKey(const Key('server browser menu')));
      await tap(tester, find.text(label));
    }

    await pick('Hard reload');
    await pick('Clear cookies');
    await pick('Show device toolbar');
    await pick(openOnThisComputer);
    expect(movedHere, 1);
    expect(session.calls.where((call) => !call.startsWith('browser view')), [
      'browser adjust t1 hard reload',
      'browser adjust t1 clear cookies',
      startsWith('browser resize t1 freeform '),
    ]);
    expect(find.text('Find on page'), findsNothing);
  });
}
