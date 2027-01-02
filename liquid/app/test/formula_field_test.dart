import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/formula_field.dart';
import 'package:liquid/src/workspace/formula_text.dart';

import 'core_kit.dart';
import 'focus_kit.dart';
import 'pasted_keys_kit.dart' show pasteInto;

const amount = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
const half = 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb';

BridgeField fieldOf(
  String id,
  String name,
  FieldKind kind, [
  String formula = '',
]) => BridgeField(
  id: id,
  name: name,
  kind: kind,
  options: const [],
  formula: formula,
);

void main() {
  final kit = CoreKit();
  final menu = find.byKey(const Key('field menu'));
  Finder inMenu(Finder finder) => inside(menu, finder);

  final table = TablePart(
    [
      BridgeRow(
        id: 'rent',
        cells: [
          BridgeFieldCell(
            field: 'name',
            value: cell(.text, text: 'Rent'),
          ),
          BridgeFieldCell(field: amount, value: cell(.number, number: 950.5)),
        ],
        computed: const [
          BridgeComputed(
            field: half,
            value: '475.25',
            kind: .number,
            number: 475.25,
          ),
        ],
      ),
    ],
    fields: [
      fieldOf('name', 'Name', .text),
      fieldOf(amount, 'Amount', .number),
      fieldOf(half, 'Half', .formula, '{$amount} / 2'),
    ],
  );

  testWidgets('Paste from the menu edits a field formula', (tester) async {
    await kit.show(tester, [table]);
    await tap(tester, kit.inTable(find.text('Half')), buttons: 2);
    final field = inMenu(
      inside(find.byType(FormulaField), find.byType(TextField)),
    );
    await tester.enterText(field, '');
    await pasteInto(tester, field, '=42', fromMenu: true);
    await key(tester, .enter);
    expectOne(kit.inTable(find.text('42')));
  }, variant: TargetPlatformVariant.only(.macOS));

  testWidgets('clicking a formula suggestion keeps the field menu open', (
    tester,
  ) async {
    await kit.show(tester, [table]);
    await tap(tester, kit.inTable(find.text('Half')), buttons: 2);
    final field = inMenu(
      inside(find.byType(FormulaField), find.byType(TextField)),
    );
    await tester.enterText(field, '=Am');
    await tester.pumpAndSettle();
    final click = await tester.startGesture(
      tester.getCenter(find.text('Amount').last),
    );
    await tester.pump();
    await click.up();
    await tester.pumpAndSettle();
    expectOne(inMenu(find.text('Amount')));
  });

  testWidgets('typing a field name binds its ID and rounds only the result', (
    tester,
  ) async {
    await kit.show(tester, [table]);
    await tester.tap(kit.inTable(find.text('Half')), buttons: 2);
    await tester.pumpAndSettle();
    tester.testTextInput.enterText('=Amount*0.19+0.015');
    await tester.pumpAndSettle();
    await key(tester, .enter);
    expect(
      kit.applied(.setFieldFormula).single.text,
      '{${kit.id(amount)}}*0.19+0.015',
    );
    expectOne(kit.inTable(find.text('180.61')));
  });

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
    expectOne(inMenu(find.text('Formula')));
    expect(inMenu(find.text('Amount')), findsOneWidget, reason: 'a chip');

    final editor = inMenu(
      inside(find.byType(FormulaField), find.byType(TextField)),
    );
    await tapAndPump(tester, editor);
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(text: '=Am', selection: .collapsed(offset: 3)),
    );
    await tester.pumpAndSettle();
    await key(tester, .tab);
    final chipped = tester.widget<TextField>(editor).controller!.text;
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: '$chipped * 2',
        selection: .collapsed(offset: chipped.length + 4),
      ),
    );
    await tester.pumpAndSettle();
    await key(tester, .enter);

    expect(kit.applied(.setFieldFormula).map((set) => set.text), [
      '{${kit.id(amount)}} * 2',
    ]);
  });

  test('quotes in a typed value are doubled when stored', () {
    expect(storedFormula('to "pay"', const []), '"to ""pay"""');
  });
}
