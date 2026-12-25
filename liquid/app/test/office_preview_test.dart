import 'dart:convert';
import 'dart:io';

import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/workspace/section/section_links.dart';

import 'core_library.dart';
import 'fake_backend.dart';
import 'focus_kit.dart';
import 'preview_kit.dart';

void main() {
  setUpAll(() => CoreLibrary.instance);

  Future<FakePage> opened(WidgetTester tester, String path) async {
    final pages = fakePages();
    final session = FakeSession()..assets[path] = assetFile('<file>');
    await openFile(tester, session, path);
    return pages.single;
  }

  testWidgets('a text document turns its pages and changes its size', (
    tester,
  ) async {
    final page = await opened(tester, 'notes.ODT');
    expect(page.document, contains('"kind":"odt"'));
    expect(page.document, isNot(contains('wasm-unsafe-eval')));
    await say(tester, page, {
      'type': 'document',
      'navigation': 'page',
      'titles': [null, null],
    });
    await say(tester, page, {'type': 'page', 'index': 0});
    expectOne(find.text('page of notes.ODT'));
    expectOne(find.text('Page 1 of 2'));
    expectOne(find.text('2 pages · 6 B'));
    expectOne(
      find.text(
        'Text and images. Layout and embedded objects may differ from the '
        'original.',
      ),
    );
    expect(buttonEnabled(tester, 'Previous page'), isFalse);
    await tap(tester, find.byTooltip('Next page'));
    await tap(tester, find.byTooltip('Increase reading size'));
    expect(page.calls, ['show [1]', 'zoom [1.25]']);
    expectOne(find.text('Page 2 of 2'));
    expect(buttonEnabled(tester, 'Next page'), isFalse);
  });

  testWidgets('a locked document opens with its password and then fails in '
      'words', (tester) async {
    final page = await opened(tester, 'deck.odp');
    await say(tester, page, {'type': 'password', 'incorrect': false});
    await tester.enterText(find.byType(EditableText).last, 'wrong');
    await tester.tap(find.text('Unlock'));
    await tester.pump();
    await say(tester, page, {'type': 'password', 'incorrect': true});
    expectOne(find.text('Incorrect password. Try again.'));
    await tester.enterText(find.byType(EditableText).last, 'right');
    await tester.tap(find.text('Unlock'));
    await tester.pump();
    expect(page.calls, ['open ["wrong"]', 'open ["right"]']);
    await say(tester, page, {'type': 'failed', 'code': 'odf-page-count'});
    expectOne(
      find.text(
        'This document has no pages or too many pages to preview. Save it or '
        'open it in another app.',
      ),
    );
    expect(page.closed, isTrue);
  });

  testWidgets('a workbook shows its sheets as tables with their own rows and '
      'columns', (tester) async {
    final page = await opened(tester, 'costs.ods');
    await say(tester, page, {
      'type': 'sheets',
      'sheets': [
        {
          'name': 'Costs',
          'rows': [
            ['rent', '900'],
            ['food'],
          ],
          'numbers': [0, 41],
          'columns': [0, 27],
          'truncated': true,
        },
        {
          'name': null,
          'rows': <Object?>[],
          'numbers': <Object?>[],
          'columns': <Object?>[],
          'truncated': false,
        },
      ],
    });
    expect(page.closed, isTrue);
    expectOne(find.text('Sheet 1 of 2 · 2 rows · 2 columns · 6 B'));
    expectOne(find.textContaining('Limited to 500 rows and 50 columns.'));
    for (final shown in ['A', 'AB', 'rent', '900', '1', '42']) {
      expectOne(find.text(shown, findRichText: true));
    }
    await tap(tester, find.text('Costs'));
    await tap(tester, find.text('Sheet 2'));
    expectOne(find.text('This sheet is empty.'));
    expect(buttonEnabled(tester, 'Next sheet'), isFalse);
  });

  testWidgets('a workbook runs its engine in the sealed page alone and is '
      'handed only the viewer', (tester) async {
    final page = await opened(tester, 'Costs.XLSX');
    expect(page.document, contains("blob: 'wasm-unsafe-eval'; worker-src"));
    expect(page.document, contains('"kind":"xlsx"'));
    final viewer = File('assets/office/viewer/failure.js').readAsBytesSync();
    for (final (path, content) in [
      ('viewer/failure.js', base64Encode(viewer)),
      ('viewer/../../licenses/LICENSE-roughjs', null),
      ('fonts/Missing.ttf.zst', null),
      ('../../FontManifest.json', null),
    ]) {
      page.tell({'type': 'part', 'path': path});
      await tester.pump();
      expect(page.calls.last, 'part ${jsonEncode([path, content])}');
    }
  });

  testWidgets('a workbook names its sheets, copies cells and opens links', (
    tester,
  ) async {
    final visited = <String>[];
    final browse = Links.browse;
    addTearDown(() => Links.browse = browse);
    Links.browse = (url) async => visited.add(url);
    final page = await opened(tester, 'costs.xlsx');
    page.tell({'type': 'prepared', 'truncated': true});
    await say(tester, page, {
      'type': 'sheets',
      'tabs': [
        {'index': 0, 'name': 'Costs'},
        {'index': 2, 'name': 'Plan'},
      ],
      'active': 0,
      'notice': 'This sheet could not be opened.',
    });
    for (final shown in [
      '2 sheets',
      'page of costs.xlsx',
      'This sheet could not be opened.',
      'Preview limited. Save it or open it in another app to read the full '
          'document.',
    ]) {
      expectOne(find.text(shown));
    }
    await tap(tester, find.text('Plan'));
    expect(page.calls, ['select [2]']);
    final text = await copied(
      tester,
      () => say(tester, page, {'type': 'copy', 'text': 'a\tb'}),
    );
    expect(text, 'a\tb');
    await say(tester, page, {'type': 'link', 'url': 'https://example.com/x'});
    expect(visited, ['https://example.com/x']);
  });

  testWidgets('a Word document counts its pages while they are laid out and '
      'only reads the file', (tester) async {
    final pages = fakePages();
    final session = FakeSession()..assets['lease.docx'] = assetFile('<file>');
    await openFile(tester, session, 'lease.docx');
    final page = pages.single;
    await say(tester, page, {'type': 'pages', 'count': 9, 'more': true});
    expectOne(find.text('9+ pages · Fit to width'));
    await say(tester, page, {'type': 'pages', 'count': 105, 'more': false});
    expectOne(find.text('105 pages · Fit to width'));
    for (final claimed in ['save', 'write', 'open', 'document', 'export']) {
      await say(tester, page, {
        'type': claimed,
        'path': 'lease.docx',
        'text': 'changed',
        'bytes': 'UEs=',
      });
    }
    expect(session.calls, ['list files ', 'read asset lease.docx']);
    expect(page.calls, isEmpty);
    expectOne(find.text('page of lease.docx'));
  });

  testWidgets('a presentation turns its slides and says why it failed', (
    tester,
  ) async {
    final page = await opened(tester, 'deck.pptx');
    await say(tester, page, {'type': 'slide', 'page': 1, 'count': 2});
    expectOne(find.text('2 slides · Fit to width'));
    expectOne(find.text('Slide 2 of 2'));
    expect(buttonEnabled(tester, 'Next slide'), isFalse);
    await tap(tester, find.byTooltip('Previous slide'));
    expect(page.calls, ['select [0]']);
    await say(tester, page, {'type': 'failed', 'code': 'office-render'});
    expect(page.closed, isTrue);
    expectOne(find.text('No preview for this file'));
    expectOne(
      find.text(
        'Could not render this Office document. Save it or open it in another '
        'app.',
      ),
    );
  });

  testWidgets('a presentation whose engine never answers ends in words', (
    tester,
  ) async {
    final page = await opened(tester, 'deck.pptx');
    page.tell({'type': 'prepared', 'truncated': false});
    await tester.pump(const Duration(seconds: 39));
    expect(page.closed, isFalse);
    await tester.pump(const Duration(seconds: 1));
    expect(page.closed, isTrue);
  });
}
