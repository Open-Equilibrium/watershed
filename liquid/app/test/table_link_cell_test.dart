import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';

import 'page_kit.dart';

void main() {
  final kit = PageKit();
  const host = BridgeField(
    id: 'host',
    name: 'Host',
    kind: BridgeFieldKind.link,
    options: [],
    formula: '',
    link: 'people',
  );

  Finder cellOf(String row, String field) =>
      kit.inTable(find.byKey(ValueKey('cell $row $field')));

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
