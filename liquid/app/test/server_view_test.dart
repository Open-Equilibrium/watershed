import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/browser/server_view.dart';
import 'package:liquid/src/rust/api/browser.dart';

import 'fake_backend.dart';
import 'file_clipboard.dart';
import 'focus_kit.dart';

BridgeBrowserViewItem message(Map<String, Object?> json) =>
    BridgeBrowserViewItem(
      kind: .message,
      frame: Uint8List(0),
      message: jsonEncode(json),
      code: 0,
    );

BridgeBrowserViewItem closed(int code, [String reason = '']) =>
    BridgeBrowserViewItem(
      kind: .closed,
      frame: Uint8List(0),
      message: reason,
      code: code,
    );

BridgeBrowserViewItem frame(int byte) => BridgeBrowserViewItem(
  kind: .frame,
  frame: .fromList([byte]),
  message: '',
  code: 0,
);

Map<String, Object?> control(String controller, {Object? dialog}) => {
  'type': 'control',
  'canOperate': true,
  'controller': controller,
  'generation': 1,
  'dialog': dialog,
};

const box = Size(400, 300);

const menu = {
  'type': 'selectMenu',
  'id': 'm1',
  'options': [
    {'label': 'One', 'disabled': false},
    {'label': 'Two', 'disabled': true},
  ],
  'selectedIndex': 0,
  'x': 10,
  'y': 20,
  'width': 100,
  'height': 24,
};

