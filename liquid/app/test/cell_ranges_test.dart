import 'dart:async';
import 'dart:math' show Random;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/agent/shell.dart' show AgentShell;
import 'package:liquid/src/session/session_state.dart' show NoticeLevel;
import 'package:liquid/src/rust/api/cells.dart' show changedRows;
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart' show FieldKind;
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/paste.dart';
import 'package:liquid/src/workspace/row_picks_bar.dart' show RowPicksBar;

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

const _paid = BridgeField(
  id: 'paid',
  name: 'Paid',
  kind: .checkbox,
  options: [],
  formula: '',
);

const _tags = BridgeField(
  id: 'tags',
  name: 'Tags',
  kind: .select,
  several: true,
  options: [
    BridgeOption(id: 'x', name: 'X', color: 0),
    BridgeOption(id: 'y', name: 'Y', color: 1),
  ],
  formula: '',
);

const _status = BridgeField(
  id: 'status',
  name: 'Status',
  kind: .select,
  options: [BridgeOption(id: 'open', name: 'Open', color: 0)],
  formula: '',
);

BridgeRow _invoice(String customer, double? amount) =>
    rowWith(customer.toLowerCase(), {
      'customer': textValue(.text, customer),
      if (amount != null)
        'amount': BridgeCell(
          kind: .number,
          number: amount,
          checked: false,
          files: const [],
          links: const [],
        ),
    });

final _invoices = [
  _invoice('Aster', 10),
  _invoice('Birch', 20),
  _invoice('Cedar', 30),
  _invoice('Dogwood', 40),
];

