import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/file_preview.dart';
import 'package:liquid/src/agent/sealed_engine.dart';
import 'package:liquid/src/workspace/pdf_pages.dart';

import 'preview_kit.dart';
import 'steps_kit.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  Future<FakePage> opened(List<FakePage> pages, int n, List<num> box) async {
    while (pages.length < n) {
      await Future<void>.delayed(Duration.zero);
    }
    final page = pages[n - 1];
    page.tell({'type': 'part', 'path': 'previews/pdf.pack'});
    page.tell({
      'type': 'opened',
      'boxes': [box],
    });
    return page;
  }

  test(
    'Linux refuses large files without asking for the first range',
    () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      await expectLater(
        PdfPages.openRanged(101 << 20, (_, _) => fail('read')),
        throwsA(
          isA<PdfUnreadable>().having(
            (e) => e.toString(),
            'limit',
            contains('50 MB'),
          ),
        ),
      );
    },
  );

  test('invalid sheets, marks and pixel lengths end the page', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    final pages = fakePages();
    for (final width in [double.infinity, -1, 200, 201]) {
      final opening = PdfPages.open(Uint8List(4));
      final page = await opened(pages, pages.length + 1, [
        0,
        0,
        width,
        300,
        90,
      ]);
      if (width == 200) {
        final pdf = await opening;
        expect(pdf.sizes.single, const Size(300, 200));
        final found = pdf.search('ink');
        await Future<void>.delayed(Duration.zero);
        page.tell({
          'type': 'found',
          'incomplete': false,
          'matches': [
            [-1, 0, 1, 2, 3],
          ],
        });
        await expectLater(found, throwsA(isA<PdfUnreadable>()));
      } else if (width == 201) {
        final pdf = await opening;
        final picture = pdf.render(0, 900);
        await Future<void>.delayed(Duration.zero);
        page.tell({'type': 'drawn', 'pixels': 'AAAA'});
        await expectLater(picture, throwsA(isA<PdfUnreadable>()));
      } else {
        await expectLater(opening, throwsA(isA<PdfUnreadable>()));
      }
      expect(page.closed, isTrue);
    }
    expect(heard('['), isNull);
    expect(heard('[]'), isNull);
  });

  testWidgets('closing Files while the PDF opens ends the page', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    try {
      final pages = fakePages();
      await showAlone(tester, PdfPreview(bytes: Uint8List(4)));
      await tester.pump();
      pages.single.gone('crash');
      await tester.pumpAndSettle();
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(pages, hasLength(2));
      await tester.pumpWidget(const SizedBox());
      expect(pages.every((page) => page.closed), isTrue);
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  test(
    'a failed Find keeps the document and its clipped marks usable',
    () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      final pages = fakePages();
      final opening = PdfPages.open(Uint8List(4));
      final page = await opened(pages, 1, [16.03, 0, 300.07 - 16.03, 842, 0]);
      final pdf = await opening;
      addTearDown(pdf.close);
      final failed = pdf.search('ink');
      await Future<void>.delayed(Duration.zero);
      page.tell({'type': 'failed', 'code': 'limit'});
      await expectLater(failed, throwsA(isA<PdfUnreadable>()));
      expect(page.closed, isFalse);
      final found = pdf.search('edge');
      await Future<void>.delayed(Duration.zero);
      page.tell({
        'type': 'found',
        'incomplete': false,
        'matches': [
          [0, 295.07, 696.4, 300.07, 714.4],
        ],
      });
      expect((await found).single.index, 0);
      final slow = pdf.search('slow');
      await Future<void>.delayed(Duration.zero);
      pdf.cancelFind!();
      await expectLater(slow, throwsA(isA<PdfUnreadable>()));
      expect(page.closed, isTrue);
    },
  );

  test(
    'opening a seventh PDF retires the oldest and reopens it on use',
    () async {
      debugDefaultTargetPlatformOverride = TargetPlatform.linux;
      addTearDown(() => debugDefaultTargetPlatformOverride = null);
      final pages = fakePages();
      const box = [0, 0, 300, 400, 0];
      final docs = <PdfPages>[];
      for (var i = 1; i <= 6; i++) {
        final next = PdfPages.open(Uint8List(4));
        await opened(pages, i, box);
        final doc = await next;
        addTearDown(doc.close);
        docs.add(doc);
      }
      final searches = [for (final doc in docs) doc.search('busy')];
      await Future<void>.delayed(Duration.zero);
      final seventh = PdfPages.open(Uint8List(4));
      await Future<void>.delayed(Duration.zero);
      expect(pages, hasLength(6));
      for (final page in pages) {
        page.tell({'type': 'found', 'incomplete': false, 'matches': []});
      }
      await Future.wait(searches);
      await opened(pages, 7, box);
      addTearDown((await seventh).close);
      expect(pages.where((p) => !p.closed), hasLength(6));
      expect(pages.first.closed, isTrue);
      final search = docs.first.search('again');
      await opened(pages, 8, box);
      await Future<void>.delayed(Duration.zero);
      pages.last.tell({'type': 'found', 'incomplete': false, 'matches': []});
      expect(await search, isEmpty);
      expect(pages.where((p) => !p.closed), hasLength(6));
    },
  );
}
