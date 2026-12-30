import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:liquid/src/rust/api/database.dart';

import 'core_kit.dart';
import 'focus_kit.dart';

void main() {
  final kit = CoreKit();

  Future<String> secondPage() async {
    final made = await kit.workspace.apply(
      mutation(
        .createPage,
        area: kit.workspace.areas.value.single.id,
        text: 'Review',
      ),
    );
    return made.page!;
  }

  Future<void> addTable(WidgetTester tester, String name) async {
    await kit.workspace.apply(
      mutation(
        .createTable,
        area: kit.workspace.areas.value.single.id,
        text: name,
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> slash(WidgetTester tester, String command) async {
    await tester.tap(section(0));
    await tester.pump();
    for (final typed in ['/', '/$command']) {
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: typed,
          selection: .collapsed(offset: typed.length),
        ),
      );
      await tester.pumpAndSettle();
    }
    await key(tester, .enter);
  }

  testWidgets('a Table with Views offers their tabs to copy; ↑↓ and ⏎ choose '
      'one', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    final review = await secondPage();
    await addTable(tester, 'Expenses');
    final expenses = kit.core.tables.single.id;
    final sort = BridgeSort(
      field: kit.core.database(expenses).fields.first.id,
      descending: true,
    );
    await kit.workspace.apply(
      mutation(
        .addTableView,
        page: review,
        block: expenses,
        text: 'Big costs',
        tabs: [
          tabOf(.table, name: 'By amount', sorts: [sort]),
        ],
      ),
    );
    await slash(tester, 'table');
    await key(tester, .arrowDown);
    await key(tester, .enter);
    expectOne(find.text('Add a View of “Expenses”'));
    await key(tester, .arrowDown);
    await key(tester, .enter);
    final added = kit.applied(.addTableView).last;
    expect(added.block, expenses);
    expect(
      [for (final tab in added.tabs) (tab.name, tab.sorts.single)],
      [('By amount', sort)],
    );
  });

  testWidgets('Tables… points a View at another Table only', (tester) async {
    await kit.show(tester, [TablePart(expenses)]);
    final table = kit.core.tables.single.id;
    await addTable(tester, 'Trips');
    final trips = kit.core.tables.last.id;
    await tap(tester, find.byKey(const Key('view actions')));
    await tap(tester, find.text('Tables…'));
    await tap(tester, find.byKey(Key('choose $table')));
    await tap(tester, find.byKey(Key('choose $trips')));
    await tap(tester, find.text('Show 0 rows'));
    expect(kit.applied(.setViewTables).single.tables, [trips]);
  });

  testWidgets('a Table without Views picked from / opens Add a View at once '
      'and adds its first View without asking, and the View takes the caret', (
    tester,
  ) async {
    await kit.show(tester, [const TextPart('')]);
    await addTable(tester, 'Expenses');
    kit.core.deferReads(.tableViews);
    await slash(tester, 'table');
    await key(tester, .arrowDown);
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    expectOne(find.text('Add a View of “Expenses”'));
    kit.core.deferred!.single.complete();
    await tester.pumpAndSettle();
    expectNone(find.text('Add a View of “Expenses”'));
    expect(kit.applied(.addTableView), hasLength(1));
    expect(FocusManager.instance.primaryFocus?.debugLabel, 'View title');
  });

  testWidgets('a Table with Views picked from / lists those Views when they '
      'answer', (tester) async {
    await kit.show(tester, [const TextPart('')]);
    await addTable(tester, 'Expenses');
    final expenses = kit.core.tables.single.id;
    await kit.workspace.apply(
      mutation(
        .addTableView,
        page: kit.page,
        block: expenses,
        text: 'Big costs',
        tabs: [tabOf(.table, name: 'By amount')],
      ),
    );
    kit.core.deferReads(.tableViews);
    await slash(tester, 'table');
    await key(tester, .arrowDown);
    await tester.sendKeyEvent(.enter);
    await tester.pump();
    expectNone(find.text('Or copy the tabs of'));
    kit.core.resumeReads();
    await tester.pumpAndSettle();
    expectOne(find.text('Or copy the tabs of'));
    await key(tester, .enter);
    expect(kit.applied(.addTableView), hasLength(2));
  });
}
