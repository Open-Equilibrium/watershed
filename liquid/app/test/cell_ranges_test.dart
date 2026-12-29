import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/tokens.g.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/paste.dart';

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

const _status = BridgeField(
  id: 'status',
  name: 'Status',
  kind: .select,
  options: [BridgeOption(id: 'open', name: 'Open', color: 0)],
  formula: '',
);

BridgeRow _invoice(String customer, double? amount) => BridgeRow(
  id: customer.toLowerCase(),
  cells: [
    BridgeFieldCell(field: 'customer', value: textValue(.text, customer)),
    if (amount != null)
      BridgeFieldCell(
        field: 'amount',
        value: BridgeCell(
          kind: .number,
          number: amount,
          checked: false,
          files: const [],
          links: const [],
        ),
      ),
  ],
  computed: const [],
);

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

  testWidgets('cells are selected by dragging, with ⇧ and with the keys', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 2, 1));
    expect(status(tester), '6 cells · Sum 60 · Average 20');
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
      expectOne(find.text('2 rows fit as they are. Nothing is written yet.'));
      expect(stored().map((row) => row[1]), ['10', '20', '30', '40']);
      await tap(tester, find.text('Leave empty'));
      await tap(tester, find.text('Paste 3 rows'));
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
    await tap(tester, find.text('Leave as it is'));
    await tap(tester, find.text('Paste 2 rows'));
    expect(stored().take(2), [
      ['Elm', '', '5'],
      ['Fir', '', '6'],
    ]);
  });

  testWidgets('one value that does not fit is refused like a typed one', (
    tester,
  ) async {
    await show(tester);
    held = const Pasted(text: 'open');
    await click(tester, 0, 1);
    await command(tester, .keyV);
    expectNone(find.text('1 value does not fit'));
    expectOne(find.textContaining('“open” is no number'));
    expect(stored().first[1], '10');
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

  testWidgets('⌘D copies the first cell down and the menu does the rest', (
    tester,
  ) async {
    await show(tester);
    await drag(tester, at(tester, 0, 0), at(tester, 2, 0));
    await command(tester, .keyD);
    expect(stored().map((row) => row[0]), [
      'Aster',
      'Aster',
      'Aster',
      'Dogwood',
    ]);
    await tester.tapAt(
      at(tester, 1, 0),
      kind: .mouse,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Clear'));
    expect(stored().map((row) => row[0]), ['', '', '', 'Dogwood']);
    await tester.tapAt(
      at(tester, 1, 0),
      kind: .mouse,
      buttons: kSecondaryButton,
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Delete 3 rows'));
    expect(stored().map((row) => row[0]), ['Dogwood']);
    await undo(tester);
    expect(stored(), hasLength(4));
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
      await tap(tester, find.text(answer));
    }

    await delete('Cancel');
    expect(stored(), hasLength(4));
    await delete('Delete 2 rows');
    expect(stored().map((row) => row[0]), ['Cedar', 'Dogwood']);
  });

  Future<void> onTab(
    WidgetTester tester,
    BridgeMutation Function(String view, String tab) change,
  ) async {
    final view = kit.views.first;
    await kit.workspace.apply(change(view.id, view.tabs.first.id));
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

  testWidgets('plain paste keeps only the outside marks of copied text', (
    tester,
  ) async {
    await show(tester);
    held = const Pasted(
      text: 'Guest\t1\nOwn\t2\n',
      html: '<table><tr><td>Other</td></tr></table>',
      cells:
          '{"rows":[[{"text":"Guest","outside":{"state":"Passed","at":12}},'
          '{"text":"1","cell":{"Number":1.02}}],[{"text":"Own"},{"text":"2"}]]}',
    );
    await click(tester, 0, 0);
    await tester.sendKeyDownEvent(.shiftLeft);
    await command(tester, .keyV);
    await tester.sendKeyUpEvent(.shiftLeft);
    final rows = kit.core.rowsOf(table());
    expect(stored().take(2).map((row) => row.first), ['Guest', 'Own']);
    expect(amounts().take(2), [1, 2]);
    expect(rows[0].outside, isNotNull);
    expect(rows[1].outside, isNull);
  });

  testWidgets('a paste, a fill and a cut reach only rows that show, in the '
      'order they show', (tester) async {
    await show(tester);
    await onTab(
      tester,
      (view, tab) => mutation(
        .setTabFilter,
        page: kit.page,
        view: view,
        tab: tab,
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
      (view, tab) => mutation(
        .setTabSort,
        page: kit.page,
        view: view,
        tab: tab,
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

  testWidgets('a range goes over the lines of groups', (tester) async {
    await show(tester);
    await onTab(
      tester,
      (view, tab) => mutation(
        .setTabGroup,
        page: kit.page,
        view: view,
        tab: tab,
        field: kit.id('customer'),
      ),
    );
    await drag(tester, at(tester, 1, 1), at(tester, 5, 1));
    expect(status(tester), '3 cells · Sum 60 · Average 20');
    await command(tester, .keyD);
    expect(amounts(), [10, 10, 10, 40]);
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

  testWidgets('a question is asked again when the Table changed meanwhile', (
    tester,
  ) async {
    await show(tester);
    held = const Pasted(text: '1\nopen\n');
    await click(tester, 0, 1);
    await command(tester, .keyV);
    kit.change(
      mutation(
        .renameField,
        block: table(),
        field: kit.id('amount'),
        text: 'Total',
      ),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Leave empty'));
    await tap(tester, find.text('Paste 2 rows'));
    expect(amounts(), [10, 20, 30, 40]);
    expectOne(find.text('1 value does not fit'));
    kit.change(
      mutation(.removeRow, block: table(), row: kit.core.rowsOf(table())[1].id),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.text('Leave empty'));
    await tap(tester, find.text('Paste 2 rows'));
    expect(amounts(), [10, 30, 40]);
    expect(status(tester), startsWith('Liquid did not paste the cells: '));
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

  testWidgets('a double-click on the handle fills to the end', (tester) async {
    await show(tester);
    await drag(tester, at(tester, 0, 1), at(tester, 1, 1));
    final handle = tester.getCenter(find.byKey(const Key('fill handle')));
    await tester.tapAt(handle, kind: .mouse);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(handle, kind: .mouse);
    await tester.pumpAndSettle();
    expect(amounts(), [10, 20, 30, 40]);
    await tap(tester, find.text('Repeat'));
    expect(amounts(), [10, 20, 10, 20]);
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

  testWidgets('on a phone a held cell shows a round handle and a bar', (
    tester,
  ) async {
    await show(tester);
    final bar = find.text('Fill');
    final handle = find.byKey(const Key('fill handle'));

    Future<void> dragHandle(int row, int field) async {
      final finger = await tester.startGesture(tester.getCenter(handle));
      await finger.moveTo(at(tester, row, field) - const Offset(0, 4));
      await tester.pump();
      await finger.moveTo(at(tester, row, field));
      await tester.pumpAndSettle();
      await finger.up();
      await tester.pumpAndSettle();
    }

    expectNone(bar);
    await tester.longPressAt(at(tester, 0, 0));
    await tester.pumpAndSettle();
    expectOne(bar);
    await dragHandle(1, 1);
    expect(find.textContaining('4 cells'), findsNWidgets(2));
    await tap(tester, find.text('Copy'));
    expect(held.text, 'Aster\t10\nBirch\t20\n');
    await tap(tester, bar);
    await dragHandle(2, 1);
    expect(stored().map((row) => row.take(2).join(' ')), [
      'Aster 10',
      'Birch 20',
      'Aster 30',
      'Dogwood 40',
    ]);
    await tap(tester, find.text('Clear'));
    expect(stored().map((row) => row.take(2).join(' ')), [
      ' ',
      ' ',
      ' ',
      'Dogwood 40',
    ]);
    await tap(tester, find.text('Dogwood'));
    expectNone(bar);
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
    Finder typing(Finder place) =>
        find.descendant(of: place, matching: find.byType(TextField)).last;
    Future<void> open(String field) => tap(
      tester,
      find
          .descendant(
            of: find
                .ancestor(
                  of: kit.inTable(find.text(field)),
                  matching: find.byType(Row),
                )
                .first,
            matching: find.byKey(const Key('column menu')),
          )
          .first,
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
    await tap(
      tester,
      inside(find.byKey(const Key('total menu')), find.text('Formula')),
    );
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
    waits.complete();
    await tester.pumpAndSettle();
  }

  Future<void> typeIn(WidgetTester tester, String text) async {
    await tester.sendKeyEvent(.keyX, character: text);
    await tester.pumpAndSettle();
    await key(tester, .enter);
  }

  testWidgets('Undo pressed while a paste prepares takes the paste back', (
    tester,
  ) async {
    await show(tester);
    await click(tester, 3, 0);
    await typeIn(tester, 'x');
    held = const Pasted(text: '1\n2\n');
    await click(tester, 0, 1);
    final reading = hold('row_ids');
    await command(tester, .keyV);
    await undo(tester);
    await release(tester, reading);
    expect(amounts(), [10, 20, 30, 40]);
    expect(stored().last.first, 'x');
  });

  testWidgets('a paste pressed while a copy runs waits for it, and the status '
      'bar says what runs', (tester) async {
    await show(tester);
    held = const Pasted(text: 'old');
    await drag(tester, at(tester, 0, 0), at(tester, 1, 0));
    final copying = hold('copy_cells');
    await command(tester, .keyC);
    await click(tester, 2, 0);
    await command(tester, .keyV);
    await tester.pump(const Duration(seconds: 1));
    expect(status(tester), 'Copying…');
    await release(tester, copying);
    expect(stored().map((row) => row[0]), ['Aster', 'Birch', 'Aster', 'Birch']);
  });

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

  testWidgets('a fill goes on when its handle scrolls out of view', (
    tester,
  ) async {
    await show(
      tester,
      rows: [for (var row = 0; row < 200; row++) _invoice('Row $row', 1)],
    );
    await click(tester, 0, 0);
    final mouse = await tester.startGesture(
      tester.getCenter(find.byKey(const Key('fill handle'))),
      kind: .mouse,
    );
    await mouse.moveTo(at(tester, 2, 0));
    await tester.pump();
    final end = tester.getRect(grid).bottomLeft + const Offset(100, -4);
    await mouse.moveTo(end);
    for (var frame = 0; frame < 400; frame++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    await mouse.moveTo(end - const Offset(0, 200));
    await tester.pumpAndSettle();
    await mouse.up();
    await tester.pumpAndSettle();
    final filled = stored().takeWhile((row) => row[0] == 'Row 0').length;
    expect(filled, greaterThan(60));
  });
}
