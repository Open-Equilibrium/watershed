import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/chat_view.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/workspace_state.dart' show SourcePlatform;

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

  testWidgets('a folder, dropped or picked, is mentioned at the caret', (
    tester,
  ) async {
    final chat = await showChat(tester);
    final folder = Directory.systemTemp.createTempSync('chat-drop');
    addTearDown(() => folder.deleteSync(recursive: true));
    await chat.type('Read and list');
    chat.draft.selection = const TextSelection.collapsed(offset: 4);
    await _dragTo(tester, inChat(tester));
    await _native(tester, 'performOperation', [folder.path]);
    await tester.pumpAndSettle();
    expect(chat.draft.text, 'Read @${folder.path}  and list');
    expect(chat.state.composerDrafts.attachments.items, isEmpty);

    final pickFolder = SourcePlatform.pickFolder;
    addTearDown(() => SourcePlatform.pickFolder = pickFolder);
    SourcePlatform.pickFolder = () async => '/work/docs';
    await chat.type('');
    await tap(tester, ChatBench.attach);
    await tap(tester, find.text('Folder…'));
    expect(chat.draft.text, '@/work/docs ');

    SourcePlatform.pickFolder = () => throw StateError('no panel');
    await tap(tester, ChatBench.attach);
    await tap(tester, find.text('Folder…'));
    expectOne(find.text('Couldn’t open the folder picker'));
  });

  testWidgets('⌘V in the composer attaches a pasted image and files, and '
      'mentions a folder', (tester) async {
    final chat = await showChat(tester);
    final folder = Directory.systemTemp.createTempSync('chat-paste');
    addTearDown(() => folder.deleteSync(recursive: true));
    final docs = Directory('${folder.path}/docs')..createSync();
    final notes = File('${folder.path}/notes.txt')..writeAsStringSync('abc');
    final read = readClipboard;
    addTearDown(() => readClipboard = read);
    readClipboard = () async => Pasted(
      image: Uint8List.fromList([1, 2, 3]),
      files: [notes.path, docs.path],
    );
    await tap(tester, chat.composer);
    await tester.runAsync(() async {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await Future<void>.delayed(const Duration(milliseconds: 50));
    });
    await tester.pumpAndSettle();
    expect(
      chat.state.composerDrafts.attachments.items.map((item) => item.name),
      ['Pasted image.png', 'notes.txt'],
    );
    expectOne(find.text('notes.txt'));
    expect(chat.draft.text, '@${docs.path} ');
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
    expectOne(
      find.text(
        'Folders can only be referenced on a server running on this computer',
      ),
    );
    expect(chat.draft.text, isEmpty);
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
