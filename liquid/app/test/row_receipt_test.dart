import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/theme/theme.dart';
import 'package:liquid/src/workspace/agent_cell.dart';
import 'package:liquid/src/workspace/row_agents.dart';

import 'agents_bench.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'row_agents_kit.dart';

Future<AgentsBench> _reuse(
  WidgetTester tester, {
  bool match = false,
  bool linked = false,
}) async {
  final b = await agentsBench(tester, linked: linked);
  b.table.accept('r1', 'earlier', over: linked ? benchPairing : null);
  b.host.threadList = [threadOf('earlier', state: .completed)];
  b.host.session
    ..mode = .fullAccess
    ..chosen = match ? assignOf().thread!.model : choiceOf('sonnet');
  return b;
}

Future<void> _tick(WidgetTester tester) async {
  await tester.pump(RowAgents.again);
  await tester.pumpAndSettle();
}

Future<BridgeStart> _cancel(WidgetTester tester, AgentsBench b) async {
  final s = b.host.session;
  final sending = s.gates['send'] = Completer<void>();
  final start = b.press('r1');
  await settleStarts(tester);
  await b.agents.cancel(start);
  s.turnList = [workTurn(1, .running, start.id)];
  sending.complete();
  await settleStarts(tester);
  expect(s.calls, contains('stop'));
  expect(b.table.starts.single.state, BridgeStartState.canceled);
  return start;
}

Future<FakeAgentHost> _replace(AgentsBench b, {required bool forget}) async {
  if (forget) {
    b.core.forgets = () => b.core.unlink(desk);
    await b.session.removeHost('build-box');
  } else {
    b.session.failHost('build-box', 'offline');
  }
  final other = FakeAgentHost()
    ..environment = desk
    ..pairing = 'another pairing'
    ..threadList = [threadOf('earlier', state: .completed)];
  other.answered = () =>
      other.access = b.core.link(desk, over: other.pairing) ? .ready : .refused;
  await b.session.addHost('other', other);
  return other;
}

