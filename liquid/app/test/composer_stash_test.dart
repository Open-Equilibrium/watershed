import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

void main() {
  setUp(readPlainMarkdown);

  final badge = find.byKey(const Key('stash badge'));

  Future<void> stash(ChatBench chat, [String? prompt]) async {
    if (prompt != null) await chat.type(prompt);
    await chat.press(LogicalKeyboardKey.keyS);
  }

  void pickNotes() {
    final pickFiles = MediaPlatform.pickFiles;
    MediaPlatform.pickFiles = () async => [
      MediaSource.bytes('notes.txt', Uint8List.fromList([1, 2, 3])),
    ];
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
  }

  testWidgets('⌘S sets the prompt and its files aside, and in an empty '
      'composer of any thread brings the only one back', (tester) async {
    pickNotes();
    final chat = await showTwoThreads(tester);
    expectNone(badge);
    await chat.attachFiles();
    await stash(chat, 'Plan the release');
    expect(chat.draft.text, isEmpty);
    expectNone(find.text('notes.txt'));
    expect(find.descendant(of: badge, matching: find.text('1')), findsOne);
    expect(
      tester.getSemantics(badge),
      isSemantics(label: 'Stashed prompts: 1. Open stash.'),
    );

    await chat.open('thread-2');
    await tap(tester, chat.composer);
    await stash(chat);
    expect(chat.draft.text, 'Plan the release');
    expectOne(find.text('notes.txt'));
    expectNone(badge);
    await chat.submit();
    expect(chat.actions.single, startsWith('send Plan the release attachme'));
  });

  testWidgets('the stash opens in an empty composer, newest first; keys move, '
      'delete and restore, and Escape closes it', (tester) async {
    final chat = await showChat(tester);
    await tap(tester, chat.composer);
    await stash(chat);
    expectOne(find.text('Nothing stashed yet.'));
    await key(tester, LogicalKeyboardKey.escape);
    expectNone(find.text('Nothing stashed yet.'));

    for (final prompt in ['First', 'Second', 'Third']) {
      await stash(chat, prompt);
    }
    await stash(chat);
    expect(chat.state.stash.value.map((entry) => entry.prompt), [
      'Third',
      'Second',
      'First',
    ]);
    await key(tester, LogicalKeyboardKey.arrowDown);
    await chat.press(LogicalKeyboardKey.backspace);
    expectNone(find.text('Second'));
    await key(tester, LogicalKeyboardKey.enter);
    expect(chat.draft.text, 'First');
    expectNone(find.text('Third'));

    await tap(tester, badge);
    await tap(tester, find.text('Third'));
    expect(chat.draft.text, 'First\n\nThird');
  });

  testWidgets('a prompt whose files failed to upload stays in the composer', (
    tester,
  ) async {
    pickNotes();
    final chat = await showChat(
      tester,
      prepare: (host) => host.failures['upload notes.txt'] = 'offline',
    );
    await chat.attachFiles();
    await stash(chat, 'Plan the release');
    expectOne(
      find.text(
        'Retry or remove failed file uploads before stashing this prompt',
      ),
    );
    expect(chat.draft.text, 'Plan the release');
  });

  testWidgets('a full stash leaves the composer as it is', (tester) async {
    final chat = await showChat(tester);
    chat.state.stash.value = [
      for (var index = 0; index < PromptStash.most; index++)
        StashedPrompt(id: '$index', stashedMs: 0, prompt: 'Prompt $index'),
    ];
    await stash(chat, 'One more');
    expectOne(find.textContaining('The stash holds 100 prompts.'));
    expect(chat.draft.text, 'One more');
  });

  test('stashed prompts and their files survive a restart', () async {
    final folder = Directory.systemTemp.createTempSync('stash');
    addTearDown(() => folder.deleteSync(recursive: true));
    Map<String, Object?>? saved;
    PromptStash open() => PromptStash()
      ..files = StashFolder(folder.path)
      ..restore(saved)
      ..saveTo = (json) async => saved = json;
    await open().add('Plan', [
      (file: (name: 'a.png', image: true), bytes: Uint8List.fromList([7])),
    ], DateTime(2026));

    final reopened = open();
    final entry = reopened.value.single;
    expect(entry.prompt, 'Plan');
    expect((await reopened.read(entry)).single.bytes, [7]);
    await reopened.delete(entry);
    expect(folder.listSync(), isEmpty);
  });

  test('a saved stash cannot name a folder outside its own', () {
    final stash = PromptStash()
      ..restore({
        'prompts': [
          {'id': '../../x', 'stashedMs': 1, 'prompt': 'x', 'files': <Object>[]},
        ],
      });
    expect(stash.value, isEmpty);
  });
}
