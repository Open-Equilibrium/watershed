import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/app_locale.dart';
import 'package:liquid/src/rust/api/automation.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/rust/api/workspace.dart';
import 'package:liquid/src/search_menu.dart';
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/same_content.dart';
import 'package:liquid/src/workspace/table_tabs.dart';

import 'automations_test.dart' show addAutomation, openAutomations, saved;
import 'condition_kit.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

final _strip = find.byKey(const Key('table filter'));

Matcher asks(List<BridgeFilter> filters) => predicate(
  (Object? now) => sameContent(now, filters),
  'asks ${filters.length} known conditions',
);

void main() {
  late CoreKit kit;

  setUp(() => kit = CoreKit(statusBar: true));

  List<BridgeFilter> filters() => kit.views.first.tabs.first.filters;

  BridgeFilter on(
    String field,
    BridgeMatch matches, {
    BridgeCell? value,
    String? until,
    BridgeMovingDate? moving,
  }) => BridgeFilter(
    field: kit.id(field),
    matches: matches,
    value: value,
    until: until,
    moving: moving,
  );

  Future<void> store(WidgetTester tester, List<BridgeFilter> filters) async {
    kit.retab((tab) => copiedTab(tab, filters: filters));
    await tester.pumpAndSettle();
    kit.core.applied.clear();
  }

  Future<void> asEuros(WidgetTester tester) async {
    kit.change(
      mutation(
        .setFieldFormat,
        block: kit.views.first.block,
        field: kit.id('amount'),
        format: const BridgeNumberFormat(
          style: .currency,
          currency: 'EUR',
          thousands: true,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('changing a filter shows just the unfinished replacement', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    await store(tester, [on('date', .empty)]);
    await tap(tester, _strip);
    await pickTest(tester, 'is between');
    expectOne(inside(keyed('conditions'), find.byTooltip('Remove')));
    expectOne(find.bySemanticsLabel('Test: is between'));
    expect(filters().single.matches, BridgeMatch.empty);
  });

  testWidgets('quit saves an unfinished valid filter value', (tester) async {
    final prior = systemFormats;
    addTearDown(() => systemFormats = prior);
    systemFormats = {'LC_NUMERIC': 'de_DE'};
    await kit.show(tester, [TablePart(expenses)]);
    await store(tester, [on('amount', .above, value: numberValue(100))]);
    await tap(tester, _strip);
    await tester.enterText(find.byKey(const Key('condition value')), '1.234');
    await kit.workspace.drain();
    expect(filters().single.value?.number, 1234);
  });

  testWidgets('what is no number stays with its reason, and the last value '
      'stays in force until a second click elsewhere', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    await store(tester, [on('amount', .above, value: numberValue(100))]);
    await tap(tester, _strip);
    await typeValue(tester, '12 boxes');
    expectOne(find.text('“12 boxes” is not a number.'));
    await tapAt(tester, .zero);
    expectOne(find.text('12 boxes'));
    expect(kit.applied(.setTab), isEmpty);
    await tapAt(tester, .zero);
    expectNone(find.byKey(const Key('conditions')));
    expect(filters().single.value?.number, 100);

    await tap(tester, _strip);
    await tester.enterText(find.byKey(const Key('condition value')), '200');
    await tapAt(tester, .zero);
    expect(filters().single.value?.number, 200);
  });

  testWidgets('looking at a stored filter changes nothing and says what it '
      'asks', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final day = textValue(.date, '2026-12-07');
    for (final (filter, sentence) in [
      (on('paid', .isNot, value: checkedValue(true)), 'Paid is not checked'),
      (on('amount', .is_, value: numberValue(0.125)), 'Amount is 0.125'),
      (
        on('category', .is_, value: textValue(.select, kit.id('food'))),
        'Category is Food',
      ),
      (
        on('date', .between, value: day, until: '2026-12-18'),
        'Date is between Dec 7, 2026 and Dec 18, 2026',
      ),
      (on('date', .moving, moving: .today), 'Date is today'),
    ]) {
      await store(tester, [filter]);
      await tap(tester, _strip);
      for (final part in ['test', 'field', 'value']) {
        final found = conditionPart(part, 0);
        if (found.evaluate().isNotEmpty) await pressShown(tester, found);
      }
      await tapAt(tester, .zero);
      expect(kit.applied(.setTab), isEmpty, reason: sentence);
      expectOne(find.descendant(of: _strip, matching: find.text(sentence)));
    }
  });

  Future<void> remodel(WidgetTester tester, BridgeMutation change) async {
    kit.change(change);
    await tester.pumpAndSettle();
    kit.core.applied.clear();
  }

  String table() => kit.views.first.block;

  final value = find.byKey(const Key('condition value'));

  testWidgets('an Automation is tested and switched on only once its open '
      'condition is finished or removed', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final flag = addAutomation(kit, 'Flag');
    kit.change(mutation(.setAutomationOn, automation: flag, on: false));
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Flag'));
    await addCondition(tester, 'Amount', conditionsAt(0));
    kit.core.applied.clear();
    await tester.enterText(value, 'x');
    for (final act in [find.text('Test'), find.byType(Switch)]) {
      await tap(tester, act);
      expectOne(find.text('“x” is not a number.'));
    }
    await tester.enterText(value, '');
    await tap(tester, find.text('Test'));
    expectOne(find.text('Finish or remove this condition first.'));
    expect([for (final done in kit.core.applied) done.kind], isEmpty);
    await tester.enterText(value, '100');
    await tap(tester, find.byType(Switch));
    expect(saved(kit).conditions.single.value?.number, 100);
    expect(kit.applied(.setAutomationOn), hasLength(1));
  });

  testWidgets('an Automation whose condition could not be saved stays off and '
      'says why', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final flag = addAutomation(kit, 'Flag');
    kit.change(mutation(.setAutomationOn, automation: flag, on: false));
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Flag'));
    await addCondition(tester, 'Name', conditionsAt(0));
    kit.core.applied.clear();
    await tester.enterText(value, 'x' * 1001);
    await tap(tester, find.byKey(const Key('automation on')));
    expect(kit.applied(.setAutomationOn), isEmpty);
    expect(saved(kit).conditions, isEmpty);
    expectOne(inConditions(find.textContaining('Not saved: ')));
  });

  testWidgets(
    'a draft is written only while the action it was opened on stands '
    'at its place unchanged',
    (tester) async {
      await kit.show(tester, [TablePart(expenses)]);
      final large = on('amount', .above, value: numberValue(100));
      final small = on('amount', .below, value: numberValue(1));
      final paid = on('paid', .is_, value: checkedValue(true));
      final flag = addAutomation(kit, 'Flag');
      await tester.pumpAndSettle();
      await openAutomations(tester);
      await tap(tester, find.text('Flag'));
      BridgeStep change(
        double amount, {
        List<BridgeFilter> where = const [],
        List<BridgeFilter> onlyIf = const [],
      }) => BridgeStep(
        kind: .changeRows,
        table: table(),
        filters: where,
        onlyIf: onlyIf,
        cells: [
          BridgeStepCell(field: kit.id('amount'), value: numberValue(amount)),
        ],
      );
      Future<void> store(List<BridgeStep> steps) async {
        kit.change(
          mutation(
            .setAutomation,
            automation: flag,
            automationSetup: BridgeAutomationSetup(
              name: 'Flag',
              trigger: saved(kit).trigger,
              conditions: const [],
              steps: steps,
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      final (where, onlyIf) = (1, 2);
      final (one, two) = (
        change(1, where: [large], onlyIf: [large]),
        change(1, where: [paid], onlyIf: [large]),
      );
      final (first, second) = (
        change(1, where: [large], onlyIf: [paid]),
        change(1, where: [large], onlyIf: [small]),
      );
      for (final (list, before, after) in [
        (onlyIf, [one, two], [two, one]),
        (where, [first, second], [second]),
      ]) {
        for (final fresh in [false, true]) {
          await store(before);
          final lines = conditionsAt(list);
          if (fresh) {
            await addCondition(tester, 'Amount', lines);
          } else {
            await pressShown(tester, conditionPart('value', 0, lines));
          }
          await tester.enterText(value, '55');
          await store(after);
          await submitField(tester);
          expect(sameContent(saved(kit).steps, after), isTrue);
          expect(tester.widget<TextField>(value).controller?.text, '55');
          expectOne(find.textContaining('changed or removed meanwhile'));
          await tester.sendKeyEvent(.escape);
          await tester.pumpAndSettle();
        }
      }
    },
  );

  testWidgets('a refused save keeps what was typed after it', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final amount = on('amount', .above, value: numberValue(100));
    await store(tester, [amount]);
    await tap(tester, _strip);
    final gate = kit.core.gate = Completer<void>();
    kit.core.refuseKinds = {.setTab};
    await pickTest(tester, 'is less than');
    await tester.enterText(value, '55');
    gate.complete();
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(value).controller?.text, '55');
    expectOne(
      find.descendant(
        of: find.byKey(const Key('conditions')),
        matching: find.textContaining('Not saved: '),
      ),
    );
    expect(filters(), asks([amount]));
    kit.core
      ..gate = null
      ..refuseKinds = {};
    await submitField(tester);
    expect(filters(), asks([on('amount', .below, value: numberValue(55))]));
  });

  testWidgets('a filter whose option was deleted waits for it, applies again '
      'once it is back, and can be removed', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final food = on('category', .anyOf, value: optionsValue([kit.id('food')]));
    final amount = on('amount', .above, value: numberValue(1));
    await store(tester, [food, amount]);
    await tap(tester, _strip);
    Future<void> deleteOption() => remodel(
      tester,
      mutation(
        .removeOption,
        block: table(),
        field: kit.id('category'),
        option: kit.id('food'),
      ),
    );
    final idle = find.text('not in force');
    await deleteOption();
    expectOne(idle);
    expect(filters(), asks([food, amount]));
    await kit.workspace.undo();
    await tester.pumpAndSettle();
    expectNone(idle);
    expect(filters(), asks([food, amount]));
    await deleteOption();
    await removeCondition(tester, 0);
    expectNone(idle);
    expect(filters(), asks([amount]));
  });

  testWidgets('what is typed goes only to the condition it was typed for', (
    tester,
  ) async {
    await kit.show(tester, [TablePart(expenses)]);
    final amount = on('amount', .above, value: numberValue(1000));
    final paid = on('paid', .is_, value: checkedValue(true));
    final left = [on('amount', .below, value: numberValue(1)), paid];
    await store(tester, [amount, paid]);
    await tap(tester, _strip);
    await pressShown(tester, conditionPart('value', 0));
    await tester.enterText(value, '55');
    await store(tester, left);
    expectOne(find.textContaining('changed or removed meanwhile'));
    await tapAt(tester, .zero);
    expect(filters(), asks(left));
    expectOne(find.text('55'));
    await tap(tester, value);
    await submitField(tester);
    expect(
      filters(),
      asks([...left, on('amount', .above, value: numberValue(55))]),
    );
  });

  testWidgets('a value nobody typed is never written, whatever its format '
      'becomes', (tester) async {
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    await kit.show(tester, [TablePart(expenses)], app: true);
    await asEuros(tester);
    final amount = on('amount', .above, value: numberValue(1000));
    await store(tester, [amount]);
    await tap(tester, _strip);
    tester.platformDispatcher.localesTestValue = const [Locale('de', 'DE')];
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(value).controller?.text, '1.000,00');
    await tapAt(tester, .zero);
    expect(filters(), asks([amount]));
    expect(kit.applied(.setTab), isEmpty);

    await tap(tester, _strip);
    await tester.enterText(value, '25');
    await remodel(
      tester,
      mutation(
        .setFieldFormat,
        block: table(),
        field: kit.id('amount'),
        format: const BridgeNumberFormat(
          style: .percent,
          currency: '',
          thousands: false,
        ),
      ),
    );
    await tapAt(tester, .zero);
    expect(filters().single.value?.number, 25);
  });

  testWidgets('the ticks of linked rows follow each press after the test was '
      'changed', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final link = kit
        .change(
          mutation(
            .addField,
            block: table(),
            last: true,
            text: 'Replaces',
            fieldKind: .link,
          ),
        )
        .field!;
    kit.change(
      mutation(.setFieldLink, block: table(), field: link, link: table()),
    );
    await store(tester, [
      BridgeFilter(
        field: link,
        matches: .anyOf,
        value: linksValue([BridgeLinkedRow(id: kit.id('r1'), name: '')]),
      ),
    ]);
    await tap(tester, _strip);
    await pickTest(tester, 'contains all of');
    await pickValue(tester, 'Electricity');
    final menu = find.byType(SearchMenu);
    bool ticked(String name) => tester
        .widgetList<Semantics>(
          find.ancestor(
            of: find.descendant(of: menu, matching: find.text(name)),
            matching: find.byType(Semantics),
          ),
        )
        .any((said) => said.properties.selected ?? false);
    expect([ticked('Groceries'), ticked('Electricity')], [true, true]);
  });
}
