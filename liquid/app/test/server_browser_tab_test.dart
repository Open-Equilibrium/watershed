import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/browser_tab.dart'
    show FocusBrowserAddressIntent;
import 'package:liquid/src/agent/server_browser_tab.dart';
import 'package:liquid/src/browser/browser_files.dart';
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

Map<String, Object?> control(String controller, {bool canOperate = true}) => {
  'type': 'control',
  'canOperate': canOperate,
  'controller': controller,
  'generation': 1,
  'dialog': null,
};

List<BridgeBrowserViewItem> frameFor(String controller) => [
  message({'type': 'viewport', 'width': 800, 'height': 600}),
  BridgeBrowserViewItem(
    kind: BridgeBrowserViewKind.frame,
    frame: Uint8List.fromList([1]),
    message: '',
    code: 0,
  ),
  message(control(controller)),
];

void main() {
  late FakeSession session;
  late int movedHere;
  late List<String> errors;
  late List<String> told;
  late List<String> popups;
  late List<Uri> opened;
  ui.Image? image;

  Future<void> prepareFrame(WidgetTester tester) async {
    image ??= await tester.runAsync(
      () => createTestImage(width: 800, height: 600),
    );
  }

  Future<void> show(WidgetTester tester, BridgeServerBrowserTab tab) async {
    session = FakeSession();
    movedHere = 0;
    errors = [];
    told = [];
    popups = [];
    opened = [];
    await prepareFrame(tester);
    await pumpApp(
      tester,
      Scaffold(
        body: ServerBrowserTab(
          session: session,
          tab: tab,
          onMoveHere: () => movedHere++,
          onError: errors.add,
          onInfo: told.add,
          onPopup: popups.add,
          opener: (url) =>
              url.host == 'localhost' ? null : () => opened.add(url),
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
    expectOne(find.text('Connecting...'));
    await hear(tester, [message(control('agent', canOperate: false))]);
    expectOne(find.text('Read-only'));
    expectNone(find.text('Take control'));
    await hear(tester, [message(control('agent'))]);
    expectOne(find.text('Agent has control'));
    expect(enabled(tester, 'server browser address'), isFalse);
    await tap(tester, find.byKey(const Key('server browser back')));
    expect(session.browserInputs, isEmpty);

    await tap(tester, find.text('Take control'));
    expect(session.browserInputs.single['type'], 'takeControl');
    await hear(tester, [message(control('you'))]);
    expectOne(find.text('You have control'));
    expectOne(find.text('Release control'));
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
      ...frameFor('agent'),
      message({
        'type': 'pointer',
        'phase': 'move',
        'x': 400,
        'y': 300,
        'sequence': 1,
      }),
    ]);
    expectOne(find.byKey(const Key('agent cursor')));
    await hear(tester, [message(control('you'))]);
    expectNone(find.byKey(const Key('agent cursor')));
  });

  testWidgets('the floating view keeps T3\'s viewport and passes a trackpad '
      'scroll to the page as a wheel', (tester) async {
    session = FakeSession();
    await prepareFrame(tester);
    await pumpApp(
      tester,
      ServerFloatingView(
        session: session,
        tab: browserTabOf('t1', url: 'https://a.dev/'),
        onError: (_) {},
        onInfo: (_) {},
        onPopup: (_) {},
        opener: (_) => null,
        decode: (_) async => image!.clone(),
      ),
      size: const Size(400, 300),
    );
    await tester.pump(const Duration(milliseconds: 200));
    await hear(tester, [...frameFor('agent')]);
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
      await hear(tester, [...frameFor('you')]);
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
    expectNone(find.text('Find on page'));
  });

  BridgeServerBrowserTab failed({BridgeBrowserDownload? download}) =>
      browserTabOf(
        't1',
        url: 'https://a.dev:8443/x',
        state: BridgeServerBrowserTabState.failed,
        failureCode: -101,
        failure: 'ERR_CONNECTION_RESET',
        download: download,
      );

  testWidgets('a page that failed to load says why and loads again, with and '
      'without control', (tester) async {
    await show(tester, failed());
    await hear(tester, [message(control('unclaimed'))]);
    expectOne(find.text('This site can’t be reached'));
    expectOne(
      find.textContaining(
        'a.dev:8443: Connection was reset.',
        findRichText: true,
      ),
    );
    expectOne(find.text('ERR_CONNECTION_RESET'));
    await tap(tester, find.text('Reload'));
    expect(session.calls, contains('browser adjust t1 hard reload'));
    await hear(tester, [message(control('you'))]);
    await tap(tester, find.text('Reload'));
    expect(session.browserInputs.last, {'type': 'reload'});
  });

  testWidgets('a file the page cannot show is saved only on a click, and the '
      'person hears where', (tester) async {
    await show(
      tester,
      failed(
        download: const BridgeBrowserDownload(id: 'd1', name: 'report.zip'),
      ),
    );
    expectOne(find.text('This file can’t be shown here'));
    expectOne(
      find.textContaining(
        'report.zip from a.dev:8443 was downloaded instead.',
        findRichText: true,
      ),
    );
    expect(session.calls.where((call) => call.contains('save')), isEmpty);
    await tap(tester, find.text('Download'));
    expect(session.calls, contains('browser save t1 d1 report.zip'));
    expect(told, ['Saved to /Users/ana/Downloads/report.zip']);
  });

  testWidgets('a download waits for Save, which a failed save keeps', (
    tester,
  ) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    final offer = message({
      'type': 'download',
      'id': 'd1',
      'fileName': 'a.csv',
      'sizeBytes': 3,
    });
    await hear(tester, [...frameFor('agent'), offer]);
    expectNone(find.text('Downloaded a.csv'));
    await hear(tester, [message(control('you')), offer]);
    expectOne(find.text('Downloaded a.csv'));
    session.browserError = 'the host is gone';
    await tap(tester, find.text('Save'));
    expect(errors, ['Could not save a.csv: the host is gone']);
    session.browserError = null;
    await tap(tester, find.text('Save'));
    expect(told, ['Saved to /Users/ana/Downloads/a.csv']);
    expectNone(find.text('Downloaded a.csv'));
    await hear(tester, [offer]);
    expectOne(find.text('Downloaded a.csv'));
    await hear(tester, [message(control('agent'))]);
    expectNone(find.text('Downloaded a.csv'));
  });

  testWidgets('files chosen after control was lost are not sent, and the '
      'person hears so', (tester) async {
    final chosen = Completer<List<String>>();
    final before = BrowserFiles.pick;
    BrowserFiles.pick = ({required multiple, required accept}) => chosen.future;
    addTearDown(() => BrowserFiles.pick = before);
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [
      ...frameFor('you'),
      message({
        'type': 'fileChooser',
        'id': 'c1',
        'multiple': false,
        'accept': '',
      }),
    ]);
    await tap(tester, find.text('Choose file'));
    await hear(tester, [message(control('agent'))]);
    chosen.complete(['/home/ana/a.txt']);
    await tester.pumpAndSettle();
    expect(
      session.calls.where((call) => call.startsWith('browser upload')),
      isEmpty,
    );
    expect(errors, [filesNotSent]);
  });

  testWidgets('a page that asks for a sign-in can be dismissed or opened in '
      'this computer’s browser, never signed in to here', (tester) async {
    Future<void> ask(String url) async {
      await tester.pumpWidget(const SizedBox());
      await show(tester, browserTabOf('t1', url: url));
      await hear(tester, [
        ...frameFor('you'),
        message({
          ...control('you'),
          'dialog': {
            'type': 'auth',
            'authChallengeId': 'a1',
            'message': 'https://a.dev asks you to sign in.',
            'defaultValue': '',
          },
        }),
      ]);
      expectOne(find.text('https://a.dev asks you to sign in.'));
      expectNone(find.byKey(const Key('server browser dialog response')));
    }

    await ask('https://a.dev/');
    expectNone(find.text(signInNotOffered));
    await tap(tester, find.text('Open in browser'));
    expect(opened, [Uri.parse('https://a.dev/')]);
    await ask('http://localhost:3000/');
    expectOne(find.text(signInNotOffered));
    expectNone(find.text('Open in browser'));
    session.browserInputs.clear();
    await tap(tester, find.text('Dismiss'));
    expect(session.browserInputs, [
      {'type': 'dialog', 'accept': false, 'authChallengeId': 'a1'},
    ]);
  });

  testWidgets('a page gets only the files the person picks, and Cancel '
      'answers it with none', (tester) async {
    final asked = <(bool, String)>[];
    var picked = const <String>[];
    final before = BrowserFiles.pick;
    BrowserFiles.pick = ({required multiple, required accept}) async {
      asked.add((multiple, accept));
      return picked;
    };
    addTearDown(() => BrowserFiles.pick = before);
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    BridgeBrowserViewItem ask(String id, {required bool multiple}) => message({
      'type': 'fileChooser',
      'id': id,
      'multiple': multiple,
      'accept': '.txt',
    });
    Iterable<String> uploads() =>
        session.calls.where((call) => call.startsWith('browser upload'));

    await hear(tester, [...frameFor('agent'), ask('c1', multiple: false)]);
    expectNone(find.text('The page asks for a file.'));
    await hear(tester, [message(control('you'))]);
    expectOne(find.text('The page asks for a file.'));
    await tap(tester, find.text('Choose file'));
    expect(asked, [(false, '.txt')]);
    expect(uploads(), isEmpty);
    picked = ['/home/ana/a.txt'];
    session.browserError = 'too large';
    await tap(tester, find.text('Choose file'));
    expect(errors, ['Could not send the files to the page: too large']);
    expectOne(find.text('The page asks for a file.'));
    session.browserError = null;
    await tap(tester, find.text('Choose file'));
    expect(uploads().last, 'browser upload t1 c1 [/home/ana/a.txt text/plain]');
    expectNone(find.text('The page asks for a file.'));

    await hear(tester, [ask('c2', multiple: true)]);
    expectOne(find.text('The page asks for files.'));
    await tap(tester, find.text('Cancel'));
    expect(uploads().last, 'browser upload t1 c2 []');
    await hear(tester, [
      ask('c3', multiple: true),
      message({'type': 'fileChooserClosed', 'id': 'c3'}),
    ]);
    expectNone(find.text('The page asks for files.'));
  });

  testWidgets('a popup comes forward once after the person’s own press', (
    tester,
  ) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    BridgeBrowserViewItem popup(String tab) =>
        message({'type': 'popup', 'tabId': tab});
    await hear(tester, [...frameFor('you'), popup('p1')]);
    expect(popups, isEmpty);
    await tap(tester, find.byKey(const Key('server browser frame')));
    await hear(tester, [popup('p2'), popup('p3')]);
    expect(popups, ['p2']);
    await tap(tester, find.byKey(const Key('server browser frame')));
    await tester.pump(const Duration(seconds: 6));
    await hear(tester, [popup('p4')]);
    expect(popups, ['p2']);
  });

  testWidgets('the page’s select list works from the keyboard', (tester) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [...frameFor('you')]);
    await tap(tester, find.byKey(const Key('server browser frame')));
    BridgeBrowserViewItem menu(String id) => message({
      'type': 'selectMenu',
      'id': id,
      'options': [
        {'label': 'Red', 'disabled': false},
        {'label': 'Green', 'disabled': true},
        {'label': 'Blue', 'disabled': false},
        {'label': 'Black', 'disabled': false},
      ],
      'selectedIndex': 0,
      'x': 10,
      'y': 20,
      'width': 100,
      'height': 24,
    });
    Iterable<Map<String, Object?>> chosen() =>
        session.browserInputs.where((input) => input['type'] == 'selectMenu');
    await hear(tester, [menu('m1')]);
    session.browserInputs.clear();
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.enter);
    expect(session.browserInputs, [
      {'type': 'selectMenu', 'id': 'm1', 'index': 2},
    ]);
    await hear(tester, [menu('m2')]);
    await key(tester, LogicalKeyboardKey.keyB);
    await key(tester, LogicalKeyboardKey.keyB);
    await key(tester, LogicalKeyboardKey.enter);
    expect(chosen().last['index'], 3);
    await hear(tester, [menu('m3')]);
    session.browserInputs.clear();
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.text('Black'));
    expect(session.browserInputs, isEmpty);
    await key(tester, LogicalKeyboardKey.keyQ);
    expect(session.browserInputs.map((input) => input['code']), [
      'KeyQ',
      'KeyQ',
    ]);
  });

  testWidgets('the keyboard goes from the address to the page and back', (
    tester,
  ) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [...frameFor('you')]);
    final address = find.byKey(const Key('server browser address'));
    await typeInto(tester, address, 'b.dev');
    await tester.testTextInput.receiveAction(TextInputAction.go);
    await tester.pumpAndSettle();
    session.browserInputs.clear();
    await key(tester, LogicalKeyboardKey.keyQ);
    expect(session.browserInputs.map((input) => input['code']), [
      'KeyQ',
      'KeyQ',
    ]);
    Actions.invoke(
      FocusManager.instance.primaryFocus!.context!,
      const FocusBrowserAddressIntent(),
    );
    await tester.pumpAndSettle();
    await typeInto(tester, address, 'half typed');
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(find.widgetWithText(TextField, 'https://a.dev/'));
    session.browserInputs.clear();
    await chord(tester, LogicalKeyboardKey.metaLeft, LogicalKeyboardKey.keyR);
    expect(
      session.browserInputs.map((input) => input['code'] ?? input['type']),
      ['MetaLeft', 'reload', 'MetaLeft'],
    );
  });
}
