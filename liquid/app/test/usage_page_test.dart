import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/agent/fill_bar.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';

BridgeUsageModel modelOf(
  String model, {
  required double cost,
  required int tokens,
  bool unpriced = false,
}) => BridgeUsageModel(
  model: model,
  costUsd: cost,
  totalTokens: tokens,
  unpriced: unpriced,
  records: 1,
  unpricedRecords: unpriced ? 1 : 0,
  split: noSplit,
);

BridgeUsageProvider providerOf(
  String provider, {
  required double cost,
  required int tokens,
  int sessions = 1,
  List<BridgeUsageModel> models = const [],
}) => BridgeUsageProvider(
  provider: provider,
  costUsd: cost,
  totalTokens: tokens,
  models: models,
  sessions: sessions,
);

final _twoProviders = usageReportOf(
  cost: 2,
  tokens: 142,
  sessions: 5,
  records: 7,
  unpricedRecords: 2,
  cacheSavings: 0.25,
  split: const BridgeTokenSplit(
    uncached: 10,
    cached: 20,
    cacheCreation: 5,
    output: 107,
  ),
  providers: [
    providerOf(
      'codex',
      cost: 0,
      tokens: 7,
      models: [modelOf('gpt', cost: 0, tokens: 7, unpriced: true)],
    ),
    providerOf(
      'claude',
      cost: 2,
      tokens: 135,
      sessions: 4,
      models: [modelOf('opus', cost: 2, tokens: 135)],
    ),
  ],
  points: const [
    BridgeUsagePoint(
      at: '2026-12-07',
      provider: 'claude',
      costUsd: 1.5,
      totalTokens: 100,
    ),
    BridgeUsagePoint(
      at: '2026-12-08',
      provider: 'claude',
      costUsd: 0.5,
      totalTokens: 35,
    ),
  ],
);

