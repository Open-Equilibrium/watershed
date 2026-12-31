import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';
import 'package:liquid/src/workspace/table_tabs.dart' show copiedTab;
import 'package:liquid/src/workspace/cell_values.dart';
import 'package:liquid/src/workspace/table_groups.dart' show isoDay;

import 'automations_test.dart' show addAutomation, openAutomations, saved;
import 'condition_kit.dart';
import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  testWidgets('a Table with NOW and TODAY reads its rows once per minute', (
    tester,
  ) async {
    await kit.show(tester, [
      TablePart(
        expenses,
        fields: [
          ...expenseFields,
          for (final name in ['NOW', 'TODAY'])
            BridgeField(
              id: name,
              name: name,
              kind: .formula,
              options: const [],
              formula: '$name()',
            ),
        ],
      ),
    ]);
    kit.core.asked.clear();
    kit.core.pass(const Duration(minutes: 1));
    final left = 60000 - DateTime.now().millisecondsSinceEpoch % 60000;
    await tester.pump(Duration(milliseconds: left + 100));
    await tester.pumpAndSettle();
    expect(kit.core.asked.where((q) => q.kind == .rows), hasLength(1));
  });

  String dayAt(int offset) {
    final now = DateTime.now();
    return isoDay(DateTime(now.year, now.month, now.day + offset));
  }

  List<BridgeRow> around() => [
    expenseRow('r1', 'Yesterday', dayAt(-1), 'food', 1, false),
    expenseRow('r2', 'Today', dayAt(0), 'food', 3, false),
    expenseRow('r3', 'Last day', dayAt(6), 'food', 2, false),
    expenseRow('r4', 'Day after', dayAt(7), 'food', 4, false),
  ];

  List<String> shown() => [
    for (final name in ['Yesterday', 'Today', 'Last day', 'Day after'])
      if (kit.inTable(find.text(name)).evaluate().isNotEmpty) name,
  ];

  Finder inMenu(String text) =>
      inside(find.byKey(const Key('conditions')), find.text(text));

  List<BridgeFilter> filters() => kit.views.first.tabs.first.filters;

  Future<void> filterDate(WidgetTester tester) async {
    await tap(tester, find.byKey(const Key('table filter')));
    await pickField(tester, 'Date');
  }

  Future<void> nextDay(WidgetTester tester) async {
    kit.core.pass(const Duration(days: 1));
    final now = DateTime.now();
    final midnight = DateTime(now.year, now.month, now.day + 1);
    await tester.pump(midnight.difference(now) + const Duration(minutes: 1));
    await tester.pumpAndSettle();
  }

  BridgeFilter onDate(
    BridgeMatch matches, {
    int? day,
    BridgeMovingDate? moving,
  }) => BridgeFilter(
    field: kit.id('date'),
    matches: matches,
    value: day == null ? null : textValue(.date, dayAt(day)),
    moving: moving,
  );

  Future<void> setTab(
    WidgetTester tester,
    BridgeTab Function(BridgeTab now) edit, {
    CoreKit? of,
  }) async {
    (of ?? kit).retab(edit);
    await tester.pumpAndSettle();
  }

  Map<String, String?> newest() => {
    for (final cell in kit.core.rowsOf(kit.views.first.block).last.cells)
      kit.nameOf(cell.field)!: kit.nameOf(cell.value.text),
  };

  testWidgets('a filter on the next 7 days is one click and moves on at '
      'midnight', (tester) async {
    await kit.show(tester, [TablePart(around())]);
    await filterDate(tester);
    for (final words in [
      'Today',
      'Tomorrow',
      'This week',
      'This month',
      'Past 7 days',
    ]) {
      expectOne(inMenu(words));
    }
    await tap(tester, inMenu('Next 7 days'));
    expect(
      (filters().single.matches, filters().single.moving),
      (BridgeMatch.moving, BridgeMovingDate.nextSevenDays),
    );
    expect(shown(), ['Today', 'Last day']);
    await tester.tapAt(.zero);
    await tester.pumpAndSettle();
    expectOne(find.text('Date is in the next 7 days'));
    expectOne(find.text('2 of 4 rows'));

    await nextDay(tester);
    expect(shown(), ['Last day', 'Day after']);
    await nextDay(tester);
    expect(shown(), ['Last day', 'Day after']);
    for (var day = 0; day < 5; day++) {
      await nextDay(tester);
    }
    expect(shown(), ['Day after']);
  });

  testWidgets('a new row gets the one day that every filter of the field '
      'takes, and none where there is none', (tester) async {
    await kit.show(tester, [TablePart(around())]);
    final next = onDate(.moving, moving: .nextSevenDays);
    for (final (filters, day) in [
      ([onDate(.moving, moving: .tomorrow), next], 1),
      ([next, onDate(.moving, moving: .tomorrow)], 1),
      ([next, onDate(.is_, day: 3)], 3),
      ([next, onDate(.above, day: 3)], 4),
      ([onDate(.above, day: 3), onDate(.below, day: 0)], null),
    ]) {
      await setTab(tester, (tab) => copiedTab(tab, filters: filters));
      await tap(tester, find.text('New'));
      expect(newest()['date'], day == null ? null : dayAt(day));
    }
  });

  testWidgets('a new card gets the day its filters take, and the column or '
      'the day the person chose stands', (tester) async {
    await kit.show(tester, [
      TablePart([
        ...around(),
        expenseRow('r5', 'Rent', dayAt(1), 'home', 1, false),
      ]),
    ]);
    await setTab(
      tester,
      (tab) => copiedTab(
        tab,
        filters: [
          onDate(.moving, moving: .nextSevenDays),
          onDate(.above, day: 0),
        ],
      ),
    );
    await setTab(tester, (tab) => copiedTab(tab, layout: .board));
    final home = find.ancestor(
      of: inside(find.byKey(const Key('column header')), find.text('Home')),
      matching: find.byKey(const Key('board column')),
    );
    await tap(tester, inside(home, find.text('New')));
    expect(newest(), {'category': 'home', 'date': dayAt(1)});
    await key(tester, .escape);

    await setTab(tester, (tab) => copiedTab(tab, layout: .calendar));
    final mouse = await tester.createGesture(kind: .mouse);
    addTearDown(mouse.removePointer);
    await mouse.addPointer(
      location: tester.getCenter(find.byKey(Key('day ${dayAt(0)}'))),
    );
    await tester.pumpAndSettle();
    await tap(tester, find.byKey(Key('add on ${dayAt(0)}')));
    expect(newest(), {'date': dayAt(0)});
  });

  testWidgets('a new first day of a condition keeps its second', (
    tester,
  ) async {
    final kit = CoreKit(statusBar: true);
    await kit.show(tester, [TablePart(expenses)]);
    addAutomation(
      kit,
      'Soon due',
      conditions: [
        BridgeFilter(
          field: kit.id('date'),
          matches: .between,
          value: textValue(.date, dayAt(0)),
          until: dayAt(3),
        ),
      ],
    );
    await tester.pumpAndSettle();
    await openAutomations(tester);
    await tap(tester, find.text('Soon due'));
    await pressShown(tester, conditionPart('value', 0));
    await typeValue(tester, dayAt(1));
    final condition = saved(kit).conditions.single;
    expect((condition.value?.text, condition.until), (dayAt(1), dayAt(3)));
  });
}
