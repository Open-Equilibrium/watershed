import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

Future<void> _native(WidgetTester tester, String method, Object? args) async {
  await tester.binding.defaultBinaryMessenger.handlePlatformMessage(
    'desktop_drop',
    const StandardMethodCodec().encodeMethodCall(MethodCall(method, args)),
    (_) {},
  );
  await tester.pump();
}

Future<void> _dragTo(WidgetTester tester, Offset at) async {
  await _native(tester, 'entered', [at.dx, at.dy]);
  await _native(tester, 'updated', [at.dx, at.dy]);
}

void main() {
  setUp(readPlainMarkdown);

  final overlay = find.text('Drop files to attach');

  Offset inChat(WidgetTester tester) =>
      tester.getRect(find.byType(ChatView)).topCenter + const Offset(0, 80);

  testWidgets('files dropped anywhere on the chat are attached, and the chat '
      'says so while they are over it', (tester) async {
    final chat = await showChat(
      tester,
      transcript: [userMessage(1, 'Run the build')],
    );
    final folder = Directory.systemTemp.createTempSync('chat-drop');
    addTearDown(() => folder.deleteSync(recursive: true));
    final file = File('${folder.path}/notes.txt')..writeAsStringSync('abc');

    await _dragTo(tester, inChat(tester));
    expectOne(overlay);
    await _native(tester, 'exited', null);
    expectNone(overlay);

    await _dragTo(tester, inChat(tester));
    await tester.runAsync(() async {
      await _native(tester, 'performOperation', [file.path]);
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pumpAndSettle();
    expectNone(overlay);
    expectOne(find.text('notes.txt'));
    expect(chat.state.composerDrafts.attachments.items, hasLength(1));
  });

  testWidgets('the chat takes no files beside it, while a question waits or '
      'under another page', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Files');
    final beside = tester.getRect(find.byType(ChatView)).topRight;
    await _dragTo(tester, beside + const Offset(60, 200));
    expectNone(overlay);
    await _native(tester, 'exited', null);

    await chat.press(LogicalKeyboardKey.keyU);
    await _dragTo(tester, inChat(tester));
    expectNone(overlay);
    await _native(tester, 'exited', null);

    await showChat(
      tester,
      requests: [
        questionsOf('q1', [questionOf('q', 'Which one?')]),
      ],
    );
    await _dragTo(tester, inChat(tester));
    expectNone(overlay);
    await _native(tester, 'exited', null);
  });
}
