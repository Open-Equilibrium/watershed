import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/theme/light_seam.dart';

import 'agent_review_test.dart' show AgentAtWork, ReviewedKit;
import 'core_kit.dart';
import 'focus_kit.dart';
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

Finder _cell(String row, [String field = '']) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith(
      'review cell $row $field',
    ),
    _ => false,
  },
);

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

  testWidgets('a change forgotten to save space stays seen', (tester) async {
    String? kept;
    var writes = 0;
    Future<void> show(int count) async {
      final lights = SeamLights(
        read: () async => kept,
        write: (value) async => (kept, writes) = (value, writes + 1),
      );
      await lights.load();
      await tester.pumpWidget(const SizedBox());
      await pumpApp(
        tester,
        Stack(
          children: [
            for (var at = 1; at <= count; at++)
              LightSeam(
                lights: lights,
                change: (id: '$at', at: at),
                child: const SizedBox(width: 100, height: 40),
              ),
          ],
        ),
      );
    }

    await show(101);
    await show(1);
    expect(writes, 1);
  });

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
        kit.retab((tab) => copiedTab(tab, layout: layout));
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
}
