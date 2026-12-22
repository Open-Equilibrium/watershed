import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/agent/usage_preferences.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/menu.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/session/session_state.dart';

import 'fake_backend.dart';
import 'focus_kit.dart';
import 'usage_kit.dart';

String _day(int ago) => DateFormat(
  'yyyy-MM-dd',
  'en_US',
).format(DateTime.now().subtract(Duration(days: ago)));

BridgeUsageSummary _twoProviders({bool refreshing = false}) => summaryOf(
  sources: [
    sourceOf(sessions: 4, refreshing: refreshing),
    sourceOf(provider: 'codex', path: '/home/.codex'),
  ],
  buckets: [
    bucketOf(day: _day(1), output: 135, cost: 2, saved: 0.25, records: 5),
    bucketOf(
      day: _day(0),
      provider: 'codex',
      model: 'gpt',
      output: 7,
      records: 2,
      unpriced: 2,
      unpricedTokens: 7,
    ),
  ],
);

BridgeUsageWindow _window({int resetsIn = 90 * 60000}) => BridgeUsageWindow(
  id: 'five_hour',
  kind: 'session',
  label: '5-hour',
  usedPercent: 40,
  remainingPercent: 60,
  durationMins: 300,
  windowEndMs: DateTime.now().millisecondsSinceEpoch + resetsIn + 30000,
);