void main() {
  Future<FakeAgentHost> pumpPage(
    WidgetTester tester, {
    BridgeUsageReport? report,
    List<BridgeProviderLimits> limits = const [],
    Map<String, Object> failures = const {},
  }) async {
    final host = FakeAgentHost()..limitsList = limits;
    host.failures.addAll(failures);
    if (report != null) host.usageReport = report;
    final state = SessionState(host);
    addTearDown(state.dispose);
    await pumpApp(
      tester,
      Scaffold(
        body: UsagePage(state: state, onClose: () {}),
      ),
      size: const Size(1000, 1400),
    );
    return host;
  }

  testWidgets('Usage opens on Limits, as T3 does, with each provider\'s '
      'windows, what is left and when they reset; Refresh limits asks again', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      limits: const [
        BridgeProviderLimits(
          provider: 'Claude',
          limits: BridgeUsageLimits(
            windows: [
              BridgeUsageWindow(
                label: '5-hour',
                remainingPercent: 60,
                resetsAtMs: null,
                pace: BridgePace.under,
                windowLeftPercent: 40,
              ),
            ],
          ),
        ),
        BridgeProviderLimits(
          provider: 'Cursor',
          limits: BridgeUsageLimits(
            notice: 'This account has no subscription limits.',
            windows: [],
          ),
        ),
      ],
    );
    expect(host.calls, ['limits false']);
    expectOne(find.text('Claude'));
    expectOne(find.text('5-hour'));
    expectOne(find.text('60% left'));
    expectOne(find.text('This account has no subscription limits.'));
    expectNone(find.text('30 days'));
    await tap(tester, find.byTooltip('Refresh limits'));
    expect(host.calls.last, 'limits true');
  });

  testWidgets('a window names its reset while it lies ahead, and not once it '
      'has passed', (tester) async {
    BridgeUsageWindow window(String label, int resetsAtMs) => BridgeUsageWindow(
      label: label,
      remainingPercent: 60,
      resetsAtMs: resetsAtMs,
    );
    final now = DateTime.now().millisecondsSinceEpoch;
    await pumpPage(
      tester,
      limits: [
        BridgeProviderLimits(
          provider: 'Claude',
          limits: BridgeUsageLimits(
            windows: [
              window('5-hour', now - 60000),
              window('Weekly', now + 90 * 60000),
            ],
          ),
        ),
      ],
    );
    expectOne(find.textContaining('resets in 1h'));
    expectNone(find.textContaining('resets in -'));
  });

  testWidgets('a window puts its label, bar and what is left on one row, as '
      'T3 does', (tester) async {
    await pumpPage(
      tester,
      limits: const [
        BridgeProviderLimits(
          provider: 'Claude',
          limits: BridgeUsageLimits(
            windows: [BridgeUsageWindow(label: '5-hour', remainingPercent: 60)],
          ),
        ),
      ],
    );
    final row = tester.getCenter(find.text('5-hour')).dy;
    expect(tester.getCenter(find.byType(FillBar)).dy, closeTo(row, 1));
    expect(tester.getCenter(find.text('60% left')).dy, closeTo(row, 1));
  });

  testWidgets('a failed limits read says why it failed', (tester) async {
    await pumpPage(
      tester,
      failures: {'usageLimits': StateError('the agent host did not answer')},
    );
    expectOne(find.textContaining('Could not read limits.'));
    expectOne(find.textContaining('the agent host did not answer'));
  });

  testWidgets('each provider shows its own reason under its name', (
    tester,
  ) async {
    await pumpPage(
      tester,
      limits: const [
        BridgeProviderLimits(
          provider: 'Claude',
          limits: BridgeUsageLimits(
            notice: 'Claude Code could not read its limits.',
            windows: [],
          ),
        ),
        BridgeProviderLimits(
          provider: 'Codex',
          limits: BridgeUsageLimits(
            windows: [BridgeUsageWindow(label: 'Weekly', remainingPercent: 80)],
          ),
        ),
        BridgeProviderLimits(
          provider: 'Antigravity',
          limits: BridgeUsageLimits(
            notice: "Allow usage access to show this agent's limits.",
            windows: [],
          ),
        ),
      ],
    );
    final claude = tester.getTopLeft(find.text('Claude')).dy;
    final codex = tester.getTopLeft(find.text('Codex')).dy;
    final antigravity = tester.getTopLeft(find.text('Antigravity')).dy;
    expect(
      tester.getTopLeft(find.text('Claude Code could not read its limits.')).dy,
      allOf(greaterThan(claude), lessThan(codex)),
    );
    expect(
      tester
          .getTopLeft(
            find.text("Allow usage access to show this agent's limits."),
          )
          .dy,
      greaterThan(antigravity),
    );
  });

  testWidgets('a host whose providers report no limits says so', (
    tester,
  ) async {
    await pumpPage(tester);
    expectOne(
      find.text('No provider on this agent host reports subscription limits.'),
    );
  });

  testWidgets(
    'Cost ranks each provider with T3\'s colours and sub-line, the daily '
    'chart, totals and the model breakdown, and asks again per window',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final host = await pumpPage(tester, report: _twoProviders);
      await tap(tester, find.text('Cost'));
      expect(host.calls.last, 'usage 30');
      expect(
        tester.getTopLeft(find.text('Claude Code')).dy,
        lessThan(tester.getTopLeft(find.text('Codex')).dy),
      );
      expectOne(find.text('5 sessions · API estimate'));
      expectOne(find.byTooltip('API estimate excludes 2 unpriced records.'));
      expectOne(find.text('Daily cost'));
      expectOne(find.bySemanticsLabel(RegExp('^Daily cost by provider')));
      expectOne(find.text('100% of cost · 135 tokens'));
      for (final label in [
        'Processed tokens',
        'Cached input',
        'Uncached input',
        'Output',
        'Cache savings',
      ]) {
        expectOne(find.text(label));
      }
      expect(find.text('Unpriced'), findsNWidgets(2));
      await tap(tester, find.text('7 days'));
      expect(host.calls.last, 'usage 7');
      await tap(tester, find.text('Tokens').first);
      expectOne(find.text('Daily processed tokens'));
      await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
      await tester.pumpAndSettle();
      expectOne(find.text('Daily cost'));
      semantics.dispose();
    },
  );

  testWidgets('a window without usage says so, and a failed read says why', (
    tester,
  ) async {
    final host = await pumpPage(tester);
    await tap(tester, find.text('Cost'));
    expectOne(find.text('No activity in this window.'));
    host.failures['usage'] = StateError('the transcripts are locked');
    await tap(tester, find.text('90 days'));
    expect(host.calls.last, 'usage 90');
    expectOne(find.textContaining('Could not read usage.'));
  });

  testWidgets('the chart spans every day of the window, idle days at zero', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    String day(int ago) =>
        DateFormat('yyyy-MM-dd')
            .format(DateTime.now().subtract(Duration(days: ago)));
    await pumpPage(
      tester,
      report: usageReportOf(
        cost: 2,
        tokens: 10,
        providers: [providerOf('claude', cost: 2, tokens: 10)],
        points: [
          BridgeUsagePoint(
            at: day(6),
            provider: 'claude',
            costUsd: 1,
            totalTokens: 5,
          ),
          BridgeUsagePoint(
            at: day(0),
            provider: 'claude',
            costUsd: 1,
            totalTokens: 5,
          ),
        ],
      ),
    );
    await tap(tester, find.text('Cost'));
    await tap(tester, find.text('7 days'));
    final label = tester
        .getSemantics(find.bySemanticsLabel(RegExp('^Daily cost by provider')))
        .label;
    expect(';'.allMatches(label).length, 6, reason: label);
    expect(label, contains(r'Claude Code $0.00'));
    semantics.dispose();
  });

  testWidgets('Past 24h charts every clock hour the window touches', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final oldest = DateTime.now().toUtc().subtract(const Duration(hours: 24));
    await pumpPage(
      tester,
      report: usageReportOf(
        cost: 1,
        tokens: 5,
        providers: [providerOf('claude', cost: 1, tokens: 5)],
        points: [
          BridgeUsagePoint(
            at: DateTime.utc(
              oldest.year,
              oldest.month,
              oldest.day,
              oldest.hour,
            ).toIso8601String(),
            provider: 'claude',
            costUsd: 1,
            totalTokens: 5,
          ),
        ],
      ),
    );
    await tap(tester, find.text('Cost'));
    await tap(tester, find.text('Past 24h'));
    final label = tester
        .getSemantics(find.bySemanticsLabel(RegExp('^Hourly cost by provider')))
        .label;
    expect(';'.allMatches(label).length, 24, reason: label);
    expect(label, contains(r'Claude Code $1.00'));
    semantics.dispose();
  });
}
