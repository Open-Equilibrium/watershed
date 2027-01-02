import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/session/session_state.dart'
    show SessionState, ThreadKey, quitWait;

import 'fake_private_text.dart';
import 'focus_kit.dart';
import 'review_drafts_test.dart' show pendingOf, placeOf;

const _comments = 'pull-request-comments';
const _searches = 'recent-searches';

typedef _Opened = ({PrivateText texts, List<String> notices});

Future<_Opened> _open(
  FakePrivateText store, {
  File? plain,
  Object? Function()? locked,
}) async {
  final notices = <String>[];
  final texts = PrivateText(() async {
    if (locked?.call() case final reason?) throw reason;
    return store;
  }, plainComments: plain);
  for (final settings in texts.settings) {
    settings.report = notices.add;
  }
  await texts.load();
  return (texts: texts, notices: notices);
}

StashedPrompt _prompt(String prompt, int stashedMs) => StashedPrompt(
  stashedMs: stashedMs,
  prompt: prompt,
  files: [
    (name: 'ä.png', image: true, bytes: .fromList([1, 2])),
    (name: 'empty.txt', image: false, bytes: Uint8List(0)),
    (name: 'b.txt', image: false, bytes: .fromList([3])),
  ],
);

void main() {
  test('saving waits for the retry that stores the draft', () async {
    final store = FakePrivateText();
    final arriving = Completer<void>();
    var locked = true;
    final texts = PrivateText(() async {
      if (locked) throw 'locked';
      await arriving.future;
      return store;
    });
    final messages = <Map<String, Object?>>[];
    texts.drafts.follow(() => messages, (_) {});
    await texts.load();
    locked = false;
    messages.add({'text': 'unsent'});
    texts.drafts.changed();
    final saved = texts.drafts.saved;
    final writing = store.gates['write'] = Completer<void>();
    arriving.complete();
    await pumpEventQueue();
    messages.add({'text': 'latest'});
    texts.drafts.changed();
    writing.complete();
    await saved;
    expect(jsonDecode(utf8.decode(store.files['composer-drafts']!)), {
      'drafts': messages,
    });
  });

  testWidgets('a refused draft keeps closing pending until the person leaves', (
    tester,
  ) async {
    final store = FakePrivateText()..failures['write'] = 'full';
    final texts = PrivateText(() async => store);
    final state = SessionState(null, privateText: texts);
    await texts.load();
    final messages = [
      {'text': 'unsent'},
    ];
    texts.drafts.follow(() => messages, (_) {});
    var saved = false;
    final pending = state.finish().then((_) => saved = true);
    await tester.pump(quitWait);
    var left = false;
    expect(saved, isFalse);
    expect(state.mayLeaveDrafts(() => left = true, 'Leave'), isFalse);
    state.notice.value!.open!();
    await pending;
    expect(left, isTrue);
    expect(saved, isTrue);
  });

  for (final failure in ['write', 'sync']) {
    test(
      'edit back to previous draft after failed $failure survives close',
      () async {
        final store = FakePrivateText();
        final texts = PrivateText(() async => store);
        final messages = <Map<String, Object?>>[
          {'text': 'keep'},
        ];
        texts.drafts.follow(() => messages, (_) {});
        await texts.load();
        await texts.drafts.saved;
        store.failures[failure] = 'temporary';
        messages[0] = {'text': 'intermediate'};
        texts.drafts.changed();
        await pumpEventQueue();
        expect(texts.drafts.unsaved, isTrue);
        store.failures.clear();
        messages[0] = {'text': 'keep'};
        texts.drafts.changed();
        await texts.drafts.saved;
        expect(texts.drafts.unsaved, isFalse);
        expect(jsonDecode(utf8.decode(store.files['composer-drafts']!)), {
          'drafts': messages,
        });
      },
    );
  }

  test('the newest panel survives an automatic retry', () async {
    final store = FakePrivateText();
    const key = (environment: 'env', thread: 'thread');
    final before = PrivateText(() async => store);
    await before.load();
    before.panels.keep(key, {'path': 'old'});
    await pumpEventQueue();
    var locked = true;
    final texts = PrivateText(() async {
      if (locked) throw 'locked';
      return store;
    });
    await texts.load();
    locked = false;
    texts.panels.keep(key, {'path': 'new'});
    await pumpEventQueue();
    expect(texts.panels.of(key)?['path'], 'new');
    expect((await _open(store)).texts.panels.of(key)?['path'], 'new');
  });
  test(
    'stashed prompts with their files, last searches and unsent comments '
    'come back after a restart, and what is removed leaves the disk',
    () async {
      final store = FakePrivateText();
      final (:texts, :notices) = await _open(store);
      await texts.stash.add(_prompt('First', 1));
      await texts.stash.add(_prompt('Zweitens', 2));
      texts.searches.remember('login');
      texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
      await pumpEventQueue();

      final (texts: again, notices: _) = await _open(store);
      expect(again.stash.value.map((entry) => entry.prompt), [
        'Zweitens',
        'First',
      ]);
      final files = again.stash.value.first.files;
      expect(files.map((file) => (file.name, file.image)), [
        ('ä.png', true),
        ('empty.txt', false),
        ('b.txt', false),
      ]);
      expect(files.map((file) => file.bytes), [
        [1, 2],
        isEmpty,
        [3],
      ]);
      expect(again.searches.value, ['login']);
      expect(again.comments.value, texts.comments.value);

      for (final entry in again.stash.value) {
        await again.stash.remove(entry);
      }
      again.searches.forget();
      again.comments.set(placeOf(7), const []);
      await pumpEventQueue();
      expect(store.files, isEmpty);
      expect(notices, isEmpty);
    },
  );

  test(
    'what was written before the store opened joins what it holds',
    () async {
      final store = FakePrivateText();
      final (texts: before, notices: _) = await _open(store);
      before.searches
        ..remember('old')
        ..remember('login');
      before.comments.set(placeOf(7), [pendingOf('Rename it')]);
      await pumpEventQueue();
      final saved = store.files[_comments];
      final large = pendingOf('Large', diff: 'x' * PrivateText.mostBytes);
      before.comments.set(placeOf(8), [large]);
      await pumpEventQueue();
      expect(store.files[_comments], saved);

      final texts = PrivateText(() async => store);
      texts.searches
        ..remember('new')
        ..remember('old');
      texts.comments.set(placeOf(7), [pendingOf('Drop it')]);
      await texts.load();
      await pumpEventQueue();
      expect(texts.searches.value, ['old', 'new', 'login']);
      expect(texts.comments.value[placeOf(7)], [
        pendingOf('Rename it'),
        pendingOf('Drop it'),
      ]);
      final (texts: again, notices: _) = await _open(store);
      expect(again.searches.value, texts.searches.value);
      expect(again.comments.value, texts.comments.value);

      final cleared = PrivateText(() async => store);
      cleared.searches.forget();
      await cleared.load();
      await pumpEventQueue();
      expect(cleared.searches.value, isEmpty);
      expect(store.files.keys, [_comments]);
    },
  );

  test('without the keychain nothing is stashed or written, the person learns '
      'it once, and a later ⌘S finds it unlocked', () async {
    final store = FakePrivateText();
    final (texts: before, notices: _) = await _open(store);
    await before.stash.add(_prompt('First', 1));

    Object? reason = 'the keychain is locked';
    final (:texts, :notices) = await _open(store, locked: () => reason);
    expect(notices, [
      'Could not read the stashed prompts, unsent comments, recent '
          'searches and open panel tabs: the keychain is locked',
    ]);
    notices.clear();
    await expectLater(texts.stash.ready(), throwsA(reason));
    texts.searches.remember('login');
    texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
    texts.comments.set(placeOf(8), [pendingOf('Drop it')]);
    await pumpEventQueue();
    expect(notices, [
      'Unsent line comments last only until Liquid quits: the keychain is '
          'locked',
    ]);
    expect(store.files, hasLength(1));

    reason = null;
    await texts.stash.ready();
    await pumpEventQueue();
    expect(texts.stash.value.single.prompt, 'First');
    expect(store.files.keys, containsAll([_comments, _searches]));
  });

  test('only choosing to start empty requests a new key', () async {
    final store = FakePrivateText();
    var starts = 0;
    final texts = PrivateText(
      () async => null,
      startEmpty: () async {
        starts++;
        return store;
      },
    );
    final session = SessionState(null, privateText: texts);
    await texts.load();
    final action = session.notice.value!.open!;
    texts.searches.remember('waiting');
    await pumpEventQueue();
    expect(starts, 0);
    action();
    await pumpEventQueue();
    expect(starts, 1);
    expect((await _open(store)).texts.searches.value, ['waiting']);
  });

  test(
    'a new search retries the key store and merges saved searches',
    () async {
      final store = FakePrivateText();
      final (texts: before, notices: _) = await _open(store);
      before.searches.remember('kept');
      await pumpEventQueue();
      Object? locked = 'locked';
      final (:texts, notices: _) = await _open(store, locked: () => locked);
      texts.searches.remember('offline');
      await pumpEventQueue();
      locked = null;
      texts.searches.remember('again');
      await pumpEventQueue();
      expect((await _open(store)).texts.searches.value, [
        'again',
        'offline',
        'kept',
      ]);
    },
  );

  test('a text that is not Liquid’s own is kept aside with one notice and the '
      'others open', () async {
    final store = FakePrivateText();
    final (texts: before, notices: _) = await _open(store);
    await before.stash.add(_prompt('First', 1));
    await before.stash.add(_prompt('Second', 2));
    before.searches.remember('login');
    before.comments.set(placeOf(7), [pendingOf('Rename it')]);
    await pumpEventQueue();
    store
      ..changed.addAll([store.files.keys.first, _comments])
      ..files[_searches] = utf8.encode('not JSON')
      ..files['stash-short'] = [0, 0, 1];

    final (:texts, :notices) = await _open(store);
    expect(texts.stash.value.single.prompt, 'Second');
    expect(texts.comments.value, isEmpty);
    expect(texts.searches.value, isEmpty);
    expect(store.aside, hasLength(4));
    expect(notices, [
      'Could not read the unsent line comments, the recent searches and 2 '
          'stashed prompts: they were changed or belong to another key. Their '
          'encrypted files are kept aside in /liquid/private-text.',
    ]);
  });

  test('a text that cannot be read for now is not written over', () async {
    final store = FakePrivateText({_comments: utf8.encode('kept')})
      ..failures['read $_comments'] = 'the disk is away';
    final (:texts, :notices) = await _open(store);
    texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
    await pumpEventQueue();
    expect(utf8.decode(store.files[_comments]!), 'kept');
    expect(notices, [
      'Could not read the unsent line comments: the disk is away',
      'Unsent line comments last only until Liquid quits: the disk is away',
    ]);
  });

  test(
    'a prompt whose write is reported as failed leaves no copy behind',
    () async {
      final store = FakePrivateText()..failures['sync'] = 'the disk is away';
      final (:texts, notices: _) = await _open(store);
      await expectLater(
        texts.stash.add(_prompt('First', 1)),
        throwsA('the disk is away'),
      );
      expect(store.files, isEmpty);
      expect(texts.stash.value, isEmpty);
    },
  );

  test('a comment that goes away while all are over 4 MB does not come back '
      'after a restart', () async {
    final store = FakePrivateText();
    final (:texts, :notices) = await _open(store);
    final rename = pendingOf('Rename it');
    final drop = pendingOf('Drop it');
    texts.comments
      ..set(placeOf(7), [rename, rename, drop])
      ..set(placeOf(8), [drop]);
    await pumpEventQueue();

    final (texts: later, notices: _) = await _open(store);
    final large = pendingOf('Large', diff: 'x' * PrivateText.mostBytes);
    later.comments
      ..set(placeOf(9), [large])
      ..set(placeOf(7), [rename, large]);
    await pumpEventQueue();
    final (texts: again, notices: _) = await _open(store);
    expect(again.comments.value, {
      placeOf(7): [rename],
      placeOf(8): [drop],
    });

    later.comments
      ..set(placeOf(7), [large])
      ..set(placeOf(8), const []);
    await pumpEventQueue();
    expect(store.files, isEmpty);
    expect(later.comments.value.keys, [placeOf(9), placeOf(7)]);
    expect(notices, isEmpty);
  });

  test('panel tabs over 4 MB lose those of the thread changed longest '
      'ago', () async {
    final store = FakePrivateText();
    final (:texts, notices: _) = await _open(store);
    ThreadKey key(String thread) => (environment: 'env', thread: thread);
    final long = 'x' * (PrivateText.mostBytes ~/ 3);
    for (final (thread, start) in [
      ('one', 'a'),
      ('two', 'b'),
      ('one', 'c'),
      ('three', 'd'),
    ]) {
      texts.panels.keep(key(thread), {'path': '$start$long'});
    }
    await pumpEventQueue();
    final (texts: again, notices: _) = await _open(store);
    expect(again.panels.of(key('two')), isNull);
  });

  group('the plain file of unsent comments', () {
    late Directory folder;
    late File plain;

    setUp(() {
      folder = .systemTemp.createTempSync('private');
      plain = File('${folder.path}/pull_request_drafts.json');
      final texts = PrivateText(() async => FakePrivateText());
      texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
      plain.writeAsStringSync(jsonEncode(texts.comments.toJson()));
    });
    tearDown(() => folder.deleteSync(recursive: true));

    Future<void> moved() =>
        answerOutside('The move', () => !plain.existsSync());

    test('moves over once and is deleted only after that', () async {
      final copy = plain.readAsStringSync();
      final leftover = File('${plain.path}.41.0.pending')
        ..writeAsStringSync('half');
      final store = FakePrivateText()..failures['write'] = 'the disk is full';
      final (texts: _, :notices) = await _open(store, plain: plain);
      await pumpEventQueue();
      expect(plain.existsSync(), isTrue);
      expect(notices, [
        'Could not save the unsent line comments: the disk is full',
      ]);

      store.failures.clear();
      final (:texts, notices: _) = await _open(store, plain: plain);
      await moved();
      expect(texts.comments.value, {
        placeOf(7): [pendingOf('Rename it')],
      });
      expect(leftover.existsSync(), isFalse);
      final (texts: again, notices: _) = await _open(store, plain: plain);
      expect(again.comments.value, texts.comments.value);

      plain.writeAsStringSync(copy);
      final (texts: twice, notices: _) = await _open(store, plain: plain);
      await moved();
      expect(twice.comments.value, texts.comments.value);
      plain.writeAsStringSync('not JSON');
      await _open(store, plain: plain);
      await pumpEventQueue();
      expect(plain.existsSync(), isTrue);
    });
  });
}
