import 'dart:async';
import 'dart:convert';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/archive_preview.dart';
import 'package:liquid/src/agent/file_find.dart';
import 'package:liquid/src/agent/sealed_engine.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'core_library.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'preview_kit.dart';

EngineMessage _entry(
  String path, {
  int size = 0,
  String? modified,
  String? link,
}) => {
  'path': path.endsWith('/') ? path.substring(0, path.length - 1) : path,
  'size': size,
  'directory': path.endsWith('/'),
  'modified': modified,
  'link': link,
};

EngineMessage _opened(List<EngineMessage> entries, {String? volume}) => {
  'type': 'opened',
  'volume': volume,
  'entries': entries,
};

EngineMessage _read(int at, List<int> bytes) => {
  'type': 'entry',
  'at': at,
  'content': base64Encode(bytes),
};

List<List<String>> _people(int count) => [
  ['id', 'name'],
  for (var at = 1; at <= count; at++) ['$at', 'Person $at'],
];

void main() {
  setUpAll(() => CoreLibrary.instance);

  testWidgets('a database shows its tables page by page and closes with the '
      'panel', (tester) async {
    final database = FakeDatabase({
      'People': _people(120),
      'Empty': [
        ['id'],
      ],
      'Broken': [[]],
    });
    final session = FakeSession()..databases['data/app.SQLite'] = database;
    final files = await openFile(tester, session, 'data/app.SQLite');
    expectOne(find.text('1–50 of 120'));
    expectOne(find.text('120 rows · 2 columns · 8.00 KB'));
    expectOne(
      find.textContaining('Read-only. Up to 50 columns and 1,024 characters'),
    );
    expectNone(find.textContaining('latest changes may be missing'));
    expectOne(find.text('Person 1'));
    expect(buttonEnabled(tester, 'Previous rows'), isFalse);

    await tap(tester, find.byTooltip('Next rows'));
    expectOne(find.text('51–100 of 120'));
    expect(find.text('51'), findsNWidgets(2));
    await tap(tester, find.byTooltip('Next rows'));
    expectOne(find.text('101–120 of 120'));
    expect(buttonEnabled(tester, 'Next rows'), isFalse);

    await tap(tester, find.text('People (120 rows)'));
    await tap(tester, find.text('Empty (0 rows)'));
    expectOne(find.text('This table is empty.'));
    expectOne(find.text('0 of 0'));
    await tap(tester, find.text('Empty (0 rows)'));
    await tap(tester, find.text('Broken (0 rows)'));
    expectOne(find.text('Could not preview this file.'));

    files.browse();
    await tester.pumpAndSettle();
    expect(database.disposed, isTrue);
  });

  testWidgets('a slow page never replaces a later one', (tester) async {
    final database = FakeDatabase({'People': _people(150)});
    final session = FakeSession()..databases['app.db'] = database;
    await openFile(tester, session, 'app.db');
    final slow = database.gates[(0, 1)] = Completer<void>();
    await tap(tester, find.byTooltip('Next rows'));
    await tap(tester, find.byTooltip('Next rows'));
    expectOne(find.text('Person 101'));
    slow.complete();
    await tester.pumpAndSettle();
    expectOne(find.text('Person 101'));
    expectNone(find.text('Person 51'));
  });

  testWidgets('a database says when changes wait outside it, when it has no '
      'tables and when it cannot be read', (tester) async {
    final session = FakeSession()
      ..databases['live.db'] = FakeDatabase({
        'People': _people(1),
      }, separateLog: true)
      ..databases['empty.sqlite3'] = FakeDatabase({});
    final files = await openFile(tester, session, 'live.db');
    expectOne(find.textContaining('latest changes may be missing'));
    files.open('empty.sqlite3');
    await tester.pumpAndSettle();
    expectOne(find.text('This database has no readable tables.'));
    files.open('garbage.db');
    await tester.pumpAndSettle();
    expectOne(find.text('Could not preview this file.'));
  });

  group('an archive', () {
    Future<FakePage> opened(
      WidgetTester tester,
      List<EngineMessage> entries,
    ) async {
      final pages = fakePages();
      final session = FakeSession()..assets['out/a.zip'] = assetFile('<zip>');
      await openFile(tester, session, 'out/a.zip');
      await say(tester, pages.single, _opened(entries));
      return pages.single;
    }

    testWidgets('shows folders first with whole sizes, opens text and finds '
        'the way back', (tester) async {
      final page = await opened(tester, [
        _entry('b10.txt', size: 4, modified: '2026-03-04T12:00:00Z'),
        _entry('b9.txt', size: 5),
        _entry('src/deep/c.dart', size: 1024),
        _entry('src/'),
        _entry('now', link: 'b9.txt'),
      ]);
      expect(page.document, contains("default-src 'none'"));
      expect(page.document, contains(base64Encode(utf8.encode('<zip>'))));
      expect(page.document, isNot(contains('src/deep')));
      expectOne(find.text('Archive contents'));
      expectOne(find.text('5 entries · 5 B'));
      final names = ['src', 'b9.txt', 'b10.txt'];
      final tops = [
        for (final name in names) tester.getTopLeft(find.text(name)).dy,
      ];
      expect(tops, [...tops]..sort());
      expectOne(find.text('1.00 KB'));
      expectOne(find.text('now → b9.txt', findRichText: true));

      await tap(tester, find.text('src'));
      await tap(tester, find.text('deep'));
      expectOne(find.text('src/deep/'));
      await tap(tester, find.text('c.dart'));
      expect(page.calls, ['read [2,null]']);
      await say(tester, page, _read(0, utf8.encode('late answer')));
      expectNone(find.byKey(const Key('file text')));
      await say(tester, page, _read(2, utf8.encode('void main() {}')));
      expect(
        codeIn(tester, find.byKey(const Key('file text'))).text,
        'void main() {}',
      );

      await tap(tester, find.byTooltip('Back to archive'));
      await tap(tester, find.byTooltip('Parent folder'));
      await tap(tester, find.byTooltip('Parent folder'));
      expectOne(find.text('Archive contents'));
      expect(buttonEnabled(tester, 'Parent folder'), isFalse);
    });

    testWidgets('asks for a password until it fits and shows what it cannot '
        'open', (tester) async {
      final page = await opened(tester, [
        _entry('secret.txt', size: 4),
        _entry('huge.bin', size: 4),
        _entry('tool.bin', size: 4),
      ]);
      await tap(tester, find.text('secret.txt'));
      await say(tester, page, {
        'type': 'entry',
        'at': 0,
        'failed': 'password-required',
      });
      expectOne(find.text('This file requires a password.'));
      await tester.enterText(find.byType(EditableText).last, 'wrong');
      await tap(tester, find.text('Unlock'));
      await say(tester, page, {
        'type': 'entry',
        'at': 0,
        'failed': 'password-incorrect',
      });
      expectOne(find.text('Incorrect password. Try again.'));
      await tester.enterText(find.byType(EditableText).last, 'right');
      await tap(tester, find.text('Unlock'));
      expect(page.calls, [
        'read [0,null]',
        'read [0,"wrong"]',
        'read [0,"right"]',
      ]);
      await say(tester, page, _read(0, utf8.encode('open')));
      expect(codeIn(tester, find.byKey(const Key('file text'))).text, 'open');

      await tap(tester, find.byTooltip('Back to archive'));
      await tap(tester, find.text('huge.bin'));
      await say(tester, page, {
        'type': 'entry',
        'at': 1,
        'failed': 'archive-entry-too-large',
      });
      expectOne(find.text('Entry previews are limited to 10 MB.'));
      await tap(tester, find.byTooltip('Back to archive'));
      await tap(tester, find.text('tool.bin'));
      await say(tester, page, _read(2, [0x7f, 0x45, 0, 0xff]));
      expectOne(
        find.text(
          'Only UTF-8 text and images can be opened inside an archive.',
        ),
      );
    });

    testWidgets('that takes too long or takes its page down stops there', (
      tester,
    ) async {
      final page = await opened(tester, [_entry('slow.txt', size: 4)]);
      await tester.tap(find.text('slow.txt'));
      await tester.pump(const Duration(seconds: 14));
      expect(page.closed, isFalse);
      await tester.pump(const Duration(seconds: 1));
      expect(page.closed, isTrue);
      expectOne(
        find.text(
          'This file took too long to preview. Close it and try again.',
        ),
      );
    });

    testWidgets('draws its pictures in the page and takes only the start of a '
        'long text', (tester) async {
      final page = await opened(tester, [
        _entry('a.png', size: 9),
        _entry('long.txt', size: 2000000),
      ]);
      expect(page.document, contains('img-src blob:'));
      await tap(tester, find.text('a.png'));
      await say(tester, page, {'type': 'entry', 'at': 0, 'picture': true});
      expectOne(find.text('page of a.png'));
      expectNone(find.byType(Image));
      await tap(tester, find.byTooltip('Back to archive'));
      expect(page.calls.last, 'clear []');
      await tap(tester, find.text('long.txt'));
      await say(tester, page, _read(1, utf8.encode('x' * 1048577)));
      expectOne(find.text('Preview limited to the first 1 MB.'));
    });

    testWidgets('the person has left is not ended by an entry that still '
        'loads', (tester) async {
      final pages = fakePages();
      final session = FakeSession()..assets['app.dmg'] = assetFile('x' * 600);
      await openFile(tester, session, 'app.dmg');
      final page = pages.single;
      await say(tester, page, _opened([_entry('slow.txt', size: 4)]));
      await tap(tester, find.text('slow.txt'));
      await tap(tester, find.byTooltip('Back to archive'));
      page.tell({'type': 'fetch', 'id': 0, 'offset': 0, 'length': 4});
      await tester.pump();
      expect(page.calls.last, startsWith('fetched [0,'));
      await say(tester, page, _read(0, utf8.encode('late')));
      await tester.pump(const Duration(seconds: 60));
      expect(page.closed, isFalse);
      expectOne(find.text('slow.txt'));
    });

    testWidgets('that is a disk image is read in parts, or whole from a host '
        'that knows no parts', (tester) async {
      final pages = fakePages();
      final session = FakeSession()
        ..assets['app.dmg'] = assetFile('x' * 600)
        ..assets['old.dmg'] = assetFile('whole image' * 60);
      final files = await openFile(tester, session, 'app.dmg');
      final page = pages.single;
      expect(session.calls, contains('read part app.dmg 0+512'));
      expect(session.calls, isNot(contains('read asset app.dmg')));
      expect(page.document, contains('"size":600'));
      page.tell({'type': 'fetch', 'id': 0, 'offset': 88, 'length': 512});
      await tester.pump();
      expect(page.calls, [
        'fetched [0,"${base64Encode(utf8.encode('x' * 512))}"]',
      ]);
      session.refusesParts = true;
      page.tell({'type': 'fetch', 'id': 1, 'offset': 88, 'length': 9});
      await tester.pump();
      expect(page.calls.last, 'fetched [1,null]');
      await say(tester, page, _opened([_entry('Read me')], volume: 'Demo'));
      expectOne(find.text('Demo'));

      files.open('old.dmg');
      await tester.pumpAndSettle();
      expect(page.closed, isTrue);
      expect(
        pages.last.document,
        contains(base64Encode(utf8.encode('whole image' * 60))),
      );
      await say(tester, pages.last, {
        'type': 'opened',
        'failed': 'disk-image-apfs',
      });
      expectOne(
        find.text('This disk image uses APFS, which cannot be previewed yet.'),
      );
    });
  });

  group('a book', () {
    Future<FakePage> opened(
      WidgetTester tester, {
      bool rightToLeft = false,
    }) async {
      final pages = fakePages();
      final session = FakeSession()..assets['b.epub'] = assetFile('<book>');
      await openFile(tester, session, 'b.epub');
      await say(tester, pages.single, {
        'type': 'book',
        'first': 0,
        'rightToLeft': rightToLeft,
        'chapters': [
          {'title': 'First', 'linear': true},
          {'title': null, 'linear': false},
          {'title': 'Third', 'linear': true},
        ],
        'contents': [
          {'index': 0, 'anchor': null, 'title': 'First'},
          {'index': 0, 'anchor': 'mid', 'title': 'Middle'},
          {'index': 2, 'anchor': null, 'title': 'Third'},
        ],
      });
      await say(tester, pages.single, {
        'type': 'page',
        'index': 0,
        'anchor': null,
        'title': 'First page',
        'narrated': true,
      });
      return pages.single;
    }

    testWidgets('turns its chapters, jumps to its contents and changes size', (
      tester,
    ) async {
      final page = await opened(tester);
      expect(page.document, contains("media-src blob:"));
      expectOne(find.text('page of b.epub'));
      expectOne(find.text('Chapter 1 of 3 · 6 B'));
      expect(buttonEnabled(tester, 'Previous chapter'), isFalse);
      await tap(tester, find.byTooltip('Next chapter'));
      expect(page.calls, ['show [2,null]']);
      await say(tester, page, {
        'type': 'page',
        'index': 2,
        'anchor': null,
        'title': null,
        'narrated': false,
      });
      expectOne(find.text('Chapter 3 of 3 · 6 B'));
      expect(buttonEnabled(tester, 'Next chapter'), isFalse);

      await tap(tester, find.text('Third'));
      expectOne(find.text('Chapter 2'));
      await tap(tester, find.text('Middle'));
      expect(page.calls.last, 'show [0,"mid"]');
      await say(tester, page, {
        'type': 'page',
        'index': 0,
        'anchor': 'mid',
        'title': 'First page',
        'narrated': false,
      });
      expectOne(find.text('Middle'));

      expect(buttonEnabled(tester, 'Reset reading size'), isFalse);
      await tap(tester, find.byTooltip('Decrease reading size'));
      await tap(tester, find.byTooltip('Decrease reading size'));
      expectOne(find.text('50%'));
      expect(buttonEnabled(tester, 'Decrease reading size'), isFalse);
      await tap(tester, find.byTooltip('Reset reading size'));
      expect(page.calls.skip(2), ['zoom [0.75]', 'zoom [0.5]', 'zoom [1.0]']);
    });

    testWidgets('reads aloud, opens links outside and keeps going after a '
        'broken chapter', (tester) async {
      final browse = Links.browse;
      addTearDown(() => Links.browse = browse);
      final browsed = <String>[];
      Links.browse = (url) async => browsed.add(url);
      final page = await opened(tester, rightToLeft: true);
      expect(
        tester.getCenter(iconButton('Next chapter')).dx,
        lessThan(tester.getCenter(iconButton('Previous chapter')).dx),
      );
      await tap(tester, find.text('Read aloud'));
      expect(page.calls, ['narrate []']);
      await say(tester, page, {
        'type': 'narration',
        'playing': true,
        'failed': false,
      });
      expectOne(find.text('Pause narration'));
      await say(tester, page, {
        'type': 'narration',
        'playing': false,
        'failed': true,
      });
      expectOne(find.text('Could not play narration.'));
      await say(tester, page, {'type': 'link', 'url': 'https://example.com/x'});
      expect(browsed, ['https://example.com/x']);

      await tap(tester, find.byTooltip('Next chapter'));
      await say(tester, page, {
        'type': 'failed',
        'index': 2,
        'code': 'xml-invalid',
      });
      expectOne(
        find.text('This document contains invalid or unsupported XML.'),
      );
      expect(page.closed, isFalse);
      await tap(tester, find.byTooltip('Previous chapter'));
      expect(page.calls.last, 'show [0,null]');
    });

    testWidgets('that is locked opens with its password', (tester) async {
      final pages = fakePages();
      final session = FakeSession()..assets['b.epub'] = assetFile('<book>');
      await openFile(tester, session, 'b.epub');
      await say(tester, pages.single, {'type': 'password', 'incorrect': false});
      expectOne(find.text('This file requires a password.'));
      await tester.enterText(find.byType(EditableText).last, 'right');
      await tester.tap(find.text('Unlock'));
      await tester.pump();
      expect(pages.single.calls, ['open ["right"]']);
      expectNone(find.text('This file requires a password.'));
      await tester.pump(const Duration(seconds: 30));
      expect(pages.single.closed, isTrue);
    });

    testWidgets('that cannot open or loses its page says so', (tester) async {
      final pages = fakePages();
      final session = FakeSession()
        ..assets['drm.epub'] = assetFile('a')
        ..assets['gone.epub'] = assetFile('b');
      final files = await openFile(tester, session, 'drm.epub');
      await say(tester, pages.single, {'type': 'failed', 'code': 'epub-drm'});
      expectOne(
        find.text(
          'This ebook requires a reader that supports its DRM. Save it or open '
          'it in another app.',
        ),
      );
      expect(pages.single.closed, isTrue);
      files.open('gone.epub');
      await tester.pumpAndSettle();
      pages.last.gone('');
      await tester.pumpAndSettle();
      expectOne(
        find.text(
          'Could not preview this file. Save it or open it in another app.',
        ),
      );
    });
  });

  testWidgets('Find opens only over text and never keeps the file before', (
    tester,
  ) async {
    final pages = fakePages();
    final session = FakeSession()
      ..files['a.txt'] = 'needle in a file'
      ..assets['a.zip'] = assetFile('<zip>')
      ..assets['b.epub'] = assetFile('<book>')
      ..databases['c.db'] = FakeDatabase({
        'People': _people(2),
        'Empty': [
          ['id'],
        ],
      });
    final focus = FocusNode();
    addTearDown(focus.dispose);
    Future<int> found(String text) async {
      focus.requestFocus();
      await tester.pump();
      await tester.sendKeyDownEvent(.meta);
      await tester.sendKeyEvent(.keyF);
      await tester.sendKeyUpEvent(.meta);
      await tester.pumpAndSettle();
      final bar = find.byType(FileFindBar);
      if (bar.evaluate().isEmpty) return -1;
      final field = find.descendant(
        of: bar,
        matching: find.byType(EditableText),
      );
      await tester.enterText(field, text);
      await tester.pumpAndSettle();
      final count = find.textContaining(RegExp(r'^\d+/\d+$'));
      return int.parse(tester.widget<Text>(count).data!.split('/').last);
    }

    final files = await openFile(tester, session, 'a.txt', focus: focus);
    expect(await found('needle'), 1);
    files.open('b.epub');
    await tester.pumpAndSettle();
    expect(await found('needle'), -1);
    files.open('a.zip');
    await tester.pumpAndSettle();
    await say(tester, pages.last, _opened([_entry('t.txt', size: 4)]));
    expect(await found('needle'), -1);
    await tap(tester, find.text('t.txt'));
    await say(tester, pages.last, _read(0, utf8.encode('two needle needle')));
    expect(await found('needle'), 2);
    files.open('c.db');
    await tester.pumpAndSettle();
    expect(await found('Person'), 2);
    await tap(tester, find.byTooltip('Close find'));
    await tap(tester, find.text('People (2 rows)'));
    await tap(tester, find.text('Empty (0 rows)'));
    expect(await found('Person'), -1);
  });

  test('names sort by their numbers', () {
    final names = ['b', 'a10', 'a9', 'a09b', 'a1b10', 'a1b2', 'a', 'a1.txt'];
    expect(names..sort(compareNames), [
      'a',
      'a1.txt',
      'a1b2',
      'a1b10',
      'a9',
      'a09b',
      'a10',
      'b',
    ]);
  });

  test('a message longer than its limit is never decoded', () {
    expect(heard('{"type":"page"}'), {'type': 'page'});
    expect(heard('{"type":"oversized"}'), isNull);
    expect(heard('[${' ' * mostToldAtOnce}'), isNull);
  });

  testWidgets('a page that tells too much ends in words', (tester) async {
    final pages = fakePages();
    final session = FakeSession()..assets['a.zip'] = assetFile('<zip>');
    await openFile(tester, session, 'a.zip');
    pages.single.gone('preview-too-large');
    await tester.pumpAndSettle();
    expect(pages.single.closed, isTrue);
    expectOne(find.text('This file has too much content to preview.'));
  });

  test('a file cannot end the script that carries it', () async {
    TestWidgetsFlutterBinding.ensureInitialized();
    final document = await sealedEngineDocument(
      scripts: ['unpack'],
      start: 'startArchive',
      options: {'name': '</script><script>alert(1)</script>\u2028'},
      bytes: .fromList(utf8.encode('</script>')),
    );
    expect('</script>'.allMatches(document), hasLength(2));
    final sealed = document.indexOf('sealPage("");');
    expect(sealed, greaterThan(0));
    expect(sealed, lessThan(document.indexOf('const engine=')));
    expect(document, isNot(contains('\u2028')));
    final nonces = {
      for (var at = 0; at < 2; at++)
        RegExp("nonce-([^']+)'").firstMatch(
          await sealedEngineDocument(
            scripts: const [],
            start: 'startArchive',
            options: const {},
          ),
        )![1],
    };
    expect(nonces, hasLength(2));
  });
}
