import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/table_cells.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  final rows = expenseRows;

  BridgeView view() => kit.views.firstWhere((view) => view.kind == .database);

  Future<void> layout(
    BridgeLayout layout,
    WidgetTester tester,
    List<BridgeRow> rows, {
    List<BridgeField> fields = expenseFields,
  }) async {
    await kit.show(tester, [TablePart(rows, fields: fields)]);
    await kit.workspace.apply(
      mutation(
        .setTabLayout,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        layout: layout,
      ),
    );
    await tester.pumpAndSettle();
  }

  Finder column(String name) => find.ancestor(
    of: inside(find.byKey(const Key('column header')), find.text(name)),
    matching: find.byKey(const Key('board column')),
  );

  Finder card(String name) => find.ancestor(
    of: find.text(name),
    matching: find.byKey(const Key('board card')),
  );

  List<BridgeMutation> cellsSet() => kit.applied(.setCell).toList();

  testWidgets('a card shows the fields its tab chooses, and the default '
      'again', (tester) async {
    await layout(.board, tester, rows);
    expectOne(inside(card('Groceries'), find.text('84.2')));
    await tap(tester, find.byKey(const Key('table fields')));
    await tap(tester, find.byKey(Key('card field ${kit.id('amount')}')));
    expect(view().tabs.first.cards?.map(kit.nameOf), ['date', 'paid']);
    expectNone(inside(card('Groceries'), find.text('84.2')));
    await tap(tester, find.byKey(Key('card field ${kit.id('amount')}')));
    expect(view().tabs.first.cards?.map(kit.nameOf), [
      'date',
      'amount',
      'paid',
    ]);
    await tap(
      tester,
      inside(
        find.byKey(const Key('table query menu')),
        find.text('Default fields'),
      ),
    );
    expect(view().tabs.first.cards, isNull);
  });

  testWidgets('dragging a card to another column sets its '
      'value', (tester) async {
    await layout(.board, tester, rows);
    await tester.timedDrag(
      card('Groceries'),
      tester.getCenter(column('Home')) - tester.getCenter(card('Groceries')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = cellsSet().single;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.field), kit.nameOf(set.cell?.text)),
      ('r1', 'category', 'home'),
    );
  });

  testWidgets('a Board follows the Tables its formulas use', (tester) async {
    await layout(.board, tester, rows);
    final table = view().block;
    final area = kit.core.areas.first.id;
    final rates = kit
        .change(mutation(.createTable, area: area, text: 'Rates'))
        .block!;
    String addField(String block, String text, BridgeFieldKind kind) => kit
        .change(
          mutation(
            .addField,
            block: block,
            last: true,
            text: text,
            fieldKind: kind,
          ),
        )
        .field!;
    final rate = addField(rates, 'Rate', .number);
    kit.change(
      mutation(
        .setFieldFormula,
        block: table,
        field: addField(table, 'Converted', .formula),
        text: '{${kit.id('amount')}} * SUM({$rates.$rate})',
      ),
    );
    await tester.pumpAndSettle();
    int reads() =>
        kit.core.asked.where((query) => query.kind == .groups).length;
    final before = reads();
    kit.change(mutation(.addRow, block: rates, last: true));
    await tester.pumpAndSettle();
    expect(reads(), before + 1);
  });

  testWidgets('a card dropped above another in its column moves its '
      'row', (tester) async {
    await layout(.board, tester, rows);
    await tester.timedDrag(
      card('Rent'),
      tester.getCenter(card('Electricity')) -
          tester.getCenter(card('Rent')) -
          const Offset(0, 10),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final moved = kit.applied(.moveRow).single;
    expect(
      (kit.nameOf(moved.row), kit.nameOf(moved.after), moved.last),
      ('r3', null, false),
    );
    expect(cellsSet(), isEmpty);
  });

  testWidgets('the first value typed into a card’s row keeps a chosen Text '
      'field and gives a new field its kind', (tester) async {
    const note = BridgeField(
      id: 'note',
      name: 'Note',
      kind: .text,
      options: [],
      formula: '',
    );
    await layout(.board, tester, rows, fields: [...expenseFields, note]);
    await tap(tester, card('Groceries'));
    final popover = find.byKey(const Key('row popover'));
    await tester.enterText(inside(popover, find.byType(TextField)).last, '12');
    await key(tester, .escape);
    BridgeField last() => kit.core.database(kit.blockAt(0)).fields.last;
    BridgeCell value() => kit.core
        .rowsOf(kit.blockAt(0))
        .first
        .cells
        .firstWhere((cell) => cell.field == last().id)
        .value;
    expect((last().kind, value().text), (BridgeFieldKind.text, '12'));

    await kit.workspace.direct(
      (workspace) => workspace.addFoundField(table: kit.blockAt(0)),
      (_) => null,
    );
    await tester.pumpAndSettle();
    await tap(tester, card('Groceries'));
    await tester.enterText(inside(popover, find.byType(TextField)).last, '5%');
    await key(tester, .escape);
    expect((last().kind, value().number), (BridgeFieldKind.number, 0.05));
  });

  testWidgets('a row’s fields change in its popover with the Table’s pickers, '
      'and its ··· deletes the row', (tester) async {
    await layout(.board, tester, rows);
    await tap(tester, card('Electricity'));
    final popover = find.byKey(const Key('row popover'));
    await tap(tester, find.byKey(Key('pick ${kit.id('category')}')));
    await tap(tester, find.text('Food').last);
    await tap(tester, find.byKey(Key('pick ${kit.id('date')}')));
    await tester.enterText(
      inside(find.byType(DatePicker), find.byType(TextField)),
      '2026-11-15',
    );
    await key(tester, .enter);
    await tap(
      tester,
      inside(
        popover,
        find.byWidgetPredicate(
          (widget) => widget is CellView && widget.kind == .checkbox,
        ),
      ),
    );
    final amount = find
        .descendant(of: popover, matching: find.byType(TextField))
        .at(1);
    await tester.enterText(amount, '120');
    await tester.testTextInput.receiveAction(.done);
    await tester.pumpAndSettle();
    expect(
      [
        for (final set in cellsSet())
          (
            kit.nameOf(set.field),
            switch (set.cell?.kind) {
              .checkbox => set.cell!.checked,
              .number => set.cell!.number,
              _ => kit.nameOf(set.cell?.text),
            },
          ),
      ],
      [
        ('category', 'food'),
        ('date', '2026-11-15'),
        ('paid', true),
        ('amount', 120.0),
      ],
    );

    await key(tester, .escape);
    await tap(tester, card('Rent'));
    await tap(tester, find.byKey(const Key('row popover actions')));
    await tap(tester, find.text('Delete row'));
    expect(kit.nameOf(kit.applied(.removeRow).single.row), 'r3');
  });

  testWidgets('a Board without a Select field offers to add '
      'one', (tester) async {
    await layout(.board, tester, const [], fields: [expenseFields.first]);
    await tap(tester, find.text('Add a select field'));
    final field = kit.applied(.addField).single;
    expect((field.text, field.fieldKind), ('Status', BridgeFieldKind.select));
    expect(view().tabs.first.group, isNotNull);
  });

  late DateTime now;
  setUp(() => now = .now());
  String day(int month, int day) =>
      DateFormat('yyyy-MM-dd')
          .format(DateTime(now.year, now.month + month, day));

  Finder dayCell(String date) => find.byKey(Key('day $date'));

  Finder textIn(Finder area, String text) => inside(area, find.text(text));

  Finder onDay(String date, String text) => textIn(dayCell(date), text);

  testWidgets('a chip shows the fields its tab chooses after its title', (
    tester,
  ) async {
    await layout(.calendar, tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    expectOne(onDay(day(0, 3), 'Groceries'));
    expectNone(onDay(day(0, 3), 'Groceries · 84.2'));
    await kit.workspace.apply(
      mutation(
        .setTabCards,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        cardFields: [kit.id('amount')],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(onDay(day(0, 3), 'Groceries · 84.2'));
  });

  testWidgets('dragging a row to another day changes its date', (tester) async {
    await layout(.calendar, tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    final from = onDay(day(0, 3), 'Groceries');
    await tester.timedDrag(
      from,
      tester.getCenter(dayCell(day(0, 18))) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = kit.applied(.setCell).single;
    expect(
      (kit.nameOf(set.row), kit.nameOf(set.field), kit.nameOf(set.cell?.text)),
      ('r1', 'date', day(0, 18)),
    );
    await tap(tester, find.text('Week'));
    await tap(tester, find.byKey(const Key('next month')));
    expectOne(dayCell(day(0, 9 - DateTime(now.year, now.month).weekday)));
  });

  for (final board in [true, false]) {
    final kind = board ? BridgeLayout.board : BridgeLayout.calendar;
    for (final (wait, interrupted) in [
      ('immediate', false),
      ('write', true),
      ('read', true),
      ('read', false),
    ]) {
      testWidgets(
        'adding a row in ${kind.name}, $wait, interrupted=$interrupted',
        (tester) async {
          final date = day(0, 7);
          await layout(kind, tester, board ? rows : const []);
          if (!board) {
            final mouse = await tester.createGesture(kind: .mouse);
            await mouse.addPointer(location: tester.getCenter(dayCell(date)));
            addTearDown(mouse.removePointer);
            await tester.pumpAndSettle();
          }
          final core = kit.core;
          if (wait == 'write') {
            core.gate = Completer<void>();
            core.gatedKinds = {.addRow};
          } else if (wait == 'read') {
            core.deferred = [];
            core.deferredKinds = {board ? .groups : .rows};
          }
          await tap(
            tester,
            board
                ? textIn(column('Food'), 'New')
                : find.byKey(Key('add on $date')),
          );
          if (interrupted) kit.workspace.dropPendingPlacements();
          core.gate?.complete();
          core.deferredKinds = {};
          for (final read in core.deferred ?? <Completer<void>>[]) {
            read.complete();
          }
          await tester.pumpAndSettle();
          expect(kit.applied(.addRow).single.last, isTrue);
          final set = cellsSet().single;
          expect(kit.nameOf(set.row), core.rowsOf(view().block).last.id);
          expect((
            kit.nameOf(set.field),
            kit.nameOf(set.cell?.text),
          ), board ? ('category', 'food') : ('date', date));
          final popup = find.byKey(const Key('row popover'));
          expect(popup, interrupted ? findsNothing : findsOneWidget);
          kit.workspace.dropPendingPlacements();
          await tester.pumpAndSettle();
          expect(popup, interrupted ? findsNothing : findsOneWidget);
        },
      );
    }
  }

  testWidgets('an undated row opened from No date stays open on a reload', (
    tester,
  ) async {
    await layout(.calendar, tester, [namedRow(3)]);
    await tester.ensureVisible(find.text('No date · 1'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('No date · 1'));
    await tap(tester, textIn(find.byKey(const Key('day list')), 'Row 3'));
    final block = kit.core.tables.single.id;
    final field = kit.id('amount');
    kit.change(
      mutation(.renameField, block: block, field: field, text: 'Cost'),
    );
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
  });

  testWidgets('a Table opened on a far row shows it', (tester) async {
    await kit.show(tester, [
      TablePart([for (var at = 0; at < 700; at++) namedRow(at)]),
    ]);
    kit.core.deferReads(.rows);
    kit.workspace.openTable(kit.views.single.block, row: kit.id('r650'));
    for (var round = 0; round < 30; round++) {
      await tester.pump();
      final reads = [...kit.core.deferred!];
      kit.core.deferred!.clear();
      for (final read in reads) {
        read.complete();
      }
    }
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.text('Row 650'));
  });
}
