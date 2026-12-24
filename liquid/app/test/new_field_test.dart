import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/cell_pickers.dart';
import 'package:liquid/src/workspace/cell_values.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

const _customer = BridgeField(
  id: 'customer',
  name: 'Customer',
  kind: .text,
  options: [],
  formula: '',
);

const _amount = BridgeField(
  id: 'amount',
  name: 'Amount',
  kind: .number,
  options: [],
  formula: '',
);

BridgeRow _invoice(String customer) => BridgeRow(
  id: customer.toLowerCase(),
  cells: [
    BridgeFieldCell(field: 'customer', value: textValue(.text, customer)),
    BridgeFieldCell(field: 'amount', value: numberValue(10)),
  ],
  computed: const [],
);

final _invoices = [_invoice('Aster'), _invoice('Birch'), _invoice('Cedar')];

void main() {
  final kit = CoreKit(statusBar: true);

  final plus = find.byKey(const Key('add field'));
  final naming = find.byKey(const Key('new field name'));
  final menu = find.byKey(const Key('field menu'));
  final editor = inside(
    find.byKey(const Key('cell editor')),
    find.byType(TextField),
  );

  Future<void> show(WidgetTester tester, {List<BridgeField> more = const []}) =>
      kit.show(tester, [
        TablePart(
          _invoices,
          name: 'Invoices',
          fields: [_customer, _amount, ...more],
        ),
      ]);

  List<BridgeField> fields() => kit.core.database(kit.blockAt(0)).fields;

  List<Object?> last() => [
    for (final row in kit.core.rowsOf(kit.blockAt(0)))
      switch (row.cells
          .where((cell) => cell.field == fields().last.id)
          .firstOrNull
          ?.value) {
        null => null,
        BridgeCell(kind: .number, :final number) => number,
        BridgeCell(kind: .checkbox, :final checked) => checked,
        final cell => cell.text,
      },
  ];

  Future<void> tapCell(WidgetTester tester, int row) => tap(
    tester,
    find.byKey(
      ValueKey(
        'cell ${kit.core.rowsOf(kit.blockAt(0))[row].id} ${fields().last.id}',
      ),
    ),
  );

  Future<void> type(WidgetTester tester, String text) async {
    await tester.sendKeyEvent(.keyX, character: text[0]);
    await tester.pumpAndSettle();
    await typeInto(tester, editor, text);
    await key(tester, .enter);
  }

  Future<void> add(WidgetTester tester, String name) async {
    await tap(tester, plus);
    await typeInto(tester, naming, name);
    await key(tester, .enter);
  }

  testWidgets('＋ adds a field, asks only for its name and lets the first '
      'value decide the kind', (tester) async {
    await show(tester);
    await tap(tester, plus);
    expect(fields().last.name, 'Column 3');
    expect(tester.widget<TextField>(naming).focusNode!.hasFocus, isTrue);
    await typeInto(tester, naming, 'Discount');
    await key(tester, .arrowDown);
    expect(fields().last.name, 'Discount');
    expectNone(naming);

    await type(tester, '5%');
    expect(last(), [0.05, null, null]);
    expect(fields().last.format?.style, BridgeNumberStyle.percent);
    expectOne(find.text('“Discount” is a Number, from “5%”.'));
    expectOne(find.text('5%'));

    await key(tester, .arrowDown);
    await type(tester, '7%');
    expect(last(), [0.05, 0.07, null]);
    await key(tester, .arrowDown);
    await type(tester, 'none');
    expect(last(), ['5%', '7%', 'none']);
    expectOne(find.text('“Discount” is Text now, for “none”.'));
    await undo(tester);
    expect(last(), [0.05, 0.07, null]);
    expectNone(find.byKey(const Key('found kind')));
  });

  testWidgets('a field without a name keeps the one Liquid gave it, and a '
      'click elsewhere keeps a typed one', (tester) async {
    await show(tester);
    await tap(tester, plus);
    await typeInto(tester, naming, 'Dropped');
    await key(tester, .escape);
    expectNone(naming);
    expect(fields().last.name, 'Column 3');
    await tap(tester, plus);
    await typeInto(tester, naming, 'Kept');
    await tap(tester, find.text('Aster'));
    expectNone(naming);
    expect(fields().map((field) => field.name), [
      'Customer',
      'Amount',
      'Column 3',
      'Kept',
    ]);
  });

  testWidgets('the first column stays in place when a found kind makes the '
      'last one narrower', (tester) async {
    await show(
      tester,
      more: [
        for (final name in ['Street', 'City', 'Country', 'Note'])
          BridgeField(
            id: name.toLowerCase(),
            name: name,
            kind: .text,
            options: const [],
            formula: '',
          ),
      ],
    );
    final left = tester.getTopLeft(find.text('Aster')).dx;
    await tester.drag(
      find.byKey(const Key('table columns')),
      const Offset(-2000, 0),
    );
    await tester.pumpAndSettle();
    await add(tester, 'Discount');
    expect(tester.getTopLeft(find.text('Aster')).dx, left);
    expectNone(find.text('Street'));
    await type(tester, '5');
    expect(fields().last.kind, BridgeFieldKind.number);
    expect(tester.getTopLeft(find.text('Aster')).dx, left);
  });

  testWidgets('a field added after the next key or click asks for no name', (
    tester,
  ) async {
    await show(tester);
    final added = kit.core.holds['add_found_field'] = Completer();
    await tester.tap(plus);
    await tester.pump();
    kit.workspace.dropPendingPlacements();
    added.complete();
    await tester.pumpAndSettle();
    expect(fields().last.name, 'Column 3');
    expectNone(naming);
  });

  testWidgets('a field undone while it is named goes', (tester) async {
    await show(tester);
    await tap(tester, plus);
    expectOne(naming);
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectNone(naming);
    expect(fields(), hasLength(2));
    expect(kit.workspace.problem.value, isNull);
  });

  testWidgets('“=” makes a Formula for every row, and one that cannot be read '
      'waits in its cell', (tester) async {
    await show(tester);
    await add(tester, 'Gross');
    await type(tester, '= Amount * (');
    expect(fields().last.kind, BridgeFieldKind.text);
    expectOne(find.textContaining('Liquid did not write “= Amount * (”'));
    await key(tester, .enter);
    expect(textIn(tester, editor).controller.text, '= Amount * (');
    await key(tester, .escape);
    await key(tester, .enter);
    expect(textIn(tester, editor).controller.text, '');
    await typeInto(tester, editor, '= Amount * 2');
    await key(tester, .enter);
    expect(fields().last.kind, BridgeFieldKind.formula);
    expectOne(find.text('“Gross” is a Formula for every row.'));
    expect(find.text('20'), findsNWidgets(3));
  });

  testWidgets('a refused text goes once its cell holds another value', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Gross');
    await type(tester, '= Amount * (');
    final table = kit.blockAt(0);
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.core.rowsOf(table).first.id,
        field: fields().last.id,
        cell: textValue(.text, 'none'),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(textIn(tester, editor).controller.text, 'none');
    await key(tester, .enter);
    expect(last(), ['none', null, null]);
  });

  testWidgets(
    'a formula refused after its Table closed is told with its text',
    (tester) async {
      await show(tester);
      await add(tester, 'Gross');
      await tester.sendKeyEvent(.equal, character: '=');
      await tester.pumpAndSettle();
      await typeInto(tester, editor, '= Amount * (');
      kit.workspace.open.value = .table(kit.core.tables.single.id);
      await tester.pumpAndSettle();
      expect(fields().last.kind, BridgeFieldKind.text);
      expectOne(find.textContaining('Liquid did not write “= Amount * (”'));
    },
  );

  testWidgets('a found Formula turns into another kind and keeps what it '
      'shows', (tester) async {
    await show(tester);
    await add(tester, 'Gross');
    await type(tester, '= Amount * 2');
    await tap(tester, find.text('Change…'));
    await tap(tester, inside(menu, find.byKey(const Key('kind number'))));
    expect(fields().last.kind, BridgeFieldKind.number);
    expect(fields().last.found, isFalse);
    expect(last(), [20, 20, 20]);
    await key(tester, .escape);
    await undo(tester);
    expect(fields().last.kind, BridgeFieldKind.formula);
  });

  testWidgets('a found Formula that is confirmed stays as it is', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Gross');
    await type(tester, '= Amount * 2');
    final formula = fields().last.formula;
    await tap(tester, find.text('Change…'));
    await tap(tester, inside(menu, find.byKey(const Key('kind formula'))));
    expect(fields().last.found, isFalse);
    expect(fields().last.formula, formula);
  });

  testWidgets('a day keeps its picker, and a text typed there makes it Text', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Due');
    await type(tester, '2026-04-03');
    expect(fields().last.kind, BridgeFieldKind.date);
    await key(tester, .arrowDown);
    await tester.sendKeyEvent(.keyL, character: 'l');
    await tester.pumpAndSettle();
    expectOne(find.byType(DatePicker));
    await typeInto(
      tester,
      inside(find.byType(DatePicker), find.byType(TextField)),
      'later',
    );
    await key(tester, .enter);
    expect(fields().last.kind, BridgeFieldKind.text);
    expect(last(), ['2026-04-03', 'later', null]);
  });

  testWidgets('“Change…” offers every kind, and one that cannot hold the '
      'values asks first', (tester) async {
    await show(tester);
    await add(tester, 'Send');
    await type(tester, 'Aster');
    await tap(tester, find.text('Change…'));
    for (final kind in ['Link', 'File', 'Button', 'Formula', 'ID']) {
      expectOne(inside(menu, find.text(kind)));
    }
    await tap(tester, inside(menu, find.text('Button')));
    expectOne(find.text('Make “Send” a Button?'));
    await tap(tester, find.text('Cancel'));
    expect(last(), ['Aster', null, null]);
    expect(fields().last.found, isTrue);

    await tap(tester, find.text('Send'), buttons: kSecondaryButton);
    await tap(tester, inside(menu, find.byKey(const Key('field kind'))));
    await tap(tester, inside(menu, find.text('Button')));
    await tap(tester, find.text('Empty and change'));
    expect(fields().last.kind, BridgeFieldKind.button);
    expect(last(), [null, null, null]);
    await undo(tester);
    expect(last(), ['Aster', null, null]);
  });

  testWidgets('a kind somebody chose refuses what does not fit', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Count');
    await type(tester, '5');
    await tap(tester, find.text('Change…'));
    await tap(tester, inside(menu, find.byKey(const Key('kind number'))));
    expect(fields().last.found, isFalse);
    await key(tester, .escape);
    await tapCell(tester, 1);
    await type(tester, 'none');
    expect(fields().last.kind, BridgeFieldKind.number);
    expectOne(find.text('“none” is no number.'));
  });

  testWidgets('an Undo that takes long says so and cannot be pressed twice', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Discount');
    final status = find.byKey(const Key('status'));
    String shown() => tester.widget<Text>(status).data!;
    final held = kit.core.holds['undo'] = Completer<void>();
    await tester.sendKeyDownEvent(.metaLeft);
    await tester.sendKeyEvent(.keyZ);
    await tester.pump(const Duration(milliseconds: 400));
    expect(shown(), isNot('Undoing…'));
    await tester.pump(const Duration(milliseconds: 200));
    expect(shown(), 'Undoing…');
    await tester.sendKeyEvent(.keyZ);
    await tester.sendKeyUpEvent(.metaLeft);
    held.complete();
    kit.core.holds.remove('undo');
    await tester.pumpAndSettle();
    expect(shown(), isNot('Undoing…'));
    expect(kit.core.called('undo'), hasLength(1));
    expect(fields().last.name, 'Column 3');
    await undo(tester);
    expect(fields(), hasLength(2));
  });
}
