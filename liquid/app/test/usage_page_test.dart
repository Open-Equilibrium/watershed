import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/agent/usage_access.dart';
import 'package:liquid/src/agent/usage_page.dart';
import 'package:liquid/src/agent/usage_preferences.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/entry_switch.dart';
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
).format(.now().subtract(Duration(days: ago)));

BridgeUsageSummary _twoProviders({
  bool refreshing = false,
  String? accessProblem,
}) => summaryOf(
  accessProblem: accessProblem,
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

List<String> limitCalls(FakeAgentHost host) => [
  for (final call in host.calls)
    if (!call.startsWith('usage ')) call,
];

List<String> answers(FakeAgentHost host) => [
  for (final call in host.calls)
    if (call.startsWith('access ')) call,
];

void main() {
  setUp(() => usagePreferences.restore(null));

  late SessionState state;

  Widget page() => Scaffold(
    body: UsagePage(state: state, onClose: () {}),
  );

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
    await pumpApp(tester, page(), size: const Size(1000, 1400));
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
    expect(limitCalls(host), ['limits false']);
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

  Finder inPage(Finder inner) =>
      inside(find.byType(UsageAccessQuestion), inner);

  Finder question() => find.text('Show agent usage?');

  Finder agent(String name) => find.byWidgetPredicate(
    (widget) => widget is EntrySwitch && widget.name == name,
  );

  testWidgets('agents nobody has answered for are asked about in place of '
      'either page, all switched on, and only the buttons answer', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      summary: summaryOf(
        access: [
          accessOf('claudeAgent'),
          accessOf('codex', instance: 'codex_work', name: 'Codex Work'),
        ],
      ),
      limits: [
        limitsOf(windows: [_window()]),
      ],
    );
    expectOne(question());
    expectNone(find.text('5-hour'));
    expectOne(find.text('Claude Code'));
    expectOne(find.text('Session history and sign-in'));
    expectOne(find.text('Codex Work'));
    expectOne(find.text('Session history'));
    await tap(tester, find.text('Cost'));
    expectOne(question());
    await key(tester, .enter);
    await key(tester, .escape);
    expectOne(question());
    expect(answers(host), isEmpty);

    await tap(tester, agent('Codex Work'));
    host.usageSummary = _twoProviders();
    await tap(tester, find.text('Allow'));
    expect(answers(host), [
      'access claudeAgent true',
      'access codex_work false',
    ]);
    expectNone(question());
    await tap(tester, find.text('Limits'));
    expectOne(find.text('5-hour'));
  });

  testWidgets("Allow needs an agent switched on, and Don't allow denies them "
      'all', (tester) async {
    final host = await pumpPage(
      tester,
      summary: summaryOf(access: [accessOf('claudeAgent'), accessOf('codex')]),
    );
    await tap(tester, agent('Claude Code'));
    await tap(tester, agent('Codex'));
    await tap(tester, find.text('Allow'));
    expect(answers(host), isEmpty);
    await tap(tester, agent('Codex'));
    host.usageSummary = summaryOf();
    await tap(tester, find.text("Don't allow"));
    expect(answers(host), ['access claudeAgent false', 'access codex false']);
    expectNone(question());
  });

  testWidgets('each agent host is asked about on its own; one that fails is '
      'asked again and one that left is not', (tester) async {
    final host = await pumpPage(
      tester,
      summary: summaryOf(access: [accessOf('codex')]),
    );
    final studio = FakeAgentHost()
      ..environment = 'env-studio'
      ..usageSummary = summaryOf(access: [accessOf('codex')]);
    await state.addHost('studio', studio);
    await tester.pumpAndSettle();
    expect(agent('Codex'), findsNWidgets(2));
    expectOne(inPage(find.text(state.hostNameOf('studio'))));
    studio.failures['answerUsageAccess'] = StateError('the connection closed');
    host.usageSummary = summaryOf();
    await tap(tester, find.text('Allow'));
    expect(answers(host), ['access codex true']);
    expect(answers(studio), ['access codex true']);
    expect(state.notices.value.last.text, contains('the connection closed'));
    expectOne(agent('Codex'));

    state.failHost('studio', 'offline');
    await tester.pumpAndSettle();
    expectNone(question());
  });

  testWidgets('an answer changed in Settings leaves the open question and '
      'reads usage again', (tester) async {
    final host = await pumpPage(
      tester,
      summary: summaryOf(access: [accessOf('claudeAgent'), accessOf('codex')]),
    );
    host.usageSummary = summaryOf(access: [accessOf('codex')]);
    final before = host.calls.length;
    state.tellUsageAccess((
      host: null,
      environment: state.environmentOf(null),
      instance: 'claudeAgent',
    ));
    await tester.pump(.zero);
    expectNone(agent('Claude Code'));
    expectOne(agent('Codex'));
    await tester.pumpAndSettle();
    expect(host.calls.skip(before), contains(startsWith('usage')));
    await tap(tester, find.text('Allow'));
    expect(answers(host), ['access codex true']);
  });

  testWidgets('an answer stored elsewhere meanwhile stays, and the question '
      'says so', (tester) async {
    final host = await pumpPage(
      tester,
      summary: summaryOf(access: [accessOf('claudeAgent'), accessOf('codex')]),
    );
    host
      ..usageAnsweredElsewhere.add('claudeAgent')
      ..usageSummary = summaryOf();
    await tap(tester, find.text('Allow'));
    expectNone(question());
    final said = state.notices.value.single.text;
    expect(said, contains('already answered for Claude Code and stays'));
  });

  testWidgets('a failed check of who answered keeps the usage and the open '
      'question, and says why', (tester) async {
    final asking = summaryOf(access: [accessOf('codex')]);
    final host = await pumpPage(
      tester,
      summary: _twoProviders(accessProblem: 'settings are busy'),
    );
    expectOne(find.textContaining('settings are busy'));
    await tap(tester, find.text('Cost'));
    expectNone(question());
    expectOne(find.textContaining('settings are busy'));
    expectNone(find.textContaining('Could not read usage'));
    host.usageSummary = asking;
    await tap(tester, find.byTooltip('Refresh usage'));
    expectOne(question());
    host.usageSummary = _twoProviders(accessProblem: 'settings are busy');
    await tap(tester, find.byTooltip('Refresh usage'));
    expectOne(question());
  });

  testWidgets('a usage read that began before the answer cannot ask again', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      summary: summaryOf(access: [accessOf('codex')]),
    );
    await tap(tester, find.text('Cost'));
    final old = host.gates['usage'] = Completer<void>();
    await tap(tester, find.byTooltip('Refresh usage'));
    final before = host.usageSummary;
    host.usageSummary = summaryOf();
    await tap(tester, find.text('Allow'));
    expectNone(question());
    host.usageSummary = before;
    old.complete();
    await tester.pumpAndSettle();
    expectNone(question());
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
    await key(tester, .enter);
    await tap(tester, find.text('Cancel'));
    expect(limitCalls(host), ['limits false']);
    await tap(tester, segment);
    await tap(tester, find.text('Use reset'));
    await tap(tester, find.text('Use credit'));
    expect(limitCalls(host).skip(1), ['use reset claude null', 'limits true']);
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

  Finder banked() =>
      find.bySemanticsLabel(RegExp('[0-9] reset credits? banked'));

  List<BridgeProviderLimits> credited({
    int credits = 2,
    String? email,
    int checkedAt = 0,
  }) => [
    limitsOf(
      windows: [
        _window(),
        const BridgeUsageWindow(
          id: 'seven_day',
          kind: 'weekly',
          label: 'Weekly',
          usedPercent: 20,
          remainingPercent: 80,
        ),
      ],
      email: email,
      checkedAt: checkedAt,
      credits: creditsOf(available: credits),
    ),
  ];

  Future<void> spend(WidgetTester tester) async {
    await tap(tester, banked().first);
    await tap(tester, find.text('Use reset'));
    await tap(tester, find.text('Use credit'));
  }

  Future<void> expectBusy(WidgetTester tester) async {
    await tap(tester, banked().last);
    expectNone(find.text('Use reset'));
    expectOne(find.text('Using…'));
    await key(tester, .escape);
  }

  testWidgets('a reset credit in flight belongs to the account: no window, '
      'tab or reopened page offers a second one', (tester) async {
    final host = await pumpPage(tester, limits: credited());
    final gate = host.gates['useResetCredit'] = Completer<void>();
    await spend(tester);
    await expectBusy(tester);
    await tap(tester, find.text('Cost'));
    await tap(tester, find.text('Limits'));
    expectOne(find.textContaining('Using reset credit…'));
    await expectBusy(tester);
    await tester.pumpWidget(const SizedBox.shrink());
    await pumpApp(tester, page());
    await expectBusy(tester);
    host.limitsList = credited(credits: 1);
    gate.complete();
    await tester.pumpAndSettle();
    expectOne(find.textContaining('Reset applied.'));
    expect(host.calls.where((call) => call.startsWith('use ')), hasLength(1));
    expect(host.calls.where((call) => call == 'limits true'), hasLength(1));
    await tap(tester, banked().last);
    expectOne(find.text('Use reset'));
    expectOne(find.textContaining('1 banked'));
  });

  testWidgets('a reset credit that failed reads the limits again, since it may '
      'have been spent', (tester) async {
    final host = await pumpPage(tester, limits: credited());
    host.failures['useResetCredit'] = StateError('the connection closed');
    await spend(tester);
    expect(limitCalls(host).skip(1), ['use reset claude null', 'limits true']);
    expectOne(find.textContaining('the connection closed'));
  });

  testWidgets('a read that was under way cannot bring the spent credit back', (
    tester,
  ) async {
    final host = await pumpPage(tester, limits: credited());
    final use = host.gates['useResetCredit'] = Completer<void>();
    await spend(tester);
    final read = host.gates['usageLimits'] = Completer<void>();
    await tap(tester, find.byTooltip('Refresh limits'));
    host.limitsList = credited(credits: 1);
    use.complete();
    await tester.pumpAndSettle();
    host.limitsList = credited();
    read.complete();
    await tester.pumpAndSettle();
    expectOne(find.bySemanticsLabel(RegExp('1 reset credit banked')).first);
    expectNone(find.bySemanticsLabel(RegExp('2 reset credits banked')));
  });

  testWidgets('an account on two agent hosts stays busy when the other one '
      'becomes the fresher', (tester) async {
    final host = await pumpPage(
      tester,
      limits: credited(email: 'a@b.c', checkedAt: 2),
    );
    final studio = FakeAgentHost()
      ..limitsList = credited(email: 'a@b.c', checkedAt: 1);
    await state.addHost('studio', studio);
    await tester.pumpAndSettle();
    final gate = host.gates['useResetCredit'] = Completer<void>();
    await spend(tester);
    studio.limitsList = credited(email: 'a@b.c', checkedAt: 3);
    await tap(tester, find.byTooltip('Refresh limits'));
    await expectBusy(tester);
    gate.complete();
    await tester.pumpAndSettle();
  });

  Future<void> expectOffer(WidgetTester tester, {required bool open}) async {
    await tap(tester, banked().last);
    final button = tester.widget<SecondaryButton>(
      find.widgetWithText(SecondaryButton, 'Use reset'),
    );
    expect(button.onPressed, open ? isNotNull : isNull);
    await key(tester, .escape);
  }

  testWidgets('a use whose limits could not be read again keeps the account '
      'blocked until they are', (tester) async {
    final host = await pumpPage(tester, limits: credited());
    host.failures['useResetCredit'] = StateError('the connection closed');
    host.failures['usageLimits'] = StateError('the connection closed');
    await spend(tester);
    await expectOffer(tester, open: false);
    host.failures['usageLimits'] = StateError('still closed');
    await tap(tester, find.byTooltip('Refresh limits'));
    await expectOffer(tester, open: false);
    await tap(tester, find.byTooltip('Refresh limits'));
    await expectOffer(tester, open: true);
  });

  testWidgets('a use holds the account when only another agent host with its '
      'login is shown, and only the redeeming host\'s read frees it', (
    tester,
  ) async {
    final host = await pumpPage(tester, limits: credited(email: 'a@b.c'));
    final gate = host.gates['useResetCredit'] = Completer<void>();
    await spend(tester);
    final studio = FakeAgentHost()..limitsList = credited(email: 'a@b.c');
    await state.addHost('studio', studio);
    await tester.pumpAndSettle();
    Future<void> toggle(String name) async {
      await tap(tester, find.byType(GhostButton).first);
      await tap(
        tester,
        find.descendant(of: find.byType(Menu), matching: find.text(name)),
      );
      await key(tester, .escape);
    }

    await toggle('This Mac');
    await expectBusy(tester);
    await tester.pumpWidget(const SizedBox.shrink());
    final slow = host.gates['usageLimits'] = Completer<void>();
    await pumpApp(tester, page());
    await expectBusy(tester);
    await toggle('This Mac');
    host.failures['usageLimits'] = StateError('the connection closed');
    gate.complete();
    await tester.pumpAndSettle();
    slow.complete();
    await tester.pumpAndSettle();
    await tap(tester, find.byTooltip('Refresh limits'));
    await expectOffer(tester, open: false);
    await toggle('This Mac');
    await expectOffer(tester, open: true);
    expect(
      [...host.calls, ...studio.calls].where((call) => call.startsWith('use ')),
      hasLength(1),
    );
  });

  testWidgets('a reset credit can be spent with the keyboard, and never by a '
      'stray Enter', (tester) async {
    final host = await pumpPage(tester, limits: credited());
    const enter = LogicalKeyboardKey.enter;
    await tabTo(tester, find.byTooltip(RegExp('2 reset credits banked')).first);
    await key(tester, enter);
    await tabTo(tester, find.widgetWithText(SecondaryButton, 'Use reset'));
    await key(tester, enter);
    expectOne(find.text('Use a reset credit?'));
    await key(tester, enter);
    expect(limitCalls(host), ['limits false']);
    await tabTo(tester, find.widgetWithText(PrimaryButton, 'Use credit'));
    await key(tester, enter);
    expect(limitCalls(host).skip(1), ['use reset claude null', 'limits true']);
  });

  testWidgets('the filters, a model price and saving it are reached with the '
      'keyboard', (tester) async {
    final host = await pumpPage(tester, summary: _twoProviders());
    const enter = LogicalKeyboardKey.enter;
    await key(tester, .keyC);
    await tabTo(tester, find.widgetWithText(GhostButton, 'All agent hosts'));
    await tabTo(tester, find.widgetWithText(GhostButton, 'All providers'));
    await key(tester, enter);
    expectOne(find.byType(Menu));
    await key(tester, .escape);
    await tabTo(
      tester,
      find.ancestor(of: find.text('gpt'), matching: find.byType(InkWell)),
    );
    await key(tester, enter);
    await tabTo(tester, find.widgetWithText(PrimaryButton, 'Set price'));
    await key(tester, enter);
    await typeInto(tester, find.byKey(const Key('Input price for gpt')), '1');
    await typeInto(tester, find.byKey(const Key('Output price for gpt')), '6');
    await tabTo(tester, find.widgetWithText(PrimaryButton, 'Save changes'));
    await key(tester, enter);
    expect(host.priceChanges, hasLength(1));
  });

  testWidgets('an agent host whose refresh failed is Unavailable, not Ready', (
    tester,
  ) async {
    final host = await pumpPage(tester, summary: _twoProviders());
    await tap(tester, find.text('Cost'));
    host.failures['usage'] = StateError('offline');
    await tap(tester, find.byTooltip('Refresh usage'));
    await tap(tester, find.text('All agent hosts'));
    expectOne(find.text('Unavailable'));
    expectNone(find.text('Ready'));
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
    await key(tester, .keyC);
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
    await key(tester, .escape);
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
    await holdFocus(tester);
    await tap(tester, find.byTooltip('Add model price'));
    await typeAtOnce(tester, find.byKey(const Key('New model ID')), 'x');
    await tap(tester, find.byTooltip('Remove row'));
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

  testWidgets('an HTTP quota source is a section of its own', (tester) async {
    await pumpPage(
      tester,
      limits: [
        limitsOf(name: 'Shared key', windows: [_window()], source: quotaOf()),
      ],
    );
    expectOne(find.text('Quota page'));
    expectOne(find.text('Shared key'));
    expectOne(find.text('60% left · resets in 1h 30m'));
    expectNone(find.text('Claude Code'));
  });

  testWidgets('a reset credit of a hub account is spent through its hub', (
    tester,
  ) async {
    final host = await pumpPage(
      tester,
      limits: [
        limitsOf(
          instance: 'one',
          email: 'a@b.c',
          windows: [_window()],
          credits: creditsOf(available: 2, next: 'credit-1'),
          source: hubOf(),
        ),
      ],
    );
    await spend(tester);
    expect(limitCalls(host).skip(1), [
      'use reset one credit-1 via team',
      'limits true',
    ]);
  });
}
