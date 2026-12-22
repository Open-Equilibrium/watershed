import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/session/panel_memory.dart';
import 'package:liquid/src/session/private_text.dart';
import 'package:liquid/src/session/prompt_stash.dart';
import 'package:liquid/src/session/session_state.dart' show ThreadKey;

import 'fake_private_text.dart';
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
    (name: 'ä.png', image: true, bytes: Uint8List.fromList([1, 2])),
    (name: 'empty.txt', image: false, bytes: Uint8List(0)),
    (name: 'b.txt', image: false, bytes: Uint8List.fromList([3])),
  ],
);

void main() {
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
      'Could not read the stashed prompts, unsent line comments, recent '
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

  test('clearing the searches without the store says that they may come back, '
      'and removes them as soon as it opens', () async {
    final store = FakePrivateText();
    final (texts: before, notices: _) = await _open(store);
    before.searches.remember('old');
    await pumpEventQueue();

    Object? reason = 'the keychain is locked';
    final (:texts, :notices) = await _open(store, locked: () => reason);
    notices.clear();
    texts.searches
      ..remember('new')
      ..forget();
    await pumpEventQueue();
    expect(notices, [
      'Could not save the recent searches: the cleared ones may come back '
          'after a restart (the keychain is locked)',
    ]);
    expect(store.files.keys, [_searches]);

    reason = null;
    texts.searches.remember('new');
    await texts.stash.ready();
    await pumpEventQueue();
    final (texts: again, notices: _) = await _open(store);
    expect(again.searches.value, ['new']);

    store.failures['read $_searches'] = 'the disk is away';
    final (texts: unread, notices: _) = await _open(store);
    unread.searches
      ..remember('newer')
      ..forget();
    await pumpEventQueue();
    expect(store.files, isEmpty);
  });

  test('a comment written before the keychain answers is told to be unsaved, '
      'and is saved without waiting for the stash', () async {
    final store = FakePrivateText({'stash-1': _prompt('First', 1).encode()});
    final stash = store.gates['read stash-1'] = Completer();
    final keychain = Completer<void>();
    final notices = <String>[];
    final texts = PrivateText(() async {
      await keychain.future;
      return store;
    });
    texts.settings.first.report = notices.add;
    final loading = texts.load();
    texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
    expect(notices, [
      'Unsent line comments last only until Liquid quits: the keychain has '
          'not answered yet',
    ]);

    keychain.complete();
    await pumpEventQueue();
    expect(store.files.keys, contains(_comments));
    expect(texts.stash.value, isEmpty);
    stash.complete();
    await loading;
    expect(texts.stash.value.single.prompt, 'First');
    expect(notices, hasLength(1));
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

  test('comments over 4 MB leave the saved copy as it was, stay in the app and '
      'are saved again once they fit', () async {
    final store = FakePrivateText();
    final (:texts, :notices) = await _open(store);
    texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
    await pumpEventQueue();
    final saved = store.files[_comments];

    final large = pendingOf('Drop it', diff: 'x' * PrivateText.mostBytes);
    texts.comments.set(placeOf(8), [large]);
    await pumpEventQueue();
    expect(store.files[_comments], saved);
    expect(texts.comments.value.keys, [placeOf(7), placeOf(8)]);
    expect(notices, [
      'Could not save the unsent line comments: they are larger than 4 MB '
          'together, so the newest last only until Liquid quits',
    ]);

    texts.comments.set(placeOf(8), [pendingOf('Drop it')]);
    await pumpEventQueue();
    final (texts: again, notices: _) = await _open(store);
    expect(again.comments.value, texts.comments.value);
    expect(notices, hasLength(1));
  });

  test('panel tabs over 4 MB together lose those of the threads changed '
      'longest ago', () async {
    final store = FakePrivateText();
    final (:texts, :notices) = await _open(store);
    ThreadKey key(String thread) => (environment: 'env', thread: thread);
    SavedPanel panel(String path) => {
      'tabs': [
        {'kind': 'files', 'path': path},
      ],
    };
    final long = 'ä' * (PrivateText.mostBytes ~/ 5);
    for (final thread in ['one', 'two']) {
      texts.panels.keep(key(thread), panel('$thread$long'));
    }
    texts.panels.keep(key('one'), panel('again$long'));
    texts.panels.keep(key('three'), panel('three$long'));
    await pumpEventQueue();
    expect(
      store.files['panel-tabs'],
      hasLength(lessThanOrEqualTo(PrivateText.mostBytes)),
    );
    final (texts: again, notices: _) = await _open(store);
    expect(again.panels.of(key('two')), isNull);
    expect(again.panels.of(key('one')), panel('again$long'));
    expect(again.panels.of(key('three')), panel('three$long'));
    expect(notices, isEmpty);
  });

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

  group('the plain file of unsent comments', () {
    late Directory folder;
    late File plain;

    setUp(() {
      folder = Directory.systemTemp.createTempSync('private');
      plain = File('${folder.path}/pull_request_drafts.json');
      final texts = PrivateText(() async => FakePrivateText());
      texts.comments.set(placeOf(7), [pendingOf('Rename it')]);
      plain.writeAsStringSync(jsonEncode(texts.comments.toJson()));
    });
    tearDown(() => folder.deleteSync(recursive: true));

    Future<void> moved() async {
      while (plain.existsSync()) {
        await Future<void>.delayed(const Duration(milliseconds: 5));
      }
    }

    test('moves over once and is deleted only after that', () async {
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
    });

    test(
      'adds nothing twice after a move cut off before the deletion',
      () async {
        final store = FakePrivateText({_comments: plain.readAsBytesSync()});
        final (:texts, notices: _) = await _open(store, plain: plain);
        await moved();
        expect(texts.comments.value[placeOf(7)], hasLength(1));
      },
    );

    test('stays when it cannot be read or the keychain is locked', () async {
      final store = FakePrivateText();
      await _open(store, plain: plain, locked: () => 'locked');
      expect(plain.existsSync(), isTrue);

      plain.writeAsStringSync('not JSON');
      final (texts: _, :notices) = await _open(store, plain: plain);
      await pumpEventQueue();
      expect(plain.existsSync(), isTrue);
      expect(notices.single, contains(plain.path));
    });
  });
}
