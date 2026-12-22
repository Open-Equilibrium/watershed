import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/agent/next_send.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/timeline.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  Finder inMenu(String text) =>
      find.descendant(of: find.byType(MentionMenu), matching: find.text(text));

  Future<ChatBench> show(
    WidgetTester tester, {
    List<BridgeRequest> requests = const [],
    Size size = const Size(1600, 900),
    DateTime Function()? clock,
  }) => showChat(
    tester,
    transcript: [userMessage(1, 'Run the build'), reply(1, 'Done.')],
    turns: [turnOf(1)],
    requests: requests,
    size: size,
    clock: clock,
    prepare: (host) => host.catalogValue = const BridgeCatalog(
      commands: [
        BridgeSlashCommand(name: 'clear', description: 'The provider’s own'),
      ],
      skills: [],
    ),
  );

  group('/clear', () {
    final armed = find.text('Your next message starts a fresh session');

    testWidgets('picked or typed out, starts a fresh session with the next '
        'message and only that one', (tester) async {
      for (final typed in ['/cl', '/clear ']) {
        final chat = await show(tester);
        await chat.type('/cl');
        expectOne(
          inMenu('Start a fresh session; earlier messages stay visible'),
        );
        expectNone(inMenu('The provider’s own'));

        await chat.enter(typed);
        expect(chat.draft.text, '', reason: typed);
        expect(chat.actions, isNot(contains(startsWith('send'))));
        expectOne(armed);
        expectOne(
          find.text('The agent won’t see earlier messages in this thread.'),
        );

        await chat.enter('Start over');
        await chat.enter('And then');
        expect(chat.actions, [
          'send fresh Start over',
          'send And then',
        ], reason: typed);
        expectNone(armed);
      }
    });

    testWidgets('can be taken back, and never steers a running turn', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.enter('/clear');
      await tap(tester, find.byTooltip('Keep the current session'));
      expectNone(armed);
      await chat.enter('Go on');

      await chat.setTurns([turnOf(1), runningTurn(2)]);
      await chat.enter('/clear');
      await chat.enter('Start over');
      expect(chat.actions, ['send Go on', 'send fresh Start over']);
    });

    testWidgets('stays armed when the message could not be sent', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.enter('/clear');
      chat.session.sendError = StateError('offline');
      await chat.enter('Start over');
      expectOne(armed);
      chat.session.sendError = null;
      await chat.enter('Start over');
      expect(chat.actions.last, 'send fresh Start over');
      expectNone(armed);
    });

    testWidgets('is taken by one of two messages sent at once, and comes back '
        'when that one fails', (tester) async {
      final chat = await show(tester);
      await chat.enter('/clear');
      final sending = chat.session.gates['send'] = Completer<void>();
      chat.session.sendError = StateError('offline');
      await chat.enter('Start over');
      expectNone(armed);
      chat.session.sendError = null;
      await chat.enter('And then');
      expect(chat.actions, ['send fresh Start over', 'send And then']);
      expectNone(armed);
      chat.session.sendError = StateError('offline');
      sending.complete();
      await tester.pumpAndSettle();
      expectOne(armed);
    });

    testWidgets('is not offered without a message or while a request waits', (
      tester,
    ) async {
      final empty = await showChat(tester);
      await empty.type('/cl');
      expectNone(inMenu('/clear'));

      final asked = await show(tester, requests: [approvalOf('r1')]);
      await asked.type('/cl');
      expectNone(
        inMenu('Start a fresh session; earlier messages stay visible'),
      );
    });

    testWidgets('waits for the message after a pending approval', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.enter('/clear');
      await chat.emit(BridgeEventKind.requestOpened, request: approvalOf('r1'));
      expectNone(armed);
      await chat.enter('Not like this');
      expect(chat.actions.last, 'steer Not like this');
      await chat.emit(BridgeEventKind.requestResolved, requestId: 'r1');
      expectOne(armed);
    });

    testWidgets('marks the message that started a fresh session', (
      tester,
    ) async {
      await showChat(
        tester,
        transcript: [
          userMessage(1, 'Run the build'),
          chatItem(
            item(
              21,
              BridgeItemKind.userMessage,
              ended: true,
              freshSession: true,
            ),
            2,
            'Start over',
          ),
        ],
        turns: [turnOf(1), turnOf(2)],
      );
      expectOne(find.text('New session'));
      expect(
        tester.getTopLeft(find.text('New session')).dy,
        lessThan(tester.getTopLeft(find.text('Start over')).dy),
      );
    });
  });

  group('a large history that went cold', () {
    final now = DateTime.fromMillisecondsSinceEpoch(1000000);
    const cold = BridgeThreadActivity(
      background: [],
      compactFirst: BridgeCompactFirst(tokens: 184000, fromMs: 1000000),
    );
    final compacts = find.byTooltip(
      'Next send compacts 184 k tokens first. Click to keep full history',
    );
    final keeps = find.byTooltip(
      'Next send keeps all 184 k tokens. Click to compact first',
    );

    testWidgets('is compacted before the next message, unless you keep it for '
        'that one', (tester) async {
      final chat = await show(tester, clock: () => now);
      await chat.setActivity(cold);
      expectOne(find.text('Compact 184 k'));
      await chat.type('Go on');
      await tap(
        tester,
        find.byTooltip('Summarize 184 k tokens of history, then send'),
      );
      await tap(tester, compacts);
      expectOne(find.text('Keep 184 k'));
      await chat.enter('In full');
      expectOne(compacts);
      await chat.enter('And on');
      expect(chat.actions, [
        'send compact Go on',
        'send In full',
        'send compact And on',
      ]);
    });

    testWidgets('is compacted by one of two messages sent at once', (
      tester,
    ) async {
      final chat = await show(tester, clock: () => now);
      await chat.setActivity(cold);
      final sending = chat.session.gates['send'] = Completer<void>();
      await chat.enter('Go on');
      await chat.enter('And on');
      sending.complete();
      await tester.pumpAndSettle();
      expect(chat.actions, ['send compact Go on', 'send And on']);

      await tap(tester, compacts);
      chat.session.sendError = StateError('offline');
      await chat.enter('In full');
      expectOne(keeps);
    });

    testWidgets('waits for its time, an idle thread and an open session', (
      tester,
    ) async {
      var time = now.subtract(const Duration(minutes: 1));
      final chat = await show(tester, clock: () => time);
      await chat.setActivity(cold);
      expectNone(compacts);
      time = now;
      await tester.pump(const Duration(minutes: 1));
      await tester.pump();
      expectOne(compacts);

      await chat.enter('/compact focus on the build');
      expect(chat.actions, ['send /compact focus on the build']);
      await chat.enter('/clear');
      expectNone(compacts);
      await tap(tester, find.byTooltip('Keep the current session'));
      expectOne(compacts);
      await chat.setTurns([turnOf(1), runningTurn(2)]);
      expectNone(compacts);
    });

    testWidgets('keeps its choice in a narrow composer', (tester) async {
      final chat = await show(
        tester,
        clock: () => now,
        size: const Size(860, 700),
      );
      await chat.setActivity(cold);
      expectNone(find.text('Compact 184 k'));
      await tap(tester, compacts);
      expectOne(keeps);
    });
  });

  group('a suggested prompt', () {
    BridgeThreadActivity suggests(String run) => BridgeThreadActivity(
      background: const [],
      suggestion: BridgePromptSuggestion(run: run, text: 'Run the tests'),
    );
    final hint = find.byType(SuggestionHint);

    testWidgets('stands in the empty composer until Tab, → or a click uses '
        'it', (tester) async {
      final chat = await show(tester);
      await chat.setActivity(suggests('r1'));
      for (final use in <Future<void> Function()>[
        () => key(tester, LogicalKeyboardKey.tab),
        () => key(tester, LogicalKeyboardKey.arrowRight),
        () => tap(tester, hint),
      ]) {
        await chat.type('');
        expectOne(find.text('Run the tests'));
        expectOne(hint);
        await use();
        expect(chat.draft.text, 'Run the tests');
        expect(chat.composerFocused, isTrue);
        expectNone(hint);
      }
      expect(chat.actions, isEmpty);
    });

    testWidgets('Escape dismisses it for that turn only', (tester) async {
      final chat = await show(tester);
      await chat.setActivity(suggests('r1'));
      await chat.type('');
      await key(tester, LogicalKeyboardKey.escape);
      expectNone(find.text('Run the tests'));
      await chat.setActivity(suggests('r1'));
      expectNone(find.text('Run the tests'));
      await chat.setActivity(suggests('r2'));
      expectOne(find.text('Run the tests'));
    });

    testWidgets('gives way to a running turn, a request and /clear', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.setActivity(suggests('r1'));
      await chat.enter('/clear');
      expectNone(find.text('Run the tests'));
      await tap(tester, find.byTooltip('Keep the current session'));
      expectOne(find.text('Run the tests'));

      await chat.emit(BridgeEventKind.requestOpened, request: approvalOf('r1'));
      expectNone(find.text('Run the tests'));
      await chat.emit(BridgeEventKind.requestResolved, requestId: 'r1');
      expectOne(find.text('Run the tests'));

      await chat.setTurns([turnOf(1), runningTurn(2)]);
      expectNone(find.text('Run the tests'));
    });
  });
}