Future<void> _cell(WidgetTester tester, AgentsBench b) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: liquidTheme(.light),
      home: Scaffold(
        body: AgentCell(
          state: b.workspace,
          table: b.table.table,
          row: b.table.rowOf('r1'),
          title: 'Ticket r1',
          worker: b.table.workerOf('r1'),
          fields: const [],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _review(WidgetTester tester) async {
  await tap(tester, find.text('Pairing removed'));
  expect(find.text('Cancel start'), findsNothing);
  expect(find.text('Dismiss'), findsNothing);
  expect(find.text('Try again'), findsNothing);
  await tap(tester, find.text('Stop local tracking…'));
  expect(
    find.textContaining('The job may still be running on Build server.'),
    findsOneWidget,
  );
  expect(
    find.textContaining('It won’t cancel the job or send it again.'),
    findsOneWidget,
  );
}

void main() {
  for (final lateLookup in [false, true]) {
    testWidgets('forget during first connection (late lookup: $lateLookup)', (
      tester,
    ) async {
      final b = await agentsBench(tester, connected: false);
      const address = 'build-box';
      final saved = [address];
      b.host.pairing = benchPairing;
      final gate = b.host.gates['environmentId'] = Completer<void>();
      final connecting = b.session.addHost(
        address,
        b.host,
        wanted: () => saved.contains(address),
      );
      final lookup = Completer<String?>();
      final agents = RowAgents(
        b.workspace,
        b.session,
        savedHosts: () => saved,
        pairingAt: (_) => lookup.future,
      );
      addTearDown(agents.dispose);
      b.table.send('r1', 'earlier', over: benchPairing);
      if (!lateLookup) lookup.complete(benchPairing);
      await settleStarts(tester);
      RowWork work() => agents.of(b.table.table, b.table.rowOf('r1'), null)!;
      expect(b.session.hostAddresses, isNot(contains(address)));
      expect(work().pairingRemoved, isFalse);
      saved.clear();
      await b.session.removeHost(address);
      await settleStarts(tester);
      expect(work().pairingRemoved, isTrue);
      if (lateLookup) lookup.complete(benchPairing);
      gate.complete();
      await connecting;
      await settleStarts(tester);
      expect(work().pairingRemoved, isTrue);
      await agents.stopTracking(work().start!);
      expect(b.table.starts, isEmpty);
      expect(b.host.session.calls, isEmpty);
    });
  }

  for (final (timing, unreadable) in [
    ('before', false),
    ('after', false),
    ('before', true),
    ('after', true),
  ]) {
    testWidgets(
      'old lookup ends $timing offline re-pair (read error: $unreadable)',
      (tester) async {
        final b = await agentsBench(tester, connected: false);
        const address = 'build-box';
        final saved = [address];
        final original = Completer<String?>();
        var reads = 0;
        final agents = RowAgents(
          b.workspace,
          b.session,
          savedHosts: () => saved,
          pairingAt: (_) async {
            if (++reads == 1) return original.future;
            if (unreadable) throw StateError('unavailable');
            return 'replacement';
          },
        );
        addTearDown(agents.dispose);
        b.table.send('r1', 'earlier', over: benchPairing);
        await settleStarts(tester);
        RowWork work() => agents.of(b.table.table, b.table.rowOf('r1'), null)!;
        expect(reads, 1);
        saved.clear();
        await b.session.removeHost(address);
        await settleStarts(tester);
        expect(work().pairingRemoved, isTrue);
        if (timing == 'before') {
          original.complete(benchPairing);
          await settleStarts(tester);
        }
        saved.add(address);
        b.session.failHost(address, 'offline');
        await settleStarts(tester);
        expect(work().pairingRemoved, !unreadable);
        if (timing == 'after') original.complete(benchPairing);
        await settleStarts(tester);
        b.session.failHost(address, 'still offline');
        await settleStarts(tester);
        expect(reads, 2);
        expect(work().pairingRemoved, !unreadable);
        expect(b.table.starts, hasLength(1));
        if (unreadable) {
          expect(b.notice.text, contains('could not check saved pairings'));
        }
        await agents.stopTracking(work().start!);
        expect(b.table.starts, hasLength(unreadable ? 1 : 0));
        expect(b.host.session.calls, isEmpty);
      },
    );
  }

  testWidgets('reopening identifies removal with another saved host offline', (
    tester,
  ) async {
    final b = await agentsBench(tester, linked: true);
    b.session.failHost('build-box', 'offline');
    b.table.send('r1', 'earlier', over: benchPairing);
    await settleStarts(tester);
    b.core.forgets = () => b.core.unlink(desk);
    await b.session.removeHost('build-box');
    await settleStarts(tester);
    final agents = RowAgents(
      b.workspace,
      b.session,
      savedHosts: () => ['other'],
      pairingAt: (address) async => 'other pairing',
    );
    addTearDown(agents.dispose);
    await settleStarts(tester);
    final work = agents.of(b.table.table, b.table.rowOf('r1'), null)!;
    expect(work.pairingRemoved, isTrue);
    await agents.stopTracking(work.start!);
    expect(b.table.starts, isEmpty);
    expect(b.host.session.calls, isEmpty);
  });

  testWidgets(
    'cleanup of a dismissed assignment frees only its waiting replacement',
    (tester) async {
      final b = await _reuse(tester, linked: true);
      await _cancel(tester, b);
      b.agents.dismiss(b.table.starts.single);
      await settleStarts(tester);
      final next = b.press('r1');
      await settleStarts(tester);
      final calls = [...b.host.session.calls];
      final other = await _replace(b, forget: true);
      await _cell(tester, b);
      final old = b.of('r1')!.start!;
      expect(old.id, isNot(next.id));
      await _review(tester);
      expect(b.table.starts.single.id, next.id);
      expect(other.session.calls, isEmpty);
      final sending = other.session.gates['send'] = Completer<void>();
      await tap(tester, find.text('Stop local tracking'));
      await settleStarts(tester);
      expect(b.table.starts.single.id, next.id);
      expect(b.table.starts.single.state, BridgeStartState.sending);
      await b.agents.stopTracking(old);
      expect(b.table.starts.single.id, next.id);
      sending.complete();
      await _tick(tester);
      expect(b.table.workerOf('r1')!.assignment, next.id);
      expect(
        other.session.calls.where((c) => c.startsWith('send ')),
        hasLength(1),
      );
      expect(b.host.session.calls, calls);
    },
  );

  testWidgets('only permanent removal offers a warned local stop', (
    tester,
  ) async {
    final b = await agentsBench(tester, linked: true);
    b.session.failHost('build-box', 'offline');
    final start = b.table.send('r1', 'earlier', over: benchPairing);
    await settleStarts(tester);
    await _cell(tester, b);
    await tap(tester, find.text('Waiting for Build server'));
    expect(find.text('Cancel start'), findsOneWidget);
    expect(find.text('Stop local tracking…'), findsNothing);
    await tester.sendKeyEvent(.escape);
    await tester.pumpAndSettle();

    b.core.forgets = () => b.core.unlink(desk);
    await b.session.removeHost('build-box');
    await settleStarts(tester);
    b.agents.dismiss(start);
    await settleStarts(tester);
    expect(b.table.starts.single.state, BridgeStartState.sending);
    for (final key in [LogicalKeyboardKey.escape, LogicalKeyboardKey.enter]) {
      await _review(tester);
      expect(find.text('Stop local tracking for “Ticket r1”?'), findsOneWidget);
      await tester.sendKeyEvent(key);
      await tester.pumpAndSettle();
      expect(find.text('Keep tracking'), findsNothing);
      expect(b.table.starts.single.id, start.id);
    }
    await _review(tester);
    await tap(tester, find.text('Keep tracking'));
    expect(b.table.starts.single.id, start.id);
    await _review(tester);
    await tap(tester, find.text('Stop local tracking'));
    await _tick(tester);
    expect(b.table.starts, isEmpty);
    expect(b.table.workerOf('r1'), isNull);
    expect(find.text('Outcome unknown'), findsOneWidget);
    expect(
      b.notice.text,
      'Local tracking stopped for “Ticket r1”. The job’s outcome is unknown.',
    );
    expect(b.host.session.calls, isEmpty);
    expect(b.core.grants, isEmpty);
    expect(b.of('r1')!.busy, isFalse);
  });

  testWidgets(
    'a failed save keeps the job and a stale question cannot drop its replacement',
    (tester) async {
      final b = await agentsBench(tester, linked: true);
      b.session.failHost('build-box', 'offline');
      final start = b.table.send('r1', 'earlier', over: benchPairing);
      await settleStarts(tester);
      b.core.forgets = () => b.core.unlink(desk);
      await b.session.removeHost('build-box');
      await _cell(tester, b);
      await _review(tester);
      b.core.failures['drop_start'] = 'disk full';
      await tap(tester, find.text('Stop local tracking'));
      expect(b.notice.text, contains('disk full'));
      expect(b.table.starts.single.id, start.id);
      b.core.failures.remove('drop_start');
      await _review(tester);
      await b.core.bridge.dropStart(start: start.id);
      final next = b.table.send('r1', 'next', over: benchPairing);
      await settleStarts(tester);
      await tap(tester, find.text('Stop local tracking'));
      expect(b.table.starts.single.id, next.id);
      expect(find.text('Pairing removed'), findsOneWidget);
      expect(b.notice.text, isNot(contains('Local tracking stopped')));
    },
  );

  testWidgets('an unanswered send cannot move to a new pairing', (
    tester,
  ) async {
    final b = await agentsBench(tester, linked: true);
    b.session.failHost('build-box', 'offline');
    final start = b.table.send('r1', 'earlier', over: benchPairing);
    await settleStarts(tester);
    expect(b.table.starts.single.state, BridgeStartState.sending);
    final other = await _replace(b, forget: true);
    await _tick(tester);
    expect(other.openedRoots, isEmpty);
    expect(other.startThreads, isEmpty);
    expect(b.table.starts.single.id, start.id);
    expect(b.of('r1')!.stage, RowStage.waiting);
  });

  testWidgets('a retry during the final receipt check sends exactly once', (
    tester,
  ) async {
    final b = await _reuse(tester);
    final s = b.host.session..sendError = 'refused';
    final refusing = b.core.holds['refuse_start'] = Completer<void>();
    final start = b.press('r1');
    await settleStarts(tester);
    final checking = s.gates['turns'] = Completer<void>();
    refusing.complete();
    await settleStarts(tester);
    expect(s.gates, isEmpty);
    s.sendError = null;
    b.agents.retry(b.table.starts.single);
    await settleStarts(tester);
    expect(s.sentModels, hasLength(1));
    checking.complete();
    await settleStarts(tester);
    final sends = s.calls.where((c) => c.startsWith('send '));
    await _tick(tester);
    expect(sends, hasLength(2));
    expect(b.table.workerOf('r1')!.assignment, start.id);
    expect(b.session.notice.value?.text, isNot(contains('did not run')));
  });

  for (final dismiss in [false, true]) {
    testWidgets('a later restriction survives without sending after '
        '${dismiss ? 'dismissal' : 'refusal'}', (tester) async {
      final b = await _reuse(tester, match: true);
      b.table.cameAlong(assignOf(task: 'Check the fix'));
      final s = b.host.session..sendError = 'refused';
      final refusing = b.core.holds['refuse_start'] = Completer<void>();
      b.press('r1');
      await settleStarts(tester);
      expect(b.startCalls.last, startsWith('refuse r1'));
      expect(s.mode, BridgePermissions.fullAccess);
      s.mode = .supervised;
      refusing.complete();
      await settleStarts(tester);
      expect(s.failures, isEmpty);
      expect(b.table.starts.single.state, BridgeStartState.refused);
      expect(b.of('r1')!.stage, RowStage.refused);
      if (dismiss) {
        b.agents.dismiss(b.table.starts.single);
        await settleStarts(tester);
      }
      await _tick(tester);
      await _tick(tester);
      expect(s.calls.where((c) => c.startsWith('send ')), hasLength(1));
      expect(s.mode, BridgePermissions.supervised);
      expect(b.table.starts, dismiss ? isEmpty : hasLength(1));
    });
  }

  testWidgets('a model chosen while a canceled send is open survives its '
      'cleanup', (tester) async {
    final b = await _reuse(tester);
    final s = b.host.session;
    final sending = s.gates['send'] = Completer<void>();
    final start = b.press('r1');
    await settleStarts(tester);
    await b.agents.cancel(start);
    s
      ..turnList = [workTurn(1, .running, start.id)]
      ..chosen = choiceOf('haiku');
    sending.complete();
    await settleStarts(tester);
    expect(s.chosen!.model, 'haiku');
    s.turnList = [workTurn(1, .aborted, start.id)];
    await _tick(tester);
    expect(b.table.starts, isEmpty);
    expect(s.chosen!.model, 'haiku');
  });

  testWidgets('canceling the first row after a failed check hands its receipt '
      'to the other', (tester) async {
    final b = await agentsBench(tester, together: true);
    b.host.failures['start'] = 'answer lost';
    final refusing = b.core.holds['refuse_start'] = Completer<void>();
    b.pressTogether(['r2', 'r1']);
    await settleStarts(tester);
    final thread = b.host.startThreads.single;
    b.host
      ..threadList = [threadOf(thread, running: true)]
      ..session.turnList = [
        turnOf(1, prompt: b.started.single, status: .running),
      ]
      ..session.failures['turns'] = 'host unavailable';
    refusing.complete();
    await settleStarts(tester);
    await b.agents.cancel(b.of('r2')!.start!);
    await _tick(tester);
    expect(b.table.starts, isEmpty);
    expect(b.table.workerOf('r1')!.thread, thread);
  });

  testWidgets('an unavailable receipt is checked again and a late one wins '
      'over refusal', (tester) async {
    final b = await _reuse(tester, match: true);
    final s = b.host.session..sendError = 'answer lost';
    final refusing = b.core.holds['refuse_start'] = Completer<void>();
    final start = b.press('r1');
    await settleStarts(tester);
    s.failures['turns'] = 'host unavailable';
    refusing.complete();
    await settleStarts(tester);
    expect(b.of('r1')!.stage, RowStage.starting);
    s.turnList = [workTurn(2, .running, start.id)];
    await _tick(tester);
    expect(b.table.workerOf('r1')!.assignment, start.id);
  });
}
