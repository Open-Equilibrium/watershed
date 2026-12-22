import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/session.dart';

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
}
