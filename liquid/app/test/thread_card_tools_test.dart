import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Finder _tool(String id, String tooltip) => find.descendant(
  of: find.byKey(Key('session-$id')),
  matching: find.byTooltip(tooltip),
);

void main() {
  testWidgets('a thread settles, snoozes, wakes and unpins from its card', (
    tester,
  ) async {
    final now = DateTime(2026, 12, 15, 10);
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      clock: () => now,
      threads: [
        threadOf('one', title: 'Fix login'),
        threadOf(
          'two',
          title: 'Write docs',
          placement: placementOf(pinned: true),
        ),
        threadOf(
          'three',
          title: 'Which port?',
          state: BridgeThreadState.awaitingInput,
        ),
      ],
    );
    expectNone(_tool('three', 'Snooze thread'));

    await bench.hover(find.text('Fix login'));
    await tap(tester, _tool('one', 'Snooze thread'));
    await tap(tester, find.text('In 1 hour'));
    final wake = now.add(const Duration(hours: 1)).millisecondsSinceEpoch;
    expect(bench.host.calls, contains('snooze one $wake'));

    await tap(tester, find.byKey(const Key('shelf-snoozed')));
    await tap(tester, _tool('one', 'Wake thread'));
    expect(bench.host.calls, contains('unsnooze one'));

    await tap(tester, _tool('one', 'Settle thread'));
    expect(bench.host.calls, contains('settle one'));
    await tap(tester, find.byKey(const Key('shelf-settled')));
    expectNone(_tool('one', 'Snooze thread'));
    await tap(tester, _tool('one', 'Un-settle thread'));
    expect(bench.host.calls, contains('unsettle one'));

    await tap(tester, _tool('two', 'Unpin thread'));
    expect(bench.host.calls, contains('unpin two'));
  });
}
