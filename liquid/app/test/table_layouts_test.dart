import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_cells.dart';

import 'focus_kit.dart';
import 'core_kit.dart';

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

  for (final shown in [
    BridgeLayout.table,
    BridgeLayout.board,
    BridgeLayout.calendar,
  ]) {
    testWidgets('a grouped ${shown.name} follows the Tables its formulas '
        'use', (tester) async {
      final today = DateTime.now().toIso8601String().substring(0, 10);
      final row = expenseRow('r1', 'Groceries', today, 'food', 84.2, true);
      if (shown == BridgeLayout.table) {
        await kit.show(tester, [
          TablePart([row]),
        ]);
      } else {
        await layout(shown, tester, [row]);
      }
      final table = view();
      final rates = kit
          .change(
            mutation(
              .createTable,
              area: kit.core.areas.first.id,
              text: 'Rates',
            ),
          )
          .block!;
      final rate = kit
          .change(
            mutation(
              .addField,
              block: rates,
              last: true,
              text: 'Rate',
              fieldKind: .number,
            ),
          )
          .field!;
      final converted = kit
          .change(
            mutation(
              .addField,
              block: table.block,
              last: true,
              text: 'Converted',
              fieldKind: .formula,
            ),
          )
          .field!;
      kit.change(
        mutation(
          .setFieldFormula,
          block: table.block,
          field: converted,
          text: '{${kit.id('amount')}} * SUM({$rates.$rate})',
        ),
      );
      if (shown != BridgeLayout.calendar) {
        kit.change(
          mutation(
            .setTabGroup,
            page: kit.page,
            view: table.id,
            tab: table.tabs.first.id,
            field: kit.id('category'),
          ),
        );
      }
      if (shown == BridgeLayout.table) {
        kit.change(
          mutation(
            .setTabTotal,
            page: kit.page,
            view: table.id,
            tab: table.tabs.first.id,
            field: converted,
            total: .sum,
          ),
        );
      }
      await tester.pumpAndSettle();
      if (shown == BridgeLayout.table) {
        await tap(tester, find.byKey(const Key('fold group')).first);
      }
      int reads() => kit.core.asked
          .where(
            (query) => shown == BridgeLayout.calendar
                ? query.within.firstOrNull?.matches == .between
                : query.kind == .groups,
          )
          .length;
      final before = reads();
      kit.change(mutation(.addRow, block: rates, last: true));
      await tester.pumpAndSettle();
      expect(reads(), before + 1);
    });
  }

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

  Future<void> setTab(
    WidgetTester tester,
    BridgeMutationKind kind, {
    String? field,
    List<BridgeFilter> filters = const [],
  }) async {
    await kit.workspace.apply(
      mutation(
        kind,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        field: field,
        filters: filters,
      ),
    );
    await tester.pumpAndSettle();
  }

  const size = BridgeField(
    id: 'size',
    name: 'Size',
    kind: .formula,
    options: [],
    formula: 'IF({amount} > 90, "big", "small")',
  );

  testWidgets('a Board groups by what a formula gives, and a card dropped in '
      'another column stays and says why', (tester) async {
    await layout(.board, tester, rows, fields: [...expenseFields, size]);
    await setTab(tester, .setTabGroup, field: kit.id('size'));
    expectOne(inside(column('small'), card('Groceries')));
    expectOne(inside(column('big'), card('Rent')));
    expectNone(find.text('New'));
    final before = kit.applied(.moveRow).length;
    final held = await tester.startGesture(tester.getCenter(card('Groceries')));
    await held.moveTo(tester.getCenter(column('big')));
    await tester.pump(const Duration(milliseconds: 100));
    expectOne(inside(column('big'), find.text('Size is computed')));
    await held.up();
    await tester.pumpAndSettle();
    expectOne(inside(column('small'), card('Groceries')));
    expect(cellsSet(), isEmpty);
    expect(kit.applied(.moveRow), hasLength(before));
  });

  testWidgets('a new card takes the text its View filters by, and none for a '
      'computed field', (tester) async {
    await layout(.board, tester, rows, fields: [...expenseFields, size]);
    await setTab(
      tester,
      .setTabFilter,
      filters: [
        BridgeFilter(
          field: kit.id('name'),
          matches: .contains,
          value: textValue(.text, 'Ren'),
        ),
        BridgeFilter(
          field: kit.id('category'),
          matches: .anyOf,
          value: optionsValue([kit.id('food'), kit.id('home')]),
        ),
      ],
    );
    await tap(tester, inside(column('Home'), find.text('New')));
    expectOne(inside(column('Home'), card('Ren')));
    await key(tester, .escape);
    await setTab(
      tester,
      .setTabFilter,
      filters: [
        BridgeFilter(
          field: kit.id('size'),
          matches: .contains,
          value: textValue(.text, 'i'),
        ),
      ],
    );
    await tap(tester, inside(column('Home'), find.text('New')));
    expect(kit.core.rowsOf(view().block), hasLength(rows.length + 2));
    expectNone(find.textContaining('Liquid did not save'));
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

  final dayList = find.byKey(const Key('day list'));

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
          final added = kit.applied(.addRow).single;
          expect(added.last, isTrue);
          final set = added.cells.single;
          expect((
            kit.nameOf(set.field),
            kit.nameOf(set.value.text),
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

  testWidgets('Week shows seven days from Monday, with the same chips, and '
      'the next week after it', (tester) async {
    final first = DateTime(now.year, now.month);
    final monday = first.subtract(
      Duration(days: (first.weekday - DateTime.monday) % 7),
    );
    String iso(int days) =>
        DateFormat('yyyy-MM-dd')
            .format(DateTime(monday.year, monday.month, monday.day + days));
    await layout(.calendar, tester, [
      expenseRow('r1', 'Groceries', iso(2), 'food', 84.2, true),
    ]);
    await tap(tester, find.text('Week'));
    expectOne(dayCell(iso(0)));
    expectOne(dayCell(iso(6)));
    expectNone(dayCell(iso(7)));
    expectOne(onDay(iso(2), 'Groceries'));
    await tap(tester, find.byKey(const Key('next month')));
    expectOne(dayCell(iso(7)));
    expectNone(dayCell(iso(0)));
    final set = kit.applied(.setTabWeek).single;
    expect(set.on_, isTrue);
  });

  testWidgets('an undated row opened from No date stays open on a reload', (
    tester,
  ) async {
    await layout(.calendar, tester, [namedRow(3)]);
    await tester.ensureVisible(find.text('No date · 1'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('No date · 1'));
    await tap(tester, textIn(dayList, 'Row 3'));
    expectOne(find.byKey(const Key('row popover')));
    kit.change(
      mutation(
        .renameField,
        block: kit.core.tables.single.id,
        field: kit.id('amount'),
        text: 'Cost',
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
  });

  testWidgets('values taken back in a popover while a save waits end as they '
      'were', (tester) async {
    await layout(.board, tester, rows);
    await tap(tester, card('Electricity'));
    final popover = find.byKey(const Key('row popover'));
    final amount = inside(popover, find.byType(TextField)).at(1);
    final paid = inside(
      popover,
      find.byWidgetPredicate(
        (widget) => widget is CellView && widget.kind == .checkbox,
      ),
    );
    final held = tester.widget<TextField>(amount).controller!.text;
    final checked = tester.widget<CellView>(paid).cell?.checked ?? false;
    Future<void> type(String text) async {
      await tester.enterText(amount, text);
      await tester.testTextInput.receiveAction(.done);
      await tester.pumpAndSettle();
    }

    kit.core.gate = Completer();
    await type('120');
    await type(held);
    await tap(tester, paid);
    await tap(tester, paid);
    kit.core.gate!.complete();
    kit.core.gate = null;
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(amount).controller!.text, held);
    expect(
      cellsSet()
          .where((set) => kit.nameOf(set.field) == 'amount')
          .last
          .cell!
          .number,
      double.parse(held),
    );
    expect(tester.widget<CellView>(paid).cell?.checked ?? false, checked);
    expect(cellsSet().last.cell!.checked, checked);

    kit.core.gate = Completer();
    await type('');
    await type(held);
    kit.core.gate!.complete();
    kit.core.gate = null;
    await tester.pumpAndSettle();
    expect(cellsSet().last.cell!.number, double.parse(held));

    kit.core.refuseNext = 1;
    await type('120');
    expect(tester.widget<TextField>(amount).controller!.text, held);
    await type('120');
    expect(cellsSet().last.cell!.number, 120);
  });
}
