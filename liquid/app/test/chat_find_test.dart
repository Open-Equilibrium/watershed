import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';

void main() {
  setUp(readPlainMarkdown);

  testWidgets('find starts where the reader is and counts what arrives', (
    tester,
  ) async {
    final streamed = item(900, .assistantMessage);
    final chat = await showChat(
      tester,
      size: const Size(1600, 600),
      transcript: [
        for (var turn = 1; turn < 30; turn++) ...[
          userMessage(turn, 'Message $turn'),
          reply(turn, 'needle $turn'),
        ],
        userMessage(30, 'Go on'),
        chatItem(streamed, 30, 'Working'),
      ],
      turns: [turnOf(30, status: .running)],
    );
    await chat.press(.keyF);
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'needle',
    );
    await tester.pumpAndSettle();
    final label = tester.widget<DocumentFind>(find.byType(DocumentFind)).label;
    expect(int.parse(label.split('/').first), greaterThan(20));
    expect(label, endsWith('/29'));
    await chat.emit(.contentDelta, item: streamed, text: ' on a needle');
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      tester.widget<DocumentFind>(find.byType(DocumentFind)).label,
      '${label.split('/').first}/30',
    );
  });
}
