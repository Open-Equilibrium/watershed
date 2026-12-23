import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/theme/icons.dart';
import 'package:liquid/src/workspace/workspace_state.dart';

import 'fake_workspace.dart' show changedField;
import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell $row $field')));
  final picker = find.byKey(const Key('select picker'));
  Finder inPicker(Finder finder) => inside(picker, finder);

  List<(String, String?)> chosen() => [
    for (final set in kit.applied(BridgeMutationKind.setCell))
      (set.row!, set.cell!.text),
  ];

  List<BridgeRow> namedRows(int from, int to) => [
    for (var number = from; number <= to; number++) namedRow(number),
  ];

  Future<void> open(WidgetTester tester, String row) async {
    await tap(tester, cellOf(row, 'category'));
    await key(tester, LogicalKeyboardKey.enter);
  }

  Future<void> showExpenses(
    WidgetTester tester, {
    int lastRow = 2,
    List<BridgeField> fields = expenseFields,
  }) => kit.show(tester, [
    TablePart([...expenses, ...namedRows(3, lastRow)], fields: fields),
  ]);

  testWidgets(
    'picking the option a cell holds writes nothing and warns of nothing',
    (tester) async {
      await showExpenses(tester);
      await open(tester, 'r1');
      await key(tester, LogicalKeyboardKey.enter);
      expectNone(picker);
      expect(chosen(), isEmpty);
      expect(kit.workspace.problem.value, isNull);
    },
  );

  testWidgets('⏎ on a new name creates it in the next color', (tester) async {
    await showExpenses(tester);
    await open(tester, 'r1');
    await typeInto(tester, inPicker(find.byType(TextField)), 'Travel');
    expectOne(inPicker(find.text('Create')));
    await key(tester, LogicalKeyboardKey.enter);
    final added = kit.applied(BridgeMutationKind.addOption).single;
    expect((added.field, added.text, added.color), ('category', 'Travel', 7));
    final travel = kit
        .fake
        .databases[kit.fake.views[kit.page]!.single.block]!
        .fields
        .firstWhere((field) => field.id == 'category')
        .options
        .last;
    expect(chosen(), [('r1', travel.id)]);
    expectOne(kit.inTable(find.text('Travel')));
  });

  testWidgets('keys typed before the options still filter', (tester) async {
    await showExpenses(tester);
    await tap(tester, cellOf('r1', 'category'));
    await tester.sendKeyEvent(LogicalKeyboardKey.keyH);
    await key(tester, LogicalKeyboardKey.keyO);
    expect(
      tester
          .widget<TextField>(inPicker(find.byType(TextField)))
          .controller!
          .text,
      'ho',
    );
  });

  testWidgets('⇥ in the options keeps the value, selects next', (tester) async {
    await showExpenses(tester);
    await open(tester, 'r1');
    await key(tester, LogicalKeyboardKey.tab);
    expectNone(picker);
    await key(tester, LogicalKeyboardKey.enter);
    await tester.enterText(
      kit.inTable(
        inside(find.byKey(const Key('cell editor')), find.byType(TextField)),
      ),
      '12',
    );
    await key(tester, LogicalKeyboardKey.enter);
    expect(
      [
        for (final set in kit.applied(BridgeMutationKind.setCell))
          (set.row, set.field, set.cell!.number),
      ],
      [('r1', 'amount', 12.0)],
    );
  });

  const host = BridgeField(
    id: 'host',
    name: 'Host',
    kind: BridgeFieldKind.link,
    options: [],
    formula: '',
    link: 'people',
    several: true,
  );

  Future<void> showHosts(WidgetTester tester, {bool several = true}) async {
    await kit.show(
      tester,
      [
        TablePart(
          expenses,
          fields: [
            expenseFields.first,
            changedField(host, several: several),
            ...expenseFields.skip(1),
          ],
        ),
      ],
      before: () {
        kit.fake.databases['people'] = const BridgeDatabase(
          name: 'People',
          fields: [
            BridgeField(
              id: 'name',
              name: 'Name',
              kind: BridgeFieldKind.text,
              options: [],
              formula: '',
            ),
          ],
        );
        kit.fake.rows['people'] = [
          for (final (id, name) in [('ana', 'Ana'), ('bo', 'Bo')])
            BridgeRow(
              id: id,
              cells: [
                BridgeFieldCell(
                  field: 'name',
                  value: cell(BridgeCellKind.text, text: name),
                ),
              ],
              computed: const [],
            ),
        ];
      },
    );
  }

  List<String> links() => [
    for (final row in kit.fake.rows[kit.fake.views[kit.page]!.single.block]!)
      for (final held in row.cells)
        if (row.id == 'r1' && held.field == 'host')
          for (final link in held.value.links) link.id,
  ];

  testWidgets('a second tap on a link cell opens its table\'s rows, and a row '
      'chosen links the cell', (tester) async {
    await showHosts(tester);
    await tap(tester, cellOf('r1', 'host'));
    expectNone(find.byKey(const ValueKey('link choice ana')));

    await tap(tester, cellOf('r1', 'host'));
    await tap(tester, find.byKey(const ValueKey('link choice ana')));

    final set = kit.applied(BridgeMutationKind.linkRow).single;
    expect((set.row, set.link, set.on_), ('r1', 'ana', true));
    expectOne(inside(cellOf('r1', 'host'), find.text('Ana')));
  });

  testWidgets('a link field of one row replaces its row and closes the list', (
    tester,
  ) async {
    await showHosts(tester, several: false);
    for (final id in ['ana', 'bo']) {
      await tap(tester, cellOf('r1', 'host'));
      if (find.byKey(ValueKey('link choice $id')).evaluate().isEmpty) {
        await tap(tester, cellOf('r1', 'host'));
      }
      await tap(tester, find.byKey(ValueKey('link choice $id')));
      expectNone(find.byKey(ValueKey('link choice $id')));
      expect(links(), [id]);
    }
  });

  for (final board in [true, false]) {
    testWidgets('a refused link stays out of the next one in '
        '${board ? 'a card’s popover' : 'the Table'}', (tester) async {
      await showHosts(tester);
      if (board) {
        final view = kit.fake.views[kit.page]!.single;
        await kit.workspace.apply(
          mutation(
            BridgeMutationKind.setTabLayout,
            page: kit.page,
            view: view.id,
            tab: view.tabs.first.id,
            layout: BridgeLayout.board,
          ),
        );
        await tester.pumpAndSettle();
        await tap(tester, find.text('Groceries'));
        await tap(tester, find.byKey(const Key('pick host')));
      } else {
        await tap(tester, cellOf('r1', 'host'));
        await tap(tester, cellOf('r1', 'host'));
      }
      Finder choice(String id) => find.byKey(ValueKey('link choice $id'));
      bool checked(String id) => inside(
        choice(id),
        find.byIcon(LucideIcons.check),
      ).evaluate().isNotEmpty;

      kit.fake.refuseNext = 1;
      await tap(tester, choice('ana'));
      expect(checked('ana'), isFalse);
      await tap(tester, choice('bo'));
      expect((checked('ana'), checked('bo')), (false, true));
      expect(links(), ['bo']);
      kit.fake.gate = Completer();
      await tap(tester, choice('ana'));
      await tap(tester, choice('bo'));
      kit.fake.gate!.complete();
      kit.fake.gate = null;
      await tester.pumpAndSettle();
      expect(links(), ['ana']);
    });
  }

  testWidgets('a link chosen from an older row keeps one added elsewhere', (
    tester,
  ) async {
    await showHosts(tester);
    await tap(tester, cellOf('r1', 'host'));
    await tap(tester, cellOf('r1', 'host'));
    final block = kit.fake.views[kit.page]!.single.block;
    kit.fake.rows[block] = [
      for (final row in kit.fake.rows[block]!)
        row.id != 'r1'
            ? row
            : BridgeRow(
                id: row.id,
                cells: [
                  ...row.cells,
                  const BridgeFieldCell(
                    field: 'host',
                    value: BridgeCell(
                      kind: BridgeCellKind.links,
                      number: 0,
                      checked: false,
                      files: [],
                      links: [BridgeLinkedRow(id: 'bo', name: 'Bo')],
                    ),
                  ),
                ],
                computed: const [],
              ),
    ];

    await tap(tester, find.byKey(const ValueKey('link choice ana')));
    expect(links(), ['bo', 'ana']);
  });
}
