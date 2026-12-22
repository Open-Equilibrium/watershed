import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_stash.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/session/session_state.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';

class _SlowFile extends Fake implements File {
  _SlowFile(this.reading);

  final Future<void>? Function() reading;

  @override
  Future<Uint8List> readAsBytes() async {
    await reading();
    return Uint8List.fromList([1, 2, 3]);
  }
}

final class _SlowFiles extends IOOverrides {
  Completer<void>? reading;

  @override
  File createFile(String path) => path == '/work/notes.txt'
      ? _SlowFile(() => reading?.future)
      : super.createFile(path);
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
    expectNone(badge);
    await chat.attachFiles();
    await stash(chat, 'Plan the release');
    expect(chat.draft.text, isEmpty);
    expectNone(find.text('notes.txt'));
    expect(chat.state.stash.value.single.files.single.bytes, [1, 2, 3]);
    expect(chat.host.discarded, ['att-1']);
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

  testWidgets('a stashed prompt whose files do not all fit stays in the stash '
      'and leaves the composer as it is', (tester) async {
    pick(['one.txt', 'two.txt']);
    final chat = await showChat(tester);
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
    final kept = chat.state.stash.value.single;
    expect(kept.prompt, 'Plan the release');
    expect(kept.files, hasLength(2));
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
    final files = _SlowFiles();
    IOOverrides.global = files;
    addTearDown(() => IOOverrides.global = null);
    final pickFiles = MediaPlatform.pickFiles;
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
    MediaPlatform.pickFiles = () async => const [
      MediaSource.file('notes.txt', '/work/notes.txt', 3),
    ];
    final chat = await showChat(tester);
    await chat.attachFiles();
    await tap(tester, chat.composer);
    files.reading = Completer<void>();
    await stash(chat);
    final sending = chat.session.gates['send'] = Completer<void>();
    await chat.submit();
    files.reading!.complete();
    await tester.pumpAndSettle();
    expect(attached(chat), ['notes.txt']);
    expect(chat.host.discarded, isEmpty);
    expect(chat.state.stash.value, isEmpty);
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
        StashedPrompt(stashedMs: 0, prompt: 'Prompt $index'),
    ];
    await stash(chat, 'One more');
    expectOne(find.textContaining('The stash holds 100 prompts.'));
    expect(chat.draft.text, 'One more');
  });

  testWidgets('without the keychain ⌘S says why and leaves the prompt and its '
      'files in the composer', (tester) async {
    pickNotes();
    final store = FakePrivateText();
    Object? locked = 'the keychain is locked';
    final chat = await showChat(
      tester,
      privateText: PrivateText(
        () async => locked == null ? store : throw locked,
      ),
    );
    await chat.attachFiles();
    await stash(chat, 'Plan the release');
    expectOne(find.textContaining('the keychain is locked'));
    expect(chat.draft.text, 'Plan the release');
    expect(attached(chat), ['notes.txt']);
    expectNone(badge);

    locked = null;
    store.failures['write'] = 'the disk is full';
    await stash(chat);
    expectOne(find.textContaining('the disk is full'));
    expect(chat.draft.text, 'Plan the release');
    expect(attached(chat), ['notes.txt']);

    store.failures.clear();
    await stash(chat);
    expect(chat.draft.text, isEmpty);
    expect(store.files, hasLength(1));
    store.failures['remove'] = 'the disk is away';
    await stash(chat);
    expect(chat.draft.text, 'Plan the release');
    expectOne(find.textContaining('may come back in the stash'));
  });

  testWidgets('⌘S that waited for the keychain does nothing to a composer that '
      'changed meanwhile', (tester) async {
    final keychain = Completer<void>();
    final old = StashedPrompt(stashedMs: 0, prompt: 'Old');
    final store = FakePrivateText({'stash-1': old.encode()});
    final chat = await showChat(
      tester,
      privateText: PrivateText(() async {
        await keychain.future;
        return store;
      }),
    );
    await stash(chat, 'Plan the release');
    await chat.submit();
    expect(chat.draft.text, isEmpty);
    keychain.complete();
    await tester.pumpAndSettle();
    expect(chat.draft.text, isEmpty);
    expect(store.files.keys, ['stash-1']);
  });

  testWidgets('a prompt too large with its files, or one more than the stash '
      'has room for, stays in the composer', (tester) async {
    final chat = await showChat(tester);
    final stashed = chat.state.stash;
    expect(stashed.refusal(PromptStash.mostBytes), isNull);
    expect(
      stashed.refusal(PromptStash.mostBytes + 1),
      contains('up to 100 MB per prompt with its files'),
    );
    final large = Uint8List(PromptStash.mostBytes);
    stashed.value = [
      for (final name in ['a.zip', 'b.zip'])
        StashedPrompt(
          stashedMs: 0,
          prompt: '',
          files: [(name: name, image: false, bytes: large)],
        ),
    ];
    await stash(chat, 'One more');
    expectOne(find.textContaining('The stash holds up to 200 MB.'));
    expect(chat.draft.text, 'One more');
    expect(stashed.value, hasLength(2));
  });

  const quote = AssistantCitation(
    environmentId: fakeEnvironment,
    threadId: 'thread-1',
    messageId: 'msg-1',
    text: 'Use the cache',
    start: 0,
    end: 13,
    prefix: '',
    suffix: '',
  );
  const other = BridgeThreadReference(
    environment: fakeEnvironment,
    thread: 'thread-2',
    title: 'Add tests',
  );
  const comment = BridgeReviewComment(
    sectionId: 'turn:1',
    sectionTitle: 'Turn 1',
    filePath: 'src/app.rs',
    startIndex: 2,
    endIndex: 3,
    rangeLabel: '+3 to +4',
    text: 'Rename this.',
    diff: '+let a = 1;',
    fenceLanguage: 'diff',
  );
  const annotation = BridgePreviewAnnotation(
    pageUrl: 'http://localhost:3000/pricing',
    pageTitle: 'Pricing',
    comment: 'Make this larger',
    elements: [
      BridgePreviewElement(
        id: 'element-1',
        selector: 'main > button',
        tagName: 'BUTTON',
        htmlPreview: '<button>Start</button>',
        styles: 'font-size: 16px',
        rect: BridgePreviewRect(x: 10, y: 20.5, width: 80, height: 32),
      ),
    ],
    regionCount: 1,
    strokeCount: 2,
    screenshot: 'page.png',
    styleChanges: [
      BridgeStyleChange(
        targetId: 'element-1',
        property: 'gap',
        previousValue: '',
        value: '8px',
      ),
    ],
  );

  void addContext(ChatBench chat) {
    final thread = chat.state.thread;
    chat.state.composerDrafts.replyTo(quote);
    thread.diff.comments.value = [comment];
    thread.intent.threads.value = [other];
    thread.annotate(
      annotation,
      send: false,
      screenshot: Uint8List.fromList([7, 8]),
    );
  }

  testWidgets('⌘S takes the pending reply, review comments and Browser '
      'annotations along; the reply returns only to its own thread', (
    tester,
  ) async {
    final chat = await showTwoThreads(tester);
    final drafts = chat.state.composerDrafts;
    addContext(chat);
    await stash(chat, 'Plan the release');
    expect(drafts.reply, isNull);
    expect(chat.state.thread.diff.comments.value, isEmpty);
    expect(chat.state.thread.intent.threads.value, isEmpty);
    expect(chat.state.annotations.value, isEmpty);

    await stash(chat);
    expect(chat.draft.text, 'Plan the release');
    expect(drafts.reply?.messageId, 'msg-1');
    expect(chat.state.thread.diff.comments.value, [comment]);
    expect(chat.state.thread.intent.threads.value, [other]);
    final back = chat.state.annotations.value.single;
    expect(chat.state.screenshotOf(back), [7, 8]);

    await stash(chat);
    await chat.open('thread-2');
    await tap(tester, chat.composer);
    await stash(chat);
    expect(chat.draft.text, 'Plan the release');
    expect(drafts.reply, isNull);
    expect(chat.state.thread.diff.comments.value, [comment]);
    expect(chat.state.annotations.value, hasLength(1));
    expect(chat.state.stash.value.single.reply?.messageId, 'msg-1');
    expectOne(
      find.text(
        'The reply in this prompt belongs to another thread, '
        'so the prompt also stays in the stash.',
      ),
    );

    await chat.open('thread-1');
    await tap(tester, chat.composer);
    drafts.replyTo(quote);
    await tap(tester, find.byKey(const Key('stash badge')));
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    expect(chat.state.stash.value, hasLength(1));
    expectOne(
      find.text(
        'Another reply is pending here, '
        'so the prompt also stays in the stash.',
      ),
    );
  });

  testWidgets('a comment, annotation, thread or reply changed while ⌘S stashes '
      'stays in the composer alone', (tester) async {
    final store = FakePrivateText();
    final chat = await showChat(
      tester,
      privateText: PrivateText(() async => store),
    );
    final thread = chat.state.thread;
    final comments = thread.diff.comments;
    const edited = BridgeReviewComment(
      sectionId: 'turn:1',
      sectionTitle: 'Turn 1',
      filePath: 'src/app.rs',
      startIndex: 2,
      endIndex: 3,
      rangeLabel: '+3 to +4',
      text: 'Rename this to total.',
      diff: '+let a = 1;',
      fenceLanguage: 'diff',
    );
    addContext(chat);
    await chat.type('Plan the release');
    for (final (change, meanwhile) in [
      ('comment', () => comments.value = [edited]),
      ('reply', () => chat.state.composerDrafts.replyTo(null)),
      ('thread', () => thread.intent.threads.value = []),
      ('annotation', () => thread.removeAnnotation(annotation)),
    ]) {
      final writing = store.gates['write'] = Completer<void>();
      await stash(chat);
      meanwhile();
      writing.complete();
      await tester.pumpAndSettle();
      expect(chat.draft.text, 'Plan the release', reason: change);
      expect(comments.value, [edited], reason: change);
      expect(chat.state.stash.value, isEmpty, reason: change);
      expect(store.files, isEmpty, reason: change);
    }
  });

  testWidgets('a page picture or a thread alone can be stashed, comments alone '
      'cannot', (tester) async {
    final chat = await showChat(tester);
    await tap(tester, chat.composer);
    chat.state.thread.diff.comments.value = [comment];
    await stash(chat);
    expectOne(find.text('Nothing stashed yet.'));
    await key(tester, LogicalKeyboardKey.escape);
    addContext(chat);
    final references = chat.state.thread.intent.threads..value = [];
    await stash(chat);
    expect(stashSnippet(chat.state.stash.value.single), '(1 image)');
    references.value = [other];
    await stash(chat);
    expect(stashSnippet(chat.state.stash.value.first), 'Add tests');
  });

  test('a stored prompt keeps its reply, comments, annotations and page '
      'pictures, and one stored without them still opens', () {
    final entry = StashedPrompt(
      stashedMs: 5,
      prompt: 'Plan',
      files: [
        (name: 'a.txt', image: false, bytes: Uint8List.fromList([1])),
      ],
      reply: quote,
      reviews: const [comment],
      threads: const [other],
      annotations: [
        (annotation: annotation, screenshot: Uint8List.fromList([7, 8])),
        (annotation: annotation, screenshot: null),
      ],
    );
    final read = StashedPrompt.decode(entry.encode())!;
    expect(read.files.single.bytes, [1]);
    expect(read.reply?.text, 'Use the cache');
    expect(read.reviews, [comment]);
    expect(read.threads, [other]);
    expect(read.annotations.first.screenshot, [7, 8]);
    expect(read.annotations.last.screenshot, isNull);
    final page = read.annotations.first.annotation;
    expect(page.elements.single.rect.y, 20.5);
    expect(page.styleChanges.single.value, '8px');
    expect((entry.bytes, read.bytes), (7, 7));

    final head = utf8.encode(
      '{"stashedMs":5,"prompt":"Old","files":'
      '[{"name":"a.txt","image":false,"size":1}]}',
    );
    final old = StashedPrompt.decode(
      Uint8List.fromList([0, 0, 0, head.length, ...head, 9]),
    )!;
    expect((old.prompt, old.files.single.bytes.single), ('Old', 9));
    expect(old.reply, isNull);
    expect([...old.reviews, ...old.annotations, ...old.threads], isEmpty);
  });
}
