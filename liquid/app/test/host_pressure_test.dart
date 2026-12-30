import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/host_pressure_text.dart';
import 'package:liquid/src/rust/api/host_notices.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/sidebar_settings.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

const _mb = 1024 * 1024;

PressureWarning _warning(PressureKind kind, [int? since]) =>
    PressureWarning(kind: kind, sinceMs: since);

BridgeHostNotices _strained(
  List<PressureWarning> warnings, {
  List<BridgePressureAgent> agents = const [],
  int? diskFree,
}) => BridgeHostNotices(
  pressure: BridgeHostPressure(
    warnings: warnings,
    agents: agents,
    byCpu: false,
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
        [_warning(.io, 1)],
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
    expectTexts(['Some tasks are waiting for disk reads or writes.', '300 MB']);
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
    final strained = _strained([_warning(.memory, 1)], agents: agents);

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
      expectTexts(['Continue on another agent host'], none: ['Dismiss notice']);

      final bench = await open(tester, running: true);
      expectNone(find.text('Move'));
      expect(find.text('Force stop'), findsNWidgets(2));
      await tap(tester, find.text('Force stop').first);
      await key(tester, .escape);
      expect(bench.host.calls, isNot(contains('force stop one')));
    });
  });

  test('hiding until tomorrow ends at nine and replaces an older choice', () {
    final warning = _warning(.disk, 5);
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
      .tomorrow,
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
