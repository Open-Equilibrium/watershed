import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show SourcePlatform;
import 'package:liquid/src/workspace/workspace_state.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';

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

    await dragFilesTo(tester, inChat(tester));
    expectOne(overlay);
    await nativeDrop(tester, 'exited', null);
    expectNone(overlay);

    await dragFilesTo(tester, inChat(tester));
    await tester.runAsync(
      () => nativeDrop(tester, 'performOperation', [file.path]),
    );
    final attached = find.text('notes.txt');
    await answer(
      tester,
      'The dropped file',
      () => attached.evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    expectNone(overlay);
    expectOne(attached);
    expect(chat.state.composerDrafts.attachments.items, hasLength(1));

    final more = File('${folder.path}/more.txt')..writeAsStringSync('de');
    final read = readClipboard;
    addTearDown(() => readClipboard = read);
    readClipboard = () async => Pasted(
      image: .fromList([1, 2, 3]),
      files: ['${folder.path}/gone.txt', '/dev/null', more.path],
    );
    await tap(tester, chat.composer);
    await tester.runAsync(() async {
      await tester.sendKeyDownEvent(.metaLeft);
      await tester.sendKeyEvent(.keyV);
      await tester.sendKeyUpEvent(.metaLeft);
    });
    final attachments = chat.state.composerDrafts.attachments;
    await answer(tester, 'The paste', () => attachments.items.length > 2);
    await tester.pumpAndSettle();
    expect(attachments.items.map((item) => item.name), [
      'notes.txt',
      'Pasted image.png',
      'more.txt',
    ]);
  });

  testWidgets('a thread on another computer takes files, never a folder', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await chat.state.addHost('studio', FakeAgentHost()..environment = 'studio');
    await chat.state.openThread('thread-1', address: 'studio', root: acmeRoot);
    await tester.pumpAndSettle();
    expectNone(ChatBench.attach);
    expectOne(find.byTooltip('Attach files'));
    chat.state.attachPaths.value = [Directory.systemTemp.path];
    await tester.pumpAndSettle();
    expectText(
      'Folders can only be referenced on a server running on this computer',
    );
    expect(chat.draft.text, isEmpty);
  });

  testWidgets('a picked folder is mentioned at the caret', (tester) async {
    final chat = await showChat(tester);
    final pickFolder = SourcePlatform.pickFolder;
    addTearDown(() => SourcePlatform.pickFolder = pickFolder);
    SourcePlatform.pickFolder = () async => '/work/docs';
    await chat.type('Read and list');
    chat.draft.selection = const .collapsed(offset: 4);
    await tap(tester, ChatBench.attach);
    await tap(tester, find.text('Folder…'));
    expect(chat.draft.text, 'Read @/work/docs  and list');
  });

  testWidgets('a file dropped on the sidebar does not become a project', (
    tester,
  ) async {
    final chat = await showChat(
      tester,
      open: null,
      size: const Size(1200, 800),
      threads: [threadOf('one', title: 'Fix login')],
    );
    await dragFilesTo(tester, tester.getCenter(find.text('Fix login')));
    expectOne(find.text('Drop folders to add projects'));
    await nativeDrop(tester, 'performOperation', ['/nowhere/notes.txt']);
    await tester.pumpAndSettle();
    expect(
      chat.host.calls.where((call) => call.startsWith('add project')),
      isEmpty,
    );
  });

  testWidgets('the chat takes no files beside it, while a question waits or '
      'under another page', (tester) async {
    final chat = await showChat(tester);
    await chat.openPanel('Files');
    final beside = tester.getRect(find.byType(ChatView)).topRight;
    await dragFilesTo(tester, beside + const Offset(60, 200));
    expectNone(overlay);
    await nativeDrop(tester, 'exited', null);

    await chat.press(.keyU);
    await dragFilesTo(tester, inChat(tester));
    expectNone(overlay);
    await nativeDrop(tester, 'exited', null);

    await showChat(
      tester,
      requests: [
        questionsOf('q1', [questionOf('q', 'Which one?')]),
      ],
    );
    await dragFilesTo(tester, inChat(tester));
    expectNone(overlay);
    await nativeDrop(tester, 'exited', null);
  });
}
