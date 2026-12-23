import 'package:flutter/material.dart';

import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/history.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'agent_review_test.dart' show AgentAtWork, ReviewedKit;
import 'core_kit.dart';
import 'row_pages_kit.dart';
import 'seam_kit.dart';

Future<ReviewedKit> _table(WidgetTester tester) async {
  final kit = ReviewedKit();
  await kit.show(tester, [
    TablePart([
      ...expenseRows,
      expenseRow('r4', 'Insurance', '2026-10-30', 'home', 40, false),
      expenseRow('r5', 'Old phone', '2026-10-30', 'home', 20, false),
    ]),
  ]);
  return kit;
}

extension on CoreKit {
  String addByAgent(String table, List<String> cells) {
    final added = core.agent('row add', {'table': table, 'set': cells}) as Map;
    return added['row'] as String;
  }

  void set(String table, String row, String cell) => core.agent('row set', {
    'table': table,
    'rows': [id(row)],
    'set': [cell],
  });
}

Future<TicketKit> _tickets(
  WidgetTester tester, {
  BridgeLayout layout = .table,
}) async {
  final kit = TicketKit();
  await kit.showTickets(tester, written: {'t1': 'Steps'}, layout: layout);
  kit
    ..letAgentDelete()
    ..change(
      mutation(
        .addField,
        block: kit.tickets,
        text: 'Agent',
        fieldKind: .agent,
        last: true,
      ),
    );
  await tester.pumpAndSettle();
  return kit;
}

void _markTitleAndAgent(TicketKit kit) {
  final fields = kit.core.database(kit.tickets).fields;
  kit.set(kit.tickets, 't1', 'Title=CSV export stops');
  final [pending] = kit.core.now((bridge) => bridge.toReview());
  kit.core.answers['review_marks'] = BridgeReviewMarks(
    created: null,
    marks: [
      for (final kind in [BridgeFieldKind.text, BridgeFieldKind.agent])
        BridgeReviewMark(
          kind: .cell,
          action: pending.action,
          block: kit.tickets,
          row: kit.id('t1'),
          field: fields.firstWhere((field) => field.kind == kind).id,
        ),
    ],
  );
}

Finder _cell(String row, [String field = '']) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith(
      'review cell $row $field',
    ),
    _ => false,
  },
);

Future<void> _soon(WidgetTester tester) async {
  for (var frame = 0; frame < 4; frame++) {
    await tester.pump();
  }
}

Future<void> _open(WidgetTester tester, CoreKit kit, OpenPage? open) async {
  kit.workspace.open.value = open;
  await _soon(tester);
}

