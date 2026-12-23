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
            value: cell(.text, text: 'Insurance'),
          ),
        ],
        computed: const [],
      ),
      BridgeRow(
        id: 'r5',
        cells: [
          BridgeFieldCell(
            field: 'name',
            value: cell(.text, text: ''),
          ),
        ],
        computed: const [],
      ),
    ]),
  ]);
  return kit;
}

Future<TicketKit> _tickets(
  WidgetTester tester, {
  BridgeLayout layout = .table,
}) async {
  final kit = TicketKit();
  await kit.showTickets(tester, written: {'t1': 'Steps'}, layout: layout);
  final held = kit.fake.databases[kit.tickets]!;
  kit.fake.databases[kit.tickets] = BridgeDatabase(
    name: held.name,
    fields: [
      ...held.fields,
      const BridgeField(
        id: 'agent',
        name: 'Agent',
        kind: .agent,
        options: [],
        formula: '',
      ),
    ],
  );
  kit.fake.announce(BridgeResource(kind: .table, block: kit.tickets));
  await tester.pumpAndSettle();
  return kit;
}

Future<TicketKit> _rowPage(
  WidgetTester tester,
  List<BridgeReviewMark> Function(TicketKit kit) marks,
) async {
  final kit = await _tickets(tester);
  final page = kit.pageOf('t1');
  kit.fake.pending.add(pendingOf(kit, 'a1', 'Changed', pages: [page]));
  kit.fake.reviewMarksOf[page] = BridgeReviewMarks(
    created: null,
    marks: marks(kit),
  );
  await kit.openRow(tester, kit.tickets, 't1');
  await announce(tester, kit);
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
  kit.fake.announce(const BridgeResource(kind: .reviews));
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
      _mark(.cell, 'a1', table, row: 'r5', field: 'name'),
      _mark(.row, 'a1', table, row: 'r3'),
      _mark(.removed, 'a1', table),
    ]);
    await announce(tester, kit);

    expect(seams, findsNWidgets(7));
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
    for (final empty in ['r4 date', 'r5 name']) {
      final seam = find.descendant(
        of: find.byKey(Key('review cell $empty')),
        matching: seams,
      );
      expect(tester.getSize(seam).width, greaterThan(tag.width));
    }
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
          .setTabLayout,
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

  for (final layout in [
    BridgeLayout.table,
    BridgeLayout.board,
    BridgeLayout.calendar,
  ]) {
    testWidgets('in a View over two Tables as a ${layout.name}, a changed row '
        'of the second Table shows the seam', (tester) async {
      final kit = TicketKit();
      await kit.showTickets(tester);
      final fields = kit.fake.databases[kit.tickets]!.fields;
      final epics = kit.fake.databases[kit.epics]!;
      kit.fake.databases[kit.epics] = BridgeDatabase(
        name: epics.name,
        fields: [...epics.fields, fields.firstWhere((at) => at.id == 'due')],
      );
      final today = DateTime.now().toIso8601String().substring(0, 10);
      kit.fake.rows[kit.epics] = [
        for (final row in kit.fake.rows[kit.epics]!)
          BridgeRow(
            id: row.id,
            cells: [
              ...row.cells,
              BridgeFieldCell(
                field: 'due',
                value: cell(.date, text: today),
              ),
            ],
            computed: const [],
          ),
      ];
      final [view, second] = kit.fake.views[kit.page]!;
      for (final change in [
        mutation(.removeView, page: kit.page, view: second.id),
        mutation(
          .setViewTables,
          page: kit.page,
          view: view.id,
          tables: [kit.tickets, kit.epics],
        ),
        mutation(
          .setTabLayout,
          page: kit.page,
          view: view.id,
          tab: view.tabs.first.id,
          layout: layout,
        ),
      ]) {
        await kit.workspace.apply(change);
      }
      await tester.pumpAndSettle();
      _change(kit, 'a1', [
        _mark(.cell, 'a1', kit.epics, row: 'e1', field: 'title'),
        _mark(.row, 'a1', kit.epics, row: 'e1'),
      ]);
      await announce(tester, kit);
      final places = layout == .table
          ? ['review cell e1 title', 'review row e1']
          : ['review card e1'];
      for (final place in places) {
        expect(find.byKey(ValueKey(place)), findsOneWidget);
      }
      expect(seams, findsNWidgets(places.length));
      expect(seamOver(find.text('Quotes are lost')), findsNothing);
    });
  }

  testWidgets('a row’s Page shows the seam around the changed field', (
    tester,
  ) async {
    await _rowPage(
      tester,
      (kit) => [_mark(.cell, 'a1', kit.tickets, row: 't1', field: 'status')],
    );
    expect(seams, findsOneWidget);
    expect(seamOver(find.text('Open')), findsOneWidget);
  });

  testWidgets('a row’s Page shows the seam around its title and its Agent '
      'field', (tester) async {
    final kit = await _rowPage(
      tester,
      (kit) => [
        _mark(.cell, 'a1', kit.tickets, row: 't1', field: 'title'),
        _mark(.cell, 'a1', kit.tickets, row: 't1', field: 'agent'),
      ],
    );
    expect(seams, findsNWidgets(2));
    expect(seamOver(find.byKey(const Key('page-title'))), findsOneWidget);
    expect(seamOver(find.text('Not assigned')), findsOneWidget);
    expect(kit.titleShown(tester), 'CSV export breaks');
  });

  testWidgets('a row an agent added shows one seam around its fields', (
    tester,
  ) async {
    await _rowPage(
      tester,
      (kit) => [_mark(.row, 'a1', kit.tickets, row: 't1')],
    );
    expect(seams, findsOneWidget);
    final row = tester.getRect(find.byKey(const Key('review row t1')));
    for (final field in ['Status', 'Not assigned']) {
      expect(row.contains(tester.getCenter(find.text(field))), isTrue);
    }
  });

  testWidgets('the open card shows the seam around its title and Agent field', (
    tester,
  ) async {
    final kit = await _tickets(tester, layout: .board);
    _change(kit, 'a1', [
      _mark(.cell, 'a1', kit.tickets, row: 't1', field: 'title'),
      _mark(.cell, 'a1', kit.tickets, row: 't1', field: 'agent'),
    ]);
    await announce(tester, kit);
    await tester.tap(find.byKey(const Key('board card')).first);
    await tester.pumpAndSettle();
    final popover = find.byKey(const Key('row popover'));
    final inside = find.descendant(of: popover, matching: seams);
    expect(inside, findsNWidgets(2));
    final title = find.descendant(
      of: popover,
      matching: find.widgetWithText(TextField, 'CSV export breaks'),
    );
    expect(find.ancestor(of: title, matching: seams), findsOneWidget);
    expect(seamOver(find.text('Not assigned')), findsOneWidget);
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
