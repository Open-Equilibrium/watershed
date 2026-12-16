import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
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

  Future<void> board(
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
        layout: BridgeLayout.board,
      ),
    );
    await tester.pumpAndSettle();
  }

  Finder column(String name) => find.ancestor(
    of: find.descendant(
      of: find.byKey(const Key('column header')),
      matching: find.text(name),
    ),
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
    await board(tester, rows);
    expectOne(
      find.descendant(of: card('Groceries'), matching: find.text('84.2')),
    );
    await tap(tester, find.byKey(const Key('table fields')));
    await tap(tester, find.byKey(const Key('card field amount')));
    expect(view().tabs.first.cards, ['date', 'paid']);
    expectNone(
      find.descendant(of: card('Groceries'), matching: find.text('84.2')),
    );
    await tap(tester, find.byKey(const Key('card field amount')));
    expect(view().tabs.first.cards, ['date', 'amount', 'paid']);
    await tap(
      tester,
      find.descendant(
        of: find.byKey(const Key('table query menu')),
        matching: find.text('Default fields'),
      ),
    );
    expect(view().tabs.first.cards, isNull);
  });

  testWidgets('dragging a card to another column sets its '
      'value', (tester) async {
    await board(tester, rows);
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
    await board(tester, rows);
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

  testWidgets('New at a column’s foot adds a row with that '
      'value', (tester) async {
    await board(tester, rows);
    await tap(
      tester,
      find.descendant(of: column('Food'), matching: find.text('New')),
    );
    final added = kit.applied(BridgeMutationKind.addRow).single;
    final set = cellsSet().single;
    expect(
      (set.row, set.field, set.cell?.text),
      (kit.fake.rows[view().block]!.last.id, 'category', 'food'),
    );
    expect(added.last, isTrue);
  });

  testWidgets('a New row whose add finishes after a person input is added '
      'and opens nothing', (tester) async {
    await board(tester, rows);
    kit.fake.gate = Completer<void>();
    kit.fake.gatedKinds = {BridgeMutationKind.addRow};
    await tap(
      tester,
      find.descendant(of: column('Food'), matching: find.text('New')),
    );
    kit.workspace.dropPendingPlacements();
    kit.fake.gate!.complete();
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.addRow), hasLength(1));
    expectNone(find.byKey(const Key('row popover')));
    kit.fake.gate = null;
    kit.fake.gatedKinds = null;
  });

  testWidgets('a New row that shows only after a person input opens nothing', (
    tester,
  ) async {
    await board(tester, rows);
    kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.groups};
    await tap(
      tester,
      find.descendant(of: column('Food'), matching: find.text('New')),
    );
    kit.workspace.dropPendingPlacements();
    for (final read in [...kit.fake.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expect(kit.applied(BridgeMutationKind.addRow), hasLength(1));
    expectNone(find.byKey(const Key('row popover')));
    kit.fake.deferred = null;
    kit.fake.deferredKinds = BridgeQueryKind.values.toSet();
  });

  testWidgets('a New row that shows with no input since New opens its popover, '
      'and later input leaves it open', (tester) async {
    await board(tester, rows);
    kit.fake.deferred = [];
    kit.fake.deferredKinds = {BridgeQueryKind.groups};
    await tap(
      tester,
      find.descendant(of: column('Food'), matching: find.text('New')),
    );
    for (final read in [...kit.fake.deferred!]) {
      read.complete();
    }
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
    kit.workspace.dropPendingPlacements();
    await tester.pumpAndSettle();
    expectOne(find.byKey(const Key('row popover')));
    kit.fake.deferred = null;
    kit.fake.deferredKinds = BridgeQueryKind.values.toSet();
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
    await board(tester, rows, fields: [...expenseFields, note]);
    await tap(tester, card('Groceries'));
    final popover = find.byKey(const Key('row popover'));
    await tester.enterText(
      find.descendant(of: popover, matching: find.byType(TextField)).last,
      '12',
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    final set = kit.applied(BridgeMutationKind.setFirstCell).single;
    expect(
      (set.row, set.field, set.fieldKind),
      ('r1', 'note', BridgeFieldKind.number),
    );
    expect(set.cell?.number, 12);
  });

  testWidgets('a row’s fields change in its popover with the Table’s pickers, '
      'and its ··· deletes the row', (tester) async {
    await board(tester, rows);
    await tap(tester, card('Electricity'));
    final popover = find.byKey(const Key('row popover'));
    await tap(tester, find.byKey(const Key('pick category')));
    await tap(tester, find.text('Food').last);
    await tap(tester, find.byKey(const Key('pick date')));
    await tester.enterText(
      find.descendant(
        of: find.byType(DatePicker),
        matching: find.byType(TextField),
      ),
      '2026-11-15',
    );
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    await tap(
      tester,
      find.descendant(
        of: popover,
        matching: find.byWidgetPredicate(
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

    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pumpAndSettle();
    await tap(tester, card('Rent'));
    await tap(tester, find.byKey(const Key('row popover actions')));
    await tap(tester, find.text('Delete row'));
    expect(kit.applied(BridgeMutationKind.removeRow).single.row, 'r3');
  });

  testWidgets('a Board without a Select field offers to add '
      'one', (tester) async {
    await board(tester, const [], fields: [expenseFields.first]);
    await tap(tester, find.text('Add a select field'));
    final field = kit.applied(BridgeMutationKind.addField).single;
    expect((field.text, field.fieldKind), ('Status', BridgeFieldKind.select));
    expect(view().tabs.first.group, isNotNull);
  });
}
