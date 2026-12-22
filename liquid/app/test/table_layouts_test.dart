import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:intl/intl.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/table_cells.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  final rows = expenseRows;

  BridgeView view() => kit.fake.views[kit.page]!.firstWhere(
    (view) => view.kind == BridgeBlockKind.database,
  );

  Future<void> layout(
    BridgeLayout layout,
    WidgetTester tester,
    List<BridgeRow> rows, {
    List<BridgeField> fields = expenseFields,
  }) async {
    await kit.show(tester, [TablePart(rows, fields: fields)]);
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabLayout,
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

  List<BridgeMutation> cellsSet() =>
      kit.applied(BridgeMutationKind.setCell).toList();

  testWidgets('a card shows the fields its tab chooses, and the default '
      'again', (tester) async {
    await layout(BridgeLayout.board, tester, rows);
    expectOne(inside(card('Groceries'), find.text('84.2')));
    await tap(tester, find.byKey(const Key('table fields')));
    await tap(tester, find.byKey(const Key('card field amount')));
    expect(view().tabs.first.cards, ['date', 'paid']);
    expectNone(inside(card('Groceries'), find.text('84.2')));
    await tap(tester, find.byKey(const Key('card field amount')));
    expect(view().tabs.first.cards, ['date', 'amount', 'paid']);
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
      await layout(shown, tester, [
        expenseRow('r1', 'Groceries', today, 'food', 84.2, true),
      ]);
      final table = view();
      const rates = BridgeResource(
        kind: BridgeResourceKind.table,
        block: 'rates',
      );
      kit.fake.formulaTables[table.block] = [rates];
      await kit.workspace.apply(
        mutation(
          BridgeMutationKind.setTabGroup,
          page: kit.page,
          view: table.id,
          tab: table.tabs.first.id,
          field: shown == BridgeLayout.calendar ? 'date' : 'category',
        ),
      );
      await tester.pumpAndSettle();
      if (shown == BridgeLayout.table) {
        await tap(tester, find.byKey(const Key('fold group')).first);
      }
      int reads() => kit.fake.asked
          .where(
            (query) => shown == BridgeLayout.calendar
                ? query.within?.matches == BridgeMatch.between
                : query.kind == BridgeQueryKind.groups,
          )
          .length;
      final before = reads();
      kit.fake.announce(rates);
      await tester.pumpAndSettle();
      expect(reads(), before + 1);
    });
  }

  testWidgets('dragging a card to another column sets its '
      'value', (tester) async {
    await layout(BridgeLayout.board, tester, rows);
    await tester.timedDrag(
      card('Groceries'),
      tester.getCenter(column('Home')) - tester.getCenter(card('Groceries')),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = cellsSet().single;
    expect((set.row, set.field, set.cell?.text), ('r1', 'category', 'home'));
  });

  testWidgets('a card dropped above another in its column moves its '
      'row', (tester) async {
    await layout(BridgeLayout.board, tester, rows);
    await tester.timedDrag(
      card('Rent'),
      tester.getCenter(card('Electricity')) -
          tester.getCenter(card('Rent')) -
          const Offset(0, 10),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final moved = kit.applied(BridgeMutationKind.moveRow).single;
    expect((moved.row, moved.after, moved.last), ('r3', null, false));
    expect(cellsSet(), isEmpty);
  });

  testWidgets('the first value typed into an empty Text field of a card’s '
      'row sets its kind', (tester) async {
    const note = BridgeField(
      id: 'note',
      name: 'Note',
      kind: BridgeFieldKind.text,
      options: [],
      formula: '',
    );
    await layout(
      BridgeLayout.board,
      tester,
      rows,
      fields: [...expenseFields, note],
    );
    await tap(tester, card('Groceries'));
    final popover = find.byKey(const Key('row popover'));
    await tester.enterText(inside(popover, find.byType(TextField)).last, '12');
    await key(tester, LogicalKeyboardKey.escape);
    final set = kit.applied(BridgeMutationKind.setFirstCell).single;
    expect(
      (set.row, set.field, set.fieldKind),
      ('r1', 'note', BridgeFieldKind.number),
    );
    expect(set.cell?.number, 12);
  });

  testWidgets('a row’s fields change in its popover with the Table’s pickers, '
      'and its ··· deletes the row', (tester) async {
    await layout(BridgeLayout.board, tester, rows);
    await tap(tester, card('Electricity'));
    final popover = find.byKey(const Key('row popover'));
    await tap(tester, find.byKey(const Key('pick category')));
    await tap(tester, find.text('Food').last);
    await tap(tester, find.byKey(const Key('pick date')));
    await tester.enterText(
      inside(find.byType(DatePicker), find.byType(TextField)),
      '2026-11-15',
    );
    await key(tester, LogicalKeyboardKey.enter);
    await tap(
      tester,
      inside(
        popover,
        find.byWidgetPredicate(
          (widget) =>
              widget is CellView && widget.kind == BridgeFieldKind.checkbox,
        ),
      ),
    );
    final amount = find
        .descendant(of: popover, matching: find.byType(TextField))
        .at(1);
    await tester.enterText(amount, '120');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(
      [
        for (final set in cellsSet())
          (
            set.field,
            switch (set.cell?.kind) {
              BridgeCellKind.checkbox => set.cell!.checked,
              BridgeCellKind.number => set.cell!.number,
              _ => set.cell?.text,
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

    await key(tester, LogicalKeyboardKey.escape);
    await tap(tester, card('Rent'));
    await tap(tester, find.byKey(const Key('row popover actions')));
    await tap(tester, find.text('Delete row'));
    expect(kit.applied(BridgeMutationKind.removeRow).single.row, 'r3');
  });

  testWidgets('a Board without a Select field offers to add '
      'one', (tester) async {
    await layout(
      BridgeLayout.board,
      tester,
      const [],
      fields: [expenseFields.first],
    );
    await tap(tester, find.text('Add a select field'));
    final field = kit.applied(BridgeMutationKind.addField).single;
    expect((field.text, field.fieldKind), ('Status', BridgeFieldKind.select));
    expect(view().tabs.first.group, isNotNull);
  });

  final now = DateTime.now();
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
    await layout(BridgeLayout.calendar, tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    expectOne(onDay(day(0, 3), 'Groceries'));
    expectNone(onDay(day(0, 3), 'Groceries · 84.2'));
    await kit.workspace.apply(
      mutation(
        BridgeMutationKind.setTabCards,
        page: kit.page,
        view: view().id,
        tab: view().tabs.first.id,
        cardFields: const ['amount'],
      ),
    );
    await tester.pumpAndSettle();
    expectOne(onDay(day(0, 3), 'Groceries · 84.2'));
  });

  testWidgets('dragging a row to another day changes its date', (tester) async {
    await layout(BridgeLayout.calendar, tester, [
      expenseRow('r1', 'Groceries', day(0, 3), 'food', 84.2, true),
    ]);
    final from = onDay(day(0, 3), 'Groceries');
    await tester.timedDrag(
      from,
      tester.getCenter(dayCell(day(0, 18))) - tester.getCenter(from),
      const Duration(milliseconds: 400),
    );
    await tester.pumpAndSettle();
    final set = kit.applied(BridgeMutationKind.setCell).single;
    expect((set.row, set.field, set.cell?.text), ('r1', 'date', day(0, 18)));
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
            final mouse = await tester.createGesture(
              kind: PointerDeviceKind.mouse,
            );
            await mouse.addPointer(location: tester.getCenter(dayCell(date)));
            addTearDown(mouse.removePointer);
            await tester.pumpAndSettle();
          }
          final fake = kit.fake;
          if (wait == 'write') {
            fake.gate = Completer<void>();
            fake.gatedKinds = {BridgeMutationKind.addRow};
          } else if (wait == 'read') {
            fake.deferred = [];
            fake.deferredKinds = {
              board ? BridgeQueryKind.groups : BridgeQueryKind.rows,
            };
          }
          await tap(
            tester,
            board
                ? textIn(column('Food'), 'New')
                : find.byKey(Key('add on $date')),
          );
          if (interrupted) kit.workspace.dropPendingPlacements();
          fake.gate?.complete();
          fake.deferredKinds = {};
          for (final read in fake.deferred ?? <Completer<void>>[]) {
            read.complete();
          }
          await tester.pumpAndSettle();
          expect(kit.applied(BridgeMutationKind.addRow).single.last, isTrue);
          final set = cellsSet().single;
          expect(set.row, fake.rows[view().block]!.last.id);
          expect((
            set.field,
            set.cell?.text,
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
    await layout(BridgeLayout.calendar, tester, [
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
    final set = kit.applied(BridgeMutationKind.setTabWeek).single;
    expect(set.on_, isTrue);
  });

  testWidgets('an undated row opened from No date stays open on a reload', (
    tester,
  ) async {
    await layout(BridgeLayout.calendar, tester, [namedRow(3)]);
    await tester.ensureVisible(find.text('No date · 1'));
    await tester.pumpAndSettle();
    await tap(tester, find.text('No date · 1'));
    await tap(tester, textIn(dayList, 'Row 3'));
    expectOne(find.byKey(const Key('row popover')));
    kit.fake.putRows(kit.page, kit.fake.rows.keys.single, [namedRow(3)]);
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
  });

  testWidgets('values taken back in a popover while a save waits end as they '
      'were', (tester) async {
    await layout(BridgeLayout.board, tester, rows);
    await tap(tester, card('Electricity'));
    final popover = find.byKey(const Key('row popover'));
    final amount = inside(popover, find.byType(TextField)).at(1);
    final paid = inside(
      popover,
      find.byWidgetPredicate(
        (widget) =>
            widget is CellView && widget.kind == BridgeFieldKind.checkbox,
      ),
    );
    final held = tester.widget<TextField>(amount).controller!.text;
    final checked = tester.widget<CellView>(paid).cell?.checked ?? false;
    Future<void> type(String text) async {
      await tester.enterText(amount, text);
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
    }

    kit.fake.gate = Completer();
    await type('120');
    await type(held);
    await tap(tester, paid);
    await tap(tester, paid);
    kit.fake.gate!.complete();
    kit.fake.gate = null;
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(amount).controller!.text, held);
    expect(
      cellsSet().where((set) => set.field == 'amount').last.cell!.number,
      double.parse(held),
    );
    expect(tester.widget<CellView>(paid).cell?.checked ?? false, checked);
    expect(cellsSet().last.cell!.checked, checked);

    kit.fake.gate = Completer();
    await type('');
    await type(held);
    kit.fake.gate!.complete();
    kit.fake.gate = null;
    await tester.pumpAndSettle();
    expect(cellsSet().last.cell!.number, double.parse(held));

    kit.fake.refuseNext = 1;
    await type('120');
    expect(tester.widget<TextField>(amount).controller!.text, held);
    await type('120');
    expect(cellsSet().last.cell!.number, 120);
  });
}
