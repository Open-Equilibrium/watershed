import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/server_browser_tab.dart';
import 'package:liquid/src/agent/thread_undo_keys.dart';
import 'package:liquid/src/browser/browser_files.dart';
import 'package:liquid/src/rust/api/browser.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/thread_undo.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';

BridgeBrowserViewItem message(Map<String, Object?> json) =>
    BridgeBrowserViewItem(
      kind: .message,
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
    kind: .frame,
    frame: .fromList([1]),
    message: '',
    code: 0,
  ),
  message(control(controller)),
];

void main() {
  late FakeSession session;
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

  Future<void> show(
    WidgetTester tester,
    BridgeServerBrowserTab tab, {
    ThreadUndo? undo,
  }) async {
    session = FakeSession();
    errors = [];
    told = [];
    popups = [];
    opened = [];
    await prepareFrame(tester);
    final page = ServerBrowserTab(
      session: session,
      tab: tab,
      servers: ValueNotifier(const []),
      onError: errors.add,
      onInfo: told.add,
      onPopup: popups.add,
      opener: (url) => url.host == 'localhost' ? null : () => opened.add(url),
      decode: (_) async => image!.clone(),
    );
    await pumpApp(
      tester,
      Scaffold(
        body: undo == null
            ? page
            : ThreadUndoKeys(
                undo: undo,
                paged: () => false,
                edits: null,
                child: page,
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
    expectTexts(['Read-only'], none: ['Take control']);
    await hear(tester, [message(control('agent'))]);
    expectOne(find.text('Agent has control'));
    expect(enabled(tester, 'server browser address'), isFalse);
    await tap(tester, find.byKey(const Key('server browser back')));
    expect(session.browserInputs, isEmpty);

    await tap(tester, find.text('Take control'));
    expect(session.browserInputs.single['type'], 'takeControl');
    await hear(tester, [message(control('you'))]);
    expectTexts(['You have control', 'Release control']);
    await tap(tester, find.byKey(const Key('server browser back')));
    await tester.enterText(keyed('server browser address'), 'example.com');
    await tester.testTextInput.receiveAction(.go);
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

  testWidgets('Linux sends only committed browser text once', (tester) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [message(control('you'))]);
    await tap(tester, keyed('server browser frame'));
    await tester.sendKeyEvent(.equal);
    await tester.sendKeyEvent(.keyE, character: 'e');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: '´', composing: TextRange(start: 0, end: 1)),
    );
    tester.testTextInput.enterText('é');
    await tester.pumpAndSettle();
    expect(session.browserInputs.where((input) => input['text'] != null), [
      {'type': 'text', 'text': 'é'},
    ]);
  }, variant: TargetPlatformVariant.only(TargetPlatform.linux));

  testWidgets(
    'page undo stays on the page',
    (tester) async {
      final state = SessionState(null);
      addTearDown(state.dispose);
      final undo = state.threadUndo;
      await show(tester, browserTabOf('t1', url: 'https://a.dev/'), undo: undo);
      await hear(tester, [message(control('you'))]);
      await tester.tap(find.byKey(const Key('server browser frame')));
      undo.offer(.archive, 'other', () async => null);
      final linux = defaultTargetPlatform == TargetPlatform.linux;
      await chord(tester, linux ? .controlLeft : .metaLeft, .keyZ);
      expect(
        session.browserInputs.where((input) => input['code'] == 'KeyZ'),
        hasLength(2),
      );
      expect(undo.offered, isTrue);
      undo.expire();
      if (linux) {
        await tester.sendKeyEvent(.numpad1, character: '');
        expect(
          session.browserInputs.where((input) => input['key'] == 'End'),
          hasLength(2),
        );
      }
    },
    variant: TargetPlatformVariant({
      TargetPlatform.linux,
      TargetPlatform.macOS,
    }),
  );

  testWidgets('typing on the page sends keys while the person has control', (
    tester,
  ) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    await hear(tester, [message(control('you'))]);
    await tester.tap(find.byKey(const Key('server browser frame')));
    await tester.sendKeyEvent(.keyQ);
    await tester.pumpAndSettle();
    final keys = session.browserInputs.where((input) => input['type'] == 'key');
    expect(keys.map((key) => (key['action'], key['code'])), [
      ('down', 'KeyQ'),
      ('up', 'KeyQ'),
    ]);
    await hear(tester, frameFor('you'));
    session.browserInputs.clear();
    final frame = find.byKey(const Key('server browser frame'));
    final drag = await tester.startGesture(tester.getCenter(frame));
    await drag.moveTo(tester.getTopLeft(frame) + const Offset(1, 1));
    await drag.up();
    await tester.pumpAndSettle();
    expect(
      session.browserInputs
          .where((input) => input['type'] == 'mouse')
          .map((input) => input['action']),
      ['down', 'move', 'up'],
    );

    await chord(tester, .metaLeft, .keyC);
    expect(keys.where((i) => i['code'] == 'KeyC').map((i) => i['text']), [
      null,
      null,
    ]);
    await hear(tester, frameFor('you'));
    session.browserInputs.clear();
    await tester.tap(
      find.byKey(const Key('server browser frame')),
      buttons: kSecondaryButton,
      kind: .mouse,
    );
    await tester.pumpAndSettle();
    expect(
      session.browserInputs
          .where((input) => input['action'] == 'up' && input['x'] != null)
          .map((input) => input['button']),
      ['right'],
    );

    final center = tester.getCenter(frame);
    final trackpad = TestPointer(2, .trackpad);
    await tester.sendEventToBinding(trackpad.panZoomStart(center));
    await tester.sendEventToBinding(
      trackpad.panZoomUpdate(center, pan: const Offset(0, -30)),
    );
    await tester.pumpAndSettle();
    expect(session.browserInputs.last['deltaY'], greaterThan(0));
    await tester.tap(frame);
    await hear(tester, [
      for (final tab in ['p2', 'p3']) message({'type': 'popup', 'tabId': tab}),
    ]);
    expect(popups, ['p2']);
  });

  testWidgets('the … menu changes T3\'s tab', (tester) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    Future<void> pick(String label) async {
      await tap(tester, find.byKey(const Key('server browser menu')));
      await tap(tester, find.text(label));
    }

    await pick('Hard reload');
    await pick('Clear cookies');
    await pick('Show device toolbar');
    expect(session.calls.where((call) => !call.startsWith('browser view')), [
      'browser adjust t1 hard reload',
      'browser adjust t1 clear cookies',
      startsWith('browser resize t1 freeform '),
    ]);
  });

  BridgeServerBrowserTab failed({BridgeBrowserDownload? download}) =>
      browserTabOf(
        't1',
        url: 'https://a.dev:8443/x',
        state: .failed,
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
    expect(told, [
      allOf(contains('Saved'), contains('/Users/ana/Downloads/report.zip')),
    ]);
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
    expect(errors, [allOf(contains('a.csv'), contains('host is gone'))]);
    session.browserError = null;
    await tap(tester, find.text('Save'));
    expect(told, [
      allOf(contains('Saved'), contains('/Users/ana/Downloads/a.csv')),
    ]);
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

  testWidgets('repeated prompts start with their own default', (tester) async {
    await show(tester, browserTabOf('t1', url: 'https://a.dev/'));
    final prompt = message({
      ...control('you'),
      'dialog': {'type': 'prompt', 'message': 'Name?', 'defaultValue': 'A'},
    });
    final field = find.byKey(const Key('server browser dialog response'));
    await hear(tester, [...frameFor('you'), prompt]);
    await tester.enterText(field, 'B');
    await hear(tester, [message(control('you')), prompt]);
    expect(tester.widget<TextField>(field).controller!.text, 'A');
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
    expectTexts([signInNotOffered], none: ['Open in browser']);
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
    expect(errors, [allOf(contains('files'), contains('too large'))]);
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
}
