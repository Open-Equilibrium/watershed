import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Finder _card(String id) => find.byKey(Key('session-$id'));

void main() {
  late FakeAgentHost box;

  Future<ChatBench> showThreads(
    WidgetTester tester, {
    ChatSettings settings = const ChatSettings(),
  }) async {
    final bench = await showChat(
      tester,
      chat: ChatSettingsController(settings),
      open: null,
      size: const Size(1200, 900),
      clock: () => DateTime(2026, 12, 22, 9),
      threads: [
        for (final (index, id) in ['one', 'two', 'three'].indexed)
          threadOf(
            id,
            title: 'Thread $id',
            placement: placementOf(createdMs: 9000 - index),
          ),
      ],
    );
    box = FakeAgentHost()
      ..environment = 'env-box'
      ..hostName = 'Build box'
      ..threadList = [
        threadOf(
          'far',
          title: 'Thread far',
          placement: placementOf(createdMs: 1000),
        ),
      ];
    await bench.state.addHost('build-box', box);
    await tester.pumpAndSettle();
    return bench;
  }

  Future<void> clickWith(
    WidgetTester tester,
    LogicalKeyboardKey key,
    String id,
  ) async {
    await tester.sendKeyDownEvent(key);
    await tap(tester, _card(id));
    await tester.sendKeyUpEvent(key);
    await tester.pumpAndSettle();
  }

  const command = LogicalKeyboardKey.metaLeft;
  const shift = LogicalKeyboardKey.shiftLeft;

  testWidgets('Select and Shift-click select threads, which settle together, '
      'each on its own host', (tester) async {
    final bench = await showThreads(tester);
    await bench.choose('Thread one', ['Select']);
    await clickWith(tester, shift, 'three');
    await clickWith(tester, command, 'two');
    await clickWith(tester, command, 'far');
    expect(bench.host.calls, isNot(contains(startsWith('open '))));

    await bench.choose('Thread one', ['Settle (3)']);
    expect(bench.host.calls, containsAll(['settle one', 'settle three']));
    expect(bench.host.calls, isNot(contains('settle two')));
    expect(box.calls, contains('settle far'));
    expectOne(find.text('Settled 3 threads'));

    await tap(tester, find.byKey(const Key('status undo')));
    expect(box.calls, contains('undo settle far'));
  });

  testWidgets('Shift-click selects from the open thread, and ⌘-click selects '
      'only while a selection exists', (tester) async {
    final bench = await showThreads(tester);
    await clickWith(tester, command, 'one');
    expect(bench.host.calls, contains('open one'));

    await clickWith(tester, shift, 'three');
    expect(bench.host.calls, isNot(contains('open three')));
    await bench.openMenu('Thread two');
    expectOne(find.text('Settle (3)'));
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();

    for (final id in ['one', 'two', 'three']) {
      await clickWith(tester, command, id);
    }
    await clickWith(tester, command, 'two');
    expect(bench.host.calls, contains('open two'));
  });

  testWidgets('a failed bulk action names the threads and hosts it missed and '
      'keeps them selected', (tester) async {
    final bench = await showThreads(tester);
    await clickWith(tester, shift, 'one');
    await clickWith(tester, command, 'far');
    box.failures['snoozeThread'] = StateError('offline');
    await bench.choose('Thread one', ['Snooze (2)', 'In 1 hour']);
    expect(bench.host.calls, contains(startsWith('snooze one ')));
    expectOne(
      find.text(
        'Failed to snooze 1 thread. '
        '“Thread far” on Build box: Bad state: offline',
      ),
    );
    await clickWith(tester, command, 'two');
    await bench.openMenu('Thread two');
    expectOne(find.text('Settle (2)'));
  });

  testWidgets('deleting several threads asks first, and a plain click ends '
      'the selection', (tester) async {
    final bench = await showThreads(tester);
    await clickWith(tester, shift, 'one');
    await clickWith(tester, command, 'two');
    await bench.choose('Thread one', ['Delete (2)']);
    expectOne(find.text('Delete 2 threads?'));
    await tap(tester, find.widgetWithText(DangerButton, 'Delete'));
    expect(
      bench.host.calls,
      containsAll(['delete one worktree=false', 'delete two worktree=false']),
    );

    await clickWith(tester, shift, 'three');
    await clickWith(tester, command, 'far');
    await tap(tester, _card('three'));
    expect(bench.host.calls, contains('open three'));
    await bench.openMenu('Thread far');
    expectOne(find.text('Settle thread'));
  });

  testWidgets('with the delete confirmation off, several threads are deleted '
      'at once', (tester) async {
    final bench = await showThreads(
      tester,
      settings: const ChatSettings(confirmDelete: false),
    );
    await clickWith(tester, shift, 'one');
    await clickWith(tester, command, 'two');
    await bench.choose('Thread one', ['Delete (2)']);
    expect(
      bench.host.calls,
      containsAll(['delete one worktree=false', 'delete two worktree=false']),
    );
  });
}
