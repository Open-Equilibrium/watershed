import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/session_card_settings.dart';
import 'package:liquid/src/entry_switch.dart';
import 'package:liquid/src/format.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';
import 'package:liquid/src/session/session_state.dart';

import 'card_harness.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'steps_kit.dart';
import 'usage_kit.dart';

UsageWindow windowOf(String label, int remaining, [int? reset]) => UsageWindow(
  resetsAtMs: reset,
  id: '',
  kind: '',
  usedPercent: 0,
  label: label,
  remainingPercent: remaining,
);

const usageShown = SessionCardSettings(shown: {.usage});

class _UsageSession() extends FakeSession {
  int limitReads = 0;
  @override
  Future<UsageLimits?> usageLimits() {
    limitReads++;
    return super.usageLimits();
  }
}

void main() {
  testWidgets('expired limits disappear and the next reset reads once', (
    tester,
  ) async {
    final session = _UsageSession();
    final state = await pumpCard(
      tester,
      session: session,
      settings: usageShown,
    );
    var now = 1000;
    state.clock = () => DateTime.fromMillisecondsSinceEpoch(now);
    session.limits = UsageLimits(
      needsAccess: false,
      windows: [
        windowOf('expired', 0, now),
        windowOf('current', 10, now + 1000),
      ],
    );
    await state.thread.readUsage();
    await tester.pumpAndSettle();
    expectTexts(['current'], none: ['expired']);
    session.limits = UsageLimits(
      needsAccess: false,
      windows: [windowOf('renewed', 100)],
    );
    final before = session.limitReads;
    now += 1000;
    await tester.pump(const Duration(seconds: 1));
    await tester.pumpAndSettle();
    expect(session.limitReads, before + 1);
    expectTexts(['renewed'], none: ['current']);
  });

  testWidgets('usage is off until shown', (tester) async {
    await pumpCard(
      tester,
      session: FakeSession()
        ..limits = UsageLimits(
          needsAccess: false,
          windows: [windowOf('5-hour', 42)],
        ),
    );
    expect(find.text('5-hour'), findsNothing);

    await pumpCard(
      tester,
      session: FakeSession()
        ..limits = UsageLimits(
          needsAccess: false,
          windows: [windowOf('weekly', 15), windowOf('daily', 5)],
        ),
      settings: usageShown,
    );
    expectTexts(['weekly', 'daily']);
    await pumpCard(
      tester,
      session: FakeSession()
        ..limits = const UsageLimits(
          needsAccess: false,
          notice: 'This account has no subscription limits.',
          windows: [],
        ),
      settings: usageShown,
    );
    expectTexts(['Limits', 'Unavailable']);
  });

  testWidgets('Choose what to show opens the thread details menu', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(800, 1400));
    await pumpCard(
      tester,
      session: FakeSession(),
      settings: SessionCardSettings(hidden: CardItem.values.toSet()),
      height: 1200,
    );
    await tap(tester, find.byKey(const Key('choose-rows')));
    expectOne(find.text('Show in thread details'));
  });

  testWidgets('the card shows what is used when Appearance asks for it', (
    tester,
  ) async {
    usageShownAsUsed = true;
    addTearDown(() => usageShownAsUsed = false);
    await pumpCard(
      tester,
      session: FakeSession()
        ..limits = UsageLimits(
          needsAccess: false,
          windows: [windowOf('5-hour', 42)],
        ),
      settings: usageShown,
    );
    expectTexts(['58%'], none: ['42%']);
  });

  testWidgets('Set up in a thread asks for that agent alone, and closing the '
      'question answers nothing', (tester) async {
    final session = FakeSession()
      ..chosen = choiceOf('claude-opus-5-5')
      ..limits = const UsageLimits(
        notice: "Allow usage access to show this agent's limits.",
        needsAccess: true,
        windows: [],
      );
    final state = await pumpCard(
      tester,
      session: session,
      settings: usageShown,
    );
    final host = state.hostOf(null)! as FakeAgentHost;
    List<String> answers() => [
      for (final call in host.calls)
        if (call.startsWith('access ')) call,
    ];
    expectNone(find.text('Unavailable'));
    await tap(tester, find.text('Set up'));
    expectOne(find.text('Show agent usage?'));
    expect(find.byType(EntrySwitch), findsOneWidget);
    await pressKeys(tester, [.enter, .escape]);
    expectNone(find.text('Show agent usage?'));
    expect(answers(), isEmpty);
    await tap(tester, find.text('Set up'));
    session.limits = UsageLimits(
      needsAccess: false,
      windows: [windowOf('5-hour', 42)],
    );
    await tap(tester, find.text('Allow'));
    expect(answers(), ['access claudeAgent true']);
    expectTexts(['5-hour'], none: ['Show agent usage?']);
  });

  testWidgets('an agent sent through a hub shows what the hub\'s accounts '
      'have left together', (tester) async {
    BridgeProviderLimits pooled(String email, double used) => limitsOf(
      instance: email,
      email: email,
      windows: [
        UsageWindow(
          id: 'five_hour',
          kind: 'session',
          label: 'Session',
          usedPercent: used,
          remainingPercent: (100 - used).round(),
        ),
      ],
      source: hubOf(account: email),
    );
    await pumpCard(
      tester,
      session: FakeSession()
        ..chosen = choiceOf('claude-opus-5-5')
        ..limits = const UsageLimits(
          needsAccess: false,
          notice: 'No login.',
          windows: [],
        )
        ..sources = [
          limitsOf(
            instance: choiceOf('claude-opus-5-5').instance,
            endpoint: 'https://hub.example.com',
            notice: 'No login.',
          ),
          pooled('a@b.c', 20),
          pooled('b@b.c', 40),
        ],
      settings: usageShown,
    );
    expectTexts(['Session', '70%'], none: ['Unavailable']);
  });

  testWidgets('a quota source of the agent adds its windows to the card', (
    tester,
  ) async {
    final chosen = choiceOf('claude-opus-5-5');
    await pumpCard(
      tester,
      session: FakeSession()
        ..chosen = chosen
        ..sources = [
          limitsOf(
            name: 'Shared key',
            windows: [windowOf('Daily', 35)],
            source: quotaOf(instance: chosen.instance),
          ),
          limitsOf(
            name: 'Other key',
            windows: [windowOf('Daily', 5)],
            source: quotaOf(instance: 'other'),
          ),
        ],
      settings: usageShown,
    );
    expectTexts(['Daily · Shared key'], none: ['Daily · Other key']);
  });
}
