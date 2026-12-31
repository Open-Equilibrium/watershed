import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _now = DateTime(2026, 3, 2, 12);

void main() {
  Future<ChatBench> show(
    WidgetTester tester,
    List<BridgeThreadSummary> threads,
  ) => showChat(
    tester,
    open: null,
    size: const Size(1200, 800),
    clock: () => _now,
    threads: threads,
  );

  Finder inCard(String id, Finder finder) =>
      inside(find.byKey(Key('session-$id')), finder);

  testWidgets('threads of a lost agent host stay listed and those at work say '
      'whether it is tried again', (tester) async {
    final bench = await show(tester, [
      threadOf('busy', title: 'Build the page', state: .working, running: true),
      threadOf('asks', title: 'Fix login', state: .pendingApproval),
      threadOf('idle', title: 'Plan the week'),
    ]);
    bench.state.onHostLost = (_) => true;
    bench.state.failHost(null, 'offline');
    await tester.pumpAndSettle();
    expectOne(inCard('busy', find.text('Reconnecting')));
    expectOne(inCard('asks', find.text('Pending Approval')));
    expectOne(find.text('Plan the week'));
    expect(inCard('idle', find.text('Reconnecting')), findsNothing);

    bench.state.onHostLost = (_) => false;
    bench.state.failHost(null, 'refused');
    await tester.pumpAndSettle();
    expectOne(inCard('busy', find.text('Offline')));

    await bench.state.removeHost(null);
    await tester.pumpAndSettle();
    expect(find.text('Plan the week'), findsNothing);
  });
}
