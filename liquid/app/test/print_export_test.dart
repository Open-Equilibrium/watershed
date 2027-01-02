import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/print_files.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/print_html.dart';
import 'package:liquid/src/workspace/print_page.dart';
import 'package:liquid/src/workspace/table_tabs.dart';

import 'core_kit.dart';

void main() {
  test('a reference outside the document stays plain text', () async {
    final html = PrintHtml()..internal('outside', 'Other Page');
    final file = await html.finish('Page', const PrintSettings(), []).join();
    expect(file, contains('Other Page'));
    expect(file, isNot(contains('href="#p-outside"')));
  });

  testWidgets('printed group labels and totals use the field unit', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [
      TablePart([expenseRow('r1', 'Share', '2026-11-01', 'food', 0.5, true)]),
    ]);
    final amount = kit.id('amount');
    kit.change(
      mutation(
        .setFieldFormat,
        block: kit.blockAt(0),
        field: amount,
        format: const BridgeNumberFormat(
          style: .percent,
          currency: '',
          thousands: false,
        ),
      ),
    );
    for (final (kind, label, shown) in [
      (BridgeTotal.sum, 'Sum', 3),
      (BridgeTotal.count, 'Count', 2),
    ]) {
      kit.retab(
        (tab) => copiedTab(
          tab,
          group: (amount,),
          totals: [BridgeFieldTotal(field: amount, total: kind)],
        ),
      );
      await tester.pumpAndSettle();
      final printed = await tester.runAsync(
        () => PrintPage(
          kit.workspace,
          NumberFormat.decimalPattern('de'),
          'en_US',
        ).render(kit.page, const PrintSettings(), subpages: false),
      );
      final table = printed!.split('<body>').last;
      expect('50%'.allMatches(table), hasLength(shown));
      expect(table, contains(label));
      if (kind == .count) expect(table, isNot(contains('100%')));
    }
  });

  testWidgets('printing many row Pages retains every title and field', (
    tester,
  ) async {
    const count = 33;
    final kit = CoreKit();
    await kit.show(tester, [TablePart(List.generate(count, namedRow))]);
    final table = kit.blockAt(0);
    for (var i = 0; i < count; i++) {
      final row = kit.core
          .ask(.rowPage, block: table, row: kit.id('r$i'))
          .rowPage!;
      kit.change(mutation(.addSection, page: row.page, text: 'Notes for $i'));
    }
    await tester.pumpAndSettle();
    final html = await tester.runAsync(
      () => PrintPage(
        kit.workspace,
        NumberFormat.decimalPattern('en_US'),
        'en_US',
      ).render(kit.page, const PrintSettings(), subpages: true),
    );
    for (final tag in ['Notes for ', '<h1>Row ', '<b>Amount</b>']) {
      expect(tag.allMatches(html!), hasLength(count), reason: tag);
    }
  });

  testWidgets('hidden Board columns exclude nested row Pages', (tester) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenses)]);
    kit.retab(
      (tab) => copiedTab(
        tab,
        group: (kit.id('category'),),
        folded: [textValue(.select, kit.id('food'))],
      ),
    );
    String page(String table, String row) =>
        kit.core.ask(.rowPage, block: table, row: row).rowPage!.page;
    final inner = kit
        .change(
          mutation(
            .addDatabaseBlock,
            page: page(kit.blockAt(0), kit.id('r1')),
            text: 'Checklist',
          ),
        )
        .block!;
    final row = kit.change(mutation(.addRow, block: inner)).row!;
    kit.change(
      mutation(.addSection, page: page(inner, row), text: 'Bring the receipt'),
    );
    await tester.pumpAndSettle();
    Future<String?> render() => tester.runAsync(
      () => PrintPage(
        kit.workspace,
        NumberFormat.decimalPattern('en_US'),
        'en_US',
      ).render(kit.page, const PrintSettings(), subpages: true),
    );
    final result = await render();
    expect(result, contains('Groceries'));
    expect(result, contains('Bring the receipt'));
    kit.retab(
      (tab) => copiedTab(tab, layout: .list, cards: ([kit.id('paid')],)),
    );
    await tester.pumpAndSettle();
    final list = await render();
    expect(list, contains('Bring the receipt'));
    expect(list!.split('</table>').first, isNot(contains('84.2')));
    expect(list, contains('84.2'));
    kit.retab((tab) => copiedTab(tab, layout: .board, cards: (null,)));
    await tester.pumpAndSettle();
    expect(find.text('Groceries'), findsNothing);
    final board = await render();
    expect(board, contains('Electricity'));
    expect(board, isNot(contains('Groceries')));
    expect(board, isNot(contains('Bring the receipt')));
  });

  testWidgets('a changed Table restarts without missing or repeated rows', (
    tester,
  ) async {
    final kit = CoreKit();
    await kit.show(tester, [TablePart(expenseRows)]);
    final page = PrintPage(
      kit.workspace,
      NumberFormat.decimalPattern('en_US'),
      'en_US',
    );
    var changed = false;
    page.progress = (message) {
      if (changed || !message.startsWith('Preparing Table row')) return;
      changed = true;
      kit.change(
        mutation(.removeRow, block: kit.blockAt(0), row: kit.id('r1')),
      );
    };
    final printed = await tester.runAsync(
      () => page.render(kit.page, const PrintSettings(), subpages: false),
    );
    final body = printed!.split('<body>').last;
    expect(body, isNot(contains('Groceries')));
    for (final name in ['Electricity', 'Rent']) {
      expect(name.allMatches(body), hasLength(1));
    }
  });

  testWidgets('Calendar leaves unselected fields private', (tester) async {
    final kit = CoreKit();
    final now = DateTime.now().toIso8601String().substring(0, 10);
    await kit.show(tester, [
      TablePart([expenseRow('c', 'Dentist', now, 'home', 777, false)]),
    ]);
    kit.retab((tab) => copiedTab(tab, layout: .calendar));
    await tester.pumpAndSettle();
    final printed = await tester.runAsync(
      () => PrintPage(
        kit.workspace,
        NumberFormat.decimalPattern('en_US'),
        'en_US',
      ).render(kit.page, const PrintSettings(), subpages: false),
    );
    final cells = RegExp(
      r'<td>(.*?)</td>',
      dotAll: true,
    ).allMatches(printed!).map((match) => match[1]);
    expect(cells, contains('Dentist'));
    expect(cells, isNot(contains('777')));
  });

  testWidgets(
    'print only the filtered rows in View order, with text and files',
    (tester) async {
      final kit = CoreKit();
      await kit.show(tester, [
        const TextPart('Notes & costs'),
        TablePart(expenseRows),
        const CodePart('</code><img src="https://example.org">'),
        const MediaPart('plan.pdf', [1]),
        const UnknownPart('Future'),
      ]);
      final area = kit.core.areas.single.id;
      final child = kit.change(
        mutation(.createPage, area: area, parent: kit.page, text: 'Receipts'),
      );
      kit.change(mutation(.addSection, page: child.page, text: 'Bus ticket'));
      kit.change(mutation(.createPage, area: area, text: 'Unrelated'));
      final view = kit.views[1];
      final tab = view.tabs.first;
      final next = copiedTab(
        tab,
        sorts: [BridgeSort(field: kit.id('amount'), descending: true)],
        filters: [
          BridgeFilter(
            field: kit.id('amount'),
            matches: .above,
            value: cell(.number, number: 90),
          ),
        ],
      );
      kit.change(
        mutation(
          .setTab,
          page: kit.page,
          view: view.id,
          tab: tab.id,
          tabs: [tab, next],
        ),
      );
      await tester.pumpAndSettle();
      final html = await tester.runAsync(
        () => PrintPage(
          kit.workspace,
          NumberFormat.decimalPattern('en_US'),
          'en_US',
        ).render(kit.page, const PrintSettings(), subpages: true),
      );
      expect(html, contains('Notes &amp; costs'));
      expect(html, contains('plan.pdf'));
      expect(html, contains('Bus ticket'));
      expect(html, isNot(contains('Unrelated')));
      expect(html, contains('Future'));
      expect(html, isNot(contains('Groceries')));
      expect(html, contains('Rent'));
      expect(html!.indexOf('Rent'), lessThan(html.indexOf('Electricity')));
      expect(html, isNot(contains('<img src="https:')));
    },
  );

  test('private print copies expire without deleting other files', () async {
    final parent = await Directory.systemTemp.createTemp();
    addTearDown(() => parent.delete(recursive: true));
    final folder = PrintFiles.linux(parent.path).folder;
    expect(
      folder.path
          .substring(parent.path.length + 1)
          .split('/')
          .any((part) => part.startsWith('.')),
      isFalse,
    );
    final file = await PrintFiles(folder).write('private');
    expect((await folder.stat()).mode & 63, 0);
    expect((await file.stat()).mode & 63, 0);
    final other = await File('${folder.path}/keep.html').create();
    await PrintFiles(folder).clear();
    expect(await file.exists(), isFalse);
    expect(await other.exists(), isTrue);
  });

  test(
    'print cleanup leaves occupied folders and their permissions alone',
    () async {
      final home = await Directory.systemTemp.createTemp();
      addTearDown(() => home.delete(recursive: true));
      final files = PrintFiles.linux(home.path);
      final folder = await files.folder.create();
      final other = await File('${folder.path}/page-${'a' * 32}.html').create();
      await Process.run('/bin/chmod', ['755', folder.path]);
      final mode = (await folder.stat()).mode;
      await files.clear();
      final copy = await files.write('private');
      expect(copy.parent.parent.path, isNot(folder.path));
      await PrintFiles.linux(home.path).clear();
      expect(await copy.parent.parent.exists(), isFalse);
      expect(await other.exists(), isTrue);
      expect((await folder.stat()).mode, mode);
      final link = Link('${folder.path}/${copy.parent.path.split('/').last}');
      await link.create(home.path);
      final bait = await File('${home.path}/${copy.path.split('/').last}')
          .create();
      await files.clear();
      expect(await bait.exists(), isTrue);
      await link.delete();
      await other.delete();
      await expectLater(
        files.writeParts(Stream.error(const FormatException())),
        throwsFormatException,
      );
      expect(await folder.exists(), isFalse);
    },
  );

  test('print photos fit the paper at 300 dpi without enlargement', () {
    const paper = PrintSettings();
    expect(paper.pixels(4800, 3200), (2055, 1370));
    expect(paper.pixels(320, 200), (320, 200));
  });

  test('only explicit web and mail links can leave the print file', () async {
    const title = '</title><script>unexpected()</script>';
    final html = PrintHtml();
    html.link('javascript:alert(1)', 'read');
    html.link('https://example.org/"', '<svg onload="bad()">');
    final file = await html.finish(title, const PrintSettings(), []).join();
    expect(file, contains("default-src 'none'"));
    expect(file, contains("script-src 'sha256-"));
    expect(file, contains('&lt;svg'));
    expect(file, contains('href="https://example.org/'));
    expect(file, isNot(contains('javascript:')));
    expect(file, isNot(contains(title)));
    expect('<script>'.allMatches(file), hasLength(1));
  });
}
