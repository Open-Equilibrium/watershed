import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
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

BridgeRow _invoice(String customer) => rowWith(customer.toLowerCase(), {
  'customer': textValue(.text, customer),
  'amount': numberValue(10),
});

final _invoices = [_invoice('Aster'), _invoice('Birch'), _invoice('Cedar')];

void main() {
  final kit = CoreKit(statusBar: true);

  final plus = find.byKey(const Key('add field'));
  final naming = find.byKey(const Key('new field name'));
  final menu = find.byKey(const Key('field menu'));
  final editor = inside(keyed('cell editor'), find.byType(TextField));

  Future<void> show(WidgetTester tester, {List<BridgeField> more = const []}) =>
      kit.show(tester, [
        TablePart(
          _invoices,
          name: 'Invoices',
          fields: [_customer, _amount, ...more],
        ),
      ]);

  testWidgets('close a Page while naming a new field', (tester) async {
    await show(tester);
    await tap(tester, plus);
    await typeInto(tester, naming, 'Discount');
    await tester.pumpWidget(const SizedBox());
    expect(tester.takeException(), isNull);
  });

  testWidgets('Tab and the arrows reach the column menus and ＋', (
    tester,
  ) async {
    await show(tester);
    await tabTo(tester, keyed('column menu').last);
    await key(tester, .enter);
    expectOne(menu);
    await key(tester, .escape);
    await key(tester, .arrowRight);
    await key(tester, .arrowRight);
    await key(tester, .space);
    expectOne(naming);
    await key(tester, .escape);
  });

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

  Future<void> discount(WidgetTester tester) async {
    await show(tester);
    await tap(tester, plus);
    tester.testTextInput.enterText('Discount');
    await tester.pump();
  }

  testWidgets('Undo takes back the submitted name before the new field', (
    tester,
  ) async {
    await show(tester);
    final held = kit.core.holds['add_found_field'] = Completer<void>();
    await add(tester, 'Discount');
    unawaited(kit.workspace.undo());
    await letArrive(tester, held);
    expect(fields(), hasLength(3));
    expect(fields().last.name, isNot('Discount'));
    await kit.workspace.redo();
    await tester.pumpAndSettle();
    expect(fields().last.name, 'Discount');
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a concurrent field rename survives a delayed local save', (
    tester,
  ) async {
    await discount(tester);
    final held = kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.renameField};
    await key(tester, .enter);
    kit.change(
      mutation(
        .renameField,
        block: kit.blockAt(0),
        field: fields().last.id,
        text: 'Other',
      ),
    );
    await letArrive(tester, held);
    expect(fields().last.name, 'Other');
    expectOne(find.text('Discount'));
    expectOne(find.textContaining('now “Other”'));
    expect(await kit.workspace.mayClose(() {}), isFalse);
    await tap(tester, find.text('Discard change'));
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('retrying a refused name creates just one field', (tester) async {
    await show(tester);
    final held = kit.core.holds['add_found_field'] = Completer<void>();
    kit.core.failures['add_found_field'] = 'refused';
    await tap(tester, plus);
    tester.testTextInput.enterText('Discount');
    await letArrive(tester, held);
    expectOne(find.text('Discount'));
    var left = false;
    expect(await kit.workspace.mayClose(() => left = true), isFalse);
    await tester.pumpAndSettle();
    kit.core.failures.clear();
    kit.core.refuseKinds = {.renameField};
    await tap(tester, find.text('Try again'));
    expect(fields().last.name, 'Column 3');
    await tap(tester, keyed('status open'));
    expect(left, isFalse);
    final table = kit.blockAt(0);
    kit.workspace.open.value = null;
    await tester.pumpAndSettle();
    kit.workspace.openTable(table);
    await tester.pumpAndSettle();
    expectOne(find.text('Discount'));
    kit.core.refuseKinds.clear();
    await tap(tester, find.text('Try again'));
    expect(fields().map((field) => field.name), [
      'Customer',
      'Amount',
      'Discount',
    ]);
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a failed read after creation keeps the name', (tester) async {
    await show(tester);
    final held = kit.core.holds['add_found_field'] = Completer<void>();
    await tap(tester, plus);
    tester.testTextInput.enterText('Discount');
    kit.core.refuseQueries = 'offline';
    await letArrive(tester, held);
    kit.core.refuseQueries = null;
    await key(tester, .enter);
    expect(fields().last.name, 'Discount');
  });

  testWidgets('a deleted field leaves the draft recoverable', (tester) async {
    await discount(tester);
    final table = kit.blockAt(0);
    kit.change(mutation(.removeField, block: table, field: fields().last.id));
    kit.change(
      mutation(
        .addField,
        block: table,
        text: 'Replacement',
        fieldKind: .text,
        last: true,
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(fields().last.name, 'Replacement');
    expectOne(find.text('Discount'));
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  testWidgets('each successive field receives typing without a click', (
    tester,
  ) async {
    await show(tester);
    for (final name in ['North', 'South', 'East', 'West']) {
      final delay = name == 'West' ? Completer<void>() : null;
      if (delay != null) kit.core.holds['add_found_field'] = delay;
      await tap(tester, plus);
      if (delay != null) {
        kit.workspace.dropPendingPlacements();
        tester.testTextInput.enterText('W');
        kit.core.deferred = [];
        kit.core.deferredKinds = {.rows};
        await letArrive(tester, delay);
        expect(tester.widget<TextField>(naming).controller!.text, 'W');
        kit.core.deferredKinds = {};
        for (final read in kit.core.deferred!) {
          read.complete();
        }
        await tester.pumpAndSettle();
      }
      tester.testTextInput.enterText(name);
      await key(tester, .enter);
      expect(fields().last.name, name);
    }
  }, variant: const TargetPlatformVariant({.linux, .macOS}));

  Future<void> startCount(WidgetTester tester) async {
    await kit.show(tester, [
      TablePart([], fields: [_customer]),
    ]);
    await add(tester, 'Count');
  }

  testWidgets('a second field takes typing before the header redraws', (
    tester,
  ) async {
    await startCount(tester);
    final held = kit.core.holds['add_found_field'] = Completer<void>();
    await tester.tap(plus);
    for (final letter in 'Note'.split('')) {
      await tester.sendKeyEvent(.keyN, character: letter);
      await tester.binding.delayed(const Duration(milliseconds: 25));
    }
    tester.testTextInput.enterText('日');
    await tester.sendKeyEvent(.enter);
    await letArrive(tester, held);
    expect(fields().map((field) => field.name), ['Customer', 'Count', 'Note日']);
    expect(kit.core.rowsOf(kit.blockAt(0)), isEmpty);
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a held row still recognizes the number in a new field', (
    tester,
  ) async {
    await startCount(tester);
    await add(tester, 'Note');
    final held = kit.core.gate = Completer<void>();
    await pressKeys(tester, [.keyA, .tab, .digit4, .tab, .keyB, .tab]);
    await letArrive(tester, held);
    expect(fields()[1].kind, FieldKind.number);
    expect(last(), ['b']);
  });

  testWidgets('Enter continues with the kind chosen by the preceding entry', (
    tester,
  ) async {
    await startCount(tester);
    final held = kit.core.gate = Completer<void>();
    await pressKeys(tester, [.keyA, .tab, .digit4, .enter, .digit5, .enter]);
    await letArrive(tester, held);
    expect(last(), [4, 5]);
  });

  testWidgets('a queued value cannot erase an earlier formula', (tester) async {
    await startCount(tester);
    final held = kit.core.gate = Completer<void>();
    await pressKeys(tester, [.keyA, .tab, .enter]);
    await tester.enterText(editor, '= 1 + 2');
    await pressKeys(tester, [.enter, .arrowLeft, .keyB, .tab, .keyC, .enter]);
    await letArrive(tester, held);
    expect(fields().last.kind, FieldKind.formula);
    expectOne(kit.inTable(find.text('c')));
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  testWidgets('a quick name and Enter survive a slow field write', (
    tester,
  ) async {
    await show(tester);
    final added = kit.core.holds['add_found_field'] = Completer();
    await tap(tester, plus);
    kit.workspace.dropPendingPlacements();
    tester.testTextInput.enterText('Early');
    await key(tester, .enter);
    await letArrive(tester, added);
    expect(fields().last.name, 'Early');
  });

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
    expectTexts(['“Discount” is a Number, from “5%”.', '5%']);

    await type(tester, '7%');
    expect(last(), [0.05, 0.07, null]);
    await type(tester, 'none');
    expect(last(), ['5%', '7%', 'none']);
    expectOne(find.text('“Discount” is Text now, for “none”.'));
    await undo(tester);
    expect(last(), [0.05, 0.07, null]);
    expectNone(find.byKey(const Key('found kind')));
  });

  testWidgets('a field added after the next key or click asks for no name', (
    tester,
  ) async {
    await show(tester);
    final added = kit.core.holds['add_found_field'] = Completer();
    await tapAndPump(tester, plus);
    kit.workspace.dropPendingPlacements();
    await letArrive(tester, added);
    expect(fields().last.name, 'Column 3');
    expectNone(naming);
    await tap(tester, plus);
    await typeInto(tester, naming, 'Kept');
    await tap(tester, find.text('Aster'));
    expect(fields().last.name, 'Kept');
    await tap(tester, plus);
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectNone(naming);
  });

  testWidgets('“=” makes a Formula for every row, and one that cannot be read '
      'waits in its cell', (tester) async {
    await show(tester);
    await add(tester, 'Gross');
    await type(tester, '= Amount * (');
    expect(fields().last.kind, FieldKind.text);
    expectOne(find.textContaining('Liquid did not write “= Amount * (”'));
    await pressKeys(tester, [.arrowUp, .enter]);
    expect(textIn(tester, editor).controller.text, '= Amount * (');
    await pressKeys(tester, [.escape, .enter]);
    expect(textIn(tester, editor).controller.text, '');
    await typeInto(tester, editor, '= Amount * 2');
    await key(tester, .enter);
    expect(fields().last.kind, FieldKind.formula);
    expectOne(find.text('“Gross” is a Formula for every row.'));
    expect(find.text('20'), findsNWidgets(3));
    await tap(tester, find.text('Change…'));
    await tap(tester, inside(menu, find.byKey(const Key('kind number'))));
    expect(fields().last.kind, FieldKind.number);
  });

  testWidgets('a held edit in an inferred field keeps the newer cell', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Gross');
    await type(tester, 'first');
    await tapCell(tester, 0);
    final held = kit.core.holds['type_found'] = Completer<void>();
    await type(tester, 'mine');
    final table = kit.blockAt(0);
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.core.rowsOf(table).first.id,
        field: fields().last.id,
        cell: textValue(.text, 'theirs'),
      ),
    );
    await letArrive(tester, held);
    expect(last().first, 'theirs');
    expect(await kit.workspace.mayClose(() {}), isFalse);
  });

  testWidgets('review saves two quick inferred numbers', (tester) async {
    await show(tester);
    await add(tester, 'Gross');
    final gate = kit.core.holds['type_found'] = Completer<void>();
    await type(tester, '21');
    await tapCell(tester, 0);
    await type(tester, '42');
    await letArrive(tester, gate);
    expect((last().first, await kit.workspace.mayClose(() {})), (42, true));
  });

  testWidgets('a late refusal leaves the next selection alone', (tester) async {
    await show(tester);
    await add(tester, 'Gross');
    final held = kit.core.holds['type_found'] = Completer<void>();
    await type(tester, '= Amount * (');
    await tapCell(tester, 2);
    await letArrive(tester, held);
    expectOne(find.textContaining('Liquid did not write “= Amount * (”'));
    await type(tester, '7');
    expect(last(), [null, null, 7]);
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
    await pressKeys(tester, [.arrowUp, .enter]);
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
      expect(fields().last.kind, FieldKind.text);
      expectOne(find.textContaining('Liquid did not write “= Amount * (”'));
    },
  );

  testWidgets(
    'a found kind keeps its picker and turns with a text, and one a person chose stays and refuses what does not fit',
    (tester) async {
      await show(tester);
      await add(tester, 'Due');
      await type(tester, '2026-04-03');
      expect(fields().last.kind, FieldKind.date);
      await tester.sendKeyEvent(.keyL, character: 'l');
      await tester.pumpAndSettle();
      expectOne(find.byType(DatePicker));
      await typeInto(
        tester,
        inside(find.byType(DatePicker), find.byType(TextField)),
        'later',
      );
      await key(tester, .enter);
      expect(fields().last.kind, FieldKind.text);
      expect(last(), ['2026-04-03', 'later', null]);

      await add(tester, 'Gross');
      await type(tester, '= Amount * 2');
      final formula = fields().last.formula;
      await tap(tester, find.text('Change…'));
      await tap(tester, inside(menu, find.byKey(const Key('kind formula'))));
      expect(fields().last.found, isFalse);
      expect(fields().last.formula, formula);

      await add(tester, 'Count');
      await type(tester, '5');
      await tap(tester, find.text('Change…'));
      await tap(tester, inside(menu, find.byKey(const Key('kind number'))));
      expect(fields().last.found, isFalse);
      await key(tester, .escape);
      await tapCell(tester, 1);
      await type(tester, 'none');
      expect(fields().last.kind, FieldKind.number);
      expectOne(find.text('“none” is not a number.'));
    },
  );

  testWidgets('emptying a found field asks again after new writing', (
    tester,
  ) async {
    await show(tester);
    await add(tester, 'Send');
    await type(tester, 'Aster');
    await tap(tester, find.text('Change…'));
    await tap(tester, inside(menu, find.text('Button')));
    final table = kit.blockAt(0);
    kit.change(
      mutation(
        .setCell,
        block: table,
        row: kit.core.rowsOf(table)[1].id,
        field: fields().last.id,
        cell: textValue(.text, 'Birch'),
      ),
    );
    await tap(tester, find.text('Empty and change'));
    expect(last(), ['Aster', 'Birch', null]);
    expectOne(find.textContaining('values of 2 rows'));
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
    expect(fields().last.kind, FieldKind.button);
    expect(last(), [null, null, null]);
    await undo(tester);
    expect(last(), ['Aster', null, null]);

    final undone = kit.core.called('undo').length;
    final held = kit.core.holds['undo'] = Completer<void>();
    await tester.sendKeyDownEvent(.metaLeft);
    await keyAndPump(tester, .keyZ);
    await tester.sendKeyEvent(.keyZ);
    await tester.sendKeyUpEvent(.metaLeft);
    await letArrive(tester, held);
    expect(kit.core.called('undo'), hasLength(undone + 1));
  });
}
