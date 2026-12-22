import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/agent/usage_credits.dart';
import 'package:liquid/src/agent/usage_limits.dart';
import 'package:liquid/src/agent/usage_limits_panel.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/details.dart';
import 'package:liquid/src/rust/api/usage.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'usage_kit.dart';

const _window = BridgeUsageWindow(
  id: 'five_hour',
  kind: 'session',
  usedPercent: 75,
  label: 'Session',
  remainingPercent: 25,
);

BridgeProviderLimits _claude({int credits = 2, String? email}) => limitsOf(
  email: email,
  windows: [_window],
  credits: creditsOf(available: credits),
);

void main() {
  setUp(readPlainMarkdown);

  final composer = find.byKey(const Key('composer'));
  final panel = find.byType(UsageLimitsBanner);

  Finder inPanel(Finder finder) => inside(panel, finder);
  Finder shows(String text) => inPanel(find.textContaining(text));
  Finder listed() =>
      inside(find.byType(MentionMenu), find.text('/usage-limits'));

  Future<ChatBench> show(
    WidgetTester tester, {
    List<BridgeProviderLimits>? limits,
  }) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build'), reply(1, 'Done.')],
    turns: [turnOf(1)],
    prepare: (host) => host.limitsList = limits ?? [_claude()],
  );

  String draft(ChatBench chat) => chat.state.composerDrafts.composer.text;

  List<String> sent(ChatBench chat) => [
    for (final call in chat.host.session.calls)
      if (call.startsWith('send ')) call,
  ];

  Future<void> send(
    WidgetTester tester, [
    String text = '/usage-limits ',
  ]) async {
    await typeInto(tester, composer, text);
    await key(tester, LogicalKeyboardKey.enter);
  }

  testWidgets('the command menu offers /usage-limits and opens the panel', (
    tester,
  ) async {
    final chat = await show(tester);
    await typeInto(tester, composer, '/usage');
    expectOne(listed());
    expectOne(find.text('Show this provider’s usage limits'));
    await key(tester, LogicalKeyboardKey.enter);
    expectOne(inPanel(find.text('Usage limits')));
    expectOne(shows('Claude Code'));
    expectOne(shows('Session'));
    expectOne(shows('25% left'));
    expectOne(shows('2 reset credits banked'));
    expect(draft(chat), isEmpty);
    expect(sent(chat), isEmpty);
  });

  testWidgets('a sent /usage-limits opens the panel instead of a message', (
    tester,
  ) async {
    final chat = await show(tester);
    await send(tester, '/Usage-Limits ');
    expectOne(panel);
    expectOne(shows('25% left'));
    expect(draft(chat), isEmpty);
    expect(sent(chat), isEmpty);
  });

  testWidgets('with a quoted reply in the draft the command stays text', (
    tester,
  ) async {
    final chat = await show(tester);
    chat.state.composerDrafts.replyTo(
      const AssistantCitation(
        environmentId: fakeEnvironment,
        threadId: 'thread-1',
        messageId: 'message-1',
        text: 'Done.',
        start: 0,
        end: 5,
        prefix: '',
        suffix: '',
      ),
    );
    await typeInto(tester, composer, '/usage');
    await key(tester, LogicalKeyboardKey.enter);
    expectNone(shows('25% left'));
    expect(draft(chat), '/usage-limits ');
    await key(tester, LogicalKeyboardKey.enter);
    expectNone(shows('25% left'));
    expect(sent(chat).single, contains('/usage-limits'));
  });

  testWidgets('a provider without limits has no such command, and the text is '
      'sent', (tester) async {
    final chat = await show(
      tester,
      limits: [
        limitsOf(driver: 'codex', instance: 'codex', windows: [_window]),
      ],
    );
    await typeInto(tester, composer, '/usage');
    expectNone(listed());
    await send(tester);
    expectNone(shows('25% left'));
    expect(sent(chat), ['send /usage-limits']);
  });

  testWidgets('limits that cannot be read any more say so and keep the text', (
    tester,
  ) async {
    final chat = await show(tester);
    await typeInto(tester, composer, '/usage');
    chat.host.failures['usageLimits'] = StateError('gone');
    await send(tester);
    expectNone(shows('25% left'));
    expect(
      chat.state.notice.value?.text,
      'Usage limits are unavailable for this provider',
    );
    expect(draft(chat), '/usage-limits ');
    expect(sent(chat), isEmpty);
  });

  testWidgets('Dismiss and a sent message both close the panel', (
    tester,
  ) async {
    final chat = await show(tester);
    await send(tester);
    await tap(tester, find.byTooltip('Dismiss usage limits'));
    expectNone(shows('25% left'));
    await send(tester);
    expectOne(shows('25% left'));
    await send(tester, 'Carry on');
    expectNone(shows('25% left'));
    expect(sent(chat), ['send Carry on']);
  });

  testWidgets('a new turn closes the panel', (tester) async {
    final chat = await show(tester);
    await send(tester);
    chat.state.thread.turns.value = [turnOf(1), runningTurn(2)];
    await tester.pump();
    expectNone(shows('25% left'));
  });

  testWidgets('several accounts are counted, named and hide their addresses, '
      'and an unread one says why', (tester) async {
    await show(
      tester,
      limits: [
        _claude(),
        limitsOf(
          instance: 'work',
          name: 'work@example.com',
          notice: 'Could not read limits.',
          external: const BridgeExternalUsage(
            label: 'Claude',
            url: 'https://example.com/usage',
          ),
        ),
      ],
    );
    await send(tester);
    expectOne(shows('2 accounts'));
    expectOne(shows('Could not read limits.'));
    expectOne(inPanel(find.text('Manage usage')));
    expectNone(shows('work@example.com'));
    await tap(tester, inPanel(find.byTooltip('Click to reveal account')));
    expectOne(shows('work@example.com'));
  });

  testWidgets('an account with its own usage page links to it beside its '
      'limits', (tester) async {
    await show(
      tester,
      limits: [
        limitsOf(
          windows: [_window],
          external: const BridgeExternalUsage(
            label: 'Claude',
            url: 'https://example.com/usage',
          ),
        ),
      ],
    );
    await send(tester);
    expectOne(shows('25% left'));
    expectOne(inPanel(find.text('Manage usage')));
  });

  Future<void> spend(WidgetTester tester) async {
    await tap(tester, inPanel(find.text('Use reset')));
    expectOne(find.text('Use a reset credit?'));
    await tap(tester, find.text('Use credit'));
  }

  void expectOffer(WidgetTester tester, {required bool open}) {
    final button = tester.widget<SecondaryButton>(
      inPanel(find.byType(SecondaryButton)),
    );
    expect(button.onPressed, open ? isNotNull : isNull);
  }

  testWidgets('a reset credit is used only after confirming, and the panel '
      'shows the new count', (tester) async {
    final chat = await show(tester);
    await send(tester);
    await tap(tester, inPanel(find.text('Use reset')));
    await tap(tester, find.text('Cancel'));
    expect(chat.host.calls.where((call) => call.startsWith('use ')), isEmpty);
    chat.host.limitsList = [_claude(credits: 1)];
    await spend(tester);
    expect(chat.host.calls.where((call) => call.startsWith('use ')), [
      'use reset claude null',
    ]);
    expectOne(shows('Reset applied.'));
    expectOne(shows('1 reset credit banked'));
    expectOffer(tester, open: true);
  });

  testWidgets('a use whose limits could not be read again keeps the panel '
      'blocked, with the reason, until they are', (tester) async {
    final chat = await show(tester);
    await send(tester);
    await tap(tester, inPanel(find.text('Use reset')));
    chat.host.failures['usageLimits'] = StateError('gone');
    await tap(tester, find.text('Use credit'));
    expectOffer(tester, open: false);
    expect(
      tester
          .widget<SecondaryButton>(inPanel(find.byType(SecondaryButton)))
          .disabledReason,
      'Read the limits of This Mac again first',
    );
    await tap(tester, find.byTooltip('Dismiss usage limits'));
    await send(tester);
    expectOffer(tester, open: true);
  });

  testWidgets('a reset credit in use elsewhere in the app is not offered by '
      'the panel', (tester) async {
    final chat = await show(tester);
    await send(tester);
    final gate = chat.host.gates['useResetCredit'] = Completer<void>();
    final account = collectLimitAccounts([
      (
        host: null,
        environment: chat.state.environmentOf(null),
        label: 'This Mac',
        limits: chat.host.limitsList,
      ),
    ]).single;
    unawaited(CreditUses.of(chat.state).use(account, '', null));
    await tester.pump();
    expectOffer(tester, open: false);
    expectOne(inPanel(find.text('Using…')));
    gate.complete();
    await tester.pumpAndSettle();
    expectOffer(tester, open: true);
  });

  testWidgets('an account of a usage hub names its hub', (tester) async {
    await show(
      tester,
      limits: [
        limitsOf(
          instance: 'one',
          name: 'Research',
          email: 'a@b.c',
          windows: [_window],
          source: hubOf(),
        ),
        _claude(credits: 0, email: 'own@b.c'),
      ],
    );
    await send(tester);
    expectOne(shows('Team hub · Research'));
    expect(shows('25% left'), findsNWidgets(2));
  });

  testWidgets('a hub that does not answer still opens the panel and says so', (
    tester,
  ) async {
    await show(
      tester,
      limits: [
        limitsOf(
          driver: 'cliproxy',
          name: 'Team hub',
          notice: 'The hub did not answer.',
          source: hubOf(account: null, failed: true),
        ),
      ],
    );
    await send(tester);
    expectOne(shows('Team hub'));
    expectOne(shows('The hub did not answer.'));
  });
}
