import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/session_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  Iterable<String> starts(ChatBench chat) =>
      chat.host.calls.where((call) => call.startsWith('start '));

  for (final option in [false, true]) {
    testWidgets('a new thread starts in the background with '
        '${option ? '⌘⌥⏎' : '⌘⏎'}: a fresh draft of its project takes over, '
        'and its notice opens it', (tester) async {
      final chat = await showChat(tester, open: null);
      final sent = chat.state.thread;
      final starting = chat.host.gates['start'] = Completer<void>();
      await chat.type('Run the build');
      await chat.press(LogicalKeyboardKey.enter, option: option);
      expect(starts(chat), hasLength(1));
      expect(chat.state.thread, isNot(same(sent)));
      expect(chat.state.thread.startRoot.value, acmeRoot);
      await chat.type('Then the tests');
      expectNone(find.text('Started in background'));

      starting.complete();
      await tester.pumpAndSettle();
      expectOne(find.text('Started in background'));
      expect(chat.draft.text, 'Then the tests');
      await tap(tester, find.text('Open'));
      expect(chat.state.thread.key.thread, sent.key.thread);
    });
  }

  testWidgets('a background start that fails keeps its prompt in its draft, '
      'which its notice opens', (tester) async {
    final chat = await showChat(tester, open: null);
    final sent = chat.state.thread;
    chat.host.openError = 'the host is busy';
    await chat.type('Run the build');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.draft.text, isEmpty);
    expectOne(find.text('Background task failed: the host is busy'));
    await tap(tester, find.text('Open draft'));
    expect(chat.state.thread, same(sent));
    expect(chat.draft.text, 'Run the build');
  });

  testWidgets('⌘⏎ sends in an idle thread and opens the next one, or a new '
      'thread of its project after the last', (tester) async {
    final chat = await showTwoThreads(tester);
    final first = chat.session;
    chat.host.session = FakeSession(id: 'thread-2');
    await chat.type('Run the build');
    await chat.press(LogicalKeyboardKey.enter);
    expect(ChatBench.actionsOf(first), ['send Run the build']);
    expect(chat.state.open.value.thread, 'thread-2');

    await chat.type('Add a test');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.state.thread.draft, isTrue);
    expect(chat.state.thread.startRoot.value, acmeRoot);
  });

  testWidgets('a reply is stashed with its draft, goes with ⌘⏎ and comes '
      'back when that fails', (tester) async {
    final chat = await showTwoThreads(tester);
    final first = chat.session;
    final reply = AssistantCitation(
      environmentId: fakeEnvironment,
      threadId: 'thread-1',
      messageId: 'msg-42',
      text: 'Use the cache',
      start: 0,
      end: 13,
      prefix: '',
      suffix: '',
    );
    chat.state.composerDrafts.replyTo(reply);
    await chat.type('Why?');
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, isEmpty);
    expectNone(find.text('Replying to'));
    await chat.press(LogicalKeyboardKey.keyS);
    expect(chat.draft.text, 'Why?');
    expectOne(find.text('Replying to'));

    first.sendError = 'offline';
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.state.open.value.thread, 'thread-1');
    expect(chat.draft.text, 'Why?');
    expectOne(find.text('Replying to'));

    first.sendError = null;
    chat.host.session = FakeSession(id: 'thread-2');
    await chat.press(LogicalKeyboardKey.enter);
    expect(
      ChatBench.actionsOf(first).last,
      'send ${assistantCitationLink(reply)} Why?',
    );
    expect(chat.state.open.value.thread, 'thread-2');
    expectNone(find.text('Replying to'));
  });

  final settled = placementOf(settled: true);

  testWidgets('⌘⏎ never moves on to a snoozed or settled thread', (
    tester,
  ) async {
    final now = DateTime(2026, 12, 21);
    final later = now.add(const Duration(days: 1)).millisecondsSinceEpoch;
    final chat = await showChat(
      tester,
      clock: () => now,
      threads: [
        threadOf('thread-1'),
        threadOf('thread-2', placement: placementOf(snoozedUntilMs: later)),
        threadOf('thread-3', placement: settled),
      ],
    );
    await chat.type('Run the build');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.state.thread.draft, isTrue);
    expect(chat.state.thread.startRoot.value, acmeRoot);
  });

  testWidgets('⌘⏎ passes over a thread settled while it sends', (tester) async {
    final chat = await showChat(
      tester,
      threads: [for (var id = 1; id <= 3; id++) threadOf('thread-$id')],
    );
    final sending = chat.session.gates['send'] = Completer<void>();
    await chat.type('Run the build');
    await chat.press(LogicalKeyboardKey.enter);
    chat.host.threadList = [
      threadOf('thread-1'),
      threadOf('thread-2', placement: settled),
      threadOf('thread-3'),
    ];
    await chat.state.loadStart();
    chat.host.session = FakeSession(id: 'thread-3');
    sending.complete();
    await tester.pumpAndSettle();
    expect(chat.state.open.value.thread, 'thread-3');
  });

  for (final (followUp, turns, sent) in [
    (FollowUp.steer, const <BridgeTurn>[], 'send Run the build'),
    (FollowUp.steer, [runningTurn(1)], 'steer Run the build'),
    (FollowUp.queue, [runningTurn(1)], 'send Run the build'),
  ]) {
    testWidgets('⌘⌥⏎ sends in ${turns.isEmpty ? 'an idle' : 'a running'} '
        'thread (${followUp.name}) and opens a new thread of its project, not '
        'the next one', (tester) async {
      final chat = await showChat(
        tester,
        chat: ChatSettingsController(ChatSettings(followUp: followUp)),
        turns: turns,
        threads: [threadOf('thread-1'), threadOf('thread-2')],
      );
      await chat.type('Run the build');
      await chat.press(LogicalKeyboardKey.enter, option: true);
      expect(chat.actions, [sent]);
      expect(starts(chat), isEmpty);
      expect(chat.state.thread.draft, isTrue);
      expect(chat.state.thread.startRoot.value, acmeRoot);
      expect(chat.draft.text, isEmpty);
      expect(chat.composerFocused, isTrue);
    });
  }

  testWidgets('⌘⌥⏎ without a prompt stays on its thread, and never leaves one '
      'opened while it sends', (tester) async {
    final chat = await showTwoThreads(tester);
    await tap(tester, chat.composer);
    await chat.press(LogicalKeyboardKey.enter, option: true);
    expect(chat.state.open.value.thread, 'thread-1');
    expect(chat.actions, isEmpty);

    final first = chat.session;
    final sending = first.gates['send'] = Completer<void>();
    await chat.type('Run the build');
    await chat.press(LogicalKeyboardKey.enter, option: true);
    expect(chat.state.open.value.thread, 'thread-1');
    await chat.open('thread-2');
    sending.complete();
    await tester.pumpAndSettle();
    expect(chat.state.open.value.thread, 'thread-2');
    expect(ChatBench.actionsOf(first), ['send Run the build']);
  });

  testWidgets('⌘⏎ stays on a thread whose send fails, and on one opened '
      'meanwhile', (tester) async {
    final chat = await showTwoThreads(tester);
    chat.session.failures['send'] = 'the host is busy';
    await chat.type('Run the build');
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.state.open.value.thread, 'thread-1');
    expect(chat.draft.text, 'Run the build');

    chat.session.failures.clear();
    final sending = chat.session.gates['send'] = Completer<void>();
    await chat.press(LogicalKeyboardKey.enter);
    chat.state.newSession(start: (address: null, root: '/work/other'));
    sending.complete();
    await tester.pumpAndSettle();
    expect(chat.state.thread.startRoot.value, '/work/other');
  });

  testWidgets('⌘⏎ without a prompt sends the first queued message where '
      'messages queue', (tester) async {
    final chat = await showChat(
      tester,
      chat: ChatSettingsController(
        const ChatSettings(followUp: FollowUp.queue),
      ),
      transcript: [userMessage(1, 'Run the build')],
      turns: [
        runningTurn(1),
        queuedTurn(2, 'Then the tests'),
        queuedTurn(3, 'Then the docs'),
      ],
    );
    await tap(tester, chat.composer);
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.actions, ['send now 2']);
  });
}