void main() {
  late FakeSession session;
  late ServerView view;
  late List<int> decoded;
  var image = (800, 600);

  ServerView viewOf() => ServerView(
    session,
    'tab-1',
    decode: (bytes) async {
      decoded.add(bytes.single);
      final recorder = ui.PictureRecorder();
      Canvas(recorder);
      return recorder.endRecording().toImage(image.$1, image.$2);
    },
  );

  setUp(() {
    session = FakeSession();
    decoded = [];
    image = (800, 600);
    view = viewOf();
  });

  tearDown(() => view.dispose());

  String connection() => session.browserViews.keys.last;

  testWidgets(
    'a view asks for frames at the box in device pixels, growing only',
    (tester) async {
      view.show(box, 2);
      await tester.pump(const Duration(milliseconds: 200));
      view.show(const Size(200, 100), 2);
      await tester.pump(const Duration(milliseconds: 200));
      view.show(const Size(500, 300), 2);
      await tester.pump(const Duration(milliseconds: 200));
      expect(session.calls.where((call) => call.startsWith('browser view ')), [
        'browser view tab-1 800x600',
        'browser view stop tab-1',
        'browser view tab-1 1000x600',
      ]);
      view.dispose();
      view = viewOf();
    },
  );

  testWidgets('frames paint, control and the agent pointer follow T3', (
    tester,
  ) async {
    view.show(box, 1);
    await tester.pump();
    final views = session.browserViews[connection()]!;
    views
      ..add(message({'type': 'viewport', 'width': 1280, 'height': 800}))
      ..add(frame(7))
      ..add(message(control('agent')))
      ..add(
        message({
          'type': 'pointer',
          'phase': 'click',
          'x': 640,
          'y': 400,
          'sequence': 3,
        }),
      );
    await answer(tester, 'the frame', () => view.frame != null);
    expect(decoded, [7]);
    expect(view.viewport, const Size(1280, 800));
    expect(view.control?.controller, ServerController.agent);
    expect(view.status, 'Agent has control');
    expect(view.pointer?.sequence, 3);
    expect(view.pointer?.click, isTrue);
    view.dispose();
    view = viewOf();
  });

  testWidgets(
    'only the person in control sends page input; anyone may take it',
    (tester) async {
      view = viewOf()..show(box, 1);
      await tester.pump();
      final views = session.browserViews[connection()]!;
      expect(view.send({'type': 'reload'}), isFalse);
      views.add(message(control('agent')));
      await tester.pump();
      expect(view.send({'type': 'reload'}), isFalse);
      expect(view.toggleControl(), isTrue);
      views.add(message(control('you')));
      await tester.pump();
      expect(view.status, 'You have control');
      expect(view.send({'type': 'reload'}), isTrue);
      await tester.pump();
      expect(session.browserInputs.map((input) => input['type']), [
        'takeControl',
        'resize',
        'reload',
      ]);
      view.dispose();
      view = viewOf();
    },
  );

  test('a point in the letterboxed frame maps to page pixels', () async {
    image = (1600, 900);
    view.show(box, 1);
    await pumpEventQueue();
    session.browserViews[connection()]!
      ..add(message({'type': 'viewport', 'width': 1600, 'height': 900}))
      ..add(frame(1));
    await pumpEventQueue();
    expect(
      view.pageOffset(const Offset(200, 150), box),
      const Offset(800, 450),
    );
    expect(view.pageOffset(const Offset(200, 10), box), isNull);
    expect(
      view.pageOffset(const Offset(200, 10), box, dragging: true),
      const Offset(800, 0),
    );
    expect(view.boxOffset(const Offset(800, 450), box), const Offset(200, 150));
  });

  testWidgets(
    'T3 closing the view ends it, refuses it, asks for setup, or retries',
    (tester) async {
      view.show(box, 1);
      await tester.pump();
      session.browserViews[connection()]!.add(closed(4404));
      await tester.pump();
      expect(view.problem, isA<ServerGone>());

      view.dispose();
      view = viewOf()..show(box, 1);
      await tester.pump();
      session.browserViews[connection()]!.add(
        closed(4503, '{"need":"libraries","command":"npx t3 browser setup"}'),
      );
      await tester.pump();
      final setup = view.problem! as ServerHostSetup;
      expect(setup.command, 'npx t3 browser setup');
      expect(setup.text, startsWith("This server's host is missing libraries"));

      view.dispose();
      view = viewOf()..show(box, 1);
      await tester.pump();
      session.browserViews[connection()]!.addError('refused');
      await tester.pump();
      expect(view.problem, isNull);
      await tester.pump(const Duration(seconds: 2));
      session.browserViews[connection()]!.addError('refused');
      await tester.pump();
      await tester.pump(const Duration(seconds: 4));
      session.browserViews[connection()]!.addError('refused');
      await tester.pump();
      expect(session.browserViews, hasLength(5));
      expect(view.problem, isA<ServerRefused>());
      view.retry();
      await tester.pump();
      expect(view.problem, isNull);

      final opened = session.browserViews.length;
      session.browserViews[connection()]!
        ..add(message(control('you')))
        ..add(closed(1012));
      await tester.pump();
      expect(view.problem, isNull);
      await tester.pump(const Duration(milliseconds: 499));
      expect(session.browserViews.length, opened);
      await tester.pump(const Duration(milliseconds: 1));
      expect(session.browserViews.length, opened + 1);
      view.dispose();
      view = viewOf();
    },
  );

  testWidgets('a host whose browser is still installing says so in T3’s words '
      'and is asked again only by the person', (tester) async {
    const installing =
        'T3 is installing its headless browser (50 of 106 MB downloaded). Try '
        'again in a minute.';
    view.show(box, 1);
    await tester.pump(const Duration(seconds: 45));
    expect(view.problem, isNull);
    session.browserViews[connection()]!
      ..add(message({'type': 'unavailable', 'message': installing}))
      ..add(closed(4500));
    await tester.pump();
    expect((view.problem! as ServerUnavailable).text, installing);
    await tester.pump(const Duration(minutes: 1));
    expect(session.browserViews, hasLength(1));

    view.retry();
    await tester.pump();
    expect(view.problem, isNull);
    expect(session.browserViews, hasLength(2));
    view.dispose();
    view = viewOf();
  });

  testWidgets('a page that sends no frame for 10 seconds is not drawing', (
    tester,
  ) async {
    view.show(box, 1);
    await tester.pump();
    session.browserViews[connection()]!.add(message(control('agent')));
    await tester.pump(const Duration(seconds: 10));
    expect(view.problem, isA<ServerNotDrawing>());
    session.browserViews[connection()]!.add(frame(1));
    await tester.pump();
    expect(view.problem, isNull);
    view.dispose();
    view = viewOf();
  });

  testWidgets('only a controlling viewer accepts page clipboard writes', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    view.show(box, 1);
    await tester.pump();
    final stream = session.browserViews[connection()]!;
    void copy(String text) =>
        stream.add(message({'type': 'clipboard', 'text': text}));
    copy('before control');
    stream.add(message(control('you')));
    copy('selected');
    stream.add(message(control('another-viewer')));
    copy('after handoff');
    stream.add(message({...control('you'), 'canOperate': false}));
    copy('read-only');
    await tester.pump();
    expect(copied, ['selected']);
    expect(view.toggleControl(), isFalse);
    view.dispose();
    view = viewOf();
  });

  test('a select menu and a dialog come from T3 and answer it', () async {
    view.show(box, 1);
    await pumpEventQueue();
    session.browserViews[connection()]!
      ..add(
        message(
          control(
            'you',
            dialog: {
              'type': 'prompt',
              'message': 'Name?',
              'defaultValue': 'Ada',
            },
          ),
        ),
      )
      ..add(message(menu));
    await pumpEventQueue();
    expect(view.control?.dialog?.message, 'Name?');
    expect(view.selectMenu?.options.map((option) => option.label), [
      'One',
      'Two',
    ]);
    view.choose(1);
    view.answer(accept: true, text: 'Bob');
    await pumpEventQueue();
    expect(view.selectMenu, isNull);
    expect(session.browserInputs.skip(1), [
      {'type': 'selectMenu', 'id': 'm1', 'index': 1},
      {'type': 'dialog', 'accept': true, 'promptText': 'Bob'},
    ]);
    final stream = session.browserViews[connection()]!;
    stream
      ..add(message({...menu, 'id': 'm2'}))
      ..add(message({'type': 'selectMenuClosed', 'id': 'm1'}));
    await pumpEventQueue();
    expect(view.selectMenu?.id, 'm2');
    stream.add(message({'type': 'selectMenuClosed', 'id': 'm2'}));
    await pumpEventQueue();
    expect(view.selectMenu, isNull);
    stream
      ..add(message(menu))
      ..add(message(control('agent')));
    await pumpEventQueue();
    expect(view.selectMenu, isNull);
  });
}
