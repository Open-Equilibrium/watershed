import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_settings.dart';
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
      turns: [runningTurn(1), queuedTurn(2, 'Then the tests')],
    );
    await tap(tester, chat.composer);
    await chat.press(LogicalKeyboardKey.enter);
    expect(chat.actions.single, contains('2'));
  });
}
