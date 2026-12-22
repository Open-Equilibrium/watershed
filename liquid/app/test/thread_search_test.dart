import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _field = find.byKey(const Key('thread-search'));

Finder _row(String id) => find.byKey(Key('session-$id'));

const _retry = BridgeThreadMatch(
  threadId: 'three',
  snippet: '… the retry should wait …',
  fromPerson: true,
);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> showThreads(WidgetTester tester) => showChat(
    tester,
    open: null,
    size: const Size(1200, 800),
    transcript: [
      chatItem(item(1, BridgeItemKind.userMessage), 1, 'the retry should wait'),
    ],
    threads: [
      threadOf('one', title: 'Fix login', branch: 'auth/session'),
      threadOf('two', title: 'Café menu'),
      threadOf('three', title: 'Write docs'),
      threadOf('old', title: 'Login archive', archived: true),
    ],
    prepare: (host) => host.matches = {
      'retry': const [
        _retry,
        BridgeThreadMatch(threadId: 'old', snippet: 'retry', fromPerson: false),
      ],
    },
  );

  Future<void> search(WidgetTester tester, String text) async {
    await tester.enterText(_field, text);
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
  }

  Future<void> key(WidgetTester tester, LogicalKeyboardKey key) async {
    await tester.sendKeyEvent(key);
    await tester.pumpAndSettle();
  }

  testWidgets('a search finds threads by title, project and branch, without '
      'accents and archived threads', (tester) async {
    await showThreads(tester);
    for (final (typed, found) in [
      ('login', ['one']),
      ('cafe', ['two']),
      ('session fix', ['one']),
      ('acme', ['one', 'two', 'three']),
    ]) {
      await search(tester, typed);
      for (final id in ['one', 'two', 'three', 'old']) {
        expect(
          _row(id),
          found.contains(id) ? findsOneWidget : findsNothing,
          reason: '"$typed" and $id',
        );
      }
    }
    await search(tester, 'zz');
    expectOne(find.text('No threads found'));

    await tap(tester, find.byTooltip('Clear thread search'));
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(_row('one'));
    expectOne(_row('three'));
  });

  testWidgets('a search finds threads by their messages, shows the line and '
      'opens it in the thread', (tester) async {
    final bench = await showThreads(tester);
    await search(tester, 'retry');
    expectOne(_row('three'));
    expect(_row('old'), findsNothing);
    expectOne(find.textContaining('You: … the retry should wait …'));

    await tap(tester, _row('three'));
    expect(bench.host.calls, contains('open three'));
    final find_ = find.byKey(const Key('document find field'));
    expect(tester.widget<TextField>(find_).controller?.text, 'retry');
    expectOne(find.text('1/1'));
  });

  testWidgets(
    'a found message opens at its own place, written as in the thread',
    (tester) async {
      final bench = await showChat(
        tester,
        open: null,
        size: const Size(1200, 800),
        transcript: [
          userMessage(1, 'Open the café at noon'),
          reply(1, 'The café opens at noon'),
          userMessage(2, 'Paint the décafé sign, then the café door green'),
          reply(2, 'The café is painted'),
        ],
        threads: [threadOf('three', title: 'Write docs')],
        prepare: (host) => host.matches = {
          'cafe': const [
            BridgeThreadMatch(
              threadId: 'three',
              snippet: '… the décafé sign, then the café door …',
              fromPerson: true,
            ),
          ],
        },
      );
      await search(tester, 'cafe');
      await tap(tester, _row('three'));
      expect(bench.host.calls, contains('open three'));
      final find_ = find.byKey(const Key('document find field'));
      expect(tester.widget<TextField>(find_).controller?.text, 'café');
      expectOne(find.text('4/5'));
    },
  );

  testWidgets('a search that no host can answer says so', (tester) async {
    final bench = await showThreads(tester);
    bench.host.failures['searchThreads'] = StateError('offline');
    await search(tester, 'nothing');
    expectOne(find.text("Couldn't search thread messages"));
  });

  testWidgets('the arrow keys and Enter open a found thread, Escape clears', (
    tester,
  ) async {
    final bench = await showThreads(tester);
    await search(tester, 'acme');
    await key(tester, LogicalKeyboardKey.arrowDown);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(bench.host.calls, contains('open two'));

    await tester.tap(_field);
    await key(tester, LogicalKeyboardKey.escape);
    expect(tester.widget<TextField>(_field).controller!.text, isEmpty);
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(_row('one'));
  });

  testWidgets('an empty search field offers the recent searches, by keyboard '
      'too, and keeps them out of the saved settings', (tester) async {
    final bench = await showThreads(tester);
    await search(tester, 'login');
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(find.text('login'));
    expect('${bench.state.sidebar.value.toJson()}', isNot(contains('login')));
    await tap(tester, find.text('login'));
    expectOne(_row('one'));
    expect(_row('two'), findsNothing);

    await key(tester, LogicalKeyboardKey.escape);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(find.text('login'), findsNothing);
    expect(find.text('Clear search history'), findsNothing);
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(_row('two'));
  });

  testWidgets('a click clears the search history', (tester) async {
    await showThreads(tester);
    await search(tester, 'login');
    await key(tester, LogicalKeyboardKey.escape);
    await tap(tester, find.text('Clear search history'));
    expect(find.text('login'), findsNothing);
  });
}
