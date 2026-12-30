import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/workspace.dart' show BridgeGrantState;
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

  testWidgets('losing a connection that had no Workspace access is temporary', (
    tester,
  ) async {
    final b = await agentsBench(tester, linked: true);
    final other = await _replace(b, forget: false);
    b.session.failHost('other', 'offline');
    final start = b.table.send('r1', 'earlier', over: other.pairing);
    await settleStarts(tester);
    final sent = b.table.starts.single;
    expect(sent.held, isFalse);
    await _cell(tester, b);
    expect(find.text('Waiting for Build server'), findsOneWidget);
    await b.agents.stopTracking(sent);
    expect(b.table.starts.single.id, start.id);
    expect(b.core.called('drop_start'), isEmpty);
  });

  testWidgets('an unreadable saved pairing keeps a late start tracked', (
    tester,
  ) async {
    final b = await agentsBench(tester, connected: false);
    final agents = RowAgents(
      b.workspace,
      b.session,
      savedHosts: () => ['build-box'],
      pairingAt: (address) async => throw StateError('unavailable'),
    );
    addTearDown(agents.dispose);
    await settleStarts(tester);
    final start = b.table.send('r1', 'earlier', over: benchPairing);
    await settleStarts(tester);
    expect(b.notice.text, contains('could not check saved pairings'));
    await agents.stopTracking(b.table.starts.single);
    expect(b.table.starts.single.id, start.id);
    expect(b.core.called('drop_start'), isEmpty);
  });

  testWidgets('a saved pairing that has yet to answer cannot be abandoned', (
    tester,
  ) async {
    final b = await agentsBench(tester, connected: false);
    final start = b.table.send('r1', 'earlier', over: benchPairing);
    final agents = RowAgents(
      b.workspace,
      b.session,
      savedHosts: () => ['build-box'],
      pairingAt: (address) async => benchPairing,
    );
    addTearDown(agents.dispose);
    await settleStarts(tester);
    final sent = b.table.starts.single;
    expect(sent.held, isFalse);
    await agents.stopTracking(sent);
    expect(b.table.starts.single.id, start.id);
    expect(b.core.called('drop_start'), isEmpty);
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

  testWidgets(
    'a Dismiss menu opened before removal cannot bypass the warning',
    (tester) async {
      tester.view
        ..devicePixelRatio = 1
        ..physicalSize = const Size(360, 780);
      addTearDown(tester.view.reset);
      final b = await _reuse(tester, linked: true);
      final start = await _cancel(tester, b);
      final calls = [...b.host.session.calls];
      await _cell(tester, b);
      await tap(tester, find.text('Canceling'));
      final other = await _replace(b, forget: true);
      await settleStarts(tester);
      await tap(tester, find.text('Dismiss'));
      expect(b.table.starts.single.id, start.id);
      await _review(tester);
      await tap(tester, find.text('Stop local tracking'));
      await _tick(tester);
      expect(b.table.starts, isEmpty);
      expect(b.host.session.calls, calls);
      expect(other.session.calls, isEmpty);
      expect(other.openedRoots, isEmpty);
      expect(find.text('Outcome unknown'), findsOneWidget);
    },
  );

  testWidgets(
    'a dismissed cancellation can be left without changing the new pairing',
    (tester) async {
      final b = await _reuse(tester, linked: true);
      await _cancel(tester, b);
      b.agents.dismiss(b.table.starts.single);
      await settleStarts(tester);
      final other = await _replace(b, forget: true);
      await _cell(tester, b);
      await _review(tester);
      await tap(tester, find.text('Stop local tracking'));
      await _tick(tester);
      expect(find.text('Outcome unknown'), findsOneWidget);
      expect(other.session.calls, isEmpty);
      expect(other.openedRoots, isEmpty);
      expect(other.startThreads, isEmpty);
      final next = b.press('r1');
      await settleStarts(tester);
      expect(b.table.workerOf('r1')!.assignment, next.id);
      expect(
        other.session.calls.where((c) => c.startsWith('send ')),
        hasLength(1),
      );
    },
  );

  testWidgets('reuse leaves the model alone until dispatch', (tester) async {
    final b = await _reuse(tester);
    final s = b.host.session;
    final sending = s.gates['send'] = Completer<void>();
    b.press('r1');
    await settleStarts(tester);
    expect(s.chosen!.model, 'sonnet');
    expect(s.sentModels.single!.model, 'opus');
    s.chosen = choiceOf('haiku');
    sending.complete();
    await settleStarts(tester);
    expect(s.chosen!.model, 'haiku');
  });

  for (final (canceled, unavailable, cancelLater) in [
    (null, false, false),
    ('r1', false, false),
    ('r2', false, false),
    ('r1', true, false),
    ('r2', true, false),
    ('r2', true, true),
  ]) {
    testWidgets(
      'reverse selection with a ${unavailable ? 'delayed' : 'late'} receipt, '
      '${canceled == null ? 'no cancellation' : 'cancel $canceled'}'
      '${cancelLater ? ' after the failed check' : ''}',
      (tester) async {
        final b = await agentsBench(tester, together: true);
        final said = <String>[];
        b.agents.announce = said.add;
        b.table.rowOf('r1');
        b.host.failures['start'] = 'answer lost';
        final refusing = b.core.holds['refuse_start'] = Completer<void>();
        b.pressTogether(['r2', 'r1']);
        final starts = b.table.starts;
        expect(starts.first.row!.row, b.table.rowOf('r2'));
        await settleStarts(tester);
        expect(b.startCalls.first, 'send r1 r2');
        if (canceled != null && !cancelLater) {
          await b.agents.cancel(b.of(canceled)!.start!);
        }
        final thread = b.host.startThreads.single;
        b.host
          ..threadList = [threadOf(thread, running: true)]
          ..session.turnList = [
            turnOf(1, prompt: b.started.single, status: .running),
          ];
        if (unavailable) b.host.session.failures['turns'] = 'host unavailable';
        refusing.complete();
        await settleStarts(tester);
        expect(b.session.notice.value?.text, isNot(contains('did not run')));
        if (cancelLater) await b.agents.cancel(b.of(canceled!)!.start!);
        await _tick(tester);
        expect(b.table.starts, isEmpty);
        for (final row in ['r1', 'r2']) {
          expect(
            b.table.workerOf(row)?.thread,
            row == canceled ? null : thread,
          );
        }
        expect(said, isNot(contains(contains('Didn’t start'))));
        expect(b.started, hasLength(1));
        expect(b.host.session.calls, isNot(contains('stop')));
      },
    );
  }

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

  for (final forget in [false, true]) {
    final lost = forget ? 'forgetting' : 'disconnecting';
    testWidgets('a pending receipt waits for its own pairing after $lost', (
      tester,
    ) async {
      final b = await _reuse(tester, match: true, linked: true);
      final s = b.host.session..sendError = 'answer lost';
      final refusing = b.core.holds['refuse_start'] = Completer<void>();
      final start = b.press('r1');
      await settleStarts(tester);
      expect(b.startCalls.last, startsWith('refuse r1'));
      s.failures['turns'] = 'host unavailable';
      refusing.complete();
      await settleStarts(tester);
      expect(s.failures, isEmpty);
      final other = await _replace(b, forget: forget);
      other.session.turnList = [workTurn(2, .running, start.id)];
      await _tick(tester);
      expect(other.openedRoots, isEmpty);
      expect(other.startThreads, isEmpty);
      expect(b.table.starts.single.id, start.id);
      expect(b.of('r1')!.stage, RowStage.waiting);
      if (forget) {
        await _cell(tester, b);
        await _review(tester);
        await tap(tester, find.text('Stop local tracking'));
        await _tick(tester);
        expect(b.table.starts, isEmpty);
        expect(find.text('Outcome unknown'), findsOneWidget);
        expect(other.session.calls, isEmpty);
        expect(other.openedRoots, isEmpty);
        expect(other.startThreads, isEmpty);
        expect(b.core.grants.single.state, BridgeGrantState.unlinked);
        return;
      }

      final again = FakeAgentHost()
        ..environment = desk
        ..pairing = benchPairing
        ..answered = (() => b.core.link(desk, liq: '/bin/liq'))
        ..threadList = [threadOf('earlier', running: true)]
        ..session.turnList = [workTurn(2, .running, start.id)];
      await b.session.addHost('build-box', again);
      await settleStarts(tester);
      expect(b.table.starts, isEmpty);
      expect(b.table.workerOf('r1')!.assignment, start.id);
      expect(again.session.calls, isEmpty);
      expect(s.calls, hasLength(1));
    });

    testWidgets('dismissed cancellation stays on its own pairing after $lost', (
      tester,
    ) async {
      final b = await _reuse(tester, linked: true);
      final start = await _cancel(tester, b);
      b.agents.dismiss(b.table.starts.single);
      await settleStarts(tester);
      final other = await _replace(b, forget: forget);
      other.session
        ..chosen = assignOf().thread!.model
        ..mode = .supervised;
      await _tick(tester);
      expect(b.table.starts, isEmpty);
      expect(other.openedRoots, isEmpty);
      expect(other.session.calls, isEmpty);
      if (forget) {
        final next = b.press('r1');
        await settleStarts(tester);
        await _tick(tester);
        expect(b.table.starts.single.id, next.id);
        expect(other.session.calls, isEmpty);
        expect(other.startThreads, isEmpty);
        b.press('r2');
        await settleStarts(tester);
        expect(b.table.workerOf('r2')!.thread, other.startThreads.single);
        expect(b.table.starts.single.id, next.id);
        return;
      }

      final again = FakeAgentHost()
        ..environment = desk
        ..pairing = benchPairing
        ..answered = (() => b.core.link(desk, liq: '/bin/liq'))
        ..threadList = [threadOf('earlier', state: .completed)];
      again.session
        ..chosen = assignOf().thread!.model
        ..mode = .supervised
        ..turnList = [workTurn(1, .aborted, start.id)];
      await b.session.addHost('build-box', again);
      await settleStarts(tester);
      expect(again.session.mode, BridgePermissions.supervised);
      expect(again.session.chosen!.model, 'opus');
    });
  }

  for (final match in [false, true]) {
    final settings = match ? 'matching' : 'changed';
    for (final queued in [false, true]) {
      testWidgets('a late ${queued ? 'queued' : 'running'} receipt wins over '
          'refusal with $settings settings', (tester) async {
        final b = await _reuse(tester, match: match);
        final said = <String>[];
        b.agents.announce = said.add;
        final s = b.host.session..sendError = 'answer lost';
        final refusing = b.core.holds['refuse_start'] = Completer<void>();
        final start = b.press('r1');
        await settleStarts(tester);
        expect(b.startCalls.last, startsWith('refuse r1'));
        s.turnList = [workTurn(2, queued ? .queued : .running, start.id)];
        refusing.complete();
        await settleStarts(tester);
        await _tick(tester);
        expect(b.table.workerOf('r1')!.assignment, start.id);
        expect(b.table.starts, isEmpty);
        expect(s.calls.where((c) => c.startsWith('send ')), hasLength(1));
        if (match) expect(s.calls, hasLength(1));
        expect(s.mode, BridgePermissions.fullAccess);
        expect(s.sentModels.last!.model, 'opus');
        expect(said, isNot(contains(contains('Didn’t start'))));
        expect(b.session.notice.value?.text, isNot(contains('did not run')));
      });
    }

    testWidgets('stop waits for a terminal turn with $settings settings', (
      tester,
    ) async {
      final b = await _reuse(tester, match: match);
      final start = await _cancel(tester, b);
      expect(b.session.notice.value?.text, isNot(contains('was stopped')));
      b.host.session.turnList = [workTurn(1, .aborted, start.id)];
      await _tick(tester);
      expect(b.table.starts, isEmpty);
    });
  }

  testWidgets('an unavailable receipt during refusal is checked again', (
    tester,
  ) async {
    final b = await _reuse(tester, match: true);
    final s = b.host.session..sendError = 'answer lost';
    final refusing = b.core.holds['refuse_start'] = Completer<void>();
    final start = b.press('r1');
    await settleStarts(tester);
    s.failures['turns'] = 'host unavailable';
    refusing.complete();
    await settleStarts(tester);
    expect(s.failures, isEmpty);
    expect(b.of('r1')!.stage, RowStage.starting);
    s.turnList = [workTurn(2, .running, start.id)];
    await _tick(tester);
    expect(b.table.workerOf('r1')!.assignment, start.id);
    expect(s.calls, hasLength(1));
  });

  testWidgets('explicit retry accepts an existing receipt without resending', (
    tester,
  ) async {
    final b = await _reuse(tester, match: true);
    final s = b.host.session..sendError = 'answer lost';
    final start = b.press('r1');
    await settleStarts(tester);
    expect(b.table.starts.single.state, BridgeStartState.refused);
    s.turnList = [workTurn(2, .running, start.id)];
    b.notice.open!();
    await settleStarts(tester);
    expect(b.table.workerOf('r1')!.assignment, start.id);
    expect(s.calls, hasLength(1));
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

  testWidgets('dismissing cancellation retains cleanup until the turn ends', (
    tester,
  ) async {
    final b = await _reuse(tester, match: true);
    b.table.cameAlong(assignOf(task: 'Check the fix'));
    final start = await _cancel(tester, b);
    final s = b.host.session;
    b.agents.dismiss(b.table.starts.single);
    await settleStarts(tester);
    expect(b.table.starts, isEmpty);
    await _tick(tester);
    expect(s.mode, BridgePermissions.fullAccess);
    s.turnList = [workTurn(1, .aborted, start.id)];
    await _tick(tester);
    expect(s.mode, BridgePermissions.fullAccess);
    expect(s.calls.where((c) => c.startsWith('send ')), hasLength(1));
  });

  testWidgets(
    'a dismissed start waits for cancellation before the next assignment',
    (tester) async {
      final b = await _reuse(tester);
      final s = b.host.session;
      final start = await _cancel(tester, b);
      b.agents.dismiss(b.table.starts.single);
      await settleStarts(tester);
      final next = b.press('r1');
      await settleStarts(tester);
      final sends = s.calls.where((c) => c.startsWith('send '));
      expect(sends, hasLength(1));
      s.turnList = [workTurn(1, .aborted, start.id)];
      await _tick(tester);
      expect(sends, hasLength(2));
      expect(b.table.workerOf('r1')!.assignment, next.id);
      expect(s.mode, BridgePermissions.fullAccess);
      expect(s.sentModels.last!.model, 'opus');
    },
  );

  testWidgets('cancellation preserves later model and access edits', (
    tester,
  ) async {
    final b = await _reuse(tester);
    final start = await _cancel(tester, b);
    final s = b.host.session;
    expect(s.mode, BridgePermissions.fullAccess);
    s.turnList = [workTurn(1, .aborted, start.id)];
    expect(s.sentModels.single!.model, 'opus');
    s.mode = .autoAcceptEdits;
    s.chosen = choiceOf('haiku');
    await _tick(tester);
    expect(b.table.starts, isEmpty);
    expect(s.chosen!.model, 'haiku');
    expect(s.mode, BridgePermissions.autoAcceptEdits);
  });
}
