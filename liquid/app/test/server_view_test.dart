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

BridgeBrowserViewItem closed(int code) => BridgeBrowserViewItem(
  kind: .closed,
  frame: Uint8List(0),
  message: '',
  code: code,
);

BridgeBrowserViewItem frame(int byte) => BridgeBrowserViewItem(
  kind: .frame,
  frame: .fromList([byte]),
  message: '',
  code: 0,
);

Map<String, Object?> control(String controller) => {
  'type': 'control',
  'canOperate': true,
  'controller': controller,
  'generation': 1,
  'dialog': null,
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
  late List<String> told;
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
    onError: told.add,
  );

  setUp(() {
    session = FakeSession();
    decoded = [];
    told = [];
    image = (800, 600);
    view = viewOf();
  });

  tearDown(() => view.dispose());

  String connection() => session.browserViews.keys.last;

  testWidgets('a disconnected browser retries on direct reattachment', (
    tester,
  ) async {
    final change = tester.binding.handleAppLifecycleStateChanged;
    view.show(box, 1);
    await tester.pump();
    final previous = connection();
    change(.inactive);
    change(.hidden);
    change(.paused);
    change(.detached);
    session.browserViews[previous]!.addError('Connection lost');
    await tester.pump();
    await tester.pump(const Duration(seconds: 12));
    expect(connection(), previous);
    change(.resumed);
    await tester.pump();
    expect(connection(), isNot(previous));
  });

  testWidgets('the browser outlasts host outages but stops on refusal', (
    tester,
  ) async {
    view.show(box, 1);
    await tester.pump();
    for (var i = 0; i < 4; i++) {
      final previous = connection();
      session.browserViews[previous]!.addError(
        'Meta-Harness closed the connection before it answered',
      );
      await tester.pump();
      if (i == 0) {
        tester.binding.handleAppLifecycleStateChanged(.inactive);
        tester.binding.handleAppLifecycleStateChanged(.hidden);
        await tester.pump(const Duration(seconds: 12));
        final hidden = connection();
        tester.binding.handleAppLifecycleStateChanged(.inactive);
        tester.binding.handleAppLifecycleStateChanged(.resumed);
        await tester.pump();
        expect(hidden, previous);
      } else {
        await tester.pump(const Duration(seconds: 12));
      }
      expect(view.problem, isNull);
      expect(connection(), isNot(previous));
    }
    session.browserViews[connection()]!.add(closed(4401));
    await tester.pump();
    expect(view.problem, isA<ServerRefused>());
  });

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

    image = (1600, 900);
    views.add(frame(8));
    await answer(tester, 'the wide frame', () => view.frame?.width == 1600);
    expect(
      view.pageOffset(const Offset(200, 150), box),
      const Offset(640, 400),
    );
    views
      ..add(message(menu))
      ..add(message({'type': 'selectMenuClosed', 'id': 'm0'}));
    await tester.pump();
    expect(view.selectMenu?.id, 'm1');
    view.dispose();
    view = viewOf();
  });

  testWidgets('a read-only viewer accepts no page clipboard writes', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    view.show(box, 1);
    await tester.pump();
    session.browserViews[connection()]!
      ..add(message({...control('you'), 'canOperate': false}))
      ..add(message({'type': 'clipboard', 'text': 'read-only'}));
    await tester.pump();
    expect(copied, isEmpty);
    view.dispose();
    view = viewOf();
  });

  testWidgets(
    'only the controller sends ordered input with adjacent moves collapsed',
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
      session.browserInputs.clear();
      void move(int x) =>
          view.send({'type': 'mouse', 'action': 'move', 'x': x});
      move(1);
      move(2);
      view.send({'type': 'mouse', 'action': 'down'});
      move(3);
      view.send({'type': 'mouse', 'action': 'up'});
      view.send({'type': 'key'});
      view.send({'type': 'wheel'});
      move(4);
      await tester.pump();
      expect(
        session.browserInputs.map(
          (input) => input['x'] ?? input['action'] ?? input['type'],
        ),
        [2, 'down', 3, 'up', 'key', 'wheel', 4],
      );
      view.dispose();
      view = viewOf();
    },
  );

  testWidgets('input the page refused and a copy that is too large are told', (
    tester,
  ) async {
    final copied = recordClipboard(tester);
    view.dispose();
    view = viewOf()..show(box, 1);
    await tester.pump();
    final views = session.browserViews[connection()]!;
    views.add(message(control('you')));
    await tester.pump();
    session.failures['browserInput'] = 'the page is gone';
    expect(view.send({'type': 'reload'}), isTrue);
    await tester.pump();
    expect(told.single, contains('the page is gone'));
    views.add(message({'type': 'clipboardTooLarge'}));
    await tester.pump();
    expect(told, hasLength(2));
    expect(copied, isEmpty);
    view.dispose();
    view = viewOf();
  });
}
