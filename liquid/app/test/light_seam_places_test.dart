import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'agent_review_test.dart' show announce, pendingOf;
import 'page_kit.dart';
import 'row_pages_kit.dart';
import 'seam_kit.dart';

BridgeReviewMark _mark(
  BridgeReviewMarkKind kind,
  String action,
  String block, {
  String? row,
  String? field,
}) => BridgeReviewMark(
  kind: kind,
  action: action,
  block: block,
  row: row,
  field: field,
);

Future<PageKit> _table(WidgetTester tester) async {
  final kit = PageKit();
  await kit.show(tester, [
    const TextPart('Autumn budget'),
    TablePart([
      ...expenseRows,
      BridgeRow(
        id: 'r4',
        cells: [
          BridgeFieldCell(
            field: 'name',
            value: cell(BridgeCellKind.text, text: 'Insurance'),
          ),
        ],
        computed: const [],
      ),
    ]),
  ]);
  return kit;
}

String _text(PageKit kit) => kit.fake.views[kit.page]![0].block;

String _expenses(PageKit kit) => kit.fake.views[kit.page]![1].block;

void _change(PageKit kit, String action, List<BridgeReviewMark> marks) {
  kit.fake.pending.insert(0, pendingOf(kit, action, 'Changed $action'));
  kit.fake.reviewMarksOf[kit.page] = BridgeReviewMarks(
    created: null,
    marks: [...?kit.fake.reviewMarksOf[kit.page]?.marks, ...marks],
  );
}

Future<void> _tell(WidgetTester tester, PageKit kit) async {
  kit.fake.announce(const BridgeResource(kind: BridgeResourceKind.reviews));
  for (var frame = 0; frame < 4; frame++) {
    await tester.pump();
  }
}

Future<void> _open(WidgetTester tester, PageKit kit, OpenPage? open) async {
  kit.workspace.open.value = open;
  for (var frame = 0; frame < 4; frame++) {
    await tester.pump();
  }
}

void main() {
  testWidgets('a Block, cells, an added row and removed rows carry the Light '
      'seam until they are kept', (tester) async {
    final kit = await _table(tester);
    final table = _expenses(kit);
    expect(seams, findsNothing);
    _change(kit, 'a1', [
      _mark(.block, 'a1', _text(kit)),
      _mark(.cell, 'a1', table, row: 'r1', field: 'amount'),
      _mark(.cell, 'a1', table, row: 'r2', field: 'category'),
      _mark(.cell, 'a1', table, row: 'r4', field: 'date'),
      _mark(.row, 'a1', table, row: 'r3'),
      _mark(.removed, 'a1', table),
    ]);
    await announce(tester, kit);

    expect(seams, findsNWidgets(6));
    final block = tester.getRect(find.byKey(Key('review seam ${_text(kit)}')));
    expect(
      block.contains(
        tester.getCenter(find.text('Autumn budget', findRichText: true).last),
      ),
      isTrue,
    );
    expect(seamOver(find.text('84.2')), findsOneWidget);
    expect(seamOver(find.text('Oct 30, 2026')), findsNothing);
    final tag = tester.getRect(
      find.descendant(
        of: find.byKey(const Key('review cell r2 category')),
        matching: seams,
      ),
    );
    final empty = tester.getRect(
      find.descendant(
        of: find.byKey(const Key('review cell r4 date')),
        matching: seams,
      ),
    );
    expect(empty.width, greaterThan(tag.width));
    final row = tester.getRect(find.byKey(const Key('review row r3')));
    expect(row.contains(tester.getCenter(find.text('Rent'))), isTrue);
    expect(row.contains(tester.getCenter(find.text('950'))), isTrue);
    expect(seamOver(find.text('Rent')), findsNothing);
    expect(seamOver(find.text('1 row removed by Tide')), findsOneWidget);

    await tester.tap(find.byKey(const Key('review keep')));
    await tester.pumpAndSettle();
    expect(seams, findsNothing);
  });

  for (final layout in [BridgeLayout.board, BridgeLayout.calendar]) {
    testWidgets('a ${layout.name} shows the seam around the whole card', (
      tester,
    ) async {
      final kit = TicketKit();
      await kit.showTickets(tester);
      final view = kit.fake.views[kit.page]!.first;
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.setTabLayout,
          page: kit.page,
          view: view.id,
          tab: view.tabs.first.id,
          layout: layout,
        ),
      );
      await tester.pumpAndSettle();
      _change(kit, 'a1', [
        _mark(.cell, 'a1', kit.tickets, row: 't1', field: 'due'),
      ]);
      await announce(tester, kit);
      expect(seamOver(find.text('CSV export breaks')), findsOneWidget);
      expect(seamOver(find.text('Quotes are lost')), findsNothing);
    });
  }

  testWidgets('a row’s Page shows the seam around the changed field', (
    tester,
  ) async {
    final kit = TicketKit();
    await kit.showTickets(tester, written: {'t1': 'Steps'});
    final page = kit.pageOf('t1');
    kit.fake.pending.add(pendingOf(kit, 'a1', 'Changed', pages: [page]));
    kit.fake.reviewMarksOf[page] = BridgeReviewMarks(
      created: null,
      marks: [_mark(.cell, 'a1', kit.tickets, row: 't1', field: 'status')],
    );
    await kit.openRow(tester, kit.tickets, 't1');
    await announce(tester, kit);
    expect(seams, findsOneWidget);
    expect(seamOver(find.text('Open')), findsOneWidget);
  });

  testWidgets('a Page an agent created shows the seam around its banner', (
    tester,
  ) async {
    final kit = PageKit();
    await kit.show(tester, const [TextPart('Vendors')]);
    kit.fake.pending.add(pendingOf(kit, 'a1', 'Created the Page'));
    kit.fake.reviewMarksOf[kit.page] = const BridgeReviewMarks(
      created: 'a1',
      marks: [],
    );
    await announce(tester, kit);
    expect(
      seamOver(find.textContaining('Tide created this Page')),
      findsOneWidget,
    );
  });

  testWidgets('a change made in view is lit at once, a later one alone', (
    tester,
  ) async {
    final kit = await _table(tester);
    final table = _expenses(kit);
    _change(kit, 'a1', [
      _mark(.block, 'a1', _text(kit)),
      _mark(.cell, 'a1', table, row: 'r1', field: 'amount'),
    ]);
    await _tell(tester, kit);
    expect(lit(tester), 2);
    await tester.pumpAndSettle();
    expect(lit(tester), 0);
    expect(seams, findsNWidgets(2));

    _change(kit, 'a2', [_mark(.row, 'a2', table, row: 'r3')]);
    await _tell(tester, kit);
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a change made while away is lit when its Page is opened, and '
      'not the second time', (tester) async {
    final kit = await _table(tester);
    final open = kit.workspace.open.value;
    await _open(tester, kit, null);
    await tester.pumpAndSettle();
    _change(kit, 'a1', [_mark(.block, 'a1', _text(kit))]);
    await announce(tester, kit);
    expect(seams, findsNothing);

    await _open(tester, kit, open);
    expect(lit(tester), 1);
    await tester.pumpAndSettle();

    await _open(tester, kit, null);
    await tester.pumpAndSettle();
    await _open(tester, kit, open);
    expect(seams, findsOneWidget);
    expect(lit(tester), 0);
    await tester.pumpAndSettle();
  });
}
