import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/found_text.dart';
import 'package:liquid/src/rust/api/events.dart';
import 'package:liquid/src/rust/api/thread.dart';
import 'package:liquid/src/workspace/document_find.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  Future<void> search(ChatBench chat, String query) async {
    await chat.tester.enterText(
      find.byKey(const Key('document find field')),
      query,
    );
    await chat.tester.pumpAndSettle();
  }

  Rect active(WidgetTester tester) {
    final place = tester
        .widgetList<FoundText>(find.byType(FoundText))
        .map((found) => found.place)
        .first;
    final text = tester.renderObject<RenderParagraph>(
      find.descendant(
        of: find.byKey(place.key),
        matching: find.byType(RichText),
      ),
    );
    final range = place.range;
    final box = text.getBoxesForSelection(
      TextSelection(baseOffset: range.start, extentOffset: range.end),
    );
    return MatrixUtils.transformRect(
      text.getTransformTo(null),
      box.first.toRect(),
    );
  }

  void expectSeen(WidgetTester tester) => expect(
    tester.getRect(find.byType(ChatView)).contains(active(tester).center),
    isTrue,
  );

  testWidgets('find counts every match, steps through them around the ends and '
      'unfolds what hides one', (tester) async {
    final chat = await showChat(
      tester,
      size: const Size(1600, 600),
      transcript: [
        userMessage(
          1,
          [for (var n = 0; n < 60; n++) 'Line $n', 'A needle'].join('\n'),
        ),
        reply(1, 'An interim needle'),
        command(920, 1, 'npm test'),
        chatItem(
          item(921, BridgeItemKind.assistantMessage, ended: true),
          1,
          'Needle one, needle two',
        ),
        for (var turn = 2; turn < 20; turn++) ...[
          userMessage(turn, 'Message $turn'),
          reply(turn, 'Answer $turn'),
        ],
      ],
      turns: [for (var turn = 1; turn < 20; turn++) turnOf(turn)],
    );
    expectNone(find.text('An interim needle', findRichText: true));
    await chat.press(LogicalKeyboardKey.keyF);
    final bar = tester.widget<DocumentFind>(find.byType(DocumentFind));
    expect((bar.hint, bar.label), ('Find in thread', ''));

    await search(chat, 'NEEDLE');
    for (final label in ['1/4', '2/4', '3/4', '4/4', '1/4']) {
      expectOne(find.text(label));
      expectSeen(tester);
      await tap(tester, find.byTooltip('Next match'));
    }
    await tap(tester, find.byTooltip('Previous match'));
    await tap(tester, find.byTooltip('Previous match'));
    expectOne(find.text('4/4'));
    expectOne(find.text('An interim needle', findRichText: true));

    await search(chat, 'nowhere');
    expectOne(find.text('0/0'));
    await tap(tester, find.byTooltip('Close find'));
    expectNone(find.byType(DocumentFind));
  });

  testWidgets('find starts where the reader is and counts what arrives', (
    tester,
  ) async {
    final streamed = item(900, BridgeItemKind.assistantMessage);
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
      turns: [turnOf(30, status: BridgeTurnStatus.running)],
    );
    await chat.press(LogicalKeyboardKey.keyF);
    await tester.enterText(
      find.byKey(const Key('document find field')),
      'needle',
    );
    await tester.pumpAndSettle();
    final label = tester.widget<DocumentFind>(find.byType(DocumentFind)).label;
    expect(int.parse(label.split('/').first), greaterThan(20));
    expect(label, endsWith('/29'));
    await chat.emit(
      BridgeEventKind.contentDelta,
      item: streamed,
      text: ' on a needle',
    );
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      tester.widget<DocumentFind>(find.byType(DocumentFind)).label,
      '${label.split('/').first}/30',
    );
  });
}