void main() {
  testWidgets('a Block, cells, an added row and removed rows carry the Light '
      'seam until they are kept', (tester) async {
    final kit = await _table(tester);
    final table = kit.table;
    expect(seams, findsNothing);
    final made = kit.newApp().block;
    kit
      ..set(table, 'r1', 'Amount=90')
      ..set(table, 'r2', 'Category=Food')
      ..set(table, 'r4', 'Name=')
      ..agent('row rm', {
        'table': table,
        'rows': [kit.id('r5')],
      });
    final rent = kit.addByAgent(table, ['Name=New desk', 'Amount=950']);
    await tester.pumpAndSettle();

    expect(seams, findsNWidgets(6));
    final block = tester.getRect(find.byKey(Key('review seam $made')));
    expect(block.contains(tester.getCenter(find.text('Import').last)), isTrue);
    expect(seamOver(find.text('90')), findsOneWidget);
    expect(seamOver(find.text('Oct 30, 2026')), findsNothing);
    Rect lightOf(String row, String field) => tester.getRect(
      find.descendant(of: _cell(kit.id(row), kit.id(field)), matching: seams),
    );
    expect(
      lightOf('r4', 'name').width,
      greaterThan(lightOf('r2', 'category').width),
    );
    final row = tester.getRect(find.byKey(Key('review row $rent')));
    expect(row.contains(tester.getCenter(find.text('New desk'))), isTrue);
    expect(row.contains(tester.getCenter(find.text('950').last)), isTrue);
    expect(seamOver(find.text('New desk')), findsNothing);
    expect(seamOver(find.text('1 row removed by Tide')), findsOneWidget);

    await tester.tap(find.text('Keep all on Page'));
    await tester.pumpAndSettle();
    expect(seams, findsNothing);
  });

  for (final layout in [BridgeLayout.board, BridgeLayout.calendar]) {
    testWidgets('a ${layout.name} shows the seam around the whole card', (
      tester,
    ) async {
      final kit = TicketKit();
      await kit.showTickets(tester, layout: layout);
      kit
        ..letAgentDelete()
        ..set(kit.tickets, 't1', 'Status=Done');
      await tester.pumpAndSettle();
      expect(seamOver(find.text('CSV export breaks')), findsOneWidget);
      expect(seamOver(find.text('Quotes are lost')), findsNothing);
    });
  }

  for (final layout in [
    BridgeLayout.table,
    BridgeLayout.board,
    BridgeLayout.calendar,
  ]) {
    testWidgets('in a View over two Tables as a ${layout.name}, changed and '
        'added rows of the second Table show the seam', (tester) async {
      final kit = TicketKit();
      await kit.showTickets(tester);
      final now = DateTime.now();
      final month = now.toIso8601String().substring(0, 7);
      final day = '$month-${now.day == 15 ? 16 : 15}';
      final due = kit
          .change(
            mutation(
              .addField,
              block: kit.epics,
              text: 'Due',
              fieldKind: .date,
              last: true,
            ),
          )
          .field;
      final [view, second] = kit.views;
      kit
        ..change(
          mutation(
            .setCell,
            block: kit.epics,
            row: kit.id('e1'),
            field: due,
            cell: cell(.date, text: day),
          ),
        )
        ..change(mutation(.removeView, page: kit.page, view: second.id))
        ..change(
          mutation(
            .setViewTables,
            page: kit.page,
            view: view.id,
            tables: [kit.tickets, kit.epics],
          ),
        )
        ..letAgentDelete()
        ..set(kit.epics, 'e1', 'Title=Exports that last');
      if (layout != .table) {
        kit.change(
          mutation(
            .setTabLayout,
            page: kit.page,
            view: view.id,
            tab: view.tabs.first.id,
            layout: layout,
          ),
        );
      }
      final added = kit.addByAgent(kit.epics, [
        'Title=Faster search',
        'Due=$day',
      ]);
      await tester.pumpAndSettle();
      final changed = kit.id('e1');
      final places = layout == .table
          ? [_cell(changed), find.byKey(ValueKey('review row $added'))]
          : [
              find.byKey(ValueKey('review card $changed')),
              find.byKey(ValueKey('review card $added')),
            ];
      for (final place in places) {
        expect(place, findsOneWidget);
      }
      expect(seams, findsNWidgets(places.length));
      expect(seamOver(find.text('Quotes are lost')), findsNothing);
    });
  }

  testWidgets('a row’s Page shows the seam around the changed field', (
    tester,
  ) async {
    final kit = await _tickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    kit.set(kit.tickets, 't1', 'Status=Done');
    await tester.pumpAndSettle();
    expect(seams, findsOneWidget);
    expect(seamOver(find.text('Done')), findsOneWidget);
  });

  testWidgets('a row’s Page shows the seam around its title and its Agent '
      'field', (tester) async {
    final kit = await _tickets(tester);
    await kit.openRow(tester, kit.tickets, 't1');
    _markTitleAndAgent(kit);
    await tester.pumpAndSettle();
    expect(seams, findsNWidgets(2));
    expect(seamOver(find.byKey(const Key('page-title'))), findsOneWidget);
    expect(seamOver(find.text('Not assigned')), findsOneWidget);
    expect(kit.titleShown(tester), 'CSV export stops');
  });

  testWidgets('a row an agent added shows one seam around its fields', (
    tester,
  ) async {
    final kit = await _tickets(tester);
    final added = kit.addByAgent(kit.tickets, ['Title=Search is slow']);
    await kit.workspace.openRow(kit.tickets, added);
    await tester.pumpAndSettle();
    expect(seams, findsOneWidget);
    final row = tester.getRect(find.byKey(Key('review row $added')));
    for (final field in ['Status', 'Not assigned']) {
      expect(row.contains(tester.getCenter(find.text(field))), isTrue);
    }
  });

  testWidgets('the open card shows the seam around its title and Agent field', (
    tester,
  ) async {
    final kit = await _tickets(tester, layout: .board);
    _markTitleAndAgent(kit);
    await tester.pumpAndSettle();
    await tester.tap(find.text('CSV export stops'));
    await tester.pumpAndSettle();
    final popover = find.byKey(const Key('row popover'));
    final inside = find.descendant(of: popover, matching: seams);
    expect(inside, findsNWidgets(2));
    final title = find.descendant(
      of: popover,
      matching: find.widgetWithText(TextField, 'CSV export stops'),
    );
    expect(find.ancestor(of: title, matching: seams), findsOneWidget);
    expect(seamOver(find.text('Not assigned')), findsOneWidget);
  });

  testWidgets('a Page an agent created shows the seam around its banner', (
    tester,
  ) async {
    final kit = ReviewedKit();
    await kit.show(tester, const [TextPart('Budget')]);
    final made = kit.agent('page new', {'title': 'Vendors'}) as Map;
    final area = kit.core.areas.first.id;
    await _open(tester, kit, OpenPage(area, made['page'] as String));
    await tester.pumpAndSettle();
    expect(
      seamOver(find.textContaining('Tide created this Page')),
      findsOneWidget,
    );
  });

  testWidgets('a change made in view is lit at once, a later one alone', (
    tester,
  ) async {
    final kit = await _table(tester);
    kit.set(kit.table, 'r1', 'Amount=90');
    kit.newApp();
    await _soon(tester);
    expect(lit(tester), 2);
    await tester.pumpAndSettle();
    expect(lit(tester), 0);
    expect(seams, findsNWidgets(2));

    kit.addByAgent(kit.table, ['Name=New desk']);
    await _soon(tester);
    expect(lit(tester), 1);
    await tester.pumpAndSettle();
  });

  testWidgets('a change made while away is lit when its Page is opened, and '
      'not the second time', (tester) async {
    final kit = await _table(tester);
    final open = kit.workspace.open.value;
    await _open(tester, kit, null);
    await tester.pumpAndSettle();
    kit.amount('r1', '90');
    await tester.pumpAndSettle();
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
