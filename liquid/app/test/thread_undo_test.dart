import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _undo = find.byKey(const Key('status undo'));

Finder _said(String text) =>
    find.descendant(of: find.byType(StatusBar), matching: find.text(text));

void main() {
  Future<ChatBench> showThreads(WidgetTester tester, {String? open}) =>
      showChat(
        tester,
        open: open,
        size: const Size(1200, 800),
        threads: [
          threadOf('one', title: 'Fix login'),
          threadOf('two', title: 'Write docs'),
          threadOf(
            'three',
            title: 'Ship it',
            placement: placementOf(pinned: true),
          ),
        ],
      );

  List<String> undone(ChatBench bench) => [
    for (final call in bench.host.calls)
      if (call.startsWith('undo ')) call,
  ];

  testWidgets('settling threads can be undone together from the notice', (
    tester,
  ) async {
    final bench = await showThreads(tester);
    await bench.choose('Fix login', ['Settle thread']);
    expectOne(_said('Settled 1 thread'));
    await bench.choose('Write docs', ['Settle thread']);
    expectOne(_said('Settled 2 threads'));

    await tap(tester, _undo);
    expect(
      undone(bench),
      unorderedEquals(['undo settle one', 'undo settle two']),
    );
    expectOne(_said('Undid settle of 2 threads'));
    expectNone(_undo);
    expectOne(find.text('Fix login'));
  });

  testWidgets('⌘Z undoes the last thread action even in a text field, until '
      'another key is pressed', (tester) async {
    final bench = await showThreads(tester);
    await bench.choose('Fix login', ['Snooze', 'In 1 hour']);
    await tap(tester, find.byKey(const Key('thread-search')));
    await bench.press(LogicalKeyboardKey.keyZ);
    expect(undone(bench), ['undo snooze one']);

    await bench.choose('Ship it', ['Unpin thread']);
    expectOne(_said('Unpinned 1 thread'));
    await tap(tester, find.byKey(const Key('thread-search')));
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await bench.press(LogicalKeyboardKey.keyZ);
    expect(undone(bench), hasLength(1));

    await tap(tester, _undo);
    expect(undone(bench).last, 'undo unpin three');
  });

  testWidgets('an undo ends after five seconds and when a newer action on the '
      'thread replaces it', (tester) async {
    final bench = await showThreads(tester);
    await bench.choose('Fix login', ['Settle thread']);
    expectOne(_undo);
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    expectNone(_undo);
    expectNone(_said('Settled 1 thread'));

    await bench.choose('Write docs', ['Settle thread']);
    await tap(tester, find.byKey(const Key('shelf-settled')));
    await bench.choose('Write docs', ['Un-settle thread']);
    expectNone(_undo);
    await bench.press(LogicalKeyboardKey.keyZ);
    expect(undone(bench), isEmpty);
  });

  testWidgets('undoing an archive brings the thread back, and a refusal says '
      'why', (tester) async {
    final bench = await showThreads(tester);
    await bench.choose('Fix login', ['Archive thread']);
    expectOne(_said('Archived 1 thread'));
    await tap(tester, _undo);
    expect(bench.host.calls, contains('archive one false'));
    expectOne(find.text('Fix login'));

    await bench.choose('Fix login', ['Settle thread']);
    bench.host.failures['undoThread'] = StateError('offline');
    await tap(tester, _undo);
    expectOne(_said('Failed to undo settle: Bad state: offline'));
  });
}
