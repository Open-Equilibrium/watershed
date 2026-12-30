import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/controls.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

final _toEnd = find.byKey(const Key('scroll to end'));
final _streamed = item(900, .assistantMessage);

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
}
