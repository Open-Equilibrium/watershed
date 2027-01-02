import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/rust/api/timeline.dart';
import 'package:liquid/src/rust/third_party/meta_harness_core.dart';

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
        expectOne(mentioning(['won’t see', 'earlier messages']));

        await chat.enter('Start over');
        await chat.enter('And then');
        expect(chat.actions, [
          'send fresh Start over',
          'send And then',
        ], reason: typed);
        expectNone(armed);

        chat.session.sendError = StateError('offline');
        await chat.enter('/clear');
        await chat.enter('Once more');
        expectOne(armed);
        chat.session.sendError = null;
        await chat.setTurns([turnOf(1), runningTurn(2)]);
        await chat.enter('Anew');
        expect(chat.actions.last, 'send fresh Anew');
        await chat.enter('/clear');
        await chat.emit(.requestOpened, request: approvalOf('r1'));
        expectNone(armed);
      }
    });

    testWidgets(
      'a failed fresh send keeps its choice apart from later typing',
      (tester) async {
        final chat = await show(tester);
        await chat.enter('/clear');
        final gate = chat.session.gates['send'] = Completer<void>();
        await chat.submit('@desk Start over');
        await chat.type('Keep going');
        chat.session.sendError = 'refused';
        await letArrive(tester, gate);
        chat.session.sendError = null;
        await chat.submit();
        expect(chat.actions.last, 'send Keep going');
        chat.host.agentList = [agentOf('desk', thread: 'thread-2')];
        await chat.state.agents.load();
        await tap(tester, find.byTooltip('Edit in the composer'));
        await chat.submit();
        expect(chat.actions.last, 'send fresh @desk Start over');
        await chat.submit('Continue');
        expect(chat.actions.last, 'send Continue');
      },
    );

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

    testWidgets('marks the message that started a fresh session', (
      tester,
    ) async {
      await showChat(
        tester,
        transcript: [
          userMessage(1, 'Run the build'),
          chatItem(
            item(21, .userMessage, ended: true, freshSession: true),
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
      compactFirst: CompactFirst(tokens: 184000, fromMs: 1000000),
    );
    final summarize = find.byTooltip(
      'Summarize 184 k tokens of history, then send',
    );
    final compacts = find.byTooltip(
      'Next send compacts 184 k tokens first. Click to keep full history',
    );
    final keeps = find.byTooltip(
      'Next send keeps all 184 k tokens. Click to compact first',
    );

    testWidgets('a refused message follows later session and history choices', (
      tester,
    ) async {
      final chat = await show(tester, clock: () => now);
      await chat.setActivity(cold);
      await chat.enter('/clear');
      chat.session.sendError = 'refused';
      await chat.enter('Explain');
      expect(chat.actions.last, 'send fresh Explain');
      await tap(tester, find.byTooltip('Keep the current session'));
      await tap(tester, summarize);
      expect(chat.actions.last, 'send compact Explain');
      await tap(tester, compacts);
      chat.session.sendError = null;
      await chat.submit();
      expect(chat.actions.last, 'send Explain');
    });

    testWidgets('is compacted before the next message, unless you keep it for '
        'that one', (tester) async {
      final chat = await show(tester, clock: () => now);
      await chat.setActivity(cold);
      expectOne(find.text('Compact 184 k'));
      await chat.type('Go on');
      await tap(tester, summarize);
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
      await letArrive(tester, sending);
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
  });

  group('a suggested prompt', () {
    BridgeThreadActivity suggests(String run) => BridgeThreadActivity(
      background: const [],
      suggestion: PromptSuggestion(run: run, text: 'Run the tests'),
    );

    testWidgets('gives way to a running turn, a request and /clear', (
      tester,
    ) async {
      final chat = await show(tester);
      await chat.setActivity(suggests('r1'));
      await chat.enter('/clear');
      expectNone(find.text('Run the tests'));
      await tap(tester, find.byTooltip('Keep the current session'));
      expectOne(find.text('Run the tests'));

      await chat.emit(.requestOpened, request: approvalOf('r1'));
      expectNone(find.text('Run the tests'));
      await chat.emit(.requestResolved, requestId: 'r1');
      expectOne(find.text('Run the tests'));

      await chat.setTurns([turnOf(1), runningTurn(2)]);
      expectNone(find.text('Run the tests'));
    });
  });
}
