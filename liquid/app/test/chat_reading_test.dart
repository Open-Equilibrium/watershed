import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/agent/held_list.dart';
import 'package:liquid/src/agent/turn_rows.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _toEnd = find.byKey(const Key('scroll to end'));
final _streamed = item(900, BridgeItemKind.assistantMessage);

void main() {
  setUp(readPlainMarkdown);

  Future<ChatBench> showRunning(
    WidgetTester tester, {
    List<BridgeTranscriptItem> last = const [],
    List<BridgeRequest> requests = const [],
  }) => showChat(
    tester,
    transcript: [
      for (var n = 1; n <= 40; n++) userMessage(n, 'Message $n'),
      ...last,
      chatItem(_streamed, 40, 'Working on it.'),
    ],
    turns: [runningTurn(40)],
    requests: requests,
  );

  Future<void> streamMore(
    ChatBench chat, [
    String text = '\n\nMore\n\ntext\n\nfollows.',
  ]) => chat.emit(BridgeEventKind.contentDelta, item: _streamed, text: text);

  Future<void> addRow(ChatBench chat) => chat.emit(
    BridgeEventKind.itemStarted,
    turn: 40,
    item: item(901, BridgeItemKind.assistantMessage),
    text: '',
  );

  void Function(String after, [double moved]) holding(
    WidgetTester tester,
    Finder read,
  ) {
    final top = tester.getTopLeft(read).dy;
    return (after, [moved = 0]) => expect(
      tester.getTopLeft(read).dy,
      moreOrLessEquals(top + moved, epsilon: 0.5),
      reason: after,
    );
  }

  testWidgets('Scroll to end floats 4 points above a composer of any height, '
      'covers no row, says what the thread waits on and returns to the end', (
    tester,
  ) async {
    final chat = await showRunning(
      tester,
      last: [for (var n = 0; n < 3; n++) command(500 + n, 40, 'npm test $n')],
      requests: [approvalOf('a1')],
    );
    expectNone(_toEnd);
    for (final draft in ['', List.filled(12, 'line').join('\n')]) {
      await chat.type(draft);
      await chat.wheel(-12);
      final button = tester.getRect(_toEnd);
      expect(
        tester.getRect(find.byType(InputCard)).top - button.bottom,
        moreOrLessEquals(4),
      );
      expect(
        button.overlaps(
          tester.getRect(find.text('Working on it.', findRichText: true)),
        ),
        isFalse,
      );
    }
    expectOne(
      find.descendant(
        of: _toEnd,
        matching: find.text('· Waiting for approval'),
      ),
    );
    await tap(tester, _toEnd);
    expectNone(_toEnd);
  });

  testWidgets('the row being read stays where it is while the turn goes on, '
      'scrolled up a little or far', (tester) async {
    for (final (wheeled, read) in [
      (-200.0, 'Message 36'),
      (-1200.0, 'Message 24'),
    ]) {
      final chat = await showRunning(tester);
      await chat.wheel(wheeled);
      final expectHeld = holding(tester, find.text(read));
      await streamMore(chat);
      expectHeld('a reply grew');
      await addRow(chat);
      expectHeld('a row arrived');
      await chat.setTurns([turnOf(40, status: BridgeTurnStatus.aborted)]);
      expectHeld('the working row went away');
      await chat.setTurns([runningTurn(40)]);
      expectHeld('the working row appeared');
      await chat.wheel(-40);
      expectHeld('the wheel turned', 40);
      await tap(tester, _toEnd);
      expectOne(find.byType(WorkingRow));
    }
  });

  testWidgets('scrolling back over a reply that grew unseen moves the rows by '
      'what the wheel turns', (tester) async {
    final chat = await showRunning(tester);
    await chat.wheel(-1200);
    for (var times = 0; times < 6; times++) {
      await streamMore(chat);
    }
    for (var turned = 0; turned < 11; turned++) {
      final expectHeld = holding(
        tester,
        [
          for (var n = 40; n > 0; n--)
            if (find.text('Message $n').hitTestable() case final found
                when found.evaluate().isNotEmpty &&
                    tester.getTopLeft(found).dy > 200)
              found,
        ].last,
      );
      await chat.wheel(100);
      expectHeld('the wheel turned', -100);
    }
  });

  testWidgets('a reply taller than the view keeps the line being read where it '
      'is as text follows it', (tester) async {
    final chat = await showRunning(tester);
    await streamMore(
      chat,
      [for (var n = 0; n < 80; n++) '\n\nLine $n.'].join(),
    );
    await chat.wheel(-400);
    final expectHeld = holding(
      tester,
      find.text('Line 60.', findRichText: true),
    );
    await streamMore(chat);
    expectHeld('text followed');
  });

  testWidgets('queueing a message leaves the row being read where it is, and '
      'sending one returns to the end', (tester) async {
    final chat = await showRunning(tester);
    await chat.wheel(-200);
    final expectHeld = holding(tester, find.text('Message 36'));
    await chat.type('Later');
    await chat.press(LogicalKeyboardKey.enter);
    expectHeld('a message was queued');
    await chat.enter('Go on');
    expectNone(_toEnd);
    expect(chat.actions, ['send Later', 'steer Go on']);
  });

  testWidgets('a jump to a prompt, from the minimap or from find, shows it and '
      'holds it while text arrives', (tester) async {
    final chat = await showRunning(tester);
    Future<void> expectShown(String prompt) async {
      final shown = find.descendant(
        of: find.byType(HeldList),
        matching: find.text(prompt),
      );
      final view = tester.getRect(find.byType(ChatView));
      expect(view.contains(tester.getCenter(shown)), isTrue);
      final expectHeld = holding(tester, shown);
      await streamMore(chat);
      await addRow(chat);
      expectHeld('text arrived');
    }

    await tap(tester, find.byKey(const Key('minimap mark')).at(4));
    await expectShown('Message 5');
    await chat.press(LogicalKeyboardKey.keyF);
    await tester.enterText(
      find.descendant(
        of: find.byType(DocumentFind),
        matching: find.byType(TextField),
      ),
      'Message 20',
    );
    await tester.pumpAndSettle();
    await expectShown('Message 20');
  });

  testWidgets('at the end the view follows the newest text, also when a reply '
      'getting shorter brings it back there', (tester) async {
    final chat = await showRunning(tester);
    final working = find.byType(WorkingRow);
    final expectHeld = holding(tester, working);
    await streamMore(chat);
    expectHeld('text arrived');
    await chat.wheel(-10);
    expectOne(_toEnd);
    chat.session.emit(
      event(BridgeEventKind.itemCompleted, 9, item: _streamed, text: 'Done.'),
    );
    await tester.pump();
    await tester.pump();
    expectHeld('the reply got shorter');
    await tester.pumpAndSettle();
    expectNone(_toEnd);
    await addRow(chat);
    expectNone(_toEnd);
  });
}
