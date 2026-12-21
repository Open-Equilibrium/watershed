import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'focus_kit.dart';
import 'page_kit.dart';

void main() {
  final kit = PageKit();

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell $row $field')));
  final picker = find.byKey(const Key('select picker'));
  Finder inPicker(Finder finder) =>
      find.descendant(of: picker, matching: finder);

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
      expect(picker, findsNothing);
      expect(chosen(), isEmpty);
      expect(kit.workspace.problem.value, isNull);
    },
  );

  testWidgets('⏎ on a new name creates it in the next color', (tester) async {
    await showExpenses(tester);
    await open(tester, 'r1');
    await tester.enterText(inPicker(find.byType(TextField)), 'Travel');
    await tester.pumpAndSettle();
    expect(inPicker(find.text('Create')), findsOneWidget);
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
    expect(kit.inTable(find.text('Travel')), findsOneWidget);
  });

  testWidgets('keys typed before the options still filter', (tester) async {
    await showExpenses(tester);
    await tap(tester, cellOf('r1', 'category'));
    await tester.sendKeyEvent(LogicalKeyboardKey.keyH);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyO);
    await tester.pumpAndSettle();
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
    expect(picker, findsNothing);
    await key(tester, LogicalKeyboardKey.enter);
    await tester.enterText(
      kit.inTable(
        find.descendant(
          of: find.byKey(const Key('cell editor')),
          matching: find.byType(TextField),
        ),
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
  );

  testWidgets('a second tap on a link cell opens its table\'s rows, and a row '
      'chosen links the cell', (tester) async {
    await kit.show(
      tester,
      [
        TablePart(
          expenses,
          fields: [expenseFields.first, host, ...expenseFields.skip(1)],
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
    await tester.tap(cellOf('r1', 'host'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('link choice ana')), findsNothing);

    await tester.tap(cellOf('r1', 'host'));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('link choice ana')));
    await tester.pumpAndSettle();

    final set = kit.applied(BridgeMutationKind.setCell).single;
    expect(set.row, 'r1');
    expect(set.cell!.links.map((link) => link.id), ['ana']);
    expect(
      find.descendant(of: cellOf('r1', 'host'), matching: find.text('Ana')),
      findsOneWidget,
    );
  });
}