void main() {
  setUp(() => usagePreferences.restore(null));

  late SessionState state;

  Future<FakeAgentHost> pumpPage(
    WidgetTester tester, {
    BridgeUsageSummary? summary,
    BridgeUsageSummary? followUp,
    List<BridgeProviderLimits> limits = const [],
    Map<String, Object> failures = const {},
    BridgeUsagePrices? prices,
  }) async {
    final host = FakeAgentHost()..limitsList = limits;
    host.failures.addAll(failures);
    if (summary != null) host.usageSummary = summary;
    host.usageFollowUp = followUp;
    if (prices != null) host.prices = prices;
    state = SessionState(host);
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
      limits: [
        limitsOf(windows: [_window()]),
        limitsOf(
          driver: 'cursor',
          instance: 'Cursor',
          notice: 'This account has no subscription limits.',
        ),
      ],
    );
    expect(host.calls, ['limits false']);
    expectOne(find.text('Claude Code'));
    expectOne(find.text('5-hour'));
    expectOne(find.text('60%'));
    expectOne(find.text('left'));
    expectOne(find.text('↻ 1h 30m'));
    expectOne(find.text('Cursor: This account has no subscription limits.'));
    expectNone(find.text('30 days'));
    await tap(tester, find.byTooltip('Refresh limits'));
    expect(host.calls.last, 'limits true');
  });

  testWidgets('a window whose reset has passed says so, and Show usage '
      'consumed counts up', (tester) async {
    usageShownAsUsed = true;
    addTearDown(() => usageShownAsUsed = false);
    await pumpPage(
      tester,
      limits: [
        limitsOf(windows: [_window(resetsIn: -60000)]),
      ],
    );
    expectOne(find.text('40%'));
    expectOne(find.text('used'));
    expectOne(find.text('resets now'));
  });

  testWidgets('a failed limits read says why it failed', (tester) async {
    await pumpPage(
      tester,
      failures: {'usageLimits': StateError('the agent host did not answer')},
    );
    expectOne(find.textContaining('Could not read limits.'));
    expectOne(find.textContaining('the agent host did not answer'));
  });

  testWidgets('a host whose providers report no limits says so', (
    tester,
  ) async {
    await pumpPage(tester);
    expectOne(
      find.text(
        'No provider on the selected agent hosts reports subscription limits.',
      ),
    );
  });

  testWidgets('a reset credit is spent only after T3\'s confirmation, once, '
      'and the limits are read again', (tester) async {
    final host = await pumpPage(
      tester,
      limits: [
        limitsOf(windows: [_window()], credits: creditsOf(available: 2)),
      ],
    );
    final segment = find.bySemanticsLabel(RegExp('2 reset credits banked'));
    await tap(tester, segment);
    await tap(tester, find.text('Use reset'));
    expectOne(find.text('Use a reset credit?'));
    await key(tester, LogicalKeyboardKey.enter);
    await tap(tester, find.text('Cancel'));
    expect(host.calls, ['limits false']);
    await tap(tester, segment);
    await tap(tester, find.text('Use reset'));
    await tap(tester, find.text('Use credit'));
    expect(host.calls.skip(1), ['use reset claude null', 'limits true']);
    expectOne(find.textContaining('Reset applied.'));
  });

  testWidgets('a reset credit confirmed for one agent host is never spent on '
      'another that took its address', (tester) async {
    final host = await pumpPage(
      tester,
      limits: [
        limitsOf(windows: [_window()], credits: creditsOf(available: 2)),
      ],
    );
    await tap(tester, find.bySemanticsLabel(RegExp('2 reset credits banked')));
    await tap(tester, find.text('Use reset'));
    final other = FakeAgentHost()..environment = 'env-other';
    await state.addHost(null, other);
    await tester.pumpAndSettle();
    await tap(tester, find.text('Use credit'));
    expect(
      [...host.calls, ...other.calls].where((call) => call.startsWith('use ')),
      isEmpty,
    );
  });

  testWidgets('Cost ranks each provider, draws the daily chart, totals and the '
      'model breakdown, and asks again per window', (tester) async {
    final host = await pumpPage(tester, summary: _twoProviders());
    await tap(tester, find.text('Cost'));
    expect(host.calls.last, 'usage 30 provisional');
    expect(
      tester.getTopLeft(find.text('Claude Code')).dy,
      lessThan(tester.getTopLeft(find.text('Codex')).dy),
    );
    expectOne(find.text('5 sessions · API estimate'));
    expectOne(
      find.byTooltip(
        'API estimate excludes '
        '${(200 / 7).toStringAsFixed(1)}% unpriced records.',
      ),
    );
    expectOne(find.text('Daily cost'));
    expectOne(find.bySemanticsLabel(RegExp('^Daily cost by provider')));
    for (final label in [
      'Processed tokens',
      'Cached input',
      'Uncached input',
      'Output',
      'Cache savings',
    ]) {
      expectOne(find.text(label));
    }
    expectOne(find.text('Unpriced'));
    await tap(tester, find.text('7 days'));
    expect(host.calls.last, 'usage 7 provisional');
    await tap(tester, find.text('Tokens').first);
    expectOne(find.text('Daily processed tokens'));
    await key(tester, LogicalKeyboardKey.keyC);
    expectOne(find.text('Daily cost'));
    await tap(tester, find.text('Day'));
    expectOne(find.text('Total'));
  });

  testWidgets('a partial scan shows first and the complete one replaces it', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      summary: _twoProviders(refreshing: true),
      followUp: _twoProviders(),
    );
    await tap(tester, find.text('Cost'));
    expect(host.calls.sublist(1), [
      'usage 30 provisional',
      'usage 30 complete',
    ]);
  });

  testWidgets('a host that connects while Usage is open is read and added '
      'to the totals', (tester) async {
    await pumpPage(tester, summary: _twoProviders());
    await tap(tester, find.text('Cost'));
    final studio = FakeAgentHost()
      ..usageSummary = summaryOf(
        sources: [sourceOf(machine: 'studio', sessions: 3)],
        buckets: [bucketOf(day: _day(0), output: 9, cost: 1)],
      );
    await state.addHost('studio', studio);
    await tester.pumpAndSettle();
    expect(studio.calls, ['usage 30 provisional']);
    expectOne(find.text('8 sessions · API estimate'));
  });

  testWidgets('a hidden provider leaves the totals, and the choices are there '
      'when Usage opens again', (tester) async {
    await pumpPage(tester, summary: _twoProviders());
    await tap(tester, find.text('Cost'));
    await tap(tester, find.text('7 days'));
    await tap(tester, find.text('All providers'));
    await tap(
      tester,
      find.descendant(
        of: find.byType(Menu),
        matching: find.text('Claude Code'),
      ),
    );
    await key(tester, LogicalKeyboardKey.escape);
    expectOne(find.text('1 session · API estimate'));
    await tester.pumpWidget(const SizedBox.shrink());
    final host = await pumpPage(tester, summary: _twoProviders());
    expect(host.calls, ['usage 7 provisional']);
    expectOne(find.text('1 session · API estimate'));
    expectOne(find.text('7 providers'));
  });

  testWidgets('a window without usage says so, and a failed read says why', (
    tester,
  ) async {
    final host = await pumpPage(tester);
    await tap(tester, find.text('Cost'));
    expectOne(find.text('No activity in this window.'));
    host.failures['usage'] = StateError('the transcripts are locked');
    await tap(tester, find.text('90 days'));
    expect(host.calls.last, 'usage 90 provisional');
    expectOne(find.textContaining('Could not read usage.'));
  });

  testWidgets('a model opens with its figures, and an unpriced one takes a '
      'price that is saved to the host and read again', (tester) async {
    final host = await pumpPage(tester, summary: _twoProviders());
    await tap(tester, find.text('Cost'));
    await tap(tester, find.text('gpt'));
    expectOne(find.text('7 tokens have no known price'));
    await tap(tester, find.text('Set price'));
    expectOne(find.text('Custom model prices'));
    expectOne(find.text('Changes apply to This Mac'));
    await typeInto(tester, find.byKey(const Key('Input price for gpt')), '1,5');
    expectOne(find.text('Output is required on This Mac.'));
    await typeInto(tester, find.byKey(const Key('Output price for gpt')), '6');
    await tap(tester, find.text('Save changes'));
    final sent = host.priceChanges.single.prices.single;
    expect((sent.model, sent.input, sent.output), ('gpt', 1.5, 6));
    expectOne(find.text('Saved'));
    await tap(tester, find.text('Close').last);
    expect(host.calls.last, 'usage 30 refresh');
  });

  testWidgets('a price that was not saved stays staged and can be retried', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      summary: _twoProviders(),
      prices: const BridgeUsagePrices(
        models: [BridgeModelPrice(model: 'opus', input: 1, output: 2)],
        aliases: [],
      ),
    );
    await tap(tester, find.text('Cost'));
    await tap(tester, find.text('All agent hosts'));
    await tap(tester, find.text('Model prices'));
    host.failures['setUsagePrices'] = StateError('read only');
    await tap(tester, find.byTooltip('Reset to automatic'));
    expectOne(find.text('Automatic pricing after saving'));
    await tap(tester, find.text('Save changes'));
    expectOne(find.textContaining('Not saved · '));
    host.failures.remove('setUsagePrices');
    await tap(tester, find.text('Retry failed saves'));
    expect(host.priceChanges.single.removedPrices, ['opus']);
    expectOne(find.text('Saved'));
  });

  for (final (window, interval, separators) in [
    ('7 days', 'Daily', 6),
    ('Past 24h', 'Hourly', 23),
  ]) {
    testWidgets('$window includes its idle periods', (tester) async {
      final recent = DateTime.now().toUtc().subtract(const Duration(hours: 2));
      await pumpPage(
        tester,
        summary: summaryOf(
          buckets: [
            bucketOf(
              day: _day(0),
              hourStart: interval == 'Daily' ? null : recent.toIso8601String(),
              output: 5,
              cost: 1,
            ),
          ],
        ),
      );
      await tap(tester, find.text('Cost'));
      await tap(tester, find.text(window));
      final label = tester
          .getSemantics(
            find.bySemanticsLabel(RegExp('^$interval cost by provider')),
          )
          .label;
      expect(';'.allMatches(label).length, separators, reason: label);
    });
  }
}
