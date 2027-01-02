import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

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
    transcript: [chatItem(item(1, .userMessage), 1, 'the retry should wait')],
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
    await key(tester, .escape);
    expectOne(_row('one'));
    expectOne(_row('three'));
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

  testWidgets('an empty search field offers the recent searches, by keyboard '
      'too, and keeps them out of the saved settings', (tester) async {
    final bench = await showThreads(tester);
    await search(tester, 'login');
    await key(tester, .escape);
    expectOne(find.text('login'));
    expect('${bench.state.sidebar.value.toJson()}', isNot(contains('login')));
    await tap(tester, find.text('login'));
    expectOne(_row('one'));
    expect(_row('two'), findsNothing);

    await pressKeys(tester, [.escape, .arrowDown, .arrowDown]);
    await pressDone(tester);
    expect(find.text('login'), findsNothing);
    expect(find.text('Clear search history'), findsNothing);
    await key(tester, .escape);
    expectOne(_row('two'));
  });

  testWidgets('a click clears the search history', (tester) async {
    await showThreads(tester);
    await search(tester, 'login');
    await key(tester, .escape);
    await tap(tester, find.text('Clear search history'));
    expect(find.text('login'), findsNothing);
  });

  testWidgets('a failed host is reported alongside partial search results', (
    tester,
  ) async {
    final bench = await showThreads(tester);
    final box = FakeAgentHost()..environment = 'box';
    await bench.state.addHost('box', box);
    await tester.pumpAndSettle();
    bench.host.failures['searchThreads'] = StateError('offline');
    await search(tester, 'missing');
    expectNone(find.text('No threads found'));
    expectOne(find.text('Not every host could be searched'));
    bench.host.failures.clear();
    box.failures['searchThreads'] = StateError('offline');
    await search(tester, 'retry');
    expectOne(_row('three'));
    expectOne(find.text('Not every host could be searched'));
  });

  testWidgets('reconnecting retries a search started offline', (tester) async {
    final bench = await showThreads(tester);
    bench.state.failHost(null, 'offline');
    await tester.pump();
    await search(tester, 'retry');
    expectNone(find.text('No threads found'));
    await bench.state.addHost(
      null,
      FakeAgentHost()
        ..environment = bench.host.environment
        ..threadList = bench.host.threadList
        ..matches = bench.host.matches,
    );
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expectOne(_row('three'));
  });
}
