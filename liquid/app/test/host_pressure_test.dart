import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/host_pressure_text.dart';
import 'package:liquid/src/controls.dart' show DangerDialog;
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/session/sidebar_settings.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _mb = 1024 * 1024;

BridgePressureWarning _warning(BridgePressureKind kind, [int? since]) =>
    BridgePressureWarning(kind: kind, sinceMs: since);

BridgeHostNotices _strained(
  List<BridgePressureWarning> warnings, {
  List<BridgePressureAgent> agents = const [],
  bool byCpu = false,
  int? diskFree,
}) => BridgeHostNotices(
  pressure: BridgeHostPressure(
    warnings: warnings,
    agents: agents,
    byCpu: byCpu,
    macMemory: false,
    diskFreeBytes: diskFree,
  ),
  updates: const [],
);

const _relieved = BridgeHostNotices(updates: []);

final _row = find.byKey(const Key('host-pressure'));

void main() {
  var now = DateTime(2026, 12, 22, 14);

  setUp(() => now = DateTime(2026, 12, 22, 14));

  Future<ChatBench> show(WidgetTester tester) async {
    final bench = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
      clock: () => now,
    );
    expectNone(_row);
    return bench;
  }

  Future<void> tell(
    WidgetTester tester,
    FakeAgentHost host,
    BridgeHostNotices notices,
  ) async {
    host.noticeNews.add(notices);
    await tester.pumpAndSettle();
  }

  testWidgets('a host waiting for its disk warns, names the agents and opens '
      'their thread', (tester) async {
    final bench = await show(tester);
    await tell(
      tester,
      bench.host,
      _strained(
        [_warning(BridgePressureKind.io, 1)],
        agents: const [
          BridgePressureAgent(
            threadId: 'one',
            agent: 'Codex',
            memoryBytes: 300 * _mb,
          ),
          BridgePressureAgent(agent: 'Claude', memoryBytes: 200 * _mb),
        ],
      ),
    );
    expectOne(inside(_row, find.text('Disk I/O waits on This Mac')));
    await tap(tester, _row);
    expectOne(find.text('Some tasks are waiting for disk reads or writes.'));
    expectOne(find.text('300 MB'));
    expectOne(find.text('Claude (shared)'));

    await tap(tester, find.text('Fix login').last);
    expect(bench.host.calls, contains('open one'));
    expectNone(find.text('Dismiss notice'));

    await tell(tester, bench.host, _relieved);
    expectNone(_row);
  });

  group('an agent of a strained host', () {
    const agents = [
      BridgePressureAgent(
        threadId: 'one',
        agent: 'Codex',
        memoryBytes: 300 * _mb,
      ),
      BridgePressureAgent(
        threadId: 'gone',
        agent: 'Cursor',
        memoryBytes: 250 * _mb,
      ),
      BridgePressureAgent(agent: 'Claude', memoryBytes: 200 * _mb),
    ];
    final strained = _strained([
      _warning(BridgePressureKind.memory, 1),
    ], agents: agents);

    Future<ChatBench> open(WidgetTester tester, {bool running = false}) async {
      final bench = await showChat(
        tester,
        open: null,
        size: const Size(1200, 800),
        threads: [threadOf('one', title: 'Fix login', running: running)],
        clock: () => now,
      );
      await tell(tester, bench.host, strained);
      await tap(tester, _row);
      return bench;
    }

    testWidgets('moves its thread to another agent host, unless it runs or '
        'is not listed', (tester) async {
      await open(tester);
      expectOne(find.text('Move'));
      await tap(tester, find.text('Move'));
      expectNone(find.text('Dismiss notice'));
      expectOne(find.text('Continue on another agent host'));

      await open(tester, running: true);
      expectNone(find.text('Move'));
      expect(find.text('Force stop'), findsNWidgets(2));
    });

    testWidgets('is force stopped only after a question that names its '
        'thread', (tester) async {
      final bench = await open(tester, running: true);
      await tap(tester, find.text('Force stop').first);
      expectOne(find.text('Force stop “Fix login”?'));
      await key(tester, LogicalKeyboardKey.escape);
      expect(bench.host.calls, isNot(contains('force stop one')));

      await tap(tester, _row);
      await tap(tester, find.text('Force stop').first);
      final stopping = bench.host.gates['forceStop'] = Completer<void>();
      await tap(
        tester,
        inside(find.byType(DangerDialog), find.text('Force stop')),
      );
      expect(bench.host.calls, contains('force stop one'));
      await tap(tester, _row);
      expectOne(find.text('Force stopping...'));
      await tap(tester, find.text('Force stopping...'));
      expectNone(find.byType(DangerDialog));
      stopping.complete();
      await tester.pumpAndSettle();
      expect(find.text('Force stop'), findsNWidgets(2));
      expect(bench.host.calls.where((call) => call == 'force stop one'), [
        'force stop one',
      ]);
    });

    testWidgets('says when its process goes on, and why it could not be '
        'stopped', (tester) async {
      final bench = await open(tester);
      Future<void> stop() async {
        await tap(tester, find.text('Force stop').first);
        await tap(
          tester,
          inside(find.byType(DangerDialog), find.text('Force stop')),
        );
      }

      bench.host.forceStopped = const BridgeForceStop(
        end: BridgeForceStopEnd.shared,
        sharedWith: 1,
      );
      await stop();
      expectOne(
        find.text(
          'Turn stopped; the agent process kept running. It is shared with 1 '
          'working thread. Stop that thread to free it.',
        ),
      );
      bench.host.forceStopped = const BridgeForceStop(
        end: BridgeForceStopEnd.shuttingDown,
        sharedWith: 0,
      );
      await tap(tester, _row);
      await stop();
      expectOne(find.text('Turn stopped; the agent is still shutting down'));
      bench.host.failures['forceStop'] = 'offline';
      await tap(tester, _row);
      await stop();
      expectOne(find.text('Could not force stop the agent: offline'));
    });
  });

  testWidgets('a thread among the heaviest on a strained host is marked on '
      'its card, also once the notice is hidden', (tester) async {
    final bench = await show(tester);
    final card = find.byKey(const Key('session-one'));
    const note =
        'Using 300 MB while this machine is low on memory. Stopping it helps '
        'the rest.';
    const agents = [
      BridgePressureAgent(
        threadId: 'one',
        agent: 'Codex',
        memoryBytes: 300 * _mb,
      ),
    ];
    await tell(
      tester,
      bench.host,
      _strained([_warning(BridgePressureKind.disk, 1)], agents: agents),
    );
    expectNone(inside(card, find.byTooltip(note)));
    await tell(
      tester,
      bench.host,
      _strained([_warning(BridgePressureKind.memory, 1)], agents: agents),
    );
    expectOne(inside(card, find.byTooltip(note)));
    await tap(tester, _row);
    await tap(tester, find.text('Until it clears'));
    expectNone(_row);
    expectOne(inside(card, find.byTooltip(note)));
    await tell(tester, bench.host, _relieved);
    expectNone(inside(card, find.byTooltip(note)));
  });

  testWidgets('a notice hidden until it clears returns with the next strain', (
    tester,
  ) async {
    final bench = await show(tester);
    final low = _strained([_warning(BridgePressureKind.memory, 1)]);
    await tell(tester, bench.host, low);
    await tap(tester, _row);
    await tap(tester, find.text('Until it clears'));
    expectNone(_row);
    await tell(tester, bench.host, low);
    expectNone(_row);
    await tell(
      tester,
      bench.host,
      _strained([_warning(BridgePressureKind.memory, 2)]),
    );
    expectOne(_row);
  });

  testWidgets('a notice hidden for an hour returns by itself', (tester) async {
    final bench = await show(tester);
    await tell(
      tester,
      bench.host,
      _strained([_warning(BridgePressureKind.cpu)]),
    );
    await tap(tester, _row);
    expectNone(find.text('Until it clears'));
    await tap(tester, find.text('For 1 hour'));
    expectNone(_row);
    now = now.add(const Duration(hours: 1));
    await tester.pump(const Duration(hours: 1));
    expectOne(_row);
  });

  testWidgets('several strained hosts share one notice, and one that leaves '
      'drops out of it', (tester) async {
    final bench = await show(tester);
    final box = FakeAgentHost()
      ..environment = 'env-box'
      ..hostName = 'Build box';
    await bench.state.addHost('build-box', box);
    await tell(
      tester,
      bench.host,
      _strained([_warning(BridgePressureKind.memory, 1)]),
    );
    await tell(
      tester,
      box,
      _strained([_warning(BridgePressureKind.disk, 1)], diskFree: 900 * _mb),
    );
    expectOne(inside(_row, find.text('2 machines need attention')));
    await tap(tester, _row);
    expectOne(find.text('Build box'));
    expect(find.text('Almost out of disk space'), findsNWidgets(2));

    await bench.state.removeHost('build-box');
    await tester.pumpAndSettle();
    expectOne(inside(_row, find.text('This Mac is low on memory')));
  });

  test('hiding until tomorrow ends at nine and replaces an older choice', () {
    final warning = _warning(BridgePressureKind.disk, 5);
    final notices = _strained([warning]).pressure!;
    final hidden = hidePressure(
      const [
        (environment: 'env', kind: 'disk', since: 4, until: null),
        (environment: 'env', kind: 'cpu', since: 1, until: 1),
        (environment: 'far', kind: 'disk', since: 4, until: null),
      ],
      [
        (
          address: null,
          environment: 'env',
          name: 'This Mac',
          pressure: notices,
          warnings: [warning],
        ),
      ],
      PressureHideFor.tomorrow,
      now,
    );
    final nine = DateTime(2026, 12, 23, 9).millisecondsSinceEpoch;
    expect(hidden, [
      (environment: 'far', kind: 'disk', since: 4, until: null),
      (environment: 'env', kind: 'disk', since: 5, until: nine),
    ]);
    expect(shownWarnings('env', notices, hidden, nine - 1), isEmpty);
    expect(shownWarnings('env', notices, hidden, nine), [warning]);
    final settings = SidebarSettings(hiddenPressure: hidden);
    expect(SidebarSettings.fromJson(settings.toJson()).hiddenPressure, hidden);
  });
}
