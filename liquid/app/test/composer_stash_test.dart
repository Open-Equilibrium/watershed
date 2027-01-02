import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/composer_stash.dart';
import 'package:liquid/src/rust/api/session.dart';
import 'package:liquid/src/session/assistant_citation.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/workspace/media_block.dart';

import 'chat_kit.dart';
import 'fake_backend.dart';
import 'fake_private_text.dart';
import 'focus_kit.dart';

class _Stat(@override final DateTime modified)
    extends Fake
    implements FileStat {
  @override
  int get size => 3;
}

class _SlowFile(final _SlowFiles files) extends Fake implements File {
  @override
  Future<FileStat> stat() async => _Stat(.utc(2027, 1, files.version));

  @override
  Future<Uint8List> readAsBytes() async {
    await files.reading?.future;
    return .fromList([1, 2, 2 + files.version]);
  }
}

final class _SlowFiles() extends IOOverrides {
  Completer<void>? reading;
  int version = 1;

  @override
  File createFile(String path) =>
      path == '/work/notes.txt' ? _SlowFile(this) : super.createFile(path);
}

void main() {
  setUp(readPlainMarkdown);

  final badge = find.byKey(const Key('stash badge'));

  Future<void> stash(ChatBench chat, [String? prompt]) async {
    if (prompt != null) await chat.type(prompt);
    await chat.press(.keyS);
  }

  void pick(List<String> names) {
    final pickFiles = MediaPlatform.pickFiles;
    MediaPlatform.pickFiles = () async => [
      for (final name in names) .bytes(name, .fromList([1, 2, 3])),
    ];
    addTearDown(() => MediaPlatform.pickFiles = pickFiles);
  }

  void pickNotes() => pick(['notes.txt']);

  _SlowFiles pickFromDisk() {
    final files = _SlowFiles();
    IOOverrides.global = files;
    addTearDown(() => IOOverrides.global = null);
    pickNotes();
    MediaPlatform.pickFiles = () async => const [
      .file('notes.txt', '/work/notes.txt', 3),
    ];
    return files;
  }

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

    await stash(chat, 'Third');
    await chat.type('First');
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
    expectOne(find.textContaining('up to 100 files'));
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

    await letArrive(tester, sending);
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
    await key(tester, .enter);
    await chat.submit('Then the tests');
    expect(chat.actions, [
      'send Plan the release attachments=att-1',
      'send Then the tests',
    ]);

    chat.session.failures['send'] = 'the host is busy';
    await letArrive(tester, first);
    expect(chat.draft.text, 'Plan the release');
    chat.session.failures.clear();
    await chat.submit();
    expect(chat.actions.last, startsWith('send Plan the release attachme'));
    expect(attached(chat), isEmpty);
  });

  testWidgets('a failed send keeps its file apart from later typing', (
    tester,
  ) async {
    pickNotes();
    final chat = await showChat(tester);
    await chat.attachFiles();
    final pending = chat.session.gates['send'] = Completer<void>();
    await chat.submit('First draft');
    await chat.type('Later draft');
    chat.session.failures['send'] = 'busy';
    await letArrive(tester, pending);
    expect(chat.draft.text, 'Later draft');
    expect(attached(chat), isEmpty);
    chat.session.failures.clear();
    await chat.submit();
    expect(chat.actions.last, 'send Later draft');
    await tap(tester, find.byTooltip('Edit in the composer'));
    expect(chat.draft.text, 'First draft');
    expect(attached(chat), ['notes.txt']);
  });

  testWidgets('files sent while they are being stashed stay with the message', (
    tester,
  ) async {
    final files = pickFromDisk();
    final chat = await showChat(tester);
    await chat.attachFiles();
    await tap(tester, chat.composer);
    files.reading = Completer<void>();
    await stash(chat);
    final sending = chat.session.gates['send'] = Completer<void>();
    await chat.submit();
    await letArrive(tester, files.reading!);
    expect(attached(chat), ['notes.txt']);
    expect(chat.host.discarded, isEmpty);
    expect(chat.state.stash.value, isEmpty);
    await letArrive(tester, sending);
  });

  testWidgets('a file that changed since its upload is not stashed', (
    tester,
  ) async {
    final files = pickFromDisk();
    final chat = await showChat(tester);
    await chat.attachFiles();
    files.version = 2;
    await stash(chat, 'Keep this');
    expectOne(find.textContaining('“notes.txt” changed or is gone'));
    expect(chat.draft.text, 'Keep this');
    expect(attached(chat), ['notes.txt']);
    expect(chat.host.discarded, isEmpty);
    expect(chat.state.stash.value, isEmpty);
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
    expectText(
      'Retry or remove failed file uploads before stashing this prompt',
    );
    expect(chat.draft.text, 'Plan the release');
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
    await letArrive(tester, keychain);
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
  void addContext(ChatBench chat) {
    final thread = chat.state.thread;
    chat.state.composerDrafts.replyTo(quote);
    thread.diff.comments.value = [comment];
    thread.intent.threads.value = [other];
  }

  testWidgets('⌘S takes the pending reply and review comments along; '
      'the reply returns only to its own thread', (tester) async {
    final chat = await showTwoThreads(tester);
    final drafts = chat.state.composerDrafts;
    addContext(chat);
    await stash(chat, 'Plan the release');
    expect(drafts.reply, isNull);
    expect(chat.state.thread.diff.comments.value, isEmpty);
    expect(chat.state.thread.intent.threads.value, isEmpty);

    await stash(chat);
    expect(chat.draft.text, 'Plan the release');
    expect(drafts.reply?.messageId, 'msg-1');
    expect(chat.state.thread.diff.comments.value, [comment]);
    expect(chat.state.thread.intent.threads.value, [other]);

    await stash(chat);
    await chat.open('thread-2');
    await tap(tester, chat.composer);
    await stash(chat);
    expect(chat.draft.text, 'Plan the release');
    expect(drafts.reply, isNull);
    expect(chat.state.thread.diff.comments.value, [comment]);
    expect(chat.state.stash.value.single.reply?.messageId, 'msg-1');
    expectText(
      'The reply in this prompt belongs to another thread, '
      'so the prompt also stays in the stash.',
    );

    await chat.open('thread-1');
    await tap(tester, chat.composer);
    drafts.replyTo(quote);
    await tap(tester, find.byKey(const Key('stash badge')));
    await tester.sendKeyEvent(.enter);
    await tester.pumpAndSettle();
    expect(chat.state.stash.value, hasLength(1));
    expectText(
      'Another reply is pending here, '
      'so the prompt also stays in the stash.',
    );
  });

  testWidgets('a comment, thread or reply changed while ⌘S stashes '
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
    ]) {
      final writing = store.gates['write'] = Completer<void>();
      await stash(chat);
      meanwhile();
      await letArrive(tester, writing);
      expect(chat.draft.text, 'Plan the release', reason: change);
      expect(comments.value, [edited], reason: change);
      expect(chat.state.stash.value, isEmpty, reason: change);
      expect(
        store.files.keys.where((name) => name.startsWith(PromptStash.prefix)),
        isEmpty,
        reason: change,
      );
    }
  });

  testWidgets('a thread alone can be stashed, comments alone cannot', (
    tester,
  ) async {
    final chat = await showChat(tester);
    await tap(tester, chat.composer);
    chat.state.thread.diff.comments.value = [comment];
    await stash(chat);
    expectOne(find.text('Nothing stashed yet.'));
    await key(tester, .escape);
    addContext(chat);
    await stash(chat);
    expect(stashSnippet(chat.state.stash.value.first), 'Add tests');
  });

  test('a stored prompt keeps its reply, comments and files, and one stored '
      'without them still opens', () {
    final entry = StashedPrompt(
      stashedMs: 5,
      prompt: 'Plan',
      files: [
        (name: 'a.txt', image: false, bytes: .fromList([1])),
      ],
      reply: quote,
      reviews: const [comment],
      threads: const [other],
    );
    final read = StashedPrompt.decode(entry.encode())!;
    expect(read.files.single.bytes, [1]);
    expect(read.reply?.text, 'Use the cache');
    expect(read.reviews, [comment]);
    expect(read.threads, [other]);
    expect((entry.bytes, read.bytes), (5, 5));

    final head = utf8.encode(
      '{"stashedMs":5,"prompt":"Old","files":'
      '[{"name":"a.txt","image":false,"size":1}]}',
    );
    final old = StashedPrompt.decode(
      .fromList([0, 0, 0, head.length, ...head, 9]),
    )!;
    expect((old.prompt, old.files.single.bytes.single), ('Old', 9));
    expect(old.reply, isNull);
    expect([...old.reviews, ...old.threads], isEmpty);
  });

  test('a prompt stored with a Browser annotation keeps its words and picture '
      'as text and a file', () {
    final head = utf8.encode(
      jsonEncode({
        'stashedMs': 5,
        'prompt': 'Plan',
        'files': <Object>[],
        'annotations': [
          {
            'pageUrl': 'http://localhost:3000/pricing',
            'pageTitle': 'Pricing',
            'comment': 'Make this larger',
            'screenshot': 'page.png',
            'size': 2,
            'elements': [
              {'selector': 'main > button', 'tagName': 'BUTTON'},
            ],
            'styleChanges': [
              {'property': 'gap', 'previousValue': '4px', 'value': '8px'},
            ],
          },
        ],
      }),
    );
    final size = Uint8List(4)..buffer.asByteData().setUint32(0, head.length);
    final read = StashedPrompt.decode(.fromList([...size, ...head, 7, 8]))!;
    expect(
      read.prompt,
      'Plan\n\nMake this larger\nhttp://localhost:3000/pricing\n'
      'main > button\ngap: 4px → 8px',
    );
    final picture = read.files.single;
    expect((picture.name, picture.image), ('page.png', true));
    expect(picture.bytes, [7, 8]);
    expect(StashedPrompt.decode(read.encode())!.prompt, read.prompt);
  });
}