void main() {
  final kit = CoreKit(statusBar: true);

  late Pasted held;
  setUp(() {
    held = const Pasted();
    final (read, write) = (readClipboard, writeCells);
    readClipboard = () async => held;
    writeCells = (copied) async =>
        held = Pasted(text: copied.text, html: copied.html, cells: copied.own);
    addTearDown(() {
      readClipboard = read;
      writeCells = write;
    });
  });

  Future<void> show(
    WidgetTester tester, {
    List<BridgeRow>? rows,
    List<BridgeField> fields = const [_customer, _amount, _paid, _status],
  }) => kit.show(tester, [
    TablePart(rows ?? _invoices, name: 'Invoices', fields: fields),
  ]);

  String table() => kit.blockAt(0);

  List<List<String>> stored() {
    final fields = kit.core.database(table()).fields;
    return [
      for (final row in kit.core.rowsOf(table()))
        [
          for (final field in fields)
            switch (row.cells
                .where((cell) => cell.field == field.id)
                .firstOrNull
                ?.value) {
              null => '',
              BridgeCell(kind: .number, :final number) => '${number.round()}',
              BridgeCell(kind: .checkbox, :final checked) =>
                checked ? 'yes' : '',
              BridgeCell(kind: .select, :final text) =>
                field.options.firstWhere((option) => option.id == text).name,
              final cell => cell.text ?? '',
            },
        ],
    ];
  }

  final grid = find.byKey(const Key('table rows'));

  Offset at(WidgetTester tester, int row, int field) {
    final names = kit.core.database(table()).fields;
    final column = find.text(names[field].name);
    return Offset(
      tester.getRect(column).center.dx,
      tester.getRect(grid).top + (row + 0.5) * WsMetrics.rowTable,
    );
  }

  Future<void> click(WidgetTester tester, int row, int field) async {
    await tester.tapAt(at(tester, row, field), kind: .mouse);
    await tester.pumpAndSettle();
  }

  Future<void> shiftClick(WidgetTester tester, int row, int field) async {
    await tester.sendKeyDownEvent(.shiftLeft);
    await click(tester, row, field);
    await tester.sendKeyUpEvent(.shiftLeft);
  }

  Future<void> drag(WidgetTester tester, Offset from, Offset to) async {
    final mouse = await tester.startGesture(from, kind: .mouse);
    await mouse.moveTo(Offset.lerp(from, to, 0.5)!);
    await tester.pump();
    await mouse.moveTo(to);
    await tester.pump();
    await mouse.up();
    await tester.pumpAndSettle();
  }

  String status(WidgetTester tester) =>
      tester.widget<Text>(find.byKey(const Key('status'))).data!;

  Future<void> shifted(WidgetTester tester, LogicalKeyboardKey pressed) =>
      chord(tester, .shiftLeft, pressed);
  Future<void> command(WidgetTester tester, LogicalKeyboardKey pressed) =>
      chord(tester, .metaLeft, pressed);

  for (final (text, refused, expected) in [
    ('42', false, ['a 42']),
    ('42', true, <String>[]),
    ('42\n43', false, ['a ']),
  ]) {
    testWidgets(
      'paste after Tab, lines=${text.split('\n').length}, refused=$refused',
      (tester) async {
        await show(tester, rows: []);
        await tabTo(tester, keyed('table grid'));
        final gate = kit.core.gate = Completer<void>();
        if (refused) kit.core.refuseKinds = {.addRow};
        await pressKeys(tester, [.keyA, .tab]);
        held = Pasted(text: text);
        await command(tester, .keyV);
        await letArrive(tester, gate);
        expect(stored().map((row) => row.take(2).join(' ')), expected);
        expect(await kit.workspace.mayClose(() {}), !refused);
      },
    );
  }

  testWidgets('a pending row accepts the existing options, dates and numbers', (
    tester,
  ) async {
    await show(tester, rows: [], fields: const [_customer]);
    await tabTo(tester, keyed('table grid'));
    await key(tester, .arrowRight);
    const values = 'Home\t2026-01-02\t1234';
    held = const Pasted(text: 'A\t$values\nB\t$values\nC\t$values');
    await command(tester, .keyV);
    await click(tester, 2, 0);
    final gate = kit.core.gate = Completer<void>();
    await pressKeys(tester, [.arrowDown, .keyD]);
    for (final value in ['Home', 'tomorrow', '1 234']) {
      await pressKeys(tester, [.tab, .enter]);
      tester.testTextInput.enterText(value);
    }
    await key(tester, .enter);
    await letArrive(tester, gate);
    expect(kit.core.database(table()).fields.map((f) => f.kind), [
      FieldKind.text,
      FieldKind.select,
      FieldKind.date,
      FieldKind.number,
    ]);
    expect(stored().last, [
      'd',
      'Home',
      dateInput('tomorrow', 'en_US'),
      '1234',
    ]);
  });

  testWidgets('Undo takes back the value submitted after Tab before the row', (
    tester,
  ) async {
    await show(tester, rows: []);
    await tabTo(tester, keyed('table grid'));
    final held = kit.core.gate = Completer<void>();
    await pressKeys(tester, [.keyA, .tab, .digit4, .enter]);
    unawaited(kit.workspace.undo());
    await letArrive(tester, held);
    expect(stored().single.take(2), ['a', '']);
    await kit.workspace.redo();
    await tester.pumpAndSettle();
    expect(stored().single.take(2), ['a', '4']);
    expect(await kit.workspace.mayClose(() {}), isTrue);
  });

  testWidgets('a late paste cannot add a row after the draft changes', (
    tester,
  ) async {
    await show(tester, rows: []);
    await tabTo(tester, keyed('table grid'));
    await key(tester, .enter);
    final reading = Completer<void>();
    readClipboard = () async {
      await reading.future;
      return const Pasted(text: 'First');
    };
    await command(tester, .keyV);
    tester.testTextInput.enterText('Last');
    await tester.pumpAndSettle();
    await key(tester, .enter);
    reading.complete();
    await tester.pumpAndSettle();
    expect(stored().map((row) => row.first), ['Last']);
    expectOne(find.textContaining('Paste again:'));
  });

  testWidgets('a late paste cannot use another tab’s defaults', (tester) async {
    await show(tester, rows: []);
    final view = kit.views.first;
    kit.retab(
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(
            field: kit.id('paid'),
            matches: .is_,
            value: cell(.checkbox, checked: true),
          ),
        ],
      ),
    );
    kit.change(
      mutation(
        .addTab,
        page: kit.page,
        view: view.id,
        after: view.tabs.first.id,
        tabs: [tabOf(.table, name: 'Other')],
      ),
    );
    await tester.pumpAndSettle();
    await tabTo(tester, keyed('table grid'));
    await key(tester, .enter);
    final reading = Completer<void>();
    readClipboard = () async {
      await reading.future;
      return const Pasted(text: 'Aster\nBirch');
    };
    await command(tester, .keyV);
    await tap(tester, find.text('Other'));
    reading.complete();
    await tester.pumpAndSettle();
    expect(stored(), isEmpty);
    expectOne(find.textContaining('Paste again:'));
  });

  for (final leave in ['Enter', 'click', 'Escape']) {
    testWidgets('a pending paste respects $leave', (tester) async {
      await show(
        tester,
        rows: [_invoice('Aster', null), _invoice('Birch', 20)],
      );
      await click(tester, 0, 1);
      await key(tester, .enter);
      expectOne(keyed('cell editor'));
      final reading = Completer<void>();
      readClipboard = () async {
        await reading.future;
        return const Pasted(text: '42');
      };
      await command(tester, .keyV);
      if (leave == 'Enter') {
        await key(tester, .enter);
      } else if (leave == 'Escape') {
        await key(tester, .escape);
      } else {
        await click(tester, 1, 1);
      }
      reading.complete();
      await tester.pumpAndSettle();
      expect(stored().map((row) => row[1]), [
        leave == 'Escape' ? '' : '42',
        '20',
      ]);
    });
  }
  testWidgets('one quoted multiline value stays in the editor', (tester) async {
    await show(tester, rows: [rowWith('blank', {}), _invoice('Birch', 20)]);
    await click(tester, 0, 0);
    await key(tester, .enter);
    expectOne(keyed('cell editor'));
    held = const Pasted(text: '"First\nLast"\n');
    await command(tester, .keyV);
    expect(stored().last.first, 'Birch');
    expectOne(keyed('cell editor'));
  });

  for (final keyboard in [false, true]) {
    testWidgets('a sheet fills cells from New (keyboard $keyboard)', (
      tester,
    ) async {
      await show(tester, rows: []);
      if (keyboard) {
        await tabTo(tester, keyed('table grid'));
        await key(tester, .enter);
      } else {
        await tap(tester, kit.inTable(find.text('New')));
      }
      held = const Pasted(text: 'Aster\t10\nBirch\t20');
      await command(tester, .keyV);
      expect(stored().map((row) => row.take(2).join(' ')), [
        'Aster 10',
        'Birch 20',
      ]);
    });
  }

  testWidgets('switching to a Board clears the cell count', (tester) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 2, 1));
    expect(status(tester), startsWith('6 cells'));
    await tap(tester, find.byKey(const Key('add tab')));
    await tap(tester, find.text('Board').last);
    expect(status(tester), isNot(contains('cells')));
  });

  testWidgets('cells are selected by dragging, with ⇧ and with the keys', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 2, 1));
    expect(status(tester), '6 cells · Sum 60 · Average 20');
    expect(tester.getSemantics(find.text('20')), isSemantics(isSelected: true));
    await click(tester, 1, 1);
    expect(status(tester), startsWith('●'));
    await shiftClick(tester, 3, 1);
    expect(status(tester), '3 cells · Sum 90 · Average 30');
    await shifted(tester, .arrowUp);
    expect(status(tester), '2 cells · Sum 50 · Average 25');
    await shifted(tester, .arrowLeft);
    expect(status(tester), '4 cells · Sum 50 · Average 25');
    await key(tester, .escape);
    expect(status(tester), startsWith('●'));
    await shifted(tester, .space);
    expectOne(find.text('1 selected'));
    await key(tester, .escape);
    expectNone(find.text('1 selected'));
    await click(tester, 1, 1);
    await chord(tester, .controlLeft, .space);
    expect(status(tester), '4 cells · Sum 100 · Average 25');
    await click(tester, 0, 1);
    await tester.sendKeyDownEvent(.metaLeft);
    await shifted(tester, .arrowDown);
    await tester.sendKeyUpEvent(.metaLeft);
    expect(status(tester), '4 cells · Sum 100 · Average 25');
    await command(tester, .keyA);
    expect(status(tester), startsWith('16 cells'));
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
  });

  testWidgets('selection totals follow Delete and Undo', (tester) async {
    await show(tester);
    await click(tester, 0, 1);
    await shiftClick(tester, 1, 1);
    expect(status(tester), '2 cells · Sum 30 · Average 15');
    await key(tester, .delete);
    expect(status(tester), '2 cells');
    await undo(tester);
    expect(status(tester), '2 cells · Sum 30 · Average 15');
  });

  testWidgets('a click still ticks a checkbox and a drag over it does not', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 2), at(tester, 1, 2));
    expect(stored().map((row) => row[2]), ['', '', '', '']);
    await click(tester, 2, 2);
    expect(stored().map((row) => row[2]), ['', '', 'yes', '']);
  });

  testWidgets('typing goes to the first cell and leaves the others alone', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 2, 0));
    await tester.sendKeyEvent(.keyE, character: 'e');
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(stored().map((row) => row[0]), ['e', 'Birch', 'Cedar', 'Dogwood']);
  });

  testWidgets('a copied block is pasted, grows the Table and goes back', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 1, 1));
    await command(tester, .keyC);
    expect(held.text, 'Aster\t10\nBirch\t20\n');
    await click(tester, 3, 0);
    await command(tester, .keyV);
    expect(stored().map((row) => row.take(2).join(' ')), [
      'Aster 10',
      'Birch 20',
      'Cedar 30',
      'Aster 10',
      'Birch 20',
    ]);
    expect(status(tester), 'Pasted 2 rows: 1 changed, 1 added.');
    await undo(tester);
    expect(stored().map((row) => row[0]), [
      'Aster',
      'Birch',
      'Cedar',
      'Dogwood',
    ]);
  });

  testWidgets('a cut empties the cells once they are in the clipboard', (
    tester,
  ) async {
    await show(tester);
    final write = writeCells;
    writeCells = (_) async => throw 'no clipboard';
    await drag(tester, at(tester, 0, 1), at(tester, 1, 1));
    await command(tester, .keyX);
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
    writeCells = write;
    await command(tester, .keyX);
    expect(held.text, '10\n20\n');
    expect(stored().map((row) => row[1]), ['', '', '30', '40']);
    await undo(tester);
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
  });

  testWidgets(
    'values that do not fit are asked about before anything changes',
    (tester) async {
      await show(tester);
      held = const Pasted(text: '1\nopen\n3\n');
      await click(tester, 0, 1);
      await command(tester, .keyV);
      expectOne(find.text('1 value does not fit'));
      expectOne(mentioning(['2 rows fit', 'Nothing is written']));
      expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
      kit.change(
        mutation(
          .renameField,
          block: table(),
          field: kit.id('amount'),
          text: 'Total',
        ),
      );
      await tester.pumpAndSettle();
      await tapTexts(tester, ['Leave empty', 'Paste 3 rows']);
      expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
      await tapTexts(tester, ['Leave empty', 'Paste 3 rows']);
      expect(stored().map((row) => row[1]), ['1', '', '3', '40']);
    },
  );

  testWidgets('text over a File field is asked about and the files stay', (
    tester,
  ) async {
    const receipt = BridgeField(
      id: 'receipt',
      name: 'Receipt',
      kind: .file,
      options: [],
      formula: '',
    );
    await show(tester, fields: [_customer, receipt, _amount]);
    held = const Pasted(text: 'Elm\tnone\t5\nFir\t\t6\n');
    await click(tester, 0, 0);
    await command(tester, .keyV);
    expectOne(find.textContaining('1 of 2 is no file: “none”'));
    expectOne(find.text('Add as text in “Receipt (text)”'));
    await tapTexts(tester, ['Leave as it is', 'Paste 2 rows']);
    expect(stored().take(2), [
      ['Elm', '', '5'],
      ['Fir', '', '6'],
    ]);
  });

  testWidgets('the handle fills the cells below and offers to repeat', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 1), at(tester, 1, 1));
    final handle = find.byKey(const Key('fill handle'));
    final mouse = await tester.startGesture(
      tester.getCenter(handle),
      kind: .mouse,
    );
    await mouse.moveTo(at(tester, 2, 1));
    await tester.pumpAndSettle();
    await mouse.moveTo(at(tester, 3, 1));
    await tester.pumpAndSettle();
    expect(tester.widget<Text>(find.byKey(const Key('fill tip'))).data, '40');
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
    await mouse.up();
    await tester.pumpAndSettle();
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
    await tap(tester, find.text('Repeat'));
    expect(stored().map((row) => row[1]), ['10', '20', '10', '20']);
    await tap(tester, find.text('Continue'));
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
    await tap(tester, find.text('Repeat'));
    expect(stored().map((row) => row[1]), ['10', '20', '10', '20']);
    await undo(tester);
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
  });

  testWidgets('a fill past the last row adds rows and selects them', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 1), at(tester, 1, 1));
    final mouse = await tester.startGesture(
      tester.getCenter(find.byKey(const Key('fill handle'))),
      kind: .mouse,
    );
    await mouse.moveTo(at(tester, 3, 1));
    await tester.pumpAndSettle();
    await mouse.moveTo(at(tester, 4, 1));
    await tester.pumpAndSettle();
    await mouse.up();
    await tester.pumpAndSettle();
    expect(stored().map((row) => row[1]), ['10', '20', '30', '40', '50']);
    await command(tester, .keyC);
    expect(held.text?.trim().split('\n'), ['10', '20', '30', '40', '50']);
  });

  testWidgets('deleting rows with a Page names what goes with them first', (
    tester,
  ) async {
    await show(tester);
    final birch = kit.core.rowsOf(table())[1].id;
    final place = await kit.workspace.rowPages.read(table(), birch);
    await kit.workspace.apply(
      mutation(.addSection, page: place!.page, text: 'Called on Monday'),
    );
    kit.core.answers['rows_dependents'] = const [
      BridgeDependent(kind: .chart, name: 'Calls'),
    ];
    await tester.pumpAndSettle();

    Future<void> delete(String answer) async {
      await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
      await tester.tapAt(
        at(tester, 1, 0),
        kind: .mouse,
        buttons: kSecondaryButton,
      );
      await tester.pumpAndSettle();
      await tap(tester, find.text('Delete 2 rows'));
      expectOne(find.text('Chart “Calls”, shows no data'));
      if (answer != 'Cancel') {
        kit.core.answers.remove('rows_dependents');
        await kit.workspace.apply(
          mutation(.addDatabaseBlock, page: place.page, text: 'Late table'),
        );
        await tester.pumpAndSettle();
        await tap(tester, find.text(answer));
        expect(stored(), hasLength(4));
        expectOne(find.text('Table “Late table”, deleted'));
      }
      await tap(tester, find.text(answer));
    }

    await delete('Cancel');
    expect(stored(), hasLength(4));
    await delete('Delete 2 rows');
    expect(stored().map((row) => row[0]), ['Cedar', 'Dogwood']);
  });

  Future<void> onTab(
    WidgetTester tester,
    BridgeTab Function(BridgeTab now) edit,
  ) async {
    kit.retab(edit);
    await tester.pumpAndSettle();
  }

  List<double?> amounts() => [
    for (final row in kit.core.rowsOf(table()))
      row.cells
          .where((cell) => cell.field == kit.id('amount'))
          .firstOrNull
          ?.value
          .number,
  ];

  testWidgets('a paste, a fill and a cut reach only rows that show, in the '
      'order they show', (tester) async {
    await show(tester);
    await onTab(
      tester,
      (tab) => copiedTab(
        tab,
        filters: [
          BridgeFilter(
            field: kit.id('customer'),
            matches: .isNot,
            value: textValue(.text, 'Birch'),
          ),
        ],
      ),
    );
    await onTab(
      tester,
      (tab) => copiedTab(
        tab,
        sorts: [BridgeSort(field: kit.id('customer'), descending: true)],
      ),
    );
    held = const Pasted(text: '1\n2\n3\n');
    await click(tester, 0, 1);
    await command(tester, .keyV);
    expect(amounts(), [3, 20, 2, 1]);
    await drag(tester, at(tester, 0, 1), at(tester, 2, 1));
    await command(tester, .keyD);
    expect(amounts(), [1, 20, 1, 1]);
    await command(tester, .keyX);
    expect(held.text, '1\n1\n1\n');
    expect(amounts(), [null, 20, null, null]);
  });

  testWidgets('a View over several Tables pastes into each row\'s own Table', (
    tester,
  ) async {
    final other = TablePart(
      [_invoice('Elm', 50)],
      name: 'Orders',
      fields: const [_customer, _amount],
    );
    await kit.show(tester, [
      TablePart(
        _invoices,
        name: 'Invoices',
        fields: const [_customer, _amount],
      ),
      other,
    ]);
    final tables = [for (final view in kit.views) view.block];
    await kit.workspace.apply(
      mutation(
        .setViewTables,
        page: kit.page,
        view: kit.views.first.id,
        tables: tables,
      ),
    );
    await tester.pumpAndSettle();
    Finder cell(int table, int row) {
      final shown = kit.core.rowsOf(tables[table])[row].id;
      return find.byWidgetPredicate(
        (widget) => switch (widget.key) {
          ValueKey<String>(:final value) =>
            value.startsWith('cell ${tables[table]}/$shown') &&
                value.contains(kit.core.database(tables.first).fields.last.id),
          _ => false,
        },
      );
    }

    await tester.tap(cell(0, 3).first, kind: .mouse);
    await tester.pumpAndSettle();
    held = const Pasted(text: '7\n8\n9\n');
    await command(tester, .keyV);
    List<double?> stored(String table) => [
      for (final row in kit.core.rowsOf(table))
        row.cells
            .where((it) => it.value.kind == .number)
            .firstOrNull
            ?.value
            .number,
    ];
    expect(stored(tables[0]), [10, 20, 30, 7]);
    expect(stored(tables[1]), [8]);
    expect(status(tester), contains('1 row had no row to go to.'));
  });

  testWidgets('whole rows and columns are selected from their handles', (
    tester,
  ) async {
    await show(tester);
    await tester.tapAt(
      tester.getCenter(kit.inTable(find.text('Amount'))),
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Select column'));
    expect(status(tester), '4 cells · Sum 100 · Average 25');

    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: at(tester, 1, 0));
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    await tester.sendKeyDownEvent(.shiftLeft);
    await tap(tester, find.byKey(const Key('row menu button')));
    await tester.sendKeyUpEvent(.shiftLeft);
    expectNone(find.text('Delete row'));
    expect(status(tester), startsWith('8 cells'));
  });

  testWidgets('without a mouse the arrows enter the cells, tell each one and '
      'Tab never gets caught', (tester) async {
    final semantics = tester.ensureSemantics();
    final heard = heardAnnouncements();
    await show(tester);
    await tabTo(tester, keyed('table grid'));
    await key(tester, .tab);
    expect(Focus.of(tester.element(grid)).hasPrimaryFocus, isFalse);
    await chord(tester, .shiftLeft, .tab);
    heard.clear();
    await key(tester, .arrowDown);
    await key(tester, .arrowRight);
    await tester.pump(const Duration(milliseconds: 700));
    expect(
      heard.single,
      allOf(contains('Amount'), contains('Aster'), contains('10')),
    );
    await key(tester, .enter);
    expectOne(keyed('cell editor'));
    semantics.dispose();
  });

  testWidgets('a checkbox change is spoken once after the selection rests', (
    tester,
  ) async {
    await show(tester);
    await tabTo(tester, keyed('table grid'));
    await key(tester, .arrowDown);
    await key(tester, .arrowRight);
    await key(tester, .arrowRight);
    await tester.pump(const Duration(seconds: 1));
    final heard = heardAnnouncements();
    await key(tester, .space);
    await tester.pump(const Duration(seconds: 1));
    expect(
      heard.single,
      allOf(
        contains('Paid'),
        contains('Aster'),
        contains('checked'),
        isNot(contains('unchecked')),
      ),
    );
  });

  testWidgets('a screen reader hears a range once it rests', (tester) async {
    final semantics = tester.ensureSemantics();
    final heard = heardAnnouncements();
    await show(tester);
    await click(tester, 0, 0);
    await shifted(tester, .arrowDown);
    await shifted(tester, .arrowRight);
    expect(heard, isEmpty);
    await tester.pump(const Duration(milliseconds: 700));
    expect(heard, ['4 cells, Customer to Amount, Aster to Birch']);
    semantics.dispose();
  });

  testWidgets('field names are copied when asked for and skipped when pasted '
      'back', (tester) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 1, 1));
    await tester.tapAt(
      at(tester, 1, 0),
      kind: .mouse,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Copy with field names'));
    expect(held.text, 'Customer\tAmount\nAster\t10\nBirch\t20\n');
    await click(tester, 2, 0);
    await command(tester, .keyV);
    expect(stored().map((row) => row.take(2).join(' ')), [
      'Aster 10',
      'Birch 20',
      'Aster 10',
      'Birch 20',
    ]);
  });

  testWidgets('keys pressed in a field of the header or the footer leave the '
      'selected cells alone', (tester) async {
    const twice = BridgeField(
      id: 'twice',
      name: 'Twice',
      kind: .formula,
      options: [],
      formula: '{amount} * 2',
    );
    await show(tester, fields: const [_customer, _amount, _status, twice]);
    held = const Pasted(text: 'lost');
    final before = stored();
    final menu = find.byKey(const Key('field menu'));
    Finder typing(Finder place) => inside(place, find.byType(TextField)).last;
    Future<void> open(String field) => tap(
      tester,
      inside(
        around(kit.inTable(find.text(field)), find.byType(Row)).first,
        find.byKey(const Key('column menu')),
      ).first,
    );
    Future<void> press(Finder field) async {
      await tap(tester, field);
      final selected = status(tester);
      expect(selected, startsWith('4 cells'));
      for (final pressed in <LogicalKeyboardKey>[
        .keyC,
        .keyX,
        .keyV,
        .keyD,
        .keyA,
      ]) {
        await command(tester, pressed);
      }
      await shifted(tester, .arrowDown);
      await shifted(tester, .arrowRight);
      await key(tester, .backspace);
      expect(status(tester), selected);
      expect(stored(), before);
      expect(held.text, 'lost');
    }

    await drag(tester, at(tester, 0, 0), at(tester, 1, 1));
    await open('Status');
    await press(typing(menu));
    await tap(tester, inside(menu, find.text('Options')));
    await tap(tester, inside(menu, find.text('Open')));
    await press(inside(menu, find.byKey(const Key('option name'))));
    await key(tester, .escape);
    await open('Twice');
    await press(typing(menu));
    await key(tester, .escape);
    await tap(tester, find.byKey(ValueKey('total ${kit.id('amount')}')));
    await tap(tester, inside(keyed('total menu'), find.text('Formula')));
    await press(
      typing(find.byKey(ValueKey('footer formula ${kit.id('amount')}'))),
    );
  });

  Completer<void> hold(String call) {
    final holds = kit.core.holds;
    final waits = holds[call] = Completer<void>();
    unawaited(waits.future.then((_) => holds.remove(call)));
    return waits;
  }

  Future<void> release(WidgetTester tester, Completer<void> waits) async {
    await letArrive(tester, waits);
  }

  Future<void> typeIn(WidgetTester tester, String text) async {
    await tester.sendKeyEvent(.keyX, character: text);
    await tester.pumpAndSettle();
    await key(tester, .enter);
  }

  testWidgets('review saves Enter during Undo', (tester) async {
    await show(tester);
    await click(tester, 1, 0);
    await typeIn(tester, 'a');
    expect(stored()[1][0], 'a');
    final writing = hold('undo');
    final undoing = kit.workspace.undo();
    await tester.pumpAndSettle();
    expect(kit.core.called('undo'), isNotEmpty);
    await click(tester, 1, 0);
    await typeIn(tester, 'x');
    await release(tester, writing);
    await undoing;
    expect(
      (stored()[1][0], kit.workspace.pendingValues.refusals.isEmpty),
      ('x', true),
    );
  });

  testWidgets('review saves repeated Undo Redo and close after Tab', (
    tester,
  ) async {
    await show(tester, rows: []);
    await tabTo(tester, keyed('table grid'));
    final gate = kit.core.gate = Completer<void>();
    await pressKeys(tester, [.keyA, .tab, .digit4, .enter]);
    final work = [
      for (var i = 0; i < 10; i++) kit.workspace.undo(),
      for (var i = 0; i < 10; i++) kit.workspace.redo(),
    ];
    bool? closed;
    unawaited(kit.workspace.mayClose(() {}).then((ok) => closed = ok));
    await tester.pumpAndSettle();
    expect(closed, isNull);
    await letArrive(tester, gate);
    expect(closed, isTrue);
    await Future.wait(work);
    expect(stored().single.take(2), ['a', '4']);
  });

  for (final (keyName, call) in [
    (LogicalKeyboardKey.delete, 'clear_cells'),
    (LogicalKeyboardKey.keyV, 'paste_cells'),
    (LogicalKeyboardKey.keyX, 'cut_cells'),
    (LogicalKeyboardKey.keyD, 'fill_cells'),
  ]) {
    testWidgets('other window during $call', (tester) async {
      await show(tester);
      await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
      held = const Pasted(text: 'u\nv\n');
      final writing = hold(call);
      if (keyName == .delete) {
        await key(tester, keyName);
      } else {
        await command(tester, keyName);
      }
      expect(kit.core.called(call), isNotEmpty);
      kit.change(
        mutation(
          .setCell,
          block: table(),
          row: kit.id('birch'),
          field: kit.id('customer'),
          cell: textValue(.text, 'theirs'),
        ),
      );
      expect(stored()[1][0], 'theirs');
      await release(tester, writing);
      expect(stored()[1][0], 'theirs');
      expect(stored()[0][0], 'Aster');
    });
  }

  testWidgets('Undo pressed while a paste prepares takes the paste back', (
    tester,
  ) async {
    await show(tester);
    await click(tester, 3, 0);
    await typeIn(tester, 'x');
    held = const Pasted(text: '1\n2\n');
    await click(tester, 0, 1);
    final reading = Completer<void>();
    readClipboard = () async {
      await reading.future;
      return held;
    };
    await command(tester, .keyV);
    await undo(tester);
    await release(tester, reading);
    expect(amounts(), [10, 20, 30, 40]);
    expect(stored().last.first, 'x');
  });

  for (final (keyName, call) in [
    (LogicalKeyboardKey.keyV, 'paste_cells'),
    (LogicalKeyboardKey.keyX, 'cut_cells'),
    (LogicalKeyboardKey.keyD, 'fill_cells'),
  ]) {
    testWidgets('review saves Enter during $call', (tester) async {
      await show(tester);
      await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
      held = const Pasted(text: 'u\nv\n');
      final writing = hold(call);
      await command(tester, keyName);
      expect(kit.core.calls.any((c) => c.name == call), isTrue);
      await click(tester, 1, 0);
      await typeIn(tester, 'x');
      await release(tester, writing);
      expect(
        (stored()[1][0], kit.workspace.pendingValues.refusals.isEmpty),
        ('x', true),
      );
    });
  }

  testWidgets('a value typed while a cut runs is written after it', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
    final copying = hold('copy_cells');
    await command(tester, .keyX);
    await click(tester, 1, 0);
    await typeIn(tester, 'x');
    await release(tester, copying);
    expect(held.text, 'Aster\nBirch\n');
    expect(stored().map((row) => row[0]), ['', 'x', 'Cedar', 'Dogwood']);
    expect(kit.workspace.problem.value, isNull);
  });

  testWidgets('a paste that ends while a cell is edited leaves the editor '
      'where it is', (tester) async {
    await show(tester);
    held = const Pasted(text: '1\n2\n3\n');
    await click(tester, 2, 1);
    await shifted(tester, .arrowUp);
    await shifted(tester, .arrowUp);
    final pasting = hold('paste_cells');
    await command(tester, .keyV);
    await tester.sendKeyEvent(.digit7, character: '7');
    await tester.pumpAndSettle();
    await release(tester, pasting);
    final editor = tester.getRect(find.byKey(const Key('cell editor')));
    expect(editor.contains(at(tester, 2, 1)), isTrue);
    await key(tester, .enter);
    expect(amounts(), [1, 2, 7, 40]);
  });

  Future<void> fillWhile(
    WidgetTester tester,
    Future<void> Function() changes,
  ) async {
    await click(tester, 1, 1);
    final mouse = await tester.startGesture(
      tester.getCenter(find.byKey(const Key('fill handle'))),
      kind: .mouse,
    );
    await mouse.moveTo(at(tester, 2, 1));
    await tester.pumpAndSettle();
    await changes();
    await tester.pumpAndSettle();
    await mouse.moveBy(const Offset(1, 0));
    await tester.pumpAndSettle();
    await mouse.up();
    await tester.pumpAndSettle();
  }

  testWidgets('a fill keeps to the picked row when rows and fields before it '
      'change during the drag', (tester) async {
    await show(tester);
    await fillWhile(tester, () async {
      final first = kit.core.rowsOf(table()).first.id;
      kit
        ..change(mutation(.removeRow, block: table(), row: first))
        ..change(
          mutation(.removeField, block: table(), field: kit.id('customer')),
        );
    });
    expect(kit.workspace.problem.value, isNull);
    expect(amounts(), [20, 20, 20]);
  });

  testWidgets('a fill writes nothing once its row or its field is gone', (
    tester,
  ) async {
    await show(tester);
    await fillWhile(tester, () async {
      final second = kit.core.rowsOf(table())[1].id;
      kit.change(mutation(.removeRow, block: table(), row: second));
    });
    expect(amounts(), [10, 30, 40]);
    const gone = 'Liquid did not fill the cells: ';
    expect(status(tester), startsWith(gone));
    await fillWhile(
      tester,
      () async => kit.change(
        mutation(.removeField, block: table(), field: kit.id('amount')),
      ),
    );
    expect(stored().map((row) => row[0]), ['Aster', 'Cedar', 'Dogwood']);
    expect(stored().map((row) => row[1]), ['', '', '']);
    expect(status(tester), startsWith(gone));
  });

  testWidgets('plain paste keeps the outside marks of copied text', (
    tester,
  ) async {
    await show(tester);
    held = const Pasted(
      text: 'Guest\t1\nOwn\t2\n',
      cells:
          '{"rows":[[{"text":"Guest","outside":{"state":"Passed","at":12}},'
          '{"text":"1","cell":{"Number":1.02}}],'
          '[{"text":"Own"},{"text":"2"}]]}',
    );
    await click(tester, 0, 0);
    await tester.sendKeyDownEvent(.shiftLeft);
    await command(tester, .keyV);
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(kit.core.rowsOf(table()).first.outside, isNotNull);
  });

  testWidgets(
    'Clear in the touch bar empties every held cell',
    variant: TargetPlatformVariant({
      TargetPlatform.android,
      TargetPlatform.linux,
    }),
    (tester) async {
      await show(tester);
      await tester.longPressAt(at(tester, 0, 0));
      await tester.pumpAndSettle();
      final finger = await tester.startGesture(
        tester.getCenter(find.byKey(const Key('fill handle'))),
      );
      await finger.moveTo(at(tester, 1, 1) - const Offset(0, 4));
      await tester.pump();
      await finger.moveTo(at(tester, 1, 1));
      await tester.pumpAndSettle();
      await finger.up();
      await tester.pumpAndSettle();
      await tap(tester, find.text('Clear'));
      expect(stored().take(2).map((row) => row.take(2).join(' ')), [' ', ' ']);
    },
  );

  testWidgets('a paste pressed while a copy runs waits for it', (tester) async {
    await show(tester);
    held = const Pasted(text: 'old');
    await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
    final copying = hold('copy_cells');
    await command(tester, .keyC);
    await click(tester, 2, 0);
    await command(tester, .keyV);
    await release(tester, copying);
    expect(stored().map((row) => row[0]), ['Aster', 'Birch', 'Aster', 'Birch']);
  });

  List<BridgeRow> many(int count) => [
    for (var at = 0; at < count; at++) _invoice('R${'$at'.padLeft(4, '0')}', 1),
  ];

  Future<void> walk(WidgetTester tester, Iterable<int> rows) async {
    final down = tester.widget<ListView>(grid).controller!;
    for (final row in rows) {
      down.jumpTo(row * WsMetrics.rowTable);
      await tester.pumpAndSettle();
    }
  }

  Offset seen(WidgetTester tester, int row, int field) {
    final down = tester.widget<ListView>(grid).controller!;
    return at(tester, row, field) - Offset(0, down.offset);
  }

  Future<void> byCustomer(WidgetTester tester) => onTab(
    tester,
    (tab) => copiedTab(
      tab,
      sorts: [BridgeSort(field: kit.id('customer'), descending: false)],
    ),
  );

  void rename(String row, String name) => kit.change(
    mutation(
      .setCell,
      block: table(),
      row: kit.id(row),
      field: kit.id('customer'),
      cell: textValue(.text, name),
    ),
  );

  testWidgets(
    'Delete refuses a changed middle row with unchanged ends in a partial range',
    (tester) async {
      await show(tester, rows: many(300));
      await byCustomer(tester);
      await click(tester, 0, 1);
      await walk(tester, [240]);
      await tester.sendKeyDownEvent(.shiftLeft);
      await tester.tapAt(seen(tester, 242, 1), kind: .mouse);
      await tester.pumpAndSettle();
      await tester.sendKeyUpEvent(.shiftLeft);
      final clearing = hold('clear_cells');
      await key(tester, .delete);
      kit.core.deferReads(.database);
      rename('r0280', 'R0150a');
      rename('r0150', 'R0280a');
      await release(tester, clearing);
      kit.core.resumeReads();
      expect(amounts(), everyElement(1));
      expect(status(tester), contains(changedRows()));
    },
  );

  testWidgets('Delete keeps the loaded middle row with unchanged ends', (
    tester,
  ) async {
    await show(tester);
    await byCustomer(tester);
    await click(tester, 0, 1);
    await shiftClick(tester, 2, 1);
    kit.core.deferReads(.database);
    rename('dogwood', 'Bee');
    rename('birch', 'Elm');
    await tester.pumpAndSettle();
    await key(tester, .delete);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(amounts(), [null, null, null, 40]);
  });

  testWidgets(
    'paste asks for exactly the data rows when it leaves the loaded rows',
    (tester) async {
      await show(tester, rows: many(300));
      await click(tester, 0, 1);
      held = const Pasted(text: 'Amount\n7\n8\n');
      kit.core.calls.clear();
      await command(tester, .keyV);
      expect(amounts().take(3), [7, 8, 1]);
      expect(kit.core.called('row_ids'), isEmpty);
      await click(tester, 3, 1);
      held = Pasted(text: 'Amount\n${'9\n' * 105}');
      await command(tester, .keyV);
      expect(amounts().skip(107).take(2), [9, 1], reason: status(tester));
      final queries =
          kit.core.called('row_ids').first['queries'] as List<BridgeQuery>;
      expect(queries.single.limit, 105);
      expect(queries.single.start, 3);
    },
  );

  testWidgets('a paste that does not tile vertically stays one column wide', (
    tester,
  ) async {
    await show(tester);
    await click(tester, 0, 0);
    await shiftClick(tester, 2, 1);
    held = const Pasted(text: '7\n8\n');
    await command(tester, .keyV);
    expect(stored().map((row) => row.first), ['7', '8', 'Cedar', 'Dogwood']);
    expect(amounts(), [10, 20, 30, 40]);
  });

  final random = Random(8463);
  for (final (keyName, action, call) in [
    ('Copy', LogicalKeyboardKey.keyC, 'copy_cells'),
    ('Cut', LogicalKeyboardKey.keyX, 'cut_cells'),
    ('Paste', LogicalKeyboardKey.keyV, 'paste_cells'),
    ('Fill', LogicalKeyboardKey.keyD, 'fill_cells'),
    ('Clear', LogicalKeyboardKey.delete, 'clear_cells'),
    ('Delete', LogicalKeyboardKey.backspace, 'remove_rows'),
  ]) {
    for (final missing in [false, true]) {
      final order = [0, 1, 2, 3]..shuffle(random);
      final press = random.nextInt(order.length);
      final amount = random.nextInt(90) + 1;
      final stage = random.nextBool()
          ? BridgeQueryKind.rows
          : BridgeQueryKind.database;
      testWidgets(
        '$keyName uses only pictured IDs during random edits (missing $missing)',
        (tester) async {
          await show(tester);
          await byCustomer(tester);
          await click(tester, 0, 1);
          await shiftClick(tester, 1, 1);
          held = const Pasted(text: '7\n8\n');
          kit.core.deferReads(stage);
          final writing = hold(call);
          for (final (step, edit) in order.indexed) {
            if (step == press) {
              if (action == .delete) {
                await key(tester, action);
              } else {
                await command(tester, action);
              }
            }
            switch (edit) {
              case 0:
                rename('dogwood', 'Aaa');
              case 1:
                kit.addRows(table(), [_invoice('Abc', 55)]);
              case 2:
                kit.change(
                  mutation(
                    .removeRow,
                    block: table(),
                    row: kit.id(missing ? 'birch' : 'cedar'),
                  ),
                );
              case 3:
                kit.change(
                  mutation(
                    .setCell,
                    block: table(),
                    row: kit.id('dogwood'),
                    field: kit.id('amount'),
                    cell: numberValue(amount.toDouble()),
                  ),
                );
            }
            await tester.pump();
          }
          await release(tester, writing);
          kit.core.resumeReads();
          await tester.pumpAndSettle();
          if (missing && action != .delete && action != .backspace) {
            final shell = tester.widget<AgentShell>(find.byType(AgentShell));
            expect(shell.state!.notice.value?.level, NoticeLevel.error);
          }
          if (!missing && (action == .keyC || action == .keyX)) {
            expect(held.text, '10\n20\n');
          }
          expect(amounts(), [
            if (action == .backspace) ...[
              if (missing) 30,
            ] else if (missing) ...[
              action == .delete ? null : 10,
              30,
            ] else
              ...switch (keyName) {
                'Copy' => [10, 20],
                'Fill' => [10, 10],
                'Paste' => [7, 8],
                _ => [null, null],
              },
            amount,
            55,
          ]);
        },
      );
    }
  }

  testWidgets('Shift+arrow goes on in the group that was picked', (
    tester,
  ) async {
    BridgeRow tagged(String name, List<String> tags) => rowWith(
      name.toLowerCase(),
      {'customer': textValue(.text, name), 'tags': optionsValue(tags)},
    );
    await show(
      tester,
      rows: [
        tagged('Aster', ['x', 'y']),
        tagged('Birch', ['x']),
        tagged('Cedar', ['y']),
        tagged('Dogwood', ['y']),
      ],
      fields: const [_customer, _tags],
    );
    await onTab(tester, (tab) => copiedTab(tab, group: (kit.id('tags'),)));
    await tester.tap(find.text('Birch'), kind: .mouse);
    await tester.pumpAndSettle(const Duration(milliseconds: 400));
    await shifted(tester, .space);
    await shifted(tester, .arrowDown);
    final picks = tester.widget<RowPicksBar>(find.byType(RowPicksBar)).picks;
    expect(picks.count, 2);
    await shifted(tester, .arrowDown);
    expect(picks.count, 3);
    expect(picks.holds((table: table(), row: kit.id('cedar'))), isTrue);
  });

  testWidgets('drag fill moved after a new order and dropped at once', (
    tester,
  ) async {
    await show(tester);
    await byCustomer(tester);
    await click(tester, 0, 1);
    final handle = tester.getCenter(find.byKey(const Key('fill handle')));
    final mouse = await tester.startGesture(handle, kind: .mouse);
    await mouse.moveTo(Offset.lerp(handle, at(tester, 1, 1), 0.5)!);
    await tester.pump();
    final showing = hold('fill_shown');
    await mouse.moveTo(at(tester, 1, 1));
    await tester.pump();
    rename('dogwood', 'Aaa');
    for (var turn = 0; turn < 10; turn++) {
      await tester.pump();
    }
    await mouse.moveTo(at(tester, 2, 1));
    await mouse.up();
    showing.complete();
    await tester.pumpAndSettle();
    expect(amounts(), [10, 10, 30, 40]);
    await undo(tester);
    expect(amounts(), [10, 20, 30, 40]);
  });

  testWidgets('Undo takes the newer checkbox edit before a deletion notice', (
    tester,
  ) async {
    await show(tester);
    await click(tester, 0, 1);
    await command(tester, .backspace);
    await click(tester, 1, 2);
    expect(stored().map((row) => row[2]), ['', 'yes', '']);
    await command(tester, .keyZ);
    expect(stored().map((row) => row[2]), ['', '', '']);
  });

  testWidgets('two keyboard Undos after two Deletes', (tester) async {
    await show(tester);
    for (var i = 0; i < 2; i++) {
      await click(tester, 0, 1);
      await command(tester, .backspace);
    }
    expect(amounts(), [30, 40]);
    await command(tester, .keyZ);
    expect(amounts(), [20, 30, 40]);
    await command(tester, .keyZ);
    expect(amounts(), [10, 20, 30, 40]);
    await kit.workspace.redo();
    await tester.pumpAndSettle();
    expect(amounts(), [20, 30, 40]);
  });

  testWidgets('deleting a single row by key offers Undo', (tester) async {
    await show(tester);
    await click(tester, 0, 1);
    await command(tester, .backspace);
    expect(status(tester), 'Deleted 1 row');
    await tap(tester, keyed('status undo'));
    expect(amounts(), [10, 20, 30, 40]);
  });

  testWidgets('a failed Delete read reports the error once', (tester) async {
    await show(tester);
    final place = await kit.workspace.rowPages.read(table(), kit.id('birch'));
    await kit.workspace.apply(
      mutation(.addSection, page: place!.page, text: 'Called on Monday'),
    );
    await tester.pumpAndSettle();
    await click(tester, 0, 1);
    await shiftClick(tester, 1, 1);
    kit.core.failures['rows_dependents'] = 'read failed';
    await command(tester, .backspace);
    expect(status(tester), contains('read failed'));
    expect(amounts(), [10, 20, 30, 40]);
  });

  testWidgets('shift-pick after scrolling far', (tester) async {
    await show(tester, rows: many(700));
    await click(tester, 0, 1);
    await shifted(tester, .space);
    await walk(tester, [100, 200, 300, 400, 500, 600, 660]);
    final box = find.byKey(ValueKey('pick ${kit.id('r0662')}'));
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tap(box, kind: .mouse);
    await tester.pumpAndSettle();
    await tester.sendKeyUpEvent(.shiftLeft);
    expect(
      tester.widget<RowPicksBar>(find.byType(RowPicksBar)).picks.count,
      663,
    );
  });

  testWidgets('delete rows after scrolling far', (tester) async {
    await show(tester, rows: many(700));
    await click(tester, 0, 0);
    await walk(tester, [100, 200, 300, 400, 500, 600, 660]);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tapAt(seen(tester, 662, 1), kind: .mouse);
    await tester.pumpAndSettle();
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.tapAt(
      seen(tester, 662, 1),
      kind: .mouse,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Delete 663 rows'));
    await tester.pumpAndSettle();
    if (find.text('Delete 663 rows').evaluate().isNotEmpty) {
      await tap(tester, find.text('Delete 663 rows'));
    }
    expect(kit.core.ask(.rows, block: table()).count, 37);
  });

  testWidgets('Delete uses the visible rows while a new order loads', (
    tester,
  ) async {
    await show(tester);
    await onTab(
      tester,
      (tab) => copiedTab(
        tab,
        sorts: [BridgeSort(field: kit.id('customer'), descending: false)],
      ),
    );
    await click(tester, 0, 1);
    await shiftClick(tester, 2, 1);
    kit.core.deferReads(.rows);
    kit.change(
      mutation(
        .setCell,
        block: table(),
        row: kit.id('birch'),
        field: kit.id('customer'),
        cell: textValue(.text, 'Elm'),
      ),
    );
    await tester.pumpAndSettle();
    expectOne(find.text('Birch'));
    await key(tester, .delete);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(amounts(), [null, null, null, 40]);
  });

  testWidgets('a paste pressed while a cut runs', (tester) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
    final copying = hold('copy_cells');
    await command(tester, .keyX);
    await click(tester, 2, 0);
    await command(tester, .keyV);
    await release(tester, copying);
    expect(stored().map((row) => row[0]), ['', '', 'Aster', 'Birch']);
  });

  testWidgets('delete pressed right after a typed value', (tester) async {
    await show(tester);
    final gate = kit.core.gate = Completer<void>();
    await click(tester, 3, 0);
    await typeIn(tester, 'x');
    await click(tester, 0, 1);
    await shiftClick(tester, 1, 1);
    await key(tester, .delete);
    await letArrive(tester, gate);
    expect(amounts(), [null, null, 30, 40]);
  });

  testWidgets('a pending refresh cannot substitute an unloaded row', (
    tester,
  ) async {
    await show(tester, rows: many(300));
    await onTab(
      tester,
      (tab) => copiedTab(
        tab,
        sorts: [BridgeSort(field: kit.id('customer'), descending: false)],
      ),
    );
    await click(tester, 0, 1);
    await walk(tester, [240]);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.tapAt(seen(tester, 242, 1), kind: .mouse);
    await tester.pumpAndSettle();
    await tester.sendKeyUpEvent(.shiftLeft);
    kit.core.deferReads(.database);
    for (final (row, name) in [('r0150', 'R0280x'), ('r0280', 'R0150')]) {
      kit.core.now(
        (bridge) => bridge.apply(
          mutation: mutation(
            .setCell,
            block: table(),
            row: kit.id(row),
            field: kit.id('customer'),
            cell: textValue(.text, name),
          ),
        ),
      );
    }
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(.delete);
    await tester.pump();
    await tester.pump();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(amounts()[280], 1);
    expect(status(tester), contains(changedRows()));
  });

  Future<void> waitingForRows(WidgetTester tester) async {
    await show(tester, rows: many(700));
    await click(tester, 0, 1);
    await shifted(tester, .space);
    await walk(tester, [100, 200, 300, 400, 500, 600, 660]);
    kit.core.deferReads(.rows);
    await shifted(tester, .arrowDown);
  }

  testWidgets('repeated Shift arrows count while the anchor loads', (
    tester,
  ) async {
    await waitingForRows(tester);
    await shifted(tester, .arrowDown);
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(tester.widget<RowPicksBar>(find.byType(RowPicksBar)).picks.count, 3);
  });

  for (final close in [true, false]) {
    testWidgets(
      'a slow selection leaves writes free and cancels (close $close)',
      (tester) async {
        await waitingForRows(tester);
        await tester.pump(const Duration(seconds: 1));
        expect(status(tester), contains('Selecting…'));
        if (close) {
          kit.workspace.open.value = null;
        } else {
          await key(tester, .escape);
        }
        await tester.pumpAndSettle();
        final message = status(tester);
        final save = kit.workspace.apply(
          mutation(.renamePage, page: kit.page, text: 'Costs'),
        );
        await tester.pump();
        await tester.pump();
        final saved = kit.applied(.renamePage).any((m) => m.text == 'Costs');
        kit.core.resumeReads();
        await save;
        await tester.pumpAndSettle();
        expect([saved, message.contains('Selecting…')], [true, false]);
      },
    );
  }

  testWidgets('Shift and arrow explain a changed row during lookup', (
    tester,
  ) async {
    await waitingForRows(tester);
    await tester.pump(const Duration(seconds: 1));
    expect(status(tester), contains('Selecting…'));
    kit.change(mutation(.removeRow, block: table(), row: kit.id('r0001')));
    await tester.pump();
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expect(status(tester), contains(changedRows()));
  });
}
