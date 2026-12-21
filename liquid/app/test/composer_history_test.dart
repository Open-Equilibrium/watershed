import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_attachments.dart';
import 'package:liquid/src/agent/mention_menu.dart';
import 'package:liquid/src/rust/api/events.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  Future<void> up(WidgetTester tester) =>
      key(tester, LogicalKeyboardKey.arrowUp);
  Future<void> down(WidgetTester tester) =>
      key(tester, LogicalKeyboardKey.arrowDown);

  Future<ChatBench> show(WidgetTester tester) async {
    final chat = await showChat(
      tester,
      transcript: [
        userMessage(1, 'First prompt'),
        userMessage(2, 'Same again\nand a second line'),
        userMessage(3, 'Same again\nand a second line'),
        chatItem(
          item(41, BridgeItemKind.userMessage, ended: true, routine: 'nightly'),
          4,
          'From a routine',
        ),
        userMessage(5, attachmentOnlyPrompt),
        userMessage(6, '/review it'),
      ],
    );
    await tap(tester, chat.composer);
    return chat;
  }

  testWidgets('the arrow keys walk through the thread’s earlier prompts and '
      'back to the empty composer', (tester) async {
    final chat = await show(tester);
    await up(tester);
    expect(chat.draft.text, '/review it');
    expectNone(find.byType(MentionMenu));
    await up(tester);
    expect(chat.draft.text, 'Same again\nand a second line');
    await up(tester);
    expect(chat.draft.text, 'Same again\nand a second line');
    await up(tester);
    expect(chat.draft.text, 'First prompt');
    await up(tester);
    expect(chat.draft.text, 'First prompt');
    await down(tester);
    await down(tester);
    expect(chat.draft.text, '/review it');
    await down(tester);
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a typed or edited draft keeps the arrow keys, also after the '
      'same thread is opened again', (tester) async {
    final chat = await show(tester);
    final first = chat.session;
    await chat.type('My own draft');
    await up(tester);
    expect(chat.draft.text, 'My own draft');

    await chat.type('');
    await up(tester);
    await chat.type('/review it now');
    await up(tester);
    expect(chat.draft.text, '/review it now');

    await chat.type('');
    for (var press = 0; press < 4; press++) {
      await up(tester);
    }
    expect(chat.draft.text, 'First prompt');
    await chat.open('thread-2');
    await chat.open('thread-1', first);
    expect(chat.draft.text, 'First prompt');
    await tap(tester, chat.composer);
    await down(tester);
    expect(chat.draft.text, 'First prompt');
  });
}
