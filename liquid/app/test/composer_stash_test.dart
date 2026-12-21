import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'focus_kit.dart';

class _Files implements StashFiles {
  final kept = <String, List<Uint8List>>{};
  Completer<void>? writing;

  @override
  Future<void> write(String id, List<Uint8List> files) async {
    kept[id] = files;
    await writing?.future;
  }

  @override
  Future<List<Uint8List>> read(String id, int count) async => kept[id]!;

  @override
  Future<void> delete(String id) async => kept.remove(id);
}

void main() {
  setUp(readPlainMarkdown);

  final badge = find.byKey(const Key('stash badge'));

  Future<void> stash(ChatBench chat, [String? prompt]) async {
    if (prompt != null) await chat.type(prompt);
    await chat.press(LogicalKeyboardKey.keyS);
  }

  void pick(List<String> names) {
    final pickFiles = MediaPlatform.pickFiles;
    MediaPlatform.pickFiles = () async => [
      for (final name in names)
        MediaSource.bytes(name, Uint8List.fromList([1, 2, 3])),
    ];
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
  }

  void pickNotes() => pick(['notes.txt']);

  List<String> attached(ChatBench chat) => [
    for (final item in chat.state.composerDrafts.attachments.items) item.name,
  ];

  testWidgets('⌘S sets the prompt and its files aside, and in an empty '
      'composer of any thread brings the only one back', (tester) async {
    pickNotes();
    final chat = await showTwoThreads(tester);
    final files = chat.state.stash.files = _Files();
    expectNone(badge);
    await chat.attachFiles();
    await stash(chat, 'Plan the release');
    expect(chat.draft.text, isEmpty);
    expectNone(find.text('notes.txt'));
    expect(files.kept.values.single, [
      [1, 2, 3],
    ]);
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
    expect(files.kept, isEmpty);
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

  testWidgets('deleting a stashed prompt deletes its files', (tester) async {
    pickNotes();
    final chat = await showChat(tester);
    final files = chat.state.stash.files = _Files();
    await chat.attachFiles();
    await stash(chat, 'Plan the release');
    expect(files.kept, hasLength(1));
    await tap(tester, badge);
    await chat.press(LogicalKeyboardKey.backspace);
    expect(files.kept, isEmpty);
    expectNone(badge);
  });

  testWidgets('a stashed prompt whose files do not all fit stays in the stash '
      'and leaves the composer as it is', (tester) async {
    pick(['one.txt', 'two.txt']);
    final chat = await showChat(tester);
    final files = chat.state.stash.files = _Files();
    await chat.attachFiles();
    await stash(chat, 'Plan the release');

    pick([for (var index = 0; index < 99; index++) '$index.txt']);
    await chat.attachFiles();
    await chat.type('My draft');
    await tap(tester, badge);
    await tap(tester, find.text('Plan the release'));
    expectOne(find.text('You can attach up to 100 files per message.'));
    expect(chat.draft.text, 'My draft');
    expect(attached(chat), hasLength(99));
    expect(chat.state.stash.value.single.prompt, 'Plan the release');
    expect(files.kept.values.single, hasLength(2));
  });

  testWidgets('⌘S while a message is being sent leaves its files alone and '
      'stashes only what came after', (tester) async {
    pickNotes();
    final chat = await showChat(tester);
    await stash(chat, 'Next step');
    await chat.attachFiles();
    final sending = chat.session.gates['send'] = Completer<void>();
    await chat.submit('Plan the release');
    await stash(chat);
    expect(chat.draft.text, 'Next step');
    await stash(chat);
    expect(chat.draft.text, isEmpty);
    expect(chat.state.stash.value.single.files, isEmpty);
    expect(attached(chat), ['notes.txt']);
    expect(chat.host.discarded, isEmpty);

    sending.complete();
    await tester.pumpAndSettle();
    expect(attached(chat), isEmpty);
    expect(chat.host.discarded, isEmpty);
    expect(chat.actions.single, startsWith('send Plan the release attachme'));
  });

  testWidgets('a message sent while another is on its way leaves out the '
      'other’s files, which a failed send gives back', (tester) async {
    pickNotes();
    final chat = await showChat(tester);
    await chat.attachFiles();
    final first = chat.session.gates['send'] = Completer<void>();
    await chat.submit('Plan the release');
    expect(chat.submitButton.onPressed, isNull);
    await key(tester, LogicalKeyboardKey.enter);
    await chat.submit('Then the tests');
    expect(chat.actions, [
      'send Plan the release attachments=att-1',
      'send Then the tests',
    ]);

    chat.session.failures['send'] = 'the host is busy';
    first.complete();
    await tester.pumpAndSettle();
    expect(chat.draft.text, 'Plan the release');
    chat.session.failures.clear();
    await chat.submit();
    expect(chat.actions.last, startsWith('send Plan the release attachme'));
    expect(attached(chat), isEmpty);
  });

  testWidgets('⏎ pressed again while a new thread starts sends its files '
      'once', (tester) async {
    pickNotes();
    final chat = await showChat(tester, open: null);
    await chat.attachFiles();
    final starting = chat.host.gates['start'] = Completer<void>();
    await chat.enter('Plan the release');
    await key(tester, LogicalKeyboardKey.enter);
    await stash(chat);
    expect(chat.state.stash.value, isEmpty);
    expect(attached(chat), ['notes.txt']);

    starting.complete();
    await tester.pumpAndSettle();
    expect(
      chat.host.calls.where((call) => call.startsWith('start ')),
      hasLength(1),
    );
    expect(attached(chat), isEmpty);
    expect(chat.draft.text, isEmpty);
    expect(chat.host.discarded, isEmpty);
  });

  testWidgets('files sent while they are being stashed stay with the message', (
    tester,
  ) async {
    pickNotes();
    final chat = await showChat(tester);
    final files = chat.state.stash.files = _Files();
    await chat.attachFiles();
    await tap(tester, chat.composer);
    files.writing = Completer<void>();
    await stash(chat);
    final sending = chat.session.gates['send'] = Completer<void>();
    await chat.submit();
    files.writing!.complete();
    await tester.pumpAndSettle();
    expect(attached(chat), ['notes.txt']);
    expect(chat.host.discarded, isEmpty);
    expect(chat.state.stash.value, isEmpty);
    expect(files.kept, isEmpty);
    sending.complete();
    await tester.pumpAndSettle();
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
