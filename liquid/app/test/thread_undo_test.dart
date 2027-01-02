import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/status_bar.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _undo = find.byKey(const Key('status undo'));

Finder _said(String text) => inside(find.byType(StatusBar), find.text(text));

void main() {
  Future<ChatBench> showThreads(WidgetTester tester, {String? open}) =>
      showChat(
        tester,
        open: open,
        size: const Size(1200, 800),
        clock: () => DateTime(2026, 12, 22, 9),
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

  testWidgets('⌘Z undoes the last thread action even in a text field, until '
      'another key is pressed', (tester) async {
    final bench = await showThreads(tester);
    await bench.choose('Fix login', ['Snooze', 'In 1 hour']);
    await tap(tester, find.byKey(const Key('thread-search')));
    await bench.press(.keyZ);
    expect(undone(bench), ['undo snooze one']);

    await bench.choose('Ship it', ['Unpin thread']);
    expectOne(_said('Unpinned 1 thread'));
    await tap(tester, find.byKey(const Key('thread-search')));
    await tester.sendKeyEvent(.keyA);
    await bench.press(.keyZ);
    expect(undone(bench), hasLength(1));

    await tap(tester, _undo);
    expect(undone(bench).last, 'undo unpin three');

    await bench.choose('Write docs', ['Settle thread']);
    await tap(tester, find.byKey(const Key('shelf-settled')));
    await bench.choose('Write docs', ['Un-settle thread']);
    expectNone(_undo);

    await bench.choose('Fix login', ['Archive thread']);
    await tap(tester, _undo);
    expect(bench.host.calls, contains('archive one false'));

    await bench.choose('Fix login', ['Settle thread']);
    await bench.choose('Write docs', ['Settle thread']);
    await tap(tester, _undo);
    expect(undone(bench), containsAll(['undo settle one', 'undo settle two']));
  });

  testWidgets('undo restores a settled thread after reconnecting', (
    tester,
  ) async {
    final bench = await showThreads(tester);
    await bench.choose('Write docs', ['Settle thread']);

    bench.state.failHost(null, 'offline');
    await tester.pump();
    final live = FakeAgentHost()
      ..environment = bench.host.environment
      ..threadList = bench.host.threadList;
    await bench.state.addHost(null, live);
    await tester.pumpAndSettle();
    await bench.press(.keyZ);
    expect(live.calls, contains('undo settle two'));
    expectOne(find.text('Write docs'));
  });
}
