import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/rust/api/calculation.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/rust/third_party/liquid_core.dart';
import 'package:liquid/src/workspace/calculation_block.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  LineSetup setup(String label, String formula, [LineStyle style = .plain]) =>
      LineSetup(label: label, formula: formula, style: style);

  String blockOf(int index) => kit.views[index].block;
  List<BridgeLine> linesOf(int index) => kit.linesOf(blockOf(index));

  Finder inBlock(Finder matching) =>
      inside(find.byType(CalculationBlock), matching);
  for (final call in ['TODAY()', 'NOW()']) {
    testWidgets('a visible Calculation refreshes $call without edits', (
      tester,
    ) async {
      await kit.show(tester, [
        CalculationPart([setup('When', call)]),
      ]);
      final before = linesOf(0).single.value;
      expectOne(inBlock(find.text(before)));
      final now = DateTime.now();
      final wait = call == 'NOW()'
          ? const Duration(minutes: 1)
          : DateTime(now.year, now.month, now.day + 1).difference(now) +
                const Duration(minutes: 1);
      kit.core.pass(wait);
      await tester.pump(wait);
      await tester.pumpAndSettle();
      expectNone(inBlock(find.text(before)));
      expectOne(inBlock(find.text(linesOf(0).single.value)));
    });
  }

  Finder field(String hint) => inBlock(
    find.byWidgetPredicate(
      (widget) => widget is TextField && widget.decoration?.hintText == hint,
    ),
  );
  Finder value() => field('A value, or = and a formula');
  Future<void> type(WidgetTester tester, String text) async {
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: .collapsed(offset: text.length),
      ),
    );
    await tester.pumpAndSettle();
  }

  void germanNumbers() {
    final prior = systemFormats;
    addTearDown(() => systemFormats = prior);
    systemFormats = {'LC_NUMERIC': 'de_DE'};
  }

  for (final (source, digit, change, expected) in [
    ('1.2345', '5', '', '1.234'),
    ('1.2e-7', '2', '3', '1.3e-7'),
  ]) {
    testWidgets('editing a digit of $source keeps the scale', (tester) async {
      germanNumbers();
      await kit.show(tester, [
        CalculationPart([setup('Rate', source)]),
      ]);
      await tap(tester, find.byKey(ValueKey('value ${kit.id('line 0')}')));
      final loaded = textIn(tester, value()).controller.text;
      await type(tester, loaded.replaceFirst(digit, change));
      await key(tester, .enter);
      final line = linesOf(0).single;
      expect(line.kind, BridgeValueKind.number);
      expect(line.formula, expected, reason: loaded);
    });
  }

  testWidgets(
    'a Calculation label survives another edit and can be discarded',
    (tester) async {
      await kit.show(tester, [
        CalculationPart([setup('Cost', '7')]),
      ]);
      await tester.enterText(field('Label'), 'Mine');
      kit.change(
        mutation(
          .setLine,
          page: kit.page,
          block: blockOf(0),
          line: kit.id('line 0'),
          lineSetup: setup('Theirs', '9'),
        ),
      );
      await tester.pumpAndSettle();
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pumpAndSettle();
      expect(linesOf(0).single.label, 'Theirs');
      expect(await kit.workspace.mayClose(() {}), isFalse);
      await tap(tester, find.text('Discard change'));
      expect(textIn(tester, field('Label')).controller.text, 'Theirs');
      expect(await kit.workspace.mayClose(() {}), isTrue);
    },
  );

  for (final saving in [false, true]) {
    testWidgets('a held formula keeps a newer value (saving $saving)', (
      tester,
    ) async {
      await kit.show(tester, [
        CalculationPart([setup('Cost', '7')]),
      ]);
      final id = kit.id('line 0');
      await tap(tester, find.byKey(ValueKey('value $id')));
      await type(tester, '42');
      if (saving) {
        kit.core.gate = Completer<void>();
        await key(tester, .enter);
      }
      kit.change(
        mutation(
          .setLine,
          page: kit.page,
          block: blockOf(0),
          line: id,
          lineSetup: setup('Cost', '9'),
        ),
      );
      await tester.pumpAndSettle();
      if (saving) {
        await letArrive(tester, kit.core.gate!);
      } else {
        await key(tester, .enter);
      }
      expect(linesOf(0).single.formula, '9');
      expect(textIn(tester, value()).controller.text, '42');
    });
  }

  for (final submitEarly in [false, true]) {
    testWidgets(
      'a delayed save keeps the correction (early Enter $submitEarly)',
      (tester) async {
        germanNumbers();
        await kit.show(tester, [
          CalculationPart([setup('Cost', '7')]),
        ]);
        await tap(tester, find.byKey(ValueKey('value ${kit.id('line 0')}')));
        await type(tester, '1,5');
        kit.core.gate = Completer<void>();
        kit.core.gatedKinds = {.setLine};
        await key(tester, .enter);
        await type(tester, '1,55');
        if (submitEarly) await key(tester, .enter);
        await letArrive(tester, kit.core.gate!);
        if (!submitEarly) {
          expectOne(inBlock(find.text('1,55')));
          await key(tester, .enter);
        }
        expect(linesOf(0).single.formula, '1.55');
      },
    );
  }

  for (final when in ['before', 'during', 'saving']) {
    testWidgets('a label keeps the amount changed $when editing', (
      tester,
    ) async {
      await kit.show(tester, [
        CalculationPart([setup('Cost', '7')]),
      ]);
      final label = field('Label');
      if (when != 'before') await tester.enterText(label, 'Price');
      if (when == 'saving') {
        kit.core.gate = Completer<void>();
        FocusManager.instance.primaryFocus!.unfocus();
        await tester.pumpAndSettle();
      }
      kit.change(
        mutation(
          .setLine,
          page: kit.page,
          block: blockOf(0),
          line: kit.id('line 0'),
          lineSetup: setup('Cost', '9'),
        ),
      );
      await tester.pumpAndSettle();
      if (when == 'before') {
        expectOne(inBlock(find.text('9')));
        await tester.enterText(label, 'Price');
      }
      FocusManager.instance.primaryFocus!.unfocus();
      if (when == 'saving') await letArrive(tester, kit.core.gate!);
      await tester.pumpAndSettle();
      final line = linesOf(0).single;
      expect(
        (line.label, line.formula, await kit.workspace.mayClose(() {})),
        ('Price', '9', true),
      );
    });
  }

  testWidgets('Enter keeps an existing function call', (tester) async {
    await kit.show(tester, [
      CalculationPart([setup('SUM(1,2)', '999'), setup('Total', 'SUM(1,2)')]),
    ]);
    expect(linesOf(0).last.value, '3');
    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 1')}')));
    await key(tester, .enter);
    expect(kit.applied(.setLine), isEmpty);
    expect(linesOf(0).last.value, '3');
  });

  testWidgets('editing literal identifiers keeps the digits', (tester) async {
    await kit.show(tester, [
      CalculationPart([setup('Code', '"00123"')]),
    ]);
    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 0')}')));
    await type(tester, '00124');
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '"00124"');
  });

  testWidgets('replacing a reference by completion recalculates the line', (
    t,
  ) async {
    await kit.show(t, [
      CalculationPart([
        setup('First', '7'),
        setup('Second', '9'),
        setup('Answer', ''),
      ]),
    ]);
    final answer = find.byKey(ValueKey('value ${kit.id('line 2')}'));
    await tap(t, answer);
    await type(t, '=First*2');
    await key(t, .enter);
    expect(linesOf(0).last.value, '14');
    await tap(t, answer);
    await type(t, '=Sec');
    await key(t, .tab);
    await type(t, '${textIn(t, value()).controller.text}*2');
    await key(t, .enter);
    expect(linesOf(0).last.value, '18');
  });

  testWidgets('Calculation values accept decimal commas and local names', (
    tester,
  ) async {
    await kit.show(tester, [
      CalculationPart([setup('Unit price', ''), setup('Tax', '')]),
    ]);
    for (final (at, text) in ['12,5', '=Unit price*0.19'].indexed) {
      await tap(tester, find.byKey(ValueKey('value ${kit.id('line $at')}')));
      await type(tester, text);
      await key(tester, .enter);
    }
    final lines = linesOf(0);
    expect(lines.first.formula, '12.5');
    expect(lines.last.formula, endsWith('.${lines.first.id}}*0.19'));
    expectOne(inBlock(find.text('2.375')));
  });

  for (final (draft, reason) in [
    ('1,23,4', '“1,23,4” is not a number.'),
    ("1'23'4", "“1'23'4” is not a number."),
    ('=1 +', "formula can't be read"),
  ]) {
    testWidgets('a Calculation keeps $draft when leaving the field', (
      tester,
    ) async {
      await kit.show(tester, [
        CalculationPart([setup('Cost', '7'), setup('Tax', '2')]),
      ]);
      await tap(tester, find.byKey(ValueKey('value ${kit.id('line 0')}')));
      await type(tester, draft);
      await tap(tester, find.byKey(ValueKey('value ${kit.id('line 1')}')));
      expectOne(inBlock(find.text(draft)));
      expectOne(inBlock(find.textContaining(reason)));
      expect(linesOf(0).first.formula, '7');
      expect(await kit.workspace.mayClose(() {}), isFalse);
      await tester.pumpAndSettle();
      await tap(tester, inBlock(find.text(draft)));
      await type(tester, '1,23');
      await key(tester, .enter);
      expect(linesOf(0).first.formula, '1.23');
      expect(await kit.workspace.mayClose(() {}), isTrue);
    });
  }

  testWidgets('a copied Calculation keeps siblings and follows its own lines', (
    t,
  ) async {
    await kit.show(t, [
      CalculationPart([setup('Rate', '7')]),
      CalculationPart([setup('Count', '2'), setup('Total', '')]),
    ]);
    String first(int i) => '{${kit.page}.${blockOf(i)}.${linesOf(i).first.id}}';
    kit.change(
      mutation(
        .setLine,
        page: kit.page,
        block: blockOf(1),
        line: linesOf(1).last.id,
        lineSetup: setup('Total', '${first(0)}*${first(1)}'),
      ),
    );
    final page = kit
        .change(
          mutation(.createPage, area: kit.core.areas.single.id, text: 'Other'),
        )
        .page!;
    final copy = kit.change(
      mutation(.copyBlock, source: kit.page, view: kit.views[1].id, page: page),
    );
    final lines = kit.core
        .ask(.calculation, page: page, block: copy.block)
        .lines;
    expect(lines.last.value, '14');
    expect(
      lines.last.formula,
      '${first(0)}*{$page.${copy.block}.${lines.first.id}}',
    );
  });

  testWidgets('a name shared by two lines never picks one', (tester) async {
    await kit.show(tester, [
      CalculationPart([
        setup('Price', '1'),
        setup('Price', '2'),
        setup('Tax', ''),
      ]),
    ]);
    final tax = find.byKey(ValueKey('value ${kit.id('line 2')}'));
    await tap(tester, tax);
    await type(tester, '=Price*0.19');
    await key(tester, .enter);
    expectOne(inside(tax, find.text('#NAME?')));
    expectOne(inside(tax, find.byTooltip('Ambiguous name “Price”')));
    await tap(tester, tax);
    await type(tester, '=Cost*0.19');
    expectOne(find.text('Unknown name “Cost”'));
  });

  Future<void> focusValue(WidgetTester tester) async {
    await tap(tester, field('Label'));
    await key(tester, .tab);
  }

  Future<void> price(WidgetTester tester) async {
    await kit.show(tester, [
      CalculationPart([setup('Price', '45')]),
    ]);
    await focusValue(tester);
  }

  testWidgets('Backspace corrects the Calculation', (tester) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    await tester.sendKeyEvent(.digit8, character: '8');
    await key(tester, .backspace);
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '7');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('typing after Tab starts the Calculation value', (tester) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    await tester.sendKeyEvent(.digit8, character: '8');
    await tester.pumpAndSettle();
    expect(
      textIn(tester, value()).controller.selection,
      const TextSelection.collapsed(offset: 2),
    );
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '78');
    if (defaultTargetPlatform == .linux) {
      await focusValue(tester);
      final system = tester.testTextInput;
      system.updateEditingValue(
        const TextEditingValue(
          text: '´',
          selection: .collapsed(offset: 1),
          composing: TextRange(start: 0, end: 1),
        ),
      );
      await tester.sendKeyEvent(.keyE);
      system.updateEditingValue(
        const TextEditingValue(text: 'é', selection: .collapsed(offset: 1)),
      );
      await key(tester, .keyT);
      await key(tester, .enter);
      expect(linesOf(0).single.formula, '"ét"');
    }
  }, variant: const TargetPlatformVariant({.linux, .macOS}));

  testWidgets('Enter submits before the first Calculation frame', (
    tester,
  ) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '7');
    expectNone(value());
  });

  testWidgets('early Enter reads regional digits and keeps a refusal', (
    tester,
  ) async {
    germanNumbers();
    await price(tester);
    Future<void> enter({bool extraComma = false}) async {
      await tester.sendKeyEvent(.digit1, character: '1');
      await tester.sendKeyEvent(.comma, character: ',');
      if (extraComma) await tester.sendKeyEvent(.comma, character: ',');
      await tester.sendKeyEvent(.digit5, character: '5');
      await key(tester, .enter);
    }

    await enter();
    expect(linesOf(0).single.formula, '1.5');
    await focusValue(tester);
    await enter(extraComma: true);
    expectOne(inBlock(find.text('1,,5')));
    expectOne(inBlock(find.text('“1,,5” is not a number.')));
    expect(linesOf(0).single.formula, '1.5');
  });

  testWidgets('Space opens the stored Calculation value', (tester) async {
    await price(tester);
    await tester.sendKeyEvent(.space, character: ' ');
    await tester.pumpAndSettle();
    expect(textIn(tester, value()).controller.text, '45');
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '45');
    await focusValue(tester);
    await tester.sendKeyEvent(.space, character: ' ');
    await key(tester, .enter);
    expect(linesOf(0).single.formula, '45');
  });

  testWidgets('composition survives opening a Calculation and Escape', (
    tester,
  ) async {
    await price(tester);
    await tester.sendKeyEvent(.digit7, character: '7');
    tester.testTextInput.updateEditingValue(
      const TextEditingValue(
        text: 'ni',
        selection: .collapsed(offset: 2),
        composing: TextRange(start: 0, end: 2),
      ),
    );
    await tester.pumpAndSettle();
    final input = textIn(tester, value()).controller;
    expect(input.text, '7ni');
    expect(input.value.composing, const TextRange(start: 1, end: 3));
    await key(tester, .escape);
    expectOne(value());
    expect(linesOf(0).single.formula, '45');
  }, variant: TargetPlatformVariant.only(.linux));

  testWidgets('a rejected draft stays with the original Calculation', (
    t,
  ) async {
    await kit.show(t, [
      CalculationPart([setup('Rate', '7')]),
    ]);
    await kit.workspace.currentPage.value!.duplicateBlock(kit.views.first);
    await t.pumpAndSettle();
    final values = find.byKey(ValueKey('value ${linesOf(0).single.id}'));
    await tap(t, values.first);
    await type(t, '=1 +');
    await key(t, .enter);
    expect(linesOf(0).single.value, '7');
    await tap(t, values.last);
    expect(textIn(t, value().last).controller.text, '7');
  });

  testWidgets('/calc adds a Calculation Block whose line takes a label and a '
      'value', (tester) async {
    await kit.show(tester, [const TextPart('Trip'), const TextPart('')]);
    await tapAndPump(tester, section(1));
    await typeIn(tester, '/');
    await typeIn(tester, 'calc');
    expectOne(find.byKey(const ValueKey('choice Calculation')));
    expectOne(find.byKey(const ValueKey('choice Inline calculation')));
    await key(tester, .enter);

    expect(kit.views.map((view) => view.kind), [
      BridgeBlockKind.section,
      BridgeBlockKind.calculation,
      BridgeBlockKind.section,
    ]);
    await tapAndPump(tester, field('Label'));
    await type(tester, 'Flights');
    await pressDone(tester);
    expect(linesOf(1).single.label, 'Flights');
    expectOne(value());
    await type(tester, '420');
    await key(tester, .enter);

    expect(linesOf(1).single.formula, '420');
    expectOne(inBlock(find.text('420')));
    expectNone(value());

    await tap(tester, inBlock(find.text('Add a line')));
    expect(linesOf(1).length, 2);
    final label = tester.widget<TextField>(field('Label').last);
    expect(label.focusNode!.hasFocus, isTrue, reason: 'the new line is ready');

    kit.core.gate = Completer<void>();
    kit.core.gatedKinds = {.addLine};
    await tap(tester, inBlock(find.text('Add a line')));
    kit.workspace.dropPendingPlacements();
    await letArrive(tester, kit.core.gate!);
    final late = tester.widget<TextField>(field('Label').last);
    expect(late.focusNode!.hasFocus, isFalse);
  });

  testWidgets('a formula that cannot be read keeps its editor; the line menu '
      'restyles and removes a line', (tester) async {
    await kit.show(tester, [
      CalculationPart([
        setup('Income', '', .heading),
        setup('Salary', '3200'),
        setup('Side project', '450'),
        setup('Total income', 'SUM(ABOVE)'),
      ], title: 'October budget'),
    ]);
    final total = inBlock(find.text('3,650'));
    expectOne(total);
    final at = tester.getCenter(total);
    final mouse = await tester.createGesture(kind: .mouse);
    await mouse.addPointer(location: at);
    addTearDown(mouse.removePointer);
    await tester.pumpAndSettle();
    expect(tester.getCenter(total), at);
    expectOne(find.text('October budget'));

    kit.core.refuseQueries = 'the disk is gone';
    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 1')}')));
    kit.core.refuseQueries = null;
    expect(kit.workspace.problem.value, contains('the disk is gone'));
    await key(tester, .escape);

    await tap(tester, find.byKey(ValueKey('value ${kit.id('line 2')}')));
    await type(tester, '=1 +');
    await key(tester, .enter);
    expectOne(value());
    expect(linesOf(0)[2].formula, '450');
    await key(tester, .escape);
    expectNone(value());
    expect(await kit.workspace.mayClose(() {}), isTrue);

    final actions = inside(
      find.byKey(ValueKey(kit.id('line 3'))),
      find.byKey(const Key('line actions')),
    );
    await tap(tester, actions);
    await tap(tester, find.text('Subtotal'));
    expect(linesOf(0)[3].style, LineStyle.subtotal);
    expect(linesOf(0)[3].formula, 'SUM(ABOVE)');

    await tap(tester, actions);
    await tap(tester, find.text('Delete line'));
    expect(linesOf(0).map((line) => line.label), [
      'Income',
      'Salary',
      'Side project',
    ]);
  });
}
