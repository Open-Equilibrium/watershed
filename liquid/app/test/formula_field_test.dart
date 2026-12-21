import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/formula_text.dart';

import 'page_kit.dart';

const amount = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const half = 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

BridgeField fieldOf(
  String id,
  String name,
  BridgeFieldKind kind, [
  String formula = '',
]) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: const [],
  formula: formula,
);

const line =
    '{aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.cccccccccccccccccccccccccccccccc}';

void main() {
  final kit = PageKit();
  final menu = find.byKey(const Key('field menu'));
  Finder inMenu(Finder finder) => find.descendant(of: menu, matching: finder);

  final table = TablePart(
    [
      BridgeRow(
        id: 'rent',
        cells: [
          BridgeFieldCell(
            field: 'name',
            value: cell(BridgeCellKind.text, text: 'Rent'),
          ),
          BridgeFieldCell(
            field: amount,
            value: cell(BridgeCellKind.number, number: 950.5),
          ),
        ],
        computed: const [
          BridgeComputed(
            field: half,
            value: '475.25',
            kind: BridgeValueKind.number,
            number: 475.25,
          ),
        ],
      ),
    ],
    fields: [
      fieldOf('name', 'Name', BridgeFieldKind.text),
      fieldOf(amount, 'Amount', BridgeFieldKind.number),
      fieldOf(half, 'Half', BridgeFieldKind.formula, '{$amount} / 2'),
    ],
  );

  testWidgets('the field menu edits the formula with chips for fields', (
    tester,
  ) async {
    await kit.show(tester, [table]);
    final header = kit.inTable(find.text('Half'));
    await tester.tap(header, buttons: 2);
    await tester.pumpAndSettle();
    expect(
      FocusManager.instance.primaryFocus?.context
          ?.findAncestorWidgetOfExactType<FormulaField>(),
      isNotNull,
    );
    expect(inMenu(find.text('Formula')), findsOneWidget);
    expect(inMenu(find.text('Amount')), findsOneWidget, reason: 'a chip');

    final editor = inMenu(
      find.descendant(
        of: find.byType(FormulaField),
        matching: find.byType(TextField),
      ),
    );
    await tester.tap(editor);
    await tester.pump();
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: '=Am',
        selection: TextSelection.collapsed(offset: 3),
      ),
    );
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.pumpAndSettle();
    final chipped = tester.widget<TextField>(editor).controller!.text;
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: '$chipped * 2',
        selection: TextSelection.collapsed(offset: chipped.length + 4),
      ),
    );
    await tester.pumpAndSettle();
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();

    expect(
      kit.applied(BridgeMutationKind.setFieldFormula).map((set) => set.text),
      ['{$amount} * 2'],
    );
  });

  test('a value or formula keeps its chips through the editor', () {
    for (final (stored, names, shown, chips) in [
      ('', <String?>[], '', 0),
      ('420', <String?>[], '420', 0),
      ('"to pay"', <String?>[], 'to pay', 0),
      ('"{1a}" & $line', ['Flights'], '="{1a}" & ￼', 1),
      ('$line * 2', [null], '=￼ * 2', 1),
    ]) {
      final (text, held) = editable(stored, names);
      expect((text, held.length), (shown, chips), reason: stored);
      expect(storedFormula(text, held), stored, reason: stored);
    }
    expect(namedFormula('"{1a}" & $line', ['Flights']), '"{1a}" & Flights');
    expect(tokenNames('"{1a}" & $line', (ids, _) => ids.join('/')), [
      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb/cccccccccccccccccccccccccccccccc',
    ]);
    expect(
      tokenNames(
        '{1a}.{2b} + {3c}',
        (ids, link) => '${link?.join('/')}|${ids.join('/')}',
      ),
      ['null|1a', '1a|2b', 'null|3c'],
    );
    expect(storedFormula('to "pay"', const []), '"to ""pay"""');
  });
}
